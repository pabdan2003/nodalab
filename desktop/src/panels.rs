//! Modal property drafts and independent instrument windows.
mod analysis;
mod component;
mod hardware;
mod scope;
mod sensor;
use super::*;
use crate::acquisition::Capture;
use crate::number_input::{Step, input as number_input};
use crate::ui::{action, choice, field_style};
use iced::{
    Alignment::Center,
    Point, Rectangle, Renderer, mouse,
    widget::{
        Column, Row,
        canvas::{self, Frame, Path, Stroke},
        column, container, horizontal_space, pick_list, radio, row, scrollable, text, text_input,
    },
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub enum Event {
    Analysis(analysis::Command),
    Hardware(hardware::Command),
    HardwareReady,
    CaptureKey(&'static str),
    FrequencyUnit(f64),
    AutoScale,
    Scale(&'static str, f64),
    Cursors,
    CursorChannel(bool),
    MoveCursor(usize, f64),
    Arm,
    Hold,
    Clear,
    Edit(&'static str, String),
    Set(&'static str, Value),
    Apply,
    Close,
}
pub struct Panel {
    pub id: window::Id,
    pub sheet: usize,
    pub capture_key: Option<&'static str>,
    pub i: usize,
    pub name: String,
    pub kind: String,
    inputs: BTreeMap<&'static str, String>,
    choices: BTreeMap<&'static str, Value>,
    multiplier: f64,
    auto_scale: bool,
    cursors: bool,
    cursor_b: bool,
    positions: [f64; 2],
    hold: Option<(Arc<Report>, Arc<Value>, usize)>,
    latched: Option<(Arc<Report>, Arc<Value>, usize)>,
    armed_after: Option<f64>,
    scope_paused: bool,
    hold_after: Option<f64>,
    live_edit: Option<std::time::Instant>,
    analysis: Option<analysis::AnalysisPanel>,
    device: Option<Box<hardware::Device>>,
    hardware_form: Option<Box<hardware::Form>>,
    cleared: bool,
    error: String,
}
pub(crate) fn valid_value(c: &Value, n: f64) -> bool {
    n.is_finite()
        && if kind(c) == "FGEN" {
            (0. ..=1e6).contains(&n)
        } else if let Some((lo, hi)) = sensors::range(c) {
            (lo..=hi).contains(&n)
        } else if matches!(
            catalog::symbol(kind(c)),
            "R" | "C" | "L" | "POT" | "NMOS" | "PMOS" | "BJT_NPN" | "BJT_PNP"
        ) {
            n > 0.
        } else {
            true
        }
}
const POSITIVE: f64 = f64::from_bits(1);
fn ordinary_value_step(k: &str) -> Step {
    if matches!(
        catalog::symbol(k),
        "R" | "C" | "L" | "POT" | "NMOS" | "PMOS" | "BJT_NPN" | "BJT_PNP"
    ) {
        Step::precision().bounded(POSITIVE, f64::MAX)
    } else {
        Step::precision()
    }
}
pub(super) fn schematic_value_step(part: &Value) -> Step {
    if let Some((lo, hi)) = sensors::range(part) {
        sensor::sensor_spin(part, "value")
            .map(|(_, _, step)| sensor_step(step, lo, hi))
            .unwrap_or_else(|| Step::precision().bounded(lo, hi))
    } else {
        ordinary_value_step(kind(part))
    }
}
fn sensor_step(step: f64, lo: f64, hi: f64) -> Step {
    (if step == 0.01 {
        Step::physical(1, 2)
    } else {
        Step::physical(1, 0)
    })
    .bounded(lo, hi)
}
pub fn instrument(kind: &str) -> bool {
    matches!(kind, "FGEN" | "OSC" | "MULTIMETER")
}
pub(super) fn form_window(width: f32, height: f32) -> (window::Id, Task<Msg>) {
    let (id, open) = window::open(window::Settings {
        size: iced::Size::new(width, height),
        min_size: Some(iced::Size::new(width, height.min(420.))),
        position: window::Position::Centered,
        visible: !cfg!(target_os = "macos"),
        exit_on_close_request: false,
        ..Default::default()
    });
    #[cfg(target_os = "macos")]
    let task = open.then(|id| mac::present(id, true));
    #[cfg(not(target_os = "macos"))]
    let task = open.map(Msg::Focus);
    (id, task)
}
pub fn dismiss(id: window::Id) -> Task<Msg> {
    #[cfg(target_os = "macos")]
    {
        mac::dismiss(id)
    }
    #[cfg(not(target_os = "macos"))]
    {
        window::close(id)
    }
}
impl Panel {
    fn new(id: window::Id, sheet: usize, i: usize, c: &Value) -> Self {
        Self {
            id,
            sheet,
            capture_key: None,
            i,
            name: name(c).into(),
            kind: kind(c).into(),
            multiplier: match num(c, "frequency", 60.) {
                f if f >= 1e6 => 1e6,
                f if f >= 1e3 => 1e3,
                _ => 1.,
            },
            auto_scale: c["osc_v_div_a"].is_null() && c["osc_v_div_b"].is_null(),
            inputs: BTreeMap::new(),
            cursors: false,
            cursor_b: false,
            positions: [0.3, 0.7],
            hold: None,
            latched: None,
            armed_after: None,
            scope_paused: false,
            hold_after: None,
            live_edit: None,
            analysis: None,
            device: None,
            hardware_form: None,
            cleared: false,
            choices: BTreeMap::new(),
            error: String::new(),
        }
    }
    pub fn title(&self, a: &App) -> String {
        let title = match self.kind.as_str() {
            "FGEN" => a.tr("Function Generator", "Generador de funciones"),
            "OSC" => a.tr("Oscilloscope", "Osciloscopio"),
            "MULTIMETER" => a.tr("Multimeter", "Multímetro"),
            _ => a.tr("Properties", "Propiedades"),
        };
        if instrument(&self.kind) {
            format!("{title} — {}", self.name)
        } else {
            format!("{}  —  {title}", self.name)
        }
    }
    pub(crate) fn draft(&self, s: &Value) -> Result<Value, String> {
        let mut c = parts(s)[self.i].clone();
        for (&k, v) in &self.choices {
            if self.kind == keypad::KIND && keypad::set_binding(&mut c, k, v) {
                continue;
            }
            if v.is_null() {
                c.as_object_mut().unwrap().remove(k);
            } else {
                set_property(&mut c, k, v.clone());
            }
        }
        component::draft_transformer(&mut c, &self.inputs)?;
        for (&k, v) in &self.inputs {
            let v = v.trim();
            if matches!(k, "xfmr_primary" | "xfmr_secondary")
                || component::edit_terminal(&mut c, k, v)
            {
                continue;
            }
            if k == "name" {
                let reference = validate_reference(s, self.i, v).map_err(|error| match error {
                    ReferenceError::Empty => "Referencia vacía",
                    ReferenceError::Duplicate => "Referencia duplicada",
                    ReferenceError::Control => "La referencia contiene caracteres no visibles",
                })?;
                c[k] = json!(reference);
                continue;
            }
            if k.starts_with("node") || matches!(k, "dig_clk" | "dig_analog_node") {
                c[k] = json!(v);
                continue;
            }
            let mut n = parse_si(v).ok_or_else(|| format!("{k} · Valor inválido"))?;
            if k == "frequency" && self.kind == "FGEN" && v.replace(',', ".").parse::<f64>().is_ok()
            {
                n *= self.multiplier;
            }
            if !n.is_finite() {
                return Err(format!("{k} · Fuera de rango"));
            }
            if k == "fgen_duty" || k == "pot_wiper" {
                n /= 100.;
            }
            if sensors::is_generic(&self.kind) && sensor::edit(&mut c, k, n)? {
                continue;
            }
            let valid = match k {
                "frequency" | "osc_time_div" | "osc_v_div_a" | "osc_v_div_b" | "xfmr_ratio" => {
                    n > 0.
                }
                "dig_bits_adc" => n.fract() == 0. && (1.0..=24.0).contains(&n),
                "dig_vref" => (0.1..=100.).contains(&n),
                "dig_inputs" => n.fract() == 0. && (2.0..=32.0).contains(&n),
                "dig_bits" => n.fract() == 0. && (1.0..=32.0).contains(&n),
                "dig_tpd_ns" => n >= 0.,
                "osc_trig_position" => (0. ..=10.).contains(&n),
                "osc_trig_level" | "fgen_offset" => (-1e6..=1e6).contains(&n),
                "phase_deg" if matches!(self.kind.as_str(), "FGEN" | "VAC") => {
                    (-360. ..=360.).contains(&n)
                }
                "osc_pos_a" | "osc_pos_b" => (-4. ..=4.).contains(&n),
                "fgen_duty" => (0.01..=0.99).contains(&n),
                "pot_wiper" => (0.0..=1.).contains(&n),
                "value" => valid_value(&c, n),
                _ => true,
            };
            if !valid {
                return Err(format!("{k} · Fuera de rango"));
            }
            if k == "value" && self.kind == "FGEN" {
                c["ac_mode"] = json!("peak");
            }
            if k == "relay_activation_voltage" {
                n = n.max(0.);
            }
            c[k] = if matches!(k, "dig_inputs" | "dig_bits" | "dig_bits_adc") {
                json!(n as u32)
            } else {
                json!(n)
            };
        }
        if sensors::is_generic(&self.kind) {
            sensor::finish_draft(&mut c);
        }
        if self.kind == "OSC" && self.auto_scale {
            for k in ["osc_v_div_a", "osc_v_div_b"] {
                c.as_object_mut().unwrap().remove(k);
            }
        }
        Ok(c)
    }
    pub(super) fn display_report<'a>(&'a self, a: &'a App) -> Option<&'a Arc<Report>> {
        if self.cleared || self.device.is_some() {
            return None;
        }
        self.hold
            .as_ref()
            .or(self.latched.as_ref())
            .map(|h| &h.0)
            .or_else(|| (!self.scope_paused).then_some(a.report.as_ref()).flatten())
            .filter(|r| matches!(r.mode, Analysis::Transient(_)))
    }
    fn capture(&self, a: &App, d: &Value) -> Capture {
        if let Some(hw) = &self.device {
            return hw.screen.capture(d);
        }
        Capture::scope_after(
            d,
            self.display_report(a).map(AsRef::as_ref),
            self.i,
            self.captured_sheet(a),
            self.auto_scale,
            if self.scope_paused {
                self.hold_after
            } else {
                self.armed_after
            },
        )
    }
    fn captured_sheet<'a>(&'a self, a: &'a App) -> &'a Value {
        self.hold
            .as_ref()
            .or(self.latched.as_ref())
            .map_or_else(|| a.sheet(), |(_, doc, index)| sheet(doc, *index))
    }
    fn input<'a>(
        &self,
        k: &'static str,
        label: impl Into<String>,
        default: impl ToString,
    ) -> Element<'a, Msg> {
        self.input_with_step(k, label, default, self.field_step(k))
    }
    fn field_step(&self, k: &str) -> Option<Step> {
        let enc = Step::engineering(1, 0);
        let signed_volts = Step::physical(1, 0).bounded(-1e6, 1e6);
        Some(match (self.kind.as_str(), k) {
            ("FGEN", "frequency") => enc
                .in_unit(self.multiplier)
                .bounded(POSITIVE, 1e6 * self.multiplier),
            ("FGEN", "value") => Step::physical(1, 0).bounded(0., 1e6),
            (_, "value") => ordinary_value_step(&self.kind),
            (_, "fgen_offset" | "osc_trig_level") => signed_volts,
            (_, "fgen_duty") => Step::localized(1, 0).bounded(1., 99.),
            (_, "phase_deg") => Step::localized(1, 0).bounded(-360., 360.),
            (_, "z_phase") => Step::localized(1, 0),
            (_, "osc_pos_a" | "osc_pos_b") => Step::localized(1, 1).bounded(-4., 4.),
            (_, "osc_trig_position") => Step::localized(5, 1).bounded(0., 10.),
            (_, "osc_time_div" | "osc_v_div_a" | "osc_v_div_b") => {
                Step::precision().bounded(POSITIVE, f64::MAX)
            }
            (_, "frequency" | "xfmr_ratio") => enc.bounded(POSITIVE, f64::MAX),
            (_, "xfmr_primary" | "xfmr_secondary") => Step::physical(1, 0).bounded(1e-6, 1e9),
            (_, "xfmr_imax") => Step::physical(1, 2),
            (_, "relay_activation_voltage") => Step::physical(1, 1).bounded(0., f64::MAX),
            (_, "dig_inputs") => Step::integer(2, 32),
            (_, "dig_bits") => Step::integer(1, 32),
            (_, "dig_bits_adc") => Step::integer(1, 24),
            (_, "dig_tpd_ns") => Step::physical(1, 0).bounded(0., f64::MAX),
            (_, "dig_vref") => Step::physical(1, 1).bounded(0.1, 100.),
            (_, "pot_wiper") => Step::localized(1, 0).bounded(0., 100.),
            (_, "z_mag" | "z_real" | "z_imag") => Step::precision(),
            _ => return None,
        })
    }
    fn input_with_step<'a>(
        &self,
        k: &'static str,
        label: impl Into<String>,
        default: impl ToString,
        step: Option<Step>,
    ) -> Element<'a, Msg> {
        let id = self.id;
        let value = self
            .inputs
            .get(k)
            .cloned()
            .unwrap_or_else(|| default.to_string());
        let value = if matches!(self.kind.as_str(), "FGEN" | "OSC")
            && !self.inputs.contains_key(k)
            && let Ok(n) = value.parse::<f64>()
        {
            let decimals = if self.kind == "OSC" {
                match k {
                    "osc_trig_position" => 1,
                    "osc_trig_level" => 3,
                    _ => 2,
                }
            } else if matches!(k, "frequency" | "value" | "fgen_offset") {
                3
            } else {
                1
            };
            let padded = format!("{n:.decimals$}");
            if padded.parse::<f64>() == Ok(n) {
                padded
            } else {
                value
            }
        } else if k == "value"
            && !instrument(&self.kind)
            && !sensors::is_generic(&self.kind)
            && !self.inputs.contains_key(k)
            && let Ok(n) = value.parse::<f64>()
        {
            let short = si(n, "").replace(' ', "");
            if parse_si(&short) == Some(n) {
                short
            } else {
                value
            }
        } else {
            value
        };
        let edit = move |s| Msg::Panel(id, Event::Edit(k, s));
        let field: Element<'a, Msg> = if let Some(step) = step {
            number_input("", &value, step, edit)
                .padding([4, 6])
                .size(13)
                .style(field_style)
                .on_submit(Msg::Panel(id, Event::Apply))
                .into()
        } else {
            let plain = text_input("", &value)
                .padding([4, 6])
                .size(13)
                .style(field_style);
            if k == "inactive" {
                plain.into()
            } else {
                plain
                    .on_input(edit)
                    .on_submit(Msg::Panel(id, Event::Apply))
                    .into()
            }
        };
        let input: Element<Msg> = if matches!(self.kind.as_str(), "FGEN" | "OSC") && k != "inactive"
        {
            let (step, low, high) = match k {
                "osc_pos_a" | "osc_pos_b" => (0.1, -4., 4.),
                "osc_trig_position" => (0.5, 0., 10.),
                "fgen_duty" => (1., 1., 99.),
                "frequency" => (1., 0.001, 1e6),
                "value" => (1., 0., 1e6),
                "phase_deg" => (1., -360., 360.),
                _ => (1., -1e6, 1e6),
            };
            let spin = |sign: f64, s: &'static str| {
                let v = parse_si(&value).unwrap_or(0.);
                let v = if k == "frequency" && value.parse::<f64>().is_err() {
                    v / self.multiplier
                } else {
                    v
                };
                let next = ((v + sign * step).clamp(low, high) * 1e6).round() / 1e6;
                arrow(s, Msg::Panel(id, Event::Edit(k, next.to_string())))
            };
            row![field, column![spin(1., "up"), spin(-1., "down")]]
                .align_y(Center)
                .into()
        } else {
            field
        };
        row![
            text(label.into())
                .width(match self.kind.as_str() {
                    "OSC" => 85.,
                    "FGEN" => 115.,
                    "R" | "C" | "L" | "V" | "I" => 116.,
                    _ => 176.,
                })
                .size(12),
            input
        ]
        .align_y(Center)
        .into()
    }
    fn body<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |x, y| a.tr(x, y);
        let id = self.id;
        let c = &parts(a.sheet())[self.i];
        let draft = self.draft(a.sheet()).unwrap_or_else(|_| c.clone());
        let d = &draft;
        let set = |k, v| Msg::Panel(id, Event::Set(k, v));
        let mut fields = Column::new().spacing(if instrument(&self.kind) { 8 } else { 11 });
        let kind = self.kind.as_str();
        match kind {
            "FGEN" => {
                let invalid = self.draft(a.sheet()).is_err();
                let pending = c != d || invalid;
                let mut capture =
                    Capture::generator(c, a.report.as_deref().filter(|_| !pending), self.i);
                let status = if invalid {
                    t("Check parameters", "Revisa los parámetros").into()
                } else if let Some((lo, hi)) = capture.channels[0].range() {
                    format!(
                        "V(+) − V(−)   {} … {}    {}/div",
                        si(lo, "V"),
                        si(hi, "V"),
                        si(capture.time_div, "s")
                    )
                } else {
                    capture = Capture::generator_preview(d);
                    format!(
                        "{} · {}",
                        t("Preview", "Vista previa"),
                        si(num(d, "frequency", 60.), "Hz")
                    )
                };
                let mut waves = Row::new().spacing(10);
                let current = match string(d, "fgen_waveform") {
                    "square" => "square",
                    "triangle" => "triangle",
                    _ => "sin",
                };
                for (k, label) in [
                    ("sin", t("Sine", "Seno")),
                    ("square", t("Square", "Cuadrada")),
                    ("triangle", t("Triangle", "Triangular")),
                ] {
                    let select = move |v| Msg::Panel(id, Event::Set("fgen_waveform", json!(v)));
                    waves = waves.push(
                        row![
                            radio("", k, Some(current), select)
                                .style(|_, _| iced::widget::radio::Style {
                                    background: INK.into(),
                                    dot_color: WIRE,
                                    border_width: 1.,
                                    border_color: EDGE,
                                    text_color: Some(WHITE),
                                })
                                .size(15)
                                .spacing(0)
                                .text_size(12),
                            iced::widget::mouse_area(
                                row![
                                    canvas::Canvas::new(ui::Icon(k)).width(18).height(16),
                                    text(label).size(12)
                                ]
                                .spacing(4)
                                .align_y(Center)
                            )
                            .on_press(select(k))
                            .interaction(mouse::Interaction::Pointer)
                        ]
                        .spacing(4)
                        .align_y(Center),
                    );
                }
                let freq = row![
                    self.input(
                        "frequency",
                        t("Frequency", "Frecuencia"),
                        num(c, "frequency", 60.) / self.multiplier
                    ),
                    pick_list(
                        ["Hz", "kHz", "MHz"],
                        Some(if self.multiplier == 1. {
                            "Hz"
                        } else if self.multiplier == 1e3 {
                            "kHz"
                        } else {
                            "MHz"
                        }),
                        move |v| Msg::Panel(
                            id,
                            Event::FrequencyUnit(match v {
                                "MHz" => 1e6,
                                "kHz" => 1e3,
                                _ => 1.,
                            })
                        )
                    )
                    .style(ui::selector)
                    .padding([4, 6])
                    .text_size(12)
                ]
                .spacing(6)
                .align_y(Center);
                let parameters = column![
                    freq,
                    self.input(
                        "value",
                        t("Amplitude (Vp)", "Amplitud (Vp)"),
                        sim::source_peak(c)
                    ),
                    self.input(
                        "fgen_offset",
                        t("DC offset (V)", "Offset CC (V)"),
                        num(c, "fgen_offset", 0.)
                    ),
                    self.input(
                        if current == "square" {
                            "fgen_duty"
                        } else {
                            "inactive"
                        },
                        t("Duty cycle (%)", "Ciclo de trabajo (%)"),
                        num(d, "fgen_duty", 0.5) * 100.
                    ),
                    self.input(
                        "phase_deg",
                        t("Initial phase (°)", "Fase inicial (°)"),
                        num(c, "phase_deg", 0.)
                    )
                ]
                .spacing(8);
                fields = fields
                    .push(
                        canvas::Canvas::new(Screen {
                            capture,
                            generator: true,
                            legend: String::new(),
                            cursors: None,
                            trigger: None,
                        })
                        .width(Fill)
                        .height(103),
                    )
                    .push(text(status).size(11).color(MUTED))
                    .push(group(t("Waveform", "Forma de onda"), waves))
                    .push(group(t("Parameters", "Parámetros"), parameters));
            }
            "OSC" => return self.scope_view(a, d),
            "KEYPAD4X4" => {
                let mut grid = Column::new().spacing(6);
                for r in 0..4 {
                    let mut line = Row::new().spacing(8);
                    for i in r * 4..r * 4 + 4 {
                        let field = keypad::FIELDS[i];
                        let current = keypad::binding(d, i);
                        let waiting = self.capture_key == Some(field);
                        let prompt = if waiting {
                            t("Press a key…", "Pulsa una tecla…")
                        } else if current.is_empty() {
                            "—"
                        } else {
                            current
                        };
                        line = line.push(
                            row![
                                text(keypad::LABELS[i]).size(12).width(17),
                                choice(prompt, Msg::Panel(id, Event::CaptureKey(field)), waiting)
                                    .padding([5, 4])
                                    .width(Fill),
                                action("×", set(field, json!(""))).padding([4, 5])
                            ]
                            .align_y(Center)
                            .spacing(2)
                            .width(Fill),
                        );
                    }
                    grid = grid.push(line);
                }
                return column![
                    self.input("name", t("Name", "Nombre"), name(c)),
                    group(t("Button keys", "Teclas de los botones"), grid),
                    text(t(
                        "Click a mapping and press its new key. × clears the assignment.",
                        "Hacé clic en una asignación y pulsá la tecla nueva. × borra la asignación."
                    ))
                    .size(11)
                    .color(MUTED),
                    text(&self.error).size(12).color(RED),
                    row![
                        horizontal_space(),
                        choice(t("OK", "Aceptar"), Msg::Panel(id, Event::Apply), true),
                        action(t("Cancel", "Cancelar"), Msg::Panel(id, Event::Close))
                    ]
                    .spacing(8)
                ]
                .padding(10)
                .spacing(8)
                .into();
            }
            "MULTIMETER" => {
                let qty = match string(d, "meter_quantity") {
                    "OHM" => "OHM",
                    "A" => "A",
                    _ => "V",
                };
                let ac = d["meter_coupling"] == "AC";
                let read = if c == d {
                    a.meter_display(self.i, true)
                } else {
                    None
                };
                use crate::ui::meter_button;
                let mut quantity = Row::new().spacing(8);
                for (key, label) in [("V", "V"), ("A", "A"), ("OHM", "Ω")] {
                    quantity = quantity.push(
                        meter_button(label, set("meter_quantity", json!(key)), qty == key)
                            .width(Fill)
                            .padding([8, 14]),
                    );
                }
                let mut coupling = Row::new().spacing(8);
                for key in ["DC", "AC"] {
                    let msg = set("meter_coupling", json!(key));
                    coupling = coupling.push(
                        meter_button(key, msg.clone(), (key == "AC") == ac)
                            .on_press_maybe((qty != "OHM").then_some(msg))
                            .width(Fill)
                            .padding([8, 14]),
                    );
                }
                let scheme = a.appearance.scheme();
                let hint = t(
                    "Connect the + (red) and − (black) probes to the nodes to measure.\nV → parallel · A → series · Ω → unpowered circuit.",
                    "Conecta las puntas + (roja) y − (negra) a los nodos a medir.\nV en paralelo · A en serie · Ω sin alimentación.",
                );
                let digits = read.as_ref().map_or(0, |s| s.chars().count());
                fields = fields
                    .push(
                        container(
                            text(read.unwrap_or_else(|| "— — —".into()))
                                .font(iced::Font {
                                    weight: iced::font::Weight::Bold,
                                    ..iced::Font::MONOSPACE
                                })
                                .size(if digits == 0 {
                                    34.
                                } else {
                                    (259. / digits as f32).min(25.)
                                })
                                .color(scheme.color("current")),
                        )
                        .center_x(Fill)
                        .center_y(72)
                        .style(move |_| {
                            container::Style::default()
                                .background(scheme.color("bg"))
                                .border(iced::Border {
                                    width: 2.,
                                    color: scheme.color("panel_brd"),
                                    radius: 6.into(),
                                })
                        }),
                    )
                    .push(group(t("Measure", "Medir"), quantity))
                    .push(group(t("Coupling", "Acoplamiento"), coupling))
                    .push(text(hint).size(11).shaping(text::Shaping::Advanced));
            }
            _ => {
                fields = fields.push(self.input("name", t("Name", "Nombre"), name(c)));
                let keys: &[(&str, &str)] = match kind {
                    "SPST" | "SPDT" | "DPDT" => {
                        &[("switch_key", t("Toggle key", "Tecla de cambio"))]
                    }
                    "SPDT3" => &[
                        ("switch_on1_key", "ON 1"),
                        ("switch_off_key", "OFF"),
                        ("switch_on2_key", "ON 2"),
                    ],
                    _ => &[],
                };
                for &(key, label) in keys {
                    let current = string(d, key).to_owned();
                    let active = self.capture_key == Some(key);
                    let entry = choice(
                        if active {
                            t("Press a key…", "Pulsa una tecla…")
                        } else if current.is_empty() {
                            t("Unassigned", "Sin asignar")
                        } else {
                            &current
                        },
                        Msg::Panel(id, Event::CaptureKey(key)),
                        active,
                    )
                    .width(Fill);
                    let entry = row![
                        entry,
                        action(
                            t("Clear", "Quitar"),
                            Msg::Panel(id, Event::Set(key, json!("")))
                        )
                    ]
                    .spacing(4);
                    fields =
                        fields.push(row![text(label).size(12).width(136), entry].align_y(Center));
                }
                if sensors::is_generic(kind) {
                    fields = fields.push(self.sensor_form(a, d));
                } else if component::fixed_model(kind) {
                    fields = fields.push(
                        row![
                            text(t("Model", "Modelo")).width(176).size(12),
                            text(kind).size(13)
                        ]
                        .align_y(Center),
                    );
                } else if !matches!(
                    kind,
                    "GND"
                        | "NODE"
                        | "Z"
                        | "IC555"
                        | "SPST"
                        | "SPDT"
                        | "DPDT"
                        | "SPDT3"
                        | "XFMR"
                        | "XFMR_CT"
                ) && !logic::digital(kind)
                    && !logic::converter(kind)
                {
                    fields = fields.push(
                        self.input(
                            "value",
                            match kind {
                                "LED" => {
                                    t("Value (unused — Vf by color)", "Valor (Vf según color)")
                                        .to_owned()
                                }
                                "R" => t("Resistance (Ω)", "Resistencia (Ω)").to_owned(),
                                "RELAY" => {
                                    t("Coil resistance (Ω)", "Resistencia de bobina (Ω)").into()
                                }
                                "C" => t("Capacitance (F)", "Capacitancia (F)").to_owned(),
                                "L" => t("Inductance (H)", "Inductancia (H)").to_owned(),
                                "V" | "VAC" => t("Voltage (V)", "Voltaje (V)").to_owned(),
                                "I" => t("Current (A)", "Corriente (A)").to_owned(),
                                "LDR" => t("Illuminance (lx)", "Iluminancia (lx)").to_owned(),
                                _ if catalog::model(kind)["TEMPERATURE_RANGES"].is_array() => {
                                    t("Temperature (°C)", "Temperatura (°C)").to_owned()
                                }
                                _ => catalog::labels()["values"][kind]
                                    .as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| {
                                        format!("{} ({})", t("Value", "Valor"), string(c, "unit"))
                                    }),
                            },
                            value(c),
                        ),
                    );
                }
                if logic::digital(kind) && !matches!(kind, "CLK" | "LOGIC_STATE") {
                    if matches!(kind, "AND" | "NAND" | "OR" | "NOR" | "XOR") {
                        fields = fields.push(self.input(
                            "dig_inputs",
                            t("Inputs", "Entradas"),
                            num(c, "dig_inputs", 2.),
                        ));
                    }
                    if kind == "COUNTER" {
                        fields =
                            fields.push(self.input("dig_bits", "Bits", num(c, "dig_bits", 1.)));
                    }
                    if matches!(kind, "DFF" | "TFF" | "JKFF" | "SRFF" | "COUNTER") {
                        fields = fields.push(self.input(
                            "dig_clk",
                            t("Clock net", "Red de reloj"),
                            c["dig_clk"].as_str().unwrap_or("CLK"),
                        ));
                    }
                    fields = fields.push(self.input(
                        "dig_tpd_ns",
                        t("Delay (ns)", "Retardo (ns)"),
                        num(c, "dig_tpd_ns", 1.),
                    ));
                    if matches!(kind, "AND" | "NAND" | "OR" | "NOR" | "XOR" | "NOT") {
                        let n = pins(d).len() - 1;
                        let mut flags = list(d, "dig_input_neg").to_vec();
                        flags.resize(n, json!(false));
                        for i in 0..n {
                            let mut next = flags.clone();
                            next[i] = json!(flags[i] != true);
                            fields = fields.push(choice(
                                format!("{} {}", t("Invert input", "Invertir entrada"), i + 1),
                                set("dig_input_neg", json!(next)),
                                flags[i] == true,
                            ));
                        }
                    }
                }
                if kind == "Z" {
                    let polar = d["z_mode"] == "phasor";
                    fields = fields.push(
                        row![
                            choice("R + jX", set("z_mode", json!("rect")), !polar),
                            choice(t("Phasor", "Fasor"), set("z_mode", json!("phasor")), polar)
                        ]
                        .spacing(7),
                    );
                    if polar {
                        fields = fields
                            .push(self.input("z_mag", "|Z| (Ω)", num(c, "z_mag", 1.)))
                            .push(self.input(
                                "z_phase",
                                t("Phase (°)", "Fase (°)"),
                                num(c, "z_phase", 0.),
                            ));
                    } else {
                        fields = fields
                            .push(self.input("z_real", "R (Ω)", num(c, "z_real", 100.)))
                            .push(self.input("z_imag", "X (Ω)", num(c, "z_imag", 0.)));
                    }
                }
                if matches!(kind, "VAC" | "CLK") {
                    fields = fields.push(self.input(
                        "frequency",
                        t("Frequency (Hz)", "Frecuencia (Hz)"),
                        num(c, "frequency", 60.),
                    ));
                }
                if kind == "VAC" {
                    let peak = t("Peak", "Pico");
                    fields = fields.push(
                        row![
                            text(t("Amplitude mode", "Amplitud")).size(12).width(176),
                            pick_list(
                                ["RMS", peak],
                                Some(if sim::rms_mode(d) { "RMS" } else { peak }),
                                move |v| Msg::Panel(
                                    id,
                                    Event::Set(
                                        "ac_mode",
                                        json!(if v == "RMS" { "rms" } else { "peak" })
                                    )
                                )
                            )
                            .style(ui::selector)
                            .text_size(12)
                            .width(Fill)
                        ]
                        .align_y(Center),
                    );
                    fields = fields.push(self.input(
                        "phase_deg",
                        t("Phase (°)", "Fase (°)"),
                        num(c, "phase_deg", 0.),
                    ));
                }
                if kind == "POT" {
                    fields = fields.push(self.input(
                        "pot_wiper",
                        t("Wiper (%)", "Cursor (%)"),
                        num(c, "pot_wiper", 0.5) * 100.,
                    ));
                }
                fields = self.component_fields(a, c, d, fields);
                if kind != "IC555" && !logic::digital(kind) && !logic::converter(kind) {
                    let mut keys = ["node1", "node2", "node3", "node4", "node5", "node6"];
                    let source = matches!(kind, "V" | "VAC" | "I");
                    if source {
                        keys.swap(0, 1);
                    }
                    for (j, key) in keys.into_iter().take(pins(c).len()).enumerate() {
                        let label = if source {
                            if j == 0 {
                                t("Node +", "Nodo +")
                            } else {
                                t("Node −", "Nodo −")
                            }
                        } else {
                            match catalog::labels()["nodes"][kind][j].as_str() {
                                Some("Anode (A)") => t("Anode (A)", "Ánodo (A)"),
                                Some("Cathode (K)") => t("Cathode (K)", "Cátodo (K)"),
                                Some("Node 1") => t("Node 1", "Nodo 1"),
                                Some("Node 2") => t("Node 2", "Nodo 2"),
                                Some(v) => v,
                                None => {
                                    if j == 0 {
                                        t("Node +", "Nodo +")
                                    } else {
                                        t("Node −", "Nodo −")
                                    }
                                }
                            }
                        };
                        fields = fields.push(self.input(key, label, string(c, key)));
                    }
                }
                if kind == "LED" {
                    let keys = ["red", "green", "blue", "yellow", "white", "orange"];
                    let colors = if a.english {
                        keys
                    } else {
                        ["rojo", "verde", "azul", "amarillo", "blanco", "naranja"]
                    };
                    let selected = keys
                        .iter()
                        .position(|k| d["led_color"] == *k)
                        .unwrap_or_default();
                    fields = fields.push(
                        row![
                            text(t("LED color", "Color del LED")).width(176).size(12),
                            pick_list(colors, Some(colors[selected]), move |v| {
                                let n = colors.iter().position(|x| *x == v).unwrap_or_default();
                                Msg::Panel(id, Event::Set("led_color", json!(keys[n])))
                            })
                            .style(ui::selector)
                            .text_size(13)
                            .padding([4, 6])
                            .width(Fill)
                        ]
                        .align_y(Center),
                    );
                }
                let mut dialog = column![scrollable(fields.padding([0, 4])).height(Fill)];
                if !self.error.is_empty() {
                    dialog = dialog.push(text(&self.error).size(12).color(RED));
                }
                return dialog
                    .push(
                        row![
                            horizontal_space(),
                            choice(t("OK", "Aceptar"), Msg::Panel(id, Event::Apply), true),
                            action(t("Cancel", "Cancelar"), Msg::Panel(id, Event::Close))
                        ]
                        .spacing(8),
                    )
                    .padding(10)
                    .spacing(6)
                    .into();
            }
        }
        let controls = row![
            horizontal_space(),
            choice(t("Close", "Cerrar"), Msg::Panel(id, Event::Close), true)
        ];
        let error = if !self.error.is_empty() {
            self.error.as_str()
        } else if a.error {
            a.notice.as_str()
        } else {
            ""
        };
        column![
            text(format!("{} — {}", self.name, t("Multimeter", "Multímetro")))
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::MONOSPACE
                })
                .size(13),
            scrollable(fields).height(Fill),
        ]
        .push_maybe((!error.is_empty()).then(|| text(error).size(13).color(RED)))
        .push(controls)
        .padding(10)
        .spacing(6)
        .into()
    }
}
pub(crate) const YELLOW: Color = rgb(0xffdc46);
pub(crate) const CYAN: Color = rgb(0x50c8ff);
pub(super) fn group<'a>(
    title: &'static str,
    body: impl Into<Element<'a, Msg>>,
) -> Element<'a, Msg> {
    column![
        text(title).size(12),
        container(body)
            .padding([6, 9])
            .width(Fill)
            .style(|_| container::Style::default()
                .background(INK)
                .border(iced::Border {
                    color: EDGE,
                    width: 1.,
                    radius: 4.into()
                }))
    ]
    .spacing(3)
    .into()
}
struct Screen {
    capture: Capture,
    generator: bool,
    legend: String,
    cursors: Option<(window::Id, [f64; 2])>,
    trigger: Option<(f64, f64, usize)>,
}
impl canvas::Program<Msg> for Screen {
    type State = Option<usize>;
    fn update(
        &self,
        state: &mut Self::State,
        event: canvas::Event,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        let Some((id, positions)) = self.cursors else {
            *state = None;
            return (Ignored, None);
        };
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.take().is_some() =>
            {
                return (Captured, None);
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_in(b) else {
                    return (Ignored, None);
                };
                let x = (p.x / b.width) as f64;
                *state = Some(usize::from(
                    (x - positions[1]).abs() < (x - positions[0]).abs(),
                ));
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.is_some() => (),
            _ => return (Ignored, None),
        }
        let Some(point) = cursor.position() else {
            return (Ignored, None);
        };
        let frac = ((point.x - b.x) / b.width).clamp(0., 1.) as f64;
        (
            Captured,
            Some(Msg::Panel(id, Event::MoveCursor(state.unwrap(), frac))),
        )
    }
    fn mouse_interaction(
        &self,
        _: &Self::State,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.cursors.is_some() && c.is_over(b) {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, b.size());
        f.fill_rectangle(
            Point::ORIGIN,
            b.size(),
            if self.generator { BODY } else { rgb(0x0f1912) },
        );
        for (n, vertical) in [(10, true), (8, false)] {
            for i in 0..=n {
                if self.generator && (vertical || i * 2 != n) {
                    continue;
                }
                let x = b.width * i as f32 / n as f32;
                let y = b.height * i as f32 / n as f32;
                let (start, end) = if vertical {
                    (Point::new(x, 0.), Point::new(x, b.height))
                } else {
                    (Point::new(0., y), Point::new(b.width, y))
                };
                let axis = Stroke::default().with_color(rgb(0x6e8c78));
                let stroke = if self.generator {
                    Stroke::default().with_color(rgb(0x475552))
                } else if i == 0 || i == n || i * 2 == n {
                    axis
                } else {
                    let mid = Point::new(b.width / 2., b.height / 2.);
                    let (a, z) = if vertical {
                        (Point::new(x, mid.y - 3.), Point::new(x, mid.y + 3.))
                    } else {
                        (Point::new(mid.x - 3., y), Point::new(mid.x + 3., y))
                    };
                    f.stroke(&Path::line(a, z), axis);
                    let mut dotted = Stroke::default().with_color(rgb(0x3c5046));
                    dotted.line_dash.segments = &[1., 2.];
                    dotted
                };
                f.stroke(&Path::line(start, end), stroke);
            }
        }
        for (channel, color) in self
            .capture
            .channels
            .iter()
            .zip([if self.generator { PART } else { YELLOW }, CYAN])
        {
            if channel.points.len() < 2 {
                continue;
            }
            let path = Path::new(|p| {
                for (i, (x, y)) in channel.divisions().enumerate() {
                    let q = Point::new(
                        x as f32 * b.width,
                        (0.5 - y.clamp(-100., 100.) as f32 / 8.) * b.height,
                    );
                    if i == 0 {
                        p.move_to(q);
                    } else {
                        p.line_to(q);
                    }
                }
            });
            f.stroke(&path, Stroke::default().with_color(color).with_width(1.7));
        }
        if !self.generator {
            let label = |f: &mut Frame, x, y, content: String, color| {
                f.fill_text(canvas::Text {
                    content,
                    position: Point::new(x, y),
                    font: iced::Font::MONOSPACE,
                    size: 11.into(),
                    color,
                    ..Default::default()
                })
            };
            label(&mut f, 12., 3., self.legend.clone(), rgb(0xc4d7c7));
            if let Some((position, level, ch)) = self.trigger {
                let x = b.width * position as f32;
                let trace = &self.capture.channels[ch];
                let y = b.height
                    * (0.5 - (level / trace.scale.max(1e-15) + trace.position) as f32 / 8.);
                for points in [
                    [(x - 5., 0.), (x + 5., 0.), (x, 7.)],
                    [(0., y - 5.), (0., y + 5.), (7., y)],
                ] {
                    f.fill(
                        &Path::new(|p| {
                            p.move_to(points[0].into());
                            p.line_to(points[1].into());
                            p.line_to(points[2].into());
                            p.close();
                        }),
                        rgb(0xe69137),
                    );
                }
            }
            if let Some((_, positions)) = self.cursors {
                for (j, pos) in positions.into_iter().enumerate() {
                    let x = pos as f32 * b.width;
                    f.stroke(
                        &Path::line(Point::new(x, 0.), Point::new(x, b.height)),
                        Stroke::default().with_color(WHITE),
                    );
                    label(
                        &mut f,
                        (x + 4.).min(b.width - 22.),
                        b.height - 19.,
                        format!("T{}", j + 1),
                        WHITE,
                    );
                }
            }
        }
        vec![f.into_geometry()]
    }
}
impl App {
    pub fn window_view(&self, id: window::Id) -> Element<'_, Msg> {
        if let Some(view) = self.pcb_model_view(id) {
            return view;
        }
        if let Some(view) = self.pcb3d_view(id) {
            return view;
        }
        if Some(id) == self.settings_window {
            return self.preferences_view();
        }
        if let Some(panel) = self.hardware_owner(id)
            && let Some(form) = &panel.hardware_form
        {
            return form.view(self, panel.id);
        }
        if let Some(d) = self.dialog.as_ref().filter(|d| d.id == id) {
            d.view(self)
        } else if Some(id) == self.main_window {
            self.view()
        } else if let Some(p) = self.panels.iter().find(|p| p.id == id) {
            p.body(self)
        } else {
            iced::widget::Space::new(Fill, Fill).into()
        }
    }
    pub fn open_requested_panel(&mut self, target: &str) -> Task<Msg> {
        use analysis::{Command, Tool};
        use dialogs::Kind;
        let dialog = match target {
            "serial" => Some(Kind::Serial),
            "rtl" => Some(Kind::Rtl),
            "analyzer" | "truth-table" | "kmap" => Some(Kind::Analyzer),
            "build-logic" => Some(Kind::BuildLogic),
            "library" => Some(Kind::Library),
            "create-block" => Some(Kind::CreateBlock),
            "picker" => Some(Kind::Picker("passive")),
            "unit" => Some(Kind::Unit((0., 0.))),
            "power" | "power-factor" => Some(Kind::Power),
            "erc" => Some(Kind::Erc),
            "bode" => Some(Kind::Bode),
            "dc-sweep" => Some(Kind::Dc),
            "resistor" => Some(Kind::Bands),
            "title" => Some(Kind::Title),
            "clock" => Some(Kind::Clock),
            _ => None,
        };
        if let Some(kind) = dialog {
            let task = self.open_dialog(kind);
            if matches!(target, "kmap" | "truth-table") {
                let tab = if target == "kmap" { 3 } else { 1 };
                return Task::batch([
                    task,
                    self.dialog_event(dialogs::Event::Analyze(dialogs::analyzer::Change::Tab(tab))),
                ]);
            }
            if self.capture.is_some() && matches!(kind, Kind::Bode | Kind::Dc) {
                return Task::batch([task, self.dialog_event(dialogs::Event::Accept)]);
            }
            return task;
        }
        let find = |id: &str| parts(self.sheet()).iter().position(|c| name(c) == id);
        if let Some(i) = find(target) {
            return self.open_panel(i);
        }
        if target == "settings" {
            return self.update(Msg::Preferences);
        }
        if let Some((scope, key)) = target.rsplit_once('/')
            && let Some(i) = find(scope)
            && kind(&parts(self.sheet())[i]) == "OSC"
        {
            if key == "hardware" || (key == "mock" && self.capture.is_some()) {
                let task = self.open_panel(i);
                if let Some(j) = self.panels.iter().position(|p| p.i == i) {
                    let open = self.hardware_command(j, hardware::Command::Toggle);
                    if key == "hardware" {
                        return task.chain(open);
                    }
                    if key == "mock" {
                        // Screenshot mode can explicitly request a test source.
                        // Never open the port named by the input project.
                        let _ = self
                            .hardware_command(j, hardware::Command::Port(hardware::MOCK.into()));
                        return task
                            .chain(open)
                            .chain(self.hardware_command(j, hardware::Command::Connect));
                    }
                }
                return task;
            }
            let tool = match key {
                "fourier" => Tool::Fourier,
                "uart" => Tool::Uart,
                "bus" => Tool::Bus,
                "spi" => Tool::Spi,
                _ => return Task::none(),
            };
            let task = self.open_panel(i);
            if let Some(p) = self.panels.iter().find(|p| p.i == i) {
                let id = p.id;
                let _ = self.panel_event(id, Event::Analysis(Command::Open(tool)));
                if tool == Tool::Fourier && self.report.is_some() {
                    let _ = self.panel_event(id, Event::Analysis(Command::Calculate));
                }
            }
            return task;
        }
        Task::none()
    }
    pub fn open_panel(&mut self, i: usize) -> Task<Msg> {
        if let Some(p) = self.panels.iter().find(|p| p.i == i) {
            return window::gain_focus(p.id);
        }
        let c = &parts(self.sheet())[i];
        if boards::chip(c).is_some() {
            self.select(Some(Selection::Part(i)));
            return self.open_dialog(dialogs::Kind::Serial);
        }
        if matches!(
            kind(c),
            "PORT" | "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT"
        ) {
            return self.open_dialog(dialogs::Kind::Symbol(i));
        }
        let modal = !instrument(kind(c));
        let (w, h) = match kind(c) {
            "OSC" => (1000., 650.),
            "R" | "C" | "L" | "V" | "I" => (254., 199.),
            "LED" => (328., 232.),
            k if logic::digital(k) => (336., 310.),
            "TL082" => (344., 310.),
            "IC555" => (378., 454.),
            "ADC_BRIDGE" | "DAC_BRIDGE" | "COMPARATOR" => (426., 446.),
            "KEYPAD4X4" => (610., 291.),
            "XFMR" | "XFMR_CT" => (416., 465.),
            "RELAY" => (370., 355.),
            "MULTIMETER" => (228., 378.),
            k if sensors::is_generic(k) => sensor::size(c),
            "FGEN" => (364., 472.),
            k => {
                let nodes = if k == "IC555" || logic::digital(k) {
                    0
                } else {
                    pins(c).len().min(6)
                };
                let extra = match k {
                    "Z" => 3,
                    "VAC" => 4,
                    "POT" => 2,
                    "GND" | "NODE" | "IC555" => 0,
                    "SPDT3" => 3,
                    _ => 1,
                };
                (350., (88. + (nodes + extra) as f32 * 37.).min(540.))
            }
        };
        let (id, task) = window::open(window::Settings {
            size: iced::Size::new(w, h),
            min_size: Some(if kind(c) == "OSC" {
                iced::Size::new(800., 510.)
            } else {
                iced::Size::new(w, h.min(300.))
            }),
            resizable: !modal,
            visible: !cfg!(target_os = "macos"),
            position: window::Position::Centered,
            exit_on_close_request: false,
            ..Default::default()
        });
        self.panels.push(Panel::new(id, self.idx, i, c));
        #[cfg(target_os = "macos")]
        {
            task.then(move |id| mac::present(id, modal))
        }
        #[cfg(not(target_os = "macos"))]
        {
            task.map(Msg::Focus)
        }
    }
    pub fn push_spi(&mut self, r: &Report) {
        for p in &mut self.panels {
            if p.sheet == self.idx
                && let Some(form) = &mut p.analysis
            {
                form.push_spi(&self.doc, self.idx, r, self.english);
            }
        }
    }
    pub fn on_live_capture(&mut self) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let s = sheet(&self.doc, self.idx);
        let mut changes = Vec::new();
        for p in &mut self.panels {
            if p.kind == "OSC" && p.sheet == self.idx && !p.scope_paused && p.device.is_none() {
                p.cleared = false;
                if let Ok(d) = p.draft(s) {
                    let mode = string(&d, "osc_trig_mode");
                    if matches!(mode, "normal" | "single")
                        && (mode == "normal" || p.latched.is_none())
                        && Capture::scope_after(
                            &d,
                            Some(&report),
                            p.i,
                            s,
                            p.auto_scale,
                            p.armed_after,
                        )
                        .triggered
                    {
                        p.latched = Some((report.clone(), self.doc.clone(), self.idx));
                    }
                }
            }
            // A partial edit (for example "1e-") must not stop the solver.
            if p.live_edit
                .is_some_and(|at| std::time::Instant::now() >= at)
            {
                p.live_edit = None;
                match p.draft(s) {
                    Ok(d) if d != parts(s)[p.i] => {
                        p.choices.clear();
                        p.inputs.clear();
                        changes.push((p.i, d));
                    }
                    Err(e) => p.error = e,
                    _ => (),
                }
            }
        }
        if !changes.is_empty() {
            self.save_history();
            for (i, d) in changes {
                self.edit()["components"][i] = d;
            }
            self.select(self.selected);
            self.refresh_simulation();
        }
    }
    pub fn reset_acquisition(&mut self) {
        for p in &mut self.panels {
            p.cleared = false;
            p.hold = None;
            p.latched = None;
            p.armed_after = None;
            p.hold_after = None;
            p.live_edit = None;
            p.cleared = p.scope_paused;
        }
    }
    pub fn simulate(&mut self) -> Task<Msg> {
        if let Err(id) = self.sync_instruments() {
            return window::gain_focus(id);
        }
        self.reset_acquisition();
        self.launch(None)
    }
    pub fn sync_instruments(&mut self) -> Result<bool, window::Id> {
        // Validate every open signal draft before applying any of them. Running
        // from the scope must not silently use the old generator settings.
        let mut changes = vec![];
        for (j, p) in self.panels.iter().enumerate() {
            if !instrument(&p.kind) {
                continue;
            }
            match p.draft(self.sheet()) {
                Ok(c) => {
                    if c != parts(self.sheet())[p.i] {
                        changes.push((p.i, c));
                    }
                }
                Err(e) => {
                    let id = p.id;
                    let error = format!("{} · {e}", p.name);
                    self.panels[j].error = error.clone();
                    self.fail(error);
                    return Err(id);
                }
            }
        }
        let changed = !changes.is_empty();
        if changed {
            self.checkpoint();
            for (i, c) in changes {
                self.edit()["components"][i] = c;
            }
            self.select(self.selected);
        }
        for p in &mut self.panels {
            if instrument(&p.kind) {
                p.choices.clear();
                p.inputs.clear();
                p.error.clear();
            }
        }
        Ok(changed)
    }
    pub fn close_panel(&mut self, id: window::Id) -> Task<Msg> {
        if let Some(j) = self.panels.iter().position(|p| p.id == id) {
            if self.panels[j].hardware_form.is_some() {
                return self.cancel_hardware(id);
            }
            if self.panels[j].analysis.take().is_some() {
                return Task::none();
            }
            // Persist live controls on close. A property sheet remains a draft
            // until OK, so Cancel and Escape discard it.
            let p = &self.panels[j];
            if instrument(&p.kind) && p.draft(self.sheet()).is_ok() {
                let _ = self.panel_event(id, Event::Apply);
            }
            self.panels.remove(j);
        }
        self.focused = self.main_window;
        dismiss(id)
    }
    pub fn panel_event(&mut self, id: window::Id, event: Event) -> Task<Msg> {
        let Some(j) = self.panels.iter().position(|p| p.id == id) else {
            return Task::none();
        };
        if self.panels[j].analysis.is_some() && !matches!(event, Event::Analysis(_)) {
            return Task::none();
        }
        if self.panels[j].hardware_form.is_some() && !matches!(event, Event::Hardware(_)) {
            return Task::none();
        }
        self.panels[j].error.clear();
        let p = &mut self.panels[j];
        p.capture_key = None;
        if let Some(hw) = &mut p.device
            && matches!(&event, Event::Arm | Event::Hold | Event::Clear)
        {
            hw.screen.action(&event);
            return Task::none();
        }
        if self.live.is_some() && p.device.is_none() {
            let delay = match (&event, p.kind.as_str()) {
                (Event::Edit(..), "FGEN") => Some(250),
                (Event::Set(..) | Event::FrequencyUnit(_), "FGEN" | "MULTIMETER")
                | (Event::Set("osc_time_div", _) | Event::Scale("osc_time_div", _), "OSC") => {
                    Some(0)
                }
                _ => None,
            };
            if let Some(ms) = delay {
                p.live_edit =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(ms));
            }
        }
        let control = if p.kind == "OSC" {
            match &event {
                Event::Set(key, _) | Event::Edit(key, _) | Event::Scale(key, _) => Some(*key),
                Event::AutoScale => Some("osc_time_div"),
                _ => None,
            }
        } else {
            None
        };
        match event {
            Event::CaptureKey(key) => p.capture_key = Some(key),
            Event::Hardware(cmd) => return self.hardware_command(j, cmd),
            Event::HardwareReady => self.hardware_ready(id),
            Event::Analysis(cmd) => match cmd {
                analysis::Command::Open(tool) => {
                    self.panels[j].analysis =
                        Some(analysis::AnalysisPanel::new(&self.panels[j], self, tool))
                }
                analysis::Command::Close => self.panels[j].analysis = None,
                _ => {
                    if let Some(form) = &mut self.panels[j].analysis {
                        form.update(cmd, self.english);
                    }
                }
            },
            Event::FrequencyUnit(multiplier) => {
                let p = &mut self.panels[j];
                let c = &parts(sheet(&self.doc, self.idx))[p.i];
                p.inputs
                    .entry("frequency")
                    .or_insert_with(|| (num(c, "frequency", 60.) / p.multiplier).to_string());
                p.multiplier = multiplier;
            }
            Event::Arm => {
                p.latched = None;
                p.armed_after = self.report.as_deref().and_then(scope::latest_time);
            }
            Event::Hold => {
                let p = &mut self.panels[j];
                p.scope_paused = !p.scope_paused;
                if p.scope_paused && !p.cleared {
                    p.hold = p.latched.clone().or_else(|| {
                        let report = self.report.as_ref()?;
                        scope::latest_time(report)?;
                        Some((report.clone(), self.doc.clone(), self.idx))
                    });
                    p.hold_after = p.armed_after;
                } else {
                    p.hold = None;
                    p.hold_after = None;
                }
            }
            Event::Clear => {
                p.cleared = true;
                p.hold = None;
                p.latched = None;
                p.hold_after = None;
                p.armed_after = self.report.as_deref().and_then(scope::latest_time);
            }
            Event::Cursors => self.panels[j].cursors = !self.panels[j].cursors,
            Event::CursorChannel(b) => self.panels[j].cursor_b = b,
            Event::MoveCursor(index, x) => self.panels[j].positions[index] = x.clamp(0., 1.),
            Event::Scale(key, v) => {
                let p = &mut self.panels[j];
                if key != "osc_time_div" {
                    p.auto_scale = false;
                }
                p.inputs.insert(key, v.to_string());
            }
            Event::AutoScale => {
                let panel = &self.panels[j];
                if let Ok(d) = panel.draft(self.sheet()) {
                    let capture = panel.capture(self, &d);
                    self.panels[j].fit_capture(&d, &capture);
                    if self.live.is_some() && self.panels[j].device.is_none() {
                        self.panels[j].live_edit = Some(std::time::Instant::now());
                    }
                }
            }
            Event::Edit(key, s) => {
                if matches!(key, "osc_v_div_a" | "osc_v_div_b") {
                    self.panels[j].auto_scale = false;
                }
                let p = &mut self.panels[j];
                let c = &parts(sheet(&self.doc, p.sheet))[p.i];
                sensor::raise_dependent_input(p, c, key, &s);
                p.inputs.insert(key, s);
            }
            Event::Set(key, v) => {
                if key == "osc_time_div" {
                    self.panels[j].inputs.remove(key);
                }
                self.panels[j].choices.insert(key, v);
                if self.panels[j].kind == "MULTIMETER" && self.live.is_none() {
                    return self.panel_event(id, Event::Apply);
                }
                if key.starts_with("drive.")
                    && let Ok(c) = self.panels[j].draft(self.sheet())
                {
                    let (w, h) = sensor::size(&c);
                    return window::resize(id, iced::Size::new(w, h));
                }
            }
            Event::Close => return self.update(Msg::WindowClose(id)),
            Event::Apply => {
                let i = self.panels[j].i;
                let c = match self.panels[j].draft(self.sheet()) {
                    Ok(v) => v,
                    Err(e) => {
                        self.panels[j].error = e;
                        return Task::none();
                    }
                };
                if c != parts(self.sheet())[i] {
                    let old = self.panels[j].name.clone();
                    self.panels[j].name = name(&c).into();
                    // Display-only edits must not invalidate an in-flight acquisition.
                    let display_only = kind(&c) == "OSC"
                        && c["osc_time_div"] == parts(self.sheet())[i]["osc_time_div"];
                    self.save_history();
                    rename_wire_endpoints(self.edit(), &old, name(&c));
                    replace_part(self.edit(), i, c);
                    self.select(Some(Selection::Part(i)));
                    if !display_only {
                        self.refresh_simulation();
                    }
                }
                self.panels[j].live_edit = None;
                self.panels[j].choices.clear();
                self.panels[j].inputs.clear();
                if !matches!(self.panels[j].kind.as_str(), "OSC" | "MULTIMETER" | "FGEN") {
                    return self.update(Msg::WindowClose(id));
                }
            }
        }
        if let Some(key) = control
            && let Ok(d) = self.panels[j].draft(self.sheet())
        {
            let p = &mut self.panels[j];
            if let Some(hw) = &mut p.device {
                hw.screen.reconfigure(key, &d);
            } else if scope::affects_trigger(key, &d) {
                p.latched = None;
                p.armed_after = if d["osc_trig_mode"] == "single" {
                    self.report.as_deref().and_then(scope::latest_time)
                } else {
                    None
                };
            }
        }
        Task::none()
    }
}

