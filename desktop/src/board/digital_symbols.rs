//! Qt-style body drawings for the schematic's MUX and NE555.
//! Electrical pin order and attachment points remain owned by document::pins.
use super::*;

#[derive(Clone, Copy)]
struct Caption {
    text: &'static str,
    at: Pt,
    left: bool,
}

impl Caption {
    const fn left(text: &'static str, x: f64, y: f64) -> Self {
        Self {
            text,
            at: (x, y),
            left: true,
        }
    }

    const fn center(text: &'static str, x: f64, y: f64) -> Self {
        Self {
            text,
            at: (x, y),
            left: false,
        }
    }
}

struct Terminal {
    root: Pt,
    label: Option<Caption>,
}

impl Terminal {
    const fn with_label(x: f64, y: f64, label: Caption) -> Self {
        Self {
            root: (x, y),
            label: Some(label),
        }
    }
}

struct Package {
    half: Pt,
    corner: f64,
    title: Caption,
    title_size: f32,
    terminals: &'static [Terminal],
}

const MUX: Package = Package {
    half: (30., 30.),
    corner: 0.,
    title: Caption::center("MUX 2:1", 0., 0.),
    title_size: 9.5,
    terminals: &[
        Terminal {
            root: (30., 0.),
            label: None,
        },
        Terminal::with_label(-30., -10., Caption::left("0", -28., -10.)),
        Terminal::with_label(-30., 10., Caption::left("1", -28., 10.)),
        Terminal::with_label(0., 30., Caption::center("S", 0., 22.)),
    ],
};

const CONVERTER_PINS: &[Terminal] = &[
    Terminal::with_label(-30., 0., Caption::left("A", -27., 0.)),
    Terminal::with_label(30., 0., Caption::center("D0", 21., 0.)),
];
const ADC: Package = Package {
    half: (30., 20.),
    corner: 0.,
    title: Caption::center("ADC", 0., 0.),
    title_size: 10.,
    terminals: CONVERTER_PINS,
};
const DAC: Package = Package {
    title: Caption::center("DAC", 0., 0.),
    ..ADC
};
const CMP: Package = Package {
    half: (30., 20.),
    corner: 0.,
    title: Caption::center("CMP", 0., 0.),
    title_size: 10.,
    terminals: &[
        Terminal::with_label(30., 0., Caption::center("Y", 23., 0.)),
        Terminal::with_label(-30., -10., Caption::left("+", -27., -10.)),
        Terminal::with_label(-30., 10., Caption::left("−", -27., 10.)),
    ],
};

const TIMER: Package = Package {
    half: (60., 72.),
    corner: 4.,
    title: Caption::center("NE555", 0., -3.),
    title_size: 14.5,
    terminals: &[
        Terminal::with_label(-60., 60., Caption::left("1 GND", -58., 60.)),
        Terminal::with_label(-60., 20., Caption::left("2 TRIG", -58., 20.)),
        Terminal::with_label(-60., -20., Caption::left("3 OUT", -58., -20.)),
        Terminal::with_label(-60., -60., Caption::left("4 RESET", -58., -60.)),
        Terminal::with_label(60., -60., Caption::left("5 CTRL", 12., -60.)),
        Terminal::with_label(60., -20., Caption::left("6 THRESH", 12., -20.)),
        Terminal::with_label(60., 20., Caption::left("7 DISCH", 12., 20.)),
        Terminal::with_label(60., 60., Caption::left("8 VCC", 12., 60.)),
    ],
};

fn package(kind: &str) -> Option<&'static Package> {
    match kind {
        "ADC_BRIDGE" => Some(&ADC),
        "DAC_BRIDGE" => Some(&DAC),
        "COMPARATOR" => Some(&CMP),
        "MUX2" => Some(&MUX),
        "IC555" => Some(&TIMER),
        _ => None,
    }
}

impl Package {
    fn outline(&self, pt: impl Fn(Pt) -> Point) -> Path {
        let (w, h) = self.half;
        let r = self.corner;
        Path::new(|p| {
            if r == 0. {
                p.move_to(pt((-w, -h)));
                p.line_to(pt((w, -h)));
                p.line_to(pt((w, h)));
                p.line_to(pt((-w, h)));
            } else {
                p.move_to(pt((-w + r, -h)));
                p.line_to(pt((w - r, -h)));
                p.quadratic_curve_to(pt((w, -h)), pt((w, -h + r)));
                p.line_to(pt((w, h - r)));
                p.quadratic_curve_to(pt((w, h)), pt((w - r, h)));
                p.line_to(pt((-w + r, h)));
                p.quadratic_curve_to(pt((-w, h)), pt((-w, h - r)));
                p.line_to(pt((-w, -h + r)));
                p.quadratic_curve_to(pt((-w, -h)), pt((-w + r, -h)));
            }
            p.close();
        })
    }

