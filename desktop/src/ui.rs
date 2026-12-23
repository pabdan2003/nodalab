pub(crate) mod shelf;
use super::*;
use crate::number_input::{Step, input as number_input};
use iced::{
    Alignment::Center,
    Border, Font, Point, Rectangle, Renderer, Size, mouse,
    widget::{
        Button, Column, Row, Space, button, canvas, column, container, horizontal_space,
        mouse_area, opaque, row, scrollable, slider, stack, text, text_input,
    },
};
use inspector::{Event as InspectorEdit, Field, Target};
const TOOLBAR: Color = rgb(0x161616);
const WORKSPACE_BAR_HEIGHT: f32 = 34.;
fn border(color: Color, r: f32) -> Border {
    Border {
        color,
        width: 1.,
        radius: r.into(),
    }
}
fn panel(bg: Color, edge: Color, r: f32) -> container::Style {
    container::Style::default()
        .background(bg)
        .border(border(edge, r))
}
pub(super) fn bold() -> Font {
    Font {
        weight: iced::font::Weight::Bold,
        ..Font::with_name("Helvetica Neue")
    }
}
pub(super) const TOOLBAR_HEIGHT: u16 = 35;

pub(super) fn theme_surface(theme: &Theme, key: &str) -> Color {
    let p = theme.extended_palette();
    match key {
        "toolbar" => p.secondary.base.color,
        "comp_body" => p.background.weak.color,
        "panel_brd" => p.background.strong.color,
        "text_dim" => p.secondary.weak.text,
        "comp_sel" => p.primary.base.color,
        "current" => p.success.base.color,
        "text" => theme.palette().text,
        _ => p.background.base.color,
    }
}
fn theme_label(theme: &Theme, key: &str) -> text::Style {
    text::Style {
        color: Some(theme_surface(theme, key)),
    }
}
pub(super) fn themed_control(
    theme: &Theme,
    status: button::Status,
    outlined: bool,
) -> button::Style {
    if physical::sidebar::is_nested_theme(theme) {
        return physical::sidebar::button_style(theme, status, outlined);
    }
    let palette = theme.extended_palette();
    let pair = match status {
        button::Status::Hovered => Some(palette.secondary.strong),
        button::Status::Pressed => Some(palette.background.strong),
        _ => None,
    };
    button::Style {
        background: pair.map(|p| p.color.into()),
        text_color: if status == button::Status::Disabled {
            theme_surface(theme, "text_dim")
        } else {
            pair.map_or(theme.palette().text, |p| p.text)
        },
        border: border(
            if outlined {
                theme.palette().primary
            } else {
                Color::TRANSPARENT
            },
            4.,
        ),
        ..Default::default()
    }
}
pub(super) fn control(status: button::Status, outlined: bool) -> button::Style {
    let bg = match status {
        button::Status::Hovered => rgb(0x343434),
        button::Status::Pressed => rgb(0x424242),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: if status == button::Status::Disabled {
            MUTED
        } else {
            WHITE
        },
        border: border(if outlined { WIRE } else { Color::TRANSPARENT }, 4.),
        ..Default::default()
    }
}
pub(super) fn meter_button(label: &'static str, msg: Msg, on: bool) -> Button<'static, Msg> {
    button(text(label).font(bold()).size(15).center().width(Fill))
        .on_press(msg)
        .style(move |_, status| {
            let mut style = control(status, on);
            if !on {
                style.border.color = EDGE;
            }
            if matches!(status, button::Status::Active) {
                style.background = Some(if on { rgb(0x343434) } else { TOOLBAR }.into());
            }
            style
        })
}
pub(super) fn action<'a>(title: impl Into<String>, msg: Msg) -> Button<'a, Msg> {
    button(text(title.into()).size(13))
        .padding([5, 8])
        .style(|t, s| themed_control(t, s, false))
        .on_press(msg)
}
pub(super) fn choice<'a>(title: impl Into<String>, msg: Msg, on: bool) -> Button<'a, Msg> {
    action(title, msg).style(move |t, s| themed_control(t, s, on))
}
pub(super) fn picker_option<'a>(
    label: &'a str,
    msg: Msg,
    selected: bool,
    height: f32,
) -> Button<'a, Msg> {
    let font = if cfg!(target_os = "macos") {
        Font::with_name("Menlo")
    } else {
        Font::MONOSPACE
    };
    button(
        text(label)
            .font(font)
            .size(13)
            .line_height(iced::widget::text::LineHeight::Absolute(iced::Pixels(
                dialogs::picker::TEXT_LINE,
            )))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([6, 8])
    .width(Fill)
    .height(height)
    .style(move |t, status| themed_control(t, status, selected))
    .on_press(msg)
}
pub(super) fn heading(title: &str) -> iced::widget::Text<'_> {
    text(title)
        .size(12)
        .font(bold())
        .style(|t| theme_label(t, "text"))
}
pub(super) fn field_style(t: &Theme, s: text_input::Status) -> text_input::Style {
    if physical::sidebar::is_nested_theme(t) {
        return physical::sidebar::field_style(t, s);
    }
    let dim = theme_surface(t, "text_dim");
    text_input::Style {
        background: theme_surface(t, "toolbar").into(),
        border: border(
            if s == text_input::Status::Focused {
                theme_surface(t, "comp_sel")
            } else {
                theme_surface(t, "panel_brd")
            },
            2.,
        ),
        icon: dim,
        placeholder: dim,
        value: theme_surface(t, "text"),
        selection: theme_surface(t, "comp_sel"),
    }
}
fn rail(t: &Theme, _: slider::Status) -> slider::Style {
    let edge = theme_surface(t, "panel_brd");
    slider::Style {
        rail: slider::Rail {
            backgrounds: (theme_surface(t, "comp_sel").into(), edge.into()),
            width: 4.,
            border: Border::default(),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Rectangle {
                width: 15,
                border_radius: 2.into(),
            },
            background: theme_surface(t, "comp_body").into(),
            border_width: 1.,
            border_color: edge,
        },
    }
}
fn vertical() -> scrollable::Direction {
    scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(6).scroller_width(6))
}
fn tiny<'a>(key: &'a str, msg: Msg) -> Button<'a, Msg> {
    action(key, msg).padding([2, 7])
}

pub(super) struct Icon(pub(super) &'static str);
impl canvas::Program<Msg> for Icon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        t: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, b.size());
        let fg = match self.0 {
            "play" => rgb(0x35c487),
            "stop" => rgb(0xf76e62),
            _ => theme_surface(t, "text"),
        };
        let poly = |points: &[(f32, f32)]| {
            canvas::Path::new(|p| {
                p.move_to(Point::new(points[0].0, points[0].1));
                for &(x, y) in &points[1..] {
                    p.line_to(Point::new(x, y));
                }
            })
        };
        let pen = canvas::Stroke::default().with_color(fg).with_width(1.6);
        match self.0 {
            "up" => f.fill(&poly(&[(4., 9.), (9., 3.), (14., 9.)]), fg),
            "down" => f.fill(&poly(&[(4., 3.), (9., 9.), (14., 3.)]), fg),
            "sin" | "square" | "triangle" => {
                let path = match self.0 {
                    "sin" => poly(
                        &(0..=16)
                            .map(|i| {
                                (
                                    i as f32 + 1.,
                                    8. - 4. * (std::f32::consts::TAU * i as f32 / 16.).sin(),
                                )
                            })
                            .collect::<Vec<_>>(),
                    ),
                    "square" => poly(&[
                        (1., 12.),
                        (1., 4.),
                        (9., 4.),
                        (9., 12.),
                        (17., 12.),
                        (17., 4.),
                    ]),
                    _ => poly(&[(1., 12.), (9., 4.), (17., 12.), (1., 12.)]),
                };
                f.stroke(&path, pen.with_width(1.2));
            }
            "select" => {
                f.stroke(&poly(&[(2., 12.), (2., 3.), (11., 3.)]), pen);
                f.stroke(&poly(&[(2., 3.), (14., 15.)]), pen);
            }
            "wire" => f.stroke(
                &poly(&[
                    (2., 15.),
                    (3., 10.),
                    (12., 1.),
                    (16., 5.),
                    (7., 14.),
                    (2., 15.),
                ]),
                pen,
            ),
            "stop" => f.fill_rectangle(Point::new(3., 3.), Size::new(12., 12.), fg),
            "play" => f.fill(&poly(&[(3., 1.), (15., 9.), (3., 17.), (3., 1.)]), fg),
            _ => (),
        }
        vec![f.into_geometry()]
    }
}
fn tool<'a>(title: &'a str, icon: &'static str, msg: Msg, on: bool) -> Button<'a, Msg> {
    button(
        row![
            canvas(Icon(icon)).width(18).height(18),
            text(title).size(13)
        ]
        .spacing(5)
        .align_y(Center),
    )
    .style(move |t, s| themed_control(t, s, on))
    .padding([4, 6])
    .on_press(msg)
}
fn property<'a>(key: &str, val: Element<'a, Msg>) -> Element<'a, Msg> {
    let cell = |e: Element<'a, Msg>| {
        container(e)
            .width(Fill)
            .height(27)
            .align_y(Center)
            .padding([0, 5])
            .style(|t| container::Style::default().background(theme_surface(t, "comp_body")))
    };
    row![
        cell(
            text(key.to_string())
                .size(12)
                .style(|t| theme_label(t, "text_dim"))
                .into()
        )
        .width(114),
        cell(val)
    ]
    .spacing(1)
    .into()
}
fn prop<'a>(key: &str, val: impl Into<String>) -> Element<'a, Msg> {
    property(
        key,
        text(val.into())
            .size(12)
            .style(|t| theme_label(t, "text"))
            .into(),
    )
}
pub(super) fn fp_names(k: &str) -> &'static [String] {
    use std::{collections::HashMap, sync::OnceLock};
    static DATA: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("footprints.json")).unwrap())
        .get(k)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
pub(super) fn picker_matches(query: &str, label: &str, kind: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    let terms = format!(
        "{kind} {label} {} {}",
        fp_names(kind).join(" "),
        string(catalog::model(kind), "symbol"),
    )
    .to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|token| terms.contains(token))
}

