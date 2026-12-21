// SPDX-License-Identifier: MIT
//! Tessellate the *bounded* edges of a STEP face in its native 3D frame.
//! Do not treat its 2D parameter curves or control polygon as geometry.
use super::{Db, Ent, Frame, P, R};
use std::f64::consts::TAU;

const CIRCLE_SEGMENTS: f64 = 64.;
const MAX_RING: usize = 32_768;

fn delta(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: P, b: P) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn near(a: P, b: P) -> bool {
    let scale = a
        .iter()
        .chain(b.iter())
        .copied()
        .map(f64::abs)
        .fold(1., f64::max);
    let e = 1.0e-8_f64 + 1.0e-11_f64 * scale;
    dot(delta(a, b), delta(a, b)) <= e * e
}
pub(super) fn uint(x: f64, max: usize) -> R<usize> {
    if x.is_finite() && x == x.trunc() && x > 0. && x <= max as f64 {
        Ok(x as usize)
    } else {
        Err("invalid B-spline degree or multiplicity".into())
    }
}

fn ellipse(f: &Frame, major: f64, minor: f64, a: P, b: P, same: bool, closed: bool) -> R<Vec<P>> {
    if !major.is_finite() || !minor.is_finite() || major <= 0. || minor <= 0. {
        return Err("invalid curve radius".into());
    }
    let at = |t: f64| -> P {
        let (s, c) = t.sin_cos();
        std::array::from_fn(|i| f.origin[i] + major * c * f.x[i] + minor * s * f.y[i])
    };
    let angle = |p| -> R<f64> {
        let d = delta(p, f.origin);
        let t = (dot(d, f.y) / minor).atan2(dot(d, f.x) / major);
        let closest = delta(at(t), p);
        // CAD tolerances scale with the radius, not the world origin.
        let tol = 1.0e-7_f64 * major.max(minor).max(1.);
        if dot(closest, closest) > tol * tol {
            return Err("arc endpoint is off the STEP curve".into());
        }
        Ok(t)
    };
    let t0 = angle(a)?;
    let t1 = angle(b)?;
    let dir = if same { 1. } else { -1. };
    let span = if closed {
        TAU
    } else {
        ((t1 - t0) * dir).rem_euclid(TAU)
    };
    if span <= 1.0e-13_f64 {
        return Err("ambiguous zero-length STEP arc".into());
    }
    let steps = (span / TAU * CIRCLE_SEGMENTS - 1.0e-12_f64).ceil().max(1.) as usize;
    let mut v = Vec::with_capacity(steps + 1);
    v.push(a);
    v.extend((1..steps).map(|n| at(t0 + dir * span * n as f64 / steps as f64)));
    v.push(b);
    Ok(v)
}

/// De Boor evaluation in a nonempty knot span.
fn spline_point(points: &[P], weights: &[f64], degree: usize, k: &[f64], span: usize, t: f64) -> P {
    let mut d = [[0.; 4]; 17];
    for (i, h) in d[..=degree].iter_mut().enumerate() {
        let index = span - degree + i;
        let w = weights[index];
        let [x, y, z] = points[index];
        *h = [x * w, y * w, z * w, w];
    }
    for r in 1..=degree {
        for i in (r..=degree).rev() {
            let l = span - degree + i;
            let w = (t - k[l]) / (k[l + degree + 1 - r] - k[l]);
            for axis in 0..4 {
                d[i][axis] = (1. - w) * d[i - 1][axis] + w * d[i][axis];
            }
        }
    }
    let [x, y, z, w] = d[degree];
    [x / w, y / w, z / w]
}

