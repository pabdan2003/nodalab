//! Orthographic scene in PCB millimetres. KPCB meshes are already in PCB-Y
//! coordinates; flipping CAD Y a second time would mirror asymmetric packages.
use super::super::fabrication::{self, CopperLayer};
use super::super::{flex, list, normstroke, num, pcb, pcb_colors, pcb_text, points, string};
use serde_json::Value;
use std::f64::consts::{FRAC_PI_2, TAU};

pub(super) type P = [f64; 3];
pub(super) type C = [u8; 3];
pub(super) const LIMIT: usize = 600_000;
const COPPER: C = [204, 172, 106];
const WALL: C = [99, 86, 60];
pub(crate) struct Tri {
    pub p: [P; 3],
    pub c: C,
    pub face: u8,
}
pub(super) struct Hole {
    pub p: [f64; 2],
    pub r: f64,
    pub z: [f64; 2],
    pub ends: u8,
}
/// Closed, positioned text outlines in board millimetres; preserve the holes
/// in glyphs when the surface renderer projects them.
pub(super) struct Labels {
    pub outlines: Vec<Vec<(f64, f64)>>,
    pub color: C,
}
pub(super) struct Scene {
    pub tris: Vec<Tri>,
    pub models: Vec<(std::ops::Range<usize>, [f64; 2])>,
    pub folded: Option<super::fold::Mesh>,
    pub show_folded: bool,
    pub bend_error: Option<String>,
    pub holes: Vec<Hole>,
    pub rect: [f64; 4],
    pub half: f64,
    pub bounds: [P; 2],
    pub fitted: usize,
    pub missing: usize,
    pub skipped: usize,
    pub reports: Vec<String>,
    pub copper: Vec<CopperLayer>,
    pub copper_error: Option<String>,
    pub text_omitted: usize,
    pub missing_fonts: usize,
    pub replaced_glyphs: usize,
    pub labels: [Labels; 2],
}
fn vector(v: &Value) -> Option<P> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let p = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
    p.iter()
        .all(|c| c.is_finite() && c.abs() <= 1e9)
        .then_some(p)
}
fn pose(model: &Value, k: &str) -> Result<P, String> {
    model.get(k).map_or(Ok([0.; 3]), |v| {
        vector(v).ok_or_else(|| format!("Invalid {k}"))
    })
}
fn shade(c: C, l: f64) -> C {
    c.map(|v| (f64::from(v) * l).round().clamp(0., 255.) as u8)
}
fn round_shape(x: f64, y: f64, w: f64, h: f64, k: &str) -> Vec<[f64; 2]> {
    let rx = w / 2.;
    let ry = h / 2.;
    if k == "circle" {
        return (0..24)
            .map(|i| {
                let (s, c) = (f64::from(i) * TAU / 24.).sin_cos();
                [x + rx * c, y + ry * s]
            })
            .collect();
    }
    let radius = match k {
        "oval" => rx.min(ry),
        "roundrect" | "rounded_rect" => rx.min(ry) / 2.,
        _ => 0.,
    };
    if radius <= 0. {
        return vec![
            [x - rx, y - ry],
            [x + rx, y - ry],
            [x + rx, y + ry],
            [x - rx, y + ry],
        ];
    }
    let mut pts = Vec::new();
    for (q, (u, v)) in [
        (rx - radius, ry - radius),
        (-rx + radius, ry - radius),
        (-rx + radius, -ry + radius),
        (rx - radius, -ry + radius),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..=6 {
            let (s, c) = ((q as f64 + f64::from(i) / 6.) * FRAC_PI_2).sin_cos();
            pts.push([x + u + radius * c, y + v + radius * s]);
        }
    }
    pts
}
fn mix(a: [f64; 2], z: f64) -> P {
    [a[0], a[1], z]
}
impl Scene {
    fn tri(&mut self, p: [P; 3], c: C, face: u8) -> Result<(), String> {
        if self.tris.len() >= LIMIT {
            return Err("3D scene exceeds 600,000 triangles".into());
        }
        if !p.iter().flatten().all(|v| v.is_finite()) {
            return Err("Invalid 3D coordinate".into());
        }
        self.tris.push(Tri { p, c, face });
        Ok(())
    }
    fn quad(&mut self, p: [P; 4], c: C, face: u8) -> Result<(), String> {
        self.tri([p[0], p[1], p[2]], c, face)?;
        self.tri([p[0], p[2], p[3]], c, face)
    }
    fn fill(&mut self, polygon: &[[f64; 2]], z: f64, c: C, face: u8) -> Result<(), String> {
        // Only convex pads, disks, rectangles and rectangular substrate enter here.
        for pair in polygon.get(1..).unwrap_or_default().windows(2) {
            self.tri(
                [mix(polygon[0], z), mix(pair[0], z), mix(pair[1], z)],
                c,
                face,
            )?;
        }
        Ok(())
    }
    fn stroke(&mut self, poly: &[[f64; 2]], w: f64, z: f64, c: C, face: u8) -> Result<(), String> {
        if !(w.is_finite() && w > 0.) {
            return Ok(());
        }
        for p in poly.windows(2) {
            let (a, b) = (p[0], p[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            if l <= 1e-10 {
                continue;
            }
            let (nx, ny) = (-dy * w / (2. * l), dx * w / (2. * l));
            self.quad(
                [
                    [a[0] + nx, a[1] + ny, z],
                    [b[0] + nx, b[1] + ny, z],
                    [b[0] - nx, b[1] - ny, z],
                    [a[0] - nx, a[1] - ny, z],
                ],
                c,
                face,
            )?;
        }
        for &[x, y] in poly {
            self.fill(&round_shape(x, y, w, w, "circle"), z, c, face)?;
        }
        Ok(())
    }
    fn hole(&mut self, h: Hole) -> Result<(), String> {
        if h.r <= 0. || h.ends == 0 {
            return Ok(());
        }
        let ring = round_shape(h.p[0], h.p[1], 2. * h.r, 2. * h.r, "circle");
        let [lo, hi] = h.z;
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            self.quad(
                [mix(a, lo), mix(b, lo), mix(b, hi), mix(a, hi)],
                [96, 79, 51],
                0,
            )?;
        }
        if h.ends != 3 {
            self.fill(&ring, if h.ends == 1 { lo } else { hi }, [63, 71, 60], 0)?
        }
        self.holes.push(h);
        Ok(())
    }
    pub(super) fn mesh(&mut self, f: &Value, model: &Value) -> Result<(), String> {
        let add = model_triangles(f, model, self.half, LIMIT.saturating_sub(self.tris.len()))?;
        let (u, v) = pcb::mm(f);
        for t in &add {
            for p in t.p {
                for (i, &v) in p.iter().enumerate() {
                    self.bounds[0][i] = self.bounds[0][i].min(v);
                    self.bounds[1][i] = self.bounds[1][i].max(v);
                }
            }
        }
        self.models
            .push((self.tris.len()..self.tris.len() + add.len(), [u, v]));
        self.tris.extend(add);
        Ok(())
    }
    // The isolated foil has no components or mask. A view from below
    // shows the reverse of the same foil, not the opposite PCB layer.
    pub fn isolate(&self, index: usize) -> Result<Scene, String> {
        let layer = self.copper.get(index).ok_or("Unknown copper layer")?;
        let [x, y, u, v] = self.rect;
        let board = serde_json::json!({"outline":[x,y,u-x,v-y],
            "stackup":[{"thickness":layer.thickness}]});
        let mut foil = Self::make(&board, None, false)?;
        for t in &mut foil.tris {
            t.c = [42, 52, 60];
        }
        for (side, z) in [foil.half, -foil.half].into_iter().enumerate() {
            let face = 1 << side;
            for tri in &layer.pours {
                foil.tri(tri.map(|(x, y)| [x, y, z]), COPPER, face)?;
            }
            for (path, width) in &layer.features {
                let p: Vec<_> = path.iter().map(|&(x, y)| [x, y]).collect();
                if *width > 0. {
                    foil.stroke(&p, *width, z, COPPER, face)?;
                } else {
                    foil.fill(&p, z, COPPER, face)?;
                }
            }
        }
        for &((x, y), d) in &layer.holes {
            foil.hole(Hole {
                p: [x, y],
                r: d / 2.,
                z: [-foil.half, foil.half],
                ends: 3,
            })?;
        }
        Ok(foil)
    }
    pub fn build(b: &Value, focus: Option<usize>) -> Result<Self, String> {
        let mut s = Self::make(b, focus, true)?;
        if focus.is_none() && !b["flex"].is_null() {
            let folded = flex::bends(&b["flex"], s.rect).and_then(|bends| {
                if bends.is_empty() {
                    Ok(None)
                } else {
                    super::fold::Mesh::build(&s, &bends).map(Some)
                }
            });
            match folded {
                Ok(mesh) => s.folded = mesh,
                Err(e) => s.bend_error = Some(e),
            }
        }
        Ok(s)
    }
    fn make(b: &Value, focus: Option<usize>, assembly: bool) -> Result<Self, String> {
        let fps = list(b, "footprints");
        let stack = list(b, "stackup");
        let half = if stack.is_empty() {
            0.8
        } else {
            stack.iter().map(|s| num(s, "thickness", 0.)).sum::<f64>() / 2.
        };
        let electrical_half = half;
        let half = flex::number(&b["flex"], "finished_mm").map_or(half, |t| t / 2.);
        if !half.is_finite() || half <= 0. || half > 1000. {
            return Err("Invalid PCB stack thickness".into());
        }
        let mut bounds = pcb::outline(b)?;
        if let Some(ix) = focus {
            let f = fps.get(ix).ok_or("Missing footprint")?;
            bounds = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            let mut grow = |pts: Vec<[f64; 2]>| {
                for [x, y] in pts {
                    let (u, v) = pcb::place(f, (x, y));
                    bounds[0] = bounds[0].min(u);
                    bounds[1] = bounds[1].min(v);
                    bounds[2] = bounds[2].max(u);
                    bounds[3] = bounds[3].max(v)
                }
            };
            grow(round_shape(
                0.,
                0.,
                num(f, "width_mm", 2.),
                num(f, "height_mm", 2.),
                "rect",
            ));
            for pad in list(f, "pads") {
                let (x, y) = pcb::mm(pad);
                grow(round_shape(
                    x,
                    y,
                    num(pad, "width_mm", 1.),
                    num(pad, "height_mm", 1.),
                    "rect",
                ))
            }
            bounds = [
                bounds[0] - 2.,
                bounds[1] - 2.,
                bounds[2] + 2.,
                bounds[3] + 2.,
            ];
        }
        let [x, y, u, v] = bounds;
        let corners = [[x, y], [u, y], [u, v], [x, v]];
        let mut s = Self {
            tris: vec![],
            models: vec![],
            folded: None,
            show_folded: true,
            bend_error: None,
            holes: vec![],
            rect: bounds,
            half,
            bounds: [[x, y, -half], [u, v, half]],
            fitted: 0,
            missing: 0,
            skipped: 0,
            reports: vec![],
            copper: vec![],
            copper_error: None,
            text_omitted: 0,
            missing_fonts: 0,
            replaced_glyphs: 0,
            labels: [
                Labels {
                    outlines: Vec::new(),
                    color: pcb_colors::layer_color(b, "F.SilkS").unwrap_or([233, 238, 230]),
                },
                Labels {
                    outlines: Vec::new(),
                    color: pcb_colors::layer_color(b, "B.SilkS").unwrap_or([173, 189, 211]),
                },
            ],
        };
        let masks = [
            pcb_colors::layer_color(b, "F.Mask").unwrap_or([101, 154, 120]),
            pcb_colors::layer_color(b, "B.Mask").unwrap_or([118, 138, 173]),
        ];
        let silks = s.labels.each_ref().map(|labels| labels.color);
        for (i, z) in [half, -half].into_iter().enumerate() {
            s.fill(&corners, z, masks[i], 1 << i)?;
        }
        for (&a, &c) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            s.quad(
                [mix(a, -half), mix(c, -half), mix(c, half), mix(a, half)],
                WALL,
                0,
            )?;
        }
        if assembly && focus.is_none() {
            for zone in list(&b["flex"], "zones")
                .iter()
                .take(128)
                .filter(|z| z["kind"] != "Bend")
            {
                let [l, t, r, h] = flex::area(zone, bounds)?;
                let corners = [[l, t], [r, t], [r, h], [l, h]];
                let sign = if zone["side"] == "Top" { 1. } else { -1. };
                let z = sign * (half + flex::number(zone, "size_mm")?);
                let color = match string(zone, "kind") {
                    "PI" => [202, 137, 43],
                    "FR4" => [54, 122, 89],
                    "Black FR4" => [45, 45, 48],
                    _ => [168, 177, 184],
                };
                s.fill(&corners, z, color, if sign > 0. { 1 } else { 2 })?;
                for (&a, &c) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                    s.quad(
                        [
                            mix(a, sign * half),
                            mix(c, sign * half),
                            mix(c, z),
                            mix(a, z),
                        ],
                        color,
                        0,
                    )?;
                }
            }
            match fabrication::copper_stack(b) {
                Ok(layers) => {
                    for layer in &layers {
                        let side = match layer.name.as_str() {
                            "F.Cu" => 0,
                            "B.Cu" => 1,
                            _ => continue,
                        };
                        let z = if side == 0 { half } else { -half };
                        let c = shade(masks[side], 1.2);
                        for tri in &layer.pours {
                            s.tri(tri.map(|(x, y)| [x, y, z]), c, 1 << side)?;
                        }
                    }
                    s.copper = layers;
                }
                Err(e) => s.copper_error = Some(e),
            }
        }
        // Coincident faces use draw order. Masked tracks go under the exposed pads.
        if focus.is_none() {
            for t in list(b, "tracks") {
                let side = match string(t, "layer") {
                    "F.Cu" => 0,
                    "B.Cu" => 1,
                    _ => continue,
                };
                let p = points(t, "points")?
                    .into_iter()
                    .map(|(x, y)| [x, y])
                    .collect::<Vec<_>>();
                s.stroke(
                    &p,
                    num(t, "width_mm", 0.25),
                    if side == 0 { half } else { -half },
                    shade(masks[side], 1.2),
                    1 << side,
                )?;
            }
        }
        for (ix, f) in fps
            .iter()
            .enumerate()
            .filter(|(ix, _)| focus.is_none_or(|n| n == *ix))
        {
            let back = f["side"] == "B.Cu";
            let layer = usize::from(back);
            let face = 1 << layer;
            let z = if back { -half } else { half };
            if !f["model_3d"].is_null() {
                match s.mesh(f, &f["model_3d"]) {
                    Ok(()) => s.fitted += 1,
                    Err(e) => {
                        s.skipped += 1;
                        if s.reports.len() < 8 {
                            s.reports.push(format!(
                                "{} (#{}): {e}",
                                string(f, "reference"),
                                ix + 1
                            ));
                        }
                    }
                }
            } else {
                s.missing += 1;
            }
            for pad in list(f, "pads") {
                let (cx, cy) = pcb::mm(pad);
                let (d, w, h) = (
                    num(pad, "drill_mm", 0.),
                    num(pad, "width_mm", 1.),
                    num(pad, "height_mm", 1.),
                );
                let outline: Vec<_> = round_shape(cx, cy, w, h, string(pad, "shape"))
                    .into_iter()
                    .map(|[px, py]| {
                        let (a, b) = pcb::place(f, (px, py));
                        [a, b]
                    })
                    .collect();
                let layers = list(pad, "layers");
                if pad["pad_type"] != "npth" {
                    for (j, l) in ["F.Cu", "B.Cu"].into_iter().enumerate() {
                        let local = if back { ["B.Cu", "F.Cu"][j] } else { l };
                        if layers.iter().any(|v| v == local || v == "*.Cu")
                            || (layers.is_empty() && (d > 0. || j == layer))
                        {
                            s.fill(&outline, if j == 0 { half } else { -half }, COPPER, 1 << j)?;
                        }
                    }
                }
                if d > 0. {
                    let (px, py) = pcb::place(f, (cx, cy));
                    s.hole(Hole {
                        p: [px, py],
                        r: d / 2.,
                        z: [-half, half],
                        ends: 3,
                    })?;
                }
            }
            for silk in list(f, "silkscreen") {
                let mut pts: Vec<[f64; 2]> = points(silk, "points")?
                    .into_iter()
                    .map(|(x, y)| [x, y])
                    .collect();
                if silk["kind"] == "circle" && pts.len() == 2 {
                    let [a, b] = [pts[0], pts[1]];
                    pts = round_shape(
                        (a[0] + b[0]) / 2.,
                        (a[1] + b[1]) / 2.,
                        (a[0] - b[0]).abs(),
                        (a[1] - b[1]).abs(),
                        "circle",
                    );
                    pts.push(pts[0]);
                }
                for p in &mut pts {
                    let (x, y) = pcb::place(f, (p[0], p[1]));
                    *p = [x, y];
                }
                s.stroke(&pts, num(silk, "width_mm", 0.15), z, silks[layer], face)?;
            }
        }
        if focus.is_none() {
            let mut centers = std::collections::HashMap::new();
            let mut height = electrical_half;
            for l in stack {
                let t = num(l, "thickness", 0.);
                centers.insert(string(l, "name"), height - t / 2.);
                height -= t;
            }
            for via in list(b, "vias") {
                let (px, py) = pcb::mm(via);
                let d = num(via, "diameter_mm", 0.7);
                let drill = num(via, "drill_mm", 0.3);
                let layers = list(via, "layers");
                let mut ends = 0;
                for (j, l) in ["F.Cu", "B.Cu"].into_iter().enumerate() {
                    if layers.is_empty() || layers.iter().any(|n| n == l) {
                        let f = 1 << j;
                        ends |= f;
                        s.fill(
                            &round_shape(px, py, d, d, "circle"),
                            if j == 0 { half } else { -half },
                            COPPER,
                            f,
                        )?;
                    }
                }
                if drill > 0. && ends != 0 && via["copper_filled"] != true {
                    let inner: Vec<f64> = layers
                        .iter()
                        .filter_map(|n| n.as_str().and_then(|k| centers.get(k)))
                        .copied()
                        .collect();
                    let lo = if ends & 2 != 0 {
                        -half
                    } else {
                        inner.iter().copied().reduce(f64::min).unwrap_or(0.)
                    };
                    let hi = if ends & 1 != 0 {
                        half
                    } else {
                        inner.iter().copied().reduce(f64::max).unwrap_or(0.)
                    };
                    s.hole(Hole {
                        p: [px, py],
                        r: drill / 2.,
                        z: [lo, hi],
                        ends,
                    })?;
                }
            }
            let mut label_count = 0usize;
            let mut label_points = 0usize;
            for text in list(b, "texts") {
                let side = match string(text, "layer") {
                    "F.SilkS" => 0,
                    "B.SilkS" => 1,
                    _ => continue,
                };
                label_count += 1;
                if label_count > 2048 || label_points >= 250_000 {
                    s.text_omitted += 1;
                    continue;
                }
                let font = if cfg!(target_os = "macos") {
                    "Menlo"
                } else {
                    "monospace"
                };
                let missing = pcb_text::unavailable_family(text).is_some();
                s.missing_fonts += usize::from(missing);
                if (missing || text["font_family"] == pcb_text::NORMSTROKE)
                    && !normstroke::unsupported(text).is_empty()
                {
                    s.replaced_glyphs += 1;
                }
                match pcb_text::contours(text, font) {
                    Ok(outlines) => {
                        label_points += outlines.iter().map(Vec::len).sum::<usize>();
                        if label_points <= 250_000 {
                            s.labels[side].outlines.extend(outlines);
                        } else {
                            s.text_omitted += 1;
                        }
                    }
                    Err(_) => s.text_omitted += 1,
                }
            }
            for img in list(b, "silk_images") {
                let side = if img["layer"] == "B.SilkS" { 1 } else { 0 };
                let cols = num(img, "columns", 0.);
                let rows = num(img, "rows", 0.);
                if cols <= 0. || rows <= 0. {
                    continue;
                }
                let pitch = num(img, "width_mm", 0.) / cols;
                for rect in list(img, "rectangles") {
                    let [x, y, w, h]: [f64; 4] = serde_json::from_value(rect.clone())
                        .map_err(|_| "Invalid silkscreen rectangle")?;
                    let local = round_shape(
                        (x + w / 2. - cols / 2.) * pitch,
                        (y + h / 2. - rows / 2.) * pitch,
                        w * pitch,
                        h * pitch,
                        "rect",
                    );
                    let placed: Vec<_> = local
                        .into_iter()
                        .map(|[px, py]| {
                            let (u, v) = pcb::place(img, (px, py));
                            [u, v]
                        })
                        .collect();
                    s.fill(
                        &placed,
                        if side == 0 { half } else { -half },
                        silks[side],
                        1 << side,
                    )?;
                }
            }
        }
        Ok(s)
    }
}

