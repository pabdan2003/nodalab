use super::*;
use std::fs;

const ROOT_DECK: &str = r#"Portable filter reference
V1 VIN gnd DC 10
Xleft VIN left 0 filter gain=2
Xright VIN right 0 filter gain=3
.INCLUDE "vendor parts/outer.inc"
.end
"#;
const OUTER: &str = r#".LIB "corners/filters.lib" nominal
"#;
const FILTERS: &str = r#"
.LIB slow
.INCLUDE "should-not-be-read.inc"
.ENDL slow
.LIB nominal
.INC "../defaults; shared.inc"
.SUBCKT filter a b g PARAMS: gain=2
X1 a local g divide ratio={gain}
Riso local b 10
C1 b g 100n
.ENDS filter
.SUBCKT divide a b g PARAMS: ratio=2
Rtop a b {base * ratio}
Rbot b g {base}
.ENDS divide
.ENDL nominal
"#;

fn no_library_request(reason: &str) -> Option<PathBuf> {
    panic!("unexpected library folder request: {reason}")
}

fn tree(root: &Path) -> PathBuf {
    let vendor = root.join("vendor parts");
    fs::create_dir_all(vendor.join("corners")).unwrap();
    fs::write(root.join("main.cir"), ROOT_DECK).unwrap();
    fs::write(vendor.join("outer.inc"), OUTER).unwrap();
    fs::write(vendor.join("corners/filters.lib"), FILTERS).unwrap();
    fs::write(vendor.join("defaults; shared.inc"), ".param base=2k\n").unwrap();
    root.join("main.cir")
}

fn volts(sheet: &Value, node: &str) -> f64 {
    let report = sim::run(sheet, Analysis::Dc).unwrap();
    let at = sim::sweep::nodes(sheet).unwrap()[node];
    report.rows[0][at.0].volts[at.1]
}

