use super::*;

pub const MATERIALS: &[&str] = &[
    "Si",
    "Ge",
    "SiGe",
    "GaAs",
    "GaN",
    "SiC",
    "InP",
    "SiO₂",
    "Si₃N₄",
    "HfO₂",
    "Cu",
    "Al",
    "W",
    "TiN",
];
pub fn layer_name(layer: &str) -> &'static str {
    match layer {
        "1/0" => "Activ",
        "5/0" => "GatPoly",
        "6/0" => "Cont",
        "8/0" => "Metal1",
        "10/0" => "Metal2",
        "14/0" => "pSD",
        "31/0" => "NWell",
        "30/0" => "Metal3",
        "50/0" => "Metal4",
        "67/0" => "Metal5",
        _ => layer
            .strip_suffix("/100")
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| i.checked_sub(200))
            .and_then(|i| MATERIALS.get(i))
            .copied()
            .unwrap_or(""),
    }
}
// Same HSV palette as SiliconWorkspace. Datatypes of one mask stay distinct.
fn color(layer: u64, data: u64) -> Color {
    let hue = ((layer % 360 * 137 + data % 360 * 37 + 20) % 360) as f32 / 60.;
    let v = 242. / 255.;
    let c = v * 150. / 255.;
    let x = c * (1. - (hue % 2. - 1.).abs());
    let m = v - c;
    let (r, g, b) = match hue as u8 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    Color::from_rgb(r + m, g + m, b + m)
}
#[derive(Clone, Copy)]
struct Placement {
    offset: Pt,
    x: Pt,
    y: Pt,
}
impl Placement {
    fn apply(self, (x, y): Pt) -> Pt {
        (
            self.offset.0 + self.x.0 * x + self.y.0 * y,
            self.offset.1 + self.x.1 * x + self.y.1 * y,
        )
    }
    fn child(self, p: Pt, shape: &Value) -> Self {
        let (s, c) = num(shape, "angle", 0.).to_radians().sin_cos();
        let scale = num(shape, "scale", 1.);
        let m = if shape["mirror"] == true {
            -scale
        } else {
            scale
        };
        let vector = |x, y| (self.x.0 * x + self.y.0 * y, self.x.1 * x + self.y.1 * y);
        Self {
            offset: self.apply(p),
            x: vector(c * scale, s * scale),
            y: vector(-s * m, c * m),
        }
    }
}
const ROOT: Placement = Placement {
    offset: (0., 0.),
    x: (1., 0.),
    y: (0., -1.),
};
fn geometry(shape: &Value, t: Placement) -> Result<Shape, String> {
    let layer = shape["layer"][0].as_u64().ok_or("Missing layer")?;
    let data = shape["layer"][1].as_u64().ok_or("Missing datatype")?;
    let mut pts = points(shape, "xy")?;
    if pts.len() >= 2 && shape["cap"] == 4 {
        let n = pts.len();
        for (i, j, e) in [(0, 1, 0), (n - 1, n - 2, 1)] {
            let a = pts[i];
            let b = pts[j];
            let factor =
                shape["extensions"][e].as_f64().unwrap_or_default() / distance(a, b).max(1.);
            pts[i] = (a.0 + (a.0 - b.0) * factor, a.1 + (a.1 - b.1) * factor);
        }
    }
    let z = t.x.0.hypot(t.x.1);
    if !(1e-12..=1e12).contains(&z) {
        return Err("Invalid cumulative scale".into());
    }
    let pts = pts.into_iter().map(|p| t.apply(p)).collect();
    let mut g = Shape::new(
        &format!("{layer}/{data}"),
        pts,
        color(layer, data),
        num(shape, "width", 0.) * z,
        shape.get("width").is_none() && shape.get("label").is_none(),
    );
    g.label = string(shape, "label").to_owned();
    Ok(g)
}
// A MOS can occupy a dedicated cell or a consecutive run of elements in
// a larger cell. Compare every polygon against the generator at its origin.
#[derive(Clone)]
struct Device {
    start: usize,
    end: usize,
    terminals: usize,
    legacy: Option<[[i32; 2]; 5]>,
}
fn device(shapes: &[Value], start: usize) -> Option<Device> {
    let active = shapes.first()?;
    if active["layer"] != json!([1, 0]) || shapes.get(1)?["layer"] != json!([14, 0]) {
        return None;
    }
    let origin = [active["xy"][0][0].as_i64()?, active["xy"][0][1].as_i64()?];
    let pmos = shapes.get(2)?["layer"] == json!([31, 0]);
    let mut metal = vec![];
    let mut active_count = 0;
    for (i, s) in shapes.iter().enumerate() {
        if s["layer"] == json!([1, 0]) {
            active_count += 1;
        }
        if active_count > 2
            || s.get("width").is_some()
            || s.get("ref").is_some()
            || s.get("label").is_some()
        {
            return None;
        }
        if s["layer"] == json!([8, 0]) {
            metal.push(s);
            if i > 0 && shapes[i - 1]["layer"] == json!([5, 0]) {
                break;
            }
        }
    }
    let count = metal.len();
    if !(4..=35).contains(&count) {
        return None;
    }
    let w = active["xy"][2][1].as_i64()?.checked_sub(origin[1])?;
    let l = metal[2]["xy"][0][0]
        .as_i64()?
        .checked_sub(metal[1]["xy"][0][0].as_i64()?)?
        .checked_sub(600)?;
    let expected = engine::transistor(pmos, w, l, (count - 3) as i64, origin).ok()?;
    let model = expected.as_array()?;
    let mut legacy = None;
    for (i, (actual, target)) in shapes.get(..model.len())?.iter().zip(model).enumerate() {
        if actual["layer"] != target["layer"]
            || actual.get("width").is_some()
            || actual.get("label").is_some()
        {
            return None;
        }
        if actual["xy"] == target["xy"] {
            continue;
        }
        if !pmos || i != 1 {
            return None;
        }
        let fixed: [[i32; 2]; 5] = serde_json::from_value(target["xy"].clone()).ok()?;
        let old = fixed.map(|[x, y]| {
            [
                x,
                if i64::from(y) < origin[1] {
                    y + 100
                } else {
                    y - 100
                },
            ]
        });
        if actual["xy"] != json!(old) {
            return None;
        }
        legacy = Some(fixed);
    }
    Some(Device {
        start,
        end: start + model.len(),
        terminals: count,
        legacy,
    })
}
fn devices(shapes: &[Value]) -> Vec<Device> {
    let mut result = vec![];
    let mut i = 0;
    while i < shapes.len() {
        if let Some(d) = device(&shapes[i..], i) {
            i = d.end;
            result.push(d);
        } else {
            i += 1;
        }
    }
    result
}
fn mark_contacts(shapes: &mut [Shape], count: usize) {
    for (i, s) in shapes.iter_mut().filter(|s| s.layer == "8/0").enumerate() {
        s.terminal = Some(if i == 0 {
            'B'
        } else if i == count - 1 {
            'G'
        } else if i % 2 == 1 {
            'S'
        } else {
            'D'
        });
    }
}
struct Expansion<'a> {
    cells: BTreeMap<&'a str, &'a Value>,
    out: Vec<Shape>,
    budget: usize,
    instances: usize,
    contacts: BTreeMap<String, Vec<Device>>,
}
impl Expansion<'_> {
    fn walk(&mut self, root: &str, t: Placement, depth: usize) -> Result<(), String> {
        if depth > 64 {
            return Err("GDS hierarchy too deep".into());
        }
        let cell = *self.cells.get(root).ok_or("Unknown cell")?;
        let mut starts = Vec::new();
        for s in list(cell, "shapes") {
            starts.push(self.out.len());
            if let Some(child) = s["ref"].as_str() {
                let xy = points(s, "xy")?;
                let (cols, rows) = (
                    s["cols"].as_u64().unwrap_or(1),
                    s["rows"].as_u64().unwrap_or(1),
                );
                self.instances = self
                    .instances
                    .checked_sub((cols * rows) as usize)
                    .ok_or("GDS instance limit exceeded")?;
                let a = xy[0];
                let stride = |i: usize, n: u64| {
                    xy.get(i).map_or((0., 0.), |q| {
                        ((q.0 - a.0) / n as f64, (q.1 - a.1) / n as f64)
                    })
                };
                let dx = stride(1, cols);
                let dy = stride(2, rows);
                for i in 0..cols {
                    for j in 0..rows {
                        let q = (
                            a.0 + i as f64 * dx.0 + j as f64 * dy.0,
                            a.1 + i as f64 * dx.1 + j as f64 * dy.1,
                        );
                        self.walk(child, t.child(q, s), depth + 1)?;
                    }
                }
            } else {
                self.budget = self
                    .budget
                    .checked_sub(list(s, "xy").len().max(5))
                    .ok_or("Expanded GDS exceeds viewer limit")?;
                self.out.push(geometry(s, t)?);
            }
            if depth == 0 {
                for g in &mut self.out[*starts.last().unwrap()..] {
                    g.owner = starts.len() - 1;
                }
            }
        }
        for d in self
            .contacts
            .entry(root.into())
            .or_insert_with(|| devices(list(cell, "shapes")))
        {
            let start = starts[d.start];
            mark_contacts(&mut self.out[start..start + d.end - d.start], d.terminals);
        }
        Ok(())
    }
}
pub(super) fn expand(data: &Value, root: &str) -> Result<Vec<Shape>, String> {
    let mut work = Expansion {
        cells: list(data, "cells").iter().map(|c| (name(c), c)).collect(),
        out: vec![],
        budget: 2_000_000,
        instances: 250_000,
        contacts: BTreeMap::new(),
    };
    work.walk(root, ROOT, 0)?;
    Ok(work.out)
}
impl Workspace {
    pub(super) fn legacy_implants(&self) -> Vec<(String, usize, [[i32; 2]; 5])> {
        if (self.nm - 1.).abs() > 1e-8 {
            return vec![];
        }
        let cells: BTreeMap<_, _> = list(&self.data, "cells")
            .iter()
            .map(|c| (name(c), c))
            .collect();
        let mut todo = vec![self.root.as_str()];
        let mut seen = HashSet::new();
        let mut fixes = vec![];
        while let Some(cell) = todo.pop() {
            if !seen.insert(cell) {
                continue;
            }
            let Some(data) = cells.get(cell) else {
                continue;
            };
            let shapes = list(data, "shapes");
            todo.extend(shapes.iter().filter_map(|s| s["ref"].as_str()));
            for device in devices(shapes) {
                if let Some(xy) = device.legacy {
                    fixes.push((cell.to_string(), device.start + 1, xy));
                }
            }
        }
        fixes
    }
    pub(super) fn repair_implants(&mut self) -> Result<(), String> {
        let fixes = self.legacy_implants();
        if fixes.is_empty() {
            return Err("No legacy PMOS / Sin PMOS antiguos".into());
        }
        let mut ops = vec![];
        for (cell, at, points) in fixes {
            let mut s = self.local(&cell)?[at].clone();
            s["xy"] = json!(points);
            ops.push(self.patch(&cell, at, 1, vec![s])?);
        }
        self.commit_mask(ops, self.root.clone())?;
        self.status = "PMOS · pSD 200 → 300 nm · Verifica DRC".into();
        Ok(())
    }

