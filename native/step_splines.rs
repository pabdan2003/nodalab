// SPDX-License-Identifier: MIT
//! Bounded evaluation of STEP tensor-product patches in normalized knot space.
//! Trims come from the actual 3D edges, never from their control polygons.
use super::{Db, Ent, P, R, Val, dot, edges::uint, sub};

type Uv = [f64; 2];
struct Axis {
    knots: Vec<f64>,
    degree: usize,
    count: usize,
}
impl Axis {
    fn parse(degree: usize, count: usize, knots: Option<(&Val, &Val)>) -> R<Self> {
        if count <= degree || count > 256 {
            return Err("Invalid STEP surface control count".into());
        }
        let mut k = Vec::with_capacity(count + degree + 1);
        if let Some((mult, values)) = knots {
            let (m, v) = (mult.list()?, values.list()?);
            if m.len() != v.len() || m.len() < 2 || m.len() > count + 1 {
                return Err("Invalid STEP knot count".into());
            }
            for (i, (n, t)) in m.iter().zip(v).enumerate() {
                let n = uint(n.num()?, degree + 1)?;
                let t = t.num()?;
                if !t.is_finite()
                    || k.last().is_some_and(|x| *x >= t)
                    || ((i == 0 || i + 1 == m.len()) != (n == degree + 1))
                {
                    return Err("Expected clamped, continuous STEP surface knots".into());
                }
                k.extend(std::iter::repeat_n(t, n));
            }
            if k.len() != count + degree + 1 {
                return Err("STEP surface knot multiplicity mismatch".into());
            }
            let start = k[0];
            let span = k[count] - start;
            if !span.is_finite() || span <= 0. {
                return Err("Invalid STEP knot range".into());
            }
            for x in &mut k {
                *x = (*x - start) / span;
            }
        } else {
            if count != degree + 1 {
                return Err("Invalid STEP Bézier control count".into());
            }
            k.resize(count, 0.);
            k.resize(count * 2, 1.);
        }
        Ok(Self {
            knots: k,
            degree,
            count,
        })
    }

    // Cox-de Boor basis for the one active span; bounded degree avoids
    // allocating at every sample during inverse projection.
    fn basis(&self, t: f64) -> (usize, [f64; 11]) {
        let t = t.clamp(0., 1.);
        let k = &self.knots;
        let i = k
            .partition_point(|x| *x <= t)
            .saturating_sub(1)
            .clamp(self.degree, self.count - 1);
        let mut b = [0.; 11];
        b[0] = 1.;
        for j in 1..=self.degree {
            let mut carry = 0.;
            for r in 0..j {
                let (a, z) = (k[i + r + 1 - j], k[i + r + 1]);
                let scale = b[r] / (z - a);
                b[r] = carry + (z - t) * scale;
                carry = (t - a) * scale;
            }
            b[j] = carry;
        }
        (i - self.degree, b)
    }
    fn grid(&self) -> Vec<f64> {
        let n = (self.degree * 4).max(8);
        let mut grid = vec![0.];
        for w in self.knots.windows(2).filter(|k| k[1] > k[0]) {
            for j in 1..=n {
                grid.push(w[0] + (w[1] - w[0]) * j as f64 / n as f64)
            }
        }
        grid
    }
}

