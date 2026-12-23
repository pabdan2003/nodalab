//! Keep the original tree, including metadata and component fields this editor
//! cannot interpret. Only change properties involved in a user edit.
use serde_json::{Value as Json, json};
use std::{collections::HashMap, io::Write, path::Path};
pub type Pt = (f64, f64);
pub fn num(c: &Json, k: &str, d: f64) -> f64 {
    c[k].as_f64().unwrap_or(d)
}
pub fn string<'a>(c: &'a Json, k: &str) -> &'a str {
    c[k].as_str().unwrap_or("")
}
pub fn kind(c: &Json) -> &str {
    string(c, "type")
}
pub fn name(c: &Json) -> &str {
    string(c, "name")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceError {
    Empty,
    Duplicate,
    Control,
}

pub fn validate_reference<'a>(
    s: &Json,
    index: usize,
    input: &'a str,
) -> Result<&'a str, ReferenceError> {
    let reference = input.trim();
    if reference.is_empty() {
        return Err(ReferenceError::Empty);
    }
    if reference.chars().any(char::is_control) {
        return Err(ReferenceError::Control);
    }
    if parts(s)
        .iter()
        .enumerate()
        .any(|(i, c)| i != index && name(c) == reference)
    {
        return Err(ReferenceError::Duplicate);
    }
    Ok(reference)
}

pub fn rename_wire_endpoints(s: &mut Json, old: &str, new: &str) {
    if old.is_empty() || old == new {
        return;
    }
    if let Some(wires) = s.get_mut("wires").and_then(Json::as_array_mut) {
        for wire in wires {
            for endpoint in ["start", "end"] {
                if wire[endpoint].as_str() == Some(old) {
                    wire[endpoint] = json!(new);
                }
            }
        }
    }
}
pub fn value(c: &Json) -> f64 {
    num(c, "value", 0.)
}
pub fn pos(c: &Json) -> Pt {
    (num(c, "x", 0.), num(c, "y", 0.))
}
pub fn wire(w: &Json) -> [Pt; 2] {
    [
        (num(w, "x1", 0.), num(w, "y1", 0.)),
        (num(w, "x2", 0.), num(w, "y2", 0.)),
    ]
}
pub fn line(a: Pt, b: Pt) -> Json {
    json!({"x1":a.0,"y1":a.1,"x2":b.0,"y2":b.1})
}
pub fn list<'a>(s: &'a Json, key: &str) -> &'a [Json] {
    s[key].as_array().map(Vec::as_slice).unwrap_or(&[])
}
pub fn parts(s: &Json) -> &[Json] {
    list(s, "components")
}
pub fn wires(s: &Json) -> &[Json] {
    list(s, "wires")
}
pub fn sheet(d: &Json, i: usize) -> &Json {
    if d["sheets"].is_array() {
        &d["sheets"][i]
    } else {
        d
    }
}
pub fn sheet_mut(d: &mut Json, i: usize) -> &mut Json {
    if d["sheets"].is_array() {
        &mut d["sheets"][i]
    } else {
        d
    }
}
pub fn empty() -> Json {
    json!({"version":"2.1","format":"nodalab-schematic","sheets":[{"name":"Principal","components":[],"wires":[]}]})
}
pub fn parse(bytes: &[u8]) -> Result<Json, String> {
    let j: Json = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if j.get("sheets").is_some() && list(&j, "sheets").is_empty() {
        return Err("Se esperaba al menos una hoja".into());
    }
    for i in 0..list(&j, "sheets").len().max(1) {
        let s = sheet(&j, i);
        let coords = |c: &Json, keys: &[&str]| {
            keys.iter()
                .all(|k| c[*k].as_f64().is_some_and(|n| n.abs() <= 1e8))
        };
        if !s["components"].is_array()
            || !s["wires"].is_array()
            || parts(s).iter().any(|c| {
                kind(c).is_empty()
                    || name(c).is_empty()
                    || (kind(c) == "SUBCKT" && !(1..=128).contains(&list(c, "ic_pins").len()))
                    || !coords(c, &["x", "y"])
                    || c.get("probes").is_some_and(|p| !p.is_array())
            })
            || wires(s)
                .iter()
                .any(|w| !coords(w, &["x1", "y1", "x2", "y2"]))
        {
            return Err(format!("Formato de esquema inválido en hoja {}", i + 1));
        }
    }
    Ok(j)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let save = || -> std::io::Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        Ok(())
    };
    save().map_err(|e| e.to_string())
}

