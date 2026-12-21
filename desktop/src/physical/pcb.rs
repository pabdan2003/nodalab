use super::*;
use std::{collections::HashMap, f64::consts::TAU};
pub(super) fn mm(v: &Value) -> Pt {
    (num(v, "x_mm", 0.), num(v, "y_mm", 0.))
}
pub(super) fn place(f: &Value, (x, y): Pt) -> Pt {
    let (u, v) = mm(f);
    let (s, c) = num(f, "angle", 0.).to_radians().sin_cos();
    let x = if f["side"] == "B.Cu" || f["layer"] == "B.SilkS" {
        -x
    } else {
        x
    };
    (u + c * x - s * y, v + s * x + c * y)
}
pub(super) fn oval(x: f64, y: f64, w: f64, h: f64) -> Vec<Pt> {
    (0..=32)
        .map(|i| {
            let (s, c) = (i as f64 * TAU / 32.).sin_cos();
            (x + c * w / 2., y + s * h / 2.)
        })
        .collect()
}
pub(super) fn color(k: &str) -> Color {
    rgb(match k {
        "F.Cu" => 0xe14c52,
        "B.Cu" => 0x428cee,
        "F.SilkS" => 0xe9eee6,
        "B.SilkS" => 0xadbdd3,
        "Edge.Cuts" => 0xe7cd82,
        "Pads" => 0xe9ad55,
        "Drill" => 0x0b0d10,
        _ => 0x8e77c2,
    })
}
pub(super) fn path(v: &Value, fill: bool) -> Result<Shape, String> {
    let layer = string(v, "layer");
    let pts = points(v, "points")?;
    if pts.len() < 2 {
        return Err("Invalid PCB path".into());
    }
    let mut s = Shape::new(layer, pts, color(layer), num(v, "width_mm", 0.2), fill);
    s.net = string(v, "net").into();
    s.copper = match layer {
        "F.Cu" => 1,
        "B.Cu" => 2,
        _ => 0,
    };
    Ok(s)
}
fn drill(p: Pt, d: f64) -> Shape {
    Shape::new("Drill", oval(p.0, p.1, d, d), color("Drill"), 0., true)
}
fn outer_copper_layers(layers: &[Value]) -> u8 {
    layers.iter().fold(0, |bits, layer| {
        bits | match layer.as_str() {
            Some("F.Cu") => 1,
            Some("B.Cu") => 2,
            Some("*.Cu") => 3,
            _ => 0,
        }
    })
}

/// KPCB footprint pad layers are local to the front placement. Mirroring
/// changes the visible copper without rewriting the saved pad or routing data.
pub(super) fn pad_paint_layers(footprint: &Value, pad: &Value) -> Option<u8> {
    if pad["pad_type"] == "npth" {
        return None;
    }
    let layers = list(pad, "layers");
    let raw = if layers.is_empty() {
        if num(pad, "drill_mm", 0.) > 0. { 3 } else { 1 }
    } else {
        outer_copper_layers(layers)
    };
    Some(if footprint["side"] == "B.Cu" {
        ((raw & 1) << 1) | ((raw & 2) >> 1)
    } else {
        raw
    })
}

