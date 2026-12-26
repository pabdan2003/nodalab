// SPDX-License-Identifier: MIT
//! Commit an edit only when the ordinary schematic extractor sees exactly
//! the same pin partition as the physical sockets. No simulation overrides.
use super::*;
type Nets = Vec<Vec<isize>>;

pub(super) fn space(s: &Value) -> Pt {
    let x = parts(s)
        .iter()
        .flat_map(pins)
        .chain(wires(s).iter().flat_map(wire))
        .map(|p| p.0)
        .fold(-160., f64::max);
    ((x / 20.).ceil() * 20. + 160., 0.)
}

impl Assembly {
    pub(super) fn targets(&self, s: &Value) -> Result<Nets, String> {
        let roots = self.roots();
        let root = |h| roots[self.strip(h)];
        let g = root(NEG[0]);
        let mut ids = BTreeMap::from([(g, -1)]);
        let mut id = |h| {
            let next = ids.len() as isize - 1;
            *ids.entry(root(h)).or_insert(next)
        };
        if self.rails[0] != 0 && self.rails[1] != 0 && root(POS[0]) == root(POS[1]) {
            return Err("MB102 · Separa los dos rieles activos".into());
        }
        let mut result = vec![];
        for (i, c) in parts(s).iter().enumerate() {
            let n = if let Some(k) = self.sources.iter().position(|&v| v == Some(i)) {
                let positive = POS[k];
                if self.rails[k] != 0 && root(positive) == g {
                    return Err("MB102 · Cortocircuito entre + y GND".into());
                }
                // An OFF output leaves its schematic terminal isolated.
                vec![
                    -1,
                    if self.rails[k] == 0 {
                        -(2 + k as isize)
                    } else {
                        id(positive)
                    },
                ]
            } else if kind(c) == "GND" {
                vec![-1]
            } else {
                self.pins[i].iter().map(|&p| id(p)).collect()
            };
            result.push(n);
        }
        Ok(result)
    }

    pub(super) fn apply(&mut self, s: &mut Value) -> Result<(), String> {
        for k in 0..2 {
            let v = self.rails[k];
            if v == 0 {
                continue;
            }
            let i = if let Some(i) = self.sources[k] {
                i
            } else {
                let mut c = catalog::create(s, "V", space(s));
                c["node1"] = json!("0");
                c["mb102"] = json!(k);
                let i = parts(s).len();
                s["components"].as_array_mut().unwrap().push(c);
                self.pins.push(vec![]);
                self.sources[k] = Some(i);
                i
            };
            s["components"][i]["value"] = json!(v as f64 / 10.);
        }
        let target = self.targets(s)?;
        if !parts(s).iter().any(|c| kind(c) == "GND")
            && target.iter().flatten().any(|&v| v == -1)
            && self.sources.iter().all(Option::is_none)
        {
            let c = catalog::create(s, "GND", space(s));
            s["components"].as_array_mut().unwrap().push(c);
            self.pins.push(vec![]);
        }
        let target = self.targets(s)?;
        route(s, &target)?;
        let nets = extract(s, false)?.1;
        self.signature = signature(s, &nets, self.sources, self.cols);
        s["breadboard"] = self.data();
        Ok(())
    }
}

