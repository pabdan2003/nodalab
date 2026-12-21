// SPDX-License-Identifier: MIT
//! User silk: portable KPCB baseline coordinates, never screen-space labels.
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::{action, field_style, heading};
use canvas::path::lyon_path::{Event as PathEvent, iterator::PathIterator};
use iced::{
    Font, Point,
    widget::{canvas, column, combo_box, container, pick_list, row, scrollable, text, text_input},
};

#[derive(Debug, Clone)]
pub enum Action {
    Add,
    Select(usize),
    Field(usize, String),
    FontFamily(Option<String>),
    Layer(String),
    EditFinished,
    Delete,
    Drag(usize, Pt),
}
pub(super) struct Draft {
    index: Option<usize>,
    values: [String; 5],
    layer: String,
    font_family: Option<String>,
    families: combo_box::State<String>,
    invalid: [bool; 5],
    typing: Option<(usize, std::time::Instant)>,
}
pub(super) struct InkText {
    raw: Value,
    rings: Vec<Vec<Pt>>,
    pub(super) bounds: [f64; 4],
    local_bounds: [f64; 4],
    missing_font: bool,
    missing_glyphs: Vec<char>,
}
fn envelope(points: impl Iterator<Item = Pt>) -> [f64; 4] {
    points.fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[x, y, u, v], p| [x.min(p.0), y.min(p.1), u.max(p.0), v.max(p.1)],
    )
}
pub(super) const NORMSTROKE: &str = "NormStroke";

fn system_family(name: &str) -> Option<&'static str> {
    canvas::Text::installed_families()
        .iter()
        .find(|f| f.eq_ignore_ascii_case(name))
        .map(String::as_str)
}
pub(super) fn unavailable_family(raw: &Value) -> Option<&str> {
    raw["font_family"]
        .as_str()
        .filter(|family| *family != NORMSTROKE && system_family(family).is_none())
}
fn font_options(family: Option<&str>) -> combo_box::State<String> {
    let mut families = vec![NORMSTROKE.into()];
    if let Some(f) = family.filter(|f| *f != NORMSTROKE && system_family(f).is_none()) {
        families.push(f.to_owned());
    }
    families.extend(
        canvas::Text::installed_families()
            .iter()
            .filter(|f| !f.eq_ignore_ascii_case(NORMSTROKE))
            .cloned(),
    );
    combo_box::State::new(families)
}