pub fn transform(c: &Json, p: Pt) -> Pt {
    let (sn, cs) = num(c, "angle", 0.).to_radians().sin_cos();
    let (x, y) = pos(c);
    let u = if c["flip_x"] == true { -p.0 } else { p.0 };
    let v = if c["flip_y"] == true { -p.1 } else { p.1 };
    (x + cs * u - sn * v, y + sn * u + cs * v)
}
pub fn block_geometry(c: &Json) -> (Pt, Vec<Pt>) {
    let pins = list(c, "ic_pins");
    let side = |p: &Json| match string(p, "side") {
        "right" => 1,
        "top" => 2,
        "bottom" => 3,
        _ => 0,
    };
    let mut counts = [0; 4];
    for p in pins {
        counts[side(p)] += 1
    }
    let w = 70f64.max(24. * counts[2].max(counts[3]) as f64 + 20.);
    let h = 50f64.max(24. * counts[0].max(counts[1]) as f64 + 20.);
    let mut seen = [0; 4];
    let pts = pins
        .iter()
        .map(|p| {
            let i = side(p);
            seen[i] += 1;
            let k = seen[i] as f64 / (counts[i] + 1) as f64 - 0.5;
            match i {
                0 => (-w / 2. - 12., h * k),
                1 => (w / 2. + 12., h * k),
                2 => (w * k, -h / 2. - 12.),
                _ => (w * k, h / 2. + 12.),
            }
        })
        .collect();
    ((w, h), pts)
}
pub fn pins(c: &Json) -> Vec<Pt> {
    if let Some(g) = crate::boards::geometry(c) {
        return g.pins.into_iter().map(|(_, p)| transform(c, p)).collect();
    }
    let local = match crate::catalog::symbol(kind(c)) {
        "REGULATOR" => vec![(-50, 0), (0, 36), (50, 0)],
        "TEMP_SENSOR" => vec![(40, 0), (-40, 10), (-40, -10)],
        "RELAY" => vec![(-45, -20), (-45, 20), (45, -20), (45, 20)],
        "DPDT" => vec![
            (-50, -25),
            (40, -40),
            (40, -10),
            (-50, 25),
            (40, 10),
            (40, 40),
        ],
        "XFMR_CT" => vec![(-60, -20), (-60, 20), (60, -20), (60, 20), (60, 0)],
        "GND" | "NODE" => vec![(0, 0)],
        "PORT" => vec![(16, 0)],
        "SUBCKT" => {
            return block_geometry(c)
                .1
                .into_iter()
                .map(|p| transform(c, p))
                .collect();
        }
        "DFF" | "JKFF" | "TFF" | "SRFF" => vec![
            (40, -11),
            (-40, -11),
            (-40, 11),
            (0, -33),
            (0, 33),
            (40, 11),
        ],
        "NET_LABEL_IN" => vec![(15, 0)],
        "NET_LABEL_OUT" => vec![(-15, 0)],
        "LOGIC_STATE" | "CLK" => vec![(40, 0)],
        "MULTIMETER" => vec![(-40, 60), (40, 60)],
        "KEYPAD4X4" => crate::keypad::PINS.to_vec(),
        "BJT_NPN" | "BJT_PNP" | "NMOS" | "PMOS" | "2N7002" => vec![(40, -21), (40, 21), (-40, 0)],
        "OPAMP" => vec![(40, 0), (-40, 10), (-40, -10)],
        "TL082" => vec![(50, 0), (-50, 18), (-50, -18), (0, -44), (0, 44)],
        "SPDT" | "SPDT3" => vec![(-40, 0), (40, -20), (40, 20)],
        "IC555" => vec![
            (-80, 60),
            (-80, 20),
            (-80, -20),
            (-80, -60),
            (80, -60),
            (80, -20),
            (80, 20),
            (80, 60),
        ],
        "XFMR" => vec![(-60, -20), (-60, 20), (60, -20), (60, 20)],
        "BRIDGE" => vec![(-60, 0), (60, 0), (0, -60), (0, 60)],
        "OSC" => vec![(-40, -20), (-40, 20), (40, -20), (40, 20)],
        "COUNTER" => {
            let n = num(c, "dig_bits", 1.).clamp(1., 32.) as i32;
            let mut pins = (0..n)
                .map(|i| (40, (2 * i - n + 1) * 9))
                .collect::<Vec<_>>();
            pins.insert(1, (-40, 0));
            pins
        }
        "COMPARATOR" => vec![(40, 0), (-40, -10), (-40, 10)],
        "MUX2" => vec![(40, 0), (-40, -10), (-40, 10), (0, 40)],
        "AND" | "OR" | "XOR" | "NAND" | "NOR" | "NOT" => {
            let n = if kind(c) == "NOT" {
                1
            } else {
                num(c, "dig_inputs", 2.).clamp(2., 32.) as i32
            };
            let mut pts = vec![(40, 0)];
            pts.extend((0..n).map(|i| (-40, 20 * i - 10 * (n - 1))));
            pts
        }
        _ => vec![(-40, 0), (40, 0)],
    };
    local
        .into_iter()
        .map(|(u, v)| transform(c, (u as f64, v as f64)))
        .collect()
}
pub fn near(a: Pt, b: Pt) -> bool {
    (a.0 - b.0).abs() < 12. && (a.1 - b.1).abs() < 12.
}
pub fn distance(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
pub fn projection(p: Pt, [a, b]: [Pt; 2]) -> Pt {
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * x + (p.1 - a.1) * y) / (x * x + y * y).max(1e-12)).clamp(0., 1.);
    (a.0 + t * x, a.1 + t * y)
}

