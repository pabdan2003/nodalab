//! Use the original component catalog for defaults and calibration limits.
use super::*;
use iced::widget::checkbox;
fn number_spec(c: &Value, key: &str) -> &'static Value {
    let specs = &catalog::labels()["sensors"][kind(c)];
    if key == "drive.target" {
        &specs["value"]
    } else if key.starts_with("drive.") {
        &catalog::labels()["timing"][key]
    } else {
        &specs[key]
    }
}

fn linked_calibration(c: &Value) -> Option<(&'static str, &'static str)> {
    match kind(c) {
        "LDR" => Some(("cal.r10", "cal.dark")),
        "FSR" => Some(("cal.r1", "cal.open")),
        "PTC_SWITCH" => Some(("cal.cold", "cal.hot")),
        _ => None,
    }
}
fn saved_calibration(c: &Value, key: &str) -> f64 {
    num(
        &c["sensor_params"],
        &key[4..],
        num(number_spec(c, key), "default", 0.),
    )
}
fn set_calibration(c: &mut Value, key: &str, value: f64) {
    if !c["sensor_params"].is_object() {
        c["sensor_params"] = json!({});
    }
    c["sensor_params"][key] = json!(value);
}

pub(super) fn edit(c: &mut Value, k: &str, mut n: f64) -> Result<bool, String> {
    let spec = number_spec(c, k);
    if !spec.is_object() {
        return Ok(false);
    }
    let (lo, hi) = (num(spec, "minimum", 0.), num(spec, "maximum", 0.));
    if linked_calibration(c).is_some_and(|(_, dependent)| k == dependent) {
        // The dependent spin box also has its usual catalog floor.
        n = n.max(lo);
    }
    if !(lo..=hi).contains(&n) {
        return Err(format!("{} · {lo} … {hi}", string(spec, "label")));
    }
    if let Some(key) = k.strip_prefix("cal.") {
        set_calibration(c, key, n);
    } else if k == "value" {
        c[k] = json!(n);
    } else {
        set_property(c, k, json!(n));
    }
    Ok(true)
}

/// Match Qt's setMinimum(): increasing a reference raises a dependent
/// value immediately. Lowering the reference never rolls that value back.
pub(super) fn raise_dependent_input(
    panel: &mut Panel,
    c: &Value,
    field: &'static str,
    input: &str,
) {
    let Some((reference, dependent)) = linked_calibration(c).filter(|(r, _)| *r == field) else {
        return;
    };
    let spec = number_spec(c, reference);
    let bounds = num(spec, "minimum", 0.)..=num(spec, "maximum", 0.);
    let Some(next) = parse_si(input).filter(|n| bounds.contains(n)) else {
        return;
    };
    let get = |key| {
        panel
            .inputs
            .get(key)
            .and_then(|raw| parse_si(raw))
            .unwrap_or_else(|| saved_calibration(c, key))
    };
    let current = get(dependent);
    let previous_reference = get(reference);
    let retained = if bounds.contains(&previous_reference) {
        previous_reference
    } else {
        next
    };
    let target = next.max(retained).max(current);
    if target > current {
        panel.inputs.insert(dependent, target.to_string());
    }
}

pub(super) fn finish_draft(c: &mut Value) {
    if let Some((reference, dependent)) = linked_calibration(c) {
        let spec = number_spec(c, dependent);
        let minimum = saved_calibration(c, reference)
            .clamp(num(spec, "minimum", 0.), num(spec, "maximum", 0.));
        if saved_calibration(c, dependent) < minimum {
            set_calibration(c, &dependent[4..], minimum);
        }
    }
    // In Properties the full stimulus range is allowed. If a committed
    // illuminance exceeds the current manual slider scale, extend that scale.
    if kind(c) == "LDR" && value(c) > num(c, "light_full_scale", 1000.) {
        c["light_full_scale"] = json!(value(c));
    }
}

