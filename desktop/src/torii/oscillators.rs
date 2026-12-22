//! Measure LED switching from the transient solver, never from nominal RC values.
use super::*;

#[derive(Debug)]
pub(super) struct Measurement {
    pub frequency_hz: f64,
    pub peak_ma: f64,
    pub stop_seconds: f64,
}

pub(super) fn measure(action: &str, sheet: &Value) -> Result<Option<Measurement>, String> {
    let (end, settle, label) = match action {
        "create_555_astable" => (5., 1., "NE555"),
        "create_rc_741" => (14., 7., "LM741"),
        _ => return Ok(None),
    };
    let resistor = parts(sheet)
        .iter()
        .position(|c| name(c) == "RLED" && kind(c) == "R")
        .ok_or("Falta la resistencia de medida del LED")?;
    // 400 intervals in an 800 ms window gives the reference 2 ms cadence. The
    // solver continues from the accepted state; overlapping samples count once.
    let mut analog = sim::Analog::new(sheet, Analysis::Transient(0.8), None)
        .map_err(|e| format!("{label}: {e}"))?;
    let (mut first, mut last, mut edges) = (0.0, 0.0, 0u32);
    let (mut minimum, mut peak) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut prev_on, mut last_t) = (None, -1.0);
    let deadline = Instant::now() + Duration::from_secs(15);
    while last_t < end - 1e-9 {
        if Instant::now() > deadline {
            return Err(format!(
                "La simulación transitoria del {label} agotó el tiempo"
            ));
        }
        let report = analog.advance(sheet).map_err(|e| format!("{label}: {e}"))?;
        let before = last_t;
        for (i, row) in report.rows.iter().enumerate() {
            let t = report.time_at(i);
            if t <= last_t + 1e-9 || t > end + 1e-9 {
                continue;
            }
            let amps = row[resistor]
                .current
                .filter(|v| v.is_finite())
                .ok_or("Corriente del LED no disponible")?;
            let on = amps > 0.001;
            if prev_on == Some(false) && on && t > settle {
                if edges == 0 {
                    first = t;
                }
                edges += 1;
                last = t;
            }
            minimum = minimum.min(amps);
            peak = peak.max(amps);
            prev_on = Some(on);
            last_t = t;
        }
        if last_t <= before {
            return Err(format!(
                "El transitorio del {label} no llegó al tiempo solicitado"
            ));
        }
    }
    if edges < 3 || peak < 0.002 || minimum > 0.0001 || last <= first {
        return Err(format!(
            "La simulación del {label} no confirmó que el LED parpadeara"
        ));
    }
    Ok(Some(Measurement {
        frequency_hz: f64::from(edges - 1) / (last - first),
        peak_ma: peak * 1000.,
        stop_seconds: last_t,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn astable_uses_measured_current_and_rejects_constant_output() {
        let mut s = template("create_555_astable").unwrap();
        let before = s.clone();
        let m = measure("create_555_astable", &s).unwrap().unwrap();
        println!("NE555: {m:?}");
        assert_eq!(s, before);
        // Reference make_555_astable, 2 ms: 1.03519669 Hz, 6.00323691 mA.
        assert!((m.frequency_hz / 1.03519669 - 1.).abs() < 0.005);
        assert!((m.peak_ma / 6.00323691 - 1.).abs() < 0.005);
        assert!((m.stop_seconds - 5.).abs() < 1e-8);
        let rb = s["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| name(c) == "RB")
            .unwrap();
        rb["value"] = json!(34000.);
        let fast = measure("create_555_astable", &s).unwrap().unwrap();
        assert!((1.8..2.1).contains(&(fast.frequency_hz / m.frequency_hz)));
        let r = s["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| name(c) == "RLED")
            .unwrap();
        r["value"] = json!(1e9);
        assert!(measure("create_555_astable", &s).is_err());
    }

    #[test]
    fn phase_shift_oscillator_matches_qt_after_reopen() {
        use iced::futures::{StreamExt, executor::block_on};
        use iced_runtime::{Action, task};
        let original = template("create_led").unwrap();
        let mut app = App::new();
        app.load(json!({"sheets":[original]}), "fixture.csin".into());
        let old = app.doc.clone();
        let (reply, _read) = std::sync::mpsc::sync_channel(1);
        let call = || Call {
            data: json!({"action":"create_rc_741"}),
            reply: reply.clone(),
            active: Arc::new(AtomicBool::new(true)),
            deadline: Instant::now() + Duration::from_secs(90),
        };
        let s = template("create_rc_741").unwrap();
        let no = app
            .commit_torii_change(&call(), "create_rc_741", s.clone(), "fixture", |_| false)
            .unwrap();
        assert_eq!(app.doc, old);
        assert!(no["simulation"].is_null());
        let mut broken = s.clone();
        broken["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| name(c) == "RLED")
            .unwrap()["value"] = json!(1e9);
        assert!(
            app.commit_torii_change(&call(), "create_rc_741", broken, "fixture", |_| true)
                .is_err()
        );
        assert_eq!(app.doc, old);

        let response = app
            .commit_torii_change(&call(), "create_rc_741", s.clone(), "fixture", |_| true)
            .unwrap();
        let result = &response["simulation"];
        let hz = result["frequencyHz"].as_f64().unwrap();
        let ma = result["peakLedCurrentMa"].as_f64().unwrap();
        println!(
            "LM741: {hz:.12} Hz; {ma:.12} mA; {} s",
            result["stopSeconds"]
        );
        assert!((hz / 1.3353115726999378 - 1.).abs() < 0.002);
        assert!((ma / 3.880975667328705 - 1.).abs() < 0.002);
        assert!((result["stopSeconds"].as_f64().unwrap() - 14.).abs() < 1e-8);
        assert_eq!(list(&app.doc, "sheets").len(), 2);
        assert_eq!(document::sheet(&app.doc, 0), document::sheet(&old, 0));
        assert_eq!(app.sheet(), &s);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phase-shift.csin");
        app.copy_path = Some(file.clone());
        app.save(false);
        assert!(!app.error, "{}", app.notice);
        app.load(
            document::parse(&std::fs::read(file).unwrap()).unwrap(),
            "phase-shift.csin".into(),
        );
        app.idx = 1;
        let saved = app.doc.clone();
        let mut run = task::into_stream(app.update(Msg::Toggle)).expect("run schematic");
        assert!(app.live.is_some());
        let mut lit = false;
        let led = parts(app.sheet())
            .iter()
            .position(|c| name(c) == "LED1")
            .unwrap();
        for _ in 0..58 {
            let Action::Output(message @ Msg::Result(_, _)) = block_on(run.next()).unwrap() else {
                panic!("expected a real live simulation result");
            };
            let _ = app.update(message);
            assert!(!app.error, "{}", app.notice);
            let report = app.report.as_ref().unwrap();
            let end = report.time_at(report.rows.len() - 1);
            assert_eq!(report.mode, Analysis::Transient(0.8));
            if end > 3.25
                && report
                    .rows
                    .iter()
                    .any(|r| r[led].current.unwrap_or(0.) > 0.001)
            {
                lit = true;
                break;
            }
        }
        assert!(lit, "the reopened sheet never lit its LED");
        assert_eq!(app.doc, saved);
        drop(run);
    }

    #[test]
    fn isolated_pasted_marker_does_not_change_ordinary_lm741() {
        let mut s = template("create_rc_741").unwrap();
        let cap = s["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| name(c) == "C1")
            .unwrap();
        // Pasting copies the marker but intentionally clears the connections.
        cap["node1"] = json!("");
        cap["node2"] = json!("");
        assert_eq!(sim::automatic(&s), Analysis::Dc);
    }

    #[test]
    fn continued_phase_shift_keeps_its_transient_integrator() {
        let s = template("create_rc_741").unwrap();
        let mut old = sim::Analog::new(&s, Analysis::Transient(0.8), None).unwrap();
        let _ = old.advance(&s).unwrap();
        let mut rebuilt = sim::Analog::new(&s, Analysis::Transient(0.8), Some(&old)).unwrap();
        let expected = old.advance(&s).unwrap();
        let got = rebuilt.advance(&s).unwrap();
        // Rebuilding discards the window but starts at the last accepted point.
        let expect_i = expected.rows.len() - 1;
        let got_i = (0..got.rows.len())
            .find(|&i| (got.time_at(i) - expected.time_at(expect_i)).abs() < 1e-9)
            .expect("both runs include the same sample time");
        let i = parts(&s).iter().position(|c| name(c) == "C1").unwrap();
        assert!((got.rows[got_i][i].volts[1] - expected.rows[expect_i][i].volts[1]).abs() < 1e-9);
    }
}
