//! Native Iced typesetting for the two power-factor correction formulas.
use super::*;
use crate::number_input::{Step, input as number_input};
use iced::widget::{Text, button, column, horizontal_rule, overlay::menu, rule};

#[derive(Clone, Copy)]
pub(super) struct PowerColors {
    pub text: Color,
    pub muted: Color,
    pub graph: Color,
    pub edge: Color,
    pub accent: Color,
    pub voltage: Color,
    pub current: Color,
    pub wire: Color,
    surface: Color,
}

impl PowerColors {
    pub(super) fn new(a: &App) -> Self {
        let theme = a.appearance.scheme();
        Self {
            text: theme.color("text"),
            muted: theme.color("text_dim"),
            graph: theme.color("bg"),
            surface: theme.color("comp_body"),
            edge: theme.color("panel_brd"),
            accent: theme.color("comp_sel"),
            voltage: theme.color("voltage"),
            current: theme.color("current"),
            wire: theme.color("wire"),
        }
    }
}

fn mix(base: Color, toward: Color, amount: f32) -> Color {
    let mix = |from: f32, to: f32| from + (to - from) * amount;
    Color::from_rgb(
        mix(base.r, toward.r),
        mix(base.g, toward.g),
        mix(base.b, toward.b),
    )
}

fn contrasting(bg: Color) -> Color {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(bg.r) + 0.7152 * linear(bg.g) + 0.0722 * linear(bg.b);
    if luminance > 0.179 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

fn button_style(c: PowerColors, primary: bool, status: button::Status) -> button::Style {
    let base = if primary {
        c.accent
    } else {
        mix(c.surface, c.text, 0.065)
    };
    let text_color = if primary { contrasting(base) } else { c.text };
    let bg = match status {
        button::Status::Hovered => mix(base, text_color, 0.12),
        button::Status::Pressed => mix(base, text_color, 0.20),
        _ => base,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: if primary { contrasting(bg) } else { text_color },
        border: iced::Border {
            color: if primary {
                mix(base, text_color, 0.30)
            } else {
                mix(c.edge, c.text, 0.32)
            },
            radius: 5.0.into(),
            width: 1.,
        },
        ..Default::default()
    }
}

pub(super) fn power_button(
    title: &'static str,
    event: Msg,
    c: PowerColors,
    primary: bool,
) -> button::Button<'static, Msg> {
    let label = text(title).size(13);
    button(if primary { label.font(bold()) } else { label })
        .padding([7, 11])
        .style(move |_, status| button_style(c, primary, status))
        .on_press(event)
}

pub(super) fn power_field<'a>(f: &'a Fields, theme: &Theme) -> Element<'a, Msg> {
    let t = theme.clone();
    number_input(
        "",
        &f["pf"],
        Step::engineering(1, 2).bounded(0.01, 1.),
        |s| msg(Event::Edit("pf", s)),
    )
    .size(13)
    .padding(6)
    .style(move |_, status| text_input::default(&t, status))
    .on_submit(msg(Event::Accept))
    .into()
}

pub(super) fn power_pick<'a>(
    f: &'a Fields,
    key: &'static str,
    options: Vec<String>,
    theme: &Theme,
) -> Element<'a, Msg> {
    let (t, drop) = (theme.clone(), theme.clone());
    pick_list(options, f.get(key).cloned(), move |s| {
        msg(Event::Edit(key, s))
    })
    .text_size(12)
    .padding(6)
    .width(Fill)
    .style(move |_, status| pick_list::default(&t, status))
    .menu_style(move |_| menu::default(&drop))
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shunt {
    Capacitor,
    Inductor,
}

#[derive(Clone, Copy, Debug)]
struct CorrectionMath {
    kind: Shunt,
    hz: f64,
    rms: f64,
    q_before: f64,
    q_after: f64,
    q_added: f64,
    omega: f64,
    actual: f64,
    normalized: f64,
    pf: f64,
}

