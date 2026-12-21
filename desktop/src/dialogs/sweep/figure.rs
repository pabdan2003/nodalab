//! Display-only options: the measured frequencies, cursor samples and CSV
//! remain the same even when a different range, scale or style is selected.
use super::*;
use iced::{Size, widget::column};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scale {
    Linear,
    Log,
    SymLog,
    Logit,
}

impl Scale {
    fn from_key(key: &str, log: bool) -> Self {
        match key {
            "log" => Self::Log,
            "symlog" => Self::SymLog,
            "logit" => Self::Logit,
            "sweep" if log => Self::Log,
            _ => Self::Linear,
        }
    }

    fn transform(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::Log => value.log10(),
            Self::SymLog => {
                // Same defaults as the Qt editor (base 10; linear around zero).
                let a = value.abs();
                if a <= 2. {
                    value / 0.9
                } else {
                    (2. * (1. / 0.9 + (a / 2.).log10())).copysign(value)
                }
            }
            Self::Logit => (value / (1. - value)).log10(),
        }
    }

    fn inverse(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::Log => 10_f64.powf(value),
            Self::SymLog => {
                let a = value.abs();
                if a <= 2. / 0.9 {
                    value * 0.9
                } else {
                    (2. * 10_f64.powf(a / 2. - 1. / 0.9)).copysign(value)
                }
            }
            Self::Logit => 1. / (1. + 10_f64.powf(-value)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Axis {
    scale: Scale,
    ends: [f64; 2],
}
impl Axis {
    pub(super) fn at(self, fraction: f64) -> f64 {
        let [a, b] = self.ends;
        self.scale.inverse(a + (b - a) * fraction)
    }
    pub(super) fn fraction(self, value: f64) -> f64 {
        let [a, b] = self.ends;
        (self.scale.transform(value) - a) / (b - a)
    }
    pub(super) fn ticks(
        self,
        lo: f64,
        hi: f64,
        pixels: f32,
        spacing: f32,
    ) -> Vec<(f32, f64, bool)> {
        let (a, b) = (self.at(lo), self.at(hi));
        let data_ticks = || {
            linear_ticks(a, b, pixels, spacing)
                .into_iter()
                .map(|v| (((self.fraction(v) - lo) / (hi - lo)) as f32, v, true))
                .collect()
        };
        match self.scale {
            Scale::Linear => data_ticks(),
            Scale::Log => frequency_ticks(a, b, true, pixels),
            Scale::SymLog | Scale::Logit => {
                let [a, b] = self.ends;
                linear_ticks(a + (b - a) * lo, a + (b - a) * hi, pixels, spacing)
                    .into_iter()
                    .map(|v| {
                        let value = self.scale.inverse(v);
                        (
                            ((v - a) / (b - a) - lo) as f32 / (hi - lo) as f32,
                            value,
                            true,
                        )
                    })
                    .filter(|(_, value, _)| value.is_finite())
                    .collect()
            }
        }
    }
}

pub(super) fn frequency_domain(s: &Sweep) -> Axis {
    let scale = if s.log { Scale::Log } else { Scale::Linear };
    Axis {
        scale,
        ends: [s.points[0][0], s.points.last().unwrap()[0]].map(|v| scale.transform(v)),
    }
}

#[derive(Default, Clone)]
struct AxisStyle {
    label: String,
    scale: String,
    bounds: [Option<f64>; 2],
}
impl AxisStyle {
    fn domain(
        &self,
        samples: impl Iterator<Item = f64>,
        log: bool,
        padding: Option<f64>,
    ) -> Option<Axis> {
        let scale = Scale::from_key(&self.scale, log);
        let [mut min, mut max] = samples
            .map(|v| scale.transform(v))
            .filter(|v| v.is_finite())
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| {
                [a.min(v), b.max(v)]
            });
        if !min.is_finite() {
            return None;
        }
        let pad = if min == max {
            padding.unwrap_or(0.5).max(0.05 * min.abs())
        } else if padding.is_some() {
            (max - min) * 0.08
        } else {
            0.
        };
        min -= pad;
        max += pad;
        // User limits are expressed in engineering units, then converted with
        // exactly the same mapping as the curves and pointer.
        let ends = [
            self.bounds[0].map_or(min, |v| scale.transform(v)),
            self.bounds[1].map_or(max, |v| scale.transform(v)),
        ];
        let span = ends[1] - ends[0];
        (span.is_finite()
            && span > 0.
            && (ends[0] - 4. * span).is_finite()
            && (ends[1] + 4. * span).is_finite()
            && ends.into_iter().all(|v| scale.inverse(v).is_finite()))
        .then_some(Axis { scale, ends })
    }
}

#[derive(Clone)]
struct Series {
    label: String,
    color: Color,
    width: f32,
    dashed: bool,
}
impl Series {
    fn new(color: Color, dashed: bool) -> Self {
        Self {
            label: String::new(),
            color,
            width: 1.8,
            dashed,
        }
    }
    pub(super) fn name<'a>(&'a self, default: &'a str) -> &'a str {
        if self.label.is_empty() {
            default
        } else {
            &self.label
        }
    }
}

#[derive(Clone)]
struct Panel {
    title: String,
    ordinate: AxisStyle,
    traces: [Series; 2],
}
impl Panel {
    fn new(i: usize) -> Self {
        let first = if i == 2 { CYAN } else { PART };
        Self {
            title: String::new(),
            ordinate: AxisStyle::default(),
            traces: [Series::new(first, false), Series::new(YELLOW, true)],
        }
    }
}

#[derive(Clone)]
pub(super) struct Appearance {
    x: AxisStyle,
    panels: [Panel; 4],
    pub(super) gap: f32,
    margins: [f32; 4], // left, right, top, bottom in logical points
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            x: AxisStyle {
                scale: "sweep".into(),
                ..Default::default()
            },
            panels: std::array::from_fn(Panel::new),
            gap: 7.,
            margins: [74., 19., 10., 29.],
        }
    }
}
impl Appearance {
    pub(super) fn x_domain(&self, s: &Sweep) -> Axis {
        self.x
            .domain(s.points.iter().map(|row| row[0]), s.log, None)
            .unwrap_or_else(|| frequency_domain(s))
    }
    pub(super) fn y_domain(&self, i: usize, s: Option<&Sweep>) -> Axis {
        let default = Axis {
            scale: Scale::Linear,
            ends: [-0.08, 1.08],
        };
        let Some(s) = s else {
            return default;
        };
        let factor = units(i);
        let domain = self.panels[i].ordinate.domain(
            s.points
                .iter()
                .flat_map(|row| columns(i).iter().map(move |&j| row[j] * factor)),
            false,
            Some(if i == 2 { 0.001 } else { 0.5 }),
        );
        domain.unwrap_or(default)
    }
    pub(super) fn caption<'a>(&'a self, i: usize, title: &'a str) -> &'a str {
        if self.panels[i].title.is_empty() {
            title
        } else {
            &self.panels[i].title
        }
    }
    pub(super) fn legend<'a>(
        &'a self,
        i: usize,
        series: usize,
        label: &'a str,
    ) -> (&'a str, Color) {
        let style = &self.panels[i].traces[series];
        (style.name(label), style.color)
    }
    pub(super) fn styled_trace(&self, i: usize, series: usize) -> Stroke<'static> {
        let style = &self.panels[i].traces[series];
        let mut stroke = Stroke::default()
            .with_color(style.color)
            .with_width(style.width);
        if style.dashed {
            stroke.line_dash.segments = &[6., 4.];
        }
        stroke
    }
    pub(super) fn x_label(&self) -> &str {
        &self.x.label
    }
    pub(super) fn y_label(&self, i: usize) -> &str {
        &self.panels[i].ordinate.label
    }
    pub(super) fn bounds(&self, i: usize, b: Rectangle) -> Rectangle {
        let [left, right, top, bottom] = self.margins;
        let (left, right) = (left.min(b.width * 0.34), right.min(b.width * 0.16));
        let top = (top + if self.y_label(i).is_empty() { 0. } else { 14. }).min(b.height * 0.25);
        let bottom =
            (bottom + if self.x_label().is_empty() { 0. } else { 13. }).min(b.height * 0.4);
        Rectangle {
            x: left,
            y: top,
            width: (b.width - left - right).max(1.),
            height: (b.height - top - bottom).max(1.),
        }
    }
}