#[test]
fn file_workflow_roundtrips_nested_libraries_offline_and_keeps_other_sheets() {
    let temporary = tempfile::tempdir().unwrap();
    let original = temporary.path().join("portable");
    let source = tree(&original);
    let elsewhere = temporary.path().join("unrelated dir");
    fs::create_dir(&elsewhere).unwrap();
    let exported = elsewhere.join("normalized.cir");
    let mut app = App::new();
    let old = json!({"name":"Old sheet", "components":[], "wires":[line((0.,0.),(20.,0.))]});
    let prior = json!({"name":"Keep me", "components":[
        {"type":"R","name":"R1","x":0.,"y":0.,"value":123.,"node1":"A","node2":"0"}
    ],"wires":[]});
    app.load(json!({"sheets":[old, prior]}), "local fixture".into());
    let unchanged = app.doc.clone();
    assert!(
        app.import_spice_path(&source, no_library_request, |_| false)
            .unwrap()
            .is_none()
    );
    assert_eq!(app.doc, unchanged); // even wire-only content requires confirmation
    assert_eq!(
        app.import_spice_path(&source, no_library_request, |warnings| {
            assert!(warnings.is_empty());
            true
        })
        .unwrap()
        .unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(sheet(&app.doc, 1), &prior);
    assert!(app.paused && app.report.is_none()); // no .op/.control executes on import
    let (left, right) = (volts(app.sheet(), "LEFT"), volts(app.sheet(), "RIGHT"));
    assert!((left - 10. / 3.).abs() < 1e-9);
    assert!((right - 2.5).abs() < 1e-9);
    assert!(app.export_spice_path(&exported).unwrap().is_empty());
    assert!(
        fs::read_to_string(&exported)
            .unwrap()
            .lines()
            .all(|line| !line.starts_with(".lib") && !line.starts_with(".include"))
    );
    fs::remove_dir_all(&original).unwrap();
    let (imported, warnings) = import_deck(Deck::open(&exported).unwrap()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let normalized = json!({"components":imported,"wires":[]});
    assert_eq!(volts(&normalized, "LEFT"), left);
    assert_eq!(volts(&normalized, "RIGHT"), right);
    let _ = app.update(Msg::Undo);
    assert_eq!(app.doc, unchanged);
    println!("nested library: LEFT={left:.12} V, RIGHT={right:.12} V after export/reopen");
    if let Some(output) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let dir = PathBuf::from(output).join("spice-portable");
        tree(&dir);
        fs::copy(exported, dir.join("normalized.cir")).unwrap();
    }
}

#[test]
fn models_match_qt_spacing_defaults_and_instance_geometry() {
    let deck = r#"Device fixture
.param base=2n width=1u
V1 VP 0 1
Rfeed VP A 120
D1 A 0 BAT54
.model BAT54 D (IS = base * 2, N = 1.7 RS = 15 CJO={unused_here})
Vd D 0 0.5
Vg G 0 3
M1 D G 0 0 MOS3 W = { width * 2 } L = width
.MODEL MOS3 NMOS (LEVEL=3 KP=0.5m VTO=1 THETA=.25 U0=500 VMAX=1e5)
Vcollector C 0 2
Vbase B 0 0.6
Q1 C B 0 APT
.MODEL APT NPN (IS=2f BF=130 CJE=5p VAF=90)
.end
"#;
    let (parts, warnings) = import(deck, None).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("unsupported D model fields: CJO"),
        "{warnings:?}"
    );
    let by_name = |name_wanted: &str| parts.iter().position(|c| name(c) == name_wanted).unwrap();
    let i_diode = by_name("D1");
    let diode = &parts[i_diode];
    assert_eq!(diode["type"], "D");
    assert_eq!(
        diode["spice_diode_model"],
        json!({"name":"BAT54","n":1.7,"rs":15.})
    );
    assert!((value(diode) - 4e-9).abs() < 1e-22);
    let mos = &parts[by_name("M1")];
    assert_eq!(mos["node1"], "D");
    assert_eq!(mos["node2"], "0");
    assert_eq!(mos["node3"], "G");
    assert_eq!(mos["spice_transistor_model"]["w"], 2e-6);
    assert_eq!(mos["spice_transistor_model"]["theta"], 0.25);
    assert_eq!(mos["spice_transistor_model"]["level"], 3.);
    assert_eq!(value(mos), 0.001);
    let bjt = &parts[by_name("Q1")];
    assert_eq!(bjt["spice_transistor_model"]["br"], 1.);
    assert_eq!(bjt["spice_transistor_model"]["cje"], 5e-12);
    let fixture = json!({"components":parts,"wires":[]});
    let report = sim::run(&fixture, Analysis::Dc).unwrap();
    let a = report.rows[0][i_diode].volts[0];
    let id = (1. - a) / 120.;
    let mos_current = report.rows[0][by_name("Vd")].current.unwrap().abs();
    let bjt_current = report.rows[0][by_name("Vcollector")].current.unwrap().abs();
    println!(
        "device fixture: A={a:.12} V, ID={id:.12} A, MOS ID={mos_current:.12} A, BJT IC={bjt_current:.12} A"
    );
    // The operating point includes the solver's tiny node shunt. Also
    // compare the exact circuit to the measured PyQt6 fixture independently.
    assert!((id - 4e-9 * ((a - 15. * id) / (1.7 * 0.02585)).exp_m1()).abs() < 1e-8);
    assert!((a - 0.6395833696038193).abs() < 1e-6);
    assert!((mos_current - 0.0005000005).abs() < 1e-9);
    assert!((bjt_current - 2.444023400476759e-05).abs() < 1e-9);
    let (exported, warnings) = export(&fixture).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!exported.contains("CJO"));
    let (restored, warnings) = import(&exported, None).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let roundtrip = sim::run(&json!({"components":restored,"wires":[]}), Analysis::Dc).unwrap();
    assert!((roundtrip.rows[0][i_diode].volts[0] - a).abs() < 1e-10);
    assert!((roundtrip.rows[0][by_name("Vd")].current.unwrap().abs() - mos_current).abs() < 1e-10);
    assert!(
        (roundtrip.rows[0][by_name("Vcollector")]
            .current
            .unwrap()
            .abs()
            - bjt_current)
            .abs()
            < 1e-10
    );
    if let Some(output) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let folder = PathBuf::from(output);
        fs::write(folder.join("spice-devices.cir"), deck).unwrap();
        fs::write(folder.join("spice-devices-normalized.cir"), exported).unwrap();
    }
}

