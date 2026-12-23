// SPDX-License-Identifier: MIT
//! Shared copper constraints for the router and the on-demand design check.
use super::*;
use electrical::Object;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Pad,
    Via(usize),
    Track(usize),
    Fill,
}

#[derive(Clone)]
pub(super) struct Item {
    pub obj: Object,
    pub kind: Kind,
    pub gap: f64,
    stage: Option<[usize; 2]>,
}

pub(super) fn layer(names: &[&str], name: &str) -> Result<usize, String> {
    names
        .iter()
        .position(|&n| n == name)
        .ok_or_else(|| format!("Capa fuera del apilado · {name}"))
}
fn center(s: &Shape) -> Pt {
    (
        (s.bounds[0] + s.bounds[2]) / 2.,
        (s.bounds[1] + s.bounds[3]) / 2.,
    )
}
pub(super) fn touch(a: &Shape, b: &Shape, d: f64) -> bool {
    tracks::touches(a, b, d) || tracks::touches(b, a, d)
}
impl Item {
    pub fn new(
        b: &Value,
        names: &[&str],
        obj: Object,
        kind: Kind,
        raw: &Value,
    ) -> Result<Self, String> {
        let mut gap = via::rule(b, &obj.shape.net, "clearance_mm", 0.2)?;
        if kind == Kind::Pad && !b["flex"].is_null() {
            gap = gap.max(
                flex::minimum(&b["flex"], "opening_mm")
                    + flex::minimum(&b["flex"], "opening_gap_mm"),
            );
        }
        let stage = if raw["technology"] == "laser"
            && raw["copper_filled"] == true
            && obj.span.count_ones() == 2
        {
            let start = layer(names, string(raw, "laser_entry"))?;
            let rest = obj.span & !(1 << start);
            (rest.count_ones() == 1).then_some([start, rest.trailing_zeros() as usize])
        } else {
            None
        };
        Ok(Self {
            obj,
            kind,
            gap,
            stage,
        })
    }
    pub fn track(b: &Value, names: &[&str], v: &Value, i: usize) -> Result<Self, String> {
        let shape = pcb::path(v, false)?;
        if shape.width < via::rule(b, &shape.net, "min_track_width_mm", 0.2)?
            || !shape.points.windows(2).any(|p| p[0] != p[1])
        {
            return Err("Geometría de pista inválida".into());
        }
        let span = 1 << layer(names, &shape.layer)?;
        Self::new(
            b,
            names,
            Object {
                shape,
                span,
                drill: 0.,
            },
            Kind::Track(i),
            v,
        )
    }
    pub fn via(b: &Value, names: &[&str], v: &Value, i: usize) -> Result<Self, String> {
        let (ids, _) = fabrication::via_geometry(b, names, v)?;
        let [shape, _] = pcb::via_shapes(v);
        let span = ids.iter().fold(0, |bits, id| bits | (1 << id));
        Self::new(
            b,
            names,
            Object {
                shape,
                span,
                drill: num(v, "drill_mm", 0.3),
            },
            Kind::Via(i),
            v,
        )
    }
    fn stacked(&self, other: &Self) -> bool {
        let (Some(a), Some(b)) = (self.stage, other.stage) else {
            return false;
        };
        let (s, q) = (&self.obj.shape, &other.obj.shape);
        s.net == q.net
            && !matches!(s.net.as_str(), "" | "?")
            && s.bounds
                .iter()
                .zip(q.bounds)
                .all(|(x, y)| (x - y).abs() < 1e-8)
            && engine::stacked_interface(json!([a, b]).to_string().as_bytes()).as_deref()
                == Some("true")
    }
    pub fn connected(&self, other: &Self) -> bool {
        let s = &self.obj.shape;
        self.obj.span & other.obj.span != 0
            && !matches!(s.net.as_str(), "" | "?")
            && s.net == other.obj.shape.net
            && touch(s, &other.obj.shape, 0.)
    }
    pub fn conflict(&self, other: &Self) -> Option<&'static str> {
        let (a, b) = (&self.obj, &other.obj);
        if a.span & b.span == 0 {
            return None;
        }
        let (s, q) = (&a.shape, &b.shape);
        let gap = (self.gap.max(other.gap) - 1e-8).max(0.);
        if a.drill > 0.
            && b.drill > 0.
            && distance(center(s), center(q)) < gap + (a.drill + b.drill) / 2.
            && !self.stacked(other)
        {
            return Some("drill-clearance");
        }
        if s.net == q.net && !matches!(s.net.as_str(), "" | "?") {
            return None;
        }
        if touch(s, q, gap) {
            return Some(if touch(s, q, 0.) {
                "short"
            } else {
                "clearance"
            });
        }
        None
    }
}
pub(super) struct Rules {
    bounds: [f64; 4],
    edge: f64,
    keepouts: Vec<(u16, Shape)>,
}
impl Rules {
    pub fn new(b: &Value, names: &[&str]) -> Result<Self, String> {
        let bounds = pcb::outline(b)?;
        let edge = num(&b["rules"], "edge_clearance_mm", 0.25);
        if edge < 0. {
            return Err("Edge.Cuts · margen inválido".into());
        }
        let mut keepouts = vec![];
        for z in list(b, "zones") {
            let bit = 1 << layer(names, string(z, "layer"))?;
            let mut line = points(z, "points")?;
            if line.len() < 3 {
                return Err("Polígono inválido".into());
            }
            if z["keepout"] == true {
                line.push(line[0]);
                keepouts.push((bit, Shape::new("", line, WHITE, 0., true)))
            }
        }
        Ok(Self {
            bounds,
            edge,
            keepouts,
        })
    }
    pub fn outside(&self, a: &Item) -> bool {
        let s = &a.obj.shape;
        let margin = self.edge + s.width / 2. - 1e-7;
        (0..2).any(|i| {
            s.bounds[i] < self.bounds[i] + margin || s.bounds[i + 2] > self.bounds[i + 2] - margin
        })
    }
    pub fn excluded(&self, a: &Item) -> bool {
        self.keepouts
            .iter()
            .any(|(bit, k)| a.obj.span & bit != 0 && touch(&a.obj.shape, k, 0.))
    }
    pub fn accepts(&self, a: &Item, placed: &[Item]) -> bool {
        !self.outside(a) && !self.excluded(a) && placed.iter().all(|p| a.conflict(p).is_none())
    }
}
pub(super) fn items(w: &Workspace, b: &Value, names: &[&str]) -> Result<Vec<Item>, String> {
    let objects = electrical::conductors(w, names)?;
    let tracks = objects
        .len()
        .checked_sub(list(b, "tracks").len())
        .ok_or("Inventario de pistas inconsistente")?;
    let pads = tracks
        .checked_sub(list(b, "vias").len())
        .ok_or("Inventario de vías inconsistente")?;
    objects
        .into_iter()
        .enumerate()
        .map(|(i, o)| {
            let (kind, raw) = if i < pads {
                (Kind::Pad, &Value::Null)
            } else if i < tracks {
                (Kind::Via(i - pads), &b["vias"][i - pads])
            } else {
                (Kind::Track(i - tracks), &Value::Null)
            };
            Item::new(b, names, o, kind, raw)
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Report {
    pub errors: usize,
    pub warnings: usize,
    pub text: String,
}
impl Report {
    fn add(&mut self, error: bool, message: String) {
        if error {
            self.errors += 1
        } else {
            self.warnings += 1
        }
        if self.errors + self.warnings <= 2000 {
            self.text += if error { "\nERROR · " } else { "\nAVISO · " };
            self.text += &message;
        }
    }
    fn scan(&mut self, w: &Workspace) -> Result<(), String> {
        let b = &w.effective_board()?;
        if !b["outline"].is_array() {
            self.add(true, "outline · Falta Edge.Cuts".into())
        }
        if let Err(e) = flex::check(b) {
            self.add(true, e)
        }
        let names = fabrication::layers(b)?;
        let rules = Rules::new(b, &names)?;
        for f in list(b, "footprints") {
            for p in list(f, "pads") {
                let d = num(p, "drill_mm", 0.);
                let size = num(p, "width_mm", 2.).min(num(p, "height_mm", 2.));
                if num(p, "number", 0.) <= 0.
                    || d < 0.
                    || if p["pad_type"] == "npth" {
                        d <= 0.
                    } else {
                        d >= size
                            || (p["pad_type"] == "smd" && d > 0.)
                            || ((p["pad_type"] == "tht" || d > 0.)
                                && d < via::rule(b, string(p, "net"), "min_drill_mm", 0.3)?)
                    }
                {
                    self.add(
                        true,
                        format!(
                            "geometry · {}.{} · pad / taladro",
                            string(f, "reference"),
                            p["number"]
                        ),
                    )
                }
            }
        }
        for (i, v) in list(b, "vias").iter().enumerate() {
            if let Err(e) = fabrication::via_geometry(b, &names, v) {
                self.add(true, format!("via-geometry · Via #{} · {e}", i + 1))
            }
        }
        for (i, t) in list(b, "tracks").iter().enumerate() {
            if let Err(e) = Item::track(b, &names, t, i) {
                self.add(
                    true,
                    format!("geometry · {} #{} · {e}", string(t, "layer"), i + 1),
                )
            }
        }
        let mut all = items(w, b, &names)?;
        match &w.pours {
            Err(e) => self.add(true, format!("zone · {e}")),
            Ok(shapes) => {
                for s in shapes {
                    let mut shape = s.clone();
                    shape.label = format!("Zona {} ({})", s.layer, s.net);
                    all.push(Item::new(
                        b,
                        &names,
                        Object {
                            span: 1 << layer(&names, &s.layer)?,
                            shape,
                            drill: 0.,
                        },
                        Kind::Fill,
                        &Value::Null,
                    )?)
                }
            }
        }
        // Sweep expanded x intervals. Keep the complete count even if the UI truncates details.
        let left = |a: &Item| a.obj.shape.bounds[0] - a.obj.shape.width / 2. - a.gap;
        all.sort_by(|a, b| left(a).total_cmp(&left(b)));
        let mut active = Vec::<usize>::new();
        let mut connected = vec![false; all.len()];
        let mut budget = 16_000_000usize;
        for (i, a) in all.iter().enumerate() {
            let s = &a.obj.shape;
            if rules.outside(a) {
                self.add(true, format!("edge · {} · Edge.Cuts", s.label))
            }
            if rules.excluded(a) {
                self.add(true, format!("keepout · {}", s.label))
            }
            active.retain(|&j| {
                let o = &all[j];
                o.obj.shape.bounds[2] + o.obj.shape.width / 2. + o.gap >= left(a)
            });
            for &j in &active {
                let o = &all[j];
                let q = &o.obj.shape;
                if a.obj.span & o.obj.span == 0
                    || (a.kind == Kind::Fill && o.kind == Kind::Fill && s.net == q.net)
                {
                    continue;
                }
                budget = budget
                    .checked_sub(1)
                    .ok_or("DRC incompleta · límite de pares")?;
                if let Some(code) = a.conflict(o) {
                    self.add(
                        true,
                        format!("{code} · {} ({}) / {} ({})", s.label, s.net, q.label, q.net),
                    )
                }
                if a.connected(o) {
                    connected[i] = true;
                    connected[j] = true
                }
            }
            active.push(i);
        }
        for (a, ok) in all.iter().zip(connected) {
            if !ok && matches!(a.kind, Kind::Track(_)) {
                self.add(
                    false,
                    format!("dangling · {} ({})", a.obj.shape.label, a.obj.shape.net),
                )
            }
        }
        for &[a, c] in w.airwires.as_ref().ok_or("Conectividad sin resolver")? {
            let net = names
                .iter()
                .find_map(|l| w.terminal_at(a, l).map(|(_, net)| net))
                .unwrap_or_default();
            self.add(
                false,
                format!(
                    "unrouted · {net} · ({:.3}, {:.3}) → ({:.3}, {:.3}) mm",
                    a.0, a.1, c.0, c.1
                ),
            )
        }
        Ok(())
    }
}
pub(super) fn check(w: &Workspace) -> Report {
    let mut r = Report::default();
    if let Err(e) = r.scan(w) {
        r.add(true, format!("DRC incompleta · {e}"))
    }
    if r.errors + r.warnings > 2000 {
        r.text += "\nSe muestran los primeros 2000 hallazgos."
    }
    r.text = format!(
        "DRC · {} errores · {} avisos{}",
        r.errors, r.warnings, r.text
    );
    r
}
