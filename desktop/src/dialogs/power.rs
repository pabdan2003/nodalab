mod labels;
mod math;
use super::*;
use iced::{Vector, widget::column};
use math::{PowerColors, power_button, power_field, power_pick};
use std::f64::consts::TAU;

#[derive(Debug)]
struct Source {
    name: String,
    rms: f64,
    p: f64,
    q: f64,
}

#[derive(Debug)]
struct Snapshot {
    hz: f64,
    sources: Vec<Source>,
    p: f64,
    q: f64,
    pure_ac: bool,
}

#[derive(Debug)]
enum Unavailable {
    NoSource,
    Frequency,
    DifferentFrequencies,
    NonSine(String),
    Nonlinear(String),
    Solver(String),
}

impl Unavailable {
    fn label(&self, a: &App) -> String {
        let t = |en, es| a.tr(en, es);
        match self {
            Self::NoSource => t(
                "Add a VAC or FGEN with nonzero amplitude to this circuit.",
                "Añade una fuente VAC o FGEN con amplitud distinta de cero.",
            ).into(),
            Self::Frequency => t(
                "Enter a valid AC source frequency from 0.001 Hz to 1 GHz.",
                "Indica una frecuencia de fuente CA válida entre 0.001 Hz y 1 GHz.",
            ).into(),
            Self::DifferentFrequencies => t(
                "The sources have different frequencies. A single power triangle cannot represent them.",
                "Las fuentes tienen frecuencias distintas. No se pueden representar con un solo triángulo de potencias.",
            ).into(),
            Self::NonSine(name) => format!(
                "{name} · {}", t(
                    "Use a sinusoidal source. True power factor for distorted waveforms needs time-domain voltage and current.",
                    "Usa una fuente senoidal. El factor de potencia verdadero con distorsión requiere tensión y corriente en el tiempo.",
                )),
            Self::Nonlinear(name) => format!(
                "{name} · {}", t(
                    "This load is nonlinear, time-varying or unsupported here. A phasor triangle is not a true power factor measurement.",
                    "La carga es no lineal, varía con el tiempo o no es compatible aquí. El triángulo fasorial no mide su factor de potencia verdadero.",
                )),
            Self::Solver(e) => e.clone(),
        }
    }
}

fn periodic_source(c: &Value) -> bool {
    matches!(kind(c), "VAC" | "FGEN")
}

fn source_hz(c: &Value) -> f64 {
    num(c, "frequency", if kind(c) == "FGEN" { 1000. } else { 60. })
}

fn linear_stationary(c: &Value) -> bool {
    let profile = &c["sensor_drive"];
    if sensors::heating(c)
        || profile["lag"] == true
        || matches!(string(profile, "mode"), "cycle" | "ramp" | "step")
        || !c["external_definition"].is_null()
    {
        return false;
    }
    match catalog::symbol(kind(c)) {
        "R" | "C" | "L" | "Z" | "POT" | "VAC" | "FGEN" | "V" | "I" | "XFMR" | "XFMR_CT"
        | "SPST" | "SPDT" | "SPDT3" | "DPDT" | "OPAMP" | "TL082" | "OSC" | "MULTIMETER" | "GND"
        | "NODE" | "PORT" | "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT" => true,
        _ => sensors::ohms(c, value(c)).is_some(),
    }
}

type PhasorInputs<'a> = (f64, Vec<(usize, &'a Value)>);
fn phasor_inputs(s: &Value) -> Result<PhasorInputs<'_>, Unavailable> {
    let parts = parts(s);
    let ac: Vec<_> = parts
        .iter()
        .enumerate()
        .filter(|(_, c)| periodic_source(c) && value(c) != 0.)
        .collect();
    let hz = ac
        .first()
        .map(|(_, c)| source_hz(c))
        .ok_or(Unavailable::NoSource)?;
    if !(0.001..=1e9).contains(&hz) {
        return Err(Unavailable::Frequency);
    }
    for (_, c) in &ac {
        let f = source_hz(c);
        if !(0.001..=1e9).contains(&f) {
            return Err(Unavailable::Frequency);
        }
        if (f - hz).abs() > 1e-9 * f.max(hz) {
            return Err(Unavailable::DifferentFrequencies);
        }
        if !matches!(string(c, "fgen_waveform"), "" | "sin") {
            return Err(Unavailable::NonSine(name(c).to_owned()));
        }
    }
    if let Some(c) = parts.iter().find(|c| !linear_stationary(c)) {
        return Err(Unavailable::Nonlinear(name(c).to_owned()));
    }
    Ok((hz, ac))
}
pub(crate) fn supports_triangle(s: &Value) -> bool {
    phasor_inputs(s).is_ok()
}

