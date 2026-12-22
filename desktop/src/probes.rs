// SPDX-License-Identifier: MIT
//! Schematic annotations. The measurement never creates a node or a wire.
use super::*;
use Selection::{Part, Wire};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quantity {
    Voltage,
    Current,
}
impl Quantity {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Voltage => "V",
            Self::Current => "I",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub owner: Selection,
    pub at: f64,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub target: Target,
    pub quantity: Quantity,
    pub offset: Pt,
    pub index: usize,
}
#[derive(Debug, Clone, Copy)]
pub enum Edit {
    Add(Target, Quantity, Pt),
    Move(Marker, Target),
    Label(Marker, Pt),
    Remove(Marker),
}

fn location(owner: Selection) -> (&'static str, usize) {
    match owner {
        Part(i) => ("components", i),
        Wire(i) => ("wires", i),
    }
}
fn fraction(p: Pt, [a, b]: [Pt; 2]) -> f64 {
    (distance(a, projection(p, [a, b])) / distance(a, b).max(1e-10)).clamp(0., 1.)
}
impl Target {
    pub fn point(self, s: &Value) -> Option<Pt> {
        match self.owner {
            Part(i) => pins(parts(s).get(i)?).get(self.at as usize).copied(),
            Wire(i) => {
                let [a, b] = wire(wires(s).get(i)?);
                Some((a.0 + (b.0 - a.0) * self.at, a.1 + (b.1 - a.1) * self.at))
            }
        }
    }
}
pub fn snap(s: &Value, p: Pt, scale: f64) -> Option<Target> {
    let mut best = 11. / scale;
    let mut target = None;
    for (i, c) in parts(s).iter().enumerate() {
        for (j, q) in pins(c).into_iter().enumerate() {
            let d = distance(p, q);
            if d < best {
                best = d;
                target = Some(Target {
                    owner: Part(i),
                    at: j as f64,
                });
            }
        }
    }
    if best * scale <= 6. {
        return target;
    }
    for (i, w) in wires(s).iter().enumerate() {
        let seg = wire(w);
        let d = distance(p, projection(p, seg));
        if d < best {
            best = d;
            target = Some(Target {
                owner: Wire(i),
                at: fraction(p, seg),
            });
        }
    }
    target
}
pub fn markers(s: &Value) -> impl Iterator<Item = Marker> + '_ {
    let terminals = parts(s).iter().enumerate().flat_map(|(i, c)| {
        list(c, "probes")
            .iter()
            .enumerate()
            .filter_map(move |(index, v)| {
                let key = v.as_str()?;
                let quantity = match key.as_bytes().first()? {
                    b'V' => Quantity::Voltage,
                    b'I' => Quantity::Current,
                    _ => return None,
                };
                let n = key.get(1..)?.parse::<usize>().ok()?.checked_sub(1)?;
                let p = *pins(c).get(n)?;
                let dx = if p.0 < pos(c).0 - 0.1 { -72. } else { 72. };
                let dy: f64 = if p.1 > pos(c).1 + 0.1 { 42. } else { -42. };
                let offset = &c["probe_offsets"][key];
                let row = list(c, "probes")[..index]
                    .iter()
                    .filter(|k| k.as_str().and_then(|k| k.get(1..)) == key.get(1..))
                    .count();
                Some(Marker {
                    target: Target {
                        owner: Part(i),
                        at: n as f64,
                    },
                    quantity,
                    index,
                    offset: (
                        num(offset, "dx", dx),
                        num(offset, "dy", dy + dy.signum() * 32. * row as f64),
                    ),
                })
            })
    });
    let branches = wires(s).iter().enumerate().flat_map(|(i, w)| {
        list(w, "test_points")
            .iter()
            .enumerate()
            .filter_map(move |(index, m)| {
                let quantity = match m["unit"].as_str()? {
                    "V" => Quantity::Voltage,
                    "I" => Quantity::Current,
                    _ => return None,
                };
                let at = m["at"].as_f64()?;
                if !(0.0..=1.).contains(&at) {
                    return None;
                }
                Some(Marker {
                    target: Target { owner: Wire(i), at },
                    quantity,
                    index,
                    offset: (num(m, "dx", 62.), num(m, "dy", -42.)),
                })
            })
    });
    terminals
        .chain(branches)
        .filter(|m| m.offset.0.abs() <= 1e5 && m.offset.1.abs() <= 1e5)
}
impl App {
    pub fn edit_probe(&mut self, edit: Edit) {
        let (old, new) = match edit {
            Edit::Add(t, q, d) => (None, Some((t, q, d))),
            Edit::Move(m, t) => (Some(m), Some((t, m.quantity, m.offset))),
            Edit::Label(m, d) => (Some(m), Some((m.target, m.quantity, d))),
            Edit::Remove(m) => (Some(m), None),
        };
        let s = self.sheet();
        if old.is_some_and(|m| !markers(s).any(|v| v == m)) {
            return;
        }
        if let Some((t, q, _)) = new {
            if t.point(s).is_none()
                || markers(s).any(|m| Some(m) != old && m.quantity == q && m.target == t)
            {
                return;
            }
        }
        self.save_history();
        if let Some(m) = old {
            let (k, i) = location(m.target.owner);
            let v = &mut self.edit()[k][i];
            let field = if matches!(m.target.owner, Part(_)) {
                "probes"
            } else {
                "test_points"
            };
            let a = v[field].as_array_mut().unwrap();
            let removed = a.remove(m.index);
            if a.is_empty() {
                v.as_object_mut().unwrap().remove(field);
            }
            if let Some(key) = removed.as_str()
                && let Some(offsets) = v["probe_offsets"].as_object_mut()
            {
                offsets.remove(key);
            }
        }
        if let Some((t, q, (dx, dy))) = new {
            let (k, i) = location(t.owner);
            let v = &mut self.edit()[k][i];
            let (field, item) = match t.owner {
                Part(_) => {
                    let key = format!("{}{}", q.symbol(), t.at as usize + 1);
                    if !v["probe_offsets"].is_object() {
                        v["probe_offsets"] = json!({});
                    }
                    v["probe_offsets"][&key] = json!({"dx":dx,"dy":dy});
                    ("probes", json!(key))
                }
                Wire(_) => (
                    "test_points",
                    json!({"unit":q.symbol(),"at":t.at,"dx":dx,"dy":dy}),
                ),
            };
            if !v[field].is_array() {
                v[field] = json!([]);
            }
            v[field].as_array_mut().unwrap().push(item);
        }
        self.select(None);
        self.tool = Tool::Select;
        self.notice(self.tr(
            "Drag the tip or label. Right-click the label to remove.",
            "Arrastra la punta o la etiqueta. Clic derecho en la etiqueta para quitar.",
        ));
    }
}