// Recover a trim parameter from its 3D vertex. Search each knot span,
// using a coordinate we can prove monotonic there from the derivative
// control points. When no coordinate qualifies, the convex hull can
// exclude the vertex; otherwise refuse to guess which branch is meant.
fn spline_parameter(points: &[P], weights: &[f64], degree: usize, k: &[f64], p: P) -> R<f64> {
    let mut parameters: Vec<f64> = Vec::new();
    for span in degree..points.len() {
        let (lo, hi) = (k[span], k[span + 1]);
        if lo == hi {
            continue;
        }
        let control = &points[span - degree..=span];
        let endpoints = [
            spline_point(points, weights, degree, k, span, lo),
            spline_point(points, weights, degree, k, span, hi),
        ];
        let near_trim = |q| {
            let d = delta(q, p);
            dot(d, d) <= 1.0e-12
        };
        let mut axis = None;
        let mut range = 0.;
        let mut excluded = false;
        for a in 0..3 {
            let min = control.iter().map(|q| q[a]).fold(f64::INFINITY, f64::min);
            let max = control
                .iter()
                .map(|q| q[a])
                .fold(f64::NEG_INFINITY, f64::max);
            if p[a] < min - 1.0e-6 || p[a] > max + 1.0e-6 {
                excluded = true;
                break;
            }
            let spread = (endpoints[1][a] - endpoints[0][a]).abs();
            let increasing = endpoints[1][a] > endpoints[0][a];
            if spread > range
                && control.windows(2).all(|q| {
                    if increasing {
                        q[0][a] <= q[1][a]
                    } else {
                        q[0][a] >= q[1][a]
                    }
                })
            {
                range = spread;
                axis = Some(a);
            }
        }
        if excluded {
            continue;
        }
        let Some(a) = axis else {
            return Err("nonmonotonic STEP B-spline trim has no unique parameter".into());
        };
        let (v0, v1) = (endpoints[0][a], endpoints[1][a]);
        let increasing = v1 > v0;
        if p[a] < v0.min(v1) || p[a] > v0.max(v1) {
            // Out-of-span projection can only match an endpoint.
            // Use stricter tolerance here to avoid false matches from adjacent intervals.
            if near(endpoints[0], p) {
                parameters.push(lo);
            }
            if near(endpoints[1], p) {
                parameters.push(hi);
            }
            continue;
        }
        let mut left = lo;
        let mut right = hi;
        for _ in 0..48 {
            let t = left.midpoint(right);
            if (spline_point(points, weights, degree, k, span, t)[a] < p[a]) == increasing {
                left = t;
            } else {
                right = t;
            }
        }
        let t = left.midpoint(right);
        if near_trim(spline_point(points, weights, degree, k, span, t)) {
            parameters.push(t);
        }
    }
    parameters.dedup_by(|a, b| (*a - *b).abs() <= (1.0 + a.abs().max(b.abs())) * 1.0e-13);
    match parameters.as_slice() {
        [t] => Ok(*t),
        [] => Err("trim vertex does not lie on the STEP B-spline".into()),
        _ => Err("ambiguous STEP B-spline trim; multiple parameters match its vertex".into()),
    }
}