pub(super) fn columns(plot: usize) -> &'static [usize] {
    match plot {
        0 => &[1],
        1 => &[2],
        2 => &[3, 4],
        _ => &[5],
    }
}
pub(super) fn units(plot: usize) -> f64 {
    if plot == 2 { 1e9 } else { 1. }
}
pub(super) fn count(s: &Sweep) -> usize {
    match s.headers.split(',').count() {
        6 => 4,
        5 => 3,
        _ => 2,
    }
}
pub(super) fn titles(english: bool) -> [&'static str; 4] {
    if english {
        [
            "Magnitude (dB)",
            "Phase (°)",
            "Small-signal noise (nV/√Hz)",
            "Noise figure at 290 K (dB)",
        ]
    } else {
        [
            "Magnitud (dB)",
            "Fase (°)",
            "Ruido de pequeña señal (nV/√Hz)",
            "Figura de ruido a 290 K (dB)",
        ]
    }
}

const COMMON: &[(&str, &str)] = &[
    ("x_scale", "sweep"),
    ("x_from", ""),
    ("x_to", ""),
    ("x_label", ""),
    ("gap", "7"),
    ("left", "74"),
    ("right", "19"),
    ("top", "10"),
    ("bottom", "29"),
];
const LOCAL: &[(&str, &str)] = &[
    ("title", ""),
    ("y_scale", "linear"),
    ("y_from", ""),
    ("y_to", ""),
    ("y_label", ""),
    ("trace1", ""),
    ("trace2", ""),
    ("color1", ""),
    ("color2", ""),
    ("width1", "1.8"),
    ("width2", "1.8"),
    ("dash1", "0"),
    ("dash2", "1"),
];

