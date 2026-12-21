//! Semiconductor symbols corresponding to the Qt schematic painter.
//! These replace silhouettes only; the document keeps its existing pin geometry.
use super::*;

pub(super) fn handles(k: &str) -> bool {
    matches!(
        k,
        "D" | "BRIDGE"
            | "REGULATOR"
            | "TEMP_SENSOR"
            | "BJT_NPN"
            | "BJT_PNP"
            | "NMOS"
            | "PMOS"
            | "OPAMP"
            | "TL082"
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Cathode {
    Straight,
    Zener,
    Schottky,
}

fn cathode(kind: &str) -> Cathode {
    if catalog::model(kind)["diode"][3]
        .as_f64()
        .is_some_and(|knee| knee > 0.)
    {
        Cathode::Zener
    } else if matches!(kind, "BAT54" | "SS14") {
        Cathode::Schottky
    } else {
        Cathode::Straight
    }
}

struct Symbol<'a> {
    c: &'a Value,
    m: &'a Map,
    outline: Color,
    ink: Color,
    wire: Color,
    body: Color,
    text: Color,
    mute: Color,
    zoom: f32,
    width: f32,
}

impl Symbol<'_> {
    fn pt(&self, p: Pt) -> Point {
        self.m.pt(transform(self.c, p))
    }

    fn line(&self, f: &mut Ink<'_>, a: Pt, b: Pt, color: Color) {
        draw_symbol_line(f, self.pt(a), self.pt(b), color, self.width);
    }

    fn shape(&self, f: &mut Ink<'_>, points: &[Pt], fill: Color) {
        let path = Path::new(|p| {
            p.move_to(self.pt(points[0]));
            for &point in &points[1..] {
                p.line_to(self.pt(point));
            }
            p.close();
        });
        f.fill(&path, fill);
        f.stroke(
            &path,
            Stroke::default()
                .with_color(self.outline)
                .with_width(self.width),
        );
    }

    fn rect(&self, f: &mut Ink<'_>, x: f64, y: f64) {
        self.shape(f, &[(-x, -y), (x, -y), (x, y), (-x, y)], self.body);
    }

    fn circle(&self, f: &mut Ink<'_>, radius: f32) {
        let circle = Path::circle(self.pt((0., 0.)), radius * self.zoom);
        f.fill(&circle, self.body);
        f.stroke(
            &circle,
            Stroke::default()
                .with_color(self.outline)
                .with_width(self.width),
        );
    }

    fn mark(&self, f: &mut Ink<'_>, at: Pt, value: &str, tint: Color, size: f32) {
        if self.zoom > 0.32 {
            label(f, self.pt(at), value, tint, size * self.zoom);
        }
    }

    fn name(&self, f: &mut Ink<'_>, y: f64) {
        self.mark(f, (0., y), name(self.c), self.text, 11.);
    }

    fn detail(&self, f: &mut Ink<'_>, y: f64, detail: &str) {
        self.mark(f, (0., y), detail, self.mute, 10.);
    }

    fn diode(&self, f: &mut Ink<'_>) {
        let (dx, dy) = (DIODE_HALF_WIDTH, DIODE_HALF_HEIGHT);
        for (a, b) in [((-40., 0.), (-dx, 0.)), ((dx, 0.), (40., 0.))] {
            self.line(f, a, b, self.wire);
        }
        self.shape(f, &DIODE_TRIANGLE, self.body);
        self.line(f, (dx, -dy), (dx, dy), self.outline);
        let kind = kind(self.c);
        match cathode(kind) {
            Cathode::Zener => {
                self.line(f, (dx, -dy), (dx - 5., -dy - 4.), self.outline);
                self.line(f, (dx, dy), (dx + 5., dy + 4.), self.outline);
            }
            Cathode::Schottky => {
                for (a, b, c) in [
                    ((dx, -dy), (dx + 5., -dy), (dx + 5., -dy + 4.)),
                    ((dx, dy), (dx - 5., dy), (dx - 5., dy - 4.)),
                ] {
                    self.line(f, a, b, self.outline);
                    self.line(f, b, c, self.outline);
                }
            }
            Cathode::Straight => {}
        }
        self.name(f, -25.);
        if kind != "D" {
            self.detail(f, 25., kind);
        } else if value(self.c) != 0. {
            self.detail(f, 25., &si(value(self.c), string(self.c, "unit")));
        }
    }

    fn rectifier(&self, f: &mut Ink<'_>) {
        let left = (-40., 0.);
        let top = (0., -40.);
        let right = (40., 0.);
        let bottom = (0., 40.);
        for (pin, edge) in [
            ((-60., 0.), left),
            ((60., 0.), right),
            ((0., -60.), top),
            ((0., 60.), bottom),
        ] {
            self.line(f, pin, edge, self.wire);
        }
        self.shape(f, &[top, right, bottom, left], self.body);
        for (a, b) in [(left, top), (right, top), (bottom, left), (bottom, right)] {
            let center = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
            let along = (
                (b.0 - a.0) / 40. * 6. / 2_f64.sqrt(),
                (b.1 - a.1) / 40. * 6. / 2_f64.sqrt(),
            );
            let cross = (-along.1 * 0.7, along.0 * 0.7);
            let tip = (center.0 + along.0, center.1 + along.1);
            let base = (center.0 - along.0, center.1 - along.1);
            self.shape(
                f,
                &[
                    tip,
                    (base.0 + cross.0, base.1 + cross.1),
                    (base.0 - cross.0, base.1 - cross.1),
                ],
                self.ink,
            );
            self.line(
                f,
                (tip.0 + cross.0, tip.1 + cross.1),
                (tip.0 - cross.0, tip.1 - cross.1),
                self.outline,
            );
        }
        for (at, label) in [
            ((-52., -13.), "AC1"),
            ((52., -13.), "AC2"),
            ((17., -52.), "DC+"),
            ((17., 52.), "DC−"),
        ] {
            self.mark(f, at, label, self.text, 9.);
        }
        self.name(f, 0.);
    }

    fn regulator(&self, f: &mut Ink<'_>) {
        for (pin, edge) in [
            ((-50., 0.), (-32., 0.)),
            ((0., 36.), (0., 18.)),
            ((50., 0.), (32., 0.)),
        ] {
            self.line(f, pin, edge, self.wire);
        }
        self.rect(f, 32., 18.);
        let kind = kind(self.c);
        let (vin, gnd) = regulator_labels(kind);
        for (at, label) in [
            ((-46., -13.), vin),
            ((46., -13.), "OUT 3"),
            ((21., 32.), gnd),
        ] {
            self.mark(f, at, label, self.text, 9.);
        }
        self.mark(f, (0., 0.), kind, self.text, 12.);
        self.name(f, -26.);
    }

    fn temperature(&self, f: &mut Ink<'_>) {
        self.rect(f, 28., 16.);
        for (pin, edge, at, caption) in [
            ((40., 0.), (28., 0.), (14., 0.), "OUT"),
            ((-40., 10.), (-28., 10.), (-14., 10.), "GND"),
            ((-40., -10.), (-28., -10.), (-14., -10.), "V+"),
        ] {
            self.line(f, pin, edge, self.wire);
            self.mark(f, at, caption, self.ink, 9.);
        }
        self.name(f, -25.);
        self.detail(f, 25., &format!("{} · {} °C", kind(self.c), value(self.c)));
    }

    fn transistor(&self, f: &mut Ink<'_>, k: &str) {
        self.circle(f, 19.);
        let bipolar = matches!(k, "BJT_NPN" | "BJT_PNP");
        let names = if bipolar {
            ["C", "E", "B"]
        } else {
            ["D", "S", "G"]
        };
        let target = if bipolar { -8. } else { -10. };
        self.line(f, (-40., 0.), (target, 0.), self.wire);
        if bipolar {
            self.line(f, (-8., -13.), (-8., 13.), self.wire);
            self.line(f, (-8., -7.), (40., -21.), self.wire);
            self.line(f, (-8., 6.), (40., 21.), self.wire);
            let (tip, wings) = emitter_arrow(k == "BJT_NPN");
            for wing in wings {
                self.line(f, wing, tip, self.outline);
            }
        } else {
            self.line(f, (-8., -11.), (-8., 11.), self.outline);
            for (y, t) in [(-1., -1.), (1., 1.)] {
                self.line(f, (-4., 3. * y), (-4., 11. * t), self.outline);
                self.line(f, (-4., 6. * y), (40., 21. * t), self.wire);
            }
            let (tip, base) = if k == "NMOS" { (4., -2.) } else { (-2., 4.) };
            let wing_x = (tip + base) / 2.;
            self.line(f, (base, 0.), (tip, 0.), self.outline);
            for y in [-3., 3.] {
                self.line(f, (wing_x, y), (tip, 0.), self.outline);
            }
        }
        for (point, name) in [
            ((51., -23.), names[0]),
            ((51., 29.), names[1]),
            ((-50., 6.), names[2]),
        ] {
            self.mark(f, point, name, self.text, 9.);
        }
        self.name(f, -27.);
        let kind = kind(self.c);
        if kind != k {
            self.detail(f, 26., kind);
        } else if value(self.c) != 0. {
            self.detail(f, 25., &si(value(self.c), string(self.c, "unit")));
        }
    }

    fn opamp(&self, f: &mut Ink<'_>, powered: bool) {
        let (a, b, x, y) = if powered {
            (35., 28., 50., 18.)
        } else {
            (30., 21., 40., 10.)
        };
        self.shape(f, &[(-a, -b), (-a, b), (a, 0.)], self.body);
        self.line(f, (a, 0.), (x, 0.), self.wire);
        for sign in [-1., 1.] {
            self.line(f, (-x, sign * y), (-a, sign * y), self.wire);
            self.mark(
                f,
                (-a + 12., sign * (b - 9.)),
                if sign < 0. { "+" } else { "−" },
                self.ink,
                11.,
            );
            if powered {
                self.line(f, (0., sign * b / 2.), (0., sign * 44.), self.wire);
                self.mark(
                    f,
                    (11., sign * 50.),
                    if sign < 0. { "V+" } else { "V−" },
                    self.text,
                    9.,
                );
            }
        }
        self.mark(f, (x + 17., 0.), "OUT", self.text, 9.);
        for (at, caption) in [
            ((-x - 15., -y - 6.), if powered { "IN+" } else { "V+" }),
            ((-x - 15., y + 7.), if powered { "IN−" } else { "V−" }),
        ] {
            self.mark(f, at, caption, self.text, 9.);
        }
        let kind = kind(self.c);
        if !powered {
            self.name(f, -27.);
            if value(self.c) != 0. {
                self.detail(f, 25., &si(value(self.c), string(self.c, "unit")));
            }
        } else if kind == "TL082" {
            let unit = string(self.c, "tl082_unit");
            self.mark(
                f,
                (0., 0.),
                if unit == "B" { "B" } else { "A" },
                self.mute,
                11.,
            );
            self.name(f, -52.);
        } else {
            self.mark(
                f,
                (0., -52.),
                &format!("{} {kind}", name(self.c)),
                self.text,
                11.,
            );
        }
    }
}