impl Snapshot {
    fn solve(s: &Value) -> Result<Self, Unavailable> {
        let (hz, ac) = phasor_inputs(s)?;
        let parts = parts(s);
        let pure_ac = parts.iter().all(|c| {
            if periodic_source(c) {
                num(c, "fgen_offset", num(c, "spice_dc_bias", 0.)) == 0.
            } else {
                !matches!(kind(c), "V" | "I") || value(c) == 0.
            }
        });
        let report = sim::run(s, Analysis::Ac(hz)).map_err(Unavailable::Solver)?;
        let row = &report.rows[0];
        let sources = ac
            .into_iter()
            .map(|(i, c)| {
                let reading = &row[i];
                let [p, q] = reading.supplied.ok_or_else(|| {
                    Unavailable::Solver(format!("{} · Sin medición fasorial", name(c)))
                })?;
                if ![reading.difference, p, q].iter().all(|v| v.is_finite()) {
                    return Err(Unavailable::Solver(format!(
                        "{} · Potencia fuera de rango",
                        name(c)
                    )));
                }
                Ok(Source {
                    name: name(c).to_owned(),
                    rms: reading.difference,
                    p,
                    q,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let p = sources.iter().map(|s| s.p).sum();
        let q = sources.iter().map(|s| s.q).sum();
        Ok(Self {
            hz,
            sources,
            p,
            q,
            pure_ac,
        })
    }
}

fn displacement(p: f64, q: f64) -> Option<f64> {
    let s = p.hypot(q);
    (s > 1e-12).then(|| p.abs() / s)
}

#[derive(Default)]
pub(super) struct Power {
    snapshot: Option<Snapshot>,
    unavailable: Option<Unavailable>,
    pub(super) correction: Option<(f64, f64)>, // target Q, shunt value normalized to 1 V RMS
    pub zoom: f32,
    pub offset: Vector,
}

impl Power {
    pub fn new(a: &App) -> Self {
        // Calculate a separate snapshot of the current document. Opening this
        // tool must not replace an oscilloscope's live report or edit the file.
        let result = (|| {
            let mut doc = a.doc.clone();
            for panel in &a.panels {
                if panels::instrument(&panel.kind) && panel.sheet < a.sheet_count() {
                    let original = sheet(&a.doc, panel.sheet);
                    if parts(original)
                        .get(panel.i)
                        .is_some_and(|c| name(c) == panel.name)
                    {
                        let part = panel.draft(original).map_err(Unavailable::Solver)?;
                        sheet_mut(Arc::make_mut(&mut doc), panel.sheet)["components"][panel.i] =
                            part;
                    }
                }
            }
            let s = project::prepare(&doc, a.idx).map_err(Unavailable::Solver)?;
            Snapshot::solve(s.as_ref())
        })();
        let mut power = Self {
            zoom: 1.,
            ..Default::default()
        };
        match result {
            Ok(s) => power.snapshot = Some(s),
            Err(e) => power.unavailable = Some(e),
        }
        power
    }

    pub fn correct(&mut self, a: &App, f: &Fields) -> Result<(), &'static str> {
        let t = |en, es| a.tr(en, es);
        self.correction = None;
        let snapshot = self
            .snapshot
            .as_ref()
            .ok_or(t("No AC power data", "No hay mediciones de potencia en CA"))?;
        if snapshot.sources.len() != 1 {
            return Err(t(
                "A single shunt value needs one AC source.",
                "Un valor de corrección en paralelo requiere una sola fuente CA.",
            ));
        }
        let Some(pf) = parse_si(&f["pf"]).filter(|v| (0.01..=1.).contains(v)) else {
            return Err(t(
                "Target PF must be between 0.01 and 1.",
                "El FP debe estar entre 0.01 y 1.",
            ));
        };
        let p = snapshot.p;
        let q = snapshot.q;
        if p < 1e-12 {
            return Err(t(
                "Correction needs positive real power.",
                "La corrección requiere potencia activa positiva.",
            ));
        }
        let sign = if f["type"].contains(">") {
            1.
        } else if f["type"].contains("<") {
            -1.
        } else if q == 0. {
            0.
        } else {
            q.signum()
        };
        let target_q = p * pf.acos().tan() * sign;
        let delta = q - target_q;
        let tol = 1e-10 * p.hypot(q).max(target_q.abs()).max(1e-3);
        if delta.abs() < tol {
            return Err(t("No correction required", "No se requiere corrección"));
        }
        let omega = TAU * snapshot.hz;
        let normalized = if delta > 0. {
            delta / omega
        } else {
            1. / (omega * delta.abs())
        };
        self.correction = Some((target_q, normalized));
        Ok(())
    }

    pub fn view<'a>(&self, a: &App, f: &'a Fields, id: window::Id) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let c = PowerColors::new(a);
        let theme = a.appearance.scheme().theme(false);
        let close = power_button(t("Close", "Cerrar"), msg(Event::Cancel), c, false);
        let Some(s) = &self.snapshot else {
            let reason = self
                .unavailable
                .as_ref()
                .map(|e| e.label(a))
                .unwrap_or_default();
            return column![
                text(t(
                    "Power factor unavailable",
                    "Factor de potencia no disponible"
                ))
                .font(bold())
                .size(16)
                .color(c.text),
                text(reason).size(14).color(c.text),
                horizontal_space(),
                row![horizontal_space(), close]
            ]
            .spacing(14)
            .into();
        };
        let types = vec![
            t("Auto (same domain)", "Auto (mismo dominio)").into(),
            t("Inductive (Q > 0)", "Inductivo (Q > 0)").into(),
            t("Capacitive (Q < 0)", "Capacitivo (Q < 0)").into(),
        ];
        let digits = f["decimals"].parse::<usize>().unwrap_or(4).min(15);
        let metric = |p: f64, q: f64| {
            displacement(p, q)
                .map(|pf| format!("{pf:.digits$}"))
                .unwrap_or_else(|| "—".into())
        };
        let detail = s
            .sources
            .iter()
            .fold(Column::new().spacing(3), |rows, src| {
                let powers = if s.sources.len() > 1 {
                    format!(
                        "  ·  P = {}  ·  Q = {}  ·  S = {}",
                        si(src.p, "W"),
                        si(src.q, "var"),
                        si(src.p.hypot(src.q), "VA")
                    )
                } else {
                    String::new()
                };
                rows.push(
                    text(format!(
                        "{}  ·  {} RMS{powers}  ·  {} {}",
                        src.name,
                        si(src.rms, "V"),
                        t("DPF", "FPd"),
                        metric(src.p, src.q)
                    ))
                    .size(12)
                    .color(c.text),
                )
            });
        let plot = Triangle {
            id,
            colors: c,
            p: s.p,
            q: s.q,
            target: self.correction.map(|(q, _)| q),
            zoom: self.zoom,
            offset: self.offset,
        };
        let mut form = column![
            text(format!("{} · {} · {}", t("AC snapshot", "Instantánea CA"), si(s.hz, "Hz"),
                if s.sources.len() == 1 { t("source power", "potencia en la fuente") }
                else { t("vector sum of source power", "suma vectorial de las potencias") }))
                .font(bold()).size(14).color(c.text),
            scrollable(detail).height((s.sources.len().min(3) * 20 + 2) as u16),
            canvas::Canvas::new(plot).width(Fill).height(Fill),
            text(if s.sources.len() > 1 {
                t("Displacement PF is defined per source. The triangle shows their complex sum.",
                  "El FP de desplazamiento se calcula por fuente. El triángulo muestra la suma compleja.")
            } else if s.pure_ac {
                t("Displacement PF equals true PF in this steady sinusoidal circuit.",
                  "En este circuito senoidal en régimen permanente, el FP de desplazamiento coincide con el verdadero.")
            } else {
                t("Displacement PF uses only AC. It does not include DC bias power.",
                  "El FP de desplazamiento solo considera CA. No incluye la potencia de polarización en CC.")
            }).size(12).color(c.muted),
        ].spacing(8);
        if s.sources.len() == 1 {
            form = form.push(
                column![
                    text(t(
                        "Power Factor Correction",
                        "Corrección del factor de potencia"
                    ))
                    .font(bold())
                    .size(13)
                    .color(c.text),
                    row![
                        text(t("Target PF", "FP objetivo")).size(12).color(c.text),
                        container(power_field(f, &theme))
                            .width(68)
                            .id(container::Id::new("power-target-factor")),
                        text(t("Type", "Tipo")).size(12).color(c.text),
                        container(power_pick(f, "type", types, &theme)).width(173),
                        text(t("Decimals", "Decimales")).size(12).color(c.text),
                        container(power_pick(
                            f,
                            "decimals",
                            (0..=15).map(|j| j.to_string()).collect(),
                            &theme,
                        ))
                        .width(65),
                        power_button(
                            t("Calculate correction", "Calcular corrección"),
                            msg(Event::Accept),
                            c,
                            true
                        )
                    ]
                    .spacing(8)
                    .align_y(Center)
                ]
                .spacing(5),
            );
        } else {
            form = form.push(
                text(t(
                    "With several sources, there is no single correction value for the circuit.",
                    "Con varias fuentes no hay un único valor de corrección para todo el circuito.",
                ))
                .size(12)
                .color(c.muted),
            );
        }
        if let Some((q, normalized)) = self.correction {
            form = form.push(math::card(a, c, s, q, normalized, digits));
        }
        form.push(row![
            power_button(
                t("Reset view", "Restablecer vista"),
                msg(Event::Plot(id, power_nav::Navigation::Reset)),
                c,
                false
            ),
            horizontal_space(),
            close
        ])
        .into()
    }
}

#[derive(Clone, Copy)]
struct Triangle {
    id: window::Id,
    colors: PowerColors,
    p: f64,
    q: f64,
    target: Option<f64>,
    zoom: f32,
    offset: Vector,
}

impl Triangle {
    fn geometry(self, b: Rectangle) -> (Point, f32) {
        let q2 = self.target.unwrap_or(0.);
        let max = self.q.max(q2).max(0.);
        let min = self.q.min(q2).min(0.);
        let span = (max - min).max(1e-12);
        // Reserve label space without consuming most of a shallow, resized chart.
        let inset_x = (b.width * 0.22).clamp(48., 175.);
        let inset_y = (b.height * 0.32).clamp(24., 84.);
        let scale = ((b.width - inset_x).max(16.) as f64 / self.p.abs().max(1e-12))
            .min((b.height - inset_y).max(16.) as f64 / span)
            .min(f32::MAX as f64) as f32;
        let x = (b.width - (self.p * scale as f64).abs() as f32) / 2.;
        let base = Point::new(
            if self.p >= 0. { x } else { b.width - x },
            b.height * 0.5 + ((max + min) * scale as f64 * 0.5) as f32,
        );
        (base, scale)
    }
    fn values(
        self,
        origin: Point,
        end: Point,
        apex: Point,
        corrected: Option<Point>,
    ) -> Vec<labels::Label> {
        let (p, q, colors) = (self.p, self.q, self.colors);
        let s = p.hypot(q);
        use labels::{Edge, Label};
        let diagonal = Edge::new(origin, apex);
        let away = Vector::new(0., -1.);
        let fmt = |v, unit| si(v, unit).replace('-', "−");
        let mut labels = vec![
            Label {
                text: format!("Q = {}", fmt(q, "var")),
                edge: Edge::new(end, apex),
                normal: Vector::new(if p >= 0. { 1. } else { -1. }, 0.),
                ink: colors.current,
            },
            Label {
                text: format!("P = {}", fmt(p, "W")),
                edge: Edge::new(origin, end),
                normal: Vector::new(0., if apex.y - end.y > 0.5 { -1. } else { 1. }),
                ink: colors.voltage,
            },
            Label {
                text: format!("S = {}", fmt(s, "VA")),
                edge: diagonal,
                normal: diagonal.outside(end, away),
                ink: colors.wire,
            },
        ];
        if let Some((q2, target)) = self.target.zip(corrected) {
            let edge = Edge::new(origin, target);
            labels.push(Label {
                text: format!("S′ = {}", fmt(p.hypot(q2), "VA")),
                edge,
                normal: edge.outside(apex, away),
                ink: colors.accent,
            });
        }
        if origin.distance(apex) > 90. {
            labels.push(Label {
                text: format!("φ = {:.2}°", q.atan2(p).to_degrees()).replace('-', "−"),
                edge: Edge::new(origin, origin + (apex - origin) * 0.22),
                normal: diagonal.outside(end, away),
                ink: colors.muted,
            });
        }
        labels
    }
}

impl canvas::Program<Msg> for Triangle {
    type State = Option<Point>;
    fn update(
        &self,
        state: &mut Self::State,
        e: canvas::Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::Event::*;
        let idle = (Ignored, None);
        let canvas::Event::Mouse(ev) = e else {
            return idle;
        };
        use power_nav::Navigation;
        let nav = match ev {
            ButtonPressed(mouse::Button::Left) => {
                *state = c.position_over(b);
                return if state.is_some() {
                    (Captured, None)
                } else {
                    idle
                };
            }
            ButtonReleased(mouse::Button::Left) | CursorLeft => {
                return if state.take().is_some() {
                    (Captured, None)
                } else {
                    idle
                };
            }
            CursorMoved { position } if state.is_some() => {
                // A drag that starts on the plot follows the pointer even
                // when it leaves the plot, until release or window exit.
                Navigation::Pan(position - state.replace(position).unwrap_or(position))
            }
            WheelScrolled { delta } => {
                let Some(p) = c.position_in(b) else {
                    return idle;
                };
                #[cfg(target_os = "macos")]
                let pixel_scale = mac::power_scroll_scale();
                #[cfg(not(target_os = "macos"))]
                let pixel_scale = 1.;
                let Some(nav) = Navigation::wheel(delta, p, self.geometry(b).0, pixel_scale) else {
                    return idle;
                };
                nav
            }
            _ => return idle,
        };
        (Captured, Some(msg(Event::Plot(self.id, nav))))
    }