#[test]
fn failed_portable_reads_leave_the_active_sheet_intact() {
    let temporary = tempfile::tempdir().unwrap();
    let base = temporary.path().join("project");
    let path = tree(&base);
    let outside = temporary.path().join("outside.inc");
    fs::write(&outside, "Rleak a 0 99k\n").unwrap();
    let mut app = App::new();
    let old = app.doc.clone();
    let reject = |app: &mut App, fixture: &str, error: &str| {
        fs::write(&path, fixture).unwrap();
        let result = app.import_spice_path(
            &path,
            |reason| {
                assert_eq!(error, "outside the selected");
                assert!(reason.contains(error));
                None
            },
            |_| panic!("invalid deck was offered for replacement"),
        );
        if error == "outside the selected" {
            assert!(result.unwrap().is_none());
        } else {
            assert!(result.unwrap_err().contains(error), "expected {error}");
        }
        assert_eq!(app.doc, old);
    };
    reject(
        &mut app,
        ".INCLUDE ../outside.inc\n",
        "outside the selected",
    );
    reject(
        &mut app,
        &format!(".INCLUDE \"{}\"\n", outside.display()),
        "relative SPICE",
    );
    reject(&mut app, ".INCLUDE absent.inc\n", "absent.inc");
    reject(&mut app, ".INCLUDE main.cir\n", "recursive SPICE");
    reject(
        &mut app,
        ".LIB \"vendor parts/corners/filters.lib\" missing\n",
        "missing .LIB section",
    );
    reject(
        &mut app,
        ".IF 0\n.INCLUDE absent.inc\n.ENDIF\n",
        "conditional SPICE",
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, base.join("linked.inc")).unwrap();
        reject(&mut app, ".INCLUDE linked.inc\n", "outside the selected");
    }
    fs::write(
        &path,
        ".CONTROL\n.INCLUDE ../outside.inc\n.ENDC\nV1 a 0 5\nR1 a 0 1k\n",
    )
    .unwrap();
    assert!(
        app.import_spice_path(&path, no_library_request, |_| panic!("empty sheet"))
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert_eq!(volts(app.sheet(), "A"), 5.);
}

#[test]
fn portable_library_accepts_windows_relative_separators() {
    let temporary = tempfile::tempdir().unwrap();
    let source = tree(temporary.path());
    fs::write(
        &source,
        ROOT_DECK.replace("vendor parts/", "vendor parts\\"),
    )
    .unwrap();
    let (parts, warnings) = import_deck(Deck::open(&source).unwrap()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(parts.len(), 9);
}

#[test]
fn export_does_not_merge_distinct_case_equivalent_nets_or_drop_ac_basis() {
    let sheet = json!({"components":[
        {"type":"VAC","name":"V1","x":0.,"y":0.,"value":2.,"node1":"0","node2":"out","phase_deg":35.,"ac_mode":"peak","spice_dc_bias":0.3},
        {"type":"V","name":"V2","x":220.,"y":0.,"value":5.,"node1":"0","node2":"OUT"},
        {"type":"R","name":"R1","x":0.,"y":150.,"value":1000.,"node1":"out","node2":"0"},
        {"type":"R","name":"R2","x":220.,"y":150.,"value":1000.,"node1":"OUT","node2":"0"}
    ],"wires":[]});
    let original = sim::run(&sheet, Analysis::Ac(1e3)).unwrap();
    let (netlist, warnings) = export(&sheet).unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("keep separate nets"), "{warnings:?}");
    let (restored, warnings) = import(&netlist, None).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_ne!(restored[0]["node2"], restored[1]["node2"]);
    assert_eq!(restored[0]["spice_dc_bias"], 0.3);
    assert_eq!(restored[0]["phase_deg"], 35.);
    let restored = sim::run(
        &json!({"components":restored,"wires":[]}),
        Analysis::Ac(1e3),
    )
    .unwrap();
    assert!((restored.rows[0][2].difference - original.rows[0][2].difference).abs() < 1e-12);
    assert!(
        (restored.rows[0][2].phase_deg.unwrap() - original.rows[0][2].phase_deg.unwrap()).abs()
            < 1e-12
    );
}