#[derive(Clone)]
struct Draft {
    common: Fields,
    panels: [Fields; 4],
}
impl Default for Draft {
    fn default() -> Self {
        let make = |defaults: &[(&'static str, &'static str)]| {
            defaults
                .iter()
                .map(|(k, v)| (*k, (*v).into()))
                .collect::<Fields>()
        };
        Self {
            common: make(COMMON),
            panels: std::array::from_fn(|_| make(LOCAL)),
        }
    }
}
impl Draft {
    fn parse(&self, s: &Sweep, english: bool) -> Result<Appearance, String> {
        let tr = |a, b| if english { a } else { b };
        let invalid_limits = tr(
            "Choose increasing axis limits valid for the scale and data.",
            "Usá límites de eje crecientes y válidos para esa escala y datos.",
        );
        let invalid_color = tr(
            "Use #RRGGBB for curve colors, or leave them blank.",
            "Usá #RRGGBB para el color de la curva, o dejalo vacío.",
        );
        let parse = |f: &Fields, k: &str| -> Result<Option<f64>, String> {
            let s = f[k].trim();
            if s.is_empty() {
                Ok(None)
            } else {
                parse_si(s).map(Some).ok_or_else(|| invalid_limits.into())
            }
        };
        let size = |f: &Fields, k: &str, range: std::ops::RangeInclusive<f64>| {
            parse_si(&f[k])
                .filter(|v| range.contains(v))
                .map(|n| n as f32)
                .ok_or_else(|| {
                    format!(
                        "{}: {k} ({}–{})",
                        tr("Invalid size", "Tamaño inválido"),
                        range.start(),
                        range.end()
                    )
                })
        };
        let axis = |f: &Fields, [scale, from, to, label]: [&str; 4]| -> Result<AxisStyle, String> {
            Ok(AxisStyle {
                scale: f[scale].clone(),
                bounds: [parse(f, from)?, parse(f, to)?],
                label: f[label].clone(),
            })
        };
        let mut v = Appearance {
            x: axis(&self.common, ["x_scale", "x_from", "x_to", "x_label"])?,
            gap: size(&self.common, "gap", 0.0..=48.0)?,
            margins: [
                size(&self.common, "left", 50.0..=130.0)?,
                size(&self.common, "right", 8.0..=64.0)?,
                size(&self.common, "top", 0.0..=45.0)?,
                size(&self.common, "bottom", 24.0..=66.0)?,
            ],
            ..Appearance::default()
        };
        if v.x
            .domain(s.points.iter().map(|p| p[0]), s.log, None)
            .is_none()
            || v.x.bounds.iter().flatten().any(|n| *n <= 0.)
        {
            return Err(invalid_limits.into());
        }
        for i in 0..count(s) {
            let f = &self.panels[i];
            let p = &mut v.panels[i];
            p.title = f["title"].clone();
            p.ordinate = axis(f, ["y_scale", "y_from", "y_to", "y_label"])?;
            let factor = units(i);
            let supported_data = s
                .points
                .iter()
                .flat_map(|row| columns(i).iter().map(move |&j| row[j] * factor));
            if p.ordinate
                .domain(
                    supported_data,
                    false,
                    Some(if i == 2 { 0.001 } else { 0.5 }),
                )
                .is_none()
                && (p.ordinate.scale != "linear" || p.ordinate.bounds.iter().any(Option::is_some))
            {
                return Err(format!("{}: {invalid_limits}", titles(english)[i]));
            }
            for (j, [label, c, w, ds]) in [
                ["trace1", "color1", "width1", "dash1"],
                ["trace2", "color2", "width2", "dash2"],
            ]
            .into_iter()
            .take(columns(i).len())
            .enumerate()
            {
                let color = f[c].trim();
                if !color.is_empty() {
                    p.traces[j].color = color
                        .strip_prefix('#')
                        .filter(|s| s.len() == 6)
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                        .map(rgb)
                        .ok_or_else(|| invalid_color.to_owned())?;
                }
                p.traces[j].label = f[label].clone();
                p.traces[j].width = size(f, w, 0.5..=8.)?;
                p.traces[j].dashed = f[ds] == "1";
            }
        }
        Ok(v)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Export {
    Png,
    Svg,
    Pdf,
}
impl Export {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Pdf => "pdf",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Edit {
    Show,
    Close,
    Panel(usize),
    Value(&'static str, String),
    Apply(bool),
    Defaults,
    Export(Export, bool),
}
#[derive(Default)]
pub(super) struct State {
    committed: Draft,
    draft: Option<Draft>,
    selected: usize,
    pub(super) appearance: Appearance,
}
impl State {
    pub(super) fn update(&mut self, change: Edit, sweep: &Sweep) -> Result<bool, String> {
        match change {
            Edit::Show => {
                if self.draft.is_none() {
                    self.draft = Some(self.committed.clone());
                } else {
                    self.draft = None;
                }
            }
            Edit::Close => self.draft = None,
            Edit::Panel(i) => self.selected = i.min(count(sweep) - 1),
            Edit::Value(k, v) => {
                let Some(d) = &mut self.draft else {
                    return Ok(false);
                };
                let f = if d.common.contains_key(k) {
                    &mut d.common
                } else {
                    &mut d.panels[self.selected]
                };
                if f.contains_key(k) {
                    let limit =
                        if matches!(k, "title" | "x_label" | "y_label" | "trace1" | "trace2") {
                            64
                        } else {
                            28
                        };
                    f.insert(
                        k,
                        v.chars().filter(|c| !c.is_control()).take(limit).collect(),
                    );
                }
            }
            Edit::Defaults => self.draft = Some(Draft::default()),
            Edit::Apply(english) => {
                if let Some(d) = &self.draft {
                    let appearance = d.parse(sweep, english)?;
                    let changed =
                        |a: &AxisStyle, b: &AxisStyle| a.scale != b.scale || a.bounds != b.bounds;
                    let reset = changed(&appearance.x, &self.appearance.x)
                        || appearance
                            .panels
                            .iter()
                            .zip(&self.appearance.panels)
                            .any(|(a, b)| changed(&a.ordinate, &b.ordinate));
                    self.appearance = appearance;
                    self.committed = self.draft.take().unwrap();
                    return Ok(reset);
                }
            }
            Edit::Export(_, _) => unreachable!("export is handled by the dialog"),
        }
        Ok(false)
    }
    pub(super) fn open(&self) -> bool {
        self.draft.is_some()
    }
    pub(super) fn options<'a>(&'a self, s: &Sweep, english: bool) -> Option<Element<'a, Msg>> {
        let f = self.draft.as_ref()?;
        let t = |a, b| if english { a } else { b };
        let title = titles(english);
        let edit = |key, value| msg(Event::Bode(Navigation::Figure(Edit::Value(key, value))));
        let field_value = |caption, value: &'a str, key: &'static str| {
            let points = |min, max| Step::engineering(1, 0).bounded(min, max);
            let step = match key {
                "x_from" | "x_to" => Some(Step::precision().bounded(f64::MIN_POSITIVE, f64::MAX)),
                "y_from" | "y_to" => {
                    let step = Step::engineering(1, 1);
                    Some(match f.panels[self.selected]["y_scale"].as_str() {
                        "log" => step.bounded(f64::MIN_POSITIVE, f64::MAX),
                        "logit" => step.bounded(f64::EPSILON, 1. - f64::EPSILON),
                        _ => step,
                    })
                }
                "width1" | "width2" => Some(Step::engineering(1, 1).bounded(0.5, 8.)),
                "gap" => Some(points(0., 48.)),
                "left" => Some(points(50., 130.)),
                "right" => Some(points(8., 64.)),
                "top" => Some(points(0., 45.)),
                "bottom" => Some(points(24., 66.)),
                _ => None,
            };
            let control: Element<'a, Msg> = if let Some(step) = step {
                container(
                    number_input("", value, step, move |v| edit(key, v))
                        .size(13)
                        .padding(6)
                        .style(field_style),
                )
                .id(container::Id::new(format!("bode-figure-{key}")))
                .into()
            } else {
                text_input("", value)
                    .size(13)
                    .padding(6)
                    .style(field_style)
                    .on_input(move |v| edit(key, v))
                    .into()
            };
            field(caption, control)
        };
        let scales = [
            ("sweep", t("Same as sweep", "Igual al barrido")),
            ("linear", t("Linear", "Lineal")),
            ("log", t("Log (positive)", "Log (positivos)")),
            ("symlog", t("Symmetric log", "Log simétrica")),
            ("logit", t("Logit (0–1)", "Logit (0–1)")),
        ];
        let scale = |caption, f: &Fields, key, offset| {
            let available = scales[offset..].to_vec();
            let labels = available
                .iter()
                .map(|(_, label)| *label)
                .collect::<Vec<_>>();
            let current = available
                .iter()
                .find(|(k, _)| *k == f[key])
                .map(|(_, label)| *label);
            field(
                caption,
                pick_list(labels, current, move |label| {
                    edit(
                        key,
                        available
                            .iter()
                            .find(|(_, l)| *l == label)
                            .unwrap()
                            .0
                            .into(),
                    )
                })
                .width(Fill)
                .padding(6)
                .style(ui::selector)
                .text_size(12),
            )
        };
        let controls = |f: &'a Fields, x: bool| {
            let [k0, k1, k2, k3] = if x {
                ["x_scale", "x_from", "x_to", "x_label"]
            } else {
                ["y_scale", "y_from", "y_to", "y_label"]
            };
            column![
                scale(t("Scale", "Escala"), f, k0, usize::from(!x)),
                field_value(
                    t("Minimum (blank: auto)", "Mínimo (vacío: auto)"),
                    &f[k1],
                    k1
                ),
                field_value(
                    t("Maximum (blank: auto)", "Máximo (vacío: auto)"),
                    &f[k2],
                    k2
                ),
                field_value(t("Axis label", "Etiqueta del eje"), &f[k3], k3),
            ]
            .spacing(5)
        };
        let select = pick_list(
            title[..count(s)].to_vec(),
            Some(title[self.selected]),
            move |v| {
                msg(Event::Bode(Navigation::Figure(Edit::Panel(
                    title.iter().position(|n| *n == v).unwrap(),
                ))))
            },
        )
        .width(Fill)
        .style(ui::selector)
        .text_size(12)
        .padding(6);
        let p = &f.panels[self.selected];
        let mut lines = Column::new().spacing(5);
        for (i, [label, color, width, dash]) in [
            ["trace1", "color1", "width1", "dash1"],
            ["trace2", "color2", "width2", "dash2"],
        ]
        .into_iter()
        .take(columns(self.selected).len())
        .enumerate()
        {
            lines = lines
                .push(
                    text(if self.selected == 2 {
                        if i == 0 {
                            t("Output-referred", "Referido a la salida")
                        } else {
                            t("Input-referred", "Referido a la entrada")
                        }
                    } else {
                        t("Curve", "Curva")
                    })
                    .size(12),
                )
                .push(field_value(t("Name", "Nombre"), &p[label], label))
                .push(field_value(
                    t("Color (#RRGGBB)", "Color (#RRGGBB)"),
                    &p[color],
                    color,
                ))
                .push(field_value(
                    t("Width (points)", "Grosor (puntos)"),
                    &p[width],
                    width,
                ))
                .push(
                    checkbox(t("Dashed", "Discontinua"), p[dash] == "1")
                        .on_toggle(move |v| edit(dash, u8::from(v).to_string()))
                        .style(ui::check_style)
                        .text_size(12),
                );
        }
        Some(
            scrollable(
                column![
                    row![
                        choice(
                            t("Apply", "Aplicar"),
                            msg(Event::Bode(Navigation::Figure(Edit::Apply(english)))),
                            true
                        ),
                        action(
                            t("Cancel", "Cancelar"),
                            msg(Event::Bode(Navigation::Figure(Edit::Close)))
                        ),
                        action(
                            t("Defaults", "Predeterminados"),
                            msg(Event::Bode(Navigation::Figure(Edit::Defaults)))
                        ),
                    ]
                    .spacing(5),
                    group(
                        t("Shared frequency axis (Hz)", "Eje de frecuencia común (Hz)"),
                        controls(&f.common, true)
                    ),
                    group(
                        t("Chart", "Gráfica"),
                        column![
                            select,
                            field_value(t("Title", "Título"), &p["title"], "title"),
                            controls(p, false),
                            lines
                        ]
                        .spacing(6)
                    ),
                    group(
                        t("Figure layout (points)", "Distribución (puntos)"),
                        column![
                            field_value(t("Chart gap", "Separación"), &f.common["gap"], "gap"),
                            field_value(
                                t("Left margin", "Margen izquierdo"),
                                &f.common["left"],
                                "left"
                            ),
                            field_value(
                                t("Right margin", "Margen derecho"),
                                &f.common["right"],
                                "right"
                            ),
                            field_value(
                                t("Top margin", "Margen superior"),
                                &f.common["top"],
                                "top"
                            ),
                            field_value(
                                t("Bottom margin", "Margen inferior"),
                                &f.common["bottom"],
                                "bottom"
                            ),
                        ]
                        .spacing(5)
                    ),
                ]
                .spacing(8)
                .padding([0, 6]),
            )
            .width(334)
            .into(),
        )
    }
}