impl CorrectionMath {
    fn new(s: &Snapshot, q: f64, normalized: f64) -> Self {
        let rms = s.sources[0].rms;
        let q_added = q - s.q;
        let (kind, actual) = if q_added < 0. {
            (Shunt::Capacitor, normalized / rms.powi(2))
        } else {
            (Shunt::Inductor, normalized * rms.powi(2))
        };
        Self {
            kind,
            hz: s.hz,
            rms,
            q_before: s.q,
            q_after: q,
            q_added,
            omega: TAU * s.hz,
            actual,
            normalized,
            pf: displacement(s.p, q).unwrap_or(1.),
        }
    }

    fn substitutions(self) -> (String, String) {
        let delta = format!("{} var", operand(self.q_added.abs()));
        let omega = format!("({} rad·s⁻¹)", operand(self.omega));
        let voltage = format!("({} V)²", operand(self.rms));
        match self.kind {
            Shunt::Capacitor => (delta, format!("{omega} · {voltage}")),
            Shunt::Inductor => (voltage, format!("{omega} · ({delta})")),
        }
    }
}

fn operand(value: f64) -> String {
    let v = if value == 0. || (1e-3..1e5).contains(&value.abs()) {
        format!("{value:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        format!("{value:.4e}")
    };
    v.replace('-', "−")
}

fn quantity(value: f64, unit: &str, digits: usize) -> String {
    let (scale, prefix) = [
        (1e3, "k"),
        (1., ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
    ]
    .into_iter()
    .find(|(scale, _)| value.abs() >= *scale)
    .unwrap_or((1e-12, "p"));
    let x = value / scale;
    let shown = if x != 0. && x.abs() < 0.5 * 10f64.powi(-(digits as i32)) {
        format!("{x:.3e}")
    } else {
        format!("{x:.digits$}")
    };
    format!("{shown} {prefix}{unit}")
}

fn math(value: impl Into<String>, color: Color) -> Text<'static> {
    text(value.into())
        .size(15)
        .color(color)
        .wrapping(iced::widget::text::Wrapping::None)
        .shaping(iced::widget::text::Shaping::Advanced)
}

fn variable(value: &'static str, color: Color) -> Text<'static> {
    math(value, color).font(iced::Font {
        style: iced::font::Style::Italic,
        ..iced::Font::DEFAULT
    })
}

fn voltage_squared(color: Color) -> Element<'static, Msg> {
    row![
        variable("V", color),
        column![math("2", color).size(10), math("rms", color).size(9)].spacing(0)
    ]
    .align_y(Center)
    .into()
}

fn fraction(
    numerator: Element<'static, Msg>,
    denominator: Element<'static, Msg>,
    width: f32,
    color: Color,
) -> Element<'static, Msg> {
    column![
        container(numerator).center_x(Fill),
        // Rule is a filled rectangle, not an axis-aligned stroke that some
        // renderers cull when its bounding box has zero height.
        horizontal_rule(2).style(move |_| rule::Style {
            color,
            width: 1,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Padded(3)
        }),
        container(denominator).center_x(Fill)
    ]
    .width(width)
    .spacing(2)
    .into()
}

