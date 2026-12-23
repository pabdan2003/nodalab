// SPDX-License-Identifier: MIT
//! PCB stack and AN-905 calculator. Both use the same serialized physical layers as Qt.
use super::*;
use crate::{
    number_input::{Step, input},
    ui::field_style,
};
use iced::{
    Alignment::Center,
    widget::{
        Space, column, container, horizontal_space, pick_list, row, scrollable, text, text_input,
    },
};
use pcb_properties::dialog_button;
#[derive(Clone, Debug)]
pub enum Action {
    Flex(FlexAction),
    Edit,
    Estimate,
    Count(usize),
    Change(usize, usize, String),
    Apply,
    Trace(String),
    Plane(usize, String),
    Width(String),
    Gap(String),
    Calculate,
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::Stack(a))
}
pub(super) fn defaults(n: usize, old: &Value) -> Value {
    let mut rows = vec![];
    for i in 0..n {
        let layer = match i {
            0 => "F.Cu".to_owned(),
            _ if i + 1 == n => "B.Cu".to_owned(),
            _ => format!("In{i}.Cu"),
        };
        if i > 0 {
            rows.push(json!({"name":format!("Dielectric{i}"),"material":"FR-4","thickness":(1.6-n as f64*0.035)/(n-1) as f64,"relative_permittivity":null}))
        }
        rows.push(old.as_array().and_then(|a|a.iter().find(|s|name(s)==layer)).cloned().unwrap_or_else(||json!({"name":layer,"material":"Copper","thickness":0.035,"relative_permittivity":null})));
    }
    Value::Array(rows)
}
fn validate(v: &Value) -> Result<(), String> {
    nodalab_engine::validate_physical_pcb_stack(&serde_json::to_vec(v).map_err(|e| e.to_string())?)
        .map(|_| ())
        .ok_or_else(|| {
            "Check materials, thickness and εr · Revisa materiales, espesores y εr".into()
        })
}
fn copper(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .step_by(2)
        .map(|l| name(l).to_owned())
        .collect()
}
pub(super) fn apply(board: &mut Value, new: &Value) -> Result<(), String> {
    if list(board, "vias")
        .iter()
        .any(|v| v["technology"] == "laser")
    {
        let mut trial = board.clone();
        change(&mut trial, new)?;
        let layers = fabrication::layers(&trial)?;
        for v in list(&trial, "vias")
            .iter()
            .filter(|v| v["technology"] == "laser")
        {
            fabrication::via_geometry(&trial, &layers, v)?;
        }
        *board = trial;
        return Ok(());
    }
    change(board, new)
}
fn change(board: &mut Value, new: &Value) -> Result<(), String> {
    validate(new)?;
    let old = board
        .get("stackup")
        .cloned()
        .unwrap_or_else(|| defaults(2, &Value::Null));
    validate(&old)?;
    let previous = copper(&old);
    let cu = copper(new);
    if previous != cu {
        if list(board, "tracks")
            .iter()
            .chain(list(board, "zones"))
            .any(|t| !cu.iter().any(|s| t["layer"] == *s))
        {
            return Err("Move copper on removed layers first · Mueve las pistas y zonas de las capas que vas a quitar".into());
        }
        let mut vias = list(board, "vias").to_vec();
        for via in &mut vias {
            let span = list(via, "layers");
            let through = span.is_empty()
                || previous.len() == span.len()
                    && previous.iter().all(|s| span.iter().any(|v| *v == *s));
            let next = if through {
                &cu[..]
            } else {
                let at = |p: &Value| {
                    cu.iter()
                        .position(|s| p == s)
                        .ok_or("Via on removed layer · Vía en una capa eliminada")
                };
                let a = at(&span[0])?;
                let b = at(span.last().unwrap())?;
                if a == b {
                    return Err("Invalid via span · Tramo de vía inválido".into());
                }
                &cu[a.min(b)..=a.max(b)]
            };
            if via["copper_filled"] == true && next.len() != 2 {
                return Err(
                    "Microvia needs adjacent layers · La microvía requiere capas adyacentes".into(),
                );
            }
            via["layers"] = json!(next);
        }
        let display = list(board, "layers");
        let mut layers = vec![];
        for (i, layer) in cu.iter().enumerate() {
            let color = if layer.starts_with("In") {
                ["#bd9fec", "#63bfa7", "#e4ad68", "#8cb8d9"][(i - 1) % 4]
            } else {
                ""
            };
            layers.push(
                display
                    .iter()
                    .find(|l| name(l) == layer)
                    .cloned()
                    .unwrap_or_else(
                        || json!({"name":layer,"layer_type":"copper","enabled":true,"color":color}),
                    ),
            );
        }
        layers.extend(
            display
                .iter()
                .filter(|l| l["layer_type"] != "copper" && !name(l).ends_with(".Cu"))
                .cloned(),
        );
        board["layers"] = Value::Array(layers);
        if !vias.is_empty() {
            board["vias"] = Value::Array(vias);
        }
    }
    board["stackup"] = new.clone();
    Ok(())
}