#[cfg(test)]
pub fn reposition(s: &mut Json, i: usize, to: Pt, rotation: f64) {
    reposition_many(s, &[(i, to)], rotation);
}
pub fn reposition_many(s: &mut Json, targets: &[(usize, Pt)], rotation: f64) {
    transform_selection(s, targets, rotation, &[], (0., 0.));
}
pub fn transform_selection(
    s: &mut Json,
    targets: &[(usize, Pt)],
    rotation: f64,
    selected: &[usize],
    delta: Pt,
) {
    let mut moved = Vec::new();
    for &(i, to) in targets {
        let c = &mut s["components"][i];
        let old = pins(c);
        c["x"] = json!(to.0);
        c["y"] = json!(to.1);
        if rotation != 0. {
            c["angle"] = json!((num(c, "angle", 0.) + rotation).rem_euclid(360.));
        }
        moved.extend(old.into_iter().zip(pins(c)));
    }
    reconnect(s, targets, selected, delta, moved);
}
pub(super) fn flip_many(s: &mut Json, targets: &[(usize, Pt)], horizontal: bool) {
    let key = if horizontal { "flip_x" } else { "flip_y" };
    let mut moved = Vec::new();
    for &(i, _) in targets {
        let c = &mut s["components"][i];
        let old = pins(c);
        c[key] = json!(c[key] != true);
        moved.extend(old.into_iter().zip(pins(c)));
    }
    reconnect(s, targets, &[], (0., 0.), moved);
}
pub fn replace_part(s: &mut Json, i: usize, c: Json) {
    let old = pins(&parts(s)[i]);
    let targets = [(i, pos(&c))];
    let moved = old.into_iter().zip(pins(&c)).collect();
    s["components"][i] = c;
    reconnect(s, &targets, &[], (0., 0.), moved);
}
fn reconnect(
    s: &mut Json,
    targets: &[(usize, Pt)],
    selected: &[usize],
    delta: Pt,
    mut moved: Vec<(Pt, Pt)>,
) {
    // Work from the original geometry so edits to one terminal cannot
    // accidentally create a junction for a subsequent terminal.
    let original = wires(s).iter().map(wire).collect::<Vec<_>>();
    let fixed = parts(s)
        .iter()
        .enumerate()
        .filter(|(j, _)| !targets.iter().any(|(i, _)| i == j))
        .flat_map(|(_, part)| pins(part))
        .collect::<Vec<_>>();
    let lines = s["wires"].as_array_mut().unwrap();
    let shifted = |(x, y): Pt| (x + delta.0, y + delta.1);
    // Selected bends move rigidly. Keep any taps left behind connected,
    // including wire ends that land in the middle of a selected segment.
    for &j in selected {
        let seg = original[j];
        for (p, x, y) in [(seg[0], "x1", "y1"), (seg[1], "x2", "y2")] {
            let q = shifted(p);
            lines[j][x] = json!(q.0);
            lines[j][y] = json!(q.1);
            if !moved.iter().any(|&(a, _)| near(a, p)) {
                moved.push((p, q));
            }
        }
        let endpoints = original
            .iter()
            .enumerate()
            .filter(|(i, _)| !selected.contains(i))
            .flat_map(|(_, w)| w);
        for &p in fixed.iter().chain(endpoints) {
            if distance(p, projection(p, seg)) < 12. && !moved.iter().any(|&(a, _)| near(a, p)) {
                moved.push((p, shifted(p)));
            }
        }
    }
    for &(a, b) in &moved {
        if a == b {
            continue;
        }
        let shared = fixed.iter().any(|p| near(*p, a))
            || moved.iter().any(|(p, q)| near(*p, a) && !near(*q, b));
        let mut touching = original
            .iter()
            .enumerate()
            .filter(|(i, w)| !selected.contains(i) && distance(a, projection(a, **w)) < 12.);
        let first = touching.next();
        if !shared {
            let Some((j, [start, end])) = first else {
                continue;
            };
            if touching.next().is_none() && (near(a, *start) || near(a, *end)) {
                let (x, y) = if distance(a, *start) < distance(a, *end) {
                    ("x1", "y1")
                } else {
                    ("x2", "y2")
                };
                lines[j][x] = json!(b.0);
                lines[j][y] = json!(b.1);
                continue;
            }
        }
        // An interior tap or a shared endpoint must stay at its original location.
        lines.push(line(a, b));
    }
}