/// Qt 2D uses Arial, 3D uses Menlo. Both use actual ink height at 100px,
/// glyph baseline (0,0), then back-side local-X mirror and board rotation.
/// Use the system faces via Iced; neither Qt nor font files are distributed.
pub(super) fn contours(raw: &Value, legacy_font: &'static str) -> Result<Vec<Vec<Pt>>, String> {
    let label = string(raw, "text");
    if label.trim().is_empty() {
        return Ok(vec![]);
    }
    if label.len() > 8192 {
        return Err("Texto de serigrafía demasiado largo".into());
    }
    let size = num(raw, "size_mm", 2.);
    if !(0.0..=10000.).contains(&size) {
        return Err("Altura de texto inválida".into());
    }
    let family = raw["font_family"].as_str();
    let custom = family.and_then(system_family);
    if family.is_some_and(|n| n == NORMSTROKE || custom.is_none()) {
        return normstroke::contours(raw);
    }
    let shape = canvas::Text {
        content: label.into(),
        font: if legacy_font == "monospace" {
            Font::MONOSPACE
        } else {
            Font::with_name(legacy_font)
        },
        size: 100.into(),
        position: Point::new(0., -100.),
        shaping: iced::widget::text::Shaping::Advanced,
        ..Default::default()
    };
    let mut rings = Vec::new();
    let mut count = 0;
    shape.draw_with_family(custom, |glyph, _| {
        if count > 300_000 {
            return;
        }
        let mut ring = Vec::new();
        for event in glyph.raw().iter().flattened(0.12) {
            match event {
                PathEvent::Begin { at } => {
                    ring.clear();
                    ring.push((at.x as f64, at.y as f64))
                }
                PathEvent::Line { to, .. } => {
                    ring.push((to.x as f64, to.y as f64));
                    count += 1;
                }
                PathEvent::End { .. } if ring.len() > 2 => rings.push(std::mem::take(&mut ring)),
                _ => (),
            }
            if count > 300_000 {
                break;
            }
        }
    });
    if count > 300_000 {
        return Err("Texto de serigrafía demasiado complejo".into());
    }
    let [_, y, _, v] = envelope(rings.iter().flatten().copied());
    if !v.is_finite() || v <= y {
        return Ok(vec![]);
    }
    let scale = size / (v - y);
    let (x, y) = pcb::mm(raw);
    let back = raw["layer"].as_str().unwrap_or("F.SilkS").starts_with("B.");
    let (s, c) = num(raw, "angle", 0.).to_radians().sin_cos();
    for p in rings.iter_mut().flatten() {
        let u = p.0 * scale * if back { -1. } else { 1. };
        let v = p.1 * scale;
        *p = (x + c * u - s * v, y + s * u + c * v);
    }
    Ok(rings)
}
fn layer(raw: &Value) -> &str {
    raw["layer"].as_str().unwrap_or("F.SilkS")
}
fn local(raw: &Value, p: Pt) -> Pt {
    let o = pcb::mm(raw);
    let (s, c) = num(raw, "angle", 0.).to_radians().sin_cos();
    let (dx, dy) = (p.0 - o.0, p.1 - o.1);
    (c * dx + s * dy, -s * dx + c * dy)
}
fn technical_glyph_notice(en: bool, missing: &[char]) -> String {
    let chars = missing
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    if en {
        format!("NormStroke lacks these characters: {chars}. Displayed as □.")
    } else {
        format!("NormStroke no tiene estos caracteres: {chars}. Se muestran como □.")
    }
}

