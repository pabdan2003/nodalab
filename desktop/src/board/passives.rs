//! Qt reference symbols for simple sources, inductors, and ground.
use super::*;

const GROUND_BARS: [(f64, f64); 3] = [(10., 10.), (7., 15.), (4., 20.)];
const SOURCE_RADIUS: f64 = 17.;
const CURRENT_ARROW: [[Pt; 2]; 3] = [
    [(-8., 0.), (8., 0.)],
    [(4., -5.), (8., 0.)],
    [(4., 5.), (8., 0.)],
];

pub(super) fn ground(f: &mut Ink<'_>, m: &Map, c: &Value, ink: Color) {
    let pt = |p| m.pt(transform(c, p));
    let z = m.scale as f32;
    draw_symbol_line(f, pt((0., 0.)), pt((0., 10.)), ink, 2. * z);
    for (half, y) in GROUND_BARS {
        draw_symbol_line(f, pt((-half, y)), pt((half, y)), ink, 2. * z);
    }
}

fn coil_curves() -> [[Pt; 3]; 8] {
    let (dx, dy) = (7.5, 10.);
    let q = (4. / 3.) * (2_f64.sqrt() - 1.);
    std::array::from_fn(|i| {
        let x = -30. + (i / 2) as f64 * 15.;
        if i % 2 == 0 {
            [(x, -dy * q), (x + dx * (1. - q), -dy), (x + dx, -dy)]
        } else {
            [
                (x + dx * (1. + q), -dy),
                (x + 2. * dx, -dy * q),
                (x + 2. * dx, 0.),
            ]
        }
    })
}

pub(super) fn inductor(f: &mut Ink<'_>, m: &Map, c: &Value, wire: Color, body: Color) {
    let x = |p| m.pt(transform(c, p));
    let z = m.scale as f32;
    for (from, to) in [(-40., -30.), (30., 40.)] {
        draw_symbol_line(f, x((from, 0.)), x((to, 0.)), wire, 2. * z);
    }
    let coil = Path::new(|p| {
        p.move_to(x((-30., 0.)));
        for [a, b, c] in coil_curves() {
            p.bezier_curve_to(x(a), x(b), x(c));
        }
    });
    f.stroke(
        &coil,
        Stroke::default()
            .with_color(body)
            .with_width(2. * z)
            .with_line_cap(canvas::LineCap::Square),
    );
}

fn sine_points() -> [Pt; 21] {
    std::array::from_fn(|i| {
        let t = i as f64 / 20.;
        (
            -SOURCE_RADIUS * 0.5 + t * SOURCE_RADIUS,
            -SOURCE_RADIUS * 0.35 * (t * std::f64::consts::TAU).sin(),
        )
    })
}

fn dc_polarity_strokes(m: &Map, c: &Value) -> [[Point; 2]; 3] {
    // Pin 1 is negative; pin 2 is positive. Only the sign centers follow
    // the body transform. The small strokes themselves stay upright.
    let negative = m.pt(transform(c, (-10.5, 0.)));
    let positive = m.pt(transform(c, (10.5, 0.)));
    let half = 3.25 * m.scale as f32;
    let horizontal = |p: Point| [Point::new(p.x - half, p.y), Point::new(p.x + half, p.y)];
    [
        horizontal(negative),
        horizontal(positive),
        [
            Point::new(positive.x, positive.y - half),
            Point::new(positive.x, positive.y + half),
        ],
    ]
}

pub(super) fn source(f: &mut Ink<'_>, m: &Map, c: &Value, colors: [Color; 4]) {
    let [wire, body, fill, glyph] = colors;
    let r = SOURCE_RADIUS;
    let z = m.scale as f32;
    let pt = |p| m.pt(transform(c, p));
    for (a, b) in [(-40., -r), (r, 40.)] {
        draw_symbol_line(f, pt((a, 0.)), pt((b, 0.)), wire, 2. * z);
    }
    let outline = Path::circle(pt((0., 0.)), r as f32 * z);
    f.fill(&outline, fill);
    f.stroke(
        &outline,
        Stroke::default().with_color(body).with_width(2. * z),
    );
    match kind(c) {
        "V" => {
            for [a, b] in dc_polarity_strokes(m, c) {
                draw_symbol_line(f, a, b, glyph, (1.55 * z).max(0.75));
            }
        }
        "I" => {
            for [a, b] in CURRENT_ARROW {
                draw_symbol_line(f, pt(a), pt(b), glyph, 2. * z);
            }
        }
        "VAC" => {
            let wave = Path::new(|p| {
                let [a, b @ ..] = sine_points();
                p.move_to(pt(a));
                for q in b {
                    p.line_to(pt(q));
                }
            });
            f.stroke(
                &wave,
                Stroke::default()
                    .with_color(glyph)
                    .with_width(2. * z)
                    .with_line_cap(canvas::LineCap::Square),
            );
        }
        _ => unreachable!(),
    }
}

