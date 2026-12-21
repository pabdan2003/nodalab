// SPDX-License-Identifier: MIT
//! Net names belong to the owning cell. Geometry includes all instances.
use super::*;
const METAL: [i64; 5] = [8, 10, 30, 50, 67];
const VIA: [i64; 4] = [19, 29, 49, 66];
fn connected(a: i64, b: i64) -> bool {
    a == b
        || VIA.iter().enumerate().any(|(i, &v)| {
            (a == v && METAL[i..=i + 1].contains(&b)) || (b == v && METAL[i..=i + 1].contains(&a))
        })
}
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
pub(super) fn islands(data: &Value, top: &str, width: i64) -> Result<Value, String> {
    let cell = list(data, "cells")
        .iter()
        .find(|c| name(c) == top)
        .ok_or("Unknown cell")?;
    let geom = layout::expand(data, top)?;
    let mut conductors = geom
        .iter()
        .filter_map(|s| {
            let m = s.layer.strip_suffix("/0")?.parse::<i64>().ok()?;
            if !s.label.is_empty() || (!METAL.contains(&m) && !VIA.contains(&m)) {
                return None;
            }
            let [x, y, u, v] = s.bounds;
            let d = s.width / 2.;
            Some((
                m,
                s,
                [
                    (x - d).floor() as i64,
                    (-v - d).floor() as i64,
                    (u + d).ceil() as i64,
                    (-y + d).ceil() as i64,
                ],
            ))
        })
        .collect::<Vec<_>>();
    if conductors.len() > 3000 {
        return Err("Max. 3000 conductores".into());
    }
    conductors.sort_by_key(|c| c.2[0]);
    let mut parent = (0..conductors.len()).collect::<Vec<_>>();
    let mut budget = 20_000_000usize;
    for (i, &(m, s, b)) in conductors.iter().enumerate() {
        for (j, &(k, t, c)) in conductors.iter().enumerate().skip(i + 1) {
            if c[0] > b[2] {
                break;
            }
            if b[1] > c[3] || c[1] > b[3] || !connected(m, k) {
                continue;
            }
            budget = budget
                .checked_sub(s.points.len() * t.points.len())
                .ok_or("Routing geometry limit")?;
            if tracks::touches(s, t, 0.) || (s.filled && s.contains(t.points[0], 0.)) {
                let a = root(&mut parent, i);
                let b = root(&mut parent, j);
                parent[a] = b;
            }
        }
    }
    let mut owners = BTreeMap::new();
    let mut nets = BTreeMap::<&str, Vec<[i64; 3]>>::new();
    let mut count = 0;
    for pin in list(cell, "shapes")
        .iter()
        .filter(|s| s.get("label").is_some() && s["layer"][1] == 25)
    {
        let layer = pin["layer"][0].as_i64().ok_or("Invalid pin")?;
        if !METAL.contains(&layer) {
            continue;
        }
        count += 1;
        if count > 256 {
            return Err("Max. 256 terminales".into());
        }
        let key = string(pin, "label");
        let [x, y]: [i64; 2] =
            serde_json::from_value(pin["xy"][0].clone()).map_err(|_| "Invalid pin")?;
        let index = conductors
            .iter()
            .position(|(m, s, _)| *m == layer && s.contains((x as f64, -(y as f64)), s.width / 2.))
            .ok_or_else(|| format!("{key} · falta metal {layer}/0 · ({x}, {y})"))?;
        let owner = root(&mut parent, index);
        if let Some(other) = owners.insert(owner, key) {
            if key != other {
                return Err(format!("Cortocircuito · {key} ↔ {other} · ({x}, {y})"));
            }
        } else {
            nets.entry(key).or_default().push([x, y, layer]);
        }
    }
    nets.retain(|_, v| v.len() > 1);
    let blocks = conductors
        .iter()
        .enumerate()
        .map(|(i, (m, _, b))| json!({"layer":m,"rect":b,"net":owners.get(&root(&mut parent,i))}))
        .collect::<Vec<_>>();
    Ok(json!({"op":"nets","nets":nets,"blocks":blocks,"width":width}))
}
impl Workspace {
    pub(super) fn route_design(&mut self, all: bool) -> Result<(), String> {
        if (self.nm - 1.).abs() > 1e-8 {
            return Err("DBU 1 nm".into());
        }
        let width = self.width.parse::<i64>().map_err(|_| "W (nm)")?;
        let mut data = self.data.clone();
        let graph = list(&data, "cells")
            .iter()
            .map(|c| {
                (
                    name(c),
                    list(c, "shapes")
                        .iter()
                        .filter_map(|s| s["ref"].as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let hierarchy =
            engine::route_mask(&json!({"op":"hierarchy","cells":graph,"top":self.root}))?;
        let mut ops = vec![];
        let mut total = 0;
        for node in list(&hierarchy, "order") {
            let key = node.as_str().ok_or("Invalid hierarchy")?;
            if !all && key != self.root {
                continue;
            }
            let cell = self.local(key)?;
            if !cell
                .iter()
                .any(|s| s.get("label").is_some() && s["layer"][1] == 25)
            {
                continue;
            }
            let job = islands(&data, key, width)?;
            if job["nets"].as_object().unwrap().is_empty() {
                continue;
            }
            let routes = engine::route_mask(&job)?;
            let shapes = list(&routes, "shapes");
            ops.push(self.patch(key, cell.len(), 0, shapes.to_vec())?);
            let c = data["cells"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|c| name(c) == key)
                .unwrap();
            c["shapes"]
                .as_array_mut()
                .unwrap()
                .extend_from_slice(shapes);
            if !islands(&data, key, width)?["nets"]
                .as_object()
                .unwrap()
                .is_empty()
            {
                return Err(format!("Redes abiertas · {key}"));
            }
            total += job["nets"].as_object().unwrap().len();
        }
        if ops.is_empty() {
            self.status = "Sin redes abiertas · Usa terminales con el mismo nombre".into();
            return Ok(());
        }
        let n = ops.len();
        self.commit_mask(ops, self.root.clone())?;
        self.status = format!("Redes conectadas · {total} · Celdas · {n}");
        Ok(())
    }
}