pub(super) fn via_shapes(v: &Value) -> [Shape; 2] {
    let (x, y) = mm(v);
    let d = num(v, "diameter_mm", 0.7);
    let mut ring = Shape::new("Pads", oval(x, y, d, d), color("Pads"), 0., true);
    ring.copper = 3;
    let layers = list(v, "layers");
    ring.copper_paint = Some(if layers.is_empty() {
        3
    } else {
        outer_copper_layers(layers)
    });
    ring.net = string(v, "net").into();
    [ring, drill((x, y), num(v, "drill_mm", 0.3))]
}
pub(super) fn artwork(v: &Value) -> Result<Vec<Shape>, String> {
    let layer = string(v, "layer");
    let w = num(v, "columns", 0.);
    let h = num(v, "rows", 0.);
    if !(1.0..=1024.).contains(&w) || !(1.0..=1024.).contains(&h) {
        return Err("Invalid silk image".into());
    }
    let pitch = num(v, "width_mm", 0.) / w;
    let mut shapes = vec![];
    for r in list(v, "rectangles") {
        let [x, y, a, b]: [f64; 4] =
            serde_json::from_value(r.clone()).map_err(|_| "Invalid silk rectangle")?;
        if x < 0.
            || y < 0.
            || a <= 0.
            || b <= 0.
            || x + a > w
            || y + b > h
            || shapes.len() >= 150000
        {
            return Err("Invalid or oversized silk image".into());
        }
        let pts = rect(x, y, x + a, y + b)
            .into_iter()
            .map(|(x, y)| place(v, ((x - w / 2.) * pitch, (y - h / 2.) * pitch)))
            .collect();
        shapes.push(Shape::new(layer, pts, color(layer), 0., true));
    }
    Ok(shapes)
}
pub(super) fn outline_rect(b: &Value) -> Result<[f64; 4], String> {
    let [x, y, w, h] = if b["outline"].is_array() {
        serde_json::from_value(b["outline"].clone()).map_err(|_| "Invalid board outline")?
    } else {
        [0., 0., num(b, "width_mm", 0.), num(b, "height_mm", 0.)]
    };
    if !(w > 0. && h > 0. && w <= 10000. && h <= 10000.) {
        return Err("Invalid PCB dimensions".into());
    }
    Ok([x, y, w, h])
}
pub(super) fn outline(b: &Value) -> Result<[f64; 4], String> {
    let [x, y, w, h] = outline_rect(b)?;
    Ok([x, y, x + w, y + h])
}
pub(super) fn pad_outline(f: &Value, pad: &Value) -> Vec<Pt> {
    let (x, y) = mm(pad);
    let w = num(pad, "width_mm", 2.);
    let h = num(pad, "height_mm", 2.);
    let points = match pad["shape"].as_str().unwrap_or("circle") {
        "circle" => oval(x, y, w, h),
        shape @ ("oval" | "roundrect" | "rounded_rect") => {
            let r = w.min(h) * if shape == "oval" { 0.5 } else { 0.25 };
            let mut pts = Vec::new();
            for (i, (a, b)) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)]
                .into_iter()
                .enumerate()
            {
                for j in 0..=12 {
                    let (sin, cos) = ((12 * i + j) as f64 * TAU / 48.).sin_cos();
                    pts.push((
                        x + a * (w / 2. - r) + r * cos,
                        y + b * (h / 2. - r) + r * sin,
                    ));
                }
            }
            pts.push(pts[0]);
            pts
        }
        _ => rect(x - w / 2., y - h / 2., x + w / 2., y + h / 2.),
    };
    points.into_iter().map(|p| place(f, p)).collect()
}
pub(super) fn append_footprint(
    out: &mut Vec<Shape>,
    holes: &mut Vec<Shape>,
    f: &Value,
    index: usize,
) -> Result<(), String> {
    let (start, hole_start) = (out.len(), holes.len());
    let silk = if f["side"] == "B.Cu" {
        "B.SilkS"
    } else {
        "F.SilkS"
    };
    let (x, y) = mm(f);
    let mut label = Shape::new(
        silk,
        vec![(x, y - num(f, "height_mm", 2.) / 2. - 1.)],
        color(silk),
        1.,
        false,
    );
    label.label = string(f, "reference").into();
    out.push(label);
    for g in list(f, "silkscreen") {
        let mut pts = points(g, "points")?;
        if g["kind"] == "circle" && pts.len() == 2 {
            let (a, b) = pts[0];
            let (c, d) = pts[1];
            pts = oval((a + c) / 2., (b + d) / 2., c - a, d - b);
        }
        out.push(Shape::new(
            silk,
            pts.into_iter().map(|p| place(f, p)).collect(),
            color(silk),
            num(g, "width_mm", 0.15),
            false,
        ));
    }
    for pad in list(f, "pads") {
        let (x, y) = mm(pad);

        let mut s = Shape::new(
            "Pads",
            pad_outline(f, pad),
            color(if f["side"] == "B.Cu" { "B.Cu" } else { "F.Cu" }),
            0.,
            true,
        );
        s.net = string(pad, "net").into();
        s.pad = pad["pad_type"] != "npth";
        s.copper_paint = pad_paint_layers(f, pad);
        s.copper = s.copper_paint.unwrap_or(0);
        out.push(s);
        let d = num(pad, "drill_mm", 0.);
        if d > 0. {
            holes.push(drill(place(f, (x, y)), d));
        }
    }
    for s in &mut out[start..] {
        s.footprint_index = Some(index);
    }
    for s in &mut holes[hole_start..] {
        s.footprint_index = Some(index);
    }
    Ok(())
}
pub(super) fn render(b: &Value) -> Result<Vec<Shape>, String> {
    if !b["footprints"].is_array() || b.get("units").is_some_and(|u| u != "mm") {
        return Err("Expected a NODALAB PCB in mm".into());
    }
    let [x, y, u, v] = outline(b)?;
    let mut out = vec![Shape::new(
        "Edge.Cuts",
        rect(x, y, u, v),
        color("Edge.Cuts"),
        0.12,
        false,
    )];
    let mut holes = vec![];
    for z in list(b, "zones") {
        let mut s = path(z, false)?;
        s.copper = 0;
        s.width = 0.1;
        out.push(s);
    }
    for (index, f) in list(b, "footprints").iter().enumerate() {
        append_footprint(&mut out, &mut holes, f, index)?;
    }
    // User silk is cached as physical glyph contours, not screen labels.
    for ink in list(b, "silk_images") {
        out.extend(artwork(ink)?);
    }
    out.extend(holes);
    Ok(out)
}