pub(super) fn caption<'a>(c: &'a Value, key: &str) -> &'a str {
    let title = string(c, key);
    if title.is_empty() { name(c) } else { title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_standard_wave_coil_and_reference_geometry() {
        let sine = sine_points();
        assert_eq!(sine[0], (-8.5, -0.));
        assert!((sine[5].1 + 5.95).abs() < 1e-12);
        assert!((sine[15].1 - 5.95).abs() < 1e-12);
        assert!(sine[20].1.abs() < 1e-12);
        assert_eq!(sine[20].0, 8.5);
        let curve = coil_curves();
        for k in 0..4 {
            assert_eq!(curve[k * 2][2], (-22.5 + 15. * k as f64, -10.));
            assert_eq!(curve[k * 2 + 1][2], (-15. + 15. * k as f64, 0.));
        }
        assert_eq!(GROUND_BARS.map(|(half, _)| 2. * half), [20., 14., 8.]);
        for k in ["L", "I", "V", "VAC", "Z"] {
            assert_eq!(pins(&json!({"type":k})), [(-40., 0.), (40., 0.)]);
        }
        assert_eq!(pins(&json!({"type":"NODE"})), [(0., 0.)]);
        assert_eq!(pins(&json!({"type":"GND"})), [(0., 0.)]);
    }

    #[test]
    fn dc_polarity_stays_upright_on_both_pin_sides_after_rotation_or_mirroring() {
        let map = Map {
            center: (0., 0.),
            origin: Point::new(120., 100.),
            scale: 2.,
        };
        for angle in [0, 90, 180, 270] {
            for flip_x in [false, true] {
                for flip_y in [false, true] {
                    let part = json!({
                        "type":"V", "name":"V1", "value":5., "x":20., "y":-10.,
                        "node1":"0", "node2":"VIN", "angle":angle, "flip_x":flip_x, "flip_y":flip_y
                    });
                    let [minus, plus_h, plus_v] = dc_polarity_strokes(&map, &part);
                    let center =
                        |[a, b]: [Point; 2]| Point::new((a.x + b.x) / 2., (a.y + b.y) / 2.);
                    assert_eq!(minus[0].y, minus[1].y);
                    assert_eq!(plus_h[0].y, plus_h[1].y);
                    assert_eq!(plus_v[0].x, plus_v[1].x);
                    assert_eq!(center(plus_h), center(plus_v));
                    assert_eq!(minus[1].x - minus[0].x, 13.);
                    assert_eq!(plus_v[1].y - plus_v[0].y, 13.);
                    let center_part = map.pt(pos(&part));
                    let pins = pins(&part);
                    for (mode, expected_pin) in [(minus, pins[0]), (plus_h, pins[1])] {
                        let p = map.pt(expected_pin);
                        let align = Point::new(
                            center_part.x + 10.5 / 40. * (p.x - center_part.x),
                            center_part.y + 10.5 / 40. * (p.y - center_part.y),
                        );
                        assert!(center(mode).distance(align) < 1e-5);
                    }
                    let sheet = json!({"components":[
                        part,
                        {"type":"R","name":"R1","value":1000.,"x":220,"y":60,"node1":"VIN","node2":"0"}
                    ],"wires":[]});
                    let result = sim::run(&sheet, Analysis::Dc).unwrap();
                    assert!((result.rows[0][0].volts[1] - 5.).abs() < 1e-12);
                    assert_eq!(result.rows[0][0].volts[0], 0.);
                }
            }
        }
    }

    #[test]
    fn reference_caption_does_not_create_a_net_label() {
        let unknown = json!({"type":"NET_LABEL_IN", "name":"NL1"});
        let explicit = json!({"type":"NET_LABEL_IN", "name":"NL1", "sheet_label":"DATA"});
        assert_eq!(caption(&unknown, "sheet_label"), "NL1");
        assert_eq!(string(&unknown, "sheet_label"), "");
        assert_eq!(caption(&explicit, "sheet_label"), "DATA");
        assert_eq!(
            caption(&json!({"type":"PORT","name":"P1"}), "port_name"),
            "P1"
        );
    }
}