/// Apply the embedded STEP pose once, in millimetres, for either assembly view.
pub(crate) fn model_triangles(
    f: &Value,
    model: &Value,
    half: f64,
    remaining: usize,
) -> Result<Vec<Tri>, String> {
    let vertices = model["vertices"]
        .as_array()
        .ok_or("Missing embedded vertices")?;
    let faces = model["faces"].as_array().ok_or("Missing embedded faces")?;
    let colors = model["colors"]
        .as_array()
        .ok_or("Missing embedded colors")?;
    if vertices.is_empty()
        || vertices.len() > 180000
        || faces.is_empty()
        || faces.len() > 60000
        || colors.len() != faces.len()
    {
        return Err("Invalid embedded mesh dimensions".into());
    }
    if faces.len() > remaining {
        return Err("Scene triangle limit".into());
    }
    let off = pose(model, "offset")?;
    let rot = pose(model, "rotation")?.map(|v| v.to_radians().sin_cos());
    let side = if f["side"] == "B.Cu" { -1. } else { 1. };
    let (u, v) = pcb::mm(f);
    let (sa, ca) = num(f, "angle", 0.).to_radians().sin_cos();
    let cloud = vertices
        .iter()
        .map(|vtx| {
            let mut p = vector(vtx).ok_or("Invalid vertex")?;
            for (axis, (s, c)) in rot.into_iter().enumerate() {
                let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
                (p[i], p[j]) = (p[i] * c - p[j] * s, p[i] * s + p[j] * c);
            }
            let (x, y) = ((p[0] + off[0]) * side, p[1] + off[1]);
            Ok::<_, String>([
                u + x * ca - y * sa,
                v + x * sa + y * ca,
                (half + p[2] + off[2]) * side,
            ])
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut add = Vec::with_capacity(faces.len());
    for (face, col) in faces.iter().zip(colors) {
        let mut p = [[0.; 3]; 3];
        let mut c = [0; 3];
        if face.as_array().is_none_or(|a| a.len() != 3)
            || col.as_array().is_none_or(|a| a.len() != 3)
        {
            return Err("Invalid face/color".into());
        }
        for i in 0..3 {
            p[i] = *face[i]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|n| cloud.get(n))
                .ok_or("Face index out of range")?;
            c[i] = col[i]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or("Invalid mesh color")?;
        }
        let u = std::array::from_fn::<_, 3, _>(|i| p[1][i] - p[0][i]);
        let v = std::array::from_fn::<_, 3, _>(|i| p[2][i] - p[0][i]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = n[0].hypot(n[1]).hypot(n[2]);
        if len <= 1e-14 {
            continue;
        }
        let light = (-0.29 * n[0] - 0.49 * n[1] + 0.82 * n[2]).abs() / len;
        add.push(Tri {
            p,
            c: shade(c, 0.66 + light * 0.34),
            face: 0,
        });
    }
    if add.is_empty() {
        return Err("Embedded mesh has no drawable faces".into());
    }
    Ok(add)
}