fn info<'a>(key: impl Into<String>, val: impl Into<String>) -> Element<'a, Msg> {
    row![
        text(key.into())
            .size(13)
            .style(|t| theme_label(t, "text_dim")),
        horizontal_space(),
        text(val.into())
            .size(14)
            .style(|t| theme_label(t, "current"))
    ]
    .align_y(Center)
    .into()
}
fn numeric<'a>(
    key: &'static str,
    title: &'static str,
    c: &Value,
    default: f64,
    lo: f64,
    hi: f64,
    step: f64,
) -> Element<'a, Msg> {
    let v = num(c, key.strip_prefix("drive.").unwrap_or(key), default);
    column![
        info(title, format!("{v:.3}")),
        slider(lo..=hi, v, move |n| Msg::Slide(key, n))
            .step(step)
            .on_release(Msg::Release)
    ]
    .spacing(4)
    .into()
}
impl App {
    fn inline_property(&self, target: Target, field: Field, part: &Value) -> Element<'_, Msg> {
        let mut initial = field.display(part);
        if field == Field::Value && sensors::range(part).is_none() {
            let n = value(part);
            let short = si(n, "").replace(' ', "");
            if parse_si(&short) == Some(n) {
                initial = short;
            }
        }
        let draft = self.inspector.draft(field);
        let invalid = self.inspector.error().is_some_and(|(f, _)| f == field);
        let edit = move |value| Msg::Inspector(InspectorEdit::Edit(target, field, value));
        let submit = Msg::Inspector(InspectorEdit::Apply(target, field));
        let style = move |theme: &Theme, state| {
            let mut result = field_style(theme, state);
            if invalid {
                result.border.color = RED;
            }
            result
        };
        let value = draft.unwrap_or(&initial);
        let spec = match field {
            Field::Name => None,
            Field::Value => Some(panels::schematic_value_step(part)),
            Field::Rotation => Some(Step::localized(1, 0)),
        };
        let input: Element<'_, Msg> = if let Some(spec) = spec {
            number_input("", value, spec, edit)
                .on_submit(submit)
                .style(style)
                .width(Fill)
                .size(12)
                .padding([3, 4])
                .into()
        } else {
            text_input("", value)
                .on_input(edit)
                .on_submit(submit)
                .style(style)
                .width(Fill)
                .size(12)
                .padding([3, 4])
                .into()
        };
        let mut field_row = row![input].align_y(Center).spacing(2).width(Fill);
        if draft.is_some() {
            let tool = |symbol, label, event| {
                iced::widget::tooltip(
                    action(symbol, Msg::Inspector(event)).padding([2, 4]),
                    text(label).size(12),
                    iced::widget::tooltip::Position::Top,
                )
            };
            field_row = field_row
                .push(tool(
                    "✓",
                    self.tr("Apply", "Aplicar"),
                    InspectorEdit::Apply(target, field),
                ))
                .push(tool(
                    "×",
                    self.tr("Discard edit", "Descartar edición"),
                    InspectorEdit::Discard(target, field),
                ));
        }
        field_row.into()
    }

    fn inspector(&self) -> Element<'_, Msg> {
        let mut p = Column::new().width(Fill).spacing(10);
        if let (Some(i), Some(target)) = (self.selected(), self.inspector_target()) {
            let c = &parts(self.sheet())[i];
            let k = kind(c);
            let v = value(c);
            p = p.push(
                row![
                    text(name(c)).size(22).style(|t| theme_label(t, "comp_sel")),
                    horizontal_space(),
                    text(k).style(|t| theme_label(t, "text_dim")).size(13)
                ]
                .align_y(Center),
            );
            let tr = |en, es| self.tr(en, es);
            p = p.push(property(
                tr("Name", "Nombre"),
                self.inline_property(target, Field::Name, c),
            ));
            if Field::Value.supports(c) {
                let label = match k {
                    "LDR" => tr("Illuminance", "Iluminancia"),
                    "PTC_SWITCH" | "NTC" | "PTC" | "SHUNT" => tr("Temperature", "Temperatura"),
                    "FSR" => tr("Force", "Fuerza"),
                    "STRAIN" => tr("Strain", "Deformación"),
                    "POT" => tr("Resistance", "Resistencia"),
                    _ => tr("Value", "Valor"),
                };
                p = p.push(property(
                    label,
                    self.inline_property(target, Field::Value, c),
                ));
            }
            p = p.push(property(
                tr("Rotation (°)", "Giro (°)"),
                self.inline_property(target, Field::Rotation, c),
            ));
            if let Some((_, error)) = self.inspector.error() {
                p = p.push(text(error).size(12).color(RED));
            }
            if sensors::is_generic(k)
                && let Some((lo, hi)) = sensors::range(c)
            {
                if k == "LDR" {
                    p = p.push(info("Luz incidente", format!("{:.1} %", 100. * v / hi)));
                }
                p = p.push(
                    slider(lo..=hi, v, |n| Msg::Slide("value", n))
                        .step((hi - lo) / 1000.)
                        .on_release(Msg::Release),
                );
                if let Some((x, r)) = self
                    .reading(i)
                    .and_then(|r| r.sensor)
                    .or_else(|| sensors::ohms(c, v).map(|r| (v, r)))
                {
                    if (x - v).abs() > 1e-6 {
                        p = p.push(info("Respuesta", si(x, string(c, "unit"))));
                    }
                    p = p.push(info("Resistencia", si(r, "Ω")));
                }
                let d = &c["sensor_drive"];
                if sensors::thermal(c) {
                    p = p.push(choice(
                        "Autocalentamiento",
                        Msg::Set("drive.heating", json!(!sensors::heating(c))),
                        sensors::heating(c),
                    ));
                }
                if sensors::heating(c) {
                    p = p.push(numeric("drive.theta", "K/W", d, 100., 0.1, 1000., 0.1));
                }
                p = p.push(choice(
                    self.tr("Response lag", "Retardo de respuesta"),
                    Msg::Set("drive.lag", json!(d["lag"] != true)),
                    d["lag"] == true,
                ));
                if sensors::heating(c) || d["lag"] == true {
                    p = p.push(numeric("drive.tau", "τ (s)", d, 0.1, 0.001, 5., 0.001));
                }
                let mode = string(d, "mode");
                let mut buttons = Row::new().spacing(2);
                for (id, label) in [
                    ("constant", "Fijo"),
                    ("step", "Paso"),
                    ("ramp", "Rampa"),
                    ("cycle", "Ciclo"),
                ] {
                    buttons = buttons.push(
                        choice(
                            label,
                            Msg::Set("drive.mode", json!(id)),
                            mode == id || (mode.is_empty() && id == "constant"),
                        )
                        .padding([6, 7]),
                    );
                }
                p = p.push(heading("ESTÍMULO TRANSITORIO")).push(buttons);
                if matches!(mode, "step" | "cycle" | "ramp") {
                    p = p.push(choice(
                        self.tr("Manual override", "Control manual"),
                        Msg::Set("drive.manual", json!(d["manual"] != true)),
                        d["manual"] == true,
                    ));
                    p = p.push(numeric(
                        "drive.delay",
                        self.tr("Delay (s)", "Espera (s)"),
                        d,
                        0.,
                        0.,
                        10.,
                        0.01,
                    ));
                    let target = num(d, "target", v);
                    p = p.push(info("Destino", si(target, string(c, "unit")))).push(
                        slider(lo..=hi, target, |n| Msg::Slide("drive.target", n))
                            .step((hi - lo) / 1000.)
                            .on_release(Msg::Release),
                    );
                    if mode != "step" {
                        p = p.push(numeric(
                            "drive.duration",
                            "Periodo / rampa (s)",
                            d,
                            1.,
                            0.01,
                            10.,
                            0.01,
                        ));
                    }
                }
            }
            match k {
                "POT" => {
                    let w = num(c, "pot_wiper", 0.5);
                    p = p
                        .push(info(
                            format!("Cursor  ·  {:.1} %", 100. * w),
                            si((w * v).max(1e-3), "Ω"),
                        ))
                        .push(
                            slider(0.0..=1., w, |n| Msg::Slide("pot_wiper", n))
                                .step(0.001)
                                .on_release(Msg::Release),
                        );
                }
                "CLK" => p = p.push(numeric("frequency", "Hz", c, 1., 0.01, 100., 0.01)),
                "SPST" | "SPDT" | "DPDT" | "LOGIC_STATE" => {
                    p = p.push(choice(
                        if v != 0. { "Activo" } else { "Inactivo" },
                        Msg::Set("value", json!(if v == 0. { 1. } else { 0. })),
                        v != 0.,
                    ))
                }
                "SPDT3" => {
                    p = p.push(row![
                        choice("1", Msg::Set("value", json!(-1)), v < 0.),
                        choice("0", Msg::Set("value", json!(0)), v == 0.),
                        choice("2", Msg::Set("value", json!(1)), v > 0.)
                    ])
                }
                "RELAY" => {
                    p = p.push(numeric(
                        "relay_activation_voltage",
                        "V",
                        c,
                        3.,
                        0.,
                        30.,
                        0.1,
                    ))
                }
                "LED" => {
                    for set in [
                        [("red", "Rojo"), ("green", "Verde"), ("blue", "Azul")],
                        [
                            ("yellow", "Amarillo"),
                            ("orange", "Naranja"),
                            ("white", "Blanco"),
                        ],
                    ] {
                        let mut r = Row::new();
                        for (key, label) in set {
                            r = r.push(
                                choice(
                                    label,
                                    Msg::Set("led_color", json!(key)),
                                    c["led_color"] == key,
                                )
                                .padding([5, 7]),
                            );
                        }
                        p = p.push(r);
                    }
                }
                "VAC" | "FGEN" => {
                    p = p
                        .push(numeric(
                            "frequency",
                            "Frecuencia (Hz)",
                            c,
                            60.,
                            1.,
                            10000.,
                            1.,
                        ))
                        .push(numeric("phase_deg", "Fase (°)", c, 0., -180., 180., 1.));
                    if k == "FGEN" {
                        let mut waves = Row::new();
                        for (key, label) in [
                            ("sin", "Seno"),
                            ("square", "Cuadrada"),
                            ("triangle", "Triángulo"),
                        ] {
                            waves = waves.push(
                                choice(
                                    label,
                                    Msg::Set("fgen_waveform", json!(key)),
                                    c["fgen_waveform"] == key,
                                )
                                .padding([5, 6]),
                            );
                        }
                        p = p.push(waves).push(numeric(
                            "fgen_offset",
                            "Offset (V)",
                            c,
                            0.,
                            -20.,
                            20.,
                            0.05,
                        ));
                    } else {
                        p = p.push(row![
                            choice(
                                "Pico",
                                Msg::Set("ac_mode", json!("peak")),
                                !sim::rms_mode(c)
                            ),
                            choice("RMS", Msg::Set("ac_mode", json!("rms")), sim::rms_mode(c))
                        ]);
                    }
                }
                "MULTIMETER" => {
                    p = p.push(row![
                        choice(
                            "Voltímetro",
                            Msg::Set("meter_quantity", json!("V")),
                            c["meter_quantity"] != "A"
                        ),
                        choice(
                            "Amperímetro",
                            Msg::Set("meter_quantity", json!("A")),
                            c["meter_quantity"] == "A"
                        )
                    ])
                }
                "Z" => {
                    if c["z_mode"] == "phasor" {
                        p = p
                            .push(numeric("z_mag", "Magnitud (Ω)", c, 4., 0.1, 1000., 0.1))
                            .push(numeric("z_phase", "Fase (°)", c, 0., -180., 180., 1.));
                    } else {
                        p = p
                            .push(numeric("z_real", "R (Ω)", c, 100., 0.1, 1000., 0.1))
                            .push(numeric("z_imag", "X (Ω)", c, 0., -1000., 1000., 0.1));
                    }
                }
                "XFMR" => p = p.push(numeric("xfmr_ratio", "Relación", c, 2., 0.1, 100., 0.1)),
                _ => (),
            }
            let r = self.reading(i);
            if let Some(r) = r
                && !r.logic
                && r.volts.len() == 2
            {
                p = p.push(info("V1 − V2", si(r.difference, "V")));
                if let Some(i) = r.current.filter(|_| !r.ac) {
                    p = p.push(info("Potencia", si(r.difference * i, "W")));
                }
            }
            p = p.push(
                row![
                    action("Girar", Msg::Rotate),
                    action("Duplicar", Msg::Duplicate),
                    action("Borrar", Msg::Delete)
                ]
                .spacing(5),
            );
        } else if !self.group.is_empty() {
            p = p.push(
                text(format!(
                    "{} {}",
                    self.group.len(),
                    self.tr("selected items", "elementos seleccionados")
                ))
                .size(13),
            );
        } else if matches!(self.selected, Some(Selection::Wire(_))) {
            p = p
                .push(heading("TRAMO DE CABLE"))
                .push(action("Borrar tramo", Msg::Delete));
        } else {
            p = p
                .push(heading("INSPECTOR"))
                .push(text("Selecciona un elemento para editar sus parámetros.").size(14))
                .push(info("Componentes", parts(self.sheet()).len().to_string()))
                .push(info("Tramos", wires(self.sheet()).len().to_string()));
            for (i, c) in parts(self.sheet()).iter().enumerate() {
                if kind(c) == "GND" {
                    continue;
                }
                let m = self
                    .reading(i)
                    .filter(|r| r.has_difference())
                    .map(|r| si(r.difference, "V"))
                    .unwrap_or_default();
                p = p.push(
                    choice(
                        format!("{}   ·   {}    {m}", name(c), kind(c)),
                        Msg::Select(Some(Selection::Part(i))),
                        false,
                    )
                    .width(Fill),
                );
            }
        }
        scrollable(p.padding(14)).width(Fill).height(Fill).into()
    }
    pub(super) fn tr(&self, en: &'static str, es: &'static str) -> &'static str {
        if self.english { en } else { es }
    }
    #[cfg(target_os = "macos")]
    pub(super) fn menu_state(&self) -> [bool; 6] {
        [
            self.english,
            self.touch_mode,
            self.sheet()["snap_enabled"] != false,
            self.sheet()["paper_visible"] == true,
            self.sheet()["title_block_visible"] == true,
            self.pcb_aux_focused(),
        ]
    }
    pub(super) fn menu_checked(&self, msg: &Msg) -> bool {
        match msg {
            Msg::TouchMode => self.touch_mode,
            Msg::SnapGrid => self.sheet()["snap_enabled"] != false,
            Msg::ToggleView(key) => self.sheet()[key] == true,
            Msg::Probe(key) => self.selected().is_some_and(|i| {
                parts(self.sheet())[i]["probes"]
                    .as_array()
                    .is_some_and(|probes| probes.iter().any(|v| v.as_str() == Some(key)))
            }),
            _ => false,
        }
    }
    pub(super) fn menu_items(&self, key: &str) -> Vec<(String, Msg)> {
        if self.pcb_aux_focused() && key != "app" {
            return Vec::new();
        }
        let tr = |a, b| self.tr(a, b);
        if matches!(key, "context" | "probes") {
            let Some(i) = self.selected() else {
                return Vec::new();
            };
            let c = &parts(self.sheet())[i];
            if key == "context" {
                let (_, x, y) = self.menu.unwrap_or(("", 0., 0.));
                let mut rows = vec![
                    (
                        if panels::instrument(kind(c)) {
                            tr("Open instrument…", "Abrir instrumento…")
                        } else {
                            tr("Properties…", "Propiedades…")
                        }
                        .into(),
                        Msg::Properties,
                    ),
                    (tr("Probes", "Sondas").into(), Msg::Menu("probes", x, y)),
                ];
                if matches!(kind(c), "NET_LABEL_IN" | "NET_LABEL_OUT") {
                    rows.push((
                        tr("Rename Net Label…", "Renombrar etiqueta de red…").into(),
                        Msg::Show(dialogs::Kind::Symbol(i)),
                    ));
                }
                rows.extend([
                    (
                        tr("Rotate 90° Left", "Girar 90° a la izquierda").into(),
                        Msg::RotateLeft,
                    ),
                    (
                        tr("Rotate 90° Right", "Girar 90° a la derecha").into(),
                        Msg::Rotate,
                    ),
                    (
                        tr("Flip on X Axis", "Reflejar en el eje X").into(),
                        Msg::FlipX,
                    ),
                    (
                        tr("Flip on Y Axis", "Reflejar en el eje Y").into(),
                        Msg::FlipY,
                    ),
                    (tr("Duplicate", "Duplicar").into(), Msg::Duplicate),
                    (tr("Delete", "Borrar").into(), Msg::Delete),
                ]);
                return rows;
            }
            let count = pins(c).len();
            let has_current = count == 2
                && !logic::digital(kind(c))
                && (matches!(
                    catalog::symbol(kind(c)),
                    "R" | "V"
                        | "I"
                        | "VAC"
                        | "FGEN"
                        | "D"
                        | "LED"
                        | "C"
                        | "L"
                        | "POT"
                        | "MULTIMETER"
                        | "SPST"
                        | "Z"
                        | "LAMP"
                ) || sensors::range(c).is_some());
            let mut entries = Vec::new();
            for n in 1..=count {
                for (unit, label) in [
                    ("V", tr("Voltage", "Voltaje")),
                    ("I", tr("Current into pin", "Corriente entrante")),
                ] {
                    let key = format!("{unit}{n}");
                    if unit == "I" && !has_current && !list(c, "probes").contains(&json!(key)) {
                        continue;
                    }
                    entries.push((format!("{label} · {}({n})", name(c)), Msg::Probe(key)));
                }
            }
            return entries;
        }
        let mut items = match key {
            "app" => vec![
                (tr("Settings…", "Ajustes…"), Msg::Preferences),
                (tr("Quit NODALAB", "Salir de NODALAB"), Msg::Close),
            ],
            "workspaces" => vec![
                (tr("Home", "Inicio"), Msg::Home),
                (tr("Resume project", "Reanudar proyecto"), Msg::Resume),
                (tr("Schematic", "Esquemático"), Msg::Schematic),
                ("PCB", Msg::Pcb),
                (tr("Microelectronics", "Microelectrónica"), Msg::NewMask),
                (
                    tr("PCB from active sheet", "PCB desde hoja activa"),
                    Msg::BuildPcb,
                ),
            ],
            "file" if self.home => vec![(tr("Open…", "Abrir…"), Msg::Open)],
            "file" if self.physical.as_ref().is_some_and(|w| !w.mask) => vec![
                (tr("New", "Nuevo"), Msg::New),
                (tr("Open…", "Abrir…"), Msg::Open),
                (tr("Save", "Guardar"), Msg::Save),
                (tr("Save a copy…", "Guardar copia…"), Msg::SaveAs),
                (
                    tr("Export BOM…", "Exportar lista de materiales…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Bom,
                        self.english,
                    )),
                ),
                (
                    tr("Export STEP assembly…", "Exportar ensamblaje STEP…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Step,
                        self.english,
                    )),
                ),
                (
                    tr("Export Gerber + Excellon…", "Exportar Gerber + Excellon…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Gerber,
                        self.english,
                    )),
                ),
                (
                    tr("Export DXF…", "Exportar DXF…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Dxf,
                        self.english,
                    )),
                ),
                (
                    tr("Export IPC-D-356A…", "Exportar IPC-D-356A…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Ipc,
                        self.english,
                    )),
                ),
                (
                    tr("Print copper…", "Imprimir cobre…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Print,
                    ))),
                ),
                (
                    tr("Export ODB++…", "Exportar ODB++…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Odb,
                        self.english,
                    )),
                ),
                (
                    tr("Export CNC…", "Exportar CNC…"),
                    Msg::Physical(physical::Event::Export(
                        physical::ExportFormat::Cnc,
                        self.english,
                    )),
                ),
            ],
            "file" if self.physical.is_some() => vec![
                (tr("New", "Nuevo"), Msg::New),
                (tr("Open…", "Abrir…"), Msg::Open),
                (tr("Save", "Guardar"), Msg::Save),
                (tr("Save a copy…", "Guardar copia…"), Msg::SaveAs),
            ],
            "file" => vec![
                (tr("New", "Nuevo"), Msg::New),
                (tr("Open…", "Abrir…"), Msg::Open),
                (tr("Save", "Guardar"), Msg::Save),
                (tr("Save a copy…", "Guardar copia…"), Msg::SaveAs),
                #[cfg(target_os = "macos")]
                (tr("Print…", "Imprimir…"), Msg::SchematicPrint(false)),
                #[cfg(target_os = "macos")]
                (
                    tr("Export PDF…", "Exportar PDF…"),
                    Msg::SchematicPrint(true),
                ),
                (
                    tr("Import SPICE…", "Importar SPICE…"),
                    Msg::SpiceExchange(true),
                ),
                (
                    tr("Export SPICE…", "Exportar SPICE…"),
                    Msg::SpiceExchange(false),
                ),
                (tr("Export CSV…", "Exportar CSV…"), Msg::Export),
                (tr("Add sheet", "Añadir hoja"), Msg::AddSheet),
            ],
            "edit" if self.physical.is_some() => {
                let w = self.physical.as_ref().unwrap();
                let mut edit = vec![
                    (tr("Undo", "Deshacer"), Msg::Undo),
                    (tr("Redo", "Rehacer"), Msg::Redo),
                    (tr("Select all", "Seleccionar todo"), Msg::SelectAll),
                    (tr("Rotate right", "Girar a la derecha"), Msg::Rotate),
                    (tr("Rotate left", "Girar a la izquierda"), Msg::RotateLeft),
                ];
                if w.mask {
                    edit.extend([
                        (tr("Flip on X Axis", "Reflejar en el eje X"), Msg::FlipX),
                        (tr("Flip on Y Axis", "Reflejar en el eje Y"), Msg::FlipY),
                        (tr("Duplicate", "Duplicar"), Msg::Duplicate),
                        (tr("Delete", "Borrar"), Msg::Delete),
                    ]);
                } else {
                    edit.push((tr("Properties…", "Propiedades…"), Msg::Properties));
                    edit.push((
                        tr("3D model…", "Modelo 3D…"),
                        Msg::Physical(physical::Event::Model(physical::ModelAction::Selected)),
                    ));
                    if w.has_selected_silk() {
                        edit.push((
                            tr("Delete silkscreen text", "Borrar texto de serigrafía"),
                            Msg::Delete,
                        ));
                    }
                }
                edit
            }
            "edit" => vec![
                (tr("Undo", "Deshacer"), Msg::Undo),
                (tr("Redo", "Rehacer"), Msg::Redo),
                (tr("Select all", "Seleccionar todo"), Msg::SelectAll),
                (
                    tr("Align left", "Alinear a la izquierda"),
                    Msg::Arrange("left"),
                ),
                (
                    tr("Align right", "Alinear a la derecha"),
                    Msg::Arrange("right"),
                ),
                (tr("Align top", "Alinear arriba"), Msg::Arrange("top")),
                (tr("Align bottom", "Alinear abajo"), Msg::Arrange("bottom")),
                (
                    tr("Distribute horizontally", "Distribuir horizontalmente"),
                    Msg::Arrange("x"),
                ),
                (
                    tr("Distribute vertically", "Distribuir verticalmente"),
                    Msg::Arrange("y"),
                ),
                (tr("Copy", "Copiar"), Msg::Copy),
                (tr("Cut", "Cortar"), Msg::Cut),
                (tr("Paste", "Pegar"), Msg::Paste),
                (tr("Rotate right", "Girar a la derecha"), Msg::Rotate),
                (tr("Rotate left", "Girar a la izquierda"), Msg::RotateLeft),
                (tr("Duplicate", "Duplicar"), Msg::Duplicate),
                (tr("Delete", "Borrar"), Msg::Delete),
                (tr("Select", "Seleccionar"), Msg::Tool(Tool::Select)),
                (tr("Wire", "Cable"), Msg::Tool(Tool::Wire)),
                (tr("Clear sheet", "Limpiar hoja"), Msg::Clear),
                (tr("Properties…", "Propiedades…"), Msg::Properties),
            ],
            "view" if self.physical.is_none() => vec![
                (tr("Touch Mode", "Modo táctil"), Msg::TouchMode),
                (tr("Snap to Grid", "Ajustar a la rejilla"), Msg::SnapGrid),
                (
                    tr("Show paper", "Mostrar papel"),
                    Msg::ToggleView("paper_visible"),
                ),
                (
                    tr("Show title block", "Mostrar cajetín"),
                    Msg::ToggleView("title_block_visible"),
                ),
                (
                    tr("Edit title block…", "Editar cajetín…"),
                    Msg::Show(dialogs::Kind::Title),
                ),
                (
                    tr("Paper line width…", "Grosor del marco…"),
                    Msg::Show(dialogs::Kind::PaperWidth),
                ),
                (
                    tr("Paper size…", "Tamaño de papel…"),
                    Msg::Show(dialogs::Kind::PaperSize),
                ),
                (tr("Zoom in", "Acercar"), Msg::Zoom(1.25, None)),
                (tr("Zoom out", "Alejar"), Msg::Zoom(0.8, None)),
                (tr("Reset zoom", "Restablecer zoom"), Msg::Fit),
                (
                    tr("Fit all components", "Encuadrar circuito"),
                    Msg::FitContents,
                ),
                ("English / Español", Msg::Language),
            ],
            "view" => vec![
                (tr("Zoom in", "Acercar"), Msg::Zoom(1.25, None)),
                (tr("Zoom out", "Alejar"), Msg::Zoom(0.8, None)),
                (tr("Reset", "Ajustar"), Msg::Fit),
                ("English / Español", Msg::Language),
            ],
            "tools" if self.physical.as_ref().is_some_and(|w| !w.mask) => vec![
                (
                    tr("Measure", "Medir"),
                    Msg::Physical(physical::Event::Mode(physical::Mode::Measure)),
                ),
                (
                    tr("Run DRC", "Ejecutar DRC"),
                    Msg::Physical(physical::Event::Check),
                ),
                (
                    tr("3D View", "Vista 3D"),
                    Msg::Physical(physical::Event::Preview3d),
                ),
                (
                    tr("Net rules…", "Reglas por red…"),
                    Msg::Physical(physical::Event::Rules(physical::RuleAction::Open)),
                ),
                (
                    tr("Physical stackup…", "Apilado físico…"),
                    Msg::Physical(physical::Event::Stack(physical::StackAction::Edit)),
                ),
                (
                    tr("Trace impedance…", "Impedancia de pista…"),
                    Msg::Physical(physical::Event::Stack(physical::StackAction::Estimate)),
                ),
                (
                    tr("Add silkscreen text…", "Añadir texto de serigrafía…"),
                    Msg::Physical(physical::Event::Text(physical::SilkAction::Add)),
                ),
                (
                    tr("Import silkscreen image…", "Importar imagen de serigrafía…"),
                    Msg::Physical(physical::Event::Import),
                ),
                (
                    tr("Copper zones…", "Zonas de cobre…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Zone,
                    ))),
                ),
                (
                    tr("Add output connector…", "Añadir conector de salida…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Connector,
                    ))),
                ),
                (
                    tr("Board design rules…", "Reglas de placa…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Limits,
                    ))),
                ),
                (
                    tr("Import BGA map…", "Importar mapa BGA…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Bga,
                    ))),
                ),
                (
                    tr("BGA escape…", "Escape BGA…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Escape,
                    ))),
                ),
                (
                    tr(
                        "Blind, buried and laser vias…",
                        "Vías ciegas, enterradas y láser…",
                    ),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Span,
                    ))),
                ),
                (
                    tr("Push & shove…", "Empujar pistas y vías…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Shove,
                    ))),
                ),
                (
                    tr("Tune trace length…", "Ajustar longitud de pista…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Tune,
                    ))),
                ),
                (
                    tr("Autoroute…", "Enrutado automático…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Auto,
                    ))),
                ),
                (
                    tr("Differential pair…", "Par diferencial…"),
                    Msg::Physical(physical::Event::BoardTool(physical::BoardAction::Open(
                        physical::BoardTool::Pair,
                    ))),
                ),
            ],
            "tools" if self.physical.is_some() => vec![
                (
                    tr("Rectangle", "Rectángulo"),
                    Msg::Physical(physical::Event::Mode(physical::Mode::Mask)),
                ),
                (
                    "Metal",
                    Msg::Physical(physical::Event::Mode(physical::Mode::Metal)),
                ),
                ("MOS…", Msg::Show(dialogs::Kind::Mos)),
                (
                    tr("Dimensions…", "Dimensiones…"),
                    Msg::Show(dialogs::Kind::Dimensions),
                ),
                (
                    tr("Instance…", "Instancia…"),
                    Msg::Show(dialogs::Kind::Instance),
                ),
                (
                    tr("New cell…", "Nueva celda…"),
                    Msg::Show(dialogs::Kind::NewCell),
                ),
                (
                    tr("Simulate PEX…", "Simular PEX…"),
                    Msg::Physical(physical::Event::Pex(physical::PexAction::Load(false))),
                ),
                (
                    tr("EDA flow…", "Flujo EDA…"),
                    Msg::Physical(physical::Event::Eda(physical::eda::Action::Open)),
                ),
                (
                    tr("Check dimensions", "Comprobar dimensiones"),
                    Msg::Physical(physical::Event::Check),
                ),
                (
                    tr("Measure", "Medir"),
                    Msg::Physical(physical::Event::Mode(physical::Mode::Measure)),
                ),
            ],
            "tools" => vec![
                (
                    tr(
                        "RTL schematic co-simulation…",
                        "Cosimulación RTL del esquema…",
                    ),
                    Msg::Show(dialogs::Kind::Rtl),
                ),
                (
                    tr("Serial monitor…", "Monitor serie…"),
                    Msg::Show(dialogs::Kind::Serial),
                ),
                (
                    tr("Open VCD trace…", "Abrir traza VCD…"),
                    Msg::Show(dialogs::Kind::Vcd),
                ),
                (
                    tr("Analyze Digital Circuit…", "Analizar circuito digital…"),
                    Msg::Show(dialogs::Kind::Analyzer),
                ),
                (
                    tr("Subcircuits…", "Subcircuitos…"),
                    Msg::Show(dialogs::Kind::Library),
                ),
                (
                    tr("Create subcircuit…", "Crear subcircuito…"),
                    Msg::Show(dialogs::Kind::CreateBlock),
                ),
                (tr("Toggle CLK", "Conmutar CLK"), Msg::Clock),
                (
                    tr("CLK frequency…", "Frecuencia CLK…"),
                    Msg::Show(dialogs::Kind::Clock),
                ),
                (
                    tr(
                        "Bode / Transfer Analysis…",
                        "Bode / Función de transferencia…",
                    ),
                    Msg::Show(dialogs::Kind::Bode),
                ),
                (
                    tr("DC source sweep…", "Barrido de fuente CC…"),
                    Msg::Show(dialogs::Kind::Dc),
                ),
                (
                    tr("Power Triangle…", "Triángulo de potencias…"),
                    Msg::Show(dialogs::Kind::Power),
                ),
                (
                    tr("Electrical Rules Check…", "Comprobar reglas eléctricas…"),
                    Msg::Show(dialogs::Kind::Erc),
                ),
                (
                    tr("Resistor Color Code…", "Código de colores…"),
                    Msg::Show(dialogs::Kind::Bands),
                ),
                (
                    tr("Simulation settings", "Configurar simulación"),
                    Msg::Settings,
                ),
                (tr("Parameters", "Parámetros"), Msg::Advanced),
                (
                    tr("DC operating point", "Punto de operación CC"),
                    Msg::Run(Analysis::Dc),
                ),
                (
                    tr("AC analysis", "Análisis CA"),
                    Msg::Run(Analysis::Ac(parse_si(&self.frequency).unwrap_or(0.))),
                ),
                (tr("AC sweep", "Barrido CA"), Msg::Run(self.sweep_mode())),
                (
                    tr("Transient", "Transitorio"),
                    Msg::Run(Analysis::Transient(parse_si(&self.time).unwrap_or(0.))),
                ),
            ],
            "examples" => EXAMPLES
                .iter()
                .map(|&(id, label, _)| (if self.english { id } else { label }, Msg::Example(id)))
                .collect(),
            _ => vec![],
        }
        .into_iter()
        .map(|(s, m)| (s.to_owned(), m))
        .collect::<Vec<_>>();
        #[cfg(target_os = "macos")]
        if key == "tools" && self.physical.is_none() {
            items.push((
                if self.torii.is_none() {
                    self.tr("Enable Torii…", "Activar Torii…")
                } else {
                    self.tr("Disconnect Torii", "Desconectar Torii")
                }
                .to_owned(),
                Msg::Torii(self.torii.is_none()),
            ));
        }
        if matches!(key, "external" | "search") {
            items.extend(
                self.appearance
                    .packages
                    .board_rows()
                    .into_iter()
                    .filter(|(label, id)| {
                        key != "search" || picker_matches(&self.filter, label, id)
                    })
                    .map(|(label, id)| (label, Msg::Tool(Tool::Place(id)))),
            );
        }
        items.extend(
            catalog::picker_items(key, self.english)
                .into_iter()
                .filter(|(label, id)| key != "search" || picker_matches(&self.filter, label, id))
                .map(|(label, id)| (label.to_owned(), Msg::Tool(Tool::Place(id)))),
        );
        items
    }
    fn sweep_mode(&self) -> Analysis {
        Analysis::Sweep(
            parse_si(&self.sweep_start).unwrap_or(0.),
            parse_si(&self.sweep_end).unwrap_or(0.),
        )
    }
    fn report_text(&self) -> String {
        let Some(r) = &self.report else {
            return self.notice.clone();
        };
        let en = self.english;
        let mut out = match r.mode {
            Analysis::Dc => self.tr("━━ DC ANALYSIS ━━", "━━ ANÁLISIS CC ━━").to_owned(),
            Analysis::Sweep(..) => format!(
                "━━ {} · {} RMS ━━",
                self.tr("AC", "CA"),
                si(r.mode.frequency(self.sample).unwrap(), "Hz")
            ),
            Analysis::Ac(f) => format!(
                "━━ {}  ·  {} RMS ━━",
                if en { "AC" } else { "CA" },
                si(f, "Hz")
            ),
            Analysis::Transient(_) => format!(
                "━━ {}  ·  {} ━━",
                if self.live.is_some() {
                    self.tr("LIVE", "EN VIVO")
                } else {
                    self.tr("TRANSIENT", "TRANSITORIO")
                },
                si(r.time_at(self.sample), "s")
            ),
        };
        let row = r.rows[self.sample].as_ref();
        if row[0].logic {
            let mut text = self
                .tr("━━ LOGIC LEVELS ━━\n", "━━ NIVELES LÓGICOS ━━\n")
                .to_owned();
            for (c, r) in parts(self.sheet()).iter().zip(row) {
                if logic::digital(kind(c)) {
                    text.push_str(&format!(" {} = {}\n", name(c), r.volts[0]));
                }
            }
            return text;
        }
        if matches!(r.mode, Analysis::Transient(_)) {
            for (i, c) in parts(self.sheet()).iter().enumerate() {
                if kind(c) == "LED"
                    && let Some(mean) = r.led_current(i)
                {
                    out.push_str(&format!(
                        "\n {} · {} = {}",
                        name(c),
                        self.tr("Mean I+", "I+ media"),
                        si(mean, "A")
                    ));
                }
            }
        }
        out.push_str(self.tr("\n\n── Node voltages ──\n", "\n\n── Voltajes de nodo ──\n"));
        let mut seen = std::collections::HashSet::new();
        {
            let ns = &r.nets;
            for ((c, reading), pins) in parts(self.sheet()).iter().zip(row).zip(ns) {
                for (i, (v, &n)) in reading.volts.iter().zip(pins).enumerate() {
                    if !reading.measured(i) || !seen.insert(n) {
                        continue;
                    }
                    let label = if n < 0 {
                        "0".into()
                    } else {
                        format!("{}:{}", name(c), i + 1)
                    };
                    out.push_str(&format!(" V({label}) = {v:+.4} V\n"));
                }
            }
        }
        out.push_str(self.tr("\n── Branch currents ──\n", "\n── Corrientes de rama ──\n"));
        for (c, x) in parts(self.sheet()).iter().zip(row) {
            if let Some(i) = x.current {
                out.push_str(&format!(" I({}) = {}\n", name(c), si(i, "A")));
            }
        }
        if r.mode.frequency(0).is_none() {
            out.push_str(self.tr("\n── Power ──\n", "\n── Potencia ──\n"));
            for (c, x) in parts(self.sheet()).iter().zip(row) {
                if let Some(i) = x.current {
                    out.push_str(&format!(
                        " P({}) = {}\n",
                        name(c),
                        si(i * x.difference, "W")
                    ));
                }
            }
        }
        out
    }
    fn properties(&self) -> Element<'_, Msg> {
        let tr = |a, b| self.tr(a, b);
        let mut p = Column::new().width(Fill).spacing(6);
        p = p.push(heading(tr("PROPERTIES", "PROPIEDADES")));
        let mut table = Column::new().spacing(1).width(Fill);
        let mut controls = Column::new().spacing(5);
        let title = row![
            container(
                text(tr("Field", "Campo"))
                    .size(12)
                    .style(|t| theme_label(t, "text"))
            )
            .center_x(114),
            container(
                text(tr("Value", "Valor"))
                    .size(12)
                    .style(|t| theme_label(t, "text"))
            )
            .center_x(Fill)
        ]
        .align_y(Center);
        table = table.push(
            container(title)
                .height(27)
                .align_y(Center)
                .style(|t| container::Style::default().background(theme_surface(t, "toolbar"))),
        );
        if let (Some(i), Some(target)) = (self.selected(), self.inspector_target()) {
            let c = &parts(self.sheet())[i];
            let k = kind(c);
            table = table.push(prop(tr("Type", "Tipo"), k));
            table = table
                .push(property(
                    tr("Name", "Nombre"),
                    self.inline_property(target, Field::Name, c),
                ))
                .push(property(
                    tr("Rotation (°)", "Giro (°)"),
                    self.inline_property(target, Field::Rotation, c),
                ));
            let v = value(c);
            if logic::digital(k) {
                if matches!(k, "LOGIC_STATE" | "CLK") {
                    controls = controls.push(action(
                        format!("{}   {} {}", name(c), tr("Set to", "Cambiar a"), 1. - v),
                        Msg::Set("value", json!(if v == 0. { 1. } else { 0. })),
                    ));
                }
                if k == "CLK" {
                    controls = controls.push(choice(
                        tr("Clock enabled", "Reloj activo"),
                        Msg::Set("clk_running", json!(c["clk_running"] != true)),
                        c["clk_running"] == true,
                    ));
                }
            } else if let Some((lo, hi)) = sensors::range(c) {
                let title = match k {
                    "LDR" => tr("Illuminance (lx)", "Iluminación (lx)"),
                    "FSR" => tr("Force (N)", "Fuerza (N)"),
                    "STRAIN" => tr("Strain (µε)", "Deformación (µε)"),
                    _ => tr("Temp. (°C)", "Temp. (°C)"),
                };
                let ohms = self
                    .reading(i)
                    .and_then(|r| r.sensor)
                    .map(|s| s.1)
                    .or_else(|| sensors::ohms(c, v))
                    .unwrap_or_default();
                table = table
                    .push(property(
                        title,
                        self.inline_property(target, Field::Value, c),
                    ))
                    .push(prop(
                        tr("Equivalent R", "R equivalente"),
                        format!("{ohms:.2} Ω"),
                    ));
                controls = controls.push(
                    slider(lo..=hi, v, |x| Msg::Slide("value", x))
                        .step((hi - lo) / 1000.)
                        .style(rail)
                        .height(15)
                        .on_release(Msg::Release),
                );
                if k == "LDR" {
                    controls = controls
                        .push(
                            text(format!("{:.1}%    ·    R = {:.1} Ω", 100. * v / hi, ohms))
                                .size(12),
                        )
                        .push(
                            row![
                                text("100 % =").size(12),
                                number_input(
                                    "",
                                    &self.scale_field,
                                    Step::physical(1, 0).bounded(0.01, 1e6),
                                    Msg::Scale
                                )
                                .on_submit(Msg::ApplyScale)
                                .style(field_style)
                                .padding([2, 5])
                                .size(12),
                                text("lx").size(12)
                            ]
                            .align_y(Center)
                            .spacing(5),
                        );
                }
            } else if Field::Value.supports(c) {
                let unit = string(c, "unit");
                let label = if unit.is_empty() {
                    tr("Value", "Valor").to_owned()
                } else {
                    format!("{} ({unit})", tr("Value", "Valor"))
                };
                table = table.push(property(
                    &label,
                    self.inline_property(target, Field::Value, c),
                ));
                if k == "POT" {
                    let w = num(c, "pot_wiper", 0.5);
                    controls = controls
                        .push(
                            text(format!(
                                "{:.1} %   ·   {}",
                                w * 100.,
                                si((w * v).max(0.001), "Ω")
                            ))
                            .size(12),
                        )
                        .push(
                            slider(0.0..=1., w, |x| Msg::Slide("pot_wiper", x))
                                .step(0.001)
                                .on_release(Msg::Release)
                                .style(rail),
                        );
                }
            }
            if let Some(r) = self.reading(i) {
                for (j, &v) in r.volts.iter().enumerate() {
                    table = table.push(if r.logic {
                        prop(&format!("Pin {}", j + 1), v.to_string())
                    } else {
                        prop(
                            &format!("V({})", j + 1),
                            if r.measured(j) {
                                si(v, "V")
                            } else {
                                "—".to_owned()
                            },
                        )
                    });
                }
            }
            if let Some((_, error)) = self.inspector.error() {
                controls = controls.push(text(error).size(12).color(RED));
            }
            controls = controls
                .push(
                    action(
                        if matches!(k, "OSC" | "FGEN" | "MULTIMETER") {
                            tr("Open instrument…", "Abrir instrumento…")
                        } else {
                            tr("Properties…", "Propiedades…")
                        },
                        Msg::Properties,
                    )
                    .width(Fill),
                )
                .push(
                    button(text(tr("Parameters…", "Parámetros…")).size(12))
                        .padding([3, 5])
                        .width(Fill)
                        .on_press(Msg::Advanced)
                        .style(|t, s| themed_control(t, s, false)),
                );
        } else if !self.group.is_empty() {
            table = table.push(prop(
                tr("Selected items", "Elementos seleccionados"),
                self.group.len().to_string(),
            ));
        } else if matches!(self.selected, Some(Selection::Wire(_))) {
            controls = controls.push(action(tr("Delete wire", "Borrar tramo"), Msg::Delete));
        }
        p = p
            .push(
                container(scrollable(table).direction(vertical()))
                    .width(Fill)
                    .height(174)
                    .padding(1)
                    .style(|t| {
                        let edge = theme_surface(t, "panel_brd");
                        panel(edge, edge, 0.)
                    }),
            )
            .push(controls);
        p = p.push(heading(tr("RESULTS", "RESULTADOS")));
        let results = text(self.report_text())
            .font(Font::MONOSPACE)
            .size(12)
            .style(move |t| text::Style {
                color: Some(if self.error {
                    RED
                } else {
                    theme_surface(t, "text")
                }),
            });
        p = p.push(
            container(scrollable(results).direction(vertical()))
                .width(Fill)
                .height(Fill)
                .padding(7)
                .style(|t| {
                    panel(
                        theme_surface(t, "comp_body"),
                        theme_surface(t, "panel_brd"),
                        4.,
                    )
                }),
        );
        if self.report.is_some() && dialogs::power::supports_triangle(self.sheet()) {
            p = p.push(
                action(
                    tr("View Power Triangle", "Ver triángulo de potencias"),
                    Msg::Show(dialogs::Kind::Power),
                )
                .width(Fill),
            );
        }
        container(p)
            .width(276)
            .height(Fill)
            .padding(8)
            .style(|t| container::Style::default().background(theme_surface(t, "panel")))
            .id(container::Id::new("schematic-inspector"))
            .into()
    }
    fn external_library_button(&self, touch: bool) -> Element<'_, Msg> {
        let button = action(
            self.tr("External libraries", "Bibliotecas externas"),
            Msg::Show(dialogs::Kind::Picker("external")),
        );
        container(if touch {
            button.height(42).padding([6, 10])
        } else {
            button.padding([4, 7])
        })
        .id(container::Id::new("schematic-external-libraries"))
        .into()
    }
    fn touch_toolbar(&self) -> Element<'_, Msg> {
        let tr = |en, es| self.tr(en, es);
        let choose = |title: &'static str, entries: Vec<(&'static str, Msg)>| {
            let labels = entries.iter().map(|&(label, _)| label).collect::<Vec<_>>();
            iced::widget::pick_list(labels, None::<&str>, move |label| {
                entries
                    .iter()
                    .find(|entry| entry.0 == label)
                    .map(|entry| entry.1.clone())
                    .unwrap_or(Msg::Refresh)
            })
            .placeholder(title)
            .padding([12, 10])
            .text_size(13)
            .style(selector)
        };
        let edit = vec![
            (tr("Properties…", "Propiedades…"), Msg::Properties),
            (tr("Rotate", "Girar"), Msg::Rotate),
            (tr("Delete", "Borrar"), Msg::Delete),
            (tr("Undo", "Deshacer"), Msg::Undo),
            (tr("Redo", "Rehacer"), Msg::Redo),
            (tr("Copy", "Copiar"), Msg::Copy),
            (tr("Paste", "Pegar"), Msg::Paste),
            (tr("Duplicate", "Duplicar"), Msg::Duplicate),
            (tr("Reset zoom", "Restablecer zoom"), Msg::Fit),
        ];
        let key = |label, message, active| {
            choice(label, message, active)
                .height(42)
                .padding([6, 10])
                .style(move |t, status| {
                    let mut style = themed_control(t, status, active);
                    if status == button::Status::Active {
                        let c = t.extended_palette();
                        let pair = if active {
                            c.primary.weak
                        } else {
                            c.background.weak
                        };
                        style.background = Some(pair.color.into());
                        style.text_color = pair.text;
                        style.border.color = if active {
                            theme_surface(t, "comp_sel")
                        } else {
                            theme_surface(t, "panel_brd")
                        };
                    }
                    style
                })
        };
        let in3d = self.bench.is_some();
        let running = self.report.is_some() || self.busy;
        let controls = row![
            key(
                tr("Schematic", "Esquema"),
                Msg::Breadboard(breadboard::Action::Close),
                !in3d
            ),
            key(
                "Protoboard 3D",
                Msg::Breadboard(breadboard::Action::Open),
                in3d
            ),
            key(
                tr("Select", "Elegir"),
                Msg::Tool(Tool::Select),
                self.tool == Tool::Select
            ),
            key(
                tr("Wire", "Cable"),
                Msg::Tool(Tool::Wire),
                self.tool == Tool::Wire
            ),
            key(
                tr("Pan", "Desplazar"),
                Msg::Tool(if self.tool == Tool::Pan {
                    Tool::Select
                } else {
                    Tool::Pan
                }),
                self.tool == Tool::Pan
            ),
            key(
                "−",
                if in3d {
                    Msg::Breadboard(breadboard::Action::Camera(0., 0., 0.8))
                } else {
                    Msg::Zoom(0.8, None)
                },
                false
            ),
            key(
                "+",
                if in3d {
                    Msg::Breadboard(breadboard::Action::Camera(0., 0., 1.25))
                } else {
                    Msg::Zoom(1.25, None)
                },
                false
            ),
            choose(tr("Edit", "Editar"), edit),
            key(
                tr("Inspector", "Inspector"),
                Msg::TouchInspector,
                self.touch_inspector
            )
        ]
        .spacing(4)
        .align_y(Center)
        .padding([3, 5]);
        container(
            row![
                scrollable(controls)
                    .width(Fill)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(3).scroller_width(3),
                    )),
                key(
                    if running {
                        tr("STOP", "PARAR")
                    } else {
                        tr("SIMULATE", "SIMULAR")
                    },
                    Msg::Toggle,
                    running
                )
            ]
            .align_y(Center),
        )
        .width(Fill)
        .style(|t| container::Style::default().background(theme_surface(t, "toolbar")))
        .into()
    }
    fn probe_library(&self) -> Element<'_, Msg> {
        let tr = |en, es| self.tr(en, es);
        let mut list = Column::new().spacing(4).width(Fill);
        for (label, q) in [
            (
                tr("V    Voltage", "V    Voltaje"),
                probes::Quantity::Voltage,
            ),
            (
                tr("I     Current", "I     Corriente"),
                probes::Quantity::Current,
            ),
        ] {
            list = list.push(
                choice(
                    label,
                    Msg::Tool(Tool::Probe(q)),
                    self.tool == Tool::Probe(q),
                )
                .width(Fill),
            );
        }
        if self.bench.is_some() {
            for (i, m) in probes::markers(self.sheet()).enumerate() {
                let mut label = probe_plot::title(self.sheet(), m, self.english);
                if self.report.is_some() {
                    let contacts = probes::Contacts::trace(self.sheet(), m.target);
                    let v = if let Some(row) = self.probe_plot.held_row() {
                        contacts.read_row(self.sheet(), row, m)
                    } else {
                        contacts.read(self, m)
                    };
                    let unit = if contacts.logic(self, m) {
                        "bit"
                    } else if m.quantity == probes::Quantity::Voltage {
                        "V"
                    } else {
                        "A"
                    };
                    label += &format!(
                        "\n{}",
                        v.map_or_else(|| tr("N/A", "N/D").into(), |v| si(v, unit))
                    );
                }
                let color = probe_plot::trace_color(i, m.quantity);
                list = list.push(
                    row![
                        text(label).size(12).color(color).width(Fill),
                        tiny("×", Msg::TestPoint(probes::Edit::Remove(m)))
                    ]
                    .align_y(Center),
                );
            }
        }
        list = list.push(
            choice(
                tr("Plot probes", "Graficar sondas"),
                Msg::ProbePlot(probe_plot::Action::Toggle),
                self.probe_plot.open,
            )
            .width(Fill),
        );
        list.into()
    }
    fn toolbar(&self) -> Element<'_, Msg> {
        let tr = |en, es| self.tr(en, es);
        let mut top = Row::new().height(21).align_y(Center).padding([0, 4]);
        let mut x = 4.;
        for (key, label, w) in [
            ("file", "NODALAB", 82.),
            ("file", tr("File", "Archivo"), 64.),
            ("workspaces", tr("Workspaces", "Espacios"), 99.),
            ("edit", tr("Edit", "Editar"), 55.),
            ("view", tr("View", "Ver"), 53.),
            ("tools", tr("Tools", "Herramientas"), 100.),
        ] {
            let w = if self.english {
                match label {
                    "File" | "Edit" => 40.,
                    "View" => 48.,
                    "Tools" => 55.,
                    _ => w,
                }
            } else {
                w
            };
            top = top.push(tiny(label, Msg::Menu(key, x, WORKSPACE_BAR_HEIGHT + 21.)).width(w));
            x += w;
        }
        let running = self.report.is_some() || self.busy;
        let in3d = self.bench.is_some();
        let mut edits = row![
            tool(
                tr("Select", "Elegir"),
                "select",
                Msg::Tool(Tool::Select),
                self.tool == Tool::Select
            )
            .width(75),
            tool(
                tr("Wire", "Cable"),
                "wire",
                Msg::Tool(Tool::Wire),
                self.tool == Tool::Wire
            )
            .width(72),
            action(tr("Undo", "Deshacer"), Msg::Undo),
            action(tr("Redo", "Rehacer"), Msg::Redo),
            action(tr("Save", "Guardar"), Msg::Save)
        ]
        .align_y(Center)
        .spacing(3);
        if self.rtl_route {
            edits = edits.push(action("RTL", Msg::Show(dialogs::Kind::Rtl)))
        }
        let bar = container(
            row![
                container(choice(
                    tr("Schematic", "Esquema"),
                    Msg::Breadboard(breadboard::Action::Close),
                    !in3d
                ))
                .id(container::Id::new("schematic-2d")),
                container(choice(
                    "Protoboard 3D",
                    Msg::Breadboard(breadboard::Action::Open),
                    in3d
                ))
                .id(container::Id::new("schematic-3d")),
                Space::new(12, 1),
                scrollable(edits)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(2).scroller_width(2)
                    ))
                    .width(Fill),
                container(
                    tool(
                        if running {
                            tr("STOP", "PARAR")
                        } else {
                            tr("SIMULATE", "SIMULAR")
                        },
                        if running { "stop" } else { "play" },
                        Msg::Toggle,
                        true
                    )
                    .width(118)
                )
                .id(container::Id::new("schematic-simulate"))
            ]
            .align_y(Center)
            .height(TOOLBAR_HEIGHT)
            .padding([3, 6])
            .spacing(4),
        )
        .width(Fill)
        .id(container::Id::new("schematic-toolbar"))
        .style(|t| container::Style::default().background(theme_surface(t, "toolbar")));
        let mut tools = Column::new().width(Fill);
        if !cfg!(target_os = "macos") {
            tools =
                tools.push(container(top).width(Fill).style(|t| {
                    container::Style::default().background(theme_surface(t, "toolbar"))
                }));
        }
        if !self.touch_mode {
            tools = tools.push(bar);
        }
        tools.push(Space::with_height(1)).into()
    }
    // This row switches editors, not the pages inside a schematic.
    fn workspace_bar(&self) -> Element<'_, Msg> {
        use workspaces::Kind::{Pcb, Schematic, Silicon};
        let scheme = self.appearance.scheme();
        let (bg, tab_bg, hover, accent, fg) = (
            scheme.color("toolbar"),
            scheme.color("panel"),
            scheme.color("panel_brd"),
            scheme.color("comp_sel"),
            scheme.color("text"),
        );
        let mut tabs = Row::new().align_y(Center).spacing(4);
        for &kind in self.workspace_tabs() {
            let (label, id, close_id) = match kind {
                Schematic => (
                    self.tr("Schematic", "Esquemático"),
                    "workspace-schematic",
                    "close-schematic",
                ),
                Pcb => ("PCB", "workspace-pcb", "close-pcb"),
                Silicon => (
                    self.tr("Microelectronics", "Microelectrónica"),
                    "workspace-silicon",
                    "close-silicon",
                ),
            };
            let selected = self.active_workspace() == Some(kind);
            let style = move |t: &Theme, status| button::Style {
                text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    t.extended_palette().background.strong.text
                } else {
                    fg
                },
                background: match status {
                    button::Status::Hovered | button::Status::Pressed => Some(hover.into()),
                    _ => None,
                },
                ..Default::default()
            };
            // Let the font and translation determine the width. The selected
            // outline, not a font change, distinguishes the active tab.
            let title = text(label)
                .size(13)
                .font(bold())
                .wrapping(text::Wrapping::None);
            let select = button(title)
                .padding([4, 9])
                .style(style)
                .on_press(Msg::WorkspaceSelect(kind));
            let close = button(text("×").size(14))
                .padding([3, 6])
                .style(style)
                .on_press(Msg::WorkspaceClose(kind));
            let tab = row![
                container(select).id(container::Id::new(id)),
                container(close).id(container::Id::new(close_id)),
            ]
            .align_y(Center);
            tabs = tabs.push(container(tab).style(move |_| {
                container::Style::default()
                    .background(if selected { tab_bg } else { bg })
                    .border(border(if selected { accent } else { hover }, 4.))
            }));
        }
        container(tabs)
            .id(container::Id::new("workspace-tabs"))
            .width(Fill)
            .height(WORKSPACE_BAR_HEIGHT)
            .align_y(Center)
            .padding([0, 6])
            .style(move |_| container::Style::default().background(bg))
            .into()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        if self.home {
            return self.home_view();
        }
        if let Some(s) = &self.pcb_setup {
            return column![self.workspace_bar(), self.footprint_view(s)].into();
        }
        if let Some(w) = &self.physical {
            // Reset transient widget focus/drag between two physical editors; their
            // documents, selections and cameras live in the workspace model.
            let editor = iced::widget::keyed::Column::new().push(
                w.mask,
                w.view_with_pcb_side(self.english, Some(self.appearance.scheme())),
            );
            return column![self.workspace_bar(), editor].into();
        }
        let tr = |en, es| self.tr(en, es);

        let mut tabs = Row::new().align_y(Center);
        for i in 0..self.sheet_count() {
            let label = self.sheet_label(i);
            let current = i == self.idx;
            let b = row![
                mouse_area(container(text(label).size(13)).padding([7, 10]))
                    .interaction(mouse::Interaction::Pointer)
                    .on_press(Msg::Tab(tabs::Action::Press(i)))
                    .on_enter(Msg::Tab(tabs::Action::Enter(i))),
                tiny("×", Msg::Tab(tabs::Action::Close(i)))
            ]
            .align_y(Center);
            let b = container(b).style(move |t| {
                container::Style::default().background(theme_surface(
                    t,
                    if current { "comp_body" } else { "panel" },
                ))
            });
            tabs = tabs.push(
                column![
                    b,
                    container(Space::new(Fill, 2)).style(move |t| container::Style::default()
                        .background(theme_surface(t, if current { "comp_sel" } else { "panel" })))
                ]
                .width(iced::Length::Shrink),
            );
        }
        tabs = tabs.push(tiny("+", Msg::AddSheet));
        let drawing: Element<'_, Msg> = match &self.bench {
            Some(b) => b.view(self),
            None => canvas(board::Board(self)).width(Fill).height(Fill).into(),
        };
        let mut center =
            column![
                container(scrollable(tabs).height(35).direction(
                    scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(3).scroller_width(3)
                    )
                ))
                .width(Fill)
                .id(container::Id::new("schematic-sheet-tabs"))
                .style(|t| container::Style::default().background(theme_surface(t, "panel"))),
                container(drawing)
                    .clip(true)
                    .id(container::Id::new("drawing"))
                    .width(Fill)
                    .height(Fill)
            ]
            .width(Fill);
        if let Some(r) = self
            .report
            .as_ref()
            .filter(|r| !self.probe_plot.open && r.rows.len() > 1 && self.requested.is_some())
        {
            let duration = match r.mode {
                Analysis::Transient(t) => t,
                _ => 0.,
            };
            let i = self
                .selected()
                .or_else(|| {
                    parts(self.sheet())
                        .iter()
                        .position(|c| matches!(kind(c), "MULTIMETER" | "OSC"))
                })
                .unwrap_or(0);
            let last = r.rows.len() - 1;
            let hz = r.mode.frequency(self.sample);
            let phase = self.phase && hz.is_some();
            let value = &r.rows[self.sample][i];
            let scope = kind(&parts(self.sheet())[i]) == "OSC";
            let b =
                scope && value.channel_b.is_some() && (self.channel_b || !value.has_difference());
            if scope || hz.is_some() {
                let mut controls = Row::new().align_y(Center).spacing(5).padding([2, 10]);
                if scope {
                    if value.has_difference() {
                        controls = controls.push(choice("A", Msg::ChannelB(false), !b));
                    }
                    if value.channel_b.is_some() {
                        controls = controls.push(choice("B", Msg::ChannelB(true), b));
                    }
                }
                if hz.is_some() {
                    controls = controls
                        .push(choice(
                            tr("Magnitude", "Magnitud"),
                            Msg::Phase(false),
                            !phase,
                        ))
                        .push(choice(tr("Phase", "Fase"), Msg::Phase(true), phase));
                }
                let units = value.channel(b).map_or_else(
                    || tr("Open input", "Entrada abierta").to_owned(),
                    |(v, p)| {
                        if hz.is_some() {
                            format!(
                                "{} RMS  ·  {}",
                                si(v, "V"),
                                p.map_or_else(|| "—".into(), |a| format!("{a:.2}°"))
                            )
                        } else {
                            si(v, "V")
                        }
                    },
                );
                center = center.push(controls.push(horizontal_space()).push(text(units).size(13)));
            }
            center = center
                .push(
                    canvas(Trace(r, i, self.sample, phase, b))
                        .width(Fill)
                        .height(135),
                )
                .push(
                    row![
                        text(format!(
                            "{}   {}",
                            name(&parts(self.sheet())[i]),
                            if r.rows[0][i].logic {
                                "bit"
                            } else if b {
                                "V3 − V4"
                            } else {
                                "V1 − V2"
                            }
                        ))
                        .size(12)
                        .style(|t| theme_label(t, "current")),
                        slider(0..=last as u32, self.sample as u32, |x| Msg::Sample(
                            x as usize
                        ))
                        .style(rail),
                        text(hz.map_or_else(
                            || si(duration * self.sample as f64 / last as f64, "s"),
                            |f| si(f, "Hz")
                        ))
                        .size(12)
                    ]
                    .spacing(10)
                    .align_y(Center)
                    .padding([4, 12]),
                );
        }
        let right = if self.advanced || self.settings {
            let mut items = column![
                row![
                    heading(if self.settings {
                        tr("SIMULATION", "SIMULACIÓN")
                    } else {
                        tr("COMPONENT", "COMPONENTE")
                    }),
                    horizontal_space(),
                    tiny("×", Msg::Dismiss)
                ]
                .align_y(Center)
            ]
            .spacing(7)
            .padding(9);
            if self.settings {
                items = items
                    .push(action(
                        tr("DC operating point", "Punto de operación CC"),
                        Msg::Run(Analysis::Dc),
                    ))
                    .push(heading(tr("FREQUENCY (Hz)", "FRECUENCIA (Hz)")))
                    .push(
                        number_input(
                            "60",
                            &self.frequency,
                            Step::engineering(1, 0).bounded(f64::MIN_POSITIVE, f64::MAX),
                            Msg::Frequency,
                        )
                        .style(field_style)
                        .size(13),
                    )
                    .push(action(
                        tr("AC analysis", "Análisis CA"),
                        Msg::Run(Analysis::Ac(parse_si(&self.frequency).unwrap_or(0.))),
                    ))
                    .push(heading(tr("START / STOP (Hz)", "INICIO / FIN (Hz)")))
                    .push(
                        row![
                            number_input(
                                "10",
                                &self.sweep_start,
                                Step::engineering(1, 0).bounded(f64::MIN_POSITIVE, f64::MAX),
                                Msg::SweepStart
                            )
                            .style(field_style)
                            .size(13),
                            number_input(
                                "100k",
                                &self.sweep_end,
                                Step::engineering(1, 0).bounded(f64::MIN_POSITIVE, f64::MAX),
                                Msg::SweepEnd
                            )
                            .style(field_style)
                            .size(13)
                        ]
                        .spacing(6),
                    )
                    .push(action(
                        tr("Logarithmic AC sweep", "Barrido CA logarítmico"),
                        Msg::Run(self.sweep_mode()),
                    ))
                    .push(heading(tr("DURATION (s)", "DURACIÓN (s)")))
                    .push(
                        number_input(
                            "20m",
                            &self.time,
                            Step::precision().bounded(f64::MIN_POSITIVE, f64::MAX),
                            Msg::Time,
                        )
                        .style(field_style)
                        .size(13),
                    )
                    .push(action(
                        tr("Transient", "Transitorio"),
                        Msg::Run(Analysis::Transient(parse_si(&self.time).unwrap_or(0.))),
                    ))
                    .push(action(tr("Export CSV…", "Exportar CSV…"), Msg::Export));
            } else {
                items = items.push(self.inspector());
            }
            container(items).width(276).height(Fill).into()
        } else {
            self.properties()
        };
        let right = if let Some(b) = &self.bench
            && !self.advanced
            && !self.settings
            && self.selected().is_none()
        {
            b.side(self)
        } else {
            right
        };
        let mut middle = row![self.libraries(), center].height(Fill);
        if self.bench.is_some()
            || !self.touch_mode
            || self.touch_inspector
            || self.advanced
            || self.settings
        {
            middle = middle
                .push(container(Space::new(3, Fill)).style(|t| {
                    container::Style::default().background(theme_surface(t, "panel_brd"))
                }))
                .push(right);
        }
        let status = match self.tool {
            Tool::Probe(q) => format!(
                "{} · {}",
                q.symbol(),
                tr(
                    "Click a pin or wire. Esc cancels.",
                    "Pulsa en un pin o cable. Esc cancela."
                )
            ),
            Tool::Wire => tr(
                "Wire  ·  Select both ends. Esc cancels.",
                "Cable  ·  Selecciona ambos extremos. Esc cancela.",
            )
            .to_owned(),
            Tool::Repeat => format!(
                "{}   ·   {}",
                kind(&self.shelf.template),
                tr(
                    "Click to place copies · Esc to finish",
                    "Clic para añadir copias · Esc para terminar"
                )
            ),
            Tool::Place(k) => format!("{k}   ·   {}", tr("Click to place", "Clic para colocar")),
            Tool::Pan => tr("Drag to pan", "Arrastra para desplazar").into(),
            Tool::Select => self.notice.clone(),
        };
        let status = row![
            text(status).size(12).style(move |t| text::Style {
                color: Some(if self.error {
                    RED
                } else {
                    theme_surface(t, "text_dim")
                })
            }),
            horizontal_space(),
            text(&self.title)
                .size(12)
                .style(|t| theme_label(t, "text_dim"))
        ]
        .align_y(Center)
        .padding([3, 6]);
        let mut layout = column![self.workspace_bar(), self.toolbar()];
        if !self.probe_plot.open || !self.probe_plot.expanded {
            layout = layout.push(middle);
        }
        if self.probe_plot.open {
            layout = layout.push(self.probe_plot_view());
        }
        if self.touch_mode {
            layout = layout.push(self.touch_toolbar());
        }
        let body = container(
            layout.push(
                container(status)
                    .id(container::Id::new("schematic-status"))
                    .width(Fill)
                    .style(|t| container::Style::default().background(theme_surface(t, "toolbar"))),
            ),
        )
        .style(|t| container::Style::default().background(theme_surface(t, "panel")))
        .height(Fill)
        .width(Fill);
        if let Some((key, x, y)) = self.menu {
            let mut items = Column::new().width(Fill).spacing(1);
            if key == "search" {
                items = items.push(
                    text_input(tr("Search", "Buscar"), &self.filter)
                        .on_input(Msg::Filter)
                        .style(field_style)
                        .size(13)
                        .padding(6),
                );
            }
            let mut options = Column::new().width(Fill);
            let list = self.menu_items(key);
            let size = list.len();
            for (label, msg) in list {
                let checked = self.menu_checked(&msg);
                let label = if matches!(msg, Msg::Menu("probes", ..)) {
                    format!("{label}   ›")
                } else {
                    label
                };
                options = options.push(choice(label, msg, checked).width(Fill).padding([7, 9]));
            }
            items = items.push(
                scrollable(options)
                    .direction(vertical())
                    .height(((size * 31) as f32).clamp(35., 435.)),
            );
            let popup = opaque(
                container(items)
                    .padding(4)
                    .width(235)
                    .id(container::Id::new("schematic-popup"))
                    .style(|t| {
                        panel(
                            theme_surface(t, "comp_body"),
                            theme_surface(t, "panel_brd"),
                            5.,
                        )
                    }),
            );
            return stack![
                body,
                opaque(
                    mouse_area(Space::new(Fill, Fill))
                        .on_press(Msg::Dismiss)
                        .on_right_press(Msg::Dismiss)
                ),
                column![Space::with_height(y), row![Space::with_width(x), popup]]
            ]
            .into();
        }
        body.into()
    }
}
struct Trace<'a>(&'a Report, usize, usize, bool, bool);
impl canvas::Program<Msg> for Trace<'_> {
    type State = bool;
    fn update(
        &self,
        dragging: &mut bool,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::Event::*;
        let canvas::Event::Mouse(event) = event else {
            return (Ignored, None);
        };
        match event {
            ButtonReleased(mouse::Button::Left) => {
                *dragging = false;
                return (Ignored, None);
            }
            ButtonPressed(mouse::Button::Left) if cursor.is_over(bounds) => *dragging = true,
            CursorMoved { .. } if *dragging => (),
            _ => return (Ignored, None),
        }
        if let Some(p) = cursor.position_in(bounds) {
            let fraction = ((p.x - 73.) / (bounds.width - 106.).max(1.)).clamp(0., 1.);
            return (
                Captured,
                Some(Msg::Sample(
                    (fraction * (self.0.rows.len() - 1) as f32).round() as usize,
                )),
            );
        }
        (Ignored, None)
    }
    fn draw(
        &self,
        _: &bool,
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, b.size());
        let Self(report, part, sample, phase, channel_b) = *self;
        let last = report.rows.len() - 1;
        let ac = report.mode.frequency(0).is_some();
        let digital = report.rows[0][part].logic;
        let values: Vec<_> = report
            .rows
            .iter()
            .map(|row| {
                let (v, angle) = row[part].channel(channel_b)?;
                if phase {
                    angle
                } else if ac {
                    (v > 0.).then(|| 20. * v.log10())
                } else {
                    Some(v)
                }
            })
            .collect();
        let mut hi = values
            .iter()
            .flatten()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let mut lo = values
            .iter()
            .flatten()
            .copied()
            .fold(f64::INFINITY, f64::min);
        if !hi.is_finite() {
            hi = 1.;
            lo = 0.;
        }
        if digital {
            hi = 1.;
            lo = 0.;
        }
        if (hi - lo) < 1e-10 * hi.abs().max(1.) {
            let margin = hi.abs().max(1.) * 0.05;
            hi += margin;
            lo -= margin;
        }
        let x = |i: usize| 73. + (b.width - 106.) * i as f32 / last as f32;
        let y = |v: f64| 12. + (b.height - 36.) * ((hi - v) / (hi - lo)) as f32;
        let grid = canvas::Stroke::default().with_color(EDGE);
        for i in 0..=4 {
            let v = hi - (hi - lo) * i as f64 / 4.;
            let p = Point::new(x(0), y(v));
            f.stroke(&canvas::Path::line(p, Point::new(x(last), p.y)), grid);
            if i % 2 == 0 {
                f.fill_text(canvas::Text {
                    content: if phase {
                        format!("{v:.1}°")
                    } else if ac {
                        format!("{v:.1} dBV")
                    } else {
                        si(v, if digital { "" } else { "V" })
                    },
                    position: Point::new(5., p.y - 7.),
                    color: MUTED,
                    size: 11.into(),
                    ..Default::default()
                });
            }
            let j = i * last / 4;
            let tick = match report.mode {
                Analysis::Transient(t) => si(t * j as f64 / last as f64, "s"),
                _ => si(report.mode.frequency(j).unwrap_or_default(), "Hz"),
            };
            f.stroke(
                &canvas::Path::line(Point::new(x(j), y(lo)), Point::new(x(j), y(hi))),
                grid,
            );
            f.fill_text(canvas::Text {
                content: tick,
                position: Point::new(x(j), b.height - 18.),
                horizontal_alignment: iced::alignment::Horizontal::Center,
                color: MUTED,
                size: 11.into(),
                ..Default::default()
            });
        }
        let trace = canvas::Path::new(|path| {
            let mut prev: Option<f64> = None;
            for (i, &v) in values.iter().enumerate() {
                if let Some(v) = v {
                    let p = Point::new(x(i), y(v));
                    if let Some(before) = prev
                        && (!phase || (before - v).abs() <= 180.)
                    {
                        if digital {
                            path.line_to(Point::new(x(i), y(before)));
                        }
                        path.line_to(p);
                    } else {
                        path.move_to(p);
                    }
                }
                prev = v;
            }
        });
        f.stroke(
            &trace,
            canvas::Stroke::default().with_color(PART).with_width(1.8),
        );
        f.stroke(
            &canvas::Path::line(Point::new(x(sample), y(hi)), Point::new(x(sample), y(lo))),
            canvas::Stroke::default().with_color(BLUE).with_width(1.4),
        );
        if let Some(v) = values[sample] {
            f.fill(
                &canvas::Path::circle(Point::new(x(sample), y(v)), 3.5),
                WHITE,
            );
        }
        vec![f.into_geometry()]
    }
}

