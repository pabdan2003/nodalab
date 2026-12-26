// SPDX-License-Identifier: MIT
//! A second projection of the active sheet. Editing the assembly updates ordinary schematic wires.
use super::*;
use iced::{
    Point, Rectangle, Renderer, mouse,
    widget::{canvas, column, container, row, scrollable, text},
};
use std::collections::{BTreeMap, HashSet};
use ui::{action, choice};
mod layout;
mod scene;
mod sync;
mod tht;

const ROWS: usize = 14;
const POS: [usize; 2] = [0, 13];
const NEG: [usize; 2] = [1, 12];
type Hole = usize; // column * ROWS + row
type Lead = [Hole; 2];
fn strip(h: Hole) -> usize {
    match h % ROWS {
        0 => 0,
        1 | 12 => 1,
        13 => 2,
        r => 3 + 2 * (h / ROWS) + usize::from(r >= 7),
    }
}
fn label(h: Hole) -> String {
    format!(
        "{}{}",
        [
            "A+", "A−", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "B−", "B+"
        ][h % ROWS],
        h / ROWS + 1
    )
}
fn sockets(start: Hole, n: usize, k: &str) -> Vec<Hole> {
    // DIP-8 pin 1 lies on f; pins 5–8 return along e, across the trench.
    if tht::dual(k, n) {
        let half = n.div_ceil(2);
        return (0..n)
            .map(|i| {
                if i < half {
                    start + i * ROWS
                } else {
                    start + (n - 1 - i) * ROWS - 1
                }
            })
            .collect();
    }
    let pitch = match k {
        "LED" => 1,
        "C" | "C_CERAMIC" | "C_ELECTROLYTIC" | "NTC" | "PTC" | "PTC_SWITCH"
        | "NTCLE100E3103JB0" | "NTCLE100E3104JB0" | "LDR" | "FSR" | "POT" | "LAMP" => 2,
        _ => 4,
    };
    (0..n)
        .map(|i| start + i * ROWS * if n == 2 { pitch } else { 1 })
        .collect()
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Close,
    Hit(Hole),
    Remove(Hole),
    Move(usize),
    BrowseStep(usize),
    RemoveStep(usize),
    Auto,
    Clear,
    Resize(usize, usize),
    Module(bool),
    Power(usize, u8),

    Camera(f32, f32, f32),
    Pan(f32, f32),
    Zoom(f32, iced::Vector),
    Fit,
}
fn msg(a: Action) -> Msg {
    Msg::Breadboard(a)
}
#[derive(Default, Clone)]
struct Assembly {
    cols: usize,
    sizes: Vec<usize>,
    module: bool,
    pins: Vec<Vec<Hole>>,
    sources: [Option<usize>; 2],
    rails: [u8; 2], // 0, 33 or 50 in tenths of a volt
    leads: Vec<Lead>,
    signature: Value,
}
impl Assembly {
    fn from_sheet(s: &Value, restore: bool) -> Result<Self, String> {
        let (_, nets) = extract(s, false)?;
        let cs = parts(s);
        let mut sources = [None; 2];
        for (i, c) in cs.iter().enumerate() {
            if kind(c) == "V"
                && nets[i].first() == Some(&-1)
                && matches!(value(c), 3.3 | 5.)
                && let Some(k) = c["mb102"].as_u64().filter(|&k| k < 2)
            {
                sources[k as usize] = Some(i);
            }
        }
        let saved = &s["breadboard"];
        let last = &saved["layout"][2];
        let last_a = last.as_u64().or_else(|| last[0].as_u64());
        if sources[0].is_none() && (saved["module"] != false || last_a.is_some()) {
            sources[0] = cs.iter().enumerate().position(|(i, c)| {
                kind(c) == "V"
                    && (saved["module"] != false || last_a == Some(i as u64))
                    && sources[1] != Some(i)
                    && nets[i].first() == Some(&-1)
                    && nets[i].get(1).is_some_and(|&v| v >= 0)
                    && matches!(value(c), 3.3 | 5.)
            });
        }
        let mut b = Self {
            sources,
            rails: sources.map(|o| o.map_or(0, |i| (value(&cs[i]) * 10.).round() as u8)),
            ..Default::default()
        };
        // Legacy mounts had four columns between all two-pin terminals and
        // a single row of IC pins. Keep their exact contacts until rebuilt.
        let legacy = restore
            && saved["layout"][0]
                == json!(cs.iter().map(|c| (name(c), kind(c))).collect::<Vec<_>>())
            && saved["pins"].is_null();
        b.layout(s, &nets, restore, legacy)?;
        // A rebuild should not energize an output the user switched off.
        for (k, src) in sources.iter().enumerate() {
            if saved["rails"][k] == 0
                && src.is_some_and(|i| {
                    !b.pins
                        .iter()
                        .zip(&nets)
                        .any(|(pins, net)| !pins.is_empty() && net.contains(&nets[i][1]))
                })
            {
                b.rails[k] = 0;
            }
        }
        let exact = restore && saved["layout"] == b.signature;
        let same_parts = restore
            && [0, 2, 3]
                .into_iter()
                .all(|i: usize| saved["layout"][i] == b.signature[i]);
        if same_parts {
            let mut used = HashSet::new();
            let error = || "Montaje de protoboard inválido".to_owned();
            let positions: Vec<Option<usize>> =
                serde_json::from_value(saved["starts"].clone()).map_err(|_| error())?;
            if positions.len() != cs.len() {
                return Err(error());
            }
            for (i, ((p, start), c)) in b.pins.iter_mut().zip(positions).zip(cs).enumerate() {
                if p.is_empty() && start.is_none() {
                    continue;
                }
                let h = start.ok_or_else(error)?;
                if p.is_empty() || h >= b.cols * ROWS || !(2..12).contains(&(h % ROWS)) {
                    return Err(error());
                }
                let old = sockets(h, p.len(), "");
                if legacy || saved["pins"][i] == json!(old) {
                    *p = old;
                } else {
                    if tht::dual(kind(c), p.len()) && h % ROWS != 7 {
                        return Err(error());
                    }
                    *p = sockets(h, p.len(), kind(c));
                    if saved["pins"][i] != json!(p) {
                        return Err(error());
                    }
                }
                if p.iter().any(|&v| {
                    v >= b.cols * ROWS
                        || layout::location(&b.sizes, v).0 != layout::location(&b.sizes, h).0
                        || !used.insert(v)
                }) {
                    return Err(error());
                }
            }
        }
        if exact {
            let mut used: HashSet<_> = b.pins.iter().flatten().copied().collect();
            let error = || "Montaje de protoboard inválido".to_owned();
            let saved_rails: [u8; 2] =
                serde_json::from_value(saved["rails"].clone()).map_err(|_| error())?;
            for (i, v) in saved_rails.into_iter().enumerate() {
                if v == 0 {
                    b.rails[i] = 0
                }
            }
            b.leads = serde_json::from_value(saved["jumpers"].clone()).map_err(|_| error())?;
            if saved_rails.iter().any(|v| !matches!(v, 0 | 33 | 50))
                || b.leads.iter().any(|&[a, z]| {
                    a >= b.cols * ROWS
                        || z >= b.cols * ROWS
                        || b.strip(a) == b.strip(z)
                        || [a, z]
                            .iter()
                            .any(|&v| v >= b.cols * ROWS || !used.insert(v))
                })
            {
                return Err(error());
            }
            if !sync::same(&b.targets(s)?, &nets) {
                return Self::from_sheet(s, false);
            }
        } else {
            // Chain adjacent strips of each schematic net, reserving distinct holes.
            let mut groups: BTreeMap<isize, Vec<Hole>> = BTreeMap::new();
            for (ps, ns) in b.pins.iter().zip(&nets) {
                for (&h, &n) in ps.iter().zip(ns) {
                    groups.entry(n).or_default().push(h)
                }
            }
            let mut used: HashSet<_> = b.pins.iter().flatten().copied().collect();
            for (n, mut hs) in groups {
                hs.sort_unstable();
                hs.dedup_by_key(|h| b.strip(*h));
                let rail = if n < 0 {
                    Some(NEG[usize::from(hs[0] % ROWS >= 7)])
                } else {
                    sources
                        .iter()
                        .position(|src| src.is_some_and(|i| nets[i][1] == n))
                        .map(|k| POS[k])
                };
                if let Some(r) = rail {
                    hs.insert(0, (hs[0] / ROWS).min(b.sizes[0] - 1) * ROWS + r)
                }
                for pair in hs.windows(2) {
                    let mut lead = [0; 2];
                    for j in 0..2 {
                        let h = pair[j];
                        let v = (0..b.cols * ROWS)
                            .filter(|&k| b.strip(k) == b.strip(h) && !used.contains(&k))
                            .min_by_key(|&k| k.abs_diff(h))
                            .ok_or("Sin orificios disponibles")?;
                        used.insert(v);
                        lead[j] = v;
                    }
                    b.leads.push(lead)
                }
            }
        }
        if same_parts && !exact && !sync::same(&b.targets(s)?, &nets) {
            return Self::from_sheet(s, false);
        }
        Ok(b)
    }
    fn data(&self) -> Value {
        json!({"sizes":self.sizes,"module":self.module,"layout":self.signature,"pins":self.pins,"starts":self.pins.iter().map(|p|p.first()).collect::<Vec<_>>(),"jumpers":self.leads,"rails":self.rails})
    }
    fn occupied(&self, h: Hole) -> bool {
        self.pins.iter().any(|p| p.contains(&h)) || self.leads.iter().any(|p| p.contains(&h))
    }
    fn roots(&self) -> Vec<usize> {
        let n = 3 + 2 * self.cols + 4 * (self.sizes.len() - 1);
        let mut g = Groups((0..n).collect());
        for &[a, b] in &self.leads {
            g.union(self.strip(a), self.strip(b))
        }
        (0..n).map(|i| g.root(i)).collect()
    }
    fn contact(&self, h: Hole) -> Option<(usize, usize)> {
        for (i, p) in self.pins.iter().enumerate() {
            if let Some(j) = p.iter().position(|&a| a == h) {
                return Some((i, j));
            }
        }
        let r = self.roots();
        let root = r[self.strip(h)];
        for local in [true, false] {
            for (i, p) in self.pins.iter().enumerate() {
                if let Some(j) = p.iter().position(|&a| {
                    if local {
                        self.strip(a) == self.strip(h)
                    } else {
                        r[self.strip(a)] == root
                    }
                }) {
                    return Some((i, j));
                }
            }
        }
        for (k, src) in self.sources.iter().enumerate() {
            if let Some(i) = src {
                if root == r[1] {
                    return Some((*i, 0));
                }
                if self.rails[k] != 0 && root == r[self.strip(POS[k])] {
                    return Some((*i, 1));
                }
            }
        }
        None
    }
}
fn signature(s: &Value, nets: &[Vec<isize>], sources: [Option<usize>; 2], cols: usize) -> Value {
    json!([
        parts(s)
            .iter()
            .map(|c| (name(c), kind(c)))
            .collect::<Vec<_>>(),
        nets,
        if sources[1].is_none() {
            json!(sources[0])
        } else {
            json!(sources)
        },
        cols
    ])
}
pub struct Bench {
    board: Assembly,
    start: Option<Hole>,
    moving: Option<usize>,
    notice: String,
    camera: scene::Camera,
    models: Vec<Option<tht::Mesh>>,
    regulator: Option<tht::Mesh>,
    lit: std::cell::RefCell<Vec<bool>>,
    model_layer: canvas::Cache,
}
impl Bench {
    fn new(s: &Value) -> Result<Self, String> {
        let board = Assembly::from_sheet(s, true)?;
        let mut comparable = board.data();
        for key in ["pins", "sizes", "module"] {
            if s["breadboard"][key].is_null() {
                comparable.as_object_mut().unwrap().remove(key);
            }
        }
        let stale = !s["breadboard"].is_null() && comparable != s["breadboard"];
        Ok(Self {
            board,
            start: None,
            moving: None,
            notice: if stale {
                "Esquema modificado · montaje regenerado".into()
            } else {
                String::new()
            },
            camera: Default::default(),
            models: vec![],
            regulator: None,
            lit: Default::default(),
            model_layer: Default::default(),
        })
    }
    fn event(&mut self, s: &Value, a: Action) -> Result<bool, String> {
        use Action::*;
        let b = &mut self.board;
        self.notice.clear();
        match a {
            Camera(y, t, z) => {
                self.camera.adjust(y, t, z);
                return Ok(false);
            }
            Zoom(factor, pivot) => {
                self.camera.zoom_at(factor, pivot);
                return Ok(false);
            }
            Pan(x, y) => {
                self.camera.pan = self.camera.pan + iced::Vector::new(x, y);
                return Ok(false);
            }
            Fit => {
                self.camera = Default::default();
                return Ok(false);
            }
            Move(i) => {
                self.moving = Some(i);
                self.start = None;
                return Ok(false);
            }
            Remove(h) => {
                self.start = None;
                self.moving = None;
                let Some(i) = b.leads.iter().position(|p| p.contains(&h)) else {
                    return Ok(false);
                };
                b.leads.remove(i);
            }
            Hit(h) if h < b.cols * ROWS => {
                if let Some(i) = self.moving {
                    let k = kind(&parts(s)[i]);
                    if tht::dual(k, b.pins[i].len()) && h % ROWS != 7 {
                        return Err("DIP · Pin 1 → f".into());
                    }
                    let p = sockets(h, b.pins[i].len(), k);
                    if !(2..12).contains(&(h % ROWS))
                        || p.iter().any(|&v| {
                            v >= b.cols * ROWS
                                || layout::location(&b.sizes, h).0
                                    != layout::location(&b.sizes, v).0
                                || b.occupied(v) && !b.pins[i].contains(&v)
                        })
                    {
                        return Err("Posición ocupada o fuera del banco".into());
                    }
                    b.pins[i] = p;
                    self.moving = None;
                } else if self.start == Some(h) {
                    self.start = None;
                    return Ok(false);
                } else if b.occupied(h) {
                    return Err("Orificio ocupado · usa otro del mismo grupo".into());
                } else if let Some(first) = self.start {
                    if b.strip(first) == b.strip(h) {
                        return Err("Ya comparten contacto interno".into());
                    }
                    b.leads.push([first, h]);
                    self.start = None;
                } else {
                    self.start = Some(h);
                    return Ok(false);
                }
            }
            Power(i, v) if b.module && i < 2 && matches!(v, 0 | 33 | 50) => b.rails[i] = v,
            Resize(i, size) => {
                b.resize(i, size)?;
                self.camera = Default::default();
            }
            Module(on) => {
                b.module = on;
                if !on {
                    b.rails = [0; 2];
                }
                self.camera = Default::default();
            }
            Clear => b.leads.clear(),
            Auto => *b = Assembly::from_sheet(s, false)?,
            _ => return Ok(false),
        }
        self.start = None;
        self.moving = None;
        Ok(true)
    }
}
fn surface_mount(model: &Value) -> bool {
    let file = string(model, "name").to_ascii_uppercase();
    !file.contains("THT")
        && [
            "SMD", "SMT", "SOIC", "SOT-", "SOT23", "QFN", "QFP", "BGA", "TSSOP", "SSOP",
        ]
        .iter()
        .any(|s| file.contains(s))
}
impl App {
    fn assign_step(&mut self, i: usize, model: Option<Value>) {
        if model.as_ref().is_some_and(surface_mount) {
            self.bench.as_mut().unwrap().notice =
                "Usa un STEP THT · Choose a through-hole model".into();
            return;
        }
        if let Some(m) = &model
            && let Err(err) = physical::model_triangles(&Value::Null, m, 0., 60000)
        {
            self.bench.as_mut().unwrap().notice = err;
            return;
        }
        self.checkpoint();
        let part = &mut self.edit()["components"][i];
        if let Some(m) = model {
            part["model_3d"] = m;
        } else if let Some(obj) = part.as_object_mut() {
            obj.remove("model_3d");
        }
        self.reload_bread_models();
    }
    pub(crate) fn reload_bread_models(&mut self) {
        if let Some(mut bench) = self.bench.take() {
            bench.models_from(self);
            self.bench = Some(bench);
        }
    }
    fn bread_model<'a>(&'a self, c: &'a Value) -> Option<&'a Value> {
        c.get("model_3d")
            .filter(|v| v.is_object() && !surface_mount(v))
            .or_else(|| {
                c["external_definition"]
                    .get("model_3d")
                    .filter(|v| v.is_object() && !surface_mount(v))
            })
            .or_else(|| {
                self.physical_editor(workspaces::Kind::Pcb)?
                    .breadboard_model(&self.title, c)
                    .filter(|m| !surface_mount(m))
            })
    }
    pub fn bread_event(&mut self, mut a: Action) {
        use Action::*;
        if matches!(a, Open | Close) {
            self.anchor = None;
            self.tool = Tool::Select;
            self.probe_plot.expanded = false;
            self.select(None);
            if matches!(a, Close) {
                self.bench = None;
                return;
            }
            match Bench::new(self.sheet()) {
                Ok(mut b) => {
                    b.models_from(self);
                    self.bench = Some(b)
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        if let BrowseStep(i) | RemoveStep(i) = a {
            if self.bench.is_none() || i >= parts(self.sheet()).len() {
                return;
            }
            let model = if matches!(a, BrowseStep(_)) {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("STEP", &["stp", "step", "STP", "STEP"])
                    .pick_file()
                else {
                    return;
                };
                match physical::import_step(&path) {
                    Ok(model) => Some(model),
                    Err(e) => {
                        self.bench.as_mut().unwrap().notice = e;
                        return;
                    }
                }
            } else {
                None
            };
            self.assign_step(i, model);
            return;
        }
        let Some(mut bench) = self.bench.take() else {
            return;
        };
        if matches!(a, Camera(..) | Pan(..) | Zoom(..) | Fit | Move(..)) {
            if matches!(a, Move(_)) {
                self.tool = Tool::Select;
            }
            let _ = bench.event(self.sheet(), a);
            bench.model_layer.clear();
            self.bench = Some(bench);
            return;
        }
        let before = bench.board.clone();
        let result = (|| -> Result<(), String> {
            let mut draft = None;
            if let Hit(h) = a {
                if h >= bench.board.cols * ROWS {
                    return Ok(());
                }
                match self.tool {
                    Tool::Probe(q) => {
                        let (i, j) = bench
                            .board
                            .contact(h)
                            .ok_or("Elige un terminal o una fila conectada")?;
                        let target = probes::Target {
                            owner: Selection::Part(i),
                            at: j as f64,
                        };
                        if q == probes::Quantity::Current && !bench.board.pins[i].contains(&h) {
                            return Err(
                                "Elige el pin exacto de la rama para medir corriente".into()
                            );
                        }
                        self.edit_probe(probes::Edit::Add(target, q, (60., -40.)));
                        return Ok(());
                    }
                    Tool::Place(_) | Tool::Repeat => {
                        let mut sheet = self.sheet().clone();
                        let at = sync::space(&sheet);
                        let c = if let Tool::Place(k) = self.tool {
                            self.placement(k, at)
                        } else {
                            self.repeat_part(at)
                        };
                        let k = kind(&c);
                        let n = pins(&c).len();
                        if n == 0 || k == "GND" {
                            return Err("Usa el riel negativo como tierra".into());
                        }
                        let i = parts(&sheet).len();
                        sheet["components"].as_array_mut().unwrap().push(c);
                        bench.board.pins.push(vec![usize::MAX; n]);
                        bench.moving = Some(i);
                        draft = Some(sheet);
                    }
                    _ if bench.moving.is_none() && bench.board.occupied(h) => {
                        let hole = (0..bench.board.cols * ROWS)
                            .filter(|&v| {
                                bench.board.strip(v) == bench.board.strip(h)
                                    && !bench.board.occupied(v)
                            })
                            .min_by_key(|&v| v.abs_diff(h))
                            .ok_or("Sin orificios libres en esta fila")?;
                        a = Hit(hole);
                    }
                    _ => (),
                }
            }
            if bench.event(draft.as_ref().unwrap_or_else(|| self.sheet()), a)? {
                let mut sheet = draft.unwrap_or_else(|| self.sheet().clone());
                bench.board.apply(&mut sheet)?;
                if parts(&sheet).len() != parts(self.sheet()).len()
                    && Assembly::from_sheet(&sheet, true)?.signature != bench.board.signature
                {
                    return Err("Sin espacio para la pieza. Amplía el circuito en 2D.".into());
                }
                if sheet != *self.sheet() {
                    self.checkpoint();
                    *self.edit() = sheet;
                    bench.models_from(self);
                    self.select(None);
                    self.anchor = None;
                    if matches!(self.tool, Tool::Place(_)) {
                        self.tool = Tool::Select
                    }
                    self.refresh_simulation();
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            bench.board = before;
            bench.moving = None;
            bench.start = None;
            bench.notice = e
        }
        self.bench = Some(bench);
    }
}
impl Bench {
    pub(crate) fn step_count(&self) -> usize {
        self.models.iter().flatten().count()
    }
    pub(crate) fn models_from(&mut self, app: &App) {
        self.model_layer.clear();
        self.regulator = if self.board.module {
            tht::power(self.board.rails).ok()
        } else {
            None
        };
        let mut remaining = 600_000;
        self.models = parts(app.sheet())
            .iter()
            .zip(&self.board.pins)
            .map(|(c, p)| {
                if p.is_empty() {
                    return None;
                }
                let model = app.bread_model(c);
                let pose = if kind(c) == "IC555"
                    && !model.is_some_and(|m| string(m, "name") == tht::filename(kind(c), p.len()))
                {
                    json!({"angle":-90.})
                } else {
                    Value::Null
                };
                let mesh = if let Some(m) = model {
                    physical::model_triangles(&pose, m, 0., remaining).map(tht::Mesh::from)
                } else {
                    if *p != sockets(p[0], p.len(), kind(c)) {
                        return None;
                    }
                    tht::model(kind(c), p.len()).and_then(|m| {
                        if m.len() <= remaining {
                            Ok(m)
                        } else {
                            Err("Límite de triángulos STEP".into())
                        }
                    })
                };
                match mesh {
                    Ok(tris) => {
                        remaining -= tris.len();
                        Some(tris)
                    }
                    Err(e) => {
                        self.notice = format!("{} · STEP · {}", name(c), e);
                        None
                    }
                }
            })
            .collect();
    }
    pub fn cancel(&mut self) {
        self.start = None;
        self.moving = None;
        self.notice.clear()
    }
    pub fn refresh(&mut self, s: &Value) -> Result<(), String> {
        let board = Assembly::from_sheet(s, true)?;
        if self.board.data() != board.data() {
            self.board = board;
            self.cancel()
        }
        Ok(())
    }
    pub fn side<'a>(&'a self, app: &'a App) -> Element<'a, Msg> {
        use Action::*;
        let t = |en, es| app.tr(en, es);
        let b = &self.board;
        let cs = parts(app.sheet());
        let mut side = column![text(t("Breadboards", "Protoboards")).size(17)].spacing(7);
        for (i, &width) in b.sizes.iter().enumerate() {
            let mut line = row![
                text(format!("#{}", i + 1)).size(13).width(Fill),
                choice("30", msg(Resize(i, 30)), width == 30),
                choice("63", msg(Resize(i, 63)), width == 63)
            ]
            .align_y(iced::Alignment::Center)
            .spacing(3);
            if b.sizes.len() > 1 {
                line = line.push(action("×", msg(Resize(i, 0))))
            }
            side = side.push(line);
        }
        side = side
            .push(
                row![
                    action(t("+ Small", "+ Chico"), msg(Resize(b.sizes.len(), 30))),
                    action(t("+ Large", "+ Grande"), msg(Resize(b.sizes.len(), 63)))
                ]
                .spacing(4),
            )
            .push(iced::widget::horizontal_rule(1))
            .push(
                row![
                    text("MB102").size(17).width(Fill),
                    action(
                        if b.module {
                            t("Remove", "Quitar")
                        } else {
                            t("Mount", "Montar")
                        },
                        msg(Module(!b.module))
                    )
                ]
                .align_y(iced::Alignment::Center),
            );
        let count = self.step_count();
        if count > 0 {
            side = side.push(text(format!("STEP · {count}")).size(12));
        }
        if b.module {
            for (k, &src) in b.sources.iter().enumerate() {
                if let Some(i) = src {
                    side = side.push(text(format!("{} · {}", ["A", "B"][k], name(&cs[i]))).size(13))
                }
            }
            for (i, title) in [
                t("A   Upper rail", "A   Riel superior"),
                t("B   Lower rail", "B   Riel inferior"),
            ]
            .iter()
            .enumerate()
            {
                let mut buttons = row![].spacing(4);
                for (v, k) in [(0, "OFF"), (33, "3.3 V"), (50, "5 V")] {
                    buttons = buttons.push(choice(k, msg(Power(i, v)), b.rails[i] == v));
                }
                side = side.push(text(*title).size(13)).push(buttons);
            }
        }
        side = side
            .push(iced::widget::horizontal_rule(1))
            .push(text(format!("{}  ·  {}", t("Jumpers", "Puentes"), b.leads.len())).size(14))
            .push(
                text(t(
                    "Click two free holes. Right-click either end to remove a wire.",
                    "Pulsa dos orificios libres. Clic derecho en un extremo para quitar el puente.",
                ))
                .size(13),
            )
            .push(
                text(t(
                    "Move a part by choosing its name and then its first hole.",
                    "Para mover una pieza elige su nombre y luego el orificio del pin 1.",
                ))
                .size(13),
            );
        for (i, p) in b.pins.iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            let mut info = format!(
                "{}   {} – {}",
                name(&cs[i]),
                b.label(p[0]),
                b.label(*p.last().unwrap())
            );
            if matches!(kind(&cs[i]), "R" | "C" | "L" | "V") {
                info += &format!("\n{}", si(value(&cs[i]), string(&cs[i], "unit")));
            }
            if let Some(read) = app.reading(i) {
                if let Some(v) = read.pin_value(0, false) {
                    info += &format!("\nP1   {}", si(v, "V"))
                }
                if let Some(v) = read.current {
                    info += &format!("    {}", si(v, "A"))
                }
            }
            let model = app.bread_model(&cs[i]);
            side = side.push(
                row![
                    choice(info, msg(Move(i)), self.moving == Some(i)).width(Fill),
                    action("STEP…", msg(BrowseStep(i)))
                ]
                .align_y(iced::Alignment::Center),
            );
            if let Some(m) = model {
                let mut line = row![text(string(m, "name")).size(11).width(Fill)];
                if cs[i]["model_3d"].is_object() {
                    line = line.push(action("×", msg(RemoveStep(i))));
                }
                side = side.push(line);
            } else if self.models.get(i).is_some_and(Option::is_some) {
                side = side.push(text(tht::filename(kind(&cs[i]), p.len())).size(11));
            }
        }
        side = side
            .push(action(t("Rebuild layout", "Reubicar piezas"), msg(Auto)))
            .push(action(t("Clear jumpers", "Quitar puentes"), msg(Clear)));
        container(scrollable(container(side).padding([0, 10])).height(Fill))
            .padding(10)
            .width(234)
            .into()
    }
    pub fn view<'a>(&'a self, app: &'a App) -> Element<'a, Msg> {
        use Action::*;
        use iced::Alignment::Center;
        let t = |en, es| app.tr(en, es);
        let cs = parts(app.sheet());
        let status = if !self.notice.is_empty() {
            self.notice.clone()
        } else if let Some(h) = self.start {
            format!("{} ...   Esc", self.board.label(h))
        } else if let Some(i) = self.moving {
            format!("{} · pin 1   Esc", name(&cs[i]))
        } else if app.report.is_some() {
            t(
                "Hover a hole for voltage",
                "Pasa sobre un orificio para leer voltaje",
            )
            .into()
        } else {
            t(
                "Pinch or wheel to zoom · Two fingers to pan · Right-drag to rotate",
                "Pellizca para zoom · Dos dedos para mover · Arrastre derecho para girar",
            )
            .into()
        };
        let bar = row![
            action("−", msg(Camera(0., 0., 0.82))),
            action("+", msg(Camera(0., 0., 1.22))),
            action(t("Left", "Izq."), msg(Camera(-0.16, 0., 1.))),
            action(t("Right", "Der."), msg(Camera(0.16, 0., 1.))),
            action(t("Lower", "Bajar"), msg(Camera(0., -0.16, 1.))),
            action(t("Raise", "Subir"), msg(Camera(0., 0.16, 1.))),
            action(t("Fit", "Ajustar"), msg(Fit)),
            text(status).size(13)
        ]
        .spacing(4)
        .padding(5)
        .align_y(Center);
        let drawing = canvas(scene::Scene(self, app)).width(Fill).height(Fill);
        column![drawing, bar].height(Fill).into()
    }
}
#[cfg(test)]
pub(crate) fn example() -> App {
    let mut a = App::new();
    a.load(
        parse(include_bytes!("../../examples/led-dc.csin")).unwrap(),
        "led-dc.csin".into(),
    );
    a.english = false;
    let _ = a.update(msg(Action::Open));
    a.accept(sim::run(a.sheet(), Analysis::Dc).map(Arc::new));
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    fn event(a: &mut App, op: Action) {
        let _ = a.update(msg(op));
        let b = a.bench.as_ref().unwrap();
        assert!(b.notice.is_empty(), "{}", b.notice);
        assert!(sync::same(
            &b.board.targets(a.sheet()).unwrap(),
            &extract(a.sheet(), false).unwrap().1
        ));
    }
    #[test]
    fn breadboard_link_boards_resize_and_restore() {
        let mut a = App::new();
        a.load(empty(), "multi.csin".into());
        event(&mut a, Open);
        event(&mut a, Resize(1, 63));
        event(&mut a, Resize(2, 30));
        let base = 93 * ROWS;
        let _ = a.update(Msg::Tool(Tool::Place("R")));
        event(&mut a, Hit(base + 2));
        event(&mut a, Power(0, 50));
        for h in [base + 3, base, base + 4 * ROWS + 3, base + 1] {
            event(&mut a, Hit(h))
        }
        let b = &a.bench.as_ref().unwrap().board;
        assert_eq!(b.label(base + 2), "3·a1");
        let roots = b.roots();
        assert_ne!(roots[b.strip(base)], roots[b.strip(0)]);
        assert_ne!(roots[b.strip(base + 1)], roots[b.strip(1)]);
        assert_ne!(roots[b.strip(base + 1)], roots[b.strip(base + 12)]);
        for h in [0, base + ROWS, 1, base + ROWS + 1] {
            event(&mut a, Hit(h))
        }
        let saved = a.doc.clone();
        let _ = a.update(msg(Resize(2, 0)));
        assert_eq!(a.doc, saved);
        event(&mut a, Resize(1, 0));
        event(&mut a, Resize(0, 63));
        let b = &a.bench.as_ref().unwrap().board;
        assert_eq!(b.sizes, [63, 30]);
        assert_eq!(b.pins[0][0], 63 * ROWS + 2);
        assert_eq!(b.leads[2], [0, 64 * ROWS]);
        assert_eq!(Bench::new(a.sheet()).unwrap().board.data(), b.data());
        assert!(
            (sim::run(a.sheet(), Analysis::Dc).unwrap().rows[0][0]
                .current
                .unwrap()
                .abs()
                - 0.005)
                .abs()
                < 1e-7
        );
        let _ = a.update(Msg::Undo);
        assert_eq!(a.bench.as_ref().unwrap().board.sizes, [30, 30]);
        let _ = a.update(Msg::Undo);
        assert_eq!(a.doc, saved);
        assert_eq!(a.bench.as_ref().unwrap().board.sizes, [30, 63, 30]);
    }
    #[test]
    fn breadboard_detach_reconnect_power() {
        let mut a = example();
        event(&mut a, Module(false));
        let b = a.bench.as_ref().unwrap();
        assert!(!b.board.module && b.regulator.is_none());
        assert_eq!(b.board.rails, [0; 2]);
        assert_eq!(Bench::new(a.sheet()).unwrap().board.data(), b.board.data());
        event(&mut a, Power(0, 33));
        assert_eq!(a.bench.as_ref().unwrap().board.rails, [0; 2]);
        event(&mut a, Module(true));
        assert!(a.bench.as_ref().unwrap().regulator.is_some());
        event(&mut a, Auto);
        assert_eq!(a.bench.as_ref().unwrap().board.rails, [0; 2]);
        event(&mut a, Power(0, 33));
        assert_eq!(value(&parts(a.sheet())[3]), 3.3);
        let _ = a.update(Msg::Undo);
        assert_eq!(a.bench.as_ref().unwrap().board.rails, [0; 2]);
    }
    #[test]
    fn breadboard_auto_packs_large_sheets_without_straddling() {
        let mut s = json!({"components":[],"wires":[]});
        for j in 0..28 {
            let c = catalog::create(&s, "R", (200. * j as f64, 0.));
            s["components"].as_array_mut().unwrap().push(c);
        }
        let mut b = Assembly::from_sheet(&s, true).unwrap();
        assert_eq!(b.sizes, [63, 63]);
        assert!(b.pins.iter().all(|p| p[0] / ROWS / 63 == p[1] / ROWS / 63));
        let before = b.pins.clone();
        assert!(b.resize(0, 30).is_err());
        assert_eq!(b.pins, before);
        b.apply(&mut s).unwrap();
        assert_eq!(Bench::new(&s).unwrap().board.data(), b.data());
    }
    #[test]
    fn breadboard_smd_falls_back_to_tht() {
        let mut a = example();
        a.edit()["components"][1]["model_3d"] = json!({"name":"R_0805_SMD.step"});
        a.reload_bread_models();
        assert!(a.bread_model(&parts(a.sheet())[1]).is_none());
        let model = a.bench.as_ref().unwrap().models[1].as_ref().unwrap();
        assert!(model.iter().flat_map(|t| t.p).any(|p| p[2] < 0.));
    }
    #[test]
    fn breadboard_edits_use_the_schematic_solver_history_and_save_file() {
        let mut a = example();
        let original = a.doc.clone();
        let original_wires = wires(a.sheet()).to_vec();
        let original_report = a.report.clone().unwrap();
        event(&mut a, Power(0, 33));
        assert_eq!(value(&parts(a.sheet())[3]), 3.3);
        assert_eq!(wires(a.sheet()), original_wires);
        let solved = sim::run(a.sheet(), Analysis::Dc).unwrap();
        assert!(
            solved.rows[0][1].current.unwrap().abs()
                < original_report.rows[0][1].current.unwrap().abs() - 0.001
        );
        let _ = a.update(Msg::Undo);
        assert_eq!(a.doc, original);
        let _ = a.update(Msg::Redo);
        assert_eq!(a.bench.as_ref().unwrap().board.rails[0], 33);
        event(&mut a, Clear);
        let r = a.bench.as_ref().unwrap().board.pins[1].clone();
        for h in [r[0] + 1, 13, r[1] + 1, 12] {
            event(&mut a, Hit(h))
        }
        event(&mut a, Power(1, 50));
        let saved = a.sheet()["breadboard"].clone();
        let _ = a.update(msg(Close));
        let s = a.sheet();
        assert!(!wires(s).is_empty());
        assert!(
            (sim::run(s, Analysis::Dc).unwrap().rows[0][1]
                .current
                .unwrap()
                .abs()
                - 0.005)
                .abs()
                < 1e-8
        );
        let doc = parse(&serde_json::to_vec(a.doc.as_ref()).unwrap()).unwrap();
        let s = sheet(&doc, 0);
        assert_eq!(Bench::new(s).unwrap().board.data(), saved);
        event(&mut a, Open);
        event(&mut a, Power(1, 33));
        assert!(
            (sim::run(a.sheet(), Analysis::Dc).unwrap().rows[0][1]
                .current
                .unwrap()
                .abs()
                - 0.0033)
                .abs()
                < 1e-8
        );
        event(&mut a, Hit(0));
        let before = a.doc.clone();
        let _ = a.update(msg(Hit(1)));
        assert!(a.bench.as_ref().unwrap().notice.contains("Cortocircuito"));
        assert_eq!(before, a.doc);
    }
    #[test]
    fn breadboard_disconnect_touching_symbols_and_undo() {
        let mut a = example();
        let saved = a.doc.clone();
        let lead = a
            .bench
            .as_ref()
            .unwrap()
            .board
            .leads
            .iter()
            .find(|p| p.iter().all(|&h| strip(h) >= 3))
            .copied()
            .unwrap();
        event(&mut a, Remove(lead[0]));
        let ns = extract(a.sheet(), false).unwrap().1;
        assert_ne!(ns[0][1], ns[1][0]);
        let _ = a.update(Msg::Undo);
        assert_eq!(a.doc, saved);
        assert!(a.bench.is_some());
    }
    #[test]
    fn breadboard_555_uses_dip_banks_without_shorting_nets() {
        let doc = parse(include_bytes!("../../examples/555-astable.csin")).unwrap();
        let s = sheet(&doc, 0);
        let board = Assembly::from_sheet(s, true).unwrap();
        let i = parts(s).iter().position(|c| kind(c) == "IC555").unwrap();
        let p = &board.pins[i];
        assert_eq!(p[0] % ROWS, 7);
        assert_eq!(p[7] + 1, p[0]);
        assert_eq!(p[4] + 1, p[3]);
        assert_eq!(p[3] - p[0], 3 * ROWS);
        assert!(sync::same(
            &board.targets(s).unwrap(),
            &extract(s, false).unwrap().1
        ));
    }
    #[test]
    fn breadboard_legacy_wiring_keeps_pin_spacing() {
        let mut s = empty();
        let c = catalog::create(&s, "LED", (0., 0.));
        s["components"] = json!([c]);
        let mut b = Assembly::from_sheet(&s, false).unwrap();
        b.pins[0] = sockets(2, 2, "");
        b.leads = vec![[3, 12 * ROWS + 3]];
        b.apply(&mut s).unwrap();
        s["breadboard"].as_object_mut().unwrap().remove("pins");
        let restored = Assembly::from_sheet(&s, true).unwrap();
        assert_eq!(restored.pins, b.pins);
        assert_eq!(restored.leads, b.leads);
        assert_eq!(
            Assembly::from_sheet(&s, false).unwrap().pins[0][1] % ROWS,
            4
        );
    }
    #[test]
    fn breadboard_step_survives_save_and_undo() {
        let mut a = example();
        let model = json!({"name":"local.stp","vertices":[[0.,0.,0.],[2.,0.,1.],[0.,2.,1.]],"faces":[[0,1,2]],"colors":[[220,30,80]],"rotation":[0.,0.,90.],"offset":[1.,2.,3.]});
        a.assign_step(1, Some(model.clone()));
        let v = a.bench.as_ref().unwrap().models[1].as_ref().unwrap()[0].p[1];
        assert!((v[0] - 1.).abs() < 1e-6 && (v[1] - 4.).abs() < 1e-6 && v[2] == 4.);
        let d = parse(&serde_json::to_vec(a.doc.as_ref()).unwrap()).unwrap();
        assert_eq!(parts(sheet(&d, 0))[1]["model_3d"], model);
        let _ = a.update(Msg::Undo);
        assert!(parts(a.sheet())[1]["model_3d"].is_null());
        assert!(a.bench.as_ref().unwrap().models[1].as_ref().unwrap().len() > 1);
    }
    #[test]
    fn breadboard_empty_sheet_placement_and_probe() {
        let mut a = App::new();
        a.load(empty(), "board.csin".into());
        event(&mut a, Open);
        let _ = a.update(Msg::Tool(Tool::Place("R")));
        event(&mut a, Hit(2));
        assert_eq!(kind(&parts(a.sheet())[0]), "R");
        event(&mut a, Power(0, 50));
        for h in [3, 0, 4 * ROWS + 3, 1] {
            event(&mut a, Hit(h))
        }
        let _ = a.update(Msg::Tool(Tool::Probe(probes::Quantity::Voltage)));
        event(&mut a, Hit(2));
        assert_eq!(parts(a.sheet())[0]["probes"], json!(["V1"]));
        let _ = a.update(msg(Close));
        let report = sim::run(a.sheet(), Analysis::Dc).unwrap();
        assert!((report.rows[0][0].volts[0] - 5.).abs() < 1e-7);
        a.accept(Ok(Arc::new(report)));
        let shared = a.report.clone().unwrap();
        event(&mut a, Open);
        assert!(Arc::ptr_eq(&shared, a.report.as_ref().unwrap()));
        let _ = a.update(Msg::Tool(Tool::Probe(probes::Quantity::Current)));
        event(&mut a, Hit(2));
        assert_eq!(parts(a.sheet())[0]["probes"], json!(["V1", "I1"]));
        event(&mut a, Power(0, 0));
        assert_eq!(extract(a.sheet(), false).unwrap().1[0][1], -1);
        event(&mut a, Power(0, 50));
    }
}