#[test]
fn partial_import_explains_omissions_before_confirming_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("partial.cir");
    fs::write(
        &path,
        "* partial\nV1 vin 0 2\nR1 vin 0 1k\nB1 sense 0 V=3\n",
    )
    .unwrap();
    let mut app = App::new();
    let check_got_warning = |warnings: &[String]| {
        assert!(warnings.iter().any(|w| w.contains("Unsupported statement")));
        false
    };
    let old = app.doc.clone();
    assert!(
        app.import_spice_path(&path, no_library_request, check_got_warning)
            .unwrap()
            .is_none()
    );
    assert_eq!(app.doc, old);
    app.load(
        json!({"components":[],"wires":[line((0.,0.),(20.,0.))]}),
        "fixture".into(),
    );
    let old = app.doc.clone();
    assert!(
        app.import_spice_path(&path, no_library_request, check_got_warning)
            .unwrap()
            .is_none()
    );
    assert_eq!(app.doc, old);
}

/// The primary file stays in project/. Its relative .LIB selects just the
/// nominal section of the explicitly chosen directory, which itself uses .INC.
fn external_library_tree(parent: &Path) -> (PathBuf, PathBuf) {
    let project = parent.join("project");
    let library = parent.join("shared models");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&library).unwrap();
    fs::write(library.join("sections.lib"),
        ".LIB slow\n.INCLUDE absent.inc\n.ENDL slow\n.LIB nominal\n.INC divider.inc\n.ENDL nominal\n").unwrap();
    fs::write(
        library.join("divider.inc"),
        ".SUBCKT divider a b g\nRtop a b 2k\nRbot b g 1k\n.ENDS divider\n",
    )
    .unwrap();
    let path = project.join("main.cir");
    fs::write(&path, "External library fixture\n.LIB \"../shared models/sections.lib\" nominal\nV1 in 0 DC 9\nX1 in out 0 divider\n.end\n").unwrap();
    (path, library)
}

#[test]
fn external_library_request_is_explicit_atomic_and_scoped_to_one_import() {
    let temp = tempfile::tempdir().unwrap();
    let (deck, library) = external_library_tree(temp.path());
    let mut app = App::new();
    let old = json!({"name":"Active", "components":[], "wires":[line((0.,0.),(20.,0.))]});
    let other = json!({"name":"Other", "components":[], "wires":[]});
    app.load(json!({"sheets":[old, other]}), "existing circuit".into());
    let untouched = app.doc.clone();
    let unchanged = (app.undo.len(), app.redo.len(), app.revision, app.paused);
    let cancel = |reason: &str| {
        assert!(reason.contains("sections.lib"), "{reason}");
        None
    };
    let no_confirm = |_: &[String]| panic!("a failed or cancelled read must not ask to replace");
    assert_eq!(
        app.import_spice_path(&deck, cancel, no_confirm).unwrap(),
        None
    );
    // Untouched sibling, document, undo, simulation, and revision on cancellation.
    assert_eq!(app.doc, untouched);
    assert_eq!(
        (app.undo.len(), app.redo.len(), app.revision, app.paused),
        unchanged
    );
    let wrong = temp.path().join("unrelated");
    fs::create_dir(&wrong).unwrap();
    let err = app
        .import_spice_path(&deck, |_| Some(wrong), no_confirm)
        .unwrap_err();
    assert!(
        err.contains("outside the selected") && err.contains("sections.lib"),
        "{err}"
    );
    let choose = |_: &str| Some(library.clone());
    assert_eq!(
        app.import_spice_path(&deck, choose, |_| false).unwrap(),
        None
    );
    assert_eq!(app.doc, untouched);
    assert_eq!(
        (app.undo.len(), app.redo.len(), app.revision, app.paused),
        unchanged
    );
    assert_eq!(
        app.import_spice_path(&deck, choose, |w| {
            assert!(w.is_empty());
            true
        })
        .unwrap(),
        Some(vec![])
    );
    assert_eq!(sheet(&app.doc, 1), &other);
    assert_eq!(parts(app.sheet()).len(), 3);
    let out = volts(app.sheet(), "OUT");
    assert!((out - 3.).abs() < 1e-9);
    let after = app.doc.clone();
    let revision = app.revision;
    assert_eq!(
        app.import_spice_path(&deck, cancel, no_confirm).unwrap(),
        None
    );
    assert_eq!(app.doc, after);
    assert_eq!(app.revision, revision);
    if let Some(output) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let root = PathBuf::from(output).join("scoped-spice");
        external_library_tree(&root);
        app.export_spice_path(&root.join("normalized.cir")).unwrap();
        println!("Scoped library divider, Q(nominal): OUT={out:.12} V");
    }
}