pub(super) fn selector(
    t: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::{Status, Style};
    Style {
        text_color: theme_surface(t, "text"),
        placeholder_color: theme_surface(t, "text_dim"),
        handle_color: theme_surface(t, "comp_sel"),
        background: theme_surface(t, "toolbar").into(),
        border: border(
            if matches!(status, Status::Active) {
                theme_surface(t, "panel_brd")
            } else {
                theme_surface(t, "comp_sel")
            },
            3.,
        ),
    }
}
pub(super) fn check_style(
    t: &Theme,
    status: iced::widget::checkbox::Status,
) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::{Status, Style};
    Style {
        background: theme_surface(t, "comp_body").into(),
        icon_color: theme_surface(t, "text"),
        border: border(
            if matches!(status, Status::Hovered { .. }) {
                theme_surface(t, "comp_sel")
            } else {
                theme_surface(t, "panel_brd")
            },
            2.,
        ),
        text_color: Some(theme_surface(t, "text")),
    }
}

#[cfg(all(test, target_os = "macos"))]
mod numeric_controls_tests {
    use super::*;
    use iced::keyboard::{
        Event as KeyEvent, Key, Modifiers,
        key::{Named, NativeCode, Physical},
    };
    use iced_runtime::user_interface::{Cache, UserInterface};

