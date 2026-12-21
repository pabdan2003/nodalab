// SPDX-License-Identifier: MIT
//! Through mechanical vias on the physical copper stack. The selected net is explicit; this
//! tool never silently ends a partly routed track or guesses a blind span.
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::field_style;
use iced::widget::{column, container, pick_list, row, text};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Diameter,
    Drill,
    X,
    Y,
}
impl Field {
    fn index(self) -> usize {
        self as usize
    }
    fn parse(self, text: &str) -> Result<f64, String> {
        match self {
            Self::Diameter => dim(text, "Diámetro"),
            Self::Drill => dim(text, "Taladro"),
            Self::X => coordinate(text, "X"),
            Self::Y => coordinate(text, "Y"),
        }
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    Net(String),
    Edit(Field, String),
    Finish(Field),
}

struct InlineGroup {
    index: usize,
    field: Field,
    when: Instant,
}
#[derive(Default)]
pub(super) struct Tool {
    pub(super) shapes: Vec<Shape>,
    records: Vec<Value>,
    selected: Option<usize>,
    fields: [String; 4],
    errors: [Option<String>; 4],
    group: Option<InlineGroup>,
}
fn is_add(e: &Value) -> bool {
    e["technology"] == "mechanical" && e["drill_mm"].is_number()
}
pub(super) fn write_move(board: &mut Value, e: &Value) -> Result<(), String> {
    let idx = e["via_at"].as_u64().ok_or("Índice de la vía inválido")? as usize;
    let slot = board["vias"].get_mut(idx).ok_or("No se encontró la vía")?;
    *slot = e["via"].clone();
    Ok(())
}
fn mechanical(b: &Value, v: &Value) -> bool {
    matches!(v["technology"].as_str(), None | Some("mechanical"))
        && v["copper_filled"] != true
        && v["in_pad"] != true
        && fabrication::layers(b).is_ok_and(|names| {
            let span = list(v, "layers");
            if v.get("layers").is_none() {
                return names.len() == 2;
            }
            span.len() == names.len() && names.iter().all(|&name| span.iter().any(|l| l == name))
        })
}
fn dim(s: &str, label: &str) -> Result<f64, String> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or_else(|| format!("{label}: introduce una medida positiva en mm."))
}
fn coordinate(s: &str, axis: &str) -> Result<f64, String> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{axis}: introduce una coordenada válida en mm."))
}

fn through_stack(b: &Value) -> Result<(), String> {
    let names = fabrication::layers(b)?;
    let n = names.len();
    if list(b, "layers")
        .iter()
        .filter(|l| l["layer_type"] == "copper")
        .any(|l| !names.contains(&string(l, "name")))
        || list(b, "tracks")
            .iter()
            .chain(list(b, "zones"))
            .any(|t| !names.contains(&string(t, "layer")))
        || list(b, "vias").iter().any(|v| {
            if v.get("layers").is_none() {
                return n != 2;
            }
            let span = list(v, "layers");
            let ids: Vec<_> = names
                .iter()
                .enumerate()
                .filter(|(_, l)| span.iter().any(|p| p == **l))
                .map(|(i, _)| i)
                .collect();
            ids.len() != span.len() || ids.len() < 2 || ids.windows(2).any(|i| i[0] + 1 != i[1])
        })
    {
        return Err("El cobre no coincide con el apilado.".into());
    }
    nodalab_engine::physical_pcb_via_span(json!([n, 0, n - 1]).to_string().as_bytes())
        .ok_or("Tramo de vía inválido")?;
    Ok(())
}
pub(super) fn rule(b: &Value, net: &str, key: &str, fallback: f64) -> Result<f64, String> {
    let rules = &b["rules"];
    let read = |n: &Value, default: f64| -> Result<f64, String> {
        if n.is_null() {
            Ok(default)
        } else {
            n.as_f64()
                .filter(|n| n.is_finite() && *n > 0.)
                .ok_or_else(|| format!("Regla de PCB inválida: {key}"))
        }
    };
    Ok(read(&rules[key], fallback)?.max(read(&rules["nets"][net][key], 0.)?))
}

