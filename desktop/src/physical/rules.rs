// SPDX-License-Identifier: MIT
//! A net may tighten the board minimum, never relax it.
use super::*;
use crate::{
    number_input::{Step, input},
    ui::field_style,
};
use iced::{
    Alignment::Center,
    widget::{checkbox, column, container, horizontal_space, pick_list, row, text},
};
use pcb_properties::dialog_button;

pub(super) const LIMITS: [(&str, f64); 3] = [
    ("clearance_mm", 0.2),
    ("min_track_width_mm", 0.2),
    ("min_drill_mm", 0.3),
];
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Select(String),
    Enable(bool),
    Field(usize, String),
    Apply,
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::Rules(a))
}

pub(super) struct Dialog {
    names: Vec<String>,
    net: String,
    enabled: bool,
    minimum: [f64; 3],
    fields: [String; 3],
    error: Option<String>,
}
impl Dialog {
    fn new(w: &Workspace) -> Result<Self, String> {
        let b = w.board();
        let mut nets = std::collections::BTreeSet::from_iter(w.board_nets().into_keys());
        if let Some(saved) = b["rules"]["nets"].as_object() {
            nets.extend(saved.keys().cloned())
        }
        for c in w.tracks_now().chain(w.vias_now()) {
            let key = string(c, "net");
            if !matches!(key, "" | "?") {
                nets.insert(key.into());
            }
        }
        let net = if nets.contains(&w.highlight) {
            w.highlight.clone()
        } else {
            nets.first()
                .ok_or("Define a net first · Primero define una red")?
                .clone()
        };
        let mut dialog = Self {
            names: nets.into_iter().collect(),
            net,
            enabled: false,
            minimum: LIMITS.map(|(key, default)| num(&b["rules"], key, default)),
            fields: Default::default(),
            error: None,
        };
        dialog.reload(b)?;
        Ok(dialog)
    }
    fn reload(&mut self, b: &Value) -> Result<(), String> {
        self.enabled = b["rules"]["nets"][&self.net].is_object();
        for (i, (key, default)) in LIMITS.into_iter().enumerate() {
            self.fields[i] = via::rule(b, &self.net, key, default)?.to_string();
        }
        Ok(())
    }
    fn patch(&self, b: &Value) -> Result<Value, String> {
        let mut rules = b["rules"].clone();
        if rules.is_null() {
            rules = json!({})
        }
        if !rules.is_object() {
            return Err("Invalid PCB rules".into());
        }
        if rules["nets"].is_null() {
            rules["nets"] = json!({})
        }
        let map = rules["nets"].as_object_mut().ok_or("Invalid net rules")?;
        if self.enabled {
            let mut value = map.get(&self.net).cloned().unwrap_or_else(|| json!({}));
            if !value.is_object() {
                return Err("Invalid net rules".into());
            }
            for (i, (key, _)) in LIMITS.into_iter().enumerate() {
                let min = self.minimum[i].max(0.0001);
                let v = self.fields[i]
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| (min..=10000.).contains(v))
                    .ok_or_else(|| format!("{key} · {min} – 10000 mm"))?;
                value[key] = json!(v);
            }
            map.insert(self.net.clone(), value);
        } else if map.remove(&self.net).is_none() {
            return Ok(b["rules"].clone());
        }
        Ok(rules)
    }
    pub(super) fn view<'a>(&'a self, base: Element<'a, Msg>, en: bool) -> Element<'a, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let mut fields = column![
            text(tr("Net rules", "Reglas por red")).size(17),
            row![
                text(tr("Net", "Red")).width(177).size(13),
                pick_list(self.names.as_slice(), Some(self.net.clone()), |n| event(
                    Action::Select(n)
                ))
                .text_size(13)
                .width(Fill)
            ]
            .align_y(Center),
            checkbox(
                tr("Use rules for this net", "Usar reglas para esta red"),
                self.enabled
            )
            .on_toggle(|b| event(Action::Enable(b)))
            .text_size(13)
            .size(16)
        ]
        .spacing(11);
        for (i, (label, es)) in [
            ("Copper clearance", "Separación de cobre"),
            ("Minimum track width", "Ancho mínimo de pista"),
            ("Minimum drill", "Taladro mínimo"),
        ]
        .into_iter()
        .enumerate()
        {
            let min = self.minimum[i];
            let row = row![text(tr(label, es)).size(13).width(177)].align_y(Center);
            let row = if self.enabled {
                row.push(
                    input(
                        "",
                        &self.fields[i],
                        Step::decimal(100, 4).bounded(min, 10000.),
                        move |s| event(Action::Field(i, s)),
                    )
                    .style(field_style),
                )
            } else {
                row.push(text(format!("{min}")).size(13).width(Fill))
            };
            fields = fields.push(row.push(text("  mm").size(13)));
        }
        if let Some(error) = &self.error {
            fields = fields.push(text(error).size(13).color(RED))
        }
        fields = fields.push(
            row![
                horizontal_space(),
                dialog_button(
                    tr("Cancel", "Cancelar"),
                    Some(Msg::Physical(Event::Esc)),
                    false
                ),
                container(dialog_button(
                    tr("OK", "Aceptar"),
                    Some(event(Action::Apply)),
                    true
                ))
                .id(container::Id::new("pcb-rules-apply"))
            ]
            .spacing(7),
        );
        pcb_properties::modal(base, fields.into(), 402, 400)
    }
}
impl Workspace {
    pub(super) fn rules_event(&mut self, a: Action) -> Result<(), String> {
        if matches!(a, Action::Open) {
            self.rules = Some(Dialog::new(self)?);
            self.dismiss_footprint_properties();
            return Ok(());
        }
        let Some(mut d) = self.rules.take() else {
            return Ok(());
        };
        d.error = None;
        match a {
            Action::Enable(b) => d.enabled = b,
            Action::Field(i, t) if i < 3 && d.enabled => d.fields[i] = t,
            Action::Select(s) if d.names.contains(&s) => {
                d.net = s;
                d.reload(self.board())?
            }
            Action::Apply => {
                let changed = d.patch(self.board()).and_then(|rules| {
                    if rules != self.board()["rules"] {
                        self.commit_board_settings(json!({"pcb_rules":rules}))?
                    }
                    Ok(())
                });
                if changed.is_ok() {
                    return Ok(());
                }
                d.error = changed.err();
            }
            _ => (),
        }
        self.rules = Some(d);
        Ok(())
    }
}
#[test]
fn rules_limit_dimensions_and_survive_other_settings_and_history() {
    let data = json!({"board":{"outline":[0.,0.,50.,40.],"footprints":[],"tracks":[{"layer":"F.Cu","width_mm":0.25,"points":[[5.,10.],[10.,10.]],"net":"A"}],"vias":[{"x_mm":14.,"y_mm":20.,"net":"A","layers":["F.Cu","B.Cu"],"technology":"mechanical","drill_mm":0.3,"diameter_mm":0.7}],"rules":{"min_track_width_mm":0.21}}});
    let mut w = Workspace::from_bytes(
        "rules.kpcb".into(),
        serde_json::to_vec(&data).unwrap(),
        false,
    )
    .unwrap();
    let original = w.bytes().unwrap();
    for a in [
        Action::Open,
        Action::Enable(true),
        Action::Field(1, "0.1".into()),
        Action::Apply,
    ] {
        w.handle(Event::Rules(a)).unwrap();
    }
    assert_eq!(w.bytes().unwrap(), original);
    assert!(w.rules.as_ref().unwrap().error.is_some());
    for a in [
        Action::Field(1, "0,35".into()),
        Action::Field(2, "0.4".into()),
        Action::Apply,
    ] {
        w.handle(Event::Rules(a)).unwrap();
    }
    let changed = w.bytes().unwrap();
    assert!(w.board_check().1);
    assert_eq!(
        via::rule(w.board(), "A", "min_track_width_mm", 0.2).unwrap(),
        0.35
    );
    w.event(Event::Undo);
    assert_eq!(w.bytes().unwrap(), original);
    w.event(Event::Redo);
    assert_eq!(w.bytes().unwrap(), changed);
    for a in [Action::Open, Action::Enable(false), Action::Apply] {
        w.handle(Event::Rules(a)).unwrap();
    }
    let report = drc::check(&w);
    assert_eq!(report.errors, 0, "{}", report.text);
    assert!(report.text.contains("dangling"));
    w.event(Event::Undo);
    assert_eq!(w.bytes().unwrap(), changed);
}