fn arrow(s: &'static str, event: Msg) -> iced::widget::Button<'static, Msg> {
    iced::widget::button(canvas::Canvas::new(ui::Icon(s)).width(18).height(12))
        .width(18)
        .height(12)
        .padding(0)
        .on_press(event)
        .style(|_, status| iced::widget::button::Style {
            background: Some(
                if status == iced::widget::button::Status::Hovered {
                    EDGE
                } else {
                    INK
                }
                .into(),
            ),
            text_color: WIRE,
            ..Default::default()
        })
}
pub(super) fn stepped<'a>(
    field: impl Into<Element<'a, Msg>>,
    value: f64,
    bounds: (f64, f64),
    step: f64,
    digits: usize,
    change: impl Fn(String) -> Msg,
) -> Element<'a, Msg> {
    let button = |s, sign: f64| {
        let v = (value + sign * step).clamp(bounds.0, bounds.1);
        arrow(s, change(format!("{v:.digits$}")))
    };
    row![field.into(), column![button("up", 1.), button("down", -1.)]]
        .align_y(Center)
        .into()
}

pub(super) fn meter_text(x: f64, unit: &str) -> String {
    let (factor, prefix) = match x.abs() {
        v if v >= 1e6 => (1e-6, "M"),
        v if v >= 1e3 => (1e-3, "k"),
        v if v >= 1. || v == 0. => (1., ""),
        v if v >= 1e-3 => (1e3, "m"),
        v if v >= 1e-6 => (1e6, "μ"),
        _ => {
            let raw = format!("{x:.4e}");
            let (v, e) = raw.split_once('e').unwrap();
            return format!("{v}e{:+03} {unit}", e.parse::<i32>().unwrap());
        }
    };
    format!("{:.4} {prefix}{unit}", x * factor)
}