    pub(super) fn mask_edit(&mut self, p: Pt) -> Result<Option<Edit>, String> {
        let dbu = |(x, y): Pt| -> Result<[i64; 2], String> {
            if x.abs() > i32::MAX as f64 || y.abs() > i32::MAX as f64 {
                return Err("Outside GDSII coordinates".into());
            }
            Ok([x.round() as i64, -y.round() as i64])
        };
        let target = dbu(p)?;
        let number = |s: &str| s.parse::<i64>().map_err(|_| "Invalid integer dimension");
        if matches!(self.mode, Mode::Mos(..) | Mode::Metal) && (self.nm - 1.).abs() > 1e-8 {
            return Err("SG13G2 tools require 1 nm per DBU".into());
        }
        let shapes = {
            let Some(a) = self.anchor else {
                self.anchor = Some(p);
                self.status = "Selecciona el segundo punto".into();
                return Ok(None);
            };
            let start = dbu(a)?;
            let (layer, datatype) = self.layer.split_once('/').ok_or("Invalid layer")?;
            let layer = number(layer)?;
            if self.mode == Mode::Metal {
                let obstacles = self
                    .shapes()
                    .filter(|s| {
                        s.layer == self.layer
                            && s.label.is_empty()
                            && !s.contains(a, s.width / 2.)
                            && !s.contains(p, s.width / 2.)
                    })
                    .map(|s| {
                        let [x, y, u, v] = s.bounds;
                        let d = s.width / 2.;
                        [
                            (x - d).floor() as i64,
                            (-v - d).floor() as i64,
                            (u + d).ceil() as i64,
                            (-y + d).ceil() as i64,
                        ]
                    })
                    .collect::<Vec<_>>();
                vec![engine::metal(
                    layer,
                    number(&self.width)?,
                    start,
                    target,
                    &obstacles,
                )?]
            } else {
                let [x, y] = start;
                let [u, v] = target;
                if x == u || y == v {
                    return Err("Empty rectangle".into());
                }
                vec![
                    json!({"layer":[layer,number(datatype)?],"xy":[[x,y],[u,y],[u,v],[x,v],[x,y]]}),
                ]
            }
        };
        let display = shapes
            .iter()
            .map(|s| geometry(s, ROOT))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(Edit {
            json: Value::Array(shapes),
            shapes: display,
        }))
    }
}