    fn draw(
        &self,
        _: &Self::State,
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(r, b.size());
        let colors = self.colors;
        f.fill_rectangle(Point::ORIGIN, b.size(), colors.graph);
        let (p, q) = (self.p, self.q);
        let (base, scale) = self.geometry(b);
        #[cfg(target_os = "macos")]
        mac::power_chart(self.id, b, base, _cursor);
        let origin = base + self.offset;
        let scale = self.zoom as f64 * scale as f64;
        let end = origin + Vector::new((p * scale) as f32, 0.);
        let apex = end - Vector::new(0., (q * scale) as f32);
        let mut line = |a, b, color, width| board::symbol_line(&mut f, a, b, color, width);
        line(
            Point::new(0., origin.y),
            Point::new(b.width, origin.y),
            colors.edge,
            1.,
        );
        line(
            Point::new(origin.x, 0.),
            Point::new(origin.x, b.height),
            colors.edge,
            1.,
        );
        let s = p.hypot(q);
        if s > 1e-12 {
            for (a, b, color) in [
                (origin, apex, colors.wire),
                (origin, end, colors.voltage),
                (end, apex, colors.current),
            ] {
                line(a, b, color, 2.);
                if a.distance(b) > 16. {
                    let d = (b - a) * (8. / a.distance(b));
                    let n = Vector::new(-d.y, d.x) * 0.45;
                    line(b, b - d - n, color, 2.);
                    line(b, b - d + n, color, 2.);
                }
            }
        }
        let corrected = self
            .target
            .map(|q2| end - Vector::new(0., (q2 * scale) as f32));
        if let Some(target) = corrected {
            for (a, b) in [(apex, target), (origin, target)] {
                let length = a.distance(b);
                if length.is_finite() && length > 0. {
                    let unit = (b - a) * length.recip();
                    for start in (0..length.ceil() as usize).step_by(9) {
                        let start = start as f32;
                        line(
                            a + unit * start,
                            a + unit * (start + 5.).min(length),
                            colors.accent,
                            2.,
                        );
                    }
                }
            }
        }
        if s > 1e-12 {
            let labels = self.values(origin, end, apex, corrected);
            for item in labels::place(b.size(), &labels) {
                let label_color = item.label.ink;
                let edge = item.label_edge();
                if item.anchor.distance(edge) > 11. && !item.label.text.starts_with('φ') {
                    board::symbol_line(
                        &mut f,
                        item.anchor,
                        edge,
                        Color {
                            a: 0.65,
                            ..label_color
                        },
                        1.,
                    );
                }
                f.fill_rectangle(
                    Point::new(item.rect.x, item.rect.y),
                    item.rect.size(),
                    Color {
                        a: 0.92,
                        ..colors.graph
                    },
                );
                f.fill_text(canvas::Text {
                    content: item.label.text.clone(),
                    position: item.rect.center(),
                    horizontal_alignment: iced::alignment::Horizontal::Center,
                    vertical_alignment: iced::alignment::Vertical::Center,
                    color: label_color,
                    font: iced::Font::MONOSPACE,
                    size: item.size.into(),
                    shaping: iced::widget::text::Shaping::Advanced,
                    ..Default::default()
                });
            }
        }
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../../examples/power-factor.csin")).unwrap(),
            "power.csin".into(),
        );
        a
    }