#[cfg(test)]
mod numeric_component_tests {
    use super::*;
    #[test]
    fn component_stepper_keeps_generator_display_unit_and_respects_text_and_integer_fields() {
        let mut a = App::new();
        let mut f = catalog::create(a.sheet(), "FGEN", (20., 20.));
        f["frequency"] = json!(2000.);
        a.edit()["components"] = json!([f.clone()]);
        let mut panel = Panel::new(window::Id::unique(), 0, 0, &f);
        panel.multiplier = 1e3;
        let step = panel.field_step("frequency").unwrap();
        for (raw, shown) in [("2", "3"), ("2k", "3k"), ("2,5", "3,5"), ("1000m", "1001m")] {
            let next = step.stepped(raw, true).unwrap();
            assert_eq!(next, shown);
            panel.inputs.insert("frequency", next);
            let actual = num(&panel.draft(a.sheet()).unwrap(), "frequency", 0.);
            let expected = match raw {
                "2" | "2k" => 3000.,
                "2,5" => 3500.,
                _ => 1.001,
            };
            assert!((actual - expected).abs() < 1e-10, "{raw} {actual}");
        }
        for key in ["name", "node1", "dig_clk", "timer.0", "inactive"] {
            assert!(panel.field_step(key).is_none(), "{key}");
        }
        assert_eq!(
            panel
                .field_step("dig_bits")
                .unwrap()
                .stepped("31", true)
                .as_deref(),
            Some("32")
        );
        assert_eq!(
            panel.field_step("dig_bits").unwrap().stepped("32", true),
            None
        );
        assert_eq!(
            panel
                .field_step("osc_trig_position")
                .unwrap()
                .stepped("9,5", true)
                .as_deref(),
            Some("10,0")
        );
        assert_eq!(
            panel
                .field_step("osc_trig_position")
                .unwrap()
                .stepped("10", true),
            None
        );
    }
}