pub(super) fn card(
    a: &App,
    colors: PowerColors,
    s: &Snapshot,
    q: f64,
    normalized: f64,
    digits: usize,
) -> Element<'static, Msg> {
    let t = |en, es| a.tr(en, es);
    let m = CorrectionMath::new(s, q, normalized);
    let fg = colors.text;
    let (element, unit, part) = match m.kind {
        Shunt::Capacitor => ("C", "F", t("Parallel capacitor", "Capacitor en paralelo")),
        Shunt::Inductor => ("L", "H", t("Parallel inductor", "Inductor en paralelo")),
    };
    let (top, bottom) = match m.kind {
        Shunt::Capacitor => (
            math("|ΔQ|", fg).into(),
            row![math("ω ·", fg), voltage_squared(fg)]
                .spacing(5)
                .align_y(Center)
                .into(),
        ),
        Shunt::Inductor => (voltage_squared(fg), math("ω · |ΔQ|", fg).into()),
    };
    let (num, den) = m.substitutions();
    let numeric_width =
        (7.7 * num.chars().count().max(den.chars().count()) as f32 + 20.).clamp(132., 352.);
    let delta = format!(
        "ΔQ = Q′ − Q = {} var     ·     Q′ = {} var",
        operand(m.q_added),
        operand(m.q_after),
    );
    let omega = format!(
        "ω = 2πf = 2π({} Hz) ≈ {} rad·s⁻¹",
        operand(m.hz),
        operand(m.omega)
    );
    let nval = quantity(m.normalized, unit, digits);
    let actual = quantity(m.actual, unit, digits);
    let normalized_label = t("At 1 V RMS", "A 1 V eficaz");
    let result_label = t("Resulting PF", "FP resultante");
    let rms_label = t("RMS", "eficaz");
    let prior = format!("Q = {} var", operand(m.q_before));
    let detail = format!(
        "{result_label} = {:.digits$}    ·    {} V {rms_label}    ·    {normalized_label}: {nval}",
        m.pf,
        operand(m.rms)
    );
    container(
        column![
            row![
                text(part).font(bold()).size(13).color(fg),
                horizontal_space(),
                text(prior).size(12).color(colors.muted)
            ]
            .align_y(Center),
            text(delta).size(13).color(fg),
            text(omega).size(13).color(fg),
            row![
                variable(element, fg).size(19),
                math("=", fg),
                fraction(top, bottom, 96., fg),
                math("=", fg),
                fraction(
                    math(num, fg).into(),
                    math(den, fg).into(),
                    numeric_width,
                    fg
                ),
                math("≈", fg),
                math(actual, fg).size(17).font(bold()),
            ]
            .width(Fill)
            .spacing(8)
            .align_y(Center),
            text(detail).size(12).color(colors.muted),
        ]
        .spacing(4),
    )
    .width(Fill)
    .padding([8, 11])
    .style(move |_| {
        container::Style::default()
            .background(colors.surface)
            .border(iced::Border {
                color: colors.edge,
                width: 1.,
                radius: 6.0.into(),
            })
    })
    .into()
}

#[test]
fn controls_have_visible_shape_and_calculate_is_distinct() {
    let a = App::new();
    let c = PowerColors::new(&a);
    let reset = button_style(c, false, button::Status::Active);
    let solve = button_style(c, true, button::Status::Active);
    assert_eq!(reset.border.width, 1.);
    assert_eq!(solve.border.width, 1.);
    assert!(reset.background.is_some() && solve.background.is_some());
    assert_ne!(reset.background, solve.background);
}

#[test]
fn corrections_show_actual_numbers_and_swap_fraction_terms() {
    let source = Source {
        name: "VAC1".into(),
        rms: 200.,
        p: 5000.,
        q: -8660.254037844385,
    };
    let s = Snapshot {
        hz: 60.,
        p: source.p,
        q: source.q,
        pure_ac: true,
        sources: vec![source],
    };
    let l = CorrectionMath::new(&s, 0., 1. / (TAU * 60. * s.q.abs()));
    assert_eq!(l.kind, Shunt::Inductor);
    assert_eq!(l.q_added, -s.q);
    assert_eq!(l.substitutions().0, "(200 V)²");
    assert_eq!(l.substitutions().1, "(376.9911 rad·s⁻¹) · (8660.254 var)");
    assert_eq!(quantity(l.actual, "H", 4), "12.2518 mH");
    assert_eq!(quantity(l.normalized, "H", 4), "306.2938 nH");

    let q = -11_456.4392373896;
    let c = CorrectionMath::new(&s, q, (s.q - q) / (TAU * 60.));
    assert_eq!(c.kind, Shunt::Capacitor);
    assert!(c.q_added < 0.);
    assert_eq!(c.substitutions().0, "2796.1852 var");
    assert_eq!(c.substitutions().1, "(376.9911 rad·s⁻¹) · (200 V)²");
    assert_eq!(quantity(c.actual, "F", 4), "185.4278 µF");
    assert_eq!(quantity(c.normalized, "F", 4), "7.4171 F");
}