/// Exact cells used by the preview, placement tool and KPCB encoder.
pub(super) struct Ink {
    pub(super) w: usize,
    pub(super) h: usize,
    pub(super) pixels: Vec<Option<u8>>,
    pub(super) threshold: u16,
}
impl Ink {
    pub(super) fn visible(&self, gray: Option<u8>, invert: bool) -> bool {
        gray.is_some_and(|g| (u16::from(g) < self.threshold) ^ invert)
    }
    pub(super) fn rectangles(&self, invert: bool) -> Vec<[usize; 4]> {
        let mut output: Vec<[usize; 4]> = vec![];
        let mut previous: HashMap<(usize, usize), usize> = HashMap::new();
        for (y, row) in self.pixels.chunks_exact(self.w).enumerate() {
            let mut x = 0;
            let mut current = HashMap::new();
            while x < self.w {
                let left = x;
                while x < self.w && self.visible(row[x], invert) {
                    x += 1;
                }
                if left == x {
                    x += 1;
                    continue;
                }
                let key = (left, x);
                let idx = if let Some(&i) = previous.get(&key) {
                    output[i][3] += 1;
                    i
                } else {
                    output.push([left, y, x - left, 1]);
                    output.len() - 1
                };
                current.insert(key, idx);
            }
            previous = current;
        }
        output
    }
}
impl Workspace {
    pub(super) fn board_nets(&self) -> BTreeMap<String, Vec<String>> {
        let mut nets = BTreeMap::<String, Vec<String>>::new();
        for (_, f) in self.live_footprints() {
            for pad in list(f, "pads") {
                let net = string(pad, "net");
                if pad["pad_type"] == "npth" || net.is_empty() || net == "?" {
                    continue;
                }
                nets.entry(net.to_owned()).or_default().push(format!(
                    "{}.{}",
                    string(f, "reference"),
                    if string(pad, "label").is_empty() {
                        pad["number"].to_string().trim_matches('"').to_owned()
                    } else {
                        string(pad, "label").to_owned()
                    }
                ));
            }
        }
        nets
    }
    pub(super) fn terminal_at(&self, p: Pt, active: &str) -> Option<(Pt, String)> {
        let layer = match active {
            "F.Cu" => 1,
            "B.Cu" => 2,
            _ => 0,
        };
        for (i, f) in self.live_footprints() {
            for pad in list(f, "pads") {
                let q = self.place_footprint(i, f, mm(pad));
                let net = string(pad, "net");
                if !net.is_empty()
                    && net != "?"
                    && (if layer == 0 {
                        pad["pad_type"] != "npth"
                            && (num(pad, "drill_mm", 0.) > 0.
                                || list(pad, "layers").iter().any(|l| l == active))
                    } else {
                        pad_paint_layers(f, pad).is_some_and(|bits| bits & layer != 0)
                    })
                    && distance(p, q)
                        <= num(pad, "width_mm", 1.).max(num(pad, "height_mm", 1.)) / 2.
                {
                    return Some((q, net.into()));
                }
            }
        }
        for v in self.vias_now() {
            let center = mm(v);
            let net = string(v, "net");
            if !matches!(net, "" | "?")
                && (list(v, "layers").iter().any(|l| l == active)
                    || (v["layers"].is_null() && layer != 0))
                && distance(p, center) <= num(v, "diameter_mm", 0.7) / 2.
            {
                return Some((center, net.into()));
            }
        }
        // Escape traces end outside the package. Their free ends are valid
        // routing anchors on the destination layer, including internal copper.
        self.trace
            .shapes
            .iter()
            .filter(|s| s.layer == active && !matches!(s.net.as_str(), "" | "?"))
            .flat_map(|s| {
                s.points
                    .first()
                    .into_iter()
                    .chain(s.points.last())
                    .map(move |&q| (q, s))
            })
            .filter(|(q, s)| distance(p, *q) <= (s.width / 2.).max(0.08))
            .min_by(|(q, _), (r, _)| distance(p, *q).total_cmp(&distance(p, *r)))
            .map(|(q, s)| (q, s.net.clone()))
    }
    pub(super) fn pcb_edit(&mut self, p: Pt) -> Result<Option<Edit>, String> {
        let w = parse_si(&self.width)
            .filter(|v| *v > 0. && *v <= 10000.)
            .ok_or("Invalid width in mm")?;
        if self.mode == Mode::Silk {
            let ink = self.silk.as_ref().ok_or("Import an image first")?;
            return self
                .artwork_edit(ink, self.snap(p), w, &self.layer, self.invert)
                .map(Some);
        }
        let (target, net) = self
            .terminal_at(p, &self.layer)
            .ok_or("Selecciona un pad, vía o extremo de pista en la capa activa")?;
        let Some(a) = self.anchor else {
            self.anchor = Some(target);
            self.status = format!("Red {net} · Selecciona el destino");
            return Ok(None);
        };
        self.route_candidate(a, target, net, w)
    }
    pub(super) fn route_candidate(
        &self,
        a: Pt,
        target: Pt,
        net: String,
        w: f64,
    ) -> Result<Option<Edit>, String> {
        if a == target
            || self
                .terminal_at(a, &self.layer)
                .is_none_or(|(_, s)| s != net)
        {
            return Err("Selecciona dos terminales distintos de la misma red".into());
        }
        let min = via::rule(self.board(), &net, "min_track_width_mm", 0.2)?;
        if w < min {
            return Err(format!("Ancho mínimo {min} mm"));
        }
        let (dx, dy) = (target.0 - a.0, target.1 - a.1);
        let run = dx.abs().min(dy.abs());
        let mut error = String::new();
        let mut attempts = vec![];
        for elbow in [
            (a.0 + dx.signum() * run, a.1 + dy.signum() * run),
            (target.0 - dx.signum() * run, target.1 - dy.signum() * run),
        ] {
            let mut pts = vec![a];
            if distance(a, elbow) > 1e-8 && distance(elbow, target) > 1e-8 {
                pts.push(elbow);
            }
            pts.push(target);
            let json = json!({"net":net,"layer":self.layer,"width_mm":w,"points":pts});
            let shape = path(&json, false)?;
            match self.validate_track(&shape, &shape) {
                Ok(_) => {
                    return Ok(Some(Edit {
                        shapes: vec![],
                        json,
                    }));
                }
                Err(e) => {
                    error = e;
                    if attempts.last() != Some(&json) {
                        attempts.push(json)
                    }
                }
            }
        }
        if self.shove {
            for route in attempts {
                if let Ok(json) = self.shove_route(route) {
                    return Ok(Some(Edit {
                        json,
                        shapes: vec![],
                    }));
                }
            }
        }
        Err(error)
    }
    pub(super) fn board_check(&self) -> (String, bool) {
        let report = drc::check(self);
        (report.text, report.errors + report.warnings > 0)
    }
}