// Each existing node may connect to just one intended node. The inverse
// mapping detects open circuits when checking the completed drawing.
fn compatible(actual: &Nets, wanted: &Nets) -> bool {
    let mut map = BTreeMap::from([(-1, -1)]);
    actual
        .iter()
        .flatten()
        .zip(wanted.iter().flatten())
        .all(|(&a, &b)| *map.entry(a).or_insert(b) == b)
}
pub(super) fn same(a: &Nets, b: &Nets) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(p, q)| p.len() == q.len())
        && compatible(a, b)
        && compatible(b, a)
}
fn route(s: &mut Value, target: &Nets) -> Result<(), String> {
    let mut wire_ids = vec![];
    let mut actual = extract_with_wires(s, false, Some(&mut wire_ids))?.1;
    if same(&actual, target) {
        return Ok(());
    }
    let mut split = HashSet::new();
    let mut assigned = BTreeMap::from([(-1, -1)]);
    for (&n, &t) in actual.iter().flatten().zip(target.iter().flatten()) {
        if *assigned.entry(n).or_insert(t) != t {
            split.insert(n);
        }
    }
    if !split.is_empty() {
        let mut kept = vec![];
        for (w, n) in wires(s).iter().zip(wire_ids) {
            if n.is_some_and(|v| split.contains(&v)) {
                if !list(w, "test_points").is_empty() {
                    return Err(
                        "Mueve la sonda del cable a un terminal antes de desconectar esta red"
                            .into(),
                    );
                }
            } else {
                kept.push(w.clone())
            }
        }
        s["wires"] = Value::Array(kept);
        for (i, ns) in actual.iter().enumerate() {
            for (j, n) in ns.iter().enumerate() {
                if split.contains(n) && target[i][j] != -1 {
                    let c = &mut s["components"][i];
                    let key = format!("node{}", j + 1);
                    if matches!(string(c, &key).to_ascii_lowercase().as_str(), "0" | "gnd") {
                        c[key] = json!("")
                    }
                }
            }
        }
        // Touching symbols have no wire to remove. Separate only those pins
        // which now belong to different strips, then restore remaining links.
        let mut fixed = vec![];
        for (i, targets) in target.iter().enumerate() {
            let c = &parts(s)[i];
            let ps = pins(c);
            let overlaps = |dx: f64| {
                ps.iter()
                    .zip(targets)
                    .any(|(&(x, y), n)| fixed.iter().any(|&(q, m)| m != *n && near((x + dx, y), q)))
            };
            if overlaps(0.) {
                let dx = (1..=24)
                    .flat_map(|k| [k as f64 * 40., k as f64 * -40.])
                    .find(|&d| !overlaps(d))
                    .ok_or("Sin espacio para separar terminales")?;
                let x = pos(c).0 + dx;
                s["components"][i]["x"] = json!(x);
            }
            fixed.extend(pins(&parts(s)[i]).into_iter().zip(targets.iter().copied()));
        }
        actual = extract(s, false)?.1;
        if !compatible(&actual, target) {
            return Err(
                "Separa primero los pines superpuestos o las etiquetas de red en 2D".into(),
            );
        }
    }
    let mut groups = BTreeMap::<isize, Vec<(usize, usize, Pt)>>::new();
    for (i, c) in parts(s).iter().enumerate() {
        for (j, p) in pins(c).into_iter().enumerate() {
            groups.entry(target[i][j]).or_default().push((i, j, p));
        }
    }
    for (net, mut group) in groups {
        if net == -1 {
            group.sort_by_key(|&(i, j, _)| actual[i][j] != -1)
        }
        for k in 1..group.len() {
            let (i, j, p) = group[k];
            if actual[i][j] == actual[group[0].0][group[0].1] {
                continue;
            }
            let mut others = group[..k].to_vec();
            others.sort_by(|a, b| distance(a.2, p).total_cmp(&distance(b.2, p)));
            let mut linked = false;
            for (_, _, q) in others {
                if let Some(n) = link(s, p, q, target)? {
                    actual = n;
                    linked = true;
                    break;
                }
            }
            if !linked {
                return Err(
                    "Sin ruta libre en 2D. Separa los componentes y vuelve a intentarlo.".into(),
                );
            }
        }
    }
    if same(&actual, target) {
        Ok(())
    } else {
        Err("No se pudo representar esta conexión en el esquema".into())
    }
}

fn link(s: &mut Value, p: Pt, q: Pt, target: &Nets) -> Result<Option<Nets>, String> {
    let mut routes = vec![vec![p, (p.0, q.1), q], vec![p, (q.0, p.1), q]];
    for delta in [0., 40., -40., 80., -80., 120., -120.] {
        let x = ((p.0 + q.0) / 40.).round() * 20. + delta;
        let y = ((p.1 + q.1) / 40.).round() * 20. + delta;
        routes.push(vec![p, (x, p.1), (x, q.1), q]);
        routes.push(vec![p, (p.0, y), (q.0, y), q]);
    }
    routes.push(vec![p, q]);
    let n = wires(s).len();
    for route in routes {
        s["wires"].as_array_mut().unwrap().extend(
            route
                .windows(2)
                .filter(|a| a[0] != a[1])
                .map(|a| line(a[0], a[1])),
        );
        let result = extract(s, false)?.1;
        if compatible(&result, target) {
            return Ok(Some(result));
        }
        s["wires"].as_array_mut().unwrap().truncate(n);
    }
    Ok(None)
}
