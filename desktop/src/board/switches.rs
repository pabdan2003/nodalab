//! Mechanical switch, relay, variable-resistor and lamp symbols from the Qt canvas.
use super::*;

pub(super) fn is_switch(k: &str) -> bool {
    matches!(k, "SPST" | "SPDT" | "SPDT3" | "DPDT" | "RELAY")
}

fn lead_roots(k: &str) -> &'static [Pt] {
    match k {
        "SPST" => &[(-8., 0.), (8., 0.)],
        "SPDT" | "SPDT3" => &[(-8., 0.), (8., -20.), (8., 20.)],
        "DPDT" => &[
            (-8., -25.),
            (8., -40.),
            (8., -10.),
            (-8., 25.),
            (8., 10.),
            (8., 40.),
        ],
        "RELAY" => &[(-32., -20.), (-32., 20.), (8., -20.), (8., 20.)],
        _ => &[],
    }
}

fn contact_blades(k: &str, value: f64, relay_active: bool) -> ([Pt; 2], Option<[Pt; 2]>) {
    match k {
        "SPST" => ([(-8., 0.), (8., if value != 0. { 0. } else { -18. })], None),
        "SPDT" => (
            [(-8., 0.), (8., if value != 0. { 20. } else { -20. })],
            None,
        ),
        "SPDT3" => (
            [
                (-8., 0.),
                (
                    8.,
                    if value < 0. {
                        -20.
                    } else if value > 0. {
                        20.
                    } else {
                        0.
                    },
                ),
            ],
            None,
        ),
        "DPDT" => {
            let (upper, lower) = if value == 0. {
                (-40., 10.)
            } else {
                (-10., 40.)
            };
            ([(-8., -25.), (8., upper)], Some([(-8., 25.), (8., lower)]))
        }
        "RELAY" => (
            [
                (8., 20.),
                if relay_active { (8., -20.) } else { (25., -8.) },
            ],
            None,
        ),
        _ => unreachable!(),
    }
}