pub(super) trait Painter {
    fn rectangle(&mut self, at: Point, size: Size, color: Color);
    fn stroke_path(&mut self, path: &Shape, stroke: Stroke<'_>);
    fn label(&mut self, label: canvas::Text);
}
impl Painter for Frame<Renderer> {
    fn rectangle(&mut self, at: Point, size: Size, color: Color) {
        self.fill_rectangle(at, size, color);
    }
    fn stroke_path(&mut self, path: &Shape, stroke: Stroke<'_>) {
        use canvas::path::lyon_path::Event;
        if let Some(Event::Begin { at }) = path.raw().iter().next()
            && let canvas::Style::Solid(color) = stroke.style
            && path.raw().iter().all(|e| match e {
                Event::Begin { at: p } => p.y == at.y,
                Event::Line { from, to } => from.y == at.y && to.y == at.y,
                Event::End { .. } => true,
                _ => false,
            })
        {
            // Exact constant gain/phase/noise has a zero-height stroke bound
            // and is discarded by Tiny-Skia before it considers line width.
            let mut phase = 0_f32;
            for event in path.raw().iter() {
                if matches!(event, Event::Begin { .. }) {
                    phase = 0.;
                }
                let Event::Line { from, to } = event else {
                    continue;
                };
                let a = from.x.min(to.x);
                let end = from.x.max(to.x);
                let mut x = a;
                let yr = at.y - stroke.width / 2.;
                if stroke.line_dash.segments.is_empty() {
                    if end > a {
                        self.fill_rectangle(
                            Point::new(a, yr),
                            Size::new(end - a, stroke.width),
                            color,
                        );
                    }
                } else {
                    // Same 6/4 pattern as the vector path. Continue the
                    // pattern across sample segments, even when oversampled.
                    while end - x > 1e-5 {
                        let stop = if phase < 6. { 6. } else { 10. };
                        let width = (stop - phase).min(end - x);
                        if width <= 1e-5 {
                            phase = stop % 10.;
                            continue;
                        }
                        if phase < 6. {
                            self.fill_rectangle(
                                Point::new(x, yr),
                                Size::new(width, stroke.width),
                                color,
                            );
                        }
                        phase = (phase + width) % 10.;
                        x += width;
                    }
                }
            }
            return;
        }
        self.stroke(path, stroke);
    }
    fn label(&mut self, label: canvas::Text) {
        self.fill_text(label);
    }
}

struct Svg(String);
impl Painter for Svg {
    fn rectangle(&mut self, at: Point, size: Size, color: Color) {
        use std::fmt::Write;
        let ink = svg_color(color);
        let _ = write!(
            self.0,
            r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" fill="{ink}" opacity="{:.4}"/>"#,
            at.x, at.y, size.width, size.height, color.a
        );
    }
    fn stroke_path(&mut self, path: &Shape, stroke: Stroke<'_>) {
        use canvas::path::lyon_path::Event;
        use std::fmt::Write;
        let canvas::Style::Solid(color) = stroke.style else {
            return;
        };
        let ink = svg_color(color);
        let _ = write!(
            self.0,
            r#"<path fill="none" stroke="{ink}" stroke-opacity="{:.4}" stroke-width="{:.3}""#,
            color.a, stroke.width
        );
        if !stroke.line_dash.segments.is_empty() {
            let dash = stroke
                .line_dash
                .segments
                .iter()
                .map(f32::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            let _ = write!(self.0, r#" stroke-dasharray="{dash}""#);
        }
        self.0.push_str(" d=\"");
        for e in path.raw().iter() {
            match e {
                Event::Begin { at } => {
                    let _ = write!(self.0, "M{:.3} {:.3}", at.x, at.y);
                }
                Event::Line { to, .. } => {
                    let _ = write!(self.0, "L{:.3} {:.3}", to.x, to.y);
                }
                Event::Quadratic { ctrl, to, .. } => {
                    let _ = write!(
                        self.0,
                        "Q{:.3} {:.3} {:.3} {:.3}",
                        ctrl.x, ctrl.y, to.x, to.y
                    );
                }
                Event::Cubic {
                    ctrl1, ctrl2, to, ..
                } => {
                    let _ = write!(
                        self.0,
                        "C{:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
                        ctrl1.x, ctrl1.y, ctrl2.x, ctrl2.y, to.x, to.y
                    );
                }
                Event::End { close: true, .. } => self.0.push('Z'),
                Event::End { .. } => {}
            }
        }
        self.0.push_str("\"/>");
    }
    fn label(&mut self, label: canvas::Text) {
        use iced::alignment::Horizontal;
        use std::fmt::Write;
        let anchor = match label.horizontal_alignment {
            Horizontal::Center => "middle",
            Horizontal::Right => "end",
            _ => "start",
        };
        let weight = if label.font.weight == iced::font::Weight::Bold {
            "bold"
        } else {
            "normal"
        };
        let _ = write!(
            self.0,
            r#"<text x="{:.3}" y="{:.3}" text-anchor="{anchor}" font-family="sans-serif" font-size="{:.3}" font-weight="{weight}" fill="{}">{}</text>"#,
            label.position.x,
            label.position.y + label.size.0 * 0.87,
            label.size.0,
            svg_color(label.color),
            xml(&label.content)
        );
    }
}
fn svg_color(c: Color) -> String {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn export_bounds(n: usize, gap: f32, size: Size) -> Vec<Rectangle> {
    let h = (size.height - (n - 1) as f32 * gap) / n as f32;
    (0..n)
        .map(|i| Rectangle {
            x: 0.,
            y: i as f32 * (h + gap),
            width: size.width,
            height: h,
        })
        .collect()
}
const FIGURE_SIZE: Size = Size {
    width: 820.,
    height: 680.,
};

fn panels(
    s: &Sweep,
    appearance: &Appearance,
    english: bool,
    mut emit: impl FnMut(usize, Rectangle, &str),
) {
    let count = count(s);
    for (i, b) in export_bounds(count, appearance.gap, FIGURE_SIZE)
        .into_iter()
        .enumerate()
    {
        emit(i, b, appearance.caption(i, titles(english)[i]));
    }
}

pub(super) fn svg(
    s: &Sweep,
    appearance: &Appearance,
    english: bool,
    mut paint: impl FnMut(usize, &mut dyn Painter, Rectangle),
) -> String {
    use std::fmt::Write;
    let Size { width, height } = FIGURE_SIZE;
    let mut out = Svg(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><title>NODALAB Bode</title>"#
    ));
    out.rectangle(Point::ORIGIN, FIGURE_SIZE, INK);
    panels(s, appearance, english, |i, b, title| {
        let _ = write!(out.0, r#"<g transform="translate(0 {:.3})">"#, b.y);
        heading(&mut out, appearance, english, i, title, b.width);
        paint(
            i,
            &mut out,
            Rectangle::with_size(Size::new(b.width, b.height - 22.)),
        );
        out.0.push_str("</g>");
    });
    out.0.push_str("</svg>");
    out.0
}

fn heading(
    f: &mut dyn Painter,
    style: &Appearance,
    english: bool,
    i: usize,
    title: &str,
    width: f32,
) {
    f.label(canvas::Text {
        position: Point::new(width / 2., 2.),
        content: title.into(),
        size: 14.into(),
        horizontal_alignment: iced::alignment::Horizontal::Center,
        font: bold(),
        color: WHITE,
        ..Default::default()
    });
    if i == 2 {
        for (j, (x, text)) in [
            (10., if english { "Output" } else { "Salida" }),
            (width - 10., if english { "Input" } else { "Entrada" }),
        ]
        .into_iter()
        .enumerate()
        {
            let (name, color) = style.legend(i, j, text);
            f.label(canvas::Text {
                position: Point::new(x, 2.),
                content: name.into(),
                size: 11.into(),
                color,
                horizontal_alignment: if j == 0 {
                    iced::alignment::Horizontal::Left
                } else {
                    iced::alignment::Horizontal::Right
                },
                ..Default::default()
            });
        }
    }
}

fn paper_trace(c: Color) -> Color {
    let mut c = if c == PART {
        rgb(0x24599a)
    } else if c == CYAN {
        rgb(0x006b73)
    } else if c == YELLOW {
        rgb(0x994500)
    } else {
        c
    };
    // Keep user hues unless the ink would be unreadable on white paper.
    while 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b > 0.47 {
        c.r *= 0.9;
        c.g *= 0.9;
        c.b *= 0.9;
    }
    c
}

// Background remains transparent in both print-oriented artwork formats.
fn paper_rect(color: Color) -> Option<Color> {
    if color == BODY || color == INK {
        return None;
    }
    Some(if color == WHITE {
        rgb(0x333333)
    } else if color == MUTED {
        rgb(0x6b7280)
    } else if color.a < 1. {
        rgb(0xe4e6e8)
    } else {
        rgb(0xc0c5cb)
    })
}

fn paper_label(color: Color) -> Color {
    if color == WHITE || color == MUTED {
        rgb(0x20252b)
    } else {
        paper_trace(color)
    }
}

fn draw_paper_panels<P: Painter>(
    out: &mut P,
    s: &Sweep,
    appearance: &Appearance,
    english: bool,
    offset: impl Fn(&mut P, f32),
    mut paint: impl FnMut(usize, &mut dyn Painter, Rectangle),
) {
    panels(s, appearance, english, |i, b, title| {
        offset(out, b.y);
        heading(out, appearance, english, i, title, b.width);
        paint(
            i,
            out,
            Rectangle::with_size(Size::new(b.width, b.height - 22.)),
        );
    });
}

#[path = "bode_png.rs"]
mod raster;
pub(super) use raster::write_plot as png;

#[path = "bode_pdf.rs"]
mod paper;
pub(super) use paper::write_plot as pdf;