type Pin = (usize, usize);
#[derive(Default)]
pub struct Contacts {
    sides: [Vec<Pin>; 2],
    bypass: bool,
}
// Cut only the observed segment in a temporary connectivity graph. No new
// endpoint is introduced at the cursor, so a crossing cannot become a junction.
impl Contacts {
    pub fn trace(s: &Value, t: Target) -> Self {
        let mut result = Self::default();
        let Wire(cut) = t.owner else { return result };
        let lines = wires(s).iter().map(wire).collect::<Vec<_>>();
        let mut points = vec![];
        let mut terminals = vec![];
        for (i, c) in parts(s).iter().enumerate() {
            for (j, p) in pins(c).into_iter().enumerate() {
                points.push(p);
                terminals.push((i, j));
            }
        }
        let offset = points.len();
        points.extend(lines.iter().flatten().copied());
        if points.len() > 5000 {
            return result;
        }
        let mut groups = Groups((0..points.len()).collect());
        let left = offset + cut * 2;
        for (j, _) in lines.iter().enumerate() {
            if j != cut {
                groups.union(offset + 2 * j, offset + 2 * j + 1);
            }
        }
        for (i, &p) in points.iter().enumerate() {
            for (j, &q) in points[..i].iter().enumerate() {
                if near(p, q) {
                    groups.union(i, j);
                }
            }
            for (j, &line) in lines.iter().enumerate() {
                if i >= offset && (i - offset) / 2 == j {
                    continue;
                }
                let q = projection(p, line);
                if distance(p, q) < 12. {
                    let side =
                        usize::from(j == cut && fraction(q, line) > t.at.min(1. - f64::EPSILON));
                    groups.union(i, offset + 2 * j + side);
                }
            }
        }
        let roots = [groups.root(left), groups.root(left + 1)];
        result.bypass = roots[0] == roots[1];
        for (i, pin) in terminals.into_iter().enumerate() {
            let r = groups.root(i);
            if let Some(side) = roots.iter().position(|&v| v == r) {
                result.sides[side].push(pin);
            }
        }
        result
    }