pub(crate) struct Groups(pub Vec<usize>);
impl Groups {
    pub fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    pub fn union(&mut self, i: usize, j: usize) {
        let a = self.root(i);
        let b = self.root(j);
        self.0[a] = b;
    }
}

/// Match the schematic editor's 12-unit contact tolerance. Crossings without
/// a pin or endpoint on the other segment stay electrically separate.
pub fn nets(s: &Json) -> Result<(usize, Vec<Vec<isize>>), String> {
    extract(s, true)
}
pub fn extract(s: &Json, require_ground: bool) -> Result<(usize, Vec<Vec<isize>>), String> {
    extract_with_wires(s, require_ground, None)
}
pub fn extract_with_wires(
    s: &Json,
    require_ground: bool,
    wire_nets: Option<&mut Vec<Option<isize>>>,
) -> Result<(usize, Vec<Vec<isize>>), String> {
    if s.get("wires").is_none() && s.get("connections").is_some() {
        let net: Vec<Vec<isize>> =
            serde_json::from_value(s["connections"].clone()).map_err(|e| e.to_string())?;
        if net.len() != parts(s).len()
            || net.iter().zip(parts(s)).any(|(ns, c)| {
                ns.len() != pins(c).len()
                    || ns.is_empty()
                    || ns.iter().any(|n| !(-1..8192).contains(n))
            })
        {
            return Err("Conexiones de proyecto inválidas".into());
        }
        let count = (net.iter().flatten().max().copied().unwrap_or(-1) + 1) as usize;
        return finish_nets(s, count, net, require_ground);
    }
    let mut pts = vec![];
    let mut labels = vec![];
    let mut ids = vec![];
    for c in parts(s) {
        let mut group = vec![];
        for (i, p) in pins(c).into_iter().enumerate() {
            let label = match kind(c) {
                "GND" => "0",
                "NET_LABEL_IN" | "NET_LABEL_OUT" => string(c, "sheet_label"),
                "AND" | "OR" | "XOR" | "NAND" | "NOR" if i >= 3 => {
                    c["dig_input_nodes"][i - 3].as_str().unwrap_or("")
                }
                "IC555" => c["timer_nodes"][i].as_str().unwrap_or(""),
                _ => string(c, &format!("node{}", i + 1)),
            };
            // Explicit bridge names are additional net labels, including when
            // the pin is already wired. Keep the regular node names intact.
            if crate::logic::converter(kind(c)) && i == usize::from(kind(c) == "COMPARATOR") {
                let analog = string(c, "dig_analog_node").trim();
                if !analog.is_empty() {
                    labels.push((analog, pts.len()));
                }
            }
            if !label.trim().is_empty() {
                labels.push((label.trim(), pts.len()));
            }
            group.push(pts.len());
            pts.push(p);
        }
        ids.push(group);
    }
    let offset = pts.len();
    let lines = wires(s).iter().map(wire).collect::<Vec<_>>();
    pts.extend(lines.iter().flatten());
    if pts.len() > 5000 {
        return Err("Red demasiado grande para esta vista previa".into());
    }
    let mut g = Groups((0..pts.len()).collect());
    for (i, &p) in pts.iter().enumerate() {
        for (j, &q) in pts[..i].iter().enumerate() {
            if near(p, q) {
                g.union(i, j);
            }
        }
        for (j, &l) in lines.iter().enumerate() {
            if distance(p, projection(p, l)) < 12. {
                g.union(i, offset + 2 * j);
            }
        }
    }
    let mut names = HashMap::new();
    for (label, id) in labels {
        let key = if label.eq_ignore_ascii_case("gnd") {
            "0"
        } else {
            label
        };
        let first = *names.entry(key).or_insert(id);
        g.union(first, id);
    }
    let ground = match names.get("0") {
        Some(i) => g.root(*i),
        None => usize::MAX, // a physical board header may provide ground below
    };
    let mut indices = HashMap::new();
    let nums = ids
        .iter()
        .map(|pins| {
            pins.iter()
                .map(|&i| {
                    let r = g.root(i);
                    if r == ground {
                        return -1;
                    }
                    let next = indices.len() as isize;
                    *indices.entry(r).or_insert(next)
                })
                .collect()
        })
        .collect();
    if let Some(out) = wire_nets {
        out.extend((0..lines.len()).map(|i| {
            let r = g.root(offset + 2 * i);
            if r == ground {
                Some(-1)
            } else {
                indices.get(&r).copied()
            }
        }));
    }
    finish_nets(s, indices.len(), nums, require_ground)
}