impl InkText {
    pub(super) fn from(raw: Value) -> Result<Self, String> {
        let rings = contours(&raw, "Arial")?;
        let missing_font = unavailable_family(&raw).is_some();
        let missing_glyphs = if missing_font || raw["font_family"] == NORMSTROKE {
            normstroke::unsupported(&raw)
        } else {
            vec![]
        };
        Ok(Self {
            bounds: envelope(rings.iter().flatten().copied()),
            local_bounds: envelope(rings.iter().flatten().map(|&p| local(&raw, p))),
            missing_font,
            missing_glyphs,
            rings,
            raw,
        })
    }
}
fn apply_raw<T>(texts: &mut Vec<T>, index: usize, value: Option<T>) -> Result<(), String> {
    if index < texts.len() {
        if let Some(v) = value {
            texts[index] = v
        } else {
            texts.remove(index);
        }
    } else if index == texts.len()
        && let Some(v) = value
    {
        texts.push(v)
    } else {
        return Err("Índice de texto inválido".into());
    }
    Ok(())
}
pub(super) fn write_edit(b: &mut Value, j: &Value) -> Result<(), String> {
    if b["texts"].is_null() {
        b["texts"] = json!([])
    }
    let i = j["silk_at"].as_u64().ok_or("Invalid silk index")? as usize;
    apply_raw(
        b["texts"].as_array_mut().ok_or("Invalid PCB texts")?,
        i,
        (!j["silk"].is_null()).then(|| j["silk"].clone()),
    )
}
impl Workspace {
    pub(super) fn refresh_silk_texts(&mut self) -> Result<(), String> {
        let mut raws = list(self.board(), "texts").to_vec();
        for e in self.pcb_edits() {
            if let Some(i) = e.json["silk_at"].as_u64() {
                apply_raw(
                    &mut raws,
                    i as usize,
                    (!e.json["silk"].is_null()).then(|| e.json["silk"].clone()),
                )?;
            }
        }
        self.silk_texts = raws
            .into_iter()
            .map(InkText::from)
            .collect::<Result<_, _>>()?;
        Ok(())
    }
    pub(super) fn silk_font_notice(&self, en: bool) -> Option<String> {
        let mut missing = self
            .silk_texts
            .iter()
            .filter(|t| t.missing_font)
            .filter_map(|t| t.raw["font_family"].as_str());
        let Some(family) = missing.next() else {
            return self
                .silk_texts
                .iter()
                .find(|t| !t.missing_glyphs.is_empty())
                .map(|t| technical_glyph_notice(en, &t.missing_glyphs));
        };
        let family: String = family.chars().take(72).collect();
        let count = missing.count();
        let more = if count > 0 {
            format!(" (+{count})")
        } else {
            String::new()
        };
        Some(if en {
            format!(
                "Font unavailable: {family}{more}. Displaying NormStroke; saved choice unchanged."
            )
        } else {
            format!(
                "Fuente no instalada: {family}{more}. Se muestra NormStroke sin cambiar la fuente guardada."
            )
        })
    }
    pub(super) fn hit_text(&self, p: Pt) -> Option<usize> {
        self.silk_texts.iter().rposition(|t| {
            let [x, y, u, v] = t.local_bounds;
            let p = local(&t.raw, p);
            !self.hidden.contains(layer(&t.raw)) && p.0 >= x && p.1 >= y && p.0 <= u && p.1 <= v
        })
    }
    pub(super) fn paint_silk_texts(
        &self,
        f: &mut canvas::Frame,
        project: impl Fn(Pt) -> Point,
        colors: &BTreeMap<&str, Color>,
        accent: Color,
    ) {
        for (i, t) in self.silk_texts.iter().enumerate() {
            let l = layer(&t.raw);
            if self.hidden.contains(l) || t.rings.is_empty() {
                continue;
            }
            let path = canvas::Path::new(|p| {
                for ring in &t.rings {
                    p.move_to(project(ring[0]));
                    for &v in &ring[1..] {
                        p.line_to(project(v))
                    }
                    p.close();
                }
            });
            if self.text_draft.as_ref().is_some_and(|d| d.index == Some(i)) {
                f.stroke(
                    &path,
                    canvas::Stroke::default()
                        .with_color(accent)
                        .with_width(2.)
                        .with_line_join(canvas::LineJoin::Round),
                );
            }
            f.fill(&path, colors.get(l).copied().unwrap_or(WHITE));
        }
    }
    pub(super) fn text_drag_ghost(
        &self,
        i: usize,
        delta: Pt,
        f: &mut canvas::Frame,
        project: impl Fn(Pt) -> Point,
        accent: Color,
    ) {
        let Some(t) = self.silk_texts.get(i) else {
            return;
        };
        let at = pcb::mm(&t.raw);
        let dest = self.snap((at.0 + delta.0, at.1 + delta.1));
        let map = |p: Pt| project((p.0 + dest.0 - at.0, p.1 + dest.1 - at.1));
        let path = canvas::Path::new(|b| {
            for r in &t.rings {
                b.move_to(map(r[0]));
                for &p in &r[1..] {
                    b.line_to(map(p))
                }
                b.close();
            }
        });
        f.fill(&path, Color { a: 0.65, ..accent });
    }
    fn text_change(&mut self, i: usize, raw: Option<Value>) -> Result<(), String> {
        self.write_text_edit(i, raw, false)
    }
    fn write_text_edit(
        &mut self,
        i: usize,
        raw: Option<Value>,
        coalesce: bool,
    ) -> Result<(), String> {
        if raw.as_ref() == self.silk_texts.get(i).map(|t| &t.raw) {
            return Ok(());
        }
        let value = raw.as_ref().map(|v| InkText::from(v.clone())).transpose()?;
        apply_raw(&mut self.silk_texts, i, value)?;
        let data = json!({"silk_at":i,"silk":raw});
        let last = self.edits.len().checked_sub(1);
        if coalesce
            && let Some(last) = last
            && self.edits[last].json["silk_at"].as_u64() == Some(i as u64)
            && self.saved.get(last) != Some(&self.edits[last].json)
        {
            self.edits[last].json = data;
        } else {
            self.edits.push(Edit {
                json: data,
                shapes: vec![],
            });
        }
        self.redo.clear();
        Ok(())
    }
    const FIELD_KEYS: [&str; 5] = ["text", "x_mm", "y_mm", "size_mm", "angle"];