impl Workspace {
    pub(super) fn template(&self) -> Result<String, String> {
        if (self.nm - 1.).abs() > 1e-8
            || !self
                .root
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.$-".contains(&c))
        {
            return Err("DBU 1 nm · CMOS".into());
        }
        let shapes = self.local(&self.root)?;
        if shapes.iter().any(|s| s["label"] == "Y") {
            let shapes = shapes
                .iter()
                .filter(|s| s["layer"][1] != 22)
                .collect::<Vec<_>>();
            for key in mask_cells::GATES {
                let expected = mask_cells::gate(key)?;
                if expected.len() == shapes.len()
                    && shapes.iter().zip(expected).all(|(s, e)| {
                        s["layer"] == e["layer"]
                            && s["xy"] == e["xy"]
                            && s["label"] == e["label"]
                            && s.get("width").is_none()
                    })
                {
                    return Ok(mask_cells::reference(&self.root, key));
                }
            }
        }
        let mut sizes = [None; 2];
        let mut labels = BTreeMap::new();
        for s in self.local(&self.root)? {
            if s.get("label").is_some() && s["layer"][1] == 25 {
                let label = string(s, "label");
                labels.insert(label.to_ascii_lowercase(), label);
            }
            if let Some(child) = s["ref"].as_str() {
                let shapes = self.local(child)?;
                let d = device(shapes, 0).ok_or("Se requieren dos instancias MOS")?;
                let p = usize::from(shapes[2]["layer"] == json!([31, 0]));
                if d.terminals != 4
                    || d.end != shapes.len()
                    || sizes[p].is_some()
                    || s["cols"] != 1
                    || s["rows"] != 1
                    || num(s, "scale", 1.) != 1.
                {
                    return Err("Se requiere un inversor simple".into());
                }
                let m = shapes
                    .iter()
                    .filter(|s| s["layer"] == json!([8, 0]))
                    .collect::<Vec<_>>();
                sizes[p] = Some((
                    shapes[0]["xy"][2][1].as_i64().unwrap()
                        - shapes[0]["xy"][0][1].as_i64().unwrap(),
                    m[2]["xy"][0][0].as_i64().unwrap() - m[1]["xy"][0][0].as_i64().unwrap() - 600,
                ));
            }
        }
        let [Some((nw, nl)), Some((pw, pl))] = sizes else {
            return Err("Selecciona una celda con un NMOS y un PMOS".into());
        };
        let [y, a, v, g] = [["out", "y"], ["in", "a"], ["vdd", "vcc"], ["vss", "gnd"]]
            .map(|[x, y]| labels.get(x).or(labels.get(y)).copied().unwrap_or(x));
        Ok(format!(
            ".SUBCKT {} {y} {a} {v} {g}\nMN0 {y} {a} {g} {g} sg13_lv_nmos m=1 w={nw}n l={nl}n ng=1\nMP0 {y} {a} {v} {v} sg13_lv_pmos m=1 w={pw}n l={pl}n ng=1\n.ENDS\n",
            self.root
        ))
    }
}
// Project a child marker through the first reachable instance. Array references
// use the origin of the first member. Never treat child coordinates as top-level.
pub(super) fn project_marker(data: &Value, top: &str, cell: &str, b: [f64; 4]) -> Option<[f64; 4]> {
    let cells = list(data, "cells")
        .iter()
        .map(|c| (name(c), c))
        .collect::<BTreeMap<_, _>>();
    let mut stack = vec![(top, ROOT)];
    let mut seen = HashSet::new();
    while let Some((key, t)) = stack.pop() {
        if !seen.insert(key) {
            continue;
        }
        if key == cell {
            let [x, y, u, v] = b;
            let p = [(x, -y), (x, -v), (u, -y), (u, -v)].map(|pt| t.apply(pt));
            let mut r = [p[0].0, p[0].1, p[0].0, p[0].1];
            for (x, y) in p {
                r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
            }
            return Some(r);
        }
        for s in list(cells.get(key)?, "shapes").iter().rev() {
            if let Some(child) = s["ref"].as_str() {
                stack.push((child, t.child(points(s, "xy").ok()?[0], s)));
            }
        }
    }
    None
}

