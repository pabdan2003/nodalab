// SPDX-License-Identifier: MIT
use super::*;
use verification::{
    Finding,
    Level::{Error, Info, Ok as Good, Warning},
    item, log_lines,
};

fn process(lines: &mut Vec<Finding>, title: &str, r: &Value) -> bool {
    let ok = r["status"] == 0 && r["timed_out"] == false;
    let code = if r["timed_out"] == true {
        "timeout".into()
    } else {
        r["status"].to_string()
    };
    lines.push(item(
        if ok { Good } else { Error },
        format!("{title} · exit {code}"),
    ));
    for k in ["stdout", "stderr"] {
        lines.extend(log_lines(string(r, k), true));
    }
    ok
}

#[derive(Default, Clone, Debug)]
pub struct Output {
    pub lines: Vec<Finding>,
    pub traces: Vec<PathBuf>,
    pub pex: Option<PathBuf>,
    pub gds: Option<PathBuf>,
    pub passed: bool,
}
impl Output {
    pub(super) fn report(kind: Kind, r: &Value) -> Self {
        let mut out = Self::default();
        let lines = &mut out.lines;
        out.passed = match kind {
            Kind::Bench => {
                let mut ok = process(lines, "HDL", &r["compile"]) && !list(r, "runs").is_empty();
                for run in list(r, "runs") {
                    let label = if run["seed"].is_null() {
                        "Simulation".into()
                    } else {
                        format!("Seed {}", run["seed"])
                    };
                    ok &= process(lines, &label, &run["report"]);
                }
                if !r["coverage"].is_null() {
                    ok &= process(lines, "Coverage", &r["coverage"]["report"]);
                    lines.push(item(Info, string(&r["coverage"], "info")));
                }
                out.traces = list(r, "traces")
                    .iter()
                    .filter_map(|s| s.as_str().map(PathBuf::from))
                    .collect();
                ok
            }
            Kind::Asic => {
                lines.push(item(
                    Info,
                    format!("{} · {}", string(r, "pdk"), string(r, "revision")),
                ));
                let mut ok = true;
                for d in list(r, "drc") {
                    let clean = d["status"] == "clean" && d["violations"] == 0;
                    ok &= clean;
                    lines.push(item(
                        if clean { Good } else { Error },
                        format!(
                            "DRC · {} · {} {}",
                            string(d, "deck"),
                            d["violations"],
                            string(d, "error")
                        ),
                    ));
                    if !clean && let Some(path) = d["markers"].as_str() {
                        match verification::read(Path::new(path), 64 << 20)
                            .and_then(|s| verification::markers(&s, "", 1.))
                        {
                            Ok(m) => lines.extend(m),
                            Err(e) => lines.push(item(Warning, e)),
                        }
                    }
                    ok &= process(lines, "DRC", &d["report"]);
                }
                for (key, pass) in [("lvs", "match"), ("pex", "extracted")] {
                    let stage = &r[key];
                    if stage.is_null() {
                        continue;
                    }
                    let good = stage["status"] == pass;
                    ok &= good;
                    lines.push(item(
                        if good { Good } else { Error },
                        format!("{} · {}", key.to_uppercase(), string(stage, "status")),
                    ));
                    if key == "pex" && good {
                        out.pex = stage["netlist"].as_str().map(PathBuf::from);
                        lines.push(item(
                            Info,
                            format!(
                                "{} R · {} C",
                                stage["resistor_cards"], stage["capacitor_cards"]
                            ),
                        ));
                    }
                    ok &= process(lines, key, &stage["report"]);
                }
                ok && lines.len() > 1
            }
            Kind::Synth | Kind::Physical => {
                for trial in list(r, "trials") {
                    let mark = if r["selected"] == trial["profile"] {
                        "*"
                    } else {
                        ""
                    };
                    let metrics = if trial["valid"] == true {
                        format!(
                            "{:.2} µm² · {:.2} µW · setup {:.3} ns · hold {:.3} ns",
                            num(trial, "area_um2", f64::NAN),
                            num(trial, "watts", f64::NAN) * 1e6,
                            num(trial, "setup_ns", f64::NAN),
                            num(trial, "hold_ns", f64::NAN)
                        )
                    } else {
                        "invalid".into()
                    };
                    lines.push(item(
                        Info,
                        format!("{mark} {} · {metrics}", string(trial, "profile")),
                    ));
                }
                out.gds = r["artifacts"]["gds"].as_str().map(PathBuf::from);
                if let Some(files) = r["artifacts"].as_object() {
                    for (k, v) in files {
                        lines.push(item(Info, format!("{k} · {v}")));
                    }
                }
                for k in ["netlist", "statistics"] {
                    if let Some(v) = r[k].as_str() {
                        lines.push(item(Info, v));
                    }
                }
                process(lines, string(r, "status"), &r["report"])
                    && matches!(r["status"].as_str(), Some("mapped" | "routed"))
            }
            Kind::Power => {
                let mut ok = true;
                for (name, grid) in [("DC", r), ("Transient", &r["transient"])] {
                    if grid.is_null() {
                        continue;
                    }
                    let exceeds = grid["drop_exceeds_limit"] == true;
                    ok &= !exceeds;
                    if let Some(v) = grid["worst_drop_v"].as_f64() {
                        lines.push(item(
                            if exceeds { Error } else { Good },
                            format!("{name} · IR max {:.4} mV", 1000. * v),
                        ));
                    }
                    for key in ["current_density_violations", "sg13g2_current_violations"] {
                        if let Some(n) = grid[key].as_u64() {
                            ok &= n == 0;
                            lines.push(item(
                                if n == 0 { Good } else { Error },
                                format!("{key} · {n}"),
                            ));
                        }
                    }
                    for segment in list(grid, "segments") {
                        for path in [
                            "/peak_density_exceeds_limit",
                            "/thermal/exceeds_limit",
                            "/sg13g2/exceeds_at_105_c",
                            "/sg13g2/temperature_above_rating",
                            "/electromigration/life_below_limit",
                        ] {
                            if segment.pointer(path) == Some(&Value::Bool(true)) {
                                ok = false;
                                lines.push(item(
                                    Error,
                                    format!(
                                        "{} → {} · {path}",
                                        string(segment, "a"),
                                        string(segment, "b")
                                    ),
                                ));
                            }
                        }
                    }
                }
                if let Some(nodes) = r["node_drop_v"].as_object() {
                    for (node, v) in nodes.iter().take(5000) {
                        if let Some(v) = v.as_f64() {
                            lines.push(item(Info, format!("{node} · {:.4} mV", 1000. * v)));
                        }
                    }
                }
                ok && r["worst_drop_v"].is_number()
            }
        };
        out
    }
    pub(super) fn hierarchy(data: &[u8]) -> Result<Self, String> {
        let r = engine::inspect_hierarchy(data)?;
        let mut lines = vec![
            item(
                Info,
                format!(
                    "{} · {} cells · {:.6} nm/DBU",
                    string(&r, "library"),
                    list(&r, "cells").len(),
                    num(&r, "dbu_m", 0.) * 1e9
                ),
            ),
            item(
                Info,
                format!(
                    "TOP · {}",
                    list(&r, "top")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
        ];
        let passed = list(&r, "missing").is_empty() && r["cyclic"] == false;
        if r["cyclic"] == true {
            lines.push(item(Error, "Cyclic hierarchy / Ciclo de referencias"));
        }
        if !list(&r, "missing").is_empty() {
            lines.push(item(
                Error,
                format!("Missing / Ausentes · {}", r["missing"]),
            ));
        }
        for cell in list(&r, "cells") {
            lines.push(item(Info, format!("[{}]", string(cell, "name"))));
            if let Some(refs) = cell["references"].as_object() {
                for (name, n) in refs {
                    lines.push(item(Info, format!("    → {name} × {n}")));
                }
            }
            for l in list(cell, "layers") {
                let id = format!("{}/{}", l[0], l[1]);
                lines.push(item(
                    Info,
                    format!("    {id:<8} {:<14} × {}", layout::layer_name(&id), l[2]),
                ));
            }
        }
        Ok(Self {
            lines,
            passed,
            ..Default::default()
        })
    }
}