pub(super) struct Dialog {
    flex: Option<flex::Draft>,
    flexible: bool,
    editing: bool,
    original: Value,
    layers: Value,
    fields: Vec<[String; 3]>,
    cu: Vec<String>,
    trace: usize,
    planes: [Option<usize>; 2],
    width: String,
    gap: String,
    error: Option<String>,
    result: Option<Value>,
}
fn parse(s: &str, min: f64) -> Result<f64, String> {
    s.trim()
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|x| (min..=100.).contains(x))
        .ok_or_else(|| format!("mm / εr · {min} – 100"))
}
impl Dialog {
    fn new(stack: Value, editing: bool, trace: &str, width: &str) -> Result<Self, String> {
        validate(&stack)?;
        let cu = copper(&stack);
        let trace = cu.iter().position(|s| s == trace).unwrap_or(0);
        let mut d = Self {
            flex: None,
            flexible: false,
            editing,
            original: stack.clone(),
            layers: stack,
            fields: vec![],
            cu,
            trace,
            planes: [None, None],
            width: width.into(),
            gap: "0".into(),
            error: None,
            result: None,
        };
        d.reset_fields();
        d.reset_planes();
        Ok(d)
    }
    fn reset_fields(&mut self) {
        self.fields = self
            .layers
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                [
                    string(l, "material").into(),
                    format!("{:.6}", num(l, "thickness", 0.)),
                    l["relative_permittivity"]
                        .as_f64()
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                ]
            })
            .collect();
    }
    fn stack(&self) -> Result<Value, String> {
        let mut stack = self.layers.clone();
        for (i, [mat, t, er]) in self.fields.iter().enumerate() {
            stack[i]["material"] = json!(mat.trim());
            if t != &format!("{:.6}", num(&stack[i], "thickness", 0.))
                || self.layers != self.original
            {
                stack[i]["thickness"] = json!(parse(t, 0.001)?);
            }
            if i % 2 == 1 {
                let er = if er.trim().is_empty() {
                    0.
                } else {
                    parse(er, 0.)?
                };
                stack[i]["relative_permittivity"] = if er == 0. { Value::Null } else { json!(er) }
            }
        }
        validate(&stack)?;
        Ok(stack)
    }
    fn choices(&self, k: usize) -> Vec<usize> {
        let i = self.trace;
        let n = self.cu.len();
        match (k, i) {
            (0, 0) => (1..n).collect(),
            (0, _) if i + 1 == n => (0..i).collect(),
            (0, _) => (0..i).rev().collect(),
            (1, _) if i > 0 => (i + 1..n).collect(),
            _ => vec![],
        }
    }
    fn reset_planes(&mut self) {
        self.planes = [
            Some(self.trace.checked_sub(1).unwrap_or(1)),
            self.choices(1).first().copied(),
        ];
    }
    fn calculate(&self) -> Result<Value, String> {
        let width = parse(&self.width, 0.001)?;
        let gap = parse(&self.gap, 0.)?;
        let planes = self.planes.into_iter().flatten().collect::<Vec<_>>();
        let req = json!({"stack":self.layers,"trace":self.trace,"planes":planes,"width":width,"spacing":(gap>0.).then_some(gap)});
        let text = engine::pcb_impedance(&serde_json::to_vec(&req).map_err(|e| e.to_string())?)
            .ok_or("Invalid geometry")?;
        let mut reply: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if let Some(error) = reply["Err"].as_str() {
            return Err(error.into());
        }
        Ok(reply["Ok"].take())
    }
    fn change(&mut self, a: Action) -> Result<(), String> {
        self.result = None;
        self.error = None;
        match a {
            Action::Count(n) if self.editing && (2..=16).contains(&n) => {
                self.layers = if n == self.cu.len() {
                    self.original.clone()
                } else {
                    defaults(n, &self.original)
                };
                self.reset_fields();
            }
            Action::Change(i, k, t) if self.editing && i < self.fields.len() && k < 3 => {
                self.fields[i][k] = t
            }
            Action::Trace(s) => {
                self.trace = self.cu.iter().position(|l| l == &s).ok_or("Layer")?;
                self.reset_planes()
            }
            Action::Plane(k, s) if k < 2 => {
                self.planes[k] = Some(
                    self.choices(k)
                        .into_iter()
                        .find(|i| self.cu[*i] == s)
                        .ok_or("Plane")?,
                )
            }
            Action::Width(s) => self.width = s,
            Action::Gap(s) => self.gap = s,
            Action::Calculate if !self.editing => self.result = Some(self.calculate()?),
            _ => (),
        }
        Ok(())
    }
}
impl Workspace {
    pub(super) fn commit_board_settings(&mut self, json: Value) -> Result<(), String> {
        self.edits.push(Edit {
            json,
            shapes: vec![],
        });
        if let Err(e) = self.rebuild_board_snapshot() {
            self.edits.pop();
            return Err(e);
        }
        self.redo.clear();
        self.anchor = None;
        self.whole_selected = false;
        self.mode = Mode::Inspect;
        Ok(())
    }
    pub(super) fn stack_event(&mut self, a: Action) -> Result<(), String> {
        if matches!(a, Action::Edit | Action::Estimate) {
            let editing = matches!(a, Action::Edit);
            let flexible = editing && !self.board()["flex"].is_null();
            let stack = self
                .board()
                .get(if flexible { "before_flex" } else { "stackup" })
                .cloned()
                .unwrap_or_else(|| defaults(2, &Value::Null));
            self.stack = Some(Dialog::new(
                stack,
                matches!(a, Action::Edit),
                &self.track_layer,
                &self.track_width,
            )?);
            if flexible {
                let draft = flex::Draft::new(self.board());
                let d = self.stack.as_mut().unwrap();
                d.flex = Some(draft);
                d.flexible = true;
            }
            self.dismiss_footprint_properties();
            return Ok(());
        }
        let Some(mut d) = self.stack.take() else {
            return Ok(());
        };
        if d.editing && matches!(a, Action::Flex(FlexAction::Open | FlexAction::Rigid)) {
            d.flexible = matches!(a, Action::Flex(FlexAction::Open));
            d.flex.get_or_insert_with(|| flex::Draft::new(self.board()));
        } else if let Some(f) = d.flex.as_mut().filter(|_| d.flexible) {
            if let Action::Flex(a) = a {
                match f.update(a, self) {
                    Ok(true) => return Ok(()),
                    Err(e) => f.error = Some(e),
                    _ => (),
                }
            }
        } else if matches!(a, Action::Apply) && d.editing {
            let applied = d.stack().and_then(|stack| {
                if !self.board()["flex"].is_null() {
                    return self.commit_board_settings(json!({"physical_stack":stack,"flex":null}));
                }
                if d.original == stack {
                    return Ok(());
                }
                self.commit_board_settings(json!({"physical_stack":stack}))
            });
            if applied.is_ok() {
                return Ok(());
            }
            d.error = applied.err();
        } else if let Err(e) = d.change(a) {
            d.error = Some(e)
        }
        self.stack = Some(d);
        Ok(())
    }
    pub(super) fn wrap_stack<'a>(&'a self, base: Element<'a, Msg>, en: bool) -> Element<'a, Msg> {
        let Some(d) = self.stack.as_ref() else {
            return base;
        };
        if let Some(f) = d.flex.as_ref().filter(|_| d.flexible) {
            return f.view(base, en);
        }
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let title = if d.editing {
            tr("Physical stackup", "Apilado físico")
        } else {
            tr("Trace impedance", "Impedancia de pista")
        };
        let mut header = row![text(title).size(17)].spacing(6).align_y(Center);
        if d.editing {
            header = header
                .push(horizontal_space())
                .push(dialog_button(
                    tr("Rigid", "Rígida"),
                    Some(event(Action::Flex(FlexAction::Rigid))),
                    true,
                ))
                .push(dialog_button(
                    "Flexible",
                    Some(event(Action::Flex(FlexAction::Open))),
                    false,
                ));
        }
        let mut col = column![header].spacing(10);
        if d.editing {
            col = col.push(
                row![
                    text(tr("Copper layers", "Capas de cobre")).size(13),
                    horizontal_space(),
                    pick_list(
                        (2..=16).collect::<Vec<_>>(),
                        Some(d.fields.len().div_ceil(2)),
                        |n| event(Action::Count(n))
                    )
                    .text_size(13)
                ]
                .align_y(Center),
            );
            col = col.push(
                row![
                    text(tr("Layer", "Capa")).width(105),
                    text("Material").width(Fill),
                    text(tr("Thickness (mm)", "Espesor (mm)")).width(130),
                    text("εr").width(85)
                ]
                .padding([0, 12])
                .spacing(7),
            );
            let mut entries = column![].spacing(6);
            for (i, [material, t, er]) in d.fields.iter().enumerate() {
                let mut r = row![
                    text(name(&d.layers[i])).size(13).width(105),
                    text_input("", material)
                        .on_input(move |s| event(Action::Change(i, 0, s)))
                        .size(13)
                        .width(Fill)
                        .style(field_style),
                    input(
                        "",
                        t,
                        Step::decimal(1000, 6).bounded(0.001, 100.),
                        move |s| event(Action::Change(i, 1, s))
                    )
                    .width(130)
                    .style(field_style)
                ]
                .align_y(Center)
                .spacing(7);
                if i % 2 == 0 {
                    r = r.push(Space::with_width(85))
                } else {
                    r = r.push(
                        input(
                            "—",
                            er,
                            Step::decimal(100, 3).bounded(0., 100.),
                            move |s| event(Action::Change(i, 2, s)),
                        )
                        .width(85)
                        .style(field_style),
                    )
                }
                entries = entries.push(r);
            }
            col = col.push(scrollable(entries.padding([0, 12])).height(290));
            col = col.push(
                text(tr(
                    "Leave εr blank if unknown.",
                    "Deja εr en blanco si se desconoce.",
                ))
                .size(12),
            );
        } else {
            let label = |s: &'static str| text(s).size(13).width(192);
            col = col.push(
                row![
                    label(tr("Trace layer", "Capa de pista")),
                    pick_list(d.cu.as_slice(), Some(d.cu[d.trace].clone()), |s| event(
                        Action::Trace(s)
                    ))
                    .width(Fill)
                    .text_size(13)
                ]
                .align_y(Center),
            );
            for k in 0..2 {
                let title = if k == 0 {
                    tr("Reference plane", "Plano de referencia")
                } else {
                    tr("Second reference plane", "Segundo plano de referencia")
                };
                let choices = d
                    .choices(k)
                    .into_iter()
                    .map(|i| d.cu[i].clone())
                    .collect::<Vec<_>>();
                let r = row![label(title)].align_y(Center);
                col = col.push(if let Some(i) = d.planes[k] {
                    r.push(
                        pick_list(choices, Some(d.cu[i].clone()), move |s| {
                            event(Action::Plane(k, s))
                        })
                        .width(Fill)
                        .text_size(13),
                    )
                } else {
                    r.push(text("—").size(13))
                });
            }
            col = col.push(
                row![
                    label(tr("Track width (mm)", "Ancho de pista (mm)")),
                    input(
                        "",
                        &d.width,
                        Step::decimal(100, 4).bounded(0.001, 100.),
                        |s| event(Action::Width(s))
                    )
                    .style(field_style)
                ]
                .align_y(Center),
            );
            col = col.push(
                row![
                    label(tr("Edge spacing (mm)", "Separación de bordes (mm)")),
                    input("0", &d.gap, Step::decimal(100, 4).bounded(0., 100.), |s| {
                        event(Action::Gap(s))
                    })
                    .style(field_style)
                ]
                .align_y(Center),
            );
            col = col.push(
                row![
                    text(tr("0 for single-ended", "0 para pista individual")).size(12),
                    horizontal_space(),
                    container(dialog_button(
                        tr("Calculate", "Calcular"),
                        Some(event(Action::Calculate)),
                        true
                    ))
                    .id(container::Id::new("pcb-impedance-calc"))
                ]
                .align_y(Center),
            );
            if let Some(r) = &d.result {
                let mut lines = format!(
                    "{}   {:.2} Ω",
                    tr("Single-ended", "Individual"),
                    r["single_ohms"].as_f64().unwrap()
                );
                if let Some(diff) = r["differential_ohms"].as_f64() {
                    lines += &format!("\n{}   {diff:.2} Ω", tr("Differential", "Diferencial"))
                }
                lines += &format!(
                    "\n{}   {:.4} mm   ·   εr  {}",
                    tr("Height", "Altura"),
                    r["height_mm"].as_f64().unwrap(),
                    r["relative_permittivity"]
                );
                col = col.push(text(lines).size(15));
                if r["spacing_outside_range"] == true || r["impedance_outside_range"] == true {
                    col = col.push(
                        text(tr(
                            "Outside documented range.",
                            "Fuera del intervalo documentado.",
                        ))
                        .size(13)
                        .color(RED),
                    )
                }
            }
            col = col.push(
                text(tr(
                    "AN-905 estimate with continuous reference planes and no solder mask.",
                    "Estimación AN-905 con planos continuos y sin máscara de soldadura.",
                ))
                .size(12),
            );
        }
        if let Some(e) = &d.error {
            let msg = if en {
                e.as_str()
            } else {
                match e.as_str() {
                    "Set the dielectric relative permittivity in the physical stackup." => {
                        "Indica la permitividad relativa del dieléctrico en Apilado físico."
                    }
                    "This approximation needs one dielectric permittivity between the selected reference planes." => {
                        "Los dieléctricos entre planos deben tener la misma permitividad."
                    }
                    "The selected stripline is asymmetric. Choose planes equidistant from the trace." => {
                        "Elige planos equidistantes de la pista."
                    }
                    "Microstrip width exceeds twice the dielectric height." => {
                        "El ancho supera dos veces la altura del dieléctrico."
                    }
                    "Stripline dimensions are outside the AN-905 geometry range." => {
                        "Geometría fuera del intervalo AN-905."
                    }
                    s => s,
                }
            };
            col = col.push(text(msg).size(13).color(RED));
        }
        let mut buttons = row![
            horizontal_space(),
            dialog_button(
                if d.editing {
                    tr("Cancel", "Cancelar")
                } else {
                    tr("Close", "Cerrar")
                },
                Some(Msg::Physical(Event::Esc)),
                false
            )
        ]
        .spacing(7);
        if d.editing {
            buttons = buttons.push(
                container(dialog_button(
                    tr("OK", "Aceptar"),
                    Some(event(Action::Apply)),
                    true,
                ))
                .id(container::Id::new("pcb-stack-apply")),
            )
        }
        col = col.push(buttons);
        pcb_properties::modal(base, col.into(), if d.editing { 570 } else { 420 }, 530)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn impedance_rejects_unset_er_and_uses_unsaved_stack() {
        let mut w = Workspace::new_pcb().unwrap();
        let before = w.bytes().unwrap();
        let go = |w: &mut Workspace, a| w.handle(Event::Stack(a)).unwrap();
        go(&mut w, Action::Estimate);
        go(&mut w, Action::Calculate);
        assert!(
            w.stack
                .as_ref()
                .unwrap()
                .error
                .as_ref()
                .unwrap()
                .contains("permittivity")
        );
        w.handle(Event::Esc).unwrap();
        go(&mut w, Action::Edit);
        go(&mut w, Action::Count(4));
        for i in [1, 3, 5] {
            go(&mut w, Action::Change(i, 2, "4,2".into()))
        }
        go(&mut w, Action::Apply);
        let after = w.bytes().unwrap();
        assert_ne!(after, before);
        crate::tests::fixture("stack33.kpcb", &after);
        go(&mut w, Action::Estimate);
        let mut results = vec![];
        for layer in ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"] {
            go(&mut w, Action::Trace(layer.into()));
            go(&mut w, Action::Width("0.18".into()));
            for gap in ["0", "0.25"] {
                go(&mut w, Action::Gap(gap.into()));
                assert!(w.stack.as_ref().unwrap().result.is_none());
                go(&mut w, Action::Calculate);
                let dialog = w.stack.as_ref().unwrap();
                let r = dialog
                    .result
                    .as_ref()
                    .unwrap_or_else(|| panic!("{:?}", dialog.error));
                assert!(r["single_ohms"].as_f64().unwrap() > 0.);
                assert_eq!(r["differential_ohms"].is_null(), gap == "0");
                results.push(json!({"trace":layer,"gap":gap,"planes":dialog.planes.into_iter().flatten().map(|i|&dialog.cu[i]).collect::<Vec<_>>(),"result":r}));
            }
        }
        crate::tests::fixture("impedance33.json", &serde_json::to_vec(&results).unwrap());
        w.event(Event::Esc);
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), before);
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), after);
    }
    #[test]
    fn stack_changes_preserve_copper_and_via_spans_or_fail_atomically() {
        let mut b = json!({"stackup":defaults(2,&Value::Null),"vias":[{"layers":["F.Cu","B.Cu"]}],"layers":[{"name":"F.SilkS","layer_type":"silk"}]});
        let four = defaults(4, &Value::Null);
        apply(&mut b, &four).unwrap();
        assert_eq!(
            b["vias"][0]["layers"],
            json!(["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"])
        );
        assert_eq!(b["layers"][4]["name"], "F.SilkS");
        let two = defaults(2, &Value::Null);
        for k in ["tracks", "zones"] {
            b[k] = json!([{"layer":"In1.Cu"}]);
            let before = b.clone();
            assert!(apply(&mut b, &two).is_err());
            assert_eq!(b, before);
            b[k] = json!([]);
        }
        b["vias"][0]["layers"] = json!(["In1.Cu", "B.Cu"]);
        let before = b.clone();
        assert!(apply(&mut b, &two).is_err());
        assert_eq!(b, before);
    }
}
