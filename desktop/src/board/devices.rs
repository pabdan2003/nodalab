use super::*;
pub(super) fn draw(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    g: &boards::Geometry<'_>,
    edge: Color,
    wire: Color,
) {
    let pt = |x, y| m.pt(transform(c, (x, y)));
    let z = m.scale as f32;
    let half = g.width / 2.;
    let top = g.center - g.height / 2.;
    let bottom = g.center + g.height / 2.;
    let (mask, title, chip) = match g.style {
        "pico" => (0x145443, "RP2040", "M0+"),
        "mini" => (0x163c60, "MINI", "328P"),
        "max" => (0x103953, "MAX", "2560"),
        "usb" => (0x135664, "USB", "32U4"),
        "dip" => (0x124965, "CORE", "328P"),
        _ => (0x16222b, string(&c["external_definition"], "name"), ""),
    };
    let rect = |f: &mut Ink<'_>, x: f64, y: f64, w: f64, h: f64, fill: u32, outline: Color| {
        let path = Path::new(|p| {
            p.move_to(pt(x - w / 2., y - h / 2.));
            p.line_to(pt(x + w / 2., y - h / 2.));
            p.line_to(pt(x + w / 2., y + h / 2.));
            p.line_to(pt(x - w / 2., y + h / 2.));
            p.close()
        });
        f.fill(&path, rgb(fill));
        f.stroke(
            &path,
            Stroke::default().with_color(outline).with_width(z.max(0.5)),
        );
    };
    rect(f, 0., g.center, g.width, g.height, mask, edge);
    let gold = rgb(0xeac38b);
    let metal = rgb(0xbbcccf);
    if !g.style.is_empty() {
        let pico = g.style == "pico";
        let wide = matches!(g.style, "dip" | "max");
        let width = if wide { 44. } else { 30. };
        rect(f, 0., top + 10., width, width * 0.72, 0xabbec5, metal);
        rect(f, 0., top + 4., width - 8., 6., 0x17212b, metal);
        rect(f, 0., top + 47., 20., 16., 0xacb9bc, metal);
        f.fill(&Path::circle(pt(0., top + 47.), 5. * z), rgb(0x242c33));
        label(
            f,
            pt(0., top + 64.),
            if pico { "BOOTSEL" } else { "RESET" },
            WHITE,
            8. * z,
        );
        label(f, pt(0., top + 89.), title, WHITE, 13. * z);
        label(
            f,
            pt(0., top + 105.),
            if pico { "3V3" } else { "5V · 16MHz" },
            gold,
            9. * z,
        );
        let cy = top + if g.style == "max" { 233. } else { 184. };
        let (w, h) = match g.style {
            "dip" => (38., 112.),
            "max" => (76., 76.),
            "usb" => (54., 54.),
            _ => (38., 38.),
        };
        for sign in [-1., 1.] {
            let n = if g.style == "dip" { 14 } else { 10 };
            for j in 0..n {
                let dy = (j as f64 - (n - 1) as f64 / 2.) * h / n as f64;
                rect(f, sign * (w / 2. + 3.), cy + dy, 6., 1., 0xbbcccf, metal);
                if n == 10 {
                    rect(f, dy, cy + sign * (h / 2. + 3.), 1., 6., 0xbbcccf, metal);
                }
            }
        }
        rect(f, 0., cy, w, h, 0x131f2a, rgb(0x627787));
        label(f, pt(0., cy), chip, WHITE, 10. * z);
        for x in [-16., 0., 16.] {
            rect(f, x, cy + h / 2. + 28., 8., 14., 0x897459, gold);
        }
        label(
            f,
            pt(0., bottom - 33.),
            if pico { "SWD" } else { "ICSP" },
            gold,
            9. * z,
        );
        for x in [-11., 0., 11.] {
            rect(f, x, bottom - 14., 5., 5., 0x11202b, gold);
        }
    } else {
        label(f, pt(0., g.center), title, WHITE, 10. * z)
    }
    for (p, (x, y)) in &g.pins {
        let sign = x.signum();
        let inner = sign * (half - 10.);
        stroke(f, pt(*x, *y), pt(inner, *y), wire, z * 1.6);
        rect(f, inner, *y, 10., 10., 0x11202b, gold);
        let mut text = name(p).trim_start_matches("ICSP ").to_owned();
        if g.style == "pico" {
            if let Some(n) = p["adc_channel"].as_u64() {
                text.push_str(&format!("/A{n}"))
            }
            text = if *x < 0. {
                format!("{} {text}", p["number"])
            } else {
                format!("{text} {}", p["number"])
            };
        } else {
            let funcs = list(p, "functions");
            if let Some(t) = funcs.iter().filter_map(Value::as_str).find(|s| {
                matches!(*s, "SDA" | "SCL" | "MISO" | "MOSI" | "SCK" | "SS")
                    || s.starts_with("RX")
                    || s.starts_with("TX")
            }) {
                text.push('/');
                text.push_str(t)
            }
            if funcs.iter().any(|f| f == "pwm") {
                text.insert(0, '~');
            }
        }
        let size = 11f32.min((half as f32 - 50.) / (0.64 * text.len().max(1) as f32));
        let color = if string(p, "kind").starts_with("power") {
            rgb(0xffbcaa)
        } else if string(p, "kind").contains("ground") {
            gold
        } else if p["adc_channel"].is_number() {
            rgb(0x95f0df)
        } else {
            WHITE
        };
        f.fill_text(canvas::Text {
            content: text,
            position: pt(sign * (half - 20.), *y),
            color,
            size: (size * z).into(),
            horizontal_alignment: if *x < 0. {
                alignment::Horizontal::Left
            } else {
                alignment::Horizontal::Right
            },
            vertical_alignment: alignment::Vertical::Center,
            ..Default::default()
        });
    }
}