#[cfg(test)]
fn spline(
    points: &[P],
    degree: usize,
    knots: &[f64],
    mult: &[usize],
    trim: Option<[P; 2]>,
) -> R<Vec<P>> {
    rational_curve(points, &vec![1.; points.len()], degree, knots, mult, trim)
}
fn rational_curve(
    points: &[P],
    weights: &[f64],
    degree: usize,
    knots: &[f64],
    mult: &[usize],
    trim: Option<[P; 2]>,
) -> R<Vec<P>> {
    if weights.len() != points.len()
        || weights.iter().any(|w| !w.is_finite() || *w <= 0.)
        || degree == 0
        || degree > 16
        || points.len() <= degree
        || points.len() > 2048
        || knots.len() < 2
        || knots.len() != mult.len()
        || knots.iter().any(|x| !x.is_finite())
        || !knots.windows(2).all(|p| p[0] < p[1])
        || mult.iter().any(|&m| m == 0 || m > degree + 1)
        || mult.iter().sum::<usize>() != points.len() + degree + 1
    {
        return Err("invalid STEP B-spline knot vector".into());
    }
    if mult[0] != degree + 1
        || mult[mult.len() - 1] != degree + 1
        || mult[1..mult.len() - 1].iter().any(|&m| m > degree)
    {
        return Err("periodic, unclamped or discontinuous STEP B-spline not supported".into());
    }
    let k: Vec<f64> = knots
        .iter()
        .zip(mult)
        .flat_map(|(&x, &m)| std::iter::repeat_n(x, m))
        .collect();
    let mut first = knots[0];
    let mut last = knots[knots.len() - 1];
    if let Some([a, b]) = trim {
        if !near(a, points[0]) {
            first = spline_parameter(points, weights, degree, &k, a)?;
        }
        if !near(b, points[points.len() - 1]) {
            last = spline_parameter(points, weights, degree, &k, b)?;
        }
        if first >= last {
            return Err("reversed or zero-length STEP B-spline trim".into());
        }
    }
    let subdivisions = if degree == 1 { 1 } else { (degree * 4).max(8) };
    let mut out = Vec::new();
    for span in degree..points.len() {
        let a = k[span].max(first);
        let b = k[span + 1].min(last);
        if a >= b {
            continue;
        }
        for j in if out.is_empty() { 0 } else { 1 }..=subdivisions {
            let t = if j == subdivisions {
                b
            } else {
                a + (b - a) * j as f64 / subdivisions as f64
            };
            let point = spline_point(points, weights, degree, &k, span, t);
            if out.len() >= MAX_RING || point.iter().any(|x| !x.is_finite()) {
                return Err("STEP spline exceeds numeric or mesh limits".into());
            }
            out.push(point);
        }
    }
    if out.len() < 2 {
        return Err("STEP B-spline trim has no geometry".into());
    }
    if let Some([a, b]) = trim {
        let n = out.len() - 1;
        out[0] = a;
        out[n] = b;
    }
    Ok(out)
}