// Bounds and increments come from the same catalog as the original form.
pub(super) fn sensor_spin(c: &Value, key: &str) -> Option<(f64, f64, f64)> {
    let spec = number_spec(c, key);
    let mut low = spec["minimum"].as_f64()?;
    let high = spec["maximum"].as_f64()?;
    if let Some((reference, _)) = linked_calibration(c).filter(|(_, d)| *d == key) {
        low = low.max(saved_calibration(c, reference)).min(high);
    }
    let step = if key == "drive.target" || key == "drive.theta" {
        1.
    } else if key.starts_with("drive.") || high <= 50. {
        0.01
    } else {
        1.
    };
    Some((low, high, step))
}
impl Panel {
    fn sensor_number<'a>(
        &self,
        c: &Value,
        key: &'static str,
        label: impl Into<String>,
        default: f64,
    ) -> Element<'a, Msg> {
        let Some((low, high, step)) = sensor_spin(c, key) else {
            return self.input(key, label, default);
        };
        let input = self.input_with_step(key, label, default, Some(sensor_step(step, low, high)));
        let n = self
            .inputs
            .get(key)
            .and_then(|v| parse_si(v))
            .unwrap_or(default);
        let decimals = if key.starts_with("drive.") && key != "drive.target" {
            1e6
        } else {
            1e4
        };
        let spin = |dir: f64, s: &'static str| {
            let next = ((n + dir * step).clamp(low, high) * decimals).round() / decimals;
            arrow(s, Msg::Panel(self.id, Event::Edit(key, next.to_string())))
        };
        row![
            input,
            iced::widget::column![spin(1., "up"), spin(-1., "down")]
        ]
        .align_y(Center)
        .into()
    }
    pub(super) fn sensor_form<'a>(&self, a: &App, d: &Value) -> Element<'a, Msg> {
        let id = self.id;
        let t = |en, es| a.tr(en, es);
        let label = |key: &str, spec: &'static Value| {
            if a.english {
                return string(spec, "label");
            }
            match key {
                "value" => match self.kind.as_str() {
                    "LDR" => "Iluminancia (lx)",
                    "FSR" => "Fuerza (N)",
                    "STRAIN" => "Deformación (µε)",
                    _ => "Temperatura (°C)",
                },
                "cal.r10" => "Resistencia a 10 lx (Ω)",
                "cal.dark" => "Resistencia a oscuras (Ω)",
                "cal.gamma" => "Exponente de luz (γ)",
                "cal.r25" => "Resistencia a 25 °C (Ω)",
                "cal.cold" => "Resistencia en frío (Ω)",
                "cal.hot" => "Resistencia en caliente (Ω)",
                "cal.trip" => "Centro de transición (°C)",
                "cal.span" => "Ancho de transición (°C)",
                "cal.alpha" => "Coeficiente (ppm/K)",
                "cal.milliohms" => "Resistencia a 25 °C (mΩ)",
                "cal.r1" => "Resistencia a 1 N (Ω)",
                "cal.open" => "Resistencia sin carga (Ω)",
                "cal.exponent" => "Exponente de fuerza",
                "cal.r0" => "Resistencia en reposo (Ω)",
                "cal.gf" => "Factor de galga",
                "drive.delay" => "Retardo (s)",
                "drive.duration" => "Rampa o periodo (s)",
                "drive.tau" => "Constante de tiempo (s)",
                "drive.theta" => "Resistencia térmica (K/W)",
                _ => string(spec, "label"),
            }
        };
        let mut fields = Column::new().spacing(7);
        for (key, spec) in catalog::labels()["sensors"][&self.kind]
            .as_object()
            .unwrap()
        {
            let v = key.strip_prefix("cal.").map_or(value(d), |k| {
                num(&d["sensor_params"], k, num(spec, "default", 0.))
            });
            fields = fields.push(self.sensor_number(d, key, label(key, spec), v));
        }
        if let Some(r) = sensors::ohms(d, value(d)) {
            fields = fields.push(row![
                text(t("Initial resistance", "Resistencia inicial"))
                    .size(12)
                    .width(176),
                text(si(r, "Ω")).size(13)
            ]);
        }
        let drive = &d["sensor_drive"];
        let modes = ["constant", "step", "ramp", "cycle"];
        let names = if a.english {
            ["Constant", "Step", "Ramp", "Sinusoidal"]
        } else {
            ["Constante", "Paso", "Rampa", "Sinusoidal"]
        };
        let i = modes.iter().position(|k| drive["mode"] == *k).unwrap_or(0);
        let pick = pick_list(names, Some(names[i]), move |s| {
            let selected = names.iter().position(|n| *n == s).unwrap_or(0);
            Msg::Panel(id, Event::Set("drive.mode", json!(modes[selected])))
        })
        .width(Fill)
        .style(ui::selector)
        .text_size(12);
        fields = fields.push(
            row![
                text(t("Transient stimulus", "Estímulo transitorio"))
                    .size(12)
                    .width(176),
                pick
            ]
            .align_y(Center),
        );
        let heat = sensors::heating(d);
        let lag = drive["lag"] == true;
        let toggle = move |key, title: &'static str, on| {
            checkbox(title, on)
                .size(15)
                .text_size(12)
                .on_toggle(move |v| Msg::Panel(id, Event::Set(key, json!(v))))
        };
        if i != 0 {
            fields = fields.push(self.sensor_number(
                d,
                "drive.target",
                format!("{} ({})", t("Target", "Objetivo"), string(d, "unit")),
                num(drive, "target", value(d)),
            ));
            if !heat {
                fields = fields.push(toggle(
                    "drive.lag",
                    t("First-order response", "Respuesta de primer orden"),
                    lag,
                ));
            }
            if drive["manual"] == true {
                fields = fields.push(toggle(
                    "drive.manual",
                    t("Manual override", "Control manual"),
                    true,
                ));
            }
        }
        if sensors::thermal(d) {
            fields = fields.push(toggle(
                "drive.heating",
                t("Self-heating", "Autocalentamiento"),
                heat,
            ));
        }
        for (key, show) in [
            ("drive.delay", i != 0),
            ("drive.duration", i > 1),
            ("drive.tau", heat || (lag && i != 0)),
            ("drive.theta", heat),
        ] {
            if show {
                let spec = &catalog::labels()["timing"][key];
                fields = fields.push(self.sensor_number(
                    d,
                    key,
                    label(key, spec),
                    num(drive, &key[6..], num(spec, "default", 0.)),
                ));
            }
        }
        fields.into()
    }
}