    #[test]
    fn compact_dialog_keeps_power_labels_on_real_chart_geometry() {
        let a = app();
        let power = Power::new(&a);
        let s = power.snapshot.unwrap();
        let b = Rectangle::with_size(iced::Size::new(702., 105.));
        for target in [None, Some(0.), Some(-11_456.439), Some(1643.421)] {
            let chart = Triangle {
                id: window::Id::unique(),
                colors: PowerColors::new(&a),
                p: s.p,
                q: s.q,
                target,
                zoom: 1.,
                offset: Vector::ZERO,
            };
            let (o, factor) = chart.geometry(b);
            let end = o + Vector::new((chart.p * f64::from(factor)) as f32, 0.);
            let tip = |q: f64| end - Vector::new(0., (q * f64::from(factor)) as f32);
            let labels = chart.values(o, end, tip(chart.q), chart.target.map(tip));
            let placed = labels::place(b.size(), &labels);
            for required in ["P =", "Q =", "S =", "S′ ="]
                .into_iter()
                .take(if target.is_some() { 4 } else { 3 })
            {
                assert!(
                    placed.iter().any(|l| l.label.text.starts_with(required)),
                    "{target:?} missing {required}"
                );
            }
        }
    }

    #[test]
    fn power_chart_drag_captures_until_release_and_ignores_wheel_outside() {
        use canvas::Program;
        use canvas::event::Status::{Captured, Ignored};
        use mouse::{Button, Cursor, Event as E, ScrollDelta};
        use power_nav::Navigation;

        let a = app();
        let id = window::Id::unique();
        let chart = Triangle {
            id,
            p: 5.,
            q: 2.,
            target: None,
            zoom: 1.,
            offset: Vector::ZERO,
            colors: PowerColors::new(&a),
        };
        let b = Rectangle {
            x: 20.,
            y: 30.,
            width: 120.,
            height: 180.,
        };
        let mut drag = None;
        let inside = Cursor::Available(Point::new(125., 50.));
        let p = Point::new(151., 46.);
        let outside = Cursor::Available(p);
        let scroll = || {
            canvas::Event::Mouse(E::WheelScrolled {
                delta: ScrollDelta::Pixels { x: 24., y: -16. },
            })
        };
        let press = || canvas::Event::Mouse(E::ButtonPressed(Button::Left));
        let move_pointer = || canvas::Event::Mouse(E::CursorMoved { position: p });
        assert_eq!(chart.update(&mut drag, scroll(), b, outside).0, Ignored);
        assert_eq!(
            chart.update(&mut drag, scroll(), b, Cursor::Unavailable).0,
            Ignored
        );
        assert_eq!(chart.update(&mut drag, press(), b, outside).0, Ignored);
        assert_eq!(chart.update(&mut drag, press(), b, inside).0, Captured);
        assert!(matches!(
            chart.update(&mut drag, move_pointer(), b, outside),
            (Captured, Some(Msg::Dialog(Event::Plot(target, Navigation::Pan(Vector { x: 26., y: -4. })))))
                if target == id
        ));
        let release = canvas::Event::Mouse(E::ButtonReleased(Button::Left));
        assert_eq!(chart.update(&mut drag, release, b, outside).0, Captured);
        assert!(drag.is_none());
        assert_eq!(
            chart.update(&mut drag, move_pointer(), b, outside).0,
            Ignored
        );
    }