    fn leads<'a>(&'a self, c: &'a Value) -> impl Iterator<Item = (Pt, Pt)> + 'a {
        pins(c)
            .into_iter()
            .zip(self.terminals.iter().map(move |pin| transform(c, pin.root)))
    }
}

pub(super) struct Paint {
    pub outline: Color,
    pub wire: Color,
    pub body: Color,
    pub title: Color,
    pub label: Color,
    pub width: f32,
}

pub(super) fn draw(f: &mut Ink<'_>, m: &Map, component: &Value, paint: Paint) {
    let Some(package) = package(kind(component)) else {
        return;
    };
    let body = package.outline(|p| m.pt(transform(component, p)));
    f.fill(&body, paint.body);
    f.stroke(
        &body,
        Stroke::default()
            .with_color(paint.outline)
            .with_width(paint.width),
    );
    for (pin, root) in package.leads(component) {
        draw_symbol_line(f, m.pt(pin), m.pt(root), paint.wire, paint.width);
    }

    let zoom = m.scale as f32;
    let flip_x = component["flip_x"] == true;
    let flip_y = component["flip_y"] == true;
    let center = m.pt(pos(component));
    f.with_save(|f| {
        f.translate(iced::Vector::new(center.x, center.y));
        f.rotate(num(component, "angle", 0.).to_radians() as f32);
        let caption = |f: &mut Ink<'_>, spec: Caption, size: f32, color, weight| {
            // Mirror the placement, not the letters. Rotation otherwise
            // follows the body, so pin labels remain between adjacent pins.
            let (x, y) = spec.at;
            f.fill_text(canvas::Text {
                content: spec.text.into(),
                position: Point::new(
                    if flip_x { -x as f32 } else { x as f32 } * zoom,
                    if flip_y { -y as f32 } else { y as f32 } * zoom,
                ),
                color,
                size: (size * zoom).into(),
                font: iced::Font {
                    weight,
                    ..iced::Font::MONOSPACE
                },
                horizontal_alignment: if !spec.left {
                    alignment::Horizontal::Center
                } else if flip_x {
                    alignment::Horizontal::Right
                } else {
                    alignment::Horizontal::Left
                },
                vertical_alignment: alignment::Vertical::Center,
                ..Default::default()
            });
        };
        use iced::font::Weight;
        if package.title_size * zoom >= 4. {
            caption(
                f,
                package.title,
                package.title_size,
                paint.title,
                Weight::Bold,
            );
        }
        if 8. * zoom >= 4. {
            for spec in package.terminals.iter().filter_map(|pin| pin.label) {
                caption(f, spec, 8., paint.label, Weight::Normal);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mux_draws_separate_input_select_and_output_leads() {
        let mux = catalog::create(&json!({}), "MUX2", (0., 0.));
        let layout = package(kind(&mux)).unwrap();
        assert_eq!(layout.half, (30., 30.));
        assert_eq!(layout.title.text, "MUX 2:1");
        assert_eq!(
            layout.leads(&mux).collect::<Vec<_>>(),
            [
                ((40., 0.), (30., 0.)),
                ((-40., -10.), (-30., -10.)),
                ((-40., 10.), (-30., 10.)),
                ((0., 40.), (0., 30.)),
            ]
        );
        assert_eq!(
            layout
                .terminals
                .iter()
                .map(|pin| pin.label.map(|label| label.text))
                .collect::<Vec<_>>(),
            [None, Some("0"), Some("1"), Some("S")]
        );
    }

    #[test]
    fn ne555_landings_keep_dip_order_when_rotated_or_flipped() {
        let mut timer = catalog::create(&json!({}), "IC555", (160., 200.));
        let layout = package(kind(&timer)).unwrap();
        assert_eq!(layout.half, (60., 72.));
        assert_eq!(layout.corner, 4.);
        assert_eq!(layout.title.text, "NE555");
        assert_eq!(
            layout
                .terminals
                .iter()
                .map(|pin| pin.label.unwrap().text)
                .collect::<Vec<_>>(),
            [
                "1 GND", "2 TRIG", "3 OUT", "4 RESET", "5 CTRL", "6 THRESH", "7 DISCH", "8 VCC"
            ],
        );
        let expected = [
            (-80., 60.),
            (-80., 20.),
            (-80., -20.),
            (-80., -60.),
            (80., -60.),
            (80., -20.),
            (80., 20.),
            (80., 60.),
        ];
        for angle in [0, 90, 180, 270] {
            for (x, y) in [(false, false), (true, false), (false, true), (true, true)] {
                timer["angle"] = json!(angle);
                timer["flip_x"] = json!(x);
                timer["flip_y"] = json!(y);
                for ((pin, root), local) in layout.leads(&timer).zip(expected) {
                    assert!(distance(pin, transform(&timer, local)) < 1e-10);
                    assert!((distance(pin, root) - 20.).abs() < 1e-10);
                    assert!(
                        distance(root, transform(&timer, (local.0.signum() * 60., local.1)))
                            < 1e-10
                    );
                }
            }
        }
    }
}