fn finish_nets(
    s: &Json,
    count: usize,
    mut net: Vec<Vec<isize>>,
    require_ground: bool,
) -> Result<(usize, Vec<Vec<isize>>), String> {
    let count = crate::boards::join_contacts(parts(s), &mut net, count);
    if require_ground
        && !net.iter().flatten().any(|&n| n < 0)
        && !parts(s).iter().any(|c| crate::logic::digital(kind(c)))
    {
        return Err("Añade una tierra (GND) al circuito".into());
    }
    Ok((count, net))
}

pub fn parse_si(input: &str) -> Option<f64> {
    let t = input.trim();
    let (n, f) = match t.chars().last()? {
        c @ ('p' | 'n' | 'u' | 'µ' | 'μ' | 'm' | 'k' | 'K' | 'M' | 'G') => (
            &t[..t.len() - c.len_utf8()],
            match c {
                'p' => 1e-12,
                'n' => 1e-9,
                'u' | 'µ' | 'μ' => 1e-6,
                'm' => 1e-3,
                'k' | 'K' => 1e3,
                'M' => 1e6,
                _ => 1e9,
            },
        ),
        _ => (t, 1.),
    };
    let v = n.trim().replace(',', ".").parse::<f64>().ok()? * f;
    v.is_finite().then_some(v)
}
pub fn si(v: f64, unit: &str) -> String {
    let (factor, prefix) = match v.abs() {
        x if x >= 1e9 => (1e9, "G"),
        x if x >= 1e6 => (1e6, "M"),
        x if x >= 1e3 => (1e3, "k"),
        x if x >= 1. || x < 1e-15 => (1., ""),
        x if x >= 1e-3 => (1e-3, "m"),
        x if x >= 1e-6 => (1e-6, "µ"),
        x if x >= 1e-9 => (1e-9, "n"),
        _ => (1e-12, "p"),
    };
    let text = format!("{:.3}", v / factor);
    format!(
        "{} {prefix}{unit}",
        text.trim_end_matches('0').trim_end_matches('.')
    )
}
