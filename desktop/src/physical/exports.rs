// SPDX-License-Identifier: MIT
//! Mechanical/BOM exports use the effective (possibly unsaved) board, not a
//! renderer screenshot. No Qt, CAD application, external program or network.
use super::*;
use std::{collections::BTreeSet, path::PathBuf, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gerber,
    Cnc,
    Odb,
    Dxf,
    Ipc,
    Bom,
    Step,
}

fn reference(fp: &Value) -> &str {
    fp["reference"].as_str().unwrap_or("?")
}

fn package_name(name: &str) -> String {
    // Like the Qt board loader: keep custom names, normalize old product
    // prefixes only if the resulting geometry exists in our built-in library.
    let Some((prefix, suffix)) = name.split_once('_') else {
        return name.into();
    };
    if prefix.is_empty() || !prefix.chars().all(char::is_alphabetic) {
        return name.into();
    }
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let db: Value =
            serde_json::from_str(include_str!("../packages.json")).expect("built-in packages");
        db["packages"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    });
    let candidate = format!("NODALAB_{suffix}");
    if names.contains(&candidate) {
        candidate
    } else {
        name.into()
    }
}

fn csv_field(s: &str) -> String {
    // Python str.lstrip additionally treats the four ASCII separators as whitespace.
    let trim =
        s.trim_start_matches(|ch: char| ch.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&ch));
    let s = if trim.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.into()
    };
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}
fn bom(b: &Value) -> Vec<u8> {
    let mut groups = BTreeMap::<(&str, &str, String), Vec<&str>>::new();
    for fp in list(b, "footprints") {
        groups
            .entry((
                string(fp, "component_type"),
                string(fp, "value"),
                package_name(string(fp, "footprint_name")),
            ))
            .or_default()
            .push(reference(fp));
    }
    let mut output = String::from("\u{feff}Quantity,References,Component,Value,Footprint\r\n");
    for ((kind, value, pkg), mut refs) in groups {
        refs.sort_unstable();
        output.push_str(&format!(
            "{},{},{},{},{}\r\n",
            refs.len(),
            csv_field(&refs.join(" ")),
            csv_field(kind),
            csv_field(value),
            csv_field(&pkg)
        ));
    }
    output.into_bytes()
}
fn to_bytes(value: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|e| e.to_string())
}

fn assembly(b: &Value) -> Result<Value, String> {
    if !b["outline"].is_array() {
        return Err("Define the PCB outline / Define el contorno de la placa".into());
    }
    let [left, _, _, bottom] = pcb::outline(b)?;
    let outline = &b["outline"];
    let default_stack = json!([
        {"name":"F.Cu","material":"Copper","thickness":0.035},
        {"name":"Dielectric1","material":"FR-4","thickness":1.53},
        {"name":"B.Cu","material":"Copper","thickness":0.035}
    ]);
    let stack = b.get("stackup").unwrap_or(&default_stack);
    let layers = stack.as_array().ok_or("Invalid PCB stack")?;
    // Validate the stack and sum in the original layer order.
    nodalab_engine::validate_physical_pcb_stack(&to_bytes(stack)?).ok_or("Invalid PCB stack")?;
    let thickness = layers.iter().map(|l| num(l, "thickness", 0.)).sum::<f64>();
    let mut z = thickness / 2.;
    let thickness = flex::number(&b["flex"], "finished_mm").unwrap_or(thickness);
    let half = thickness / 2.;
    let mut copper = Vec::new();
    for (i, l) in layers.iter().enumerate() {
        let t = num(l, "thickness", 0.);
        if i % 2 == 0 {
            copper.push((string(l, "name"), z - t / 2.));
        }
        z -= t;
    }
    let mut holes = Vec::new();
    let mut parts = Vec::new();
    for fp in list(b, "footprints") {
        for pad in list(fp, "pads") {
            let d = num(
                pad,
                "drill_mm",
                if pad["pad_type"] == "smd" { 0. } else { 1. },
            );
            if d > 0. {
                let (x, y) = pcb::place(fp, pcb::mm(pad));
                holes.push([x - left, bottom - y, d, -half, half]);
            }
        }
        let model = &fp["model_3d"];
        if model.is_null() {
            continue;
        }
        let zero = json!([0., 0., 0.]);
        parts.push(json!({"name":reference(fp),"vertices":model["vertices"],"faces":model["faces"],
            "rotation":model.get("rotation").unwrap_or(&zero),"offset":model.get("offset").unwrap_or(&zero),
            "position":[num(fp,"x_mm",0.)-left,bottom-num(fp,"y_mm",0.)],
            "angle":num(fp,"angle",0.),"back":fp["side"]=="B.Cu"}));
    }
    let default_span = json!(["F.Cu", "B.Cu"]);
    for via in list(b, "vias") {
        if via["copper_filled"] == true {
            continue;
        }
        let span = via
            .get("layers")
            .unwrap_or(&default_span)
            .as_array()
            .ok_or("Invalid via span")?;
        if span.len() < 2 {
            return Err("Invalid via span".into());
        }
        let ix = |value: &Value| {
            copper
                .iter()
                .position(|(s, _)| value.as_str() == Some(*s))
                .ok_or("Invalid via span")
        };
        let (a, b) = (ix(&span[0])?, ix(&span[span.len() - 1])?);
        let (first, last) = (a.min(b), a.max(b));
        if first == last
            || span.len() != last - first + 1
            || !copper[first..=last]
                .iter()
                .all(|(name, _)| span.iter().any(|s| s.as_str() == Some(*name)))
        {
            return Err("Invalid via span".into());
        }
        let hi = if first == 0 { half } else { copper[first].1 };
        let lo = if last + 1 == copper.len() {
            -half
        } else {
            copper[last].1
        };
        let (x, y) = pcb::mm(via);
        holes.push([x - left, bottom - y, num(via, "drill_mm", 0.3), lo, hi]);
    }
    holes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    holes.dedup();
    Ok(json!({"size":[outline[2],outline[3]],"thickness":thickness,"holes":holes,"parts":parts}))
}