    #[test]
    fn schematic_numeric_arrow_widget_steps_si_and_keeps_confirmation_and_undo() {
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../examples/light-divider.csin")).unwrap(),
            "numeric.csin".into(),
        );
        let resistor = parts(a.sheet())
            .iter()
            .position(|c| kind(c) == "R")
            .unwrap();
        a.edit()["components"][resistor]["value"] = json!(4700.);
        a.saved = a.doc.clone();
        let _ = a.update(Msg::Select(Some(Selection::Part(resistor))));
        let target = a.inspector_target().unwrap();
        let before = a.doc.clone();
        let key = |n: Named| {
            let key = Key::Named(n);
            iced::Event::Keyboard(KeyEvent::KeyPressed {
                key: key.clone(),
                modified_key: key,
                modifiers: Modifiers::empty(),
                text: None,
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: iced::keyboard::Location::Standard,
            })
        };
        let messages = {
            let part = &parts(a.sheet())[resistor];
            let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
                Font::with_name("Helvetica Neue"),
                14.into(),
            ));
            let mut ui = UserInterface::build(
                a.inline_property(target, Field::Value, part),
                Size::new(340., 70.),
                Cache::new(),
                &mut r,
            );
            let mut messages = Vec::new();
            let _ = ui.update(
                &[
                    iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                    key(Named::ArrowUp),
                    key(Named::Enter),
                ],
                mouse::Cursor::Available(Point::new(16., 8.)),
                &mut r,
                &mut iced_core::clipboard::Null,
                &mut messages,
            );
            messages
        };
        assert_eq!(messages.len(), 2, "{messages:?}");
        let mut messages = messages.into_iter();
        let draft = messages.next().unwrap();
        assert!(
            matches!(&draft,Msg::Inspector(InspectorEdit::Edit(_,Field::Value,s)) if s=="4.8k"),
            "{draft:?}"
        );
        let _ = a.update(draft);
        assert_eq!(a.doc, before);
        let _ = a.update(messages.next().unwrap());
        assert_eq!(value(&parts(a.sheet())[resistor]), 4800.);
        assert_eq!(a.undo.len(), 1);
        let _ = a.update(Msg::Undo);
        assert_eq!(a.doc, before);
    }
}
