// SPDX-License-Identifier: MIT
//! Changes address cells and GDS elements, never flattened copies of a child.
use super::*;
use std::collections::BTreeSet;
type XY = [i64; 2];
#[derive(Debug, Clone)]
pub enum Action {
    Port(String),
    Children(bool),
    GridText(String),
    ZoomGrid,
    New(String),
    Extract(String),
    Place(String),
    Finish,
    Move(Pt),
    Toggle(Pt),
    BoxSelect(Pt, Pt, bool),
    SelectAll,
    Delete,
    Duplicate,
    Turn(bool),
    Mirror(bool),
    Apply,
    Rect([String; 4]),
    Route(bool),
    EnterCell,
}
pub(super) struct Editor {
    pub port: String,
    pub children: bool,
    pub grid_text: String,
    pub target: String,
    pub definitions: Vec<Value>,
    pub selected: BTreeSet<usize>,
    pub pending: Vec<Pt>,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            port: "IN".into(),
            children: false,
            grid_text: "50".into(),
            target: String::new(),
            definitions: vec![],
            selected: BTreeSet::new(),
            pending: vec![],
        }
    }
}
impl Editor {
    pub fn clear(&mut self) {
        self.selected.clear();
        self.pending.clear();
        self.definitions.clear();
    }
}
pub(super) fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_!$.-".contains(&c))
}
pub(super) fn instance(name: &str, xy: XY) -> Value {
    json!({"ref":name,"xy":[xy],"angle":0,"mirror":false,"scale":1,"cols":1,"rows":1})
}
pub(super) fn gds(p: Pt) -> XY {
    [p.0.round() as i64, -p.1.round() as i64]
}
pub(super) fn cell_new(target: &str, shapes: Vec<Value>) -> Value {
    json!({"cell":target,"new":true,"put":shapes})
}
fn update(data: &mut Value, op: &Value, undo: bool) -> Result<(), String> {
    let cells = data["cells"].as_array_mut().ok_or("Invalid library")?;
    let key = op["cell"].as_str().ok_or("Unknown cell")?;
    let index = cells.iter().position(|c| name(c) == key);
    if op["new"] == true {
        if undo {
            cells.remove(index.ok_or("Missing cell")?);
        } else {
            if index.is_some() || !ident(key) {
                return Err("Invalid or duplicate cell".into());
            }
            cells.push(json!({"name":key,"shapes":op["put"]}));
        }
        return Ok(());
    }
    let values = cells[index.ok_or("Missing cell")?]["shapes"]
        .as_array_mut()
        .ok_or("Missing elements")?;
    let at = op["at"].as_u64().ok_or("Invalid position")? as usize;
    let (take, put) = if undo {
        ("put", "take")
    } else {
        ("take", "put")
    };
    let old = list(op, take);
    if values.get(at..at + old.len()) != Some(old) {
        return Err("Outdated mask edit".into());
    }
    values.splice(at..at + old.len(), list(op, put).iter().cloned());
    Ok(())
}
impl Workspace {
    pub(super) fn local(&self, cell: &str) -> Result<&[Value], String> {
        list(&self.data, "cells")
            .iter()
            .find(|c| name(c) == cell)
            .map(|c| list(c, "shapes"))
            .ok_or_else(|| "Unknown cell".into())
    }
    pub(super) fn patch(
        &self,
        cell: &str,
        at: usize,
        n: usize,
        put: Vec<Value>,
    ) -> Result<Value, String> {
        let take = self.local(cell)?.get(at..at + n).ok_or("Invalid element")?;
        Ok(json!({"cell":cell,"at":at,"take":take,"put":put}))
    }
    pub(super) fn additions(&self, shapes: Vec<Value>) -> Result<Value, String> {
        self.patch(&self.root, self.local(&self.root)?.len(), 0, shapes)
    }
    pub(super) fn append_mask(&mut self, shapes: Vec<Value>) -> Result<(), String> {
        self.commit_mask(vec![self.additions(shapes)?], self.root.clone())
    }
    pub(super) fn switch_cell(&mut self, root: String) -> Result<(), String> {
        let base = layout::expand(&self.data, &root)?;
        self.root = root;
        self.install_shapes(base, true);
        self.mode = Mode::Inspect;
        Ok(())
    }
    fn install_shapes(&mut self, base: Vec<Shape>, fit: bool) {
        self.base = base;
        self.anchor = None;
        self.editor.clear();
        self.layers = self
            .base
            .iter()
            .map(|s| (s.layer.clone(), s.color))
            .collect();
        if fit {
            self.hidden.clear();
            self.fit();
        }
        self.status = format!("{} · {} elementos", self.root, self.base.len());
        self.invalidate_checks();
        self.cache.clear();
    }
    fn play(&mut self, change: &Value, undo: bool) -> Result<(), String> {
        let mut candidate = self.data.clone();
        let ops = list(change, "ops");
        if undo {
            for op in ops.iter().rev() {
                update(&mut candidate, op, true)?;
            }
        } else {
            for op in ops {
                update(&mut candidate, op, false)?;
            }
        }
        let root = change[if undo { "from" } else { "to" }]
            .as_str()
            .ok_or("No cell")?;
        // Validate the entire library (including unselected parents) before committing.
        engine::encode_layout(&self.source, &candidate)?;
        let base = layout::expand(&candidate, root)?;
        let fit = self.root != root || self.base.is_empty();
        if self.root != root {
            self.mode = Mode::Inspect;
        }
        self.data = candidate;
        self.root = root.to_owned();
        self.install_shapes(base, fit);
        for op in ops {
            for s in list(op, if undo { "take" } else { "put" }) {
                if let Some(l) = s["layer"].as_array() {
                    self.hidden.remove(&format!("{}/{}", l[0], l[1]));
                }
            }
        }
        Ok(())
    }
    pub(super) fn commit_mask(&mut self, ops: Vec<Value>, to: String) -> Result<(), String> {
        let change = json!({"from":self.root,"to":to,"ops":ops});
        self.play(&change, false)?;
        self.edits.push(Edit {
            json: change,
            shapes: vec![],
        });
        self.redo.clear();
        Ok(())
    }
    pub(super) fn mask_history(&mut self, redo: bool) -> Result<(), String> {
        self.anchor = None;
        if self.mode == Mode::Instance {
            self.mode = Mode::Inspect;
        }
        self.editor.clear();
        let Some(e) = (if redo {
            &mut self.redo
        } else {
            &mut self.edits
        })
        .pop() else {
            return Ok(());
        };
        let result = self.play(&e.json, !redo);
        if result.is_ok() == redo {
            self.edits.push(e);
        } else {
            self.redo.push(e);
        }
        result
    }
    fn extent(s: &Shape) -> [f64; 4] {
        let [x, y, u, v] = s.bounds;
        let d = s.width / 2.;
        [x - d, y - d, u + d, v + d]
    }
    pub(super) fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    }
    pub(super) fn owner_bounds(&self, index: usize) -> Option<[f64; 4]> {
        self.base
            .iter()
            .filter(|s| s.owner == index)
            .map(Self::extent)
            .reduce(Self::union)
    }
    pub(super) fn selection_boxes(&self) -> BTreeMap<usize, [f64; 4]> {
        let mut boxes = BTreeMap::new();
        for s in &self.base {
            if self.editor.selected.contains(&s.owner) {
                let b = Self::extent(s);
                boxes
                    .entry(s.owner)
                    .and_modify(|r| *r = Self::union(*r, b))
                    .or_insert(b);
            }
        }
        boxes
    }
    pub(super) fn retain_visible_selection(&mut self) {
        if self.mask && !self.editor.selected.is_empty() {
            let visible = self
                .base
                .iter()
                .filter(|s| !self.hidden.contains(&s.layer))
                .map(|s| s.owner)
                .collect::<HashSet<_>>();
            self.editor.selected.retain(|id| visible.contains(id));
            if self.editor.selected.is_empty() {
                self.status.clear();
            }
        }
    }
    fn select_region(&mut self, a: Pt, b: Pt, add: bool) {
        // Select editable owners, never the individual shapes of a child instance.
        let (x, y, u, v) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        let window = Shape::new(
            "",
            vec![(x, y), (x, v), (u, v), (u, y), (x, y)],
            WHITE,
            0.,
            true,
        );
        let mut hit = BTreeSet::new();
        let mut outside = BTreeSet::new();
        for s in &self.base {
            if self.hidden.contains(&s.layer) {
                continue;
            }
            let [l, t, r, z] = Self::extent(s);
            if l <= u
                && r >= x
                && t <= v
                && z >= y
                && (a.0 <= b.0
                    || s.points.len() == 1
                    || tracks::touches(s, &window, 0.)
                    || tracks::touches(&window, s, 0.))
            {
                hit.insert(s.owner);
            }
            if a.0 <= b.0 && (l < x || t < y || r > u || z > v) {
                outside.insert(s.owner);
            }
        }
        if !add {
            self.editor.selected.clear();
        }
        self.editor
            .selected
            .extend(hit.difference(&outside).copied());
        self.status.clear();
    }
    pub(super) fn hit_mask(&self, p: Pt) -> Option<usize> {
        let local = self.local(&self.root).ok()?;
        let mut child = None;
        for s in self
            .base
            .iter()
            .rev()
            .filter(|s| !self.hidden.contains(&s.layer))
        {
            if !s.contains(p, s.width / 2.)
                && (s.label.is_empty() || distance(p, s.points[0]) > self.step())
            {
                continue;
            }
            if local[s.owner].get("ref").is_none() {
                return Some(s.owner);
            }
            child.get_or_insert(s.owner);
        }
        child
    }
    fn layer_pair(&self) -> Result<[u16; 2], String> {
        let (a, b) = self.layer.split_once('/').ok_or("Layer/datatype")?;
        Ok([
            a.parse().map_err(|_| "Layer")?,
            b.parse().map_err(|_| "Datatype")?,
        ])
    }
    pub(super) fn editor_click(&mut self, p: Pt) -> Result<bool, String> {
        let q = self.snap(p);
        let xy = gds(q);
        match self.mode {
            Mode::Inspect => {
                self.editor.selected = self.hit_mask(p).into_iter().collect();
                if let Some(&i) = self.editor.selected.first() {
                    let s = self.local(&self.root)?[i].clone();
                    if let Some([layer, datatype]) = s["layer"].as_array().map(Vec::as_slice) {
                        self.layer = format!("{layer}/{datatype}");
                    }
                    if let Some(width) = s["width"].as_f64() {
                        self.width = (width.abs() * self.nm).to_string();
                    }
                    let title = s["ref"].as_str().or(s["label"].as_str()).unwrap_or("GDSII");
                    let [x, y, u, v] = self.owner_bounds(i).unwrap();
                    self.status = format!(
                        "{title} · #{} · {:.2} × {:.2} nm",
                        i + 1,
                        (u - x) * self.nm,
                        (v - y) * self.nm
                    );
                } else {
                    return Ok(false);
                }
            }
            Mode::Align => {
                let pin = self
                    .base
                    .iter()
                    .find(|s| {
                        s.terminal.is_some() && !self.hidden.contains(&s.layer) && s.contains(p, 0.)
                    })
                    .ok_or("Elige un terminal MOS")?;
                let [x, y, u, v] = pin.bounds;
                let center = ((x + u) / 2., (y + v) / 2.);
                if let Some(&i) = self.editor.selected.first() {
                    if i == pin.owner {
                        return Err("Elige otra instancia".into());
                    }
                    let a = self
                        .editor
                        .pending
                        .first()
                        .ok_or("Selecciona el terminal móvil")?;
                    let (x, y) = (center.0 - a.0, center.1 - a.1);
                    self.modify_mask(Action::Move(if x.abs() <= y.abs() {
                        (x.round(), 0.)
                    } else {
                        (0., y.round())
                    }))?;
                    self.mode = Mode::Inspect;
                } else {
                    if self.local(&self.root)?[pin.owner].get("ref").is_none() {
                        return Err("Selecciona una instancia MOS".into());
                    }
                    self.editor.selected.insert(pin.owner);
                    self.editor.pending.push(center);
                    self.status = "Selecciona el terminal fijo".into();
                }
            }
            Mode::Path | Mode::Polygon => {
                if self.editor.pending.len() >= 8190 {
                    return Err("GDSII vertex limit".into());
                }
                if self.editor.pending.last() != Some(&q) {
                    self.editor.pending.push(q);
                }
                self.status = format!("{} · Enter para terminar", self.editor.pending.len());
            }
            Mode::Pin => {
                let [m, d] = self.layer_pair()?;
                let pin = self.editor.port.trim();
                if d != 0
                    || ![8, 10, 30, 50, 67].contains(&m)
                    || !self.base.iter().any(|s| {
                        s.label.is_empty() && s.layer == self.layer && s.contains(q, s.width / 2.)
                    })
                {
                    return Err("Coloca el terminal sobre el metal elegido".into());
                }
                if !ident(pin)
                    || pin.starts_with(|c: char| !c.is_ascii_alphabetic() && c != '_')
                    || pin.contains(['.', '-'])
                {
                    return Err("Invalid pin name".into());
                }
                self.append_mask(vec![json!({"layer":[m,25],"xy":[xy],"label":pin})])?;
            }
            Mode::Instance => {
                let mut ops = self.editor.definitions.clone();
                ops.push(self.additions(vec![instance(&self.editor.target, xy)])?);
                self.commit_mask(ops, self.root.clone())?;
                self.mode = Mode::Inspect;
            }
            Mode::Mos(pmos, w, l, n) => {
                if (self.nm - 1.).abs() > 1e-8 || xy.iter().any(|v| v % 5 != 0) {
                    return Err("MOS · DBU 1 nm · Rejilla 5 nm".into());
                }
                self.insert_mos(pmos, w, l, n, xy)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(crate) fn mask_step_nm(&self) -> f64 {
        self.step() * self.nm
    }
    pub(crate) fn instance_candidates(&self) -> Vec<String> {
        // Walk parents once. Inserting any ancestor would create a cycle.
        let mut parents = BTreeMap::<&str, Vec<&str>>::new();
        for cell in list(&self.data, "cells") {
            for child in list(cell, "shapes")
                .iter()
                .filter_map(|s| s["ref"].as_str())
            {
                parents.entry(child).or_default().push(name(cell));
            }
        }
        let mut forbidden = BTreeSet::new();
        let mut stack = vec![self.root.as_str()];
        while let Some(node) = stack.pop() {
            if forbidden.insert(node)
                && let Some(up) = parents.get(node)
            {
                stack.extend(up.iter().copied());
            }
        }
        list(&self.data, "cells")
            .iter()
            .map(name)
            .filter(|n| !forbidden.contains(n))
            .map(str::to_owned)
            .collect()
    }
    pub(crate) fn accept_mask_form(&mut self, action: Action) -> Result<(), String> {
        if !self.mask_editor_available() {
            return Err("GDSII".into());
        }
        self.editor_event(action)?;
        self.cache.clear();
        self.error = false;
        Ok(())
    }

    pub(crate) fn mask_editor_available(&self) -> bool {
        self.mask && self.pex.is_none() && !self.eda.visible && self.checks.draft.is_none()
    }

    pub(crate) fn configure_mos(
        &mut self,
        pmos: bool,
        w: i64,
        l: i64,
        n: i64,
        origin: Option<XY>,
    ) -> Result<(), String> {
        if !self.mask_editor_available() || (self.nm - 1.).abs() > 1e-8 {
            return Err("SG13G2 · 1 nm / DBU".into());
        }
        if let Some(xy) = origin {
            self.insert_mos(pmos, w, l, n, xy)?;
            self.event(Event::Mode(Mode::Inspect));
        } else {
            engine::transistor(pmos, w, l, n, [0, 0])?;
            self.event(Event::Mode(Mode::Mos(pmos, w, l, n)));
        }
        Ok(())
    }

    fn insert_mos(&mut self, pmos: bool, w: i64, l: i64, n: i64, xy: XY) -> Result<(), String> {
        if xy.iter().any(|v| v % 5 != 0 || i32::try_from(*v).is_err()) {
            return Err("MOS · X/Y · 5 nm".into());
        }
        let model = engine::transistor(pmos, w, l, n, [0, 0])?;
        let shapes = model.as_array().ok_or("Invalid MOS")?;
        let prefix = if pmos { "P" } else { "N" };
        let base = format!("{prefix}_W{w}_L{l}_F{n}");
        let mut key = base.clone();
        let mut ops = vec![];
        // Never replace or instantiate a user cell just because its name matches.
        for suffix in 1.. {
            let Ok(existing) = self.local(&key) else {
                ops.push(cell_new(&key, shapes.clone()));
                break;
            };
            if key != self.root
                && existing.len() == shapes.len()
                && existing.iter().zip(shapes).all(|(a, b)| {
                    a["xy"] == b["xy"]
                        && a["layer"] == b["layer"]
                        && a.get("width").is_none()
                        && a.get("label").is_none()
                        && a.get("ref").is_none()
                })
            {
                break;
            }
            key = format!("{base}_{suffix}");
        }
        ops.push(self.additions(vec![instance(&key, xy)])?);
        self.commit_mask(ops, self.root.clone())
    }

    fn modify_mask(&mut self, a: Action) -> Result<(), String> {
        let selected = self.editor.selected.clone();
        let &first = selected.first().ok_or("Selecciona un elemento")?;
        if matches!(a, Action::EnterCell) {
            if selected.len() != 1 {
                return Err("Selecciona una instancia".into());
            }
            return self.switch_cell(
                self.local(&self.root)?[first]["ref"]
                    .as_str()
                    .ok_or("Selecciona una instancia")?
                    .into(),
            );
        }
        if matches!(a, Action::Move((0., 0.))) {
            return Ok(());
        }
        let duplicate = matches!(a, Action::Duplicate);
        let remove = matches!(a, Action::Delete);
        let pivot = if selected.len() > 1 && matches!(a, Action::Turn(_) | Action::Mirror(_)) {
            let [l, t, r, b] = self
                .selection_boxes()
                .into_values()
                .reduce(Self::union)
                .ok_or("Empty cell")?;
            let grid = if (self.nm - 1.).abs() < 1e-8 { 5. } else { 1. };
            let center = |v: f64| ((v / (2. * grid)).round() * grid) as i64;
            Some([center(l + r), center(-t - b)])
        } else {
            None
        };
        let mut ops = vec![];
        let mut copies = vec![];
        // Descending indices keep deletions stable. Undo applies the inverse order.
        for &i in selected.iter().rev() {
            if remove {
                ops.push(self.patch(&self.root, i, 1, vec![])?);
                continue;
            }
            let result = self.transformed(i, &a, pivot)?;
            if duplicate {
                copies.push(result);
            } else {
                ops.push(self.patch(&self.root, i, 1, vec![result])?);
            }
        }
        let n = self.local(&self.root)?.len();
        if duplicate {
            copies.reverse();
            ops.push(self.additions(copies)?);
        }
        self.commit_mask(ops, self.root.clone())?;
        if duplicate {
            self.editor.selected.extend(n..n + selected.len());
        } else if !remove {
            self.editor.selected = selected;
        }
        Ok(())
    }
    fn transformed(&self, i: usize, action: &Action, pivot: Option<XY>) -> Result<Value, String> {
        let a = action.clone();
        let mut s = self.local(&self.root)?[i].clone();
        let reference = s.get("ref").is_some();

        let mut pts: Vec<XY> =
            serde_json::from_value(s["xy"].clone()).map_err(|_| "Coordinates")?;
        let [mut x, mut y] = pivot.unwrap_or(*pts.first().ok_or("Elemento sin coordenadas")?);
        if reference && matches!(a, Action::Turn(_) | Action::Mirror(_)) {
            if pivot.is_none() {
                let [left, top, right, bottom] = self.owner_bounds(i).ok_or("Empty cell")?;
                let grid = if (self.nm - 1.).abs() < 1e-8 { 5. } else { 1. };
                let theta = num(&s, "angle", 0.).to_radians();
                let (sn, cs) = theta.sin_cos();
                let (dx, dy) = (
                    (left + right) / 2. - x as f64,
                    -(top + bottom) / 2. - y as f64,
                );
                let u = ((dx * cs + dy * sn) / grid).round() * grid;
                let v = ((-dx * sn + dy * cs) / grid).round() * grid;
                x += (u * cs - v * sn).round() as i64;
                y += (u * sn + v * cs).round() as i64;
            }
            let angle = num(&s, "angle", 0.);
            let new = match a {
                Action::Turn(ccw) => angle + if ccw { 90. } else { -90. },
                Action::Mirror(horizontal) => {
                    s["mirror"] = json!(s["mirror"] != true);
                    (if horizontal { 180. } else { 0. }) - angle
                }
                _ => unreachable!(),
            };
            s["angle"] = json!(new.rem_euclid(360.));
        }
        match a {
            Action::Duplicate => {
                if reference && (pts.len() != 1 || num(&s, "scale", 1.) != 1.) {
                    return Err("No se puede duplicar una matriz o instancia escalada".into());
                }
                s.as_object_mut().unwrap().remove("original");
                for p in &mut pts {
                    p[0] += self.step() as i64;
                    p[1] += self.step() as i64;
                }
            }
            Action::Apply => {
                if reference {
                    return Err("Edita la celda de origen".into());
                }
                s["layer"] = json!(self.layer_pair()?);
                if s.get("width").is_some() {
                    s["width"] = json!(self.path_width()?);
                }
            }
            Action::Move(delta) => {
                let [dx, dy] = gds(delta);
                for p in &mut pts {
                    p[0] += dx;
                    p[1] += dy;
                }
            }
            Action::Turn(ccw) => {
                for [a, b] in &mut pts {
                    let (u, v) = (*a - x, *b - y);
                    [*a, *b] = if ccw { [x - v, y + u] } else { [x + v, y - u] };
                }
            }
            Action::Mirror(horizontal) => {
                let mut axis = 2 * x;
                if horizontal && reference && pivot.is_none() {
                    let mut gates = self
                        .base
                        .iter()
                        .filter(|g| g.owner == i && g.terminal == Some('G'));
                    if let Some(g) = gates.next()
                        && gates.next().is_none()
                    {
                        axis = (g.bounds[0] + g.bounds[2]).round() as i64;
                    }
                }
                for [a, b] in &mut pts {
                    if horizontal {
                        *a = axis - *a;
                    } else {
                        *b = 2 * y - *b;
                    }
                }
            }
            Action::Delete => (),
            _ => return Err("Invalid edit".into()),
        }
        s["xy"] = json!(pts);
        Ok(s)
    }
    fn path_width(&self) -> Result<i32, String> {
        let v = (self.width.parse::<f64>().map_err(|_| "W")? / self.nm).round();
        if !(1.0..=i32::MAX as f64).contains(&v) {
            return Err("Invalid width".into());
        }
        Ok(v as i32)
    }
    pub(super) fn editor_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Toggle(p) if self.mode == Mode::Inspect => {
                if let Some(i) = self.hit_mask(p) {
                    if !self.editor.selected.remove(&i) {
                        self.editor.selected.insert(i);
                    }
                    self.status.clear();
                }
            }
            Action::BoxSelect(a, b, add) if self.mode == Mode::Inspect => {
                self.select_region(a, b, add)
            }
            Action::SelectAll => {
                self.mode = Mode::Inspect;
                self.anchor = None;
                self.editor.clear();
                self.editor.selected.extend(
                    self.base
                        .iter()
                        .filter(|s| !self.hidden.contains(&s.layer))
                        .map(|s| s.owner),
                );
                self.status.clear();
            }
            Action::Port(v) => self.editor.port = v,
            Action::Children(v) => self.editor.children = v,
            Action::GridText(v) => {
                self.editor.grid_text = v;
                let n = self
                    .editor
                    .grid_text
                    .replace(',', ".")
                    .parse::<f64>()
                    .map_err(|_| "Grid · 1–10000000 nm")?;
                if !(1.0..=10_000_000.).contains(&n) {
                    return Err("Grid · 1–10000000 nm".into());
                }
                self.grid = n;
                self.anchor = None;
                self.status.clear();
            }
            Action::ZoomGrid => {
                self.viewport.span = (0., 0.);
                self.viewport.zoom = 16. / self.step();
            }
            Action::New(name) => {
                self.commit_mask(vec![cell_new(name.trim(), vec![])], name.trim().into())?
            }
            Action::Extract(name) => self.extract_cell(name.trim())?,
            Action::Place(target) => self.prepare_instance(target)?,
            Action::Finish if matches!(self.mode, Mode::Path | Mode::Polygon) => {
                let mut points = self
                    .editor
                    .pending
                    .iter()
                    .copied()
                    .map(gds)
                    .collect::<Vec<_>>();
                let layer = self.layer_pair()?;
                let shape = if self.mode == Mode::Path {
                    if points.len() < 2 {
                        return Err("Min. 2 puntos".into());
                    }
                    json!({"xy":points,"layer":layer,"width":self.path_width()?})
                } else {
                    if points.first() != points.last() {
                        points.push(points[0]);
                    }
                    if points.len() < 4
                        || points
                            .windows(2)
                            .map(|p| {
                                i128::from(p[0][0]) * i128::from(p[1][1])
                                    - i128::from(p[0][1]) * i128::from(p[1][0])
                            })
                            .sum::<i128>()
                            == 0
                    {
                        return Err("Polígono sin área".into());
                    }
                    json!({"xy":points,"layer":layer})
                };
                self.append_mask(vec![shape])?;
            }
            Action::Finish => (),
            Action::Delete if !self.editor.pending.is_empty() => {
                self.editor.pending.pop();
                self.editor.selected.clear();
            }
            Action::Rect(fields) => {
                let mut v = [0i64; 4];
                for (x, s) in v.iter_mut().zip(&fields) {
                    let val =
                        (s.replace(',', ".").parse::<f64>().map_err(|_| "nm")? / self.nm).round();
                    if val.abs() > i32::MAX as f64 || !val.is_finite() {
                        return Err("GDSII coordinates".into());
                    }
                    *x = val as i64;
                }
                let [x, y, w, h] = v;
                if w <= 0 || h <= 0 {
                    return Err("W, H > 0".into());
                }
                self.append_mask(vec![json!({"layer":self.layer_pair()?,"xy":[[x,y],[x+w,y],[x+w,y+h],[x,y+h],[x,y]]})])?;
                self.fit();
            }
            Action::Route(all) => self.route_design(all)?,
            _ => self.modify_mask(a)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn blank() -> Workspace {
        Workspace::new_mask().unwrap()
    }
    fn op(w: &mut Workspace, a: Action) {
        w.handle(Event::MaskEdit(a)).unwrap();
    }
    #[test]
    fn dimensions_respect_custom_layer_and_grid_zoom() {
        let mut w = blank();
        w.event(Event::Layer("257/12".into()));
        op(&mut w, Action::GridText("12,5".into()));
        let center = w.viewport.center;
        op(&mut w, Action::ZoomGrid);
        assert_eq!(w.viewport.center, center);
        assert_eq!(w.viewport.zoom * w.step(), 16.);
        op(
            &mut w,
            Action::Rect(["100", "-50", "250", "125"].map(str::to_owned)),
        );
        let reopened =
            Workspace::from_bytes("custom.gds".into(), w.bytes().unwrap(), true).unwrap();
        assert_eq!(reopened.local("TOP").unwrap()[0]["layer"], json!([257, 12]));
    }

    #[test]
    fn mask38_preserve_history_across_cells_and_reject_recursion() {
        let mut w = blank();
        let original = w.bytes().unwrap();
        op(&mut w, Action::New("CELL1".into()));
        assert_eq!(w.root, "CELL1");
        op(
            &mut w,
            Action::Rect(["0", "0", "1000", "1000"].map(str::to_owned)),
        );
        w.handle(Event::Cell("TOP".into())).unwrap();
        op(&mut w, Action::Place("CELL1".into()));
        w.click((100., -200.)).unwrap();
        w.handle(Event::Mode(Mode::Inspect)).unwrap();
        w.click((500., -500.)).unwrap();
        assert_eq!(w.editor.selected, BTreeSet::from([0]));
        op(&mut w, Action::Move((100., -100.)));
        let before = w.bytes().unwrap();
        for _ in 0..4 {
            op(&mut w, Action::Turn(true));
        }
        for _ in 0..2 {
            op(&mut w, Action::Mirror(true));
        }
        assert_eq!(before, w.bytes().unwrap());
        op(&mut w, Action::EnterCell);
        assert!(w.instance_candidates().is_empty());
        op(&mut w, Action::Place("TOP".into()));
        assert!(w.click((0., 0.)).is_err());
        assert_eq!(before, w.bytes().unwrap());
        while !w.edits.is_empty() {
            w.handle(Event::Undo).unwrap();
        }
        assert_eq!(w.bytes().unwrap(), original);
        while !w.redo.is_empty() {
            w.handle(Event::Redo).unwrap();
        }
        assert_eq!(before, w.bytes().unwrap());
    }
    #[test]
    fn mask38_polygon_path_and_existing_record_changes() {
        let mut w = blank();
        for mode in [Mode::Polygon, Mode::Path] {
            w.handle(Event::Mode(mode)).unwrap();
            for pt in [(0., 0.), (2000., 0.), (2000., 500.)] {
                w.click(pt).unwrap();
            }
            op(&mut w, Action::Finish);
        }
        let data = w.bytes().unwrap();
        let mut w = Workspace::from_bytes("shapes.gds".into(), data.clone(), true).unwrap();
        w.layer = "1/0".into();
        w.width = "900".into();
        w.click((500., 0.)).unwrap();
        assert_eq!(w.layer, w.base[1].layer);
        assert_eq!(w.width.parse::<f64>().unwrap(), w.base[1].width);
        assert_eq!(w.editor.selected, BTreeSet::from([1]));
        w.layer = "10/0".into();
        w.width = "400".into();
        op(&mut w, Action::Apply);
        op(&mut w, Action::Duplicate);
        op(&mut w, Action::Delete);
        let bytes = w.bytes().unwrap();
        let disk = Workspace::from_bytes("check.gds".into(), bytes, true).unwrap();
        assert_eq!(disk.base.len(), 2);
        assert_eq!(disk.base[1].layer, "10/0");
        assert_eq!(disk.base[1].width, 400.);
        for _ in 0..3 {
            w.handle(Event::Undo).unwrap();
        }
        assert_eq!(data, w.bytes().unwrap());
    }
    #[test]
    fn mask39_instances_are_atomic_and_hidden_elements_are_protected() {
        let mut w = Workspace::open(Path::new("../examples/asic/mask-inverter/INV.gds")).unwrap();
        let initial = w.bytes().unwrap();
        let count = w.local(&w.root).unwrap().len();
        op(&mut w, Action::SelectAll);
        assert_eq!(w.editor.selected.len(), count);
        op(&mut w, Action::Duplicate);
        assert_eq!(w.editor.selected.len(), count);
        assert_eq!(w.local(&w.root).unwrap().len(), count * 2);
        let copy = Workspace::from_bytes("duplicate.gds".into(), w.bytes().unwrap(), true).unwrap();
        assert_eq!(copy.local(&w.root).unwrap().len(), count * 2);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), initial);
        op(&mut w, Action::SelectAll);
        let layers = w.layers.keys().cloned().collect::<Vec<_>>();
        for key in layers {
            w.handle(Event::Hide(key)).unwrap();
        }
        assert!(w.editor.selected.is_empty());
        assert!(w.handle(Event::MaskEdit(Action::Delete)).is_err());
        assert_eq!(initial, w.bytes().unwrap());
    }
    #[test]
    fn mask39_crossing_rectangle_checks_geometry_not_just_bounds() {
        let mut w = blank();
        w.handle(Event::Mode(Mode::Path)).unwrap();
        for p in [(0., 0.), (2000., 0.), (2000., 2000.)] {
            w.click(p).unwrap();
        }
        op(&mut w, Action::Finish);
        w.handle(Event::Mode(Mode::Inspect)).unwrap();
        op(
            &mut w,
            Action::BoxSelect((1500., 500.), (500., 1500.), false),
        );
        assert!(w.editor.selected.is_empty());
        op(
            &mut w,
            Action::BoxSelect((2100., 500.), (1500., 1500.), false),
        );
        assert_eq!(w.editor.selected.len(), 1);
    }
    #[test]
    fn mask38_route_existing_gds_without_mutating_source() {
        for name in ["INV-open", "ports"] {
            let mut w = Workspace::open(Path::new(&format!(
                "../examples/asic/multilayer/{name}.gds"
            )))
            .unwrap();
            let old = w.bytes().unwrap();
            w.route_design(true).unwrap();
            assert!(w.dirty());
            let bytes = w.bytes().unwrap();
            let q = Workspace::from_bytes("routed.gds".into(), bytes.clone(), true).unwrap();
            assert!(
                mask_route::islands(&q.data, &q.root, 200).unwrap()["nets"]
                    .as_object()
                    .unwrap()
                    .is_empty()
            );
            w.handle(Event::Undo).unwrap();
            assert_eq!(old, w.bytes().unwrap());
            w.handle(Event::Redo).unwrap();
            assert_eq!(bytes, w.bytes().unwrap());
        }
    }
}