pub(super) struct Patch {
    u: Axis,
    v: Axis,
    control: Vec<[f64; 4]>,
    pub(super) grid: [Vec<f64>; 2],
}
impl Patch {
    pub(super) fn read(db: &Db, e: &Ent) -> R<Option<Self>> {
        let explicit = e.component("B_SPLINE_SURFACE_WITH_KNOTS");
        let Some(kind) = explicit.or_else(|| e.component("BEZIER_SURFACE")) else {
            return Ok(None);
        };
        let complex = e.kind.is_empty();
        let base = if complex {
            e.component("B_SPLINE_SURFACE")
                .ok_or("Missing STEP surface basis")?
        } else {
            kind
        };
        let a = usize::from(!complex);
        let rows = base.arg(a + 2)?.list()?;
        let cols = rows.first().ok_or("Missing STEP lattice")?.list()?.len();
        if rows.len().saturating_mul(cols) > 16384 {
            return Err("STEP surface control budget exceeded".into());
        }
        let axis = |i: usize, count| {
            let offset = if complex { 0 } else { 8 };
            let knots = if let Some(k) = explicit {
                Some((k.arg(offset + i)?, k.arg(offset + i + 2)?))
            } else {
                None
            };
            Axis::parse(uint(base.arg(a + i)?.num()?, 10)?, count, knots)
        };
        let (u, v) = (axis(0, rows.len())?, axis(1, cols)?);
        let weights = e
            .component("RATIONAL_B_SPLINE_SURFACE")
            .map(|r| r.arg(0)?.list())
            .transpose()?;
        if weights.is_some_and(|w| w.len() != rows.len()) {
            return Err("STEP weight row mismatch".into());
        }
        let mut control = Vec::with_capacity(rows.len() * cols);
        for (i, row) in rows.iter().enumerate() {
            let row = row.list()?;
            let ws = weights.map(|w| w[i].list()).transpose()?;
            if row.len() != cols || ws.is_some_and(|w| w.len() != cols) {
                return Err("Ragged STEP surface lattice".into());
            }
            for (j, p) in row.iter().enumerate() {
                let w = ws.map_or(Ok(1.), |w| w[j].num())?;
                let [x, y, z] = db.point(p.id()?)?;
                let h = [x * w, y * w, z * w, w];
                if w <= 0. || !h.iter().all(|x| x.is_finite()) {
                    return Err("Invalid rational STEP surface weight or point".into());
                }
                control.push(h);
            }
        }
        let grid = [u.grid(), v.grid()];
        if grid[0].len() * grid[1].len() > 100_000 {
            return Err("STEP surface grid budget exceeded".into());
        }
        Ok(Some(Self {
            u,
            v,
            control,
            grid,
        }))
    }
    pub(super) fn xyz(&self, [x, y]: Uv) -> P {
        let (i, b) = self.u.basis(x);
        let (j, c) = self.v.basis(y);
        let mut h = [0.; 4];
        for (a, &s) in b[..=self.u.degree].iter().enumerate() {
            for (d, &t) in c[..=self.v.degree].iter().enumerate() {
                let point = self.control[(i + a) * self.v.count + j + d];
                for k in 0..4 {
                    h[k] += s * t * point[k];
                }
            }
        }
        [h[0] / h[3], h[1] / h[3], h[2] / h[3]]
    }

    pub(super) fn project(&self, rings: &[Vec<P>]) -> R<Vec<Vec<Uv>>> {
        let mut seeds = vec![];
        for i in 0..=12 {
            for j in 0..=12 {
                let q = [i as f64 / 12., j as f64 / 12.];
                seeds.push((q, self.xyz(q)));
            }
        }
        rings
            .iter()
            .map(|r| r.iter().map(|&p| self.inverse(p, &seeds)).collect())
            .collect()
    }
    fn inverse(&self, p: P, seeds: &[(Uv, P)]) -> R<Uv> {
        let distance = |x| {
            let d = sub(p, x);
            dot(d, d)
        };
        let mut q = seeds
            .iter()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            .unwrap()
            .0;
        // Damped least squares in the tangent plane. Reject a trim that
        // cannot be mapped back onto this patch within model tolerance.
        for _ in 0..24 {
            let at = self.xyz(q);
            let r = sub(p, at);
            if dot(r, r) < 1e-22 {
                break;
            }
            let tangent = |i: usize| {
                let (mut a, mut b) = (q, q);
                a[i] = (a[i] - 1e-6).max(0.);
                b[i] = (b[i] + 1e-6).min(1.);
                sub(self.xyz(b), self.xyz(a)).map(|v| v / (b[i] - a[i]))
            };
            let (x, y) = (tangent(0), tangent(1));
            let (xx, yy, xy) = (dot(x, x), dot(y, y), dot(x, y));
            let det = xx * yy - xy * xy;
            if det <= 1e-15 * xx * yy {
                break;
            }
            let step = [
                (dot(x, r) * yy - dot(y, r) * xy) / det,
                (dot(y, r) * xx - dot(x, r) * xy) / det,
            ];
            let Some(next) = (0..10)
                .map(|n| std::array::from_fn(|i| (q[i] + step[i] * 0.5_f64.powi(n)).clamp(0., 1.)))
                .find(|&s| distance(self.xyz(s)) < dot(r, r))
            else {
                break;
            };
            q = next;
        }
        let error = distance(self.xyz(q));
        if !error.is_finite() || error > 1e-12 {
            return Err("STEP trim is off its spline surface or ambiguous".into());
        }
        Ok(q)
    }
}
