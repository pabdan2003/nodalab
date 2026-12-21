//! Stopped instrument glyphs are visual only; running traces use the solver's samples.
use super::*;

fn waveform(scope: bool, mode: &str, duty: f64) -> Vec<Pt> {
    if scope {
        (0..=36)
            .map(|i| {
                let t = f64::from(i) / 36.;
                (
                    -26. + 52. * t,
                    1. - 10.5 * (std::f64::consts::TAU * t).sin(),
                )
            })
            .collect()
    } else {
        match mode {
            "square" => {
                let change = -28. + 56. * duty.clamp(0.02, 0.98);
                vec![(-28., -13.), (change, -13.), (change, 13.), (28., 13.)]
            }
            "triangle" => vec![(-28., 13.), (0., -13.), (28., 13.)],
            _ => (0..=48)
                .map(|i| {
                    let t = f64::from(i) / 48.;
                    (-28. + 56. * t, -13. * (std::f64::consts::TAU * t).sin())
                })
                .collect(),
        }
    }
}

pub(super) fn idle(f: &mut Ink<'_>, map: &Map, component: &Value, scope: bool, part_ink: Color) {
    let positions = waveform(
        scope,
        string(component, "fgen_waveform"),
        num(component, "fgen_duty", 0.5),
    );
    let outline = Path::new(|builder| {
        let project = |p| map.pt(transform(component, p));
        builder.move_to(project(positions[0]));
        for &point in positions.iter().skip(1) {
            builder.line_to(project(point));
        }
    });
    f.stroke(
        &outline,
        Stroke::default()
            .with_color(if scope { rgb(0x50dc78) } else { part_ink })
            .with_width((if scope { 1.2 } else { 1.6 } * map.scale as f32).max(0.75))
            .with_line_cap(canvas::LineCap::Round)
            .with_line_join(canvas::LineJoin::Round),
    );
}

pub(super) fn impedance_caption(part: &Value) -> String {
    let compact = |value, unit| si(value, unit).replace(' ', "");
    if part["z_mode"] == "phasor" {
        format!(
            "{}∠{:.1}°",
            compact(num(part, "z_mag", 100.), "Ω"),
            num(part, "z_phase", 0.)
        )
    } else {
        let (real, imag) = (num(part, "z_real", 100.), num(part, "z_imag", 0.));
        if imag.abs() < 1e-12 {
            compact(real, "Ω")
        } else {
            let sign = if imag < 0. { '−' } else { '+' };
            format!("{}{sign}{}j", compact(real, ""), compact(imag.abs(), "Ω"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopped_scope_is_a_decorative_sine_and_generator_follows_its_shape() {
        let scope = waveform(true, "square", 0.25);
        assert_eq!(scope.len(), 37);
        assert_eq!(scope[0], (-26., 1.));
        assert_eq!(scope[9], (-13., -9.5));
        assert!((scope[36].1 - 1.).abs() < 1e-10);
        let square = waveform(false, "square", 0.25);
        assert_eq!(
            square,
            [(-28., -13.), (-14., -13.), (-14., 13.), (28., 13.)]
        );
        assert_eq!(
            waveform(false, "triangle", 0.5),
            [(-28., 13.), (0., -13.), (28., 13.)]
        );
        let sine = waveform(false, "sin", 0.5);
        assert_eq!(sine[12], (-14., -13.));
    }
    #[test]
    fn impedance_caption_keeps_reactance_and_polar_phase() {
        assert_eq!(
            impedance_caption(&json!({"z_real":100., "z_imag":50.})),
            "100+50Ωj"
        );
        assert_eq!(
            impedance_caption(&json!({"z_real":100., "z_imag":-50.})),
            "100−50Ωj"
        );
        assert_eq!(
            impedance_caption(&json!({"z_mode":"phasor", "z_mag":120., "z_phase":30.})),
            "120Ω∠30.0°"
        );
    }
}