    #[test]
    fn power_factor_example() {
        let a = app();
        assert!(a.report.is_none());
        let mut state = Power::new(&a);
        let snapshot = state.snapshot.as_ref().unwrap();
        assert!((snapshot.p - 5000.).abs() < 1e-7 && (snapshot.q + 8660.254037844385).abs() < 1e-7);
        assert!((snapshot.sources[0].rms - 200.).abs() < 1e-10);
        let (p, q) = (snapshot.p, snapshot.q);
        let mut values = vec![];
        for (domain, pf) in [("auto", "1"), ("Q > 0", "0.95"), ("Q < 0", "0.4")] {
            state
                .correct(
                    &a,
                    &Fields::from([("pf", pf.into()), ("type", domain.into())]),
                )
                .unwrap();
            let (next, norm) = state.correction.unwrap();
            if pf == "1" {
                assert!((norm * 200.0_f64.powi(2) - 0.0122517532316).abs() < 1e-12);
            }
            values.push([p, q, next, norm]);
        }
        assert!(
            state
                .correct(
                    &a,
                    &Fields::from([("pf", "0.5".into()), ("type", "auto".into())])
                )
                .is_err()
        );
        assert!(state.correction.is_none());
        crate::tests::fixture("power.json", json!(values).to_string().as_bytes());
    }