// Distance from the query point to the solid land (not its bounding box).
fn pad_distance(fp: &Value, pad: &Value, p: Pt) -> f64 {
    let center = pcb::place(fp, pcb::mm(pad));
    let (s, c) = num(fp, "angle", 0.).to_radians().sin_cos();
    let (dx, dy) = (p.0 - center.0, p.1 - center.1);
    let (x, y) = ((c * dx + s * dy).abs(), (-s * dx + c * dy).abs());
    let (a, b) = (
        num(pad, "width_mm", 2.) / 2.,
        num(pad, "height_mm", 2.) / 2.,
    );
    let k = pad.get("shape").and_then(Value::as_str).unwrap_or("circle");
    if a <= 0. || b <= 0. {
        return 0.;
    }
    if k == "circle" {
        if (a - b).abs() < 1e-12 {
            return (x.hypot(y) - a).max(0.);
        }
        if (x / a).hypot(y / b) <= 1. {
            return 0.;
        }
        // Find the nearest point on an axis-aligned ellipse using the
        // monotone Lagrange multiplier equation outside its perimeter.
        let (aa, bb) = (a * a, b * b);
        let (mut lo, mut hi) = (0., (a * x).hypot(b * y));
        for _ in 0..56 {
            let mid = (lo + hi) * 0.5;
            if (a * x / (aa + mid)).hypot(b * y / (bb + mid)) > 1. {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return (x * hi / (aa + hi)).hypot(y * hi / (bb + hi));
    }
    let r = match k {
        "oval" => a.min(b),
        "roundrect" | "rounded_rect" => a.min(b) * 0.5,
        _ => 0.,
    };
    (((x - a + r).max(0.)).hypot((y - b + r).max(0.)) - r).max(0.)
}

impl Tool {
    pub(super) fn from_board(b: &Value) -> Self {
        let records = list(b, "vias").to_vec();
        Self {
            shapes: records.iter().flat_map(pcb::via_shapes).collect(),
            records,
            ..Self::default()
        }
    }
}

impl Workspace {
    pub(super) fn vias_now(&self) -> impl Iterator<Item = &Value> {
        self.via.records.iter()
    }
    pub(super) fn refresh_vias(&mut self) {
        let mut records = list(self.board(), "vias").to_vec();
        for e in self.pcb_edits() {
            if let Some(i) = e.json["via_at"].as_u64() {
                if let Some(v) = records.get_mut(i as usize) {
                    *v = e.json["via"].clone();
                }
            } else if is_add(&e.json) {
                records.push(e.json.clone());
            }
        }
        self.via.shapes = records.iter().flat_map(pcb::via_shapes).collect();
        self.via.records = records;
        if matches!(self.mode, Mode::Inspect)
            && let Some(i) = self.via.selected
        {
            let inspector = self.inspector;
            let _ = self.select_through_via(Some(i));
            self.inspector = inspector;
        }
    }
    pub(super) fn through_via_center(&self, i: usize) -> Option<Pt> {
        self.via.records.get(i).map(pcb::mm)
    }
    fn via_visible(&self) -> bool {
        !self.hidden.contains("Pads")
            && !(self.hidden.contains("F.Cu") && self.hidden.contains("B.Cu"))
    }
    pub(super) fn hit_through_via(&self, p: Pt) -> Option<usize> {
        if self.mask || !self.via_visible() {
            return None;
        }
        self.via
            .records
            .iter()
            .enumerate()
            .rev()
            .find(|(_, v)| {
                mechanical(self.board(), v)
                    && distance(p, pcb::mm(v)) <= num(v, "diameter_mm", 0.7) / 2.
            })
            .map(|(i, _)| i)
    }
    pub(super) fn paint_via_selection(
        &self,
        f: &mut canvas::Frame,
        pos: impl Fn(Pt) -> iced::Point,
        scale: f64,
        accent: Color,
    ) {
        if self.mode != Mode::Inspect || !self.via_visible() {
            return;
        }
        let Some(v) = self.via.selected.and_then(|i| self.via.records.get(i)) else {
            return;
        };
        let at = pos(pcb::mm(v));
        let r = (num(v, "diameter_mm", 0.7) * scale / 2.).max(1.) as f32 + 2.;
        f.stroke(
            &canvas::Path::circle(at, r),
            canvas::Stroke::default().with_color(accent).with_width(1.5),
        );
    }
    pub(super) fn select_through_via(&mut self, i: Option<usize>) -> Result<(), String> {
        self.via.selected = None;
        self.via.group = None;
        let Some(i) = i else {
            return Ok(());
        };
        let Some(v) = self.via.records.get(i) else {
            return Ok(());
        };
        if !mechanical(self.board(), v) {
            return Ok(());
        }
        self.via.selected = Some(i);
        self.selection_3d = None;
        self.via.fields = [
            num(v, "diameter_mm", 0.7).to_string(),
            num(v, "drill_mm", 0.3).to_string(),
            num(v, "x_mm", 0.).to_string(),
            num(v, "y_mm", 0.).to_string(),
        ];
        self.via.errors = Default::default();
        self.inspector = Inspector::Board;
        Ok(())
    }
    fn defaults(&mut self, net: &str) -> Result<(), String> {
        let drill = rule(self.board(), net, "min_drill_mm", 0.3)?.max(0.3);
        self.via.fields[0] = (drill + 0.4).to_string();
        self.via.fields[1] = drill.to_string();
        self.via.errors = Default::default();
        Ok(())
    }
    fn dimensions(&self) -> Result<(f64, f64), String> {
        Ok((
            Field::Diameter.parse(&self.via.fields[0])?,
            Field::Drill.parse(&self.via.fields[1])?,
        ))
    }
    pub(super) fn snap_via(&self, (x, y): Pt) -> Pt {
        let q = self.step();
        ((x / q).round_ties_even() * q, (y / q).round_ties_even() * q)
    }
    pub(super) fn via_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Net(n) if matches!(self.mode, Mode::Via(_)) => {
                if !self.via_nets().contains(&n) {
                    return Err("Selecciona una red existente".into());
                }
                self.defaults(&n)?;
                self.mode = Mode::Via(n);
            }
            Action::Edit(field, value) => self.edit_via_field(field, value, false),
            Action::Finish(field) => {
                self.edit_via_field(field, self.via.fields[field.index()].clone(), true);
                self.via.group = None;
            }
            _ => (),
        }
        Ok(())
    }
    fn edit_via_field(&mut self, field: Field, value: String, finish: bool) {
        let slot = field.index();
        if let Mode::Via(net) = &self.mode {
            if slot >= 2 {
                return;
            }
            self.via.fields[slot] = value;
            self.via.errors = Default::default();
            self.via.errors[slot] = self
                .dimensions()
                .and_then(|(d, drill)| self.validate_via_size(net, d, drill))
                .err();
            if finish
                && self.via.errors[slot].is_none()
                && let Ok(value) = field.parse(&self.via.fields[slot])
            {
                self.via.fields[slot] = value.to_string();
            }
            return;
        }
        if self.mode != Mode::Inspect {
            return;
        }
        let Some(index) = self.via.selected else {
            return;
        };
        let Some(v) = self.via.records.get(index) else {
            return;
        };
        self.via.fields[slot] = value;
        // A decimal point at the end is usually an unfinished coordinate.
        // Enter can finalize it, but typing it alone doesn't move anything.
        if !finish && self.via.fields[slot].trim_end().ends_with('.') {
            self.via.errors[slot] = None;
            return;
        }
        let mut d = num(v, "diameter_mm", 0.7);
        let mut drill = num(v, "drill_mm", 0.3);
        let mut p = pcb::mm(v);
        let result = field.parse(&self.via.fields[slot]).and_then(|value| {
            match field {
                Field::Diameter => d = value,
                Field::Drill => drill = value,
                Field::X => p.0 = value,
                Field::Y => p.1 = value,
            }
            self.change_through_via(index, p, d, drill, Some(field))?;
            Ok(value)
        });
        match result {
            Ok(value) => {
                self.via.errors[slot] = None;
                if finish {
                    self.via.fields[slot] = value.to_string();
                }
            }
            Err(error) => self.via.errors[slot] = Some(error),
        }
    }
    pub(super) fn move_through_via(&mut self, i: usize, p: Pt) -> Result<(), String> {
        if self.mode != Mode::Inspect {
            return Ok(());
        }
        let v = self.via.records.get(i).ok_or("No se encontró la vía")?;
        self.change_through_via(
            i,
            self.snap_via(p),
            num(v, "diameter_mm", 0.7),
            num(v, "drill_mm", 0.3),
            None,
        )
    }
    fn change_through_via(
        &mut self,
        i: usize,
        p: Pt,
        d: f64,
        drill: f64,
        field: Option<Field>,
    ) -> Result<(), String> {
        let v = self.via.records.get(i).ok_or("No se encontró la vía")?;
        through_stack(self.board())?;
        if !mechanical(self.board(), v) {
            return Err("Solo se puede editar una vía mecánica pasante".into());
        }
        if pcb::mm(v) == p && num(v, "diameter_mm", 0.7) == d && num(v, "drill_mm", 0.3) == drill {
            return Ok(());
        }
        self.validate_via(string(v, "net"), p, d, drill, Some(i))?;
        let moved = pcb::mm(v) != p;
        let mut changed = v.clone();
        changed["x_mm"] = json!(p.0);
        changed["y_mm"] = json!(p.1);
        changed["diameter_mm"] = json!(d);
        changed["drill_mm"] = json!(drill);
        let now = Instant::now();
        let merge = field.is_some_and(|field| {
            self.via.group.as_ref().is_some_and(|g| {
                g.index == i
                    && g.field == field
                    && now.duration_since(g.when) < Duration::from_millis(850)
            })
        }) && self.edits.last().is_some_and(|last| {
            last.json["via_at"].as_u64() == Some(i as u64)
                && self.saved.get(self.edits.len() - 1) != Some(&last.json)
        });
        let [ring, hole] = pcb::via_shapes(&changed);
        let edit = Edit {
            json: json!({"via_at":i,"via":changed}),
            shapes: vec![],
        };
        self.redo.clear();
        if merge {
            *self
                .edits
                .last_mut()
                .expect("merge checked a previous edit") = edit;
        } else {
            self.edits.push(edit);
        }
        self.via.shapes[i * 2] = ring;
        self.via.shapes[i * 2 + 1] = hole;
        self.via.records[i] = changed;
        if let Some(field) = field {
            self.via.group = Some(InlineGroup {
                index: i,
                field,
                when: now,
            });
        } else {
            self.select_through_via(Some(i))?;
        }
        self.update_guides();
        self.status = if moved {
            "Vía movida. Las pistas no se movieron; revisa las conexiones."
        } else {
            "Dimensiones de la vía actualizadas."
        }
        .into();
        Ok(())
    }
    pub(super) fn via_nets(&self) -> Vec<String> {
        self.board_nets()
            .into_keys()
            .chain(
                self.tracks_now()
                    .chain(self.vias_now())
                    .map(|t| string(t, "net"))
                    .filter(|s| !matches!(*s, "" | "?"))
                    .map(str::to_owned),
            )
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub(super) fn begin_through_via(&mut self) -> Result<(), String> {
        if self.mode == Mode::Track && self.anchor.is_some() {
            return Err(
                "Termina o cancela la pista antes de colocar una vía independiente.".into(),
            );
        }
        through_stack(self.board())?;
        let nets = self.via_nets();
        let net = nets
            .iter()
            .find(|n| **n == self.highlight)
            .or(nets.first())
            .ok_or("Define una red antes de colocar una vía.")?;
        self.defaults(net)?;
        self.via.selected = None;
        self.mode = Mode::Via(net.clone());
        self.anchor = None;
        self.inspector = Inspector::Board;
        self.status.clear();
        Ok(())
    }

    pub(super) fn through_via_panel(&self, en: bool) -> Option<Element<'_, Msg>> {
        if self.mask {
            return None;
        }
        let placement = if let Mode::Via(net) = &self.mode {
            Some(net.clone())
        } else {
            None
        };
        let v = self.via.selected.and_then(|i| self.via.records.get(i));
        if placement.is_none()
            && (self.mode != Mode::Inspect || self.inspector != Inspector::Board || v.is_none())
        {
            return None;
        }
        let tr = |a, b| if en { a } else { b };
        let event = |a| Msg::Physical(Event::Via(a));
        let active_net = placement.as_deref().or_else(|| v.map(|v| string(v, "net")));
        let min = active_net.and_then(|net| rule(self.board(), net, "min_drill_mm", 0.3).ok());
        let valid_number = |field: Field| {
            self.via.fields[field.index()]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
        };
        let width = valid_number(Field::Diameter);
        let drill = valid_number(Field::Drill);
        let input = |field: Field, id: &'static str, label: &'static str| {
            let slot = field.index();
            let error = self.via.errors[slot].as_deref();
            let limits = match field {
                Field::Diameter => drill.map(|d| Step::FINE_MM.bounded(d.next_up(), f64::MAX)),
                Field::Drill => min
                    .zip(width)
                    .map(|(m, w)| Step::FINE_MM.bounded(m, w.next_down())),
                Field::X | Field::Y => Some(Step::MM.bounded(-1e9, 1e9)),
            };
            let mut block = column![
                text(label).size(12),
                container(
                    number_input(
                        "",
                        &self.via.fields[slot],
                        limits.unwrap_or(Step::MM),
                        move |s| event(Action::Edit(field, s))
                    )
                    .steps_enabled(error.is_none() && limits.is_some())
                    .on_submit(event(Action::Finish(field)))
                    .style(move |theme, state| {
                        let mut style = field_style(theme, state);
                        if error.is_some() {
                            style.border.color = RED;
                        }
                        style
                    })
                    .size(13)
                )
                .id(container::Id::new(id))
            ]
            .width(Fill)
            .spacing(2);
            if let Some(error) = error {
                block = block.push(text(error).size(11).color(RED));
            }
            block
        };
        let dimensions = row![
            input(
                Field::Diameter,
                "pcb-via-diameter",
                tr("Copper Ø (mm)", "Cobre Ø (mm)")
            ),
            input(
                Field::Drill,
                "pcb-via-drill",
                tr("Drill Ø (mm)", "Taladro Ø (mm)")
            )
        ]
        .spacing(8);
        let mut pane =
            column![text(tr("Through via · F.Cu ↔ B.Cu", "Vía pasante · F.Cu ↔ B.Cu")).size(13)]
                .spacing(6);
        if let Some(net) = placement {
            pane = pane
                .push(
                    pick_list(self.via_nets(), Some(net), move |n| event(Action::Net(n)))
                        .width(Fill),
                )
                .push(dimensions)
                .push(text(tr("Click board to place", "Clic en la placa")).size(12));
        } else if let Some(v) = v {
            pane = pane
                .push(text(string(v, "net")).size(12))
                .push(dimensions)
                .push(
                    row![
                        input(Field::X, "pcb-via-x", "X (mm)"),
                        input(Field::Y, "pcb-via-y", "Y (mm)"),
                    ]
                    .spacing(8),
                );
        }
        Some(pane.into())
    }

    pub(super) fn through_via_edit(&self, net: &str, p: Pt) -> Result<Edit, String> {
        let b = self.board();
        through_stack(b)?;
        if !self.via_nets().iter().any(|n| n == net) {
            return Err("Selecciona una red existente".into());
        }
        let (d, drill) = if matches!(self.mode, Mode::Via(_)) {
            self.dimensions()?
        } else {
            let drill = rule(b, net, "min_drill_mm", 0.3)?.max(0.3);
            (drill + 0.4, drill)
        };
        self.validate_via(net, p, d, drill, None)?;
        let json = json!({"x_mm":p.0,"y_mm":p.1,"net":net,"drill_mm":drill,"diameter_mm":d,"layers":fabrication::layers(b)?,"technology":"mechanical"});
        Ok(Edit {
            shapes: vec![],
            json,
        })
    }

    fn validate_via_size(&self, net: &str, d: f64, drill: f64) -> Result<(), String> {
        let b = self.board();
        let min = rule(b, net, "min_drill_mm", 0.3)?;
        if !drill.is_finite() || drill < min || !d.is_finite() || d <= drill {
            return Err(format!(
                "El taladro debe ser de al menos {min} mm y menor que el diámetro de cobre."
            ));
        }
        Ok(())
    }
    fn validate_via(
        &self,
        net: &str,
        p: Pt,
        d: f64,
        drill: f64,
        skip: Option<usize>,
    ) -> Result<(), String> {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err("Coordenadas inválidas".into());
        }
        let b = self.board();
        self.validate_via_size(net, d, drill)?;
        let r = d / 2.;
        let gap = rule(b, net, "clearance_mm", 0.2)?;
        let clearance = |other: &str| -> Result<f64, String> {
            Ok(gap.max(rule(b, other, "clearance_mm", 0.2)?))
        };
        let [x, y, u, v] = pcb::outline(b)?;
        let edge = num(&b["rules"], "edge_clearance_mm", 0.25);
        if !edge.is_finite()
            || edge < 0.
            || p.0 - r < x + edge
            || p.0 + r > u - edge
            || p.1 - r < y + edge
            || p.1 + r > v - edge
        {
            return Err("Vía fuera de Edge.Cuts o demasiado cerca del borde.".into());
        }
        for z in list(b, "zones").iter().filter(|z| z["keepout"] == true) {
            let mut poly = points(z, "points")?;
            if poly.len() < 3 {
                return Err("Zona de exclusión inválida.".into());
            }
            poly.push(poly[0]);
            if Shape::new("", poly, Color::WHITE, 0., true).contains(p, r) {
                return Err("La vía intersecta una zona de exclusión.".into());
            }
        }
        for t in self.tracks_now().filter(|t| t["net"] != net) {
            let g = clearance(string(t, "net"))? + r + num(t, "width_mm", 0.25) / 2.;
            if points(t, "points")?
                .windows(2)
                .any(|w| distance(p, projection(p, [w[0], w[1]])) < g)
            {
                return Err("Separación insuficiente a una pista de otra red.".into());
            }
        }
        for (i, v) in self.vias_now().enumerate() {
            if skip == Some(i) {
                continue;
            }
            let center = pcb::mm(v);
            let g = clearance(string(v, "net"))?;
            if distance(p, center) < g + (num(v, "drill_mm", 0.3) + drill) / 2. {
                return Err("Taladros demasiado próximos.".into());
            }
            if v["net"] != net && distance(p, center) < g + r + num(v, "diameter_mm", 0.7) / 2. {
                return Err("Separación insuficiente a otra vía.".into());
            }
        }
        for (i, f) in self.live_footprints() {
            let (dx, dy) = self.footprint_delta(i, f);
            for pad in list(f, "pads") {
                let g = clearance(string(pad, "net"))?;
                let hd = num(pad, "drill_mm", 0.);
                if hd > 0.
                    && distance(p, self.place_footprint(i, f, pcb::mm(pad))) < g + (drill + hd) / 2.
                {
                    return Err("Taladros demasiado próximos.".into());
                }
                if pad["pad_type"] != "npth"
                    && pad["net"] != net
                    && pad_distance(f, pad, (p.0 - dx, p.1 - dy)) < g + r
                {
                    return Err("Separación insuficiente a un pad de otra red.".into());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn board() -> Value {
        json!({"format":"nodalab-pcb","version":"1.0","board":{"width_mm":40,"height_mm":30,"outline":[0,0,40,30],"footprints":[],"tracks":[
            {"net":"A","layer":"F.Cu","width_mm":0.3,"points":[[3,3],[15,3]]},
            {"net":"B","layer":"B.Cu","width_mm":0.3,"points":[[2,6],[15,6]]}],
            "rules":{"nets":{"A":{"min_drill_mm":0.4,"clearance_mm":0.3,"min_track_width_mm":0.25}}},
            "zones":[{"net":"?","layer":"F.Cu","keepout":true,"points":[[17,4],[20,4],[20,8],[17,8]]}],
            "vias":[],"marker":"untouched"}})
    }
    fn ws(doc: &Value) -> Workspace {
        Workspace::from_bytes("via.kpcb".into(), serde_json::to_vec(doc).unwrap(), false).unwrap()
    }
    #[test]
    fn through_via_roundtrip_net_rule_undo_and_pending_geometry() {
        let orig = board();
        let mut w = ws(&orig);
        assert_eq!(w.via_nets(), ["A", "B"]);
        w.handle(Event::BeginThroughVia).unwrap();
        assert_eq!(w.mode, Mode::Via("A".into()));
        w.handle(Event::Click((4.8, 3.2))).unwrap();
        let expected = json!({"x_mm":5.,"y_mm":3.,"net":"A","drill_mm":0.4,"diameter_mm":0.8,"layers":["F.Cu","B.Cu"],"technology":"mechanical"});
        assert_eq!(w.vias_now().next(), Some(&expected));
        assert_eq!(w.mode, Mode::Inspect);
        w.handle(Event::BeginThroughVia).unwrap();
        for p in [(5., 3.), (5., 6.), (0., 12.), (19., 5.), (17., 4.)] {
            assert!(w.handle(Event::Click(p)).is_err(), "{p:?}");
            assert_eq!(w.edits.len(), 1);
        }
        let bytes = w.bytes().unwrap();
        let stored: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(stored["board"]["vias"], json!([expected]));
        assert_eq!(stored["board"]["marker"], "untouched");
        let r = Workspace::from_bytes("via.kpcb".into(), bytes, false).unwrap();
        assert_eq!(r.vias_now().next(), Some(&expected));
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.vias_now().count(), 0);
        assert_eq!(
            serde_json::from_slice::<Value>(&w.bytes().unwrap()).unwrap(),
            orig
        );
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.vias_now().next(), Some(&expected));
        w.handle(Event::Esc).unwrap();
        assert_eq!(w.mode, Mode::Inspect);
    }
    #[test]
    fn through_via_rejects_bad_span_copper_free_board_active_route_and_unknown_net() {
        let mut w = ws(&board());
        assert!(w.through_via_edit("?", (5., 10.)).is_err());
        w.handle(Event::Mode(Mode::Track)).unwrap();
        w.anchor = Some((9., 9.));
        assert!(w.handle(Event::BeginThroughVia).is_err());
        assert_eq!(w.anchor, Some((9., 9.)));
        let mut data = board();
        data["board"]["layers"] = json!([{"name":"In1.Cu","layer_type":"copper"}]);
        assert!(ws(&data).handle(Event::BeginThroughVia).is_err());
        data["board"]["layers"] = json!([]);
        data["board"]["stackup"] = json!([]);
        assert!(ws(&data).handle(Event::BeginThroughVia).is_err());
        let mut data = board();
        data["board"]["tracks"] = json!([]);
        assert!(ws(&data).handle(Event::BeginThroughVia).is_err());
    }
    #[test]
    fn through_via_respects_rotated_back_pads_and_same_net_holes() {
        let mut data = board();
        data["board"]["footprints"] = json!([{"reference":"U1","side":"B.Cu","angle":90.,"x_mm":20.,"y_mm":19.,"pads":[
            {"number":1,"net":"B","x_mm":2.,"y_mm":0.,"width_mm":4.,"height_mm":1.,"shape":"rect","pad_type":"smd","drill_mm":0.},
            {"number":2,"net":"A","x_mm":-2.,"y_mm":0.,"width_mm":2.,"height_mm":2.,"shape":"circle","pad_type":"tht","drill_mm":1.}]}]);
        let w = ws(&data);
        assert!(w.through_via_edit("A", (20., 18.)).is_err());
        assert!(w.through_via_edit("A", (20., 21.5)).is_err());
        assert!(w.through_via_edit("A", (23., 17.)).is_ok());
    }

    #[test]
    fn through_via_size_position_and_unknown_data_survive_round_trip() {
        let mut b = board();
        b["board"]["vias"] = json!([{"x_mm":5.,"y_mm":3.,"net":"A","diameter_mm":0.8,"drill_mm":0.4,"layers":["F.Cu","B.Cu"],"technology":"mechanical","fixture_via_extra":"preserve"}]);
        let mut w = ws(&b);
        w.select_through_via(w.hit_through_via((5., 3.))).unwrap();
        w.handle(Event::Via(Action::Edit(Field::Diameter, "1.2".into())))
            .unwrap();
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 1.2);
        for invalid in ["0.3", "1.2", "", "nan", "0."] {
            w.handle(Event::Via(Action::Edit(Field::Drill, invalid.into())))
                .unwrap();
            assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.4);
        }
        w.handle(Event::Via(Action::Edit(Field::Drill, "0.5".into())))
            .unwrap();
        assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.5);
        assert!(w.handle(Event::MoveThroughVia(0, (7., 6.))).is_err());
        assert_eq!(w.through_via_center(0), Some((5., 3.)));
        w.handle(Event::MoveThroughVia(0, (9.40, 9.51))).unwrap();
        assert_eq!(w.through_via_center(0), Some((9., 10.)));
        assert_eq!(w.hit_through_via((9., 10.)), Some(0));
        assert_eq!(w.hit_through_via((5., 3.)), None);
        assert_eq!(w.shapes().filter(|s| s.layer == "Drill").count(), 1);
        w.handle(Event::Via(Action::Edit(Field::X, "9.25".into())))
            .unwrap();
        w.handle(Event::Via(Action::Edit(Field::Y, "10.25".into())))
            .unwrap();
        assert_eq!(w.through_via_center(0), Some((9.25, 10.25)));
        let updated = w.effective_board().unwrap()["vias"][0].clone();
        assert_eq!(updated["fixture_via_extra"], "preserve");
        assert_eq!(updated["drill_mm"], 0.5);
        assert_eq!(updated["diameter_mm"], 1.2);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moved.kpcb");
        atomic_write(&path, &w.bytes().unwrap()).unwrap();
        let r = Workspace::open(&path).unwrap();
        assert_eq!(r.vias_now().next(), Some(&updated));
        for _ in 0..5 {
            w.handle(Event::Undo).unwrap();
        }
        assert_eq!(w.vias_now().next(), Some(&b["board"]["vias"][0]));
        for _ in 0..5 {
            w.handle(Event::Redo).unwrap();
        }
        assert_eq!(w.vias_now().next(), Some(&updated));
    }

    #[test]
    fn through_via_inline_undo_groups_typing_and_keeps_saved_checkpoint() {
        let mut b = board();
        b["board"]["vias"] =
            json!([{"x_mm":5.,"y_mm":3.,"net":"A","diameter_mm":0.8,"drill_mm":0.4}]);
        let mut w = ws(&b);
        w.select_through_via(Some(0)).unwrap();
        let started = Instant::now();
        for v in ["0.95", "", "1", "1.", "1.2", "1.25"] {
            w.handle(Event::Via(Action::Edit(Field::Diameter, v.into())))
                .unwrap();
        }
        eprintln!(
            "6 inline diameter updates: {:?} (small fixture; not a UI latency claim)",
            started.elapsed()
        );
        assert_eq!(w.edits.len(), 1);
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 1.25);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 0.8);
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 1.25);
        w.handle(Event::Via(Action::Edit(Field::Diameter, "1.4".into())))
            .unwrap();
        w.saved = w.edits.iter().map(|e| e.json.clone()).collect();
        w.handle(Event::Via(Action::Edit(Field::Diameter, "1.45".into())))
            .unwrap();
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 1.4);
        assert!(!w.dirty());
        w.handle(Event::Via(Action::Edit(Field::Drill, "0.3".into())))
            .unwrap();
        assert!(
            w.via.errors[Field::Drill.index()]
                .as_deref()
                .is_some_and(|error| error.contains("0.4"))
        );
        assert!(!w.dirty());
        w.handle(Event::Via(Action::Edit(Field::X, "6.".into())))
            .unwrap();
        assert_eq!(w.through_via_center(0), Some((5., 3.)));
        w.handle(Event::Via(Action::Finish(Field::X))).unwrap();
        assert_eq!(w.through_via_center(0), Some((6., 3.)));
    }

    #[test]
    fn through_via_clearance_uses_current_footprint_not_open_time_geometry() {
        let mut b = board();
        b["board"]["footprints"] = json!([{"reference":"X1","side":"F.Cu","x_mm":21.,"y_mm":17.,"width_mm":2.,"height_mm":2.,
            "pads":[{"number":1,"net":"B","x_mm":0.,"y_mm":0.,"width_mm":2.,"height_mm":2.,"shape":"circle","pad_type":"tht","drill_mm":1.}]}]);
        let mut w = ws(&b);
        assert!(w.through_via_edit("A", (21., 17.)).is_err());
        assert!(w.through_via_edit("A", (25., 18.)).is_ok());
        w.handle(Event::Click((21., 17.))).unwrap();
        assert_eq!(w.selection_3d, Some(0));
        w.move_footprint(0, (25., 18.)).unwrap();
        assert!(w.through_via_edit("A", (21., 17.)).is_ok());
        assert!(w.through_via_edit("A", (25., 18.)).is_err());
        w.handle(Event::Undo).unwrap();
        assert!(w.through_via_edit("A", (21., 17.)).is_err());
    }

    // Explicit opt-in comparison with the old app. PyQt is never an application dependency.
    #[test]
    fn through_via_qt_reference_optional() {
        let Some(python) = std::env::var_os("NODALAB_QA_VIA_PYTHON") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source.kpcb");
        let out = dir.path().join("copy.kpcb");
        let orig = board();
        std::fs::write(&src, serde_json::to_vec(&orig).unwrap()).unwrap();
        let mut w = ws(&orig);
        w.handle(Event::BeginThroughVia).unwrap();
        let clicks = [
            (5., 3.),
            (5., 3.),
            (8., 6.),
            (0., 12.),
            (19., 5.),
            (17., 4.),
            (30.5, 15.),
        ];
        let rust = clicks.map(|p| {
            if w.mode == Mode::Inspect {
                w.handle(Event::BeginThroughVia).unwrap();
            }
            w.handle(Event::Click(p)).is_ok()
        });
        w.select_through_via(Some(0)).unwrap();
        w.handle(Event::Via(Action::Edit(Field::Diameter, "1.0".into())))
            .unwrap();
        w.handle(Event::Via(Action::Edit(Field::Drill, "0.5".into())))
            .unwrap();
        w.handle(Event::MoveThroughVia(0, (11., 13.))).unwrap();
        std::fs::write(&out, w.bytes().unwrap()).unwrap();
        let py = r#"import json,sys
from PyQt6.QtWidgets import QApplication
from PyQt6.QtCore import QPointF
from nodalab.pcb import PcbBoard
from nodalab.ui.pcb_editor import PcbEditorWidget
app=QApplication([])
def read(p):
    with open(p) as f: return PcbBoard.from_dict(json.load(f)["board"])
b=read(sys.argv[1]); editor=PcbEditorWidget(board=b)
result=[]
for p in json.loads(sys.argv[3]):
    if editor._pending_via is None: editor._pending_via=("A",("F.Cu","B.Cu"),"mechanical")
    result.append(editor._place_pending_via(QPointF(*p)))
assert result==json.loads(sys.argv[4]),(result,sys.argv[4])
assert editor.apply_properties(b.vias[0],{"diameter_mm":1.0,"drill_mm":0.5,"x_mm":11.0,"y_mm":13.0})
assert b.to_dict()["vias"]==read(sys.argv[2]).to_dict()["vias"],(b.to_dict()["vias"],read(sys.argv[2]).to_dict()["vias"])
print("Qt offscreen:",result,b.to_dict()["vias"])"#;
        let out = std::process::Command::new(python)
            .args(["-c", py])
            .arg(&src)
            .arg(&out)
            .arg(serde_json::to_string(&clicks).unwrap())
            .arg(serde_json::to_string(&rust).unwrap())
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("QT_LOGGING_RULES", "*.debug=false")
            .env("XDG_CONFIG_HOME", dir.path())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        println!("{}", String::from_utf8_lossy(&out.stdout));
    }
}
