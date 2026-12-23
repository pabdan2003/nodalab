//! Project and depth-test all triangles together, including the substrate and
//! drill barrels. Unlike sorting polygon centres this handles intersecting solids.
use super::{
    Camera,
    scene::{P, Scene},
};

struct View {
    center: P,
    yaw: (f64, f64),
    pitch: (f64, f64),
    scale: f64,
    origin: [f64; 2],
}
impl View {
    fn new(scene: &Scene, cam: &Camera, width: usize, height: usize, dpr: f64) -> Self {
        let folded = scene.folded.as_ref().filter(|_| scene.show_folded);
        let [lo, hi] = folded.map_or(scene.bounds, |mesh| mesh.bounds);
        let [x, y, u, v] = scene.rect;
        let board_center = [(x + u) / 2., (y + v) / 2., 0.];
        let board_diag = (u - x).hypot(v - y).max(0.001);
        let contents_radius = (0..3)
            .map(|i| {
                (hi[i] - board_center[i])
                    .abs()
                    .max((lo[i] - board_center[i]).abs())
            })
            .fold(0.0_f64, f64::hypot);
        // Use the same outline and scale as the Qt viewer unless unusually
        // large/badly displaced models would otherwise hide outside the canvas.
        let use_outline = folded.is_none() && contents_radius <= board_diag * 0.80;
        let center = if use_outline {
            board_center
        } else {
            std::array::from_fn(|i| (hi[i] + lo[i]) / 2.)
        };
        let diag = if use_outline {
            board_diag
        } else {
            (hi[0] - lo[0])
                .hypot(hi[1] - lo[1])
                .hypot(hi[2] - lo[2])
                .max(0.001)
        };
        Self {
            center,
            yaw: cam.yaw.to_radians().sin_cos(),
            pitch: cam.pitch.to_radians().sin_cos(),
            scale: width.min(height) as f64 / diag * 0.90 * cam.zoom,
            origin: [
                width as f64 / 2. + cam.pan[0] * dpr,
                height as f64 / 2. + cam.pan[1] * dpr,
            ],
        }
    }
    fn project(&self, p: P) -> P {
        let (x, y, z) = (
            p[0] - self.center[0],
            p[1] - self.center[1],
            p[2] - self.center[2],
        );
        let (s, c) = self.yaw;
        let (sp, cp) = self.pitch;
        let forward = s * x + c * y;
        [
            self.origin[0] + self.scale * (c * x - s * y),
            self.origin[1] + self.scale * (forward * cp - z * sp),
            forward * sp + z * cp,
        ]
    }
}
fn edge(a: P, b: P, x: f64, y: f64) -> f64 {
    (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
}
pub(crate) fn cover(v: [P; 3], w: usize, h: usize, mut visit: impl FnMut(usize, f64)) {
    let [a, b, c] = v;
    let area = edge(a, b, c[0], c[1]);
    if !area.is_finite() || area.abs() < 1e-9 {
        return;
    }
    let min_x = a[0].min(b[0]).min(c[0]).floor().clamp(0., w as f64) as usize;
    let end_x = a[0].max(b[0]).max(c[0]).ceil().clamp(0., w as f64) as usize;
    let min_y = a[1].min(b[1]).min(c[1]).floor().clamp(0., h as f64) as usize;
    let end_y = a[1].max(b[1]).max(c[1]).ceil().clamp(0., h as f64) as usize;
    if min_x >= end_x || min_y >= end_y {
        return;
    }
    let da = (b[1] - c[1]) / area;
    let db = (c[1] - a[1]) / area;
    let dc = (a[1] - b[1]) / area;
    let start = min_x as f64 + 0.5;
    for y in min_y..end_y {
        let py = y as f64 + 0.5;
        let mut aa = edge(b, c, start, py) / area;
        let mut bb = edge(c, a, start, py) / area;
        let mut cc = edge(a, b, start, py) / area;
        for x in min_x..end_x {
            if aa >= -1e-9 && bb >= -1e-9 && cc >= -1e-9 {
                visit(y * w + x, aa * a[2] + bb * b[2] + cc * c[2]);
            }
            aa += da;
            bb += db;
            cc += dc;
        }
    }
}
/// Project closed level-plane glyphs. The same side mask clips the outline
/// and holes, while existing 3D solids occlude text as they occlude the board.
fn draw_labels(
    s: &Scene,
    view: &View,
    face_mask: &[u8],
    depth: &[f32],
    dimensions: [usize; 2],
    rgba: &mut [u8],
) {
    let (sin, cos) = view.pitch;
    if cos.abs() < 1e-9 {
        return;
    }
    let back = usize::from(cos < 0.);
    let art = &s.labels[back];
    if art.outlines.is_empty() {
        return;
    }
    let face = 1 << back;
    let z = if back == 0 { s.half } else { -s.half };
    let mut glyphs = tiny_skia::PathBuilder::new();
    for ring in &art.outlines {
        let Some((&(x, y), rest)) = ring.split_first() else {
            continue;
        };
        let [u, v, _] = view.project([x, y, z]);
        glyphs.move_to(u as f32, v as f32);
        for &(x, y) in rest {
            let [u, v, _] = view.project([x, y, z]);
            glyphs.line_to(u as f32, v as f32);
        }
        glyphs.close();
    }
    let Some(path) = glyphs.finish() else {
        return;
    };
    let [w, h] = dimensions;
    let Some(mut mask) = tiny_skia::Mask::new(w as u32, h as u32) else {
        return;
    };
    mask.fill_path(
        &path,
        tiny_skia::FillRule::Winding,
        true,
        tiny_skia::Transform::identity(),
    );
    let z = z - view.center[2];
    for (row, alphas) in mask.data().chunks(w).enumerate() {
        let y = (row as f64 + 0.5 - view.origin[1]) / view.scale;
        // screen_y = forward*cos−z*sin, depth = forward*sin+z*cos.
        let surface_z = ((y + z * sin) * sin / cos + z * cos) as f32;
        for (x, &alpha) in alphas.iter().enumerate().filter(|&(_, a)| *a != 0) {
            let i = row * w + x;
            if face_mask[i] & face == 0 || surface_z + 1e-5 < depth[i] {
                continue;
            }
            for (dst, src) in rgba[4 * i..4 * i + 3].iter_mut().zip(art.color) {
                let a = u16::from(alpha);
                *dst = ((u16::from(src) * a + u16::from(*dst) * (255 - a) + 127) / 255) as u8;
            }
        }
    }
}

pub(super) fn pixels(
    s: &Scene,
    cam: &Camera,
    w: usize,
    h: usize,
    dpr: f64,
    background: [u8; 4],
) -> Vec<u8> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4_194_304 {
        return Vec::new();
    }
    let view = View::new(s, cam, w, h, dpr);
    if let Some(mesh) = s.folded.as_ref().filter(|_| s.show_folded) {
        // A drill cuts just its own surface. A 2D mask would also punch
        // through every other section overlapping the same screen pixel.
        let mut apertures = std::collections::HashMap::<usize, Vec<f64>>::new();
        for triangle in &mesh.apertures {
            cover(triangle.map(|p| view.project(p)), w, h, |i, z| {
                apertures.entry(i).or_default().push(z)
            });
        }
        let mut depth = vec![f64::NEG_INFINITY; w * h];
        let mut pixels = background.repeat(w * h);
        for t in &mesh.tris {
            let rgb = [t.c[0], t.c[1], t.c[2], 255];
            cover(t.p.map(|p| view.project(p)), w, h, |i, z| {
                if z + 1e-8 < depth[i] {
                    return;
                }
                if t.face != 0
                    && !apertures.is_empty()
                    && apertures
                        .get(&i)
                        .is_some_and(|zs| zs.iter().any(|a| (a - z).abs() < 1e-6))
                {
                    return;
                }
                depth[i] = z;
                pixels[4 * i..4 * i + 4].copy_from_slice(&rgb);
            });
        }
        return pixels;
    }
    let [x, y, u, v] = s.rect;
    let mut mask = vec![0u8; w * h];
    for (side, z) in [(1, s.half), (2, -s.half)] {
        let board = [[x, y, z], [u, y, z], [u, v, z], [x, v, z]].map(|p| view.project(p));
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            cover([board[a], board[b], board[c]], w, h, |i, _| mask[i] |= side);
        }
        for hole in s.holes.iter().filter(|h| h.ends & side != 0) {
            let center = view.project([hole.p[0], hole.p[1], z]);
            let mut prev = view.project([hole.p[0] + hole.r, hole.p[1], z]);
            for j in 1..=24 {
                let (si, co) = (f64::from(j) * std::f64::consts::TAU / 24.).sin_cos();
                let next = view.project([hole.p[0] + co * hole.r, hole.p[1] + si * hole.r, z]);
                cover([center, prev, next], w, h, |i, _| mask[i] &= !side);
                prev = next;
            }
        }
    }
    let mut depth = vec![f32::NEG_INFINITY; w * h];
    let mut pixels = background.repeat(w * h);
    for t in &s.tris {
        let rgb = [t.c[0], t.c[1], t.c[2], 255];
        cover(t.p.map(|p| view.project(p)), w, h, |i, z| {
            if (t.face == 0 || mask[i] & t.face != 0) && z as f32 >= depth[i] {
                depth[i] = z as f32;
                pixels[4 * i..4 * i + 4].copy_from_slice(&rgb);
            }
        });
    }
    draw_labels(s, &view, &mask, &depth, [w, h], &mut pixels);
    pixels
}