pub(super) fn draw_switch(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    relay_active: bool,
    inks: [Color; 3],
) {
    let [wire, body, pin] = inks;
    let k = kind(c);
    let z = m.scale as f32;
    let pt = |local| m.pt(transform(c, local));
    let terminals = pins(c);

    for (&a, &b) in lead_roots(k).iter().zip(&terminals) {
        draw_symbol_line(f, pt(a), m.pt(b), wire, 2. * z);
    }
    if k == "RELAY" {
        // Qt coil: two cubic quarters per turn, 12 wide and 5 tall.
        let widen = |(x, y)| pt((-32. + (x + 32.) * (12. / 5.), y));
        let coil = Path::new(|p| {
            p.move_to(pt((-32., -20.)));
            for [a, b, c] in winding_curves(-32.) {
                p.bezier_curve_to(widen(a), widen(b), widen(c));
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
    let (blade, second) = contact_blades(k, value(c), relay_active);
    for [a, b] in std::iter::once(blade).chain(second) {
        draw_symbol_line(f, pt(a), pt(b), body, 2. * z);
    }
    for pin_at in terminals {
        f.fill(&Path::circle(m.pt(pin_at), 5. * z), pin);
    }
}

fn pot_arrow(wiper: f64) -> (Pt, [Pt; 3]) {
    let wiper = wiper.clamp(0., 1.);
    let start = (-26., 23.);
    let tip = (-24. + 48. * wiper, -23.);
    let (dx, dy) = (tip.0 - start.0, tip.1 - start.1);
    let d = dx.hypot(dy);
    let (ux, uy) = (dx / d, dy / d);
    let base = (tip.0 - 7. * ux, tip.1 - 7. * uy);
    (
        start,
        [
            tip,
            (base.0 - 3.15 * uy, base.1 + 3.15 * ux),
            (base.0 + 3.15 * uy, base.1 - 3.15 * ux),
        ],
    )
}

pub(super) fn draw_pot_arrow(f: &mut Ink<'_>, m: &Map, c: &Value, accent: Color, muted: Color) {
    let wiper = num(c, "pot_wiper", 0.5).clamp(0., 1.);
    let z = m.scale as f32;
    let pt = |local| m.pt(transform(c, local));
    let (start, [tip, a, b]) = pot_arrow(wiper);
    draw_symbol_line(f, pt(start), pt(tip), accent, 2.2 * z);
    let head = Path::new(|p| {
        p.move_to(pt(tip));
        p.line_to(pt(a));
        p.line_to(pt(b));
        p.close();
    });
    f.fill(&head, accent);
    f.stroke(
        &head,
        Stroke::default().with_color(accent).with_width(2.2 * z),
    );
    if z > 0.32 {
        let center = pt((0., 39.));
        f.with_save(|f| {
            f.translate(iced::Vector::new(center.x, center.y));
            f.rotate(num(c, "angle", 0.).to_radians() as f32);
            f.fill_text(canvas::Text {
                content: format!("{:.0}%", 100. * wiper),
                position: Point::ORIGIN,
                color: muted,
                size: (8. * z).into(),
                font: iced::Font::MONOSPACE,
                horizontal_alignment: alignment::Horizontal::Center,
                vertical_alignment: alignment::Vertical::Center,
                ..Default::default()
            });
        });
    }
}

fn bulb_on(c: &Value, reading: Option<&Reading>) -> bool {
    reading.is_some_and(|r| r.has_difference() && r.difference.abs() >= value(c).max(0.))
}

pub(super) fn draw_bulb(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    selected: bool,
    reading: Option<&Reading>,
    wire: Color,
    accent: Color,
) {
    let on = bulb_on(c, reading);
    let z = m.scale as f32;
    let pt = |local| m.pt(transform(c, local));
    let glass_yellow = rgb(0xffe037);
    let glass_off = rgb(0x5c4e18);
    let outline = if selected {
        accent
    } else if on {
        rgb(0xffeb9b)
    } else {
        rgb(0x937d26)
    };
    let line =
        |f: &mut Ink<'_>, a, b, ink, width| draw_symbol_line(f, pt(a), pt(b), ink, width * z);
    let pen = |ink, width| {
        Stroke::default()
            .with_color(ink)
            .with_width(width * z)
            .with_line_cap(canvas::LineCap::Square)
    };
    line(f, (-40., 0.), (-28., 0.), wire, 2.);
    line(f, (28., 0.), (40., 0.), wire, 2.);
    if on {
        for (radius, alpha) in [(34., 24.), (28., 42.), (22., 72.), (16., 110.)] {
            f.fill(
                &Path::circle(pt((0., -6.)), radius * z),
                Color {
                    a: alpha / 255.,
                    ..glass_yellow
                },
            );
        }
    }
    let glass = Path::new(|p| {
        p.move_to(pt((-23., 4.)));
        p.bezier_curve_to(pt((-30., -20.)), pt((-16., -34.)), pt((0., -34.)));
        p.bezier_curve_to(pt((16., -34.)), pt((30., -20.)), pt((23., 4.)));
        p.bezier_curve_to(pt((20., 13.)), pt((13., 15.)), pt((11., 20.)));
        p.line_to(pt((-11., 20.)));
        p.bezier_curve_to(pt((-13., 15.)), pt((-20., 13.)), pt((-23., 4.)));
        p.close();
    });
    if on {
        let highlight = canvas::gradient::Linear::new(pt((-4., -26.)), pt((4., 22.)))
            .add_stop(0.02, rgb(0xffffdc))
            .add_stop(0.35, glass_yellow)
            .add_stop(1., rgb(0xe6a012));
        f.fill(&glass, highlight);
    } else {
        f.fill(&glass, glass_off);
    }
    f.stroke(&glass, pen(outline, 2.));
    let base = Path::new(|p| {
        p.move_to(pt((-9., 18.)));
        p.line_to(pt((9., 18.)));
        p.quadratic_curve_to(pt((12., 18.)), pt((12., 21.)));
        p.line_to(pt((12., 27.)));
        p.quadratic_curve_to(pt((12., 30.)), pt((9., 30.)));
        p.line_to(pt((-9., 30.)));
        p.quadratic_curve_to(pt((-12., 30.)), pt((-12., 27.)));
        p.line_to(pt((-12., 21.)));
        p.quadratic_curve_to(pt((-12., 18.)), pt((-9., 18.)));
        p.close();
    });
    f.fill(&base, if on { rgb(0xd0d0d0) } else { rgb(0xa9a9a9) });
    f.stroke(&base, pen(outline, 2.));
    for y in [21., 25., 29.] {
        line(f, (-13., y), (13., y), rgb(0x666666), 1.5);
    }
    let filament = if on { glass_yellow } else { rgb(0xaf942e) };
    for dir in [-1., 1.] {
        line(f, (dir * 8., 8.), (dir * 4., -5.), filament, 1.5);
    }
    let curve = Path::new(|p| {
        let q = 4. / 3. * (2_f64.sqrt() - 1.);
        p.move_to(pt((4., -2.)));
        p.bezier_curve_to(pt((4., -2. - 6. * q)), pt((4. * q, -8.)), pt((0., -8.)));
        p.bezier_curve_to(pt((-4. * q, -8.)), pt((-4., -2. - 6. * q)), pt((-4., -2.)));
    });
    f.stroke(&curve, pen(filament, 1.5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_pot_arrow_keeps_full_head_and_tracks_wiper() {
        for (wiper, x) in [(-0.4, -24.), (0., -24.), (0.5, 0.), (1., 24.), (1.2, 24.)] {
            let (start, [tip, a, b]) = pot_arrow(wiper);
            assert_eq!(start, (-26., 23.));
            assert_eq!(tip, (x, -23.));
            assert!((distance(a, b) - 6.3).abs() < 1e-12);
            let turn =
                |(p, q): Pt| (tip.0 - start.0) * (q - tip.1) - (tip.1 - start.1) * (p - tip.0);
            assert!(turn(a) > 0. && turn(b) < 0.);
        }
        assert_eq!(pins(&json!({"type":"POT"})), [(-40., 0.), (40., 0.)]);
    }

    #[test]
    fn qt_switch_blades_follow_each_position_and_leads_keep_pin_order() {
        let cases = [
            ("SPST", vec![(-40., 0.), (40., 0.)]),
            ("SPDT", vec![(-40., 0.), (40., -20.), (40., 20.)]),
            ("SPDT3", vec![(-40., 0.), (40., -20.), (40., 20.)]),
            (
                "DPDT",
                vec![
                    (-50., -25.),
                    (40., -40.),
                    (40., -10.),
                    (-50., 25.),
                    (40., 10.),
                    (40., 40.),
                ],
            ),
            (
                "RELAY",
                vec![(-45., -20.), (-45., 20.), (45., -20.), (45., 20.)],
            ),
        ];
        for (k, expected) in cases {
            assert_eq!(pins(&json!({"type": k})), expected);
            assert_eq!(lead_roots(k).len(), expected.len());
            assert!(
                lead_roots(k)
                    .iter()
                    .zip(expected)
                    .all(|(root, pin)| root.1 == pin.1)
            );
        }
        assert_eq!(contact_blades("SPST", 0., false).0[1], (8., -18.));
        assert_eq!(contact_blades("SPST", 1., false).0[1], (8., 0.));
        assert_eq!(contact_blades("SPDT", 0., false).0[1], (8., -20.));
        assert_eq!(contact_blades("SPDT", 1., false).0[1], (8., 20.));
        for (v, y) in [(-1., -20.), (0., 0.), (1., 20.)] {
            assert_eq!(contact_blades("SPDT3", v, false).0[1], (8., y));
        }
        for (v, top, bottom) in [(0., -40., 10.), (1., -10., 40.)] {
            let (a, b) = contact_blades("DPDT", v, false);
            assert_eq!((a[1], b.unwrap()[1]), ((8., top), (8., bottom)));
        }
        assert_eq!(contact_blades("RELAY", 1., false).0[1], (25., -8.));
        assert_eq!(contact_blades("RELAY", 1., true).0[1], (8., -20.));
        let c = json!({"type":"RELAY","angle":90, "x":100., "y":120.});
        assert!(distance(pins(&c)[3], (80., 165.)) < 1e-9);
    }

    #[test]
    fn relay_reads_the_accepted_contact_and_retains_hysteresis() {
        use nodalab_engine::desktop::Circuit;

        let mut engine = Circuit::new(2).unwrap();
        engine.push(1, &[0, -1], &[5., 0.]).unwrap();
        engine.push(6, &[0, -1, 1, -1], &[70., 3., 1.8]).unwrap();
        assert_eq!(engine.relay_contact_closed(0), None);
        assert_eq!(engine.relay_contact_closed(1), Some(false));
        engine.dc().unwrap();
        assert_eq!(engine.relay_contact_closed(1), Some(true));
        engine.drive(0, 2.4).unwrap(); // Between thresholds: keep the prior closure.
        engine.step(0.001, 0.001).unwrap();
        engine.step(0.002, 0.001).unwrap();
        assert_eq!(engine.relay_contact_closed(1), Some(true));
        engine.drive(0, 1.2).unwrap();
        engine.step(0.003, 0.001).unwrap();
        engine.step(0.004, 0.001).unwrap();
        assert_eq!(engine.relay_contact_closed(1), Some(false));

        let app_demo = |coil| {
            json!({"components":[
            {"name":"V1","type":"V","value":coil,"x":-220,"y":-140,"node1":"0","node2":"COIL"},
            {"name":"V2","type":"V","value":5.,"x":0,"y":-140,"node1":"0","node2":"VCC"},
            {"name":"K1","type":"RELAY","value":70.,"relay_activation_voltage":3.,"x":0,"y":0,
             "node1":"COIL","node2":"0","node3":"VCC","node4":"OUT"},
            {"name":"R1","type":"R","value":1000.,"x":200,"y":80,"node1":"OUT","node2":"0"}
        ],"wires":[]})
        };
        for (coil, closed) in [(1.0, false), (2.4, false), (5.0, true)] {
            let r = sim::run(&app_demo(coil), Analysis::Dc).unwrap();
            let relay = &r.rows[0][2];
            assert_eq!(relay.relay_closed, Some(closed));
            assert_eq!(
                contact_blades("RELAY", 70., relay.relay_closed.unwrap()).0[1],
                if closed { (8., -20.) } else { (25., -8.) }
            );
            let out = relay.volts[3];
            assert!(if closed { out > 4.99 } else { out.abs() < 1e-3 }, "{out}");
        }
    }

    #[test]
    fn lamp_uses_solved_terminal_drop_and_not_selection_or_missing_samples() {
        let c = json!({"type":"LAMP", "value":5.});
        assert!(!bulb_on(&c, None));
        for (difference, open, expected) in [
            (4.9, 0, false),
            (5., 0, true),
            (-5.5, 0, true),
            (12., 1, false),
        ] {
            let row = Reading {
                difference,
                open,
                ..Reading::default()
            };
            assert_eq!(bulb_on(&c, Some(&row)), expected);
        }
    }
}