impl Db {
    pub(super) fn ring(&self, id: u32) -> R<Vec<P>> {
        let ring = self.get(id)?;
        let items = ring.arg(1)?.list()?;
        if items.is_empty() || items.len() > MAX_RING {
            return Err("empty or oversized STEP loop".into());
        }
        match ring.kind.as_str() {
            "POLY_LOOP" => {
                let mut pts: Vec<P> = items
                    .iter()
                    .map(|p| self.point(p.id()?))
                    .collect::<R<_>>()?;
                if pts.len() > 1 && near(pts[0], pts[pts.len() - 1]) {
                    pts.pop();
                }
                if pts.len() < 3 {
                    return Err("degenerate STEP poly loop".into());
                }
                Ok(pts)
            }
            "EDGE_LOOP" => {
                let mut pts: Vec<P> = Vec::new();
                for item in items {
                    let oriented = self.get(item.id()?)?;
                    if oriented.kind != "ORIENTED_EDGE" {
                        return Err("expected ORIENTED_EDGE".into());
                    }
                    let edge_id = oriented.arg(3)?.id()?;
                    let edge = self.get(edge_id)?;
                    if edge.kind != "EDGE_CURVE" {
                        return Err(format!("expected EDGE_CURVE at #{edge_id}"));
                    }
                    let mut chain = self
                        .edge_points(edge)
                        .map_err(|msg| format!("edge #{edge_id}: {msg}"))?;
                    if !oriented.arg(4)?.flag()? {
                        chain.reverse();
                    }
                    if let Some(&last) = pts.last() {
                        if !near(last, chain[0]) {
                            return Err(format!("disconnected STEP loop #{id}"));
                        }
                        pts.pop();
                    }
                    if pts.len() + chain.len() > MAX_RING {
                        return Err("STEP loop exceeds vertex limit".into());
                    }
                    pts.extend(chain);
                }
                let last = pts.pop().ok_or("empty edge loop")?;
                if pts.len() < 3 || !near(pts[0], last) {
                    return Err(format!("open or degenerate STEP loop #{id}"));
                }
                Ok(pts)
            }
            other => Err(format!("unsupported STEP face loop: {other}")),
        }
    }
    fn edge_points(&self, edge: &Ent) -> R<Vec<P>> {
        let vertex = |id| -> R<P> {
            let v = self.get(id)?;
            if v.kind != "VERTEX_POINT" {
                return Err("expected VERTEX_POINT".into());
            }
            self.point(v.arg(1)?.id()?)
        };
        let aid = edge.arg(1)?.id()?;
        let bid = edge.arg(2)?.id()?;
        let a = vertex(aid)?;
        let b = vertex(bid)?;
        let same = edge.arg(4)?.flag()?;
        let mut geom = self.get(edge.arg(3)?.id()?)?;
        if matches!(geom.kind.as_str(), "SURFACE_CURVE" | "SEAM_CURVE") {
            // The other entries are *2D curves in surface parameter space*.
            geom = self.get(geom.arg(1)?.id()?)?;
        }
        match geom.kind.as_str() {
            "LINE" => {
                if near(a, b) {
                    return Err("degenerate line".into());
                }
                let origin = self.point(geom.arg(1)?.id()?)?;
                let vector = self.get(geom.arg(2)?.id()?)?;
                if vector.kind != "VECTOR" || vector.arg(2)?.num()? <= 0. {
                    return Err("invalid STEP line vector".into());
                }
                let d = self.point(vector.arg(1)?.id()?)?;
                let n = dot(d, d);
                if n < 1.0e-20_f64 || !n.is_finite() {
                    return Err("invalid STEP line direction".into());
                }
                for p in [a, b] {
                    let rel = delta(p, origin);
                    let t = dot(rel, d) / n;
                    let dev: P = std::array::from_fn(|i| rel[i] - t * d[i]);
                    if dot(dev, dev) > 1.0e-14_f64 * dot(rel, rel).max(1.) {
                        return Err("line endpoints are off their STEP curve".into());
                    }
                }
                Ok(vec![a, b])
            }
            "CIRCLE" | "ELLIPSE" => {
                let frame = self.frame(geom.arg(1)?.id()?)?;
                let major = geom.arg(2)?.num()?;
                let minor = if geom.kind == "CIRCLE" {
                    major
                } else {
                    geom.arg(3)?.num()?
                };
                ellipse(&frame, major, minor, a, b, same, aid == bid || near(a, b))
            }
            _ if geom.component("B_SPLINE_CURVE_WITH_KNOTS").is_some()
                || geom.component("BEZIER_CURVE").is_some() =>
            {
                let offset = usize::from(!geom.kind.is_empty());
                let base = if offset == 0 {
                    geom.component("B_SPLINE_CURVE")
                        .ok_or("Missing STEP curve basis")?
                } else {
                    geom
                };
                let degree = uint(base.arg(offset)?.num()?, 16)?;
                let ctrl = base.arg(offset + 1)?.list()?;
                if ctrl.len() > 2048 {
                    return Err("STEP B-spline control-point limit".into());
                }
                let pts: Vec<_> = ctrl.iter().map(|p| self.point(p.id()?)).collect::<R<_>>()?;
                let weights = if let Some(w) = geom.component("RATIONAL_B_SPLINE_CURVE") {
                    w.arg(0)?
                        .list()?
                        .iter()
                        .map(|v| v.num())
                        .collect::<R<Vec<_>>>()?
                } else {
                    vec![1.; pts.len()]
                };
                let (mult, knots) = if let Some(k) = geom.component("B_SPLINE_CURVE_WITH_KNOTS") {
                    let start = 6 * offset;
                    (
                        k.arg(start)?
                            .list()?
                            .iter()
                            .map(|m| uint(m.num()?, degree + 1))
                            .collect::<R<Vec<_>>>()?,
                        k.arg(start + 1)?
                            .list()?
                            .iter()
                            .map(|x| x.num())
                            .collect::<R<Vec<_>>>()?,
                    )
                } else {
                    (vec![degree + 1; 2], vec![0., 1.])
                };
                let mut v = rational_curve(
                    &pts,
                    &weights,
                    degree,
                    &knots,
                    &mult,
                    Some(if same { [a, b] } else { [b, a] }),
                )?;
                if !same {
                    v.reverse();
                }
                Ok(v)
            }
            kind => Err(format!("unsupported bounded STEP curve: {kind}")),
        }
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    #[test]
    fn de_boor_evaluates_bezier_and_multi_span() {
        let p = spline(
            &[[0., 0., 0.], [1., 2., 0.], [2., 0., 0.]],
            2,
            &[0., 1.],
            &[3, 3],
            None,
        )
        .unwrap();
        assert_eq!(p[4], [1., 1., 0.]);
        let q = spline(
            &[[0., 0., 0.], [2., 1., 0.], [5., -3., 0.]],
            1,
            &[0., 0.2, 1.],
            &[2, 1, 2],
            None,
        )
        .unwrap();
        assert_eq!(q, [[0., 0., 0.], [2., 1., 0.], [5., -3., 0.]]);
        assert!(spline(&[[0.; 3]; 3], 2, &[0., 1., 2.], &[2, 2, 2], None).is_err());
    }
    #[test]
    fn spline_trim_follows_curve_and_rejects_an_ambiguous_or_off_curve_trim() {
        let p = [[0., 0., 0.], [1., 2., 0.], [2., 0., 0.]];
        let a = [0.4, 0.64, 0.];
        let b = [1.2, 0.96, 0.];
        let s = spline(&p, 2, &[0., 1.], &[3, 3], Some([a, b])).unwrap();
        assert_eq!(*s.first().unwrap(), a);
        assert!(near(s[4], [0.8, 0.96, 0.]));
        assert_eq!(*s.last().unwrap(), b);
        assert!(spline(&p, 2, &[0., 1.], &[3, 3], Some([[0.4, 0.5, 0.], b])).is_err());
        assert!(
            spline(
                &[[0., 0., 0.], [1., 0., 0.], [0., 0., 0.]],
                2,
                &[0., 1.],
                &[3, 3],
                Some([[0.25, 0., 0.], [0.4, 0., 0.]])
            )
            .is_err()
        );
    }
    #[test]
    fn reversed_arc_takes_long_route_and_meets_its_trim() {
        let f = Frame {
            origin: [0.; 3],
            x: [1., 0., 0.],
            y: [0., 1., 0.],
            z: [0., 0., 1.],
        };
        let a = [1., 0., 0.];
        let b = [0., 1., 0.];
        let long = ellipse(&f, 1., 1., a, b, false, false).unwrap();
        let short = ellipse(&f, 1., 1., a, b, true, false).unwrap();
        assert_eq!(long.len(), 49);
        assert_eq!(short.len(), 17);
        assert!(near(long[16], [0., -1., 0.]));
        assert_eq!(long[48], b);
        assert!(ellipse(&f, 1., 1., [2., 0., 0.], b, true, false).is_err());
    }

    #[test]
    fn rational_quarter_circle_is_not_a_polynomial_approximation() {
        let ctrl = [[1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let curve = rational_curve(
            &ctrl,
            &[1., q, 1.],
            2,
            &[0., 1.],
            &[3, 3],
            Some([[q, q, 0.], ctrl[2]]),
        )
        .unwrap();
        assert!(curve.iter().all(|&p| (dot(p, p) - 1.).abs() < 1e-10));
        assert!(rational_curve(&ctrl, &[1., -1., 1.], 2, &[0., 1.], &[3, 3], None).is_err());
    }
}