#[test]
fn import_spice_accepts_separated_dollar_and_slash_comments() {
    let temporary = tempfile::tempdir().unwrap();
    for (file, mark) in [("dollar", "$"), ("slash", "//")] {
        let input = format!(
            "End-of-line comment exercise\nV1 in 0 DC 9 {mark} source\nRtop in out 2k {mark} upper arm\nRbot out 0 1k {mark} lower arm\n.end {mark} end\n"
        );
        let check = temporary.path().join(format!("{file}.cir"));
        fs::write(&check, &input).unwrap();
        let mut app = App::new();
        assert_eq!(
            app.import_spice_path(&check, no_library_request, |_| panic!(
                "complete empty-sheet import"
            ))
            .unwrap(),
            Some(vec![])
        );
        assert_eq!(parts(app.sheet()).len(), 3);
        let out = volts(app.sheet(), "OUT");
        assert!((out - 3.).abs() < 1e-9);
        let path = temporary.path().join(format!("{file}-normalized.cir"));
        assert!(app.export_spice_path(&path).unwrap().is_empty());
        let normalized = fs::read_to_string(&path).unwrap();
        assert!(!normalized.contains("upper arm") && !normalized.contains("lower arm"));
        let (parts, warnings) = import(&normalized, None).unwrap();
        assert!(warnings.is_empty());
        assert!((volts(&json!({"components":parts,"wires":[]}), "OUT") - 3.).abs() < 1e-9);
        println!(
            "Rust File→Import SPICE: {}: 3 components, OUT={out:.12} V",
            check.file_name().unwrap().to_string_lossy()
        );
        if let Some(output) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            let folder = PathBuf::from(output);
            fs::write(folder.join(format!("{file}.cir")), &input).unwrap();
            fs::write(folder.join(format!("{file}-normalized.cir")), normalized).unwrap();
        }
    }
}

#[test]
fn spice_comments_preserve_literal_tokens_expressions_and_library_boundaries() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("main.cir");
    let models = temporary.path().join("model");
    fs::create_dir(&models).unwrap();
    fs::write(
        temporary.path().join("$literal.inc"),
        ".param scale={1k} // shared\n",
    )
    .unwrap();
    fs::write(
        models.join("literal $model.lib"),
        ".LIB nominal $ active\n.SUBCKT divider in out g\nRtop in out // continue\n+ {2 * scale} $ upper\nRbot out g {scale} // lower\n.ENDS divider\n.ENDL nominal // complete\n",
    ).unwrap();
    fs::write(
        &source,
        r#"Safe comments in libraries
.INCLUDE $literal.inc // relative path
.LIB "model//literal $model.lib" nominal $ choose section
.CONTROL $ ignore block
.INCLUDE ../should-not-be-read.inc
.ENDC // leave block
V1 in 0 DC 9 $
X1 in $OUT 0 divider //
.end
"#,
    )
    .unwrap();
    let no_confirmation = |_: &[String]| panic!("complete or invalid import");
    let mut app = App::new();
    assert_eq!(
        app.import_spice_path(&source, no_library_request, no_confirmation)
            .unwrap(),
        Some(vec![])
    );
    assert_eq!(parts(app.sheet()).len(), 3);
    assert!((volts(app.sheet(), "$OUT") - 3.).abs() < 1e-9);

    for expr in [
        "2k$joined",
        "2k//joined",
        "{2 * 1k $ malformed}",
        "{2 * 1k // malformed}",
    ] {
        let input = format!("Bad expression exercise\nV1 in 0 9\nR1 in 0 {expr}\n");
        let (parts, warnings) = import(&input, None).unwrap();
        assert_eq!(parts.len(), 1);
        assert!(
            warnings.iter().any(|warning| warning.contains(expr)),
            "{warnings:?}"
        );
    }

    let old = app.doc.clone();
    for (include, error) in [
        ("//server/share/model.inc", "relative SPICE library path"),
        ("https://example.invalid/model.inc", "model.inc"),
    ] {
        fs::write(
            &source,
            format!("No remote fetch\n.INC {include} // must not be reinterpreted\nV1 in 0 9\n"),
        )
        .unwrap();
        let result = app
            .import_spice_path(&source, no_library_request, no_confirmation)
            .unwrap_err();
        assert!(
            result.contains(error) && !result.contains("invalid .INC directive"),
            "{result}"
        );
        assert_eq!(app.doc, old);
    }
}