#[cfg(test)]
mod implant_tests {
    use super::*;

    #[test]
    fn repair_only_generated_legacy_pmos_and_preserve_other_records() {
        let mut shapes = engine::transistor(true, 1000, 130, 2, [2000, 4000]).unwrap();
        let new = engine::new_layout().unwrap();
        let mut all = shapes.as_array().unwrap().clone();
        for p in shapes[1]["xy"].as_array_mut().unwrap() {
            let y = p[1].as_i64().unwrap();
            p[1] = json!(if y < 4000 { y + 100 } else { y - 100 });
        }
        let mut custom = shapes.clone();
        custom[1]["xy"][1][0] = json!(2300);
        let unrelated = engine::transistor(false, 800, 130, 1, [9000, 4000]).unwrap();
        let encode = |list: &[Value]| engine::append_layout(&new, "TOP", list).unwrap();
        let mut old = shapes.as_array().unwrap().clone();
        for v in [&mut old, &mut all] {
            v.extend_from_slice(custom.as_array().unwrap());
            v.extend_from_slice(unrelated.as_array().unwrap());
        }
        let src = encode(&old);
        let mut w = Workspace::from_bytes("old.gds".into(), src.clone(), true).unwrap();
        assert_eq!(w.legacy_implants().len(), 1);
        w.event(Event::RepairPmos);
        assert!(w.dirty());
        assert_eq!(w.source, src);
        assert_eq!(w.bytes().unwrap(), encode(&all));
        assert!(w.legacy_implants().is_empty());
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), src);
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), encode(&all));
    }
}
