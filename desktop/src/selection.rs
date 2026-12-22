//! Multiple selection. Transform all terminals from the same geometry snapshot.
use super::*;
use Selection::{Part, Wire};

// Translate an immutable set of selected items using one geometry snapshot.
// Both the drag preview and the saved edit use this, including branches.
pub(super) fn translate_items(s: &mut Value, items: &[Selection], delta: Pt) {
    let mut targets = vec![];
    let mut lines = vec![];
    for &item in items {
        match item {
            Part(i) => {
                let (x, y) = pos(&parts(s)[i]);
                targets.push((i, (x + delta.0, y + delta.1)));
            }
            Wire(i) => lines.push(i),
        }
    }
    // The whole sheet moves rigidly, without making reconnect copies of taps.
    if items.len() > 1 && targets.len() == parts(s).len() && lines.len() == wires(s).len() {
        for (i, (x, y)) in targets {
            s["components"][i]["x"] = json!(x);
            s["components"][i]["y"] = json!(y);
        }
        for w in s["wires"].as_array_mut().unwrap() {
            shift_wire(w, delta);
        }
    } else {
        transform_selection(s, &targets, 0., &lines, delta);
    }
}

impl App {
    pub fn selections(&self) -> Vec<Selection> {
        if self.group.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.group.clone()
        }
    }
    pub fn marked(&self, item: Selection) -> bool {
        self.selected == Some(item) || self.group.contains(&item)
    }
    pub fn mark(&mut self, mut items: Vec<Selection>) {
        items.retain(|s| match *s {
            Part(i) => i < parts(self.sheet()).len(),
            Wire(i) => i < wires(self.sheet()).len(),
        });
        self.select(items.last().copied());
        if items.len() > 1 {
            self.group = items;
        }
    }
    pub fn extend_selection(&self, item: Selection) -> Msg {
        let mut items = self.selections();
        if self.marked(item) {
            items.retain(|i| *i != item);
        } else {
            items.push(item);
        }
        Msg::Group(items)
    }
    pub(super) fn target_context(&mut self, i: usize) {
        let item = Part(i);
        if self.marked(item) && !self.group.is_empty() {
            // Context Properties and Probes target the clicked part, while
            // edit actions must continue to operate on the entire selection.
            if self.selected != Some(item) {
                let group = std::mem::take(&mut self.group);
                self.select(Some(item));
                self.group = group;
            }
        } else {
            self.select(Some(item));
        }
    }
    pub(super) fn orient_selection(&mut self, action: &Msg) {
        let targets: Vec<_> = self
            .selections()
            .into_iter()
            .filter_map(|item| {
                if let Part(i) = item {
                    Some((i, pos(&parts(self.sheet())[i])))
                } else {
                    None
                }
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        self.inspector.clear(inspector::Field::Rotation);
        self.checkpoint();
        match action {
            Msg::Rotate | Msg::RotateLeft => {
                let angle = if matches!(action, Msg::Rotate) {
                    90.
                } else {
                    -90.
                };
                reposition_many(self.edit(), &targets, angle);
            }
            Msg::FlipX | Msg::FlipY => {
                flip_many(self.edit(), &targets, matches!(action, Msg::FlipX));
            }
            _ => unreachable!(),
        }
        self.refresh_simulation();
    }
    pub fn select_everything(&mut self) {
        self.mark(
            (0..wires(self.sheet()).len())
                .map(Wire)
                .chain((0..parts(self.sheet()).len()).map(Part))
                .collect(),
        );
    }
    pub fn arrange(&mut self, edge: &str) {
        let horizontal = matches!(edge, "left" | "right" | "x");
        let distribute = matches!(edge, "x" | "y");
        let axis = |p: Pt| if horizontal { p.0 } else { p.1 };
        let mut items = self
            .group
            .iter()
            .filter_map(|s| match *s {
                Part(i) => Some((i, pos(&parts(self.sheet())[i]))),
                _ => None,
            })
            .collect::<Vec<_>>();
        if items.len() < if distribute { 3 } else { 2 } {
            return;
        }
        items.sort_by(|a, b| axis(a.1).total_cmp(&axis(b.1)));
        let last = items.len() - 1;
        let (a, b) = (axis(items[0].1), axis(items[last].1));
        for (index, (_, p)) in items.iter_mut().enumerate() {
            let target = if distribute {
                if index == 0 || index == last {
                    continue;
                }
                let v = a + (b - a) * index as f64 / last as f64;
                if self.sheet()["snap_enabled"] == false {
                    v
                } else {
                    (v / 20.).round_ties_even() * 20.
                }
            } else if matches!(edge, "left" | "top") {
                a
            } else {
                b
            };
            if horizontal {
                p.0 = target;
            } else {
                p.1 = target;
            }
        }
        self.checkpoint();
        reposition_many(self.edit(), &items, 0.);
        self.refresh_simulation();
    }
    pub fn translate(&mut self, i: usize, dest: Pt) {
        let (x, y) = pos(&parts(self.sheet())[i]);
        self.translate_selection((dest.0 - x, dest.1 - y));
    }
    pub fn translate_selection(&mut self, delta: Pt) {
        let items = self.selections();
        self.checkpoint();
        translate_items(self.edit(), &items, delta);
        self.refresh_simulation();
    }
    pub fn remove_group(&mut self) {
        self.checkpoint();
        for (key, part) in [("components", true), ("wires", false)] {
            let mut indices = self
                .group
                .iter()
                .filter_map(|s| match *s {
                    Part(i) if part => Some(i),
                    Wire(i) if !part => Some(i),
                    _ => None,
                })
                .collect::<Vec<_>>();
            indices.sort_unstable();
            indices.dedup();
            for i in indices.into_iter().rev() {
                self.edit()[key].as_array_mut().unwrap().remove(i);
            }
        }
        self.select(None);
        self.refresh_simulation();
    }
    pub fn copied_items(&self) -> Option<Value> {
        let item = self.selected?;
        if self.group.is_empty() {
            return Some(match item {
                Part(i) => parts(self.sheet())[i].clone(),
                Wire(i) => wires(self.sheet())[i].clone(),
            });
        }
        let mut components = vec![];
        let mut lines = vec![];
        for item in &self.group {
            match *item {
                Part(i) => components.push(&parts(self.sheet())[i]),
                Wire(i) => lines.push(&wires(self.sheet())[i]),
            }
        }
        Some(json!({"components":components,"wires":lines}))
    }
    pub fn paste_group(&mut self, source: &Value) {
        let d = (1..)
            .map(|k| 60. * k as f64)
            .find(|d| {
                parts(source).iter().all(|c| {
                    let p = pos(c);
                    parts(self.sheet())
                        .iter()
                        .all(|p2| !near(pos(p2), (p.0 + d, p.1 + d)))
                })
            })
            .unwrap();
        self.checkpoint();
        let mut items = vec![];
        for mut line in wires(source).iter().cloned() {
            shift_wire(&mut line, (d, d));
            items.push(Wire(wires(self.sheet()).len()));
            self.edit()["wires"].as_array_mut().unwrap().push(line);
        }
        for mut c in parts(source).iter().cloned() {
            let n = (1..)
                .map(|j| format!("{}_{}", name(&c), j))
                .find(|n| !parts(self.sheet()).iter().any(|other| name(other) == n))
                .unwrap();
            c["name"] = json!(n);
            for k in ["x", "y"] {
                c[k] = json!(num(&c, k, 0.) + d);
            }
            for j in 1..=8 {
                let k = format!("node{j}");
                if c.get(&k).is_some() {
                    c[k] = json!("");
                }
            }
            items.push(Part(parts(self.sheet()).len()));
            self.edit()["components"].as_array_mut().unwrap().push(c);
        }
        self.mark(items);
        self.refresh_simulation();
    }

    pub fn hotkey(&mut self, key: &str) -> Task<Msg> {
        self.handle_key(key, None)
    }

    pub(super) fn handle_key(&mut self, key: &str, identity: Option<String>) -> Task<Msg> {
        let mut edits = vec![];
        for (i, c) in parts(self.sheet()).iter().enumerate() {
            let matches = |k| string(c, k).eq_ignore_ascii_case(key);
            let v = match kind(c) {
                "SPST" | "SPDT" | "DPDT" if matches("switch_key") => {
                    if value(c) == 0. {
                        1.
                    } else {
                        0.
                    }
                }
                "SPDT3" if matches("switch_on1_key") => -1.,
                "SPDT3" if matches("switch_off_key") => 0.,
                "SPDT3" if matches("switch_on2_key") => 1.,
                _ => continue,
            };
            edits.push((i, v));
        }
        if edits.is_empty() {
            if let Some(identity) = identity
                && self.keypad_press(key, identity)
            {
                return Task::none();
            }
            return match key {
                "+" | "=" => self.dispatch(Msg::Zoom(1.2, None)),
                "-" => self.dispatch(Msg::Zoom(1. / 1.2, None)),
                "R" => self.dispatch(Msg::Rotate),
                "F" => self.dispatch(Msg::Fit),
                "W" => self.dispatch(Msg::Tool(Tool::Wire)),
                _ => Task::none(),
            };
        }
        self.checkpoint();
        for (i, v) in edits {
            self.edit()["components"][i]["value"] = json!(v);
        }
        self.refresh_simulation();
        Task::none()
    }
}
fn shift_wire(w: &mut Value, delta: Pt) {
    for (k, d) in [
        ("x1", delta.0),
        ("x2", delta.0),
        ("y1", delta.1),
        ("y2", delta.1),
    ] {
        w[k] = json!(num(w, k, 0.) + d);
    }
}

impl App {
    // A bend changes only the route. Reject a new short or a disconnected
    // tap before committing the edit, using the same contact rules as simulation.
    pub fn toggle_vertex(&mut self, i: usize, p: Pt) {
        let sheet = self.sheet();
        let Some(w) = wires(sheet).get(i) else {
            return;
        };
        let [a, b] = wire(w);
        let mut edited = sheet.clone();
        let lines = edited["wires"].as_array_mut().unwrap();
        let mut selected = vec![Wire(i)];
        if (a.0 - b.0).abs() >= 1. && (a.1 - b.1).abs() >= 1. {
            let (u, v) = ((a.0, b.1), (b.0, a.1));
            let corner = if distance(p, u) <= distance(p, v) {
                u
            } else {
                v
            };
            let mut second = w.clone();
            lines[i]["x2"] = json!(corner.0);
            lines[i]["y2"] = json!(corner.1);
            second["x1"] = json!(corner.0);
            second["y1"] = json!(corner.1);
            probes::split(&mut lines[i], &mut second);
            selected.push(Wire(lines.len()));
            lines.push(second);
        } else {
            let (joint, other) = if distance(p, a) < distance(p, b) {
                (a, b)
            } else {
                (b, a)
            };
            if distance(p, joint) >= 12.
                || parts(sheet)
                    .iter()
                    .flat_map(pins)
                    .any(|pin| near(pin, joint))
            {
                return;
            }
            let mut touching = wires(sheet).iter().enumerate().filter(|(j, line)| {
                *j != i && distance(joint, projection(joint, wire(line))) < 12.
            });
            let Some((j, next)) = touching.next() else {
                return;
            };
            if touching.next().is_some() {
                return;
            }
            let [c, d] = wire(next);
            let far = if near(c, joint) {
                d
            } else if near(d, joint) {
                c
            } else {
                return;
            };
            if near(far, other) {
                return;
            }
            let (x, y) = if joint == a {
                ("x1", "y1")
            } else {
                ("x2", "y2")
            };
            lines[i][x] = json!(far.0);
            lines[i][y] = json!(far.1);
            probes::merge(&mut lines[i], w, next, joint);
            lines.remove(j);
            selected[0] = Wire(i - usize::from(j < i));
        }
        match (extract(sheet, false), extract(&edited, false)) {
            (Ok(before), Ok(after)) if before == after => {}
            _ => {
                self.notice(self.tr(
                    "This bend would change the circuit connections",
                    "La esquina cambiaría las conexiones del circuito",
                ));
                return;
            }
        }
        self.checkpoint();
        *self.edit() = edited;
        self.mark(selected);
        self.refresh_simulation();
    }
}