impl Workspace {
    pub(super) fn export_pcb(&mut self, kind: Format, en: bool) -> Result<(), String> {
        // Headless tests exercise actual menu dispatch without opening a system chooser.
        #[cfg(test)]
        if let Some((allow, path)) = tests::SELECTION.take() {
            return self.export_with(kind, |_| allow, || path);
        }
        let (title, default, ext) = match kind {
            Format::Cnc => ("CNC", "pcb-cnc.zip", "zip"),
            Format::Odb => ("ODB++", "pcb-odb.tgz", "tgz"),
            Format::Gerber => ("Gerber + Excellon", "pcb-fabrication.zip", "zip"),
            Format::Dxf => ("DXF", "pcb-mechanical.dxf", "dxf"),
            Format::Ipc => ("IPC-D-356A", "pcb-test.d356", "d356"),
            Format::Bom => (
                if en {
                    "Export BOM"
                } else {
                    "Exportar lista de materiales"
                },
                "bom.csv",
                "csv",
            ),
            Format::Step => (
                if en {
                    "Export STEP assembly"
                } else {
                    "Exportar ensamblaje STEP"
                },
                "pcb-assembly.step",
                "step",
            ),
        };
        self.export_with(kind,|missing|{
            let msg=if en {format!("Only the board and assigned models are included. No model for: {}. Continue?",missing.join(", "))}
                else{format!("Solo se incluyen la placa y los modelos asignados. Sin modelo: {}. ¿Continuar?",missing.join(", "))};
            rfd::MessageDialog::new().set_title(title).set_description(msg).set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes
        },||rfd::FileDialog::new().set_title(title).set_file_name(default).add_filter(ext.to_ascii_uppercase(),&[ext]).save_file())
    }

    fn export_with(
        &mut self,
        kind: Format,
        confirm: impl FnOnce(&[&str]) -> bool,
        choose: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<(), String> {
        if self.mask {
            return Err("PCB only".into());
        }
        let b = self.effective_board()?;
        if kind == Format::Step {
            let missing: Vec<_> = list(&b, "footprints")
                .iter()
                .filter(|fp| fp["model_3d"].is_null())
                .map(reference)
                .collect();
            if !missing.is_empty() && !confirm(&missing) {
                return Ok(());
            }
        }
        let Some(mut path) = choose() else {
            return Ok(());
        };
        let ext = match kind {
            Format::Bom => "csv",
            Format::Step => "step",
            Format::Gerber | Format::Cnc => "zip",
            Format::Odb => "tgz",
            Format::Dxf => "dxf",
            Format::Ipc => "d356",
        };
        if path.extension().is_none() {
            path.set_extension(ext);
            if path.exists() {
                return Err("Choose a different filename / Elige otro nombre de archivo".into());
            }
        }
        // Do not overwrite a .kpcb or unrelated file through an export dialog.
        if !path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
            s.eq_ignore_ascii_case(ext) || (kind == Format::Step && s.eq_ignore_ascii_case("stp"))
        }) {
            return Err(format!("Se esperaba .{ext}"));
        }
        let data=match kind{Format::Bom=>bom(&b),Format::Step=>engine::pcb_step_assembly(&to_bytes(&assembly(&b)?)?).ok_or("STEP: invalid outline, overlapping drill holes or invalid model geometry / Contorno, taladros o modelo inválidos")?.into_bytes(),_=>fabrication::export(&b,kind)?};
        atomic_write(&path, &data)?;
        self.status = format!("{}: {}", ext.to_ascii_uppercase(), path.display());
        Ok(())
    }
}

