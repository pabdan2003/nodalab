use super::{Value, analyze, json};

fn run(mut project: Value) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!(
        "nodalab-grid-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    project["work"] = json!(dir);
    let result = analyze(&project.to_string());
    std::fs::remove_dir_all(dir).unwrap();
    result.map(|mut v| v["transient"].take())
}

#[test]
fn onsemi_thermal_reference() {
    // AND8380/D table 6, two mounting configurations. R in K/W, tau in seconds.
    for (theta, tail) in [
        (69.7, [(4., 4.41), (7.9, 1.67), (32., 72.4)]),
        (186.3, [(15.4, 0.42), (64.3, 10.98), (80.9, 31.3)]),
    ] {
        let mut terms = vec![
            (0.068, 1e-6),
            (0.148, 1e-5),
            (0.466, 1e-4),
            (0.347, 2.3e-4),
            (8.42, 0.014),
            (9.92, 0.071),
            (6.4, 0.340),
        ];
        terms.extend(tail);
        let mut project = json!({"supply_v":1,"pads":["V"],"loads_a":{"X":0},
            "segments":[{"a":"V","b":"X","ohms":1}],
            "transient":{"step_s":1,"ambient_k":300,"probes":[],
                "package":{"source":"https://www.onsemi.com/download/application-notes/pdf/and8380-d.pdf",
                "theta_ja_k_per_w":theta,"foster":terms,"max_error_k_per_w":0.1},
                "frames":[{"steps":1000,"loads_a":{},"extra_power_w":0.25},{"steps":100,"loads_a":{}}]}});
        let result = run(project.clone()).unwrap();
        let trace = &result["package"]["junction_k"];
        assert!(((trace[1000].as_f64().unwrap() - 300.) * 4. - theta).abs() < 0.1);
        for t in [1usize, 10, 100, 1000, 1001, 1100] {
            let expected: f64 = terms
                .iter()
                .map(|(r, tau)| {
                    r * (1. - (-(t.min(1000) as f64) / tau).exp())
                        * (-(t.saturating_sub(1000) as f64) / tau).exp()
                })
                .sum();
            assert!((trace[t].as_f64().unwrap() - 300. - expected / 4.).abs() < 1e-9);
        }
        project["transient"]["package"]["theta_ja_k_per_w"] = json!(80);
        assert!(run(project).unwrap_err().contains("Foster error"));
    }
}

#[test]
fn ihp_current_and_resistance_tables() {
    // IHP process control 2.14 and 2.16. Zero width denotes a contact or via.
    let mut cases = vec![
        ("Metal1".to_owned(), 1., 1., 3400.),
        ("Metal1".into(), 0.16, 0.36, 3400.),
        ("TopMetal1".into(), 2., 30., 3700.),
        ("TopMetal2".into(), 3., 48., 3800.),
        ("Contact".into(), 0., 0.3, 0.),
        ("TopVia1".into(), 0., 1.4, 0.),
        ("TopVia2".into(), 0., 10., 0.),
    ];
    for i in 2..=5 {
        cases.extend([
            (format!("Metal{i}"), 1., 2., 3500.),
            (format!("Metal{i}"), 0.2, 0.6, 3500.),
            (format!("Via{}", i - 1), 0., 0.4, 0.),
        ]);
    }
    let mut segments = vec![];
    let mut loads = std::collections::BTreeMap::new();
    for (i, (layer, width, limit, _)) in cases.iter().enumerate() {
        let node = (i + 1).to_string();
        let mut geom = json!({"layer":layer});
        if *width > 0. {
            geom["width_um"] = json!(width);
        }
        segments.push(json!({"a":"V","b":node,"ohms":1,"sg13g2":geom}));
        loads.insert(node, 1.5 * limit / 1000.);
    }
    let result=run(json!({"supply_v":1,"pads":["V"],"loads_a":{"1":0},"segments":segments,
        "transient":{"step_s":0.1,"ambient_k":378.15,"probes":loads.keys().collect::<Vec<_>>(),"sg13g2_tcr":true,
        "frames":[{"steps":1,"loads_a":loads},{"steps":1,"loads_a":{}}]}})).unwrap();
    let rows = result["segments"].as_array().unwrap();
    assert_eq!(rows.len(), cases.len());
    for (segment, (_, _, limit, ppm)) in rows.iter().zip(cases) {
        let data = &segment["sg13g2"];
        assert!((data["limit_a"].as_f64().unwrap() - limit / 1000.).abs() < 1e-10);
        assert_eq!(data["exceeds_at_105_c"], true);
        assert_eq!(data["mean_abs_exceeds_at_105_c"], false);
        assert!((data["mean_abs_a"].as_f64().unwrap() - limit * 0.00075).abs() < 1e-10);
        let node = segment["b"].as_str().unwrap();
        assert!(
            (result["probe_drop_v"][node][1].as_f64().unwrap()
                - loads[node] * (1. + ppm * 1e-6 * 78.15))
                .abs()
                < 1e-10
        );
    }
}