fn emitter_arrow(outwards: bool) -> (Pt, [Pt; 2]) {
    let dx = 48_f64;
    let dy = 15_f64;
    let len = dx.hypot(dy);
    let sign = if outwards { 1. } else { -1. };
    let u = (dx / len * sign, dy / len * sign);
    let p = (-u.1, u.0);
    let center = (16., 13.5);
    let tip = (center.0 + 6. * u.0, center.1 + 6. * u.1);
    let wings = [4., -4.].map(|w| (tip.0 - 8. * u.0 + w * p.0, tip.1 - 8. * u.1 + w * p.1));
    (tip, wings)
}

fn regulator_labels(k: &str) -> (&'static str, &'static str) {
    if k == "7912" {
        ("IN 2", "GND 1")
    } else {
        ("IN 1", "GND 2")
    }
}

pub(super) fn draw(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    selected: bool,
    scheme: Option<&preferences::Scheme>,
) {
    let tone = |key, default| scheme.map_or(default, |p| p.color(key));
    let ink = tone("component", PART);
    let z = m.scale as f32;
    let style = Symbol {
        c,
        m,
        outline: if selected {
            tone("comp_sel", BLUE)
        } else {
            ink
        },
        ink,
        wire: tone("wire", WIRE),
        body: tone("comp_body", BODY),
        text: tone("text", WHITE),
        mute: tone("text_dim", MUTED),
        zoom: z,
        width: (2. * z).clamp(1.4, 3.4),
    };
    match catalog::symbol(kind(c)) {
        "D" => style.diode(f),
        "BRIDGE" => style.rectifier(f),
        "REGULATOR" => style.regulator(f),
        "TEMP_SENSOR" => style.temperature(f),
        k @ ("BJT_NPN" | "BJT_PNP" | "NMOS" | "PMOS") => style.transistor(f, k),
        "OPAMP" => style.opamp(f, false),
        "TL082" => style.opamp(f, true),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_diode_kinds_and_transistor_orientation_match_qt() {
        let qt_diodes = catalog::picker_items("semi", true)
            .into_iter()
            .filter(|(_, k)| catalog::symbol(k) == "D");
        let mut counts = [0; 3];
        for (_, kind) in qt_diodes {
            counts[match cathode(kind) {
                Cathode::Straight => 0,
                Cathode::Zener => 1,
                Cathode::Schottky => 2,
            }] += 1;
        }
        assert_eq!(counts, [9, 34, 2]);
        let (out, outer_wings) = emitter_arrow(true);
        let (inward, inner_wings) = emitter_arrow(false);
        assert!(outer_wings.iter().all(|p| p.0 < out.0));
        assert!(inner_wings.iter().all(|p| p.0 > inward.0));
    }

    #[test]
    fn semiconductors_keep_alias_pin_geometry_and_negative_regulator_labels() {
        for (id, expected) in [
            ("BRIDGE", vec![(-60., 0.), (60., 0.), (0., -60.), (0., 60.)]),
            ("7805", vec![(-50., 0.), (0., 36.), (50., 0.)]),
            ("7912", vec![(-50., 0.), (0., 36.), (50., 0.)]),
            ("TMP36", vec![(40., 0.), (-40., 10.), (-40., -10.)]),
            ("BC557B", vec![(40., -21.), (40., 21.), (-40., 0.)]),
            (
                "TL081",
                vec![(50., 0.), (-50., 18.), (-50., -18.), (0., -44.), (0., 44.)],
            ),
        ] {
            let c = catalog::create(&empty(), id, (0., 0.));
            assert!(handles(catalog::symbol(id)));
            assert_eq!(kind(&c), id);
            assert_eq!(pins(&c), expected);
        }
        assert_eq!(regulator_labels("7805"), ("IN 1", "GND 2"));
        assert_eq!(regulator_labels("7912"), ("IN 2", "GND 1"));
    }
}
