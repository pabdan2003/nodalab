// SPDX-License-Identifier: MIT
//! Preview tessellation of trimmed STEP faces in their intrinsic coordinates.
//! Designed for rendering, not for CAD operations. No external geometry kernel.
use std::f64::consts::TAU;

type P = [f64; 3];
type Uv = [f64; 2];
type Tri = [P; 3];
const TURN_STEP: f64 = TAU / 64.;
const MAX_TRIANGLES: usize = 250_000;
const MAX_INPUT: usize = 20_000;

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub origin: P,
    pub x: P,
    pub y: P,
    pub z: P,
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Surface {
    Plane,
    Cylinder(Frame, f64),
    Cone(Frame, f64, f64),
    Torus(Frame, f64, f64),
    Sphere(Frame, f64),
    Extrusion(P),
}

fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: P, k: f64) -> P {
    a.map(|v| v * k)
}
fn dot(a: P, b: P) -> f64 {
    a.into_iter().zip(b).map(|(i, j)| i * j).sum()
}
fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: P) -> Result<P, String> {
    let n = dot(a, a).sqrt();
    if !n.is_finite() || n <= 1e-15 {
        return Err("Degenerate STEP surface frame".into());
    }
    Ok(mul(a, 1. / n))
}
impl Frame {
    fn local(&self, p: P) -> P {
        let v = sub(p, self.origin);
        [dot(v, self.x), dot(v, self.y), dot(v, self.z)]
    }
    fn world(&self, [x, y, z]: P) -> P {
        add(
            self.origin,
            add(mul(self.x, x), add(mul(self.y, y), mul(self.z, z))),
        )
    }
}
fn area(ring: &[Uv]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        * 0.5
}
fn planar_frame(rings: &[Vec<P>]) -> Result<Frame, String> {
    let origin = rings[0][0];
    let mut largest = [0.; 3];
    for ring in rings {
        let base = ring[0];
        let n = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .fold([0.; 3], |s, (&a, &b)| {
                add(s, cross(sub(a, base), sub(b, base)))
            });
        if dot(n, n) > dot(largest, largest) {
            largest = n
        }
    }
    let z = unit(largest)?;
    let i = (0..3)
        .min_by(|&a, &b| z[a].abs().total_cmp(&z[b].abs()))
        .unwrap();
    let mut basis = [0.; 3];
    basis[i] = 1.;
    let x = unit(cross(basis, z))?;
    let y = cross(z, x);
    Ok(Frame { origin, x, y, z })
}
#[derive(Clone, Copy)]
enum Chart<'a> {
    Spline(&'a super::splines::Patch),
    Plane(Frame),
    Cylinder(Frame, f64),
    Cone(Frame, f64, f64),
    Torus(Frame, f64, f64),
    Sphere(Frame, f64),
}
impl Chart<'_> {
    fn uv(self, p: P) -> Uv {
        match self {
            Self::Spline(_) => unreachable!("batch inverse projection"),
            Self::Plane(f) => {
                let [x, y, _] = f.local(p);
                [x, y]
            }
            Self::Cylinder(f, _) | Self::Cone(f, _, _) => {
                let [x, y, z] = f.local(p);
                [y.atan2(x), z]
            }
            Self::Sphere(f, _) => {
                let [x, y, z] = f.local(p);
                let r = x.hypot(y).hypot(z);
                [x / (r + z), y / (r + z)]
            }
            Self::Torus(f, r, _) => {
                let [x, y, z] = f.local(p);
                [y.atan2(x), z.atan2(x.hypot(y) - r)]
            }
        }
    }
    fn xyz(self, [u, v]: Uv) -> P {
        match self {
            Self::Spline(patch) => patch.xyz([u, v]),
            Self::Plane(f) => f.world([u, v, 0.]),
            Self::Cylinder(f, r) => f.world([u.cos() * r, u.sin() * r, v]),
            Self::Cone(f, r, a) => {
                let radius = r + v * a.tan();
                f.world([u.cos() * radius, u.sin() * radius, v])
            }
            Self::Sphere(f, r) => {
                let d = u * u + v * v;
                let k = r / (1. + d);
                f.world([2. * u * k, 2. * v * k, (1. - d) * k])
            }
            Self::Torus(f, r, t) => {
                let radius = r + t * v.cos();
                f.world([u.cos() * radius, u.sin() * radius, t * v.sin()])
            }
        }
    }
    fn periods(self) -> [bool; 2] {
        [
            !matches!(self, Self::Plane(_) | Self::Sphere(..) | Self::Spline(_)),
            matches!(self, Self::Torus(..)),
        ]
    }
}
fn near_turn(a: f64, reference: f64) -> f64 {
    a + TAU * ((reference - a) / TAU).round()
}
fn unwrap(ring: &mut [Uv], periods: [bool; 2]) -> Result<(), String> {
    for d in 0..2 {
        if !periods[d] {
            continue;
        }
        for i in 1..ring.len() {
            ring[i][d] = near_turn(ring[i][d], ring[i - 1][d]);
        }
        // A winding trim with no seam is not an ordinary closed planar polygon.
        if (near_turn(ring[0][d], ring.last().unwrap()[d]) - ring[0][d]).abs() > 1e-7 {
            return Err("STEP periodic face without a closing seam is not supported".into());
        }
    }
    Ok(())
}
fn push(out: &mut Vec<Tri>, mut tri: Tri, reverse: bool) -> Result<(), String> {
    if out.len() >= MAX_TRIANGLES {
        return Err("STEP face triangle budget exceeded".into());
    }
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    if dot(n, n) > 1e-28 {
        if reverse {
            tri.swap(1, 2)
        }
        out.push(tri);
    }
    Ok(())
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn line_y([a, b]: [Uv; 2], x: f64) -> f64 {
    lerp(a[1], b[1], (x - a[0]) / (b[0] - a[0]))
}

// Split a face at the projected vertices and use even/odd fill for each slab.
// Holes remain holes, including on a face trimmed by multiple disjoint contours.
// Subdivide angular coordinates independently so a whole cylinder never turns
// into a pair of triangles stretched through its axis.
fn strips(chart: Chart, rings: &[Vec<Uv>], reverse: bool) -> Result<Vec<Tri>, String> {
    let mut xs: Vec<f64> = rings.iter().flatten().map(|p| p[0]).collect();
    if let Chart::Spline(patch) = chart {
        xs.extend_from_slice(&patch.grid[0]);
        // Split at every trim / V-grid crossing. Otherwise rescaling the grid
        // separately inside each trimmed strip moves sharp internal knots.
        for ring in rings {
            for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let ys = &patch.grid[1];
                let start = ys.partition_point(|&y| y <= a[1].min(b[1]));
                let end = ys.partition_point(|&y| y < a[1].max(b[1]));
                if start >= end || a[0] == b[0] {
                    continue;
                }
                if xs.len() + end - start > 100_000 {
                    return Err("STEP trim grid budget exceeded".into());
                }
                for y in &ys[start..end] {
                    xs.push(lerp(a[0], b[0], (y - a[1]) / (b[1] - a[1])));
                }
            }
        }
    }
    let sphere = matches!(chart, Chart::Sphere(..));
    // Project the chosen sphere pole into an ordinary point; sample it exactly
    // whenever the trim crosses it instead of losing the dome apex.
    if sphere && xs.iter().any(|x| *x < 0.) && xs.iter().any(|x| *x > 0.) {
        xs.push(0.);
    }
    let sphere_ny = if sphere {
        let (lo, hi) = rings
            .iter()
            .flatten()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
        // Stereographic chord speed is bounded by twice the sphere radius.
        ((2. * (hi - lo) / TURN_STEP).ceil().max(1.) as usize).div_ceil(2) * 2
    } else {
        1
    };
    xs.sort_by(f64::total_cmp);
    let eps = 1e-11 * (xs.last().unwrap() - xs[0]).abs().max(1.);
    xs.dedup_by(|a, b| (*a - *b).abs() < eps);
    let mut edges = vec![];
    for ring in rings {
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if (a[0] - b[0]).abs() > eps {
                edges.push([a, b])
            }
        }
    }
    if xs.len().saturating_mul(edges.len()) > 24_000_000 {
        return Err("STEP trim complexity budget exceeded".into());
    }
    let mut out = vec![];
    let [period_u, period_v] = chart.periods();
    let mut active = Vec::new();
    let mut cells = 0usize;
    for pair in xs.windows(2) {
        let [left, right] = [pair[0], pair[1]];
        let mid = (left + right) * 0.5;
        active.clear();
        active.extend(
            edges
                .iter()
                .copied()
                .filter(|[a, b]| (a[0] < mid) != (b[0] < mid)),
        );
        active.sort_by(|a, b| line_y(*a, mid).total_cmp(&line_y(*b, mid)));
        if active.len() % 2 != 0 {
            return Err("Unclosed trimming contour in STEP face".into());
        }
        let nx = if period_u || sphere {
            let step = if sphere { TURN_STEP * 0.5 } else { TURN_STEP };
            ((right - left) / step - 1e-9).ceil().max(1.) as usize
        } else {
            1
        };
        if nx > 4096 {
            return Err("Oversized periodic STEP trim".into());
        }
        for lines in active.chunks_exact(2) {
            let (bottom, top) = (lines[0], lines[1]);
            for i in 0..nx {
                let x0 = lerp(left, right, i as f64 / nx as f64);
                let x1 = lerp(left, right, (i + 1) as f64 / nx as f64);
                let (b0, t0) = (line_y(bottom, x0), line_y(top, x0));
                let (b1, t1) = (line_y(bottom, x1), line_y(top, x1));
                let mut grid = None;
                let ny = if let Chart::Spline(patch) = chart {
                    let ys = &patch.grid[1];
                    let start = ys.partition_point(|&y| y <= b0.min(b1)).saturating_sub(1);
                    let end = ys.partition_point(|&y| y < t0.max(t1)).min(ys.len() - 1);
                    if start >= end {
                        continue;
                    }
                    grid = Some(&ys[start..=end]);
                    end - start
                } else if sphere {
                    sphere_ny
                } else if period_v {
                    ((t0 - b0).abs().max((t1 - b1).abs()) / TURN_STEP - 1e-9)
                        .ceil()
                        .max(1.) as usize
                } else {
                    1
                };
                if ny > 4096 {
                    return Err("Oversized periodic STEP trim".into());
                }
                cells += ny;
                if cells > MAX_TRIANGLES {
                    return Err("STEP tessellation budget exceeded".into());
                }
                let row = |j: usize, lo: f64, hi: f64| {
                    if let Some(ys) = grid {
                        ys[j].max(lo).min(hi)
                    } else {
                        lerp(lo, hi, j as f64 / ny as f64)
                    }
                };
                for j in 0..ny {
                    let p = [
                        chart.xyz([x0, row(j, b0, t0)]),
                        chart.xyz([x1, row(j, b1, t1)]),
                        chart.xyz([x1, row(j + 1, b1, t1)]),
                        chart.xyz([x0, row(j + 1, b0, t0)]),
                    ];
                    push(&mut out, [p[0], p[1], p[2]], reverse)?;
                    push(&mut out, [p[0], p[2], p[3]], reverse)?;
                }
            }
        }
    }
    Ok(out)
}

