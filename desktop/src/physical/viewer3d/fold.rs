// SPDX-License-Identifier: MIT
//! Developable cylindrical bends. Distances along the mid-surface stay fixed.
use super::super::{fabrication, flex};
use super::scene::{LIMIT, P, Scene, Tri};
use std::f64::consts::TAU;

pub(super) struct Mesh {
    pub tris: Vec<Tri>,
    pub apertures: Vec<[P; 3]>,
    pub bounds: [P; 2],
}
#[derive(Clone, Copy)]
struct Frame {
    at: f64,
    u: f64,
    z: f64,
    angle: f64,
    curvature: f64,
}
impl Frame {
    fn advance(self, at: f64) -> Self {
        let delta = at - self.at;
        let a = self.angle;
        let turn = delta * self.curvature;
        let chord = if turn.abs() < 1e-10 {
            delta
        } else {
            2. * (turn * 0.5).sin() / self.curvature
        };
        let (s, c) = (a + turn * 0.5).sin_cos();
        Self {
            at,
            u: self.u + c * chord,
            z: self.z + s * chord,
            angle: a + turn,
            ..self
        }
    }
    fn map(&self, axis: usize, mut p: P) -> P {
        let (s, c) = self.angle.sin_cos();
        let d = p[axis] - self.at;
        p[axis] = self.u + d * c - p[2] * s;
        p[2] = self.z + d * s + p[2] * c;
        p
    }
}
struct Path {
    axis: usize,
    frames: Vec<Frame>,
    cuts: Vec<f64>,
}
impl Path {
    fn new(bends: &[flex::Bend]) -> Self {
        let axis = bends[0].axis;
        let mut f = Frame {
            at: 0.,
            u: 0.,
            z: 0.,
            angle: 0.,
            curvature: 0.,
        };
        let mut frames = vec![f];
        let mut cuts = Vec::new();
        for b in bends {
            f = f.advance(b.start);
            f.curvature = b.angle.signum() / b.radius;
            frames.push(f);
            let length = b.angle.abs() * b.radius;
            let steps = (b.angle.to_degrees().abs() / 3.).ceil() as usize;
            for i in 0..=steps {
                cuts.push(b.start + length * i as f64 / steps as f64)
            }
            f = f.advance(b.start + length);
            f.curvature = 0.;
            frames.push(f);
        }
        Self { axis, frames, cuts }
    }
    fn frame(&self, at: f64) -> Frame {
        let i = self.frames[1..].partition_point(|f| f.at <= at);
        self.frames[i].advance(at)
    }
    fn map(&self, p: P) -> P {
        self.frame(p[self.axis]).map(self.axis, p)
    }
    // Clip in the undeformed board so adjacent triangles share the same
    // bend samples even on large pours, the two faces and the side walls.
    fn split(&self, t: &Tri, out: &mut Mesh) -> Result<(), String> {
        let k = self.axis;
        let lo = t.p.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        let hi = t.p.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
        let first = self.cuts.partition_point(|a| *a <= lo);
        let last = self.cuts.partition_point(|a| *a < hi);
        if first >= last {
            return out.add(
                t.p.map(|p| self.map(p)),
                t,
                self.frame((lo + hi) * 0.5).angle,
            );
        }
        let mut right = t.p.to_vec();
        let mut lower = lo;
        for &cut in &self.cuts[first..last] {
            if cut <= lower {
                continue;
            }
            let mut left = Vec::with_capacity(5);
            let mut next = Vec::with_capacity(5);
            for (&a, &b) in right.iter().zip(right.iter().cycle().skip(1)) {
                if a[k] <= cut {
                    left.push(a)
                }
                if a[k] >= cut {
                    next.push(a)
                }
                if (a[k] - cut) * (b[k] - cut) < 0. {
                    let f = (cut - a[k]) / (b[k] - a[k]);
                    let mut q: P = std::array::from_fn(|i| a[i] + f * (b[i] - a[i]));
                    q[k] = cut;
                    left.push(q);
                    next.push(q);
                }
            }
            self.polygon(&left, t, (lower + cut) * 0.5, out)?;
            right = next;
            lower = cut;
        }
        self.polygon(&right, t, (lower + hi) * 0.5, out)
    }
    fn polygon(&self, points: &[P], t: &Tri, mid: f64, out: &mut Mesh) -> Result<(), String> {
        for i in 2..points.len() {
            out.add(
                [points[0], points[i - 1], points[i]].map(|p| self.map(p)),
                t,
                self.frame(mid).angle,
            )?;
        }
        Ok(())
    }
}
impl Mesh {
    fn add(&mut self, p: [P; 3], src: &Tri, angle: f64) -> Result<(), String> {
        if self.tris.len() >= LIMIT {
            return Err("FPC · 3D mesh exceeds 600,000 triangles".into());
        }
        for q in p {
            for (i, v) in q.into_iter().enumerate() {
                self.bounds[0][i] = self.bounds[0][i].min(v);
                self.bounds[1][i] = self.bounds[1][i].max(v);
            }
        }
        let light = if src.face == 0 {
            1.
        } else {
            0.64 + 0.36 * (angle - 0.25).cos().abs()
        };
        self.tris.push(Tri {
            p,
            c: src.c.map(|x| (f64::from(x) * light).round() as u8),
            face: src.face,
        });
        Ok(())
    }
    pub fn build(s: &Scene, bends: &[flex::Bend]) -> Result<Self, String> {
        let path = Path::new(bends);
        let mut out = Self {
            tris: Vec::new(),
            apertures: vec![],
            bounds: [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
        };
        let mut models = s.models.iter().peekable();
        for (i, t) in s.tris.iter().enumerate() {
            while models.peek().is_some_and(|(r, _)| r.end <= i) {
                models.next();
            }
            if let Some((_, anchor)) = models.peek().filter(|(r, _)| r.contains(&i)) {
                // A component is rigid even if the package overhangs a bend.
                let pose = path.frame(anchor[path.axis]);
                out.add(t.p.map(|p| pose.map(path.axis, p)), t, pose.angle)?;
            } else {
                path.split(t, &mut out)?;
            }
        }
        for (side, z) in [(1, s.half), (2, -s.half)] {
            for hole in s.holes.iter().filter(|h| h.ends & side != 0) {
                let [x, y] = hole.p;
                let ring = |i: i32| {
                    let (si, co) = (TAU * i as f64 / 24.).sin_cos();
                    path.map([x + co * hole.r, y + si * hole.r, z])
                };
                let center = path.map([x, y, z]);
                for j in 0..24 {
                    out.apertures.push([center, ring(j), ring(j + 1)])
                }
            }
            let labels = &s.labels[usize::from(side == 2)];
            if !labels.outlines.is_empty() {
                for tri in fabrication::triangulate(labels.outlines.clone())? {
                    path.split(
                        &Tri {
                            p: std::array::from_fn(|i| [tri[i].0, tri[i].1, z]),
                            face: side,
                            c: labels.color,
                        },
                        &mut out,
                    )?;
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn successive_bends_preserve_inside_radius_and_tangents() {
        let turn = std::f64::consts::FRAC_PI_2;
        let length = turn * 3.;
        let path = Path::new(&[
            flex::Bend {
                axis: 0,
                start: 10.,
                radius: 3.,
                angle: turn,
            },
            flex::Bend {
                axis: 0,
                start: 15. + length,
                radius: 3.,
                angle: -turn,
            },
        ]);
        let close = |p: P, q: P| {
            assert!(
                p.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-8),
                "{p:?} != {q:?}"
            )
        };
        close(path.map([5., 7., 0.]), [5., 7., 0.]);
        close(path.map([10. + length, 7., 0.1]), [12.9, 7., 3.]);
        close(path.map([10. + length, 7., -0.1]), [13.1, 7., 3.]);
        close(path.map([14. + length, 7., 0.]), [13., 7., 7.]);
        close(path.map([19. + length * 2., 7., 0.]), [20., 7., 11.]);
    }
}
