//! Renderer and picker preview for the interactive matrix keypad.
use super::*;

pub(super) struct Paint {
    pub outline: Color,
    pub accent: Color,
    pub body: Color,
    pub panel: Color,
    pub text: Color,
    pub muted: Color,
    pub wire: Color,
}

pub(super) fn draw(f: &mut Ink<'_>, m: &Map, c: &Value, pressed: u16, paint: Paint) {
    let p = |q| m.pt(transform(c, q));
    let rrect = |(x, y): Pt, (r, b): Pt, a: f64| {
        Path::new(|path| {
            path.move_to(p((x + a, y)));
            path.line_to(p((r - a, y)));
            path.quadratic_curve_to(p((r, y)), p((r, y + a)));
            path.line_to(p((r, b - a)));
            path.quadratic_curve_to(p((r, b)), p((r - a, b)));
            path.line_to(p((x + a, b)));
            path.quadratic_curve_to(p((x, b)), p((x, b - a)));
            path.line_to(p((x, y + a)));
            path.quadratic_curve_to(p((x, y)), p((x + a, y)));
            path.close();
        })
    };
    let z = m.scale as f32;
    let shell = rrect((-90., -82.), (90., 82.), 10.);
    f.fill(&shell, paint.body);
    f.stroke(
        &shell,
        Stroke::default()
            .with_color(paint.outline)
            .with_width(2. * z),
    );
    if z >= 0.36 {
        label(f, p((0., -71.)), name(c), paint.text, 9. * z);
    }
    for (i, &key) in keypad::LABELS.iter().enumerate() {
        let (a, b) = keypad::button(i);
        let rect = rrect(a, b, 5.);
        f.fill(
            &rect,
            if pressed & (1 << i) != 0 {
                paint.accent
            } else {
                paint.panel
            },
        );
        f.stroke(
            &rect,
            Stroke::default()
                .with_color(paint.accent)
                .with_width(1.5 * z),
        );
        if z >= 0.36 {
            label(
                f,
                p(((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)),
                key,
                paint.text,
                10. * z,
            );
        }
    }
    for (i, (x, y)) in keypad::PINS.into_iter().enumerate() {
        let (x, y) = (f64::from(x), f64::from(y));
        draw_symbol_line(f, p((x.signum() * 90., y)), p((x, y)), paint.wire, 2. * z);
        if z >= 0.36 {
            let title = if i < 4 {
                format!("R{}", i + 1)
            } else {
                format!("C{}", i - 3)
            };
            label(f, p((x.signum() * 123., y)), title, paint.muted, 8. * z);
        }
    }
}