// For a side of a linear sweep, the two boundary rails are translations of
// each other. Generate the ruled surface only after verifying this at samples;
// a more general trim is reported rather than guessed.
fn extrusion(dir: P, rings: &[Vec<P>]) -> Result<Vec<Tri>, String> {
    let missing = || "Unsupported non-prismatic trim on STEP linear extrusion".to_owned();
    if rings.len() != 1 {
        return Err(missing());
    }
    let dir = unit(dir)?;
    let ring = &rings[0];
    let p0 = ring[0];
    let heights: Vec<_> = ring.iter().map(|&p| dot(sub(p, p0), dir)).collect();
    let lo = heights.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = hi - lo;
    let eps = 1e-7 * span.max(1.);
    if span <= eps
        || heights
            .iter()
            .any(|&z| (z - lo).abs() > eps && (z - hi).abs() > eps)
    {
        return Err(missing());
    }
    let n = ring.len();
    let start = (0..n)
        .find(|&i| (heights[i] - lo).abs() <= eps && (heights[(i + n - 1) % n] - hi).abs() <= eps)
        .ok_or_else(missing)?;
    let seq: Vec<_> = (0..n).map(|j| (start + j) % n).collect();
    let cut = seq
        .iter()
        .position(|&i| (heights[i] - hi).abs() <= eps)
        .ok_or_else(missing)?;
    if cut < 2 || n - cut < 2 || seq[cut..].iter().any(|&i| (heights[i] - hi).abs() > eps) {
        return Err(missing());
    }
    let lower: Vec<_> = seq[..cut].iter().map(|&i| ring[i]).collect();
    let delta = mul(dir, span);
    let upper: Vec<_> = seq[cut..].iter().rev().map(|&i| ring[i]).collect();
    // Curves with differently sampled opposite rails: compare by arclength.
    let length_table = |r: &[P]| {
        let mut a = vec![0.];
        for x in r.windows(2) {
            let d = sub(x[1], x[0]);
            a.push(a.last().unwrap() + dot(d, d).sqrt());
        }
        a
    };
    let ll = length_table(&lower);
    let ul = length_table(&upper);
    let total = *ll.last().unwrap();
    let total2 = *ul.last().unwrap();
    if total <= eps || (total - total2).abs() > 1e-5 * total.max(1.) {
        return Err(missing());
    }
    let mut ts: Vec<_> = ll
        .iter()
        .map(|s| s / total)
        .chain(ul.iter().map(|s| s / total2))
        .collect();
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-11);
    let sample = |r: &[P], a: &[f64], s: f64| {
        let i = a.partition_point(|&x| x < s).clamp(1, r.len() - 1);
        let t = (s - a[i - 1]) / (a[i] - a[i - 1]).max(1e-20);
        add(r[i - 1], mul(sub(r[i], r[i - 1]), t.clamp(0., 1.)))
    };
    let mut prev: Option<[P; 2]> = None;
    let mut out = vec![];
    for t in ts {
        let a = sample(&lower, &ll, t * total);
        let b = sample(&upper, &ul, t * total2);
        let d = sub(add(a, delta), b);
        if dot(d, d).sqrt() > 1e-5 * span.max(total).max(1.) {
            return Err(missing());
        }
        if let Some([c, d]) = prev {
            push(&mut out, [c, a, b], false)?;
            push(&mut out, [c, b, d], false)?;
        }
        prev = Some([a, b]);
    }
    Ok(out)
}