impl Workspace {
    pub fn from_sheet(s: &Value, title: &str) -> Result<Self, String> {
        let db: Value =
            serde_json::from_str(include_str!("../packages.json")).map_err(|e| e.to_string())?;
        let mut board = db["board"].clone();
        let (_, nets) = extract(s, false)?;
        let mut labels = HashMap::from([(-1, "0".to_owned())]);
        let mut candidates = vec![];
        let mut min = (f64::INFINITY, f64::INFINITY);
        let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut refs = HashSet::new();
        for (c, ns) in parts(s).iter().zip(&nets) {
            let k = kind(c);
            for (i, &n) in ns.iter().enumerate() {
                let lbl = if matches!(k, "NET_LABEL_IN" | "NET_LABEL_OUT") {
                    string(c, "sheet_label")
                } else if k == "IC555" {
                    c["timer_nodes"][i].as_str().unwrap_or_default()
                } else {
                    string(c, &format!("node{}", i + 1))
                };
                if !lbl.trim().is_empty() && n >= 0 {
                    labels.entry(n).or_insert_with(|| lbl.trim().into());
                }
            }
            if matches!(
                k,
                "GND"
                    | "NODE"
                    | "NET_LABEL_IN"
                    | "NET_LABEL_OUT"
                    | "PORT"
                    | "V"
                    | "VAC"
                    | "I"
                    | "FGEN"
                    | "OSC"
                    | "MULTIMETER"
                    | "LOGIC_STATE"
                    | "CLK"
            ) {
                continue;
            }
            if !refs.insert(name(c)) {
                return Err(format!("Referencia duplicada: {}", name(c)));
            }
            let packages = crate::ui::fp_names(k);
            let fp = string(c, "footprint_name");
            let fp = if fp.is_empty() {
                packages.first().map_or("", String::as_str)
            } else {
                fp
            };
            let Some(map) = db["maps"][k][fp].as_array() else {
                return Err(format!("{} ({k}): falta una huella compatible", name(c)));
            };
            if (1..=ns.len()).any(|i| !map.contains(&json!(i))) {
                return Err(format!("{}: faltan terminales en la huella", name(c)));
            }
            let p = pos(c);
            min = (min.0.min(p.0), min.1.min(p.1));
            max = (max.0.max(p.0), max.1.max(p.1));
            candidates.push((c, ns, map, fp));
        }
        if candidates.is_empty() {
            return Err("No hay componentes físicos en esta hoja".into());
        }
        for ns in &nets {
            for &n in ns {
                if !labels.contains_key(&n) {
                    let mut id = format!("N{}", n + 1);
                    while labels.values().any(|s| *s == id) {
                        id.push('_');
                    }
                    labels.insert(n, id);
                }
            }
        }
        let width = ((max.0 - min.0) * 0.1 + 20.).max(100.);
        let height = ((max.1 - min.1) * 0.1 + 20.).max(80.);
        board["width_mm"] = json!(width);
        board["height_mm"] = json!(height);
        board["outline"] = json!([0, 0, width, height]);
        let mut footprints = vec![];
        for (c, ns, map, fp) in candidates {
            let (x, y) = pos(c);
            let angle = num(c, "angle", 0.);
            let (sine, cosine) = angle.to_radians().sin_cos();
            for mut pkg in list(&db["packages"], fp).to_vec() {
                let delta = mm(&pkg);
                pkg["x_mm"] = json!(10. + (x - min.0) * 0.1 + cosine * delta.0 - sine * delta.1);
                pkg["y_mm"] = json!(10. + (y - min.1) * 0.1 + sine * delta.0 + cosine * delta.1);
                pkg["angle"] = json!(angle);
                pkg["reference"] = json!(format!("{}{}", name(c), string(&pkg, "reference")));
                if string(&pkg, "component_type").is_empty() {
                    pkg["component_type"] = json!(kind(c));
                    pkg["value"] = json!(if matches!(
                        kind(c),
                        "R" | "C" | "C_ELECTROLYTIC" | "C_CERAMIC" | "POT" | "L"
                    ) {
                        si(value(c), string(c, "unit"))
                    } else {
                        kind(c).to_owned()
                    });
                }
                for pad in pkg["pads"].as_array_mut().unwrap() {
                    let pad_no = string(pad, "net")
                        .parse::<usize>()
                        .map_err(|_| "Invalid package pad")?;
                    let pin = map[pad_no - 1].as_u64().ok_or("Invalid package pin")? as usize;
                    let net = if pin == 0 {
                        "?".into()
                    } else {
                        labels[ns.get(pin - 1).ok_or("Unknown schematic pin")?].clone()
                    };
                    pad["net"] = json!(net);
                }
                footprints.push(pkg);
            }
        }
        board["footprints"] = Value::Array(footprints);
        board["warnings"] = json!([
            "Initial placement only. Check pin mapping, clearances and routing before fabrication."
        ]);
        let source = serde_json::to_vec_pretty(
            &json!({"format":"nodalab-pcb","version":"1.0","source_circuit":title,"board":board}),
        )
        .map_err(|e| e.to_string())?;
        let mut w = Self::from_bytes(
            format!("{}.kpcb", title.trim_end_matches(".csin")),
            source,
            false,
        )?;
        w.generated_unsaved = true;
        w.status = "Colocación inicial. Verifica las redes y los encapsulados.".into();
        Ok(w)
    }
}

impl Workspace {
    pub(super) fn artwork_edit(
        &self,
        ink: &Ink,
        p: Pt,
        w: f64,
        layer: &str,
        invert: bool,
    ) -> Result<Edit, String> {
        let h = w * ink.h as f64 / ink.w as f64;
        let [x, y, u, v] = self.board_outline()?;
        if p.0 - w / 2. < x || p.0 + w / 2. > u || p.1 - h / 2. < y || p.1 + h / 2. > v {
            return Err("Artwork outside the PCB".into());
        }
        let rectangles = ink.rectangles(invert);
        if rectangles.is_empty() {
            return Err("No visible ink. Try inverting the image.".into());
        }
        let json = json!({"layer":layer,"x_mm":p.0,"y_mm":p.1,"width_mm":w,"angle":0.,"rows":ink.h,"columns":ink.w,"rectangles":rectangles});
        Ok(Edit {
            shapes: artwork(&json)?,
            json,
        })
    }
}