    pub fn logic(&self, app: &App, m: Marker) -> bool {
        m.quantity == Quantity::Voltage
            && match m.target.owner {
                Part(i) => app.reading(i).is_some_and(|r| r.logic),
                Wire(_) => self
                    .sides
                    .iter()
                    .flatten()
                    .any(|&(i, _)| app.reading(i).is_some_and(|r| r.logic)),
            }
    }

    pub fn read(&self, app: &App, m: Marker) -> Option<f64> {
        self.read_row(app.sheet(), app.report.as_ref()?.rows.get(app.sample)?, m)
    }

    pub fn read_row(&self, sheet: &Value, row: &[Reading], m: Marker) -> Option<f64> {
        let current = m.quantity == Quantity::Current;
        let value = |(i, j): Pin| row.get(i)?.pin_value(j, current);
        if let Part(i) = m.target.owner {
            return value((i, m.target.at as usize));
        }
        if !current {
            return self.sides.iter().flatten().copied().find_map(value);
        }
        if self.bypass {
            return None;
        }
        // Positive direction is start → end. Prefer a single terminal and
        // never add AC magnitudes or assume zero current at a hidden branch.
        let mut order = [1, 0];
        order.sort_by_key(|&i| self.sides[i].len());
        order.into_iter().find_map(|side| {
            let mut sum = 0.;
            let mut n = 0;
            let mut ac = false;
            for &(i, j) in &self.sides[side] {
                let c = &parts(sheet)[i];
                if kind(c) == "NODE" {
                    continue;
                }
                if !string(c, &format!("node{}", j + 1)).trim().is_empty() {
                    return None;
                }
                ac |= row.get(i)?.ac;
                sum += value((i, j))?;
                n += 1;
            }
            if n == 0 || (n > 1 && ac) {
                return None;
            }
            Some(if side == 1 || ac { sum } else { -sum })
        })
    }
}