/// Headless export uses the same in-process writers and refuses existing files.
pub(crate) fn command_line(args: &[PathBuf]) -> Result<(), String> {
    let [kind, input, output] = args else {
        return Err(
            "Usage: --pcb-export gerber|cnc|odb|dxf|ipc|bom|step|front|back input.kpcb output"
                .into(),
        );
    };
    if !input
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kpcb"))
    {
        return Err("Expected a .kpcb".into());
    }
    let w = Workspace::open(input)?;
    let b = w.effective_board()?;
    let (ext, bytes) = match kind.to_str().unwrap_or_default() {
        "gerber" => ("zip", fabrication::export(&b, Format::Gerber)?),
        "cnc" => ("zip", fabrication::export(&b, Format::Cnc)?),
        "odb" => ("tgz", fabrication::export(&b, Format::Odb)?),
        "dxf" => ("dxf", fabrication::export(&b, Format::Dxf)?),
        "ipc" => ("d356", fabrication::export(&b, Format::Ipc)?),
        "front" | "back" => (
            "pdf",
            fabrication::transfer(
                &b,
                if kind.as_os_str() == "front" {
                    "F.Cu"
                } else {
                    "B.Cu"
                },
                false,
                false,
            )?,
        ),
        "bom" => ("csv", bom(&b)),
        "step" => {
            for fp in list(&b, "footprints")
                .iter()
                .filter(|fp| fp["model_3d"].is_null())
            {
                eprintln!("STEP: no model / sin modelo · {}", reference(fp))
            }
            (
                "step",
                engine::pcb_step_assembly(&to_bytes(&assembly(&b)?)?)
                    .ok_or("Invalid STEP assembly")?
                    .into_bytes(),
            )
        }
        _ => return Err("Unknown PCB export format".into()),
    };
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Expected .{ext}"));
    }
    let (report, warn) = w.board_check();
    if warn {
        eprintln!("{report}")
    }
    let mut file = tempfile::NamedTempFile::new_in(
        output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
    .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut file, &bytes).map_err(|e| e.to_string())?;
    file.persist_noclobber(output).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    pub(super) type Choice = (bool, Option<PathBuf>);
    thread_local! {pub(super) static SELECTION: Cell<Option<Choice>> = const { Cell::new(None) };}

    fn fixture() -> Value {
        let model = json!({"name":"example","vertices":[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.],[0.,0.,2.]],"faces":[[0,1,2],[0,3,1],[1,3,2],[2,3,0]],"colors":[[1,2,3],[1,2,3],[1,2,3],[1,2,3]],"offset":[1.,2.,0.5],"rotation":[0.,0.,0.]});
        json!({"units":"mm","outline":[10.,20.,30.,40.],"footprints":[
              {"reference":"X1","value":"Ω","component_type":"sensor","footprint_name":"Tetra","model_3d":model,"side":"B.Cu","angle":90.,"x_mm":14.,"y_mm":29.,"pads":[{"number":1,"x_mm":1.,"y_mm":0.,"drill_mm":1.}]},
              {"reference":"X2","value":"Ω","component_type":"sensor","footprint_name":"Tetra","x_mm":30.,"y_mm":30.,"pads":[]}
        ],"vias":[{"x_mm":20.,"y_mm":25.,"drill_mm":0.3,"layers":["F.Cu","B.Cu"]}]})
    }
    #[test]
    fn pcb_export_bom_group_quote_unicode_formula_crlf() {
        let b = json!({"footprints":[{"reference":"R2","component_type":"R","value":"  =10,\"Ω\"\nX","footprint_name":"Z"},{"reference":"R10","component_type":"R","value":"  =10,\"Ω\"\nX","footprint_name":"Z"},
            {"component_type":"IC","footprint_name":"ZEUS_3pin_Dbody_P2.54","reference":"-1","value":"a"}]});
        assert_eq!(bom(&b), "\u{feff}Quantity,References,Component,Value,Footprint\r\n1,'-1,IC,a,NODALAB_3pin_Dbody_P2.54\r\n2,R10 R2,R,\"'  =10,\"\"Ω\"\"\nX\",Z\r\n".as_bytes());
    }
    #[test]
    fn pcb_export_step_pose_units_drills_and_mesh() {
        let b = fixture();
        let a = assembly(&b).unwrap();
        let holes = a["holes"].as_array().unwrap();
        assert_eq!(a["parts"][0]["position"], json!([4., 31.]));
        assert_eq!(a["parts"][0]["back"], true);
        assert_eq!(a["size"], json!([30., 40.]));
        assert_eq!(holes.len(), 2);
        assert_eq!(holes[0][0], 4.);
        assert_eq!(holes[0][1], 32.); // Back mirror + clockwise rotation.
        let step = engine::pcb_step_assembly(&to_bytes(&a).unwrap()).unwrap();
        assert!(step.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE('X1'"));
        assert!(!step.contains("PRODUCT('X2'"));
        assert!(step.contains("SI_UNIT(.MILLI.,.METRE.)"));
        assert!(step.contains("FACE_BOUND("));
        // Component's tetrahedron apex is 2 mm below its mount, with a 0.5 mm offset.
        assert!(step.contains("CARTESIAN_POINT('',(2.0000000,32.0000000,-3.3000000))"));
        // Independent STEP reader supports hole-free faces. Read the identical
        // placed component on a solid board, and check the recovered apex.
        let mut solid = a;
        solid["holes"] = json!([]);
        let encoded = engine::pcb_step_assembly(&to_bytes(&solid).unwrap()).unwrap();
        let read = nodalab_engine::pcb_step_mesh::parse_step(encoded.as_bytes()).unwrap();
        assert!(read.triangles.iter().flat_map(|t| t.vertices).any(|p| {
            p.iter()
                .zip([2., 32., -3.3])
                .all(|(&u, v)| (u - v).abs() < 1e-6)
        }));
    }
    #[test]
    fn pcb_export_step_buried_filled_and_invalid_spans() {
        let mut b = fixture();
        b["stackup"] = json!([{"name":"F.Cu","material":"Copper","thickness":0.1},{"name":"Dielectric1","material":"FR-4","thickness":0.9},{"name":"In1.Cu","material":"Copper","thickness":0.1},{"name":"Dielectric2","material":"FR-4","thickness":0.8},{"name":"In2.Cu","material":"Copper","thickness":0.1},{"name":"Dielectric3","material":"FR-4","thickness":0.9},{"name":"B.Cu","material":"Copper","thickness":0.1}]);
        b["vias"][0]["layers"] = json!(["In2.Cu", "In1.Cu"]);
        let a = assembly(&b).unwrap();
        let h = &a["holes"][1];
        assert!((h[3].as_f64().unwrap() + 0.45).abs() < 1e-10);
        assert!((h[4].as_f64().unwrap() - 0.45).abs() < 1e-10);
        b["vias"][0]["copper_filled"] = json!(true);
        assert_eq!(assembly(&b).unwrap()["holes"].as_array().unwrap().len(), 1);
        b["vias"][0]["copper_filled"] = json!(false);
        b["vias"][0]["layers"] = json!(["F.Cu", "B.Cu"]);
        assert!(assembly(&b).is_err());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn pcb_export_real_file_menu_save_cancel_refuse_and_preserve_source() {
        let tmp = tempfile::tempdir().unwrap();
        let pcb = tmp.path().join("fixture.kpcb");
        let original = to_bytes(&fixture()).unwrap();
        std::fs::write(&pcb, &original).unwrap();
        let mut app = App::new();
        app.replace_physical(Workspace::open(&pcb).unwrap());
        let mut command = |kind, allow, path: Option<PathBuf>| {
            let idx = app
                .menu_items("file")
                .iter()
                .position(|(_, m)| matches!(m,Msg::Physical(Event::Export(k,_)) if *k==kind))
                .unwrap();
            SELECTION.set(Some((allow, path)));
            let _ = app.update(Msg::Command("file", idx));
            assert!(SELECTION.take().is_none());
        };
        let csv = tmp.path().join("bom.csv");
        let step = tmp.path().join("test.step");
        command(Format::Bom, false, Some(csv.clone()));
        assert_eq!(std::fs::read(csv).unwrap(), bom(&fixture()));
        command(Format::Step, false, Some(step.clone()));
        assert!(!step.exists());
        command(Format::Step, true, None);
        assert!(!step.exists());
        command(Format::Step, true, Some(step.clone()));
        assert!(
            std::fs::read_to_string(&step)
                .unwrap()
                .contains("PRODUCT('X1'")
        );
        command(Format::Step, true, Some(pcb.clone()));
        assert_eq!(std::fs::read(&pcb).unwrap(), original);
        assert!(!app.physical.as_ref().unwrap().dirty());
        let mut bad = fixture();
        bad["outline"] = Value::Null;
        bad["width_mm"] = json!(30.);
        bad["height_mm"] = json!(40.);
        let mut w = Workspace::from_bytes("no-outline.kpcb".into(), to_bytes(&bad).unwrap(), false)
            .unwrap();
        std::fs::write(&step, b"previous").unwrap();
        assert!(
            w.export_with(
                Format::Step,
                |missing| {
                    assert_eq!(missing, &["X2"]);
                    true
                },
                || Some(step.clone())
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&step).unwrap(), b"previous");
    }
    #[test]
    fn pcb_export_byte_parity_with_supplied_qt_reference() {
        let Some(oracle) = std::env::var_os("NODALAB_QT_EXPORT_ORACLE") else {
            return;
        };
        let p = PathBuf::from(
            std::env::var_os("NODALAB_QT_EXPORT_FIXTURE").expect("Missing reference PCB"),
        );
        let oracle = PathBuf::from(oracle);
        let mut w = Workspace::open(&p).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        for (ext, kind) in [("csv", Format::Bom), ("step", Format::Step)] {
            let dest = tmp.path().join(format!("actual.{ext}"));
            w.export_with(kind, |_| true, || Some(dest.clone()))
                .unwrap();
            let expected = std::fs::read(oracle.join(format!("oracle.{ext}"))).unwrap();
            let actual = std::fs::read(dest).unwrap();
            if let Some(d) = std::env::var_os("NODALAB_PCB_EXPORT_EVIDENCE") {
                std::fs::write(PathBuf::from(d).join(format!("rust.{ext}")), &actual).unwrap();
            }
            if ext == "csv" {
                assert_eq!(actual, expected);
                continue;
            }
            // CAD outputs from the two front ends can differ in the final
            // decimal of a normalized direction (different trig/serialization).
            // All entity IDs, types, product/assembly labels, wires, indices
            // and topology must match exactly. Only numeric geometry is fuzzy.
            let a = std::str::from_utf8(&actual).unwrap();
            let e = std::str::from_utf8(&expected).unwrap();
            let mut count = 0;
            let mut max_pos = 0f64;
            let mut max_dir = 0f64;
            assert_eq!(a.lines().count(), e.lines().count());
            for (i, (a, e)) in a.lines().zip(e.lines()).enumerate() {
                if a == e {
                    continue;
                }
                let (ap, ad) = a.split_once("('',(").expect("non-geometry entity differs");
                let (ep, ed) = e.split_once("('',(").expect("non-geometry entity differs");
                assert_eq!(ap, ep);
                let is_direction = ap.ends_with("=DIRECTION");
                assert!(is_direction || ap.ends_with("=CARTESIAN_POINT"));
                let xyz = |v: &str| -> [f64; 3] {
                    v.strip_suffix("));")
                        .unwrap()
                        .split(',')
                        .map(|n| n.parse::<f64>().unwrap())
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap()
                };
                for (a, b) in xyz(ad).into_iter().zip(xyz(ed)) {
                    let delta = (a - b).abs();
                    assert!(
                        delta <= if is_direction { 2e-10 } else { 1.1e-7 },
                        "line {i}: {a} vs {b}"
                    );
                    if is_direction {
                        max_dir = max_dir.max(delta)
                    } else {
                        max_pos = max_pos.max(delta)
                    }
                }
                count += 1;
            }
            eprintln!(
                "STEP: {} lines, {} numeric-only differences; largest delta {max_pos:e} mm, {max_dir:e} direction",
                a.lines().count(),
                count
            );
        }
    }
}