// A STEP sphere uses longitude around its frame axis, but longitude is undefined
// at both poles. The oriented surface area vector gives a pole near the
// trimmed patch. Stereographic projection from the opposite point avoids any
// parametric seam through it; we verify that the trim still has the requested sense.
fn sphere_frame(f: Frame, r: f64, loops: &[Vec<P>], same_sense: bool) -> Result<Frame, String> {
    if !r.is_finite() || r <= 0. {
        return Err("Invalid STEP spherical radius".into());
    }
    let mut n = [0.; 3];
    for ring in loops {
        for (&p, &q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let a = mul(sub(p, f.origin), 1. / r);
            let b = mul(sub(q, f.origin), 1. / r);
            let axb = cross(a, b);
            let sin = dot(axb, axb).sqrt();
            let angle = sin.atan2(dot(a, b));
            if sin > 1e-14 {
                n = add(n, mul(axb, angle / sin));
            }
        }
    }
    let z = unit(mul(n, if same_sense { 1. } else { -1. }))
        .map_err(|_| "Ambiguous STEP spherical trim".to_owned())?;
    // Pathological faces reaching near the projection singularity need multiple
    // charts (e.g. a single face covering a nearly complete sphere).
    if loops
        .iter()
        .flatten()
        .any(|&p| dot(sub(p, f.origin), z) < -0.875 * r)
    {
        return Err("STEP spherical trim reaches beyond supported projection".into());
    }
    let basis = [f.x, f.y, f.z]
        .into_iter()
        .min_by(|a, b| dot(*a, z).abs().total_cmp(&dot(*b, z).abs()))
        .unwrap();
    let x = unit(cross(basis, z))?;
    let y = cross(z, x);
    Ok(Frame {
        origin: f.origin,
        x,
        y,
        z,
    })
}