    pub fn has_selected_silk(&self) -> bool {
        self.mode == Mode::Inspect
            && self.inspector == Inspector::Board
            && self.text_draft.as_ref().and_then(|d| d.index).is_some()
    }
    pub fn placing_silk_text(&self) -> bool {
        self.mode == Mode::TextPlace
    }
    pub fn silk_input_id() -> iced::widget::text_input::Id {
        iced::widget::text_input::Id::new("pcb-silk-inline-text")
    }
    pub(super) fn place_silk_text(&mut self, p: Pt) -> Result<(), String> {
        if !p.0.is_finite() || !p.1.is_finite() || p.0.abs().max(p.1.abs()) > 1e9 {
            return Err("Coordenada inválida".into());
        }
        let (x, y) = self.snap_placement(p);
        let layer = if self.layer.ends_with("SilkS") {
            self.layer.as_str()
        } else {
            "F.SilkS"
        };
        let raw = json!({"x_mm":x,"y_mm":y,"layer":layer,"font_family":NORMSTROKE});
        self.open_silk_editor(None, &raw);
        self.status.clear();
        Ok(())
    }
    fn open_silk_editor(&mut self, index: Option<usize>, raw: &Value) {
        let family = raw["font_family"].as_str();
        self.text_draft = Some(Draft {
            index,
            font_family: family.map(str::to_owned),
            families: font_options(family),
            layer: layer(raw).into(),
            values: [
                string(raw, "text").into(),
                num(raw, "x_mm", 0.).to_string(),
                num(raw, "y_mm", 0.).to_string(),
                num(raw, "size_mm", 2.).to_string(),
                num(raw, "angle", 0.).to_string(),
            ],
            invalid: [false; 5],
            typing: None,
        });
        self.mode = Mode::Inspect;
        self.anchor = None;
        self.selection_3d = None;
        self.inspector = Inspector::Board;
    }
    fn silk_field(k: usize, s: &str) -> Option<Value> {
        if k == 0 {
            return (!s.trim().is_empty() && s.len() <= 8192).then(|| json!(s));
        }
        let v = s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() <= 1e9)?;
        if k == 3 && !(0.0 < v && v <= 10000.) {
            return None;
        }
        Some(json!(v))
    }
    fn stored_silk_font(raw: &mut Value, font: Option<&str>) {
        if let Some(font) = font {
            raw["font_family"] = json!(font);
        } else if let Some(o) = raw.as_object_mut() {
            o.remove("font_family");
        }
    }
    fn edit_silk_field(&mut self, k: usize, v: String) -> Result<(), String> {
        let Some(d) = &mut self.text_draft else {
            return Ok(());
        };
        if k >= d.values.len() {
            return Ok(());
        }
        d.values[k] = v;
        let Some(value) = Self::silk_field(k, &d.values[k]) else {
            d.invalid[k] = true;
            return Ok(());
        };
        d.invalid[k] = false;
        let now = std::time::Instant::now();
        let coalesce = d.typing.is_some_and(|(field, started)| {
            field == k && now.duration_since(started).as_millis() < 950
        });
        d.typing = Some((k, now));
        if let Some(i) = d.index {
            let mut raw = self.silk_texts[i].raw.clone();
            raw[Self::FIELD_KEYS[k]] = value;
            return self.write_text_edit(i, Some(raw), coalesce);
        }
        // Clicking marks the placement but does not create an empty record.
        let Some(values) = d
            .values
            .iter()
            .enumerate()
            .map(|(field, v)| Self::silk_field(field, v))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(());
        };
        let mut raw = json!({"layer":d.layer,"width_mm":0.15});
        for (key, value) in Self::FIELD_KEYS.into_iter().zip(values) {
            raw[key] = value;
        }
        Self::stored_silk_font(&mut raw, d.font_family.as_deref());
        let i = self.silk_texts.len();
        self.write_text_edit(i, Some(raw), false)?;
        self.text_draft.as_mut().unwrap().index = Some(i);
        Ok(())
    }
    pub(super) fn text_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Add => {
                self.select_through_via(None)?;
                self.selection_3d = None;
                self.text_draft = None;
                self.mode = Mode::TextPlace;
                self.anchor = None;
                self.inspector = Inspector::Board;
                self.status = "Haz clic en la placa para colocar el texto.".into();
            }
            Action::Select(i) => {
                let raw = self
                    .silk_texts
                    .get(i)
                    .ok_or("Unknown PCB text")?
                    .raw
                    .clone();
                self.open_silk_editor(Some(i), &raw);
            }
            Action::Field(k, v) => self.edit_silk_field(k, v)?,
            Action::EditFinished => {
                if let Some(d) = &mut self.text_draft {
                    d.typing = None;
                }
            }
            Action::FontFamily(selection) => {
                if let Some(d) = &mut self.text_draft {
                    d.font_family = match selection {
                        Some(f)
                            if f == NORMSTROKE || Some(f.as_str()) == d.font_family.as_deref() =>
                        {
                            Some(f)
                        }
                        Some(f) => Some(
                            system_family(&f)
                                .ok_or("Elige una fuente instalada")?
                                .into(),
                        ),
                        None => None,
                    };
                    d.typing = None;
                    if let Some(i) = d.index {
                        let mut raw = self.silk_texts[i].raw.clone();
                        Self::stored_silk_font(&mut raw, d.font_family.as_deref());
                        self.text_change(i, Some(raw))?;
                    }
                }
            }
            Action::Layer(l) => {
                if matches!(l.as_str(), "F.SilkS" | "B.SilkS")
                    && let Some(d) = &mut self.text_draft
                {
                    d.layer = l;
                    d.typing = None;
                    if let Some(i) = d.index {
                        let mut raw = self.silk_texts[i].raw.clone();
                        raw["layer"] = json!(d.layer);
                        self.text_change(i, Some(raw))?;
                    }
                }
            }
            Action::Drag(i, (dx, dy)) => {
                let mut raw = self
                    .silk_texts
                    .get(i)
                    .ok_or("Unknown PCB text")?
                    .raw
                    .clone();
                let p = pcb::mm(&raw);
                let p = self.snap((p.0 + dx, p.1 + dy));
                raw["x_mm"] = json!(p.0);
                raw["y_mm"] = json!(p.1);
                self.text_change(i, Some(raw))?;
                self.text_event(Action::Select(i))?;
            }
            Action::Delete => {
                if !self.has_selected_silk() {
                    return Ok(());
                }
                if let Some(i) = self.text_draft.as_ref().and_then(|d| d.index) {
                    self.text_change(i, None)?;
                }
                self.text_draft = None;
            }
        }
        Ok(())
    }
    pub(super) fn silk_panel(&self, en: bool) -> Element<'_, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let ev = |a| Msg::Physical(Event::Text(a));
        let mut c = column![heading(tr("SILKSCREEN", "SERIGRAFÍA"))].spacing(5);
        if let Some(d) = &self.text_draft {
            for (i, name) in [
                tr("Text", "Texto"),
                "X (mm)",
                "Y (mm)",
                tr("Height (mm)", "Altura (mm)"),
                tr("Angle (°)", "Ángulo (°)"),
            ]
            .into_iter()
            .enumerate()
            {
                let style = move |t: &Theme, state: iced::widget::text_input::Status| {
                    let mut st = field_style(t, state);
                    if d.invalid[i] {
                        st.border.color = RED;
                    }
                    st
                };
                let write = move |s| Msg::Physical(Event::Text(Action::Field(i, s)));
                let submit = ev(Action::EditFinished);
                let input: Element<'_, Msg> = if i == 0 {
                    text_input(name, &d.values[i])
                        .size(13)
                        .padding(4)
                        .style(style)
                        .id(Self::silk_input_id())
                        .on_input(write)
                        .on_submit(submit)
                        .into()
                } else {
                    let step = match i {
                        3 => Step::MM.bounded(f64::MIN_POSITIVE, 10_000.),
                        4 => Step::DEG.bounded(-1e9, 1e9),
                        _ => Step::MM.bounded(-1e9, 1e9),
                    };
                    number_input(name, &d.values[i], step, write)
                        .size(13)
                        .padding(4)
                        .style(style)
                        .steps_enabled(!d.invalid[i])
                        .id(iced::widget::text_input::Id::new(format!(
                            "pcb-silk-number-{i}"
                        )))
                        .on_submit(submit)
                        .into()
                };
                c = c.push(
                    row![
                        text(name).size(12).width(78),
                        container(input).id(container::Id::new(format!("pcb-silk-field-{i}")))
                    ]
                    .spacing(4),
                );
            }
            c = c.push(pick_list(
                ["F.SilkS", "B.SilkS"],
                Some(d.layer.as_str()),
                |s| Msg::Physical(Event::Text(Action::Layer(s.into()))),
            ));
            let family = combo_box(
                &d.families,
                tr("Original font (legacy)", "Fuente original (legado)"),
                d.font_family.as_ref(),
                |family| Msg::Physical(Event::Text(Action::FontFamily(Some(family)))),
            )
            .width(Fill)
            .size(13.)
            .padding(4)
            .input_style(field_style);
            c = c.push(
                row![
                    text(tr("Font", "Fuente")).size(12).width(78),
                    container(family).id(container::Id::new("pcb-silk-font-family")),
                ]
                .spacing(4),
            );
            if let Some(family) = d.font_family.as_deref()
                && (family == NORMSTROKE || system_family(family).is_none())
            {
                let missing = normstroke::unsupported(&json!({"text":d.values[0]}));
                if !missing.is_empty() {
                    c = c.push(
                        text(technical_glyph_notice(en, &missing))
                            .size(12)
                            .color(rgb(0xffc261)),
                    );
                }
            }
            if d.invalid.iter().any(|v| *v) {
                c = c.push(
                    text(tr(
                        "Invalid field; the last valid value was retained.",
                        "Campo inválido; se conservó el último valor válido.",
                    ))
                    .size(12)
                    .color(RED),
                );
            }
        } else if self.placing_silk_text() {
            c = c.push(
                text(tr(
                    "Click the PCB to place the text.",
                    "Haz clic en la placa para colocar el texto.",
                ))
                .size(12),
            );
        } else {
            c = c.push(
                container(action(
                    tr("Add silkscreen text", "Añadir texto de serigrafía"),
                    ev(Action::Add),
                ))
                .id(container::Id::new("pcb-silk-add")),
            );
            if !self.silk_texts.is_empty() {
                let mut labels = column![].spacing(2);
                for (i, t) in self.silk_texts.iter().enumerate() {
                    labels = labels.push(
                        iced::widget::button(
                            text(format!("{}  ·  {}", layer(&t.raw), string(&t.raw, "text")))
                                .size(12),
                        )
                        .padding(3)
                        .on_press(ev(Action::Select(i))),
                    )
                }
                c = c.push(scrollable(labels).height(70));
            }
        }
        c.into()
    }
}
// Qt oracle: PcbTextItem.mapToScene(_path).boundingRect(), Arial on macOS.
// Distinct origins and rotations exercise baseline and local (not world) mirroring.
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    fn pcb_silk_geometry_matches_qt_front_back_baselines() {
        let cases = [
            (
                "FRONT QA",
                "F.SilkS",
                12.75,
                23.5,
                33.,
                2.35,
                [12.95617, 21.83482, 26.12397, 31.90460],
            ),
            (
                "BACK QA",
                "B.SilkS",
                42.,
                29.25,
                -26.,
                2.8,
                [27.54910, 27.06740, 41.76495, 36.21027],
            ),
        ];
        for (label, layer, x, y, a, h, expected) in cases {
            let raw = json!({"text":label,"layer":layer,"x_mm":x,"y_mm":y,"angle":a,"size_mm":h});
            let rings = contours(&raw, "Arial").unwrap();
            let actual = envelope(rings.iter().flatten().copied());
            eprintln!("{label} mm: {actual:?} Qt: {expected:?}");
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 0.16, "{label}: {actual:?} vs {expected:?}");
            }
            assert!(
                rings.len() > label.split_whitespace().map(str::len).sum::<usize>(),
                "glyph counters/holes lost"
            );
        }
    }
    #[test]
    fn pcb_silk_font_defaults_missing_preserved_and_outlines_match_resolved_choice() {
        let legacy = json!({"text":"VCC: -12 V","x_mm":12.,"y_mm":10.,"size_mm":2.,"angle":30.,"layer":"B.SilkS"});
        let mut standard = legacy.clone();
        standard["font_family"] = json!(NORMSTROKE);
        let norm = contours(&standard, "Arial").unwrap();
        assert!(!norm.is_empty());
        let mut missing = legacy.clone();
        missing["font_family"] = json!("No Such PCB Font 527");
        assert_eq!(contours(&missing, "Arial").unwrap(), norm);
        assert_eq!(unavailable_family(&missing), Some("No Such PCB Font 527"));
        let mut installed = legacy.clone();
        installed["font_family"] = json!("Menlo");
        assert_eq!(
            contours(&installed, "Arial").unwrap(),
            contours(&legacy, "Menlo").unwrap()
        );
        assert_ne!(contours(&installed, "Arial").unwrap(), norm);
        assert_ne!(
            contours(&installed, "Arial").unwrap(),
            contours(&legacy, "Arial").unwrap()
        );
        let board = json!({"board":{"width_mm":30,"height_mm":30,"footprints":[],"texts":[legacy, missing]}});
        let mut w = Workspace::from_bytes(
            "font.kpcb".into(),
            serde_json::to_vec(&board).unwrap(),
            false,
        )
        .unwrap();
        for (i, label) in [(0, "Legacy modified"), (1, "Fallback modified")] {
            w.handle(Event::Text(Action::Select(i))).unwrap();
            w.handle(Event::Text(Action::Field(0, label.into())))
                .unwrap();
            w.handle(Event::Text(Action::EditFinished)).unwrap();
        }
        let data = w.effective_board().unwrap();
        assert!(data["texts"][0].get("font_family").is_none());
        assert_eq!(data["texts"][1]["font_family"], "No Such PCB Font 527");
        w.handle(Event::Text(Action::Select(0))).unwrap();
        w.handle(Event::Text(Action::FontFamily(Some(NORMSTROKE.into()))))
            .unwrap();
        w.handle(Event::Text(Action::EditFinished)).unwrap();
        assert_eq!(
            w.effective_board().unwrap()["texts"][0]["font_family"],
            NORMSTROKE
        );
        w.handle(Event::Undo).unwrap();
        assert!(
            w.effective_board().unwrap()["texts"][0]
                .get("font_family")
                .is_none()
        );
    }
    #[test]
    fn pcb_silk_real_qt_file_when_supplied() {
        let Some(path) = std::env::var_os("NODALAB_QT_SILK_FIXTURE") else {
            return;
        };
        let Some(oracle) = std::env::var_os("NODALAB_QT_SILK_ORACLE") else {
            panic!("Missing Qt geometry oracle")
        };
        let b = Workspace::open(Path::new(&path)).unwrap();
        let data: Value = serde_json::from_slice(&std::fs::read(oracle).unwrap()).unwrap();
        for (layer, qt) in data.as_object().unwrap() {
            let t = b
                .silk_texts
                .iter()
                .find(|s| s.raw["text"] == qt["text"] && s.raw["layer"] == layer.as_str())
                .unwrap();
            let expected: [f64; 4] =
                serde_json::from_value(qt["world_ink_bounds_mm"].clone()).unwrap();
            for (a, r) in t.bounds.into_iter().zip(expected) {
                assert!(
                    (a - r).abs() < 0.16,
                    "{layer}: {:?} vs {:?}",
                    t.bounds,
                    expected
                );
            }
        }
        assert_eq!(b.bytes().unwrap(), std::fs::read(path).unwrap());
    }
}