    fn load(impedance: f64, element: &str) -> Value {
        json!({"components":[
            {"type":"VAC","name":"V1","node1":"0","node2":"line","value":120.0,"frequency":60.0,"x":0.,"y":0.},
            {"type":"R","name":"R1","node1":"line","node2":"return","value":3.0,"x":200.,"y":0.},
            {"type":element,"name":"X1","node1":"return","node2":"0","value":impedance,"x":400.,"y":0.},
        ], "wires":[]})
    }

    #[test]
    fn power_through_resistor_inductor_and_capacitor_has_passive_sign() {
        for (k, v, q, pf) in [
            ("R", 2., 0., 1.),
            ("L", 4. / (TAU * 60.), 2304., 0.6),
            ("C", 1. / (TAU * 60. * 4.), -2304., 0.6),
        ] {
            let r = Snapshot::solve(&load(v, k)).unwrap();
            assert!((r.q - q).abs() < 1e-8, "{k} {:?}", r);
            assert!((displacement(r.p, r.q).unwrap() - pf).abs() < 1e-9);
            assert!((r.p - if k == "R" { 2880. } else { 1728. }).abs() < 1e-8);
        }
        for (k, v, sign) in [
            ("L", 4. / (TAU * 60.), 1.),
            ("C", 1. / (TAU * 60. * 4.), -1.),
        ] {
            let mut s = load(v, k);
            s["components"].as_array_mut().unwrap().remove(1);
            s["components"][1]["node1"] = json!("line");
            let r = Snapshot::solve(&s).unwrap();
            assert!(r.p.abs() < 1e-8);
            assert!((r.q - sign * 3600.).abs() < 1e-8, "{k} {:?}", r);
        }
    }

