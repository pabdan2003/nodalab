// SPDX-License-Identifier: MIT
//! An editable assembly derived from the sheet. The solver sees only physical
//! strips and jumpers, never the schematic wires underneath the assembly.
use super::*;
use iced::{
    Point, Rectangle, Renderer, mouse,
    widget::{canvas, column, container, row, scrollable, text},
};
use std::collections::{BTreeMap, HashSet};
use ui::{action, choice};
mod scene;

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
fn sockets(start: Hole, n: usize) -> Vec<Hole> {
    (0..n)
        .map(|i| start + i * ROWS * if n == 2 { 4 } else { 1 })
        .collect()
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Close,
    Cancel,
    Hit(Hole),
    Remove(Hole),
    Move(usize),
    Auto,
    Clear,
    Power(usize, u8),
    Solve,
    Camera(f32, f32, f32),
    Pan(f32, f32),
    Fit,
}
fn msg(a: Action) -> Msg {
    Msg::Breadboard(a)
}
#[derive(Default)]
struct Assembly {
    cols: usize,
    pins: Vec<Vec<Hole>>,
    supply: Option<usize>,
    rails: [u8; 2], // 0, 33 or 50 in tenths of a volt
    leads: Vec<Lead>,
    signature: Value,
}
impl Assembly {
    fn from_sheet(s: &Value, restore: bool) -> Result<Self, String> {
        let (_, nets) = extract(s, false)?;
        let cs = parts(s);
        let supply = cs.iter().enumerate().position(|(i, c)| {
            kind(c) == "V"
                && nets[i].first() == Some(&-1)
                && nets[i].get(1).is_some_and(|n| *n >= 0)
                && matches!(value(c), 3.3 | 5.0)
        });
        let mut b = Self {
            supply,
            rails: [supply.map_or(0, |i| (value(&cs[i]) * 10.).round() as u8), 0],
            ..Default::default()
        };
        let mut x = [0usize; 2];
        for (i, c) in cs.iter().enumerate() {
            let n = nets[i].len();
            if Some(i) == supply || kind(c) == "GND" || n == 0 {
                b.pins.push(vec![]);
                continue;
            }
            let side = usize::from(x[1] < x[0]);
            b.pins.push(sockets(x[side] * ROWS + [4, 9][side], n));
            x[side] += if n == 2 { 7 } else { n + 2 };
        }
        let width = x[0].max(x[1]);
        if width > 65 {
            return Err("Máximo 63 columnas por banco. Divide el circuito en hojas.".into());
        }
        b.cols = if width <= 32 { 30 } else { 63 };
        let margin = (b.cols + 2 - width) / 2;
        for p in b.pins.iter_mut().flatten() {
            *p += margin * ROWS
        }
        b.signature = json!([
            cs.iter().map(|c| (name(c), kind(c))).collect::<Vec<_>>(),
            nets,
            supply,
            b.cols
        ]);
        let saved = &s["breadboard"];
        if restore && saved["layout"] == b.signature {
            let mut used = HashSet::new();
            let error = || "Montaje de protoboard inválido".to_owned();
            let positions: Vec<Option<usize>> =
                serde_json::from_value(saved["starts"].clone()).map_err(|_| error())?;
            if positions.len() != cs.len() {
                return Err(error());
            }
            for (p, start) in b.pins.iter_mut().zip(positions) {
                if p.is_empty() && start.is_none() {
                    continue;
                }
                let h = start.ok_or_else(error)?;
                if p.is_empty() || h >= b.cols * ROWS || !(2..12).contains(&(h % ROWS)) {
                    return Err(error());
                }
                *p = sockets(h, p.len());
                if p.iter().any(|&v| v >= b.cols * ROWS || !used.insert(v)) {
                    return Err(error());
                }
            }
            b.rails = serde_json::from_value(saved["rails"].clone()).map_err(|_| error())?;
            b.leads = serde_json::from_value(saved["jumpers"].clone()).map_err(|_| error())?;
            if b.rails.iter().any(|v| !matches!(v, 0 | 33 | 50))
                || b.leads.iter().any(|&[a, z]| {
                    strip(a) == strip(z)
                        || [a, z]
                            .iter()
                            .any(|&v| v >= b.cols * ROWS || !used.insert(v))
                })
            {
                return Err(error());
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
                let rail = if n < 0 {
                    Some(NEG[usize::from(hs[0] % ROWS >= 7)])
                } else if supply.is_some_and(|i| nets[i][1] == n) {
                    Some(POS[0])
                } else {
                    None
                };
                if let Some(r) = rail {
                    hs.insert(0, hs[0] / ROWS * ROWS + r)
                }
                for pair in hs.windows(2) {
                    let mut lead = [0; 2];
                    for j in 0..2 {
                        let h = pair[j];
                        let v = (0..b.cols * ROWS)
                            .filter(|&k| strip(k) == strip(h) && !used.contains(&k))
                            .min_by_key(|&k| k.abs_diff(h))
                            .ok_or("Sin orificios disponibles")?;
                        used.insert(v);
                        lead[j] = v;
                    }
                    b.leads.push(lead)
                }
            }
        }
        Ok(b)
    }
    fn data(&self) -> Value {
        json!({"layout":self.signature,"starts":self.pins.iter().map(|p|p.first()).collect::<Vec<_>>(),"jumpers":self.leads,"rails":self.rails})
    }
    fn occupied(&self, h: Hole) -> bool {
        self.pins.iter().any(|p| p.contains(&h)) || self.leads.iter().any(|p| p.contains(&h))
    }
    fn roots(&self) -> Vec<usize> {
        let n = 3 + 2 * self.cols;
        let mut g = Groups((0..n).collect());
        for &[a, b] in &self.leads {
            g.union(strip(a), strip(b))
        }
        (0..n).map(|i| g.root(i)).collect()
    }
    fn solve(&self, s: &Value) -> Result<Solution, String> {
        let roots = self.roots();
        let root = |h| roots[strip(h)];
        let ground = root(NEG[0]);
        let mut ids = BTreeMap::from([(ground, -1isize)]);
        let mut id = |h| {
            let next = ids.len() as isize - 1;
            *ids.entry(root(h)).or_insert(next)
        };
        let mut components = vec![];
        let mut connections = vec![];
        let mut indices = vec![];
        for (i, p) in self.pins.iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            components.push(parts(s)[i].clone());
            connections.push(p.iter().map(|&h| id(h)).collect::<Vec<_>>());
            indices.push(i);
        }
        let mut sources = BTreeMap::new();
        for (i, &v) in self.rails.iter().enumerate() {
            if v == 0 {
                continue;
            }
            let n = id(POS[i]);
            if n < 0 {
                return Err("MB102 · Cortocircuito entre + y GND".into());
            }
            if let Some(prev) = sources.insert(n, v) {
                if prev != v {
                    return Err("MB102 · 3.3 V y 5 V unidos".into());
                }
                continue;
            }
            components.push(
                json!({"name":format!("MB102_{}",i),"type":"V","value":v as f64/10.,"unit":"V"}),
            );
            connections.push(vec![-1, n]);
        }
        if components.is_empty() {
            return Err("Sin componentes ni alimentación".into());
        }
        let netlist = json!({"components":components,"connections":connections});
        let r = sim::run(&netlist, Analysis::Dc)?;
        let row = r.rows.first().ok_or("Sin lecturas")?;
        let mut volts = vec![None; roots.len()];
        volts[ground] = Some(0.);
        let mut currents = vec![None; self.pins.len()];
        for (i, &index) in indices.iter().enumerate() {
            currents[index] = row[i].current;
            for (j, &h) in self.pins[index].iter().enumerate() {
                volts[root(h)] = row[i].pin_value(j, false)
            }
        }
        for (i, &v) in self.rails.iter().enumerate() {
            if v != 0 {
                volts[root(POS[i])] = Some(v as f64 / 10.)
            }
        }
        Ok(Solution {
            volts: roots.iter().map(|&r| volts[r]).collect(),
            currents,
        })
    }
}
struct Solution {
    volts: Vec<Option<f64>>,
    currents: Vec<Option<f64>>,
}
pub struct Bench {
    board: Assembly,
    start: Option<Hole>,
    moving: Option<usize>,
    notice: String,
    solution: Option<Solution>,
    camera: scene::Camera,
}
impl Bench {
    fn new(s: &Value) -> Result<Self, String> {
        let board = Assembly::from_sheet(s, true)?;
        let stale = !s["breadboard"].is_null() && board.signature != s["breadboard"]["layout"];
        Ok(Self {
            board,
            start: None,
            moving: None,
            notice: if stale {
                "Esquema modificado · montaje regenerado".into()
            } else {
                String::new()
            },
            solution: None,
            camera: Default::default(),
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
            Pan(x, y) => {
                self.camera.pan = self.camera.pan + iced::Vector::new(x, y);
                return Ok(false);
            }
            Fit => {
                self.camera = Default::default();
                return Ok(false);
            }
            Solve => {
                self.solution = Some(b.solve(s)?);
                return Ok(false);
            }
            Cancel => {
                self.start = None;
                self.moving = None;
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
                    let p = sockets(h, b.pins[i].len());
                    if !(2..12).contains(&(h % ROWS))
                        || p.iter().any(|&v| {
                            v >= b.cols * ROWS || b.occupied(v) && !b.pins[i].contains(&v)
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
                    if strip(first) == strip(h) {
                        return Err("Ya comparten contacto interno".into());
                    }
                    b.leads.push([first, h]);
                    self.start = None;
                } else {
                    self.start = Some(h);
                    return Ok(false);
                }
            }
            Power(i, v) => b.rails[i] = v,
            Clear => b.leads.clear(),
            Auto => *b = Assembly::from_sheet(s, false)?,
            _ => return Ok(false),
        }
        self.start = None;
        self.moving = None;
        if self.solution.take().is_some() {
            match b.solve(s) {
                Ok(sol) => self.solution = Some(sol),
                Err(e) => self.notice = e,
            }
        }
        Ok(true)
    }
}
impl App {
    pub fn bread_event(&mut self, a: Action) {
        use Action::*;
        if matches!(a, Close) {
            self.bench = None;
            return;
        }
        if matches!(a, Open) {
            if self.busy || self.live.is_some() {
                self.fail("Detén la simulación antes de montar la protoboard");
                return;
            }
            match Bench::new(self.sheet()) {
                Ok(b) => {
                    self.bench = Some(b);
                    self.menu = None
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        let Some(mut bench) = self.bench.take() else {
            return;
        };
        match bench.event(self.sheet(), a) {
            Ok(true) => {
                self.save_history();
                self.edit()["breadboard"] = bench.board.data();
            }
            Err(e) => bench.notice = e,
            _ => (),
        }
        self.bench = Some(bench);
    }
}
impl Bench {
    pub fn view<'a>(&'a self, app: &'a App) -> Element<'a, Msg> {
        use Action::*;
        use iced::Alignment::Center;
        let t = |en, es| app.tr(en, es);
        let b = &self.board;
        let cs = parts(app.sheet());
        let top = row![
            action(t("Schematic", "Esquema"), msg(Close)),
            text("Protoboard 3D").size(16),
            action(t("Rebuild", "Remontar"), msg(Auto)),
            action(t("Clear jumpers", "Quitar puentes"), msg(Clear)),
            action(t("Undo", "Deshacer"), Msg::Undo),
            action(t("Redo", "Rehacer"), Msg::Redo),
            action(t("Save", "Guardar"), Msg::Save),
            choice(
                t("Solve DC", "Simular CC"),
                msg(Solve),
                self.solution.is_some()
            )
        ]
        .spacing(6)
        .align_y(Center)
        .padding(6);
        let mut side = column![text("MB102").size(18)].spacing(8);
        if let Some(i) = b.supply {
            side = side.push(text(format!("A · {}", name(&cs[i]))).size(13))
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
                label(p[0]),
                label(*p.last().unwrap())
            );
            if matches!(kind(&cs[i]), "R" | "C" | "L" | "V") {
                info += &format!("\n{}", si(value(&cs[i]), string(&cs[i], "unit")));
            }
            if let Some(sol) = &self.solution {
                if let Some(v) = sol.volts[strip(p[0])] {
                    info += &format!("\nP1   {}", si(v, "V"))
                }
                if let Some(a) = sol.currents[i] {
                    info += &format!("    {}", si(a, "A"))
                }
            }
            side = side.push(choice(info, msg(Move(i)), self.moving == Some(i)).width(Fill))
        }
        let status = if !self.notice.is_empty() {
            self.notice.clone()
        } else if let Some(h) = self.start {
            format!("{} ...   Esc", label(h))
        } else if let Some(i) = self.moving {
            format!("{} · pin 1   Esc", name(&cs[i]))
        } else if self.solution.is_some() {
            t(
                "DC · Hover a hole for voltage",
                "CC · Pasa sobre un orificio para leer voltaje",
            )
            .into()
        } else {
            t(
                "Wheel to zoom · Drag background to pan or right-drag to rotate",
                "Zoom con rueda · Arrastra el fondo para mover o usa clic derecho para girar",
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
        let drawing = canvas(scene::Scene(self, cs)).width(Fill).height(Fill);
        column![
            top,
            row![
                column![drawing, bar].width(Fill),
                container(scrollable(side).height(Fill))
                    .padding(12)
                    .width(216)
            ]
            .height(Fill)
        ]
        .into()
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
    let _ = a.update(msg(Action::Solve));
    a
}
#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    #[test]
    fn breadboard_mb102_and_jumper_network() {
        let mut a = example();
        let s = a.sheet().clone();
        let mut b = a.bench.take().unwrap();
        assert_eq!(b.board.rails, [50, 0]);
        let current = |b: &Bench| b.board.solve(&s).unwrap().currents[1].unwrap().abs();
        let actual = sim::run(&s, Analysis::Dc).unwrap().rows[0][1]
            .current
            .unwrap()
            .abs();
        assert!(actual > 0.001 && (current(&b) - actual).abs() < 1e-9);
        b.event(&s, Power(0, 33)).unwrap();
        assert!(current(&b) < actual - 0.001);
        b.event(&s, Clear).unwrap();
        let r = b.board.pins[1].clone();
        for h in [r[0] + 1, 13, r[1] + 1, 12] {
            b.event(&s, Hit(h)).unwrap();
        }
        b.event(&s, Power(1, 50)).unwrap();
        assert!((current(&b) - 0.005).abs() < 1e-9);
        b.event(&s, Power(1, 33)).unwrap();
        assert!((current(&b) - 0.0033).abs() < 1e-9);
        b.event(&s, Hit(0)).unwrap();
        b.event(&s, Hit(1)).unwrap();
        assert!(b.board.solve(&s).err().unwrap().contains("Cortocircuito"));
        b.event(&s, Remove(0)).unwrap();
        b.event(&s, Hit(0)).unwrap();
        b.event(&s, Hit(27)).unwrap();
        b.event(&s, Power(1, 50)).unwrap();
        assert!(b.board.solve(&s).err().unwrap().contains("3.3"));
    }
    #[test]
    fn breadboard_persistence_and_history() {
        let mut a = example();
        let original = a.sheet().clone();
        for op in [Clear, Move(0), Hit(2), Hit(3), Hit(13), Power(1, 33)] {
            let _ = a.update(msg(op));
        }
        let data = a.sheet()["breadboard"].clone();
        assert_eq!(data["jumpers"], json!([[3, 13]]));
        let _ = a.update(Msg::Undo);
        assert!(a.bench.is_some());
        assert_eq!(a.sheet()["breadboard"]["rails"], json!([50, 0]));
        let _ = a.update(Msg::Redo);
        let _ = a.update(msg(Close));
        let doc = parse(&serde_json::to_vec(a.doc.as_ref()).unwrap()).unwrap();
        let s = sheet(&doc, 0);
        assert_eq!(Bench::new(s).unwrap().board.data(), data);
        assert_eq!(parts(s), parts(&original));
        assert_eq!(wires(s), wires(&original));
        let mut invalid = s.clone();
        invalid["breadboard"]["jumpers"] = json!([[2, 13]]);
        assert!(Bench::new(&invalid).is_err());
    }
}