pub(super) fn size(c: &Value) -> (f32, f32) {
    let drive = &c["sensor_drive"];
    let mut h: f32 = match kind(c) {
        "PTC_SWITCH" => 420.,
        "LDR" | "FSR" => 364.,
        _ => 345.,
    };
    if sensors::heating(c) {
        h += 68.;
    }
    if matches!(string(drive, "mode"), "step" | "ramp" | "cycle") {
        h += 151.;
    }
    (370., h.min(550.))
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    #[test]
    fn dependent_calibrations_clamp_like_qt_and_do_not_revert_when_minimum_falls() {
        for (kind, reference, dependent, initial, raised, lowered) in [
            ("LDR", "cal.r10", "cal.dark", 15000., 23000., 8000.),
            ("FSR", "cal.r1", "cal.open", 15000., 24000., 7000.),
            ("PTC_SWITCH", "cal.cold", "cal.hot", 40., 60., 5.),
        ] {
            let mut c = catalog::create(&empty(), kind, (0., 0.));
            set_calibration(&mut c, &reference[4..], initial / 2.);
            set_calibration(&mut c, &dependent[4..], initial);
            let s = json!({"components":[c],"wires":[]});
            let stored = &parts(&s)[0];
            let mut p = Panel::new(window::Id::unique(), 0, 0, stored);
            let n = raised.to_string();
            raise_dependent_input(&mut p, stored, reference, &n);
            p.inputs.insert(reference, n);
            let draft = p.draft(&s).unwrap();
            assert_eq!(sensor_spin(&draft, dependent).unwrap().0, raised);
            assert_eq!(saved_calibration(&draft, dependent), raised);
            assert_eq!(saved_calibration(stored, dependent), initial);

            let n = lowered.to_string();
            raise_dependent_input(&mut p, stored, reference, &n);
            p.inputs.insert(reference, n);
            let draft = p.draft(&s).unwrap();
            assert_eq!(sensor_spin(&draft, dependent).unwrap().0, lowered);
            assert_eq!(saved_calibration(&draft, dependent), raised);

            p.inputs.insert(dependent, (lowered / 2.).to_string());
            assert_eq!(saved_calibration(&p.draft(&s).unwrap(), dependent), lowered);
            p.inputs.insert(dependent, "abc".into());
            assert!(p.draft(&s).is_err());
        }
    }

    #[test]
    fn editing_illuminance_above_the_manual_scale_extends_it_only_in_the_draft() {
        let s = json!({"components":[{"name":"L1","type":"LDR","x":0,"y":0,
            "value":20.,"light_full_scale":200.,"custom":"keep"}],"wires":[]});
        let stored = &parts(&s)[0];
        let mut p = Panel::new(window::Id::unique(), 0, 0, stored);
        p.inputs.insert("value", "1500".into());
        let draft = p.draft(&s).unwrap();
        assert_eq!(draft["value"], 1500.);
        assert_eq!(draft["light_full_scale"], 1500.);
        assert_eq!(draft["custom"], "keep");
        assert_eq!(stored["light_full_scale"], 200.);
    }

    #[test]
    fn step_controls_follow_sensor_catalog_and_live_limits() {
        let c = json!({"type":"LDR","sensor_params":{"r10":23000.}});
        assert_eq!(sensor_spin(&c, "value"), Some((0., 1e6, 1.)));
        assert_eq!(sensor_spin(&c, "cal.gamma"), Some((0.05, 2., 0.01)));
        assert_eq!(sensor_spin(&c, "cal.dark"), Some((23000., 1e10, 1.)));
        assert_eq!(sensor_spin(&c, "drive.delay").unwrap().2, 0.01);
        assert_eq!(sensor_spin(&c, "drive.theta").unwrap().2, 1.);
        assert_eq!(sensor_spin(&c, "name"), None);
    }
}