    #[test]
    fn unavailable_waveforms_and_multi_source_power_do_not_invent_true_pf() {
        let mut s = load(2., "R");
        s["components"][0]["value"] = json!(0.);
        assert!(matches!(Snapshot::solve(&s), Err(Unavailable::NoSource)));
        s["components"][0]["value"] = json!(100.);
        s["components"][0]["fgen_waveform"] = json!("square");
        assert!(matches!(Snapshot::solve(&s), Err(Unavailable::NonSine(_))));
        s["components"][0]["fgen_waveform"] = json!("sin");
        s["components"][2]["type"] = json!("D");
        assert!(matches!(
            Snapshot::solve(&s),
            Err(Unavailable::Nonlinear(_))
        ));
        s["components"][2]["type"] = json!("R");
        s["components"][0]["fgen_offset"] = json!(5.);
        assert!(!Snapshot::solve(&s).unwrap().pure_ac);
        let mut source = s["components"][0].clone();
        source["name"] = json!("V2");
        source["node2"] = json!("other");
        source["x"] = json!(600.);
        source["frequency"] = json!(50.);
        s["components"].as_array_mut().unwrap().push(source);
        assert!(matches!(
            Snapshot::solve(&s),
            Err(Unavailable::DifferentFrequencies)
        ));
        s["components"][3]["frequency"] = json!(60.);
        let data = Snapshot::solve(&s).unwrap();
        assert_eq!(data.sources.len(), 2);
        let mut p = Power {
            snapshot: Some(data),
            ..Default::default()
        };
        assert!(p.correct(&app(), &Fields::new()).is_err());
    }