// Reparameterize along the route when inserting or removing a bend.
pub fn split(first: &mut Value, second: &mut Value) {
    let [a, j] = wire(first);
    let b = wire(second)[1];
    let cut = distance(a, j) / (distance(a, j) + distance(j, b));
    let mut left = vec![];
    let mut right = vec![];
    for mut m in list(first, "test_points").iter().cloned() {
        let t = num(&m, "at", 0.);
        if t <= cut {
            m["at"] = json!(t / cut);
            left.push(m);
        } else {
            m["at"] = json!((t - cut) / (1. - cut));
            right.push(m);
        }
    }
    if !left.is_empty() || !right.is_empty() {
        first["test_points"] = json!(left);
        second["test_points"] = json!(right);
    }
}
pub fn merge(dest: &mut Value, first: &Value, second: &Value, joint: Pt) {
    let mut points = vec![];
    let [a, b] = wire(dest);
    let mut total = 0.;
    let line_length = |w: &Value| {
        let [u, v] = wire(w);
        distance(u, v)
    };
    let len = line_length(first) + line_length(second);
    for w in if wire(first)[0] == joint {
        [second, first]
    } else {
        [first, second]
    } {
        let [u, v] = wire(w);
        let reversed = distance(u, a) + distance(v, b) > distance(v, a) + distance(u, b);
        for mut m in list(w, "test_points").iter().cloned() {
            let t = num(&m, "at", 0.);
            m["at"] = json!((total + line_length(w) * if reversed { 1. - t } else { t }) / len);
            points.push(m);
        }
        total += line_length(w);
    }
    if !points.is_empty() {
        dest["test_points"] = json!(points);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Quantity::*;
    #[test]
    fn branch_readings_follow_wire_direction_and_do_not_load_the_circuit() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../examples/light-divider.csin")).unwrap(),
            "divider".into(),
        );
        let s = app.sheet();
        let before = extract(s, false).unwrap();
        let report = Arc::new(sim::run(s, Analysis::Dc).unwrap());
        app.accept(Ok(report.clone()));
        let mut sample = |p, q| {
            let t = snap(app.sheet(), p, 1.).unwrap();
            app.edit_probe(Edit::Add(t, q, (62., -42.)));
            let m = markers(app.sheet())
                .find(|m| m.target == t && m.quantity == q)
                .unwrap();
            Contacts::trace(app.sheet(), t).read(&app, m).unwrap()
        };
        let v = sample((100., -119.), Voltage);
        let feed = sample((100., -120.), Current);
        let meter = sample((200., -120.), Current);
        let load = sample((160., -80.), Current);
        assert!((v - 2.498750624687656).abs() < 1e-10);
        assert!((feed - 0.00025012493753).abs() < 1e-12);
        assert!(load > 0. && meter > 0. && (feed - meter - load).abs() < 1e-12);
        assert!((sample((0., 120.), Current) + feed).abs() < 1e-12);
        assert_eq!(before, extract(app.sheet(), false).unwrap());
        assert!(Arc::ptr_eq(&report, app.report.as_ref().unwrap()));
        let saved = parse(&serde_json::to_vec(app.doc.as_ref()).unwrap()).unwrap();
        assert_eq!(
            markers(sheet(&saved, 0))
                .filter(|m| matches!(m.target.owner, Wire(_)))
                .count(),
            5
        );
    }
    #[test]
    fn bend_roundtrip_keeps_fraction_and_count() {
        let original = json!({"x1":0,"y1":0,"x2":100,"y2":100,"test_points":[{"at":0.25,"unit":"V"},{"at":0.75,"unit":"I"}]});
        let mut first = original.clone();
        first["x2"] = json!(0);
        let mut second = original.clone();
        second["y1"] = json!(100);
        split(&mut first, &mut second);
        assert_eq!(list(&first, "test_points").len(), 1);
        assert_eq!(list(&second, "test_points").len(), 1);
        let mut joined = line((0., 0.), (100., 100.));
        merge(&mut joined, &first, &second, (0., 100.));
        assert_eq!(joined["test_points"], original["test_points"]);
    }
    #[test]
    fn crossing_is_not_a_junction_and_loops_are_ambiguous() {
        let mut s = json!({"components":[{"type":"R","x":-140,"y":0},{"type":"R","x":140,"y":0},{"type":"R","x":40,"y":100}],
           "wires":[line((-100.,0.),(100.,0.)),line((0.,-100.),(0.,100.))]});
        let t = snap(&s, (0., 0.), 1.).unwrap();
        let c = Contacts::trace(&s, t);
        assert_eq!(c.sides, [vec![(0, 1)], vec![(1, 0)]]);
        assert!(!c.bypass);
        s["wires"]
            .as_array_mut()
            .unwrap()
            .push(line((-100., 0.), (100., 0.)));
        assert!(Contacts::trace(&s, t).bypass);
    }
}