#[cfg(test)]
fn tessellate(surface: &Surface, loops: &[Vec<P>]) -> Result<Vec<Tri>, String> {
    tessellate_oriented(surface, loops, true)
}

pub(super) fn tessellate_patch(
    patch: &super::splines::Patch,
    loops: &[Vec<P>],
    same_sense: bool,
) -> Result<Vec<Tri>, String> {
    if loops.is_empty()
        || loops.iter().any(|r| r.len() < 3)
        || loops.iter().map(Vec::len).sum::<usize>() > MAX_INPUT
    {
        return Err("Invalid STEP patch boundary".into());
    }
    let rings = patch.project(loops)?;
    let tris = strips(Chart::Spline(patch), &rings, !same_sense)?;
    if tris.is_empty() {
        return Err("Degenerate STEP spline trim".into());
    }
    Ok(tris)
}

pub(super) fn tessellate_oriented(
    surface: &Surface,
    loops: &[Vec<P>],
    same_sense: bool,
) -> Result<Vec<Tri>, String> {
    if loops.is_empty()
        || loops.iter().any(|r| r.len() < 3)
        || loops.iter().map(Vec::len).sum::<usize>() > MAX_INPUT
        || loops.iter().flatten().flatten().any(|c| !c.is_finite())
    {
        return Err("Empty, invalid or oversized STEP face boundary".into());
    }
    let chart = match *surface {
        Surface::Plane => Chart::Plane(planar_frame(loops)?),
        Surface::Cylinder(f, r) => Chart::Cylinder(f, r),
        Surface::Cone(f, r, a) => Chart::Cone(f, r, a),
        Surface::Torus(f, r, t) => Chart::Torus(f, r, t),
        Surface::Sphere(f, r) => Chart::Sphere(sphere_frame(f, r, loops, same_sense)?, r),
        Surface::Extrusion(d) => return extrusion(d, loops),
    };
    let mut rings = vec![];
    for ring in loops {
        let mut uv = ring.iter().map(|&p| chart.uv(p)).collect::<Vec<_>>();
        for (&p, &q) in ring.iter().zip(&uv) {
            let d = sub(p, chart.xyz(q));
            let tolerance = 1e-6 * (1. + dot(sub(p, ring[0]), sub(p, ring[0])).sqrt());
            if !dot(d, d).is_finite() || dot(d, d) > tolerance * tolerance {
                return Err("Boundary does not lie on supported STEP surface".into());
            }
        }
        unwrap(&mut uv, chart.periods())?;
        rings.push(uv);
    }
    // Largest contour is the exterior regardless of file order.
    let outer = (0..rings.len())
        .max_by(|&a, &b| area(&rings[a]).abs().total_cmp(&area(&rings[b]).abs()))
        .unwrap();
    let reverse = area(&rings[outer]) < 0.;
    if matches!(chart, Chart::Sphere(..)) && reverse == same_sense {
        return Err("STEP spherical boundary orientation is ambiguous in the projection".into());
    }
    if rings.len() > 1 {
        let center = |r: &[Uv], d: usize| {
            let (min, max) = r
                .iter()
                .map(|p| p[d])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                    (a.min(x), b.max(x))
                });
            (min + max) * 0.5
        };
        for (d, is_periodic) in chart.periods().into_iter().enumerate() {
            if !is_periodic {
                continue;
            }
            let anchor = center(&rings[outer], d);
            for ring in &mut rings {
                let c = center(ring, d);
                let shift = near_turn(c, anchor) - c;
                for p in ring {
                    p[d] += shift;
                }
            }
        }
    }
    let tris = strips(chart, &rings, reverse)?;
    if tris.is_empty() {
        return Err("Degenerate STEP face produced no triangles".into());
    }
    Ok(tris)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame() -> Frame {
        Frame {
            origin: [0.; 3],
            x: [1., 0., 0.],
            y: [0., 1., 0.],
            z: [0., 0., 1.],
        }
    }
    #[test]
    fn flat_face_preserves_hole_and_area() {
        let rect = |l: f64, h: f64| vec![[l, l, 2.], [h, l, 2.], [h, h, 2.], [l, h, 2.]];
        let triangles = tessellate(&Surface::Plane, &[rect(0., 4.), rect(1., 3.)]).unwrap();
        let area: f64 = triangles
            .iter()
            .map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] / 2.)
            .sum();
        assert!((area - 12.).abs() < 1e-10);
        for [a, b, c] in triangles {
            let [x, y, _] = mul(add(a, add(b, c)), 1. / 3.);
            assert!(!(1. < x && x < 3. && 1. < y && y < 3.));
        }
    }
    #[test]
    fn periodic_surfaces_follow_analytic_shape_and_keep_seam() {
        for (surface, chart, v0, v1) in [
            (
                Surface::Cylinder(frame(), 2.),
                Chart::Cylinder(frame(), 2.),
                -1.,
                2.,
            ),
            (
                Surface::Cone(frame(), 2., 0.3),
                Chart::Cone(frame(), 2., 0.3),
                0.,
                1.,
            ),
            (
                Surface::Torus(frame(), 2., 0.4),
                Chart::Torus(frame(), 2., 0.4),
                0.,
                1.3,
            ),
        ] {
            let mut ring = vec![];
            for i in 0..=64 {
                ring.push(chart.xyz([i as f64 * TURN_STEP, v0]));
            }
            for i in (0..=64).rev() {
                ring.push(chart.xyz([i as f64 * TURN_STEP, v1]));
            }
            let tris = tessellate(&surface, &[ring]).unwrap();
            assert!(tris.len() >= 128);
            for p in tris.into_iter().flatten() {
                let q = chart.xyz(chart.uv(p));
                assert!(dot(sub(p, q), sub(p, q)) < 1e-15);
            }
        }
    }
    #[test]
    fn toroidal_elbow_wraps_minor_axis_and_interpolates_major_sector() {
        let chart = Chart::Torus(frame(), 0.45, 0.275);
        let mut uv: Vec<Uv> = (0..=64).map(|i| [0., i as f64 * TURN_STEP]).collect();
        uv.extend((1..=16).map(|i| [i as f64 * TURN_STEP, TAU]));
        uv.extend((0..64).rev().map(|i| [TAU / 4., i as f64 * TURN_STEP]));
        uv.extend((1..16).rev().map(|i| [i as f64 * TURN_STEP, 0.]));
        let tris = tessellate(
            &Surface::Torus(frame(), 0.45, 0.275),
            &[uv.into_iter().map(|p| chart.xyz(p)).collect()],
        )
        .unwrap();
        assert!(tris.len() >= 16 * 64 * 2);
        assert!(tris.iter().flatten().any(|p| p[2] > 0.27499));
    }
    #[test]
    fn spherical_cap_includes_a_seamless_pole_and_correct_winding() {
        let f = Frame {
            origin: [3., 5., -2.],
            ..frame()
        };
        let radius = 2.5;
        let sphere = Surface::Sphere(f, radius);
        // A 360° cap equator plus a seam edge up to the pole and back.
        let meridian: Vec<P> = (0..=16)
            .map(|i| {
                let a = i as f64 * TURN_STEP;
                f.world([radius * a.cos(), 0., radius * a.sin()])
            })
            .collect();
        let mut ring = meridian.clone();
        ring.extend(meridian.iter().rev().skip(1).copied());
        ring.extend((1..64).map(|i| {
            let a = i as f64 * TURN_STEP;
            f.world([radius * a.cos(), radius * a.sin(), 0.])
        }));
        for same_sense in [true, false] {
            let tris = tessellate_oriented(&sphere, &[ring.clone()], same_sense).unwrap();
            let mut area = 0.;
            let mut max_height: f64 = 0.;
            for [a, b, c] in tris {
                let normal = cross(sub(b, a), sub(c, a));
                area += dot(normal, normal).sqrt() * 0.5;
                assert_eq!(dot(normal, sub(a, f.origin)) > 0., same_sense);
                for p in [a, b, c] {
                    let d = sub(p, f.origin);
                    assert!((dot(d, d).sqrt() - radius).abs() < 1e-10);
                    assert!(d[2] >= -1e-8);
                    max_height = max_height.max(d[2]);
                }
            }
            assert!((area / (TAU * radius * radius) - 1.).abs() < 0.005);
            assert!(radius - max_height < 1e-7);
            ring.reverse();
        }
    }
    #[test]
    fn spherical_octant_does_not_fill_the_rest_of_the_sphere() {
        let r = 0.26;
        let f = frame();
        let mut pts = vec![];
        for axis in 0..3 {
            for i in 0..16 {
                let a = i as f64 * TURN_STEP;
                let mut p = [0.; 3];
                p[axis] = r * a.cos();
                p[(axis + 1) % 3] = r * a.sin();
                pts.push(p);
            }
        }
        let tri = tessellate(&Surface::Sphere(f, r), &[pts]).unwrap();
        let mut area = 0.;
        for [a, b, c] in tri {
            assert!([a, b, c].into_iter().flatten().all(|x| x >= -0.0005));
            let n = cross(sub(b, a), sub(c, a));
            area += dot(n, n).sqrt() * 0.5;
        }
        assert!((area / (TAU * r * r / 4.) - 1.).abs() < 0.008);
    }
    #[test]
    fn extruded_rails_form_a_curved_ruled_surface_not_a_filled_cap() {
        let line: Vec<_> = (0..=8)
            .map(|i| {
                let a = i as f64 * TURN_STEP;
                [a.cos(), a.sin(), 0.]
            })
            .collect();
        let mut ring = line.clone();
        ring.extend(line.iter().rev().map(|p| [p[0], p[1], 0.25]));
        let tris = tessellate(&Surface::Extrusion([0., 0., 2.]), &[ring.clone()]).unwrap();
        assert_eq!(tris.len(), 16);
        ring.last_mut().unwrap()[0] += 0.2;
        assert!(tessellate(&Surface::Extrusion([0., 0., 1.]), &[ring]).is_err());
    }
}