    #[test]
    fn power_dialog_does_not_interrupt_live_simulation() {
        let mut a = app();
        let mode = project::automatic(&a.doc, a.idx);
        assert!(matches!(mode, Analysis::Transient(_)));
        let _worker = a.update(Msg::Toggle);
        assert!(a.live.is_some());
        let report = Arc::new(project::run(&a.doc, a.idx, mode).unwrap());
        a.report = Some(report.clone());
        let revision = a.revision;
        let _ = a.update(Msg::Show(Kind::Power));
        assert!(
            (a.dialog
                .as_ref()
                .unwrap()
                .power
                .snapshot
                .as_ref()
                .unwrap()
                .q
                + 8660.254)
                .abs()
                < 0.001
        );
        assert!(Arc::ptr_eq(a.report.as_ref().unwrap(), &report));
        assert!(a.live.is_some() && !a.paused);
        assert_eq!(a.revision, revision);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn app31_power_factor_uses_its_own_bounds_and_keeps_decimal_comma() {
        use crate::dialogs::numeric_keyboard_tests::press;
        use iced::keyboard::key::Named::{ArrowDown, ArrowUp};
        let mut a = app();
        let _ = a.update(Msg::Show(Kind::Power));
        let id = a.dialog.as_ref().unwrap().id;
        assert!(press(a.window_view(id), "power-target-factor", ArrowUp).is_empty());
        let _ = a.update(msg(Event::Edit("pf", "0,95".into())));
        let messages = press(a.window_view(id), "power-target-factor", ArrowDown);
        assert!(
            matches!(&messages[..], [Msg::Dialog(Event::Edit("pf", value))] if value == "0,94")
        );
        for m in messages {
            let _ = a.update(m);
        }
        assert_eq!(a.dialog.as_ref().unwrap().fields["pf"], "0,94");
    }

    #[test]
    fn power_dialog_entry_keeps_current_results_and_opens_on_latest_load() {
        let mut a = app();
        let r = Arc::new(sim::run(a.sheet(), Analysis::Ac(60.)).unwrap());
        a.report = Some(r.clone());
        a.requested = Some(Analysis::Ac(60.));
        a.edit()["components"][2]["z_phase"] = json!(60.);
        let source_doc = a.doc.clone();
        let _ = a.update(Msg::Show(Kind::Power));
        let d = a.dialog.as_ref().unwrap();
        assert!(d.power.snapshot.as_ref().unwrap().q > 0.);
        assert!(Arc::ptr_eq(a.report.as_ref().unwrap(), &r));
        assert!(Arc::ptr_eq(&a.doc, &source_doc));
        assert_eq!(a.requested, Some(Analysis::Ac(60.)));
        let _ = a.update(Msg::Dialog(Event::Accept));
        assert!(a.dialog.as_ref().unwrap().power.correction.is_some());
    }
}
