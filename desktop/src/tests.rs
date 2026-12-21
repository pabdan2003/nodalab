use crate::{document::*, sim::*};
use serde_json::{Value, json};
fn example(name: &str) -> Value {
    parse(&std::fs::read(format!("../examples/{name}.csin")).unwrap()).unwrap()
}
#[test]
fn divider() {
    let j = example("light-divider");
    let r = run(sheet(&j, 0), Analysis::Dc).unwrap();
    let row = &r.rows[0];
    assert!((row[4].difference - 2.498750624687656).abs() < 1e-10);
    assert!((row[1].probe("I1").unwrap() - 0.00025012493753).abs() < 1e-12);
    assert!(row[2].probe("I2").unwrap() < 0.);
}
#[test]
fn dc_examples() {
    for e in [
        "led-dc",
        "led-dimmer",
        "bjt-fixed-bias",
        "multimeter-dc",
        "555-astable",
        "transformer",
        "active-filters",
    ] {
        let d = example(e);
        let result = run(sheet(&d, 0), Analysis::Dc);
        let row = &result.unwrap_or_else(|err| panic!("{e}: {err}")).rows[0];
        assert!(row.iter().all(|r| r.volts.iter().all(|n| n.is_finite())));
        if e == "led-dc" {
            assert!((row[0].difference - 2.0585).abs() < 1e-4);
            assert!((row[0].current.unwrap() - row[1].current.unwrap()).abs() < 1e-8);
        }
        if e == "bjt-fixed-bias" {
            assert!((row[0].difference - 6.8375).abs() < 1e-3);
        }
    }
}
#[test]
fn sensors() {
    for e in ["thermal-ptc", "light-cycle"] {
        let d = example(e);
        let r = run(sheet(&d, 0), Analysis::Transient(2.)).unwrap();
        let peak = r
            .rows
            .iter()
            .map(|r| r[2].sensor.unwrap().0)
            .fold(0., f64::max);
        assert!(peak > 70., "{e}: {peak}");
    }
}
#[test]
fn ac() {
    let d = example("power-factor");
    let r = run(sheet(&d, 0), Analysis::Ac(60.)).unwrap();
    assert!((r.rows[0][2].current.unwrap() - 50.).abs() < 1e-8);
    assert_eq!(r.rows[0][2].probe("I2"), r.rows[0][2].probe("I1"));
}
#[test]
fn crossing() {
    let mut s = json!({"components":[{"type":"GND","x":-80,"y":0},{"type":"GND","x":-80,"y":80},{"type":"R","x":40,"y":-80}],"wires":[line((-80.,0.),(80.,0.)),line((0.,-80.),(0.,80.))]});
    assert_ne!(nets(&s).unwrap().1[2][0], -1);
    s["wires"][1] = line((0., -80.), (0., 0.));
    assert_eq!(nets(&s).unwrap().1[2][0], -1);
}
#[test]
fn logic_examples() {
    for e in ["logic-gates", "mux-clock", "binary-counter"] {
        let mut d = example(e);
        for c in sheet_mut(&mut d, 0)["components"].as_array_mut().unwrap() {
            if kind(c) == "CLK" {
                c["clk_running"] = json!(true);
            }
        }
        let s = sheet(&d, 0);
        let r = run(s, Analysis::Transient(2.)).unwrap_or_else(|err| panic!("{e} {err}"));
        assert!(r.rows[0][0].logic);
        if e == "logic-gates" {
            assert_eq!(r.rows[0][5].volts[0], 1.);
        } else {
            assert_eq!(r.rows[32][0].volts[0], 1.);
        }
        if e == "binary-counter" {
            assert_eq!(r.rows[96][0].volts[2], 1.);
        }
    }
}

pub(crate) fn fixture(file: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        atomic_write(&std::path::PathBuf::from(dir).join(file), bytes).unwrap();
    }
}
#[test]
fn sensor_slider_history_and_roundtrip() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(example("light-divider"), "light.csin".into());
    a.select(Some(crate::Selection::Part(2)));
    a.paused = false;
    a.refresh_simulation();
    let original = a.doc.clone();
    for n in [15., 20., 25., 50.] {
        let _ = a.update(Msg::Slide("value", n));
    }
    let _ = a.update(Msg::Release);
    assert_eq!(a.undo.len(), 1);
    let v = a.reading(4).unwrap().difference;
    assert!(v > 1. && v < 1.5);
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, original);
    assert!(!a.dirty());
    let _ = a.update(Msg::Redo);
    let bytes = serde_json::to_vec(a.doc.as_ref()).unwrap();
    assert_eq!(parse(&bytes).unwrap(), *a.doc);
    fixture("light.csin", &bytes);
}
#[test]
fn preserve_unknown_data() {
    let mut d = example("sheets-net-labels");
    let original = d.clone();
    d["extension"] = json!({"arbitrary":"data","v":1.234567891234567});
    let s = sheet_mut(&mut d, 0);
    s["components"][0]["name"] = json!("renamed");
    let saved = parse(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(saved["extension"], d["extension"]);
    assert_eq!(sheet(&saved, 1), sheet(&original, 1));
    let legacy = example("logic-gates");
    assert_eq!(sheet(&legacy, 0), &legacy);
    assert!(parse(b"{}").is_err());
    assert!(parse(br#"{"sheets":[]}"#).is_err());
}
#[test]
fn six_volts_probes_and_sign() {
    let s = json!({"components":[
 {"type":"V","value":6,"x":0,"y":0,"node1":"0","node2":"input"},
 {"type":"R","value":10,"x":200,"y":0,"node1":"input","node2":"tap"},
 {"type":"R","value":5,"x":400,"y":0,"node1":"tap","node2":"0"}],"wires":[]});
    let report = run(&s, Analysis::Dc).unwrap();
    let row = &report.rows[0];
    assert!((row[1].probe("V2").unwrap() - 2.).abs() < 1e-10);
    assert!((row[2].probe("I1").unwrap() - 0.4).abs() < 1e-10);
    assert!((row[0].probe("I2").unwrap() + 0.4).abs() < 1e-10);
}
#[test]
fn rc_transient_and_ac() {
    let s = json!({"components":[
 {"type":"FGEN","frequency":1,"fgen_waveform":"square","value":1,"x":0,"y":0,"node1":"0","node2":"input"},
 {"type":"R","value":1000,"x":200,"y":0,"node1":"input","node2":"tap"},
 {"type":"C","value":0.000001,"x":400,"y":0,"node1":"tap","node2":"0"}],"wires":[]});
    let t = run(&s, Analysis::Transient(0.004)).unwrap();
    assert!((t.rows[100][2].difference - 0.63212).abs() < 0.002);
    let ac = run(&s, Analysis::Ac(1000. / std::f64::consts::TAU)).unwrap();
    assert!((ac.rows[0][2].difference - 0.5).abs() < 1e-8);
    assert_eq!(t.csv(&s).lines().count(), 402);
    let fc = 1000. / std::f64::consts::TAU;
    let sweep = run(&s, Analysis::Sweep(fc / 10., fc * 10.)).unwrap();
    assert_eq!(sweep.rows.len(), 201);
    assert!((sweep.mode.frequency(100).unwrap() - fc).abs() < 1e-8);
    let output = &sweep.rows[100][2];
    assert!((output.difference - 0.5).abs() < 1e-8);
    assert!((output.phase_deg.unwrap() + 45.).abs() < 1e-8);
    assert!((output.current.unwrap() - 0.0005).abs() < 1e-10);
    let csv = sweep.csv(&s);
    assert!(csv.starts_with("frequency_Hz") && csv.contains("phase_deg"));
    assert!(
        csv.lines()
            .all(|l| l.split(',').count() == csv.lines().next().unwrap().split(',').count())
    );
    assert!(run(&s, Analysis::Sweep(100., 10.)).is_err());
}
#[test]
fn nominal_analog_models() {
    use crate::{catalog, sensors};
    let pt = catalog::create(&empty(), "PT100", (0., 0.));
    assert!((sensors::ohms(&pt, 100.).unwrap() - 138.5055).abs() < 0.001);
    let z = catalog::create(&empty(), "1N4733A", (0., 0.));
    assert_eq!(kind(&z), "1N4733A");
    let s = json!({"components":[
 {"type":"V","value":5,"x":0,"y":0,"node1":"0","node2":"VCC"},
 {"type":"TMP36","value":25,"x":200,"y":0,"node1":"OUT","node2":"0","node3":"VCC"}],"wires":[]});
    assert!((run(&s, Analysis::Dc).unwrap().rows[0][1].difference - 0.75).abs() < 1e-6);
}
#[test]
fn packaged_thermal_resistors_preserve_celsius_and_reject_invalid_plain_ohms() {
    let divider = |k, v| {
        json!({"components":[
        {"name":"V1","type":"V","value":5.,"x":-180,"y":0,"node1":"0","node2":"VIN"},
        {"name":"R1","type":"R","value":1000.,"x":0,"y":0,"node1":"VIN","node2":"OUT"},
        {"name":"RT1","type":k,"value":v,"x":180,"y":0,"node1":"OUT","node2":"0"}
    ],"wires":[]})
    };
    // Measured in the Qt component dialog, scene builder, and MNA solver.
    for (k, t, ohms, output) in [
        ("PT100", -20., 92.159898432, 0.421915777004415),
        ("PT100", 0., 100., 0.454545454545455),
        ("PT1000", -20., 921.59898432, 2.39800028996718),
        ("PT1000", 0., 1000., 2.5),
        ("NTCLE100E3103JB0", -20., 107094.868199639, 4.95374433510788),
        ("NTCLE100E3103JB0", 0., 33900.4208503291, 4.85673525194889),
        ("NTCLE100E3104JB0", -20., 1215964.70079089, 4.99589141739547),
        ("NTCLE100E3104JB0", 0., 361911.007015473, 4.98622251763285),
    ] {
        let s = divider(k, t);
        let reopened = parse(&serde_json::to_vec(&s).unwrap()).unwrap();
        let row = run(&reopened, Analysis::Dc).unwrap().rows[0].clone();
        let (temp, r) = row[2].sensor.unwrap();
        assert_eq!(temp, t);
        assert!((r / ohms - 1.0).abs() < 1e-12, "{k} {t}: {r}");
        assert!((row[2].difference - output).abs() < 1e-10, "{k} {t}");
        assert_eq!(value(&parts(&reopened)[2]), t);
    }
    for value in [0., -1.] {
        let s = divider("R", value);
        let reopened = parse(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(
            run(&reopened, Analysis::Dc)
                .unwrap_err()
                .contains("valor positivo")
        );
    }
    let mut missing = divider("PT100", 0.);
    missing["components"][2]
        .as_object_mut()
        .unwrap()
        .remove("value");
    assert!(run(&missing, Analysis::Dc).is_err());
}
#[test]
fn example_timer_switches() {
    let j = example("555-astable");
    let r = run(sheet(&j, 0), Analysis::Transient(0.08)).unwrap();
    let output = r.rows.iter().map(|row| row[5].volts[2]).collect::<Vec<_>>();
    assert!(output.iter().any(|x| *x > 1.));
    assert!(output[100..].iter().any(|x| *x < 0.1));
}
#[test]
fn ui_catalog() {
    use crate::{App, Msg};
    let mut a = App::new();
    let entries = a.menu_items("search");
    let mut keys = std::collections::HashSet::new();
    for (_, msg) in entries {
        if let Msg::Tool(crate::Tool::Place(k)) = msg {
            assert!(keys.insert(k));
            let c = a.placement(k, (0., 0.));
            assert!(!name(&c).is_empty());
            assert!(!pins(&c).is_empty());
        }
    }
    println!("{} part definitions", keys.len());
    assert!(keys.len() > 125);
    for &(s, _, _) in crate::EXAMPLES {
        let _ = a.update(Msg::Example(s));
        assert!(a.report.is_none() && a.paused && !a.busy);
        a.paused = false;
        a.refresh_simulation();
        assert!(a.report.is_some(), "{s}: {}", a.notice);
    }
}

#[test]
fn moving_pins_preserves_junctions_and_wire_properties() {
    let mut s = json!({"components":[{"type":"R","x":0,"y":0}],"wires":[line((-120.,0.),(-40.,0.)),line((40.,0.),(100.,0.)),line((40.,0.),(40.,80.))]});
    s["wires"][0]["color"] = json!("custom");
    reposition(&mut s, 0, (0., -60.), 0.);
    assert_eq!(wires(&s).len(), 4);
    assert_eq!(wire(&wires(&s)[0])[1], (-40., -60.));
    assert_eq!(wires(&s)[0]["color"], "custom");
    assert_eq!(wire(&wires(&s)[3]), [(40., 0.), (40., -60.)]);
}

#[test]
fn open_scope_inputs_do_not_load_active_filters() {
    let d = example("active-filters");
    let s = sheet(&d, 0);
    let sweep = run(s, Analysis::Sweep(10., 100000.)).unwrap();
    let scope = parts(s).iter().position(|c| kind(c) == "OSC").unwrap();
    let first = &sweep.rows[0][scope];
    assert_eq!(first.probe("V3"), None);
    assert!(first.has_difference());
    assert!(first.difference > sweep.rows.last().unwrap()[scope].difference);
}

#[test]
fn scope_b_subtracts_phasors_before_measuring() {
    let s = json!({"components":[
      {"type":"VAC","value":1,"ac_mode":"rms","x":0,"y":0,"node1":"0","node2":"P"},
      {"type":"VAC","value":1,"ac_mode":"rms","phase_deg":90,"x":200,"y":0,"node1":"0","node2":"Q"},
      {"type":"OSC","name":"XSC1","x":400,"y":0,"node3":"P","node4":"Q"}],"wires":[]});
    let r = run(&s, Analysis::Ac(60.)).unwrap();
    let scope = &r.rows[0][2];
    assert_eq!(scope.channel(false), None);
    let (v, phase) = scope.channel(true).unwrap();
    assert!((v - 2_f64.sqrt()).abs() < 1e-9);
    assert!((phase.unwrap() + 45.).abs() < 1e-10);
    assert!(r.csv(&s).contains("phase_deg(XSC1:3-4)"));
}

#[test]
fn opening_and_editing_are_idle_until_explicit_run() {
    use crate::{App, Msg, Selection};
    let mut app = App::new();
    assert!(app.home && app.paused && app.report.is_none());
    let _ = app.update(Msg::File("../examples/light-divider.csin".into()));
    assert!(!app.home && app.paused && !app.busy && app.report.is_none());
    let _ = app.update(Msg::Select(Some(Selection::Part(2))));
    let _ = app.update(Msg::Set("value", json!(50.)));
    assert!(app.paused && app.reading(4).is_none());
    let _ = app.update(Msg::Toggle);
    assert!(app.busy && !app.paused);
    let rev = app.revision;
    let reply = run(app.sheet(), Analysis::Dc).unwrap();
    let _ = app.update(Msg::Toggle);
    let _ = app.update(Msg::Result(rev, Ok(std::sync::Arc::new(reply))));
    assert!(app.paused && !app.busy && app.report.is_none());
}

#[test]
fn pcb_setup_does_not_change_schematic_footprints() {
    use crate::{App, Msg};
    let mut app = App::new();
    app.load(example("light-divider"), "light.csin".into());
    let doc = app.doc.clone();
    let _ = app.update(Msg::BuildPcb);
    let fp = crate::ui::fp_names("R").last().unwrap().clone();
    let _ = app.update(Msg::Footprint(1, fp.clone()));
    assert_eq!(
        parts(app.pcb_setup.as_ref().unwrap())[1]["footprint_name"],
        fp
    );
    let _ = app.update(Msg::Generate);
    assert!(
        app.physical.as_ref().is_some_and(|w| !w.mask),
        "{}",
        app.notice
    );
    assert_eq!(app.doc, doc);
    assert!(!app.dirty());
    let _ = app.update(Msg::Home);
    assert!(app.home && app.physical.is_some());
    let _ = app.update(Msg::Resume);
    assert!(!app.home && app.physical.is_some());
}

#[test]
fn property_and_instrument_windows_keep_separate_drafts() {
    use crate::{App, Msg, panels::Event};
    let mut app = App::new();
    app.load(example("active-filters"), "filters.csin".into());
    for id in ["FGEN1", "XSC1"] {
        let index = parts(app.sheet())
            .iter()
            .position(|c| name(c) == id)
            .unwrap();
        let _ = app.update(Msg::Activate(index));
        let _ = app.update(Msg::Activate(index));
    }
    assert_eq!(app.panels.len(), 2);
    let id = app.panels[0].id;
    let i = app.panels[0].i;
    let _ = app.update(Msg::Panel(id, Event::Edit("frequency", "2k".into())));
    assert_ne!(parts(app.sheet())[i]["frequency"], 2000.);
    let _ = app.update(Msg::Panel(id, Event::Apply));
    assert_eq!(parts(app.sheet())[i]["frequency"], 2000.);
    assert!(app.paused && app.report.is_none());
    let capacitor = parts(app.sheet())
        .iter()
        .position(|c| name(c) == "C1")
        .unwrap();
    let _ = app.update(Msg::Activate(capacitor));
    assert_eq!(app.panels.len(), 3);
    let before = app.doc.clone();
    let _ = app.update(Msg::Delete);
    assert_eq!(app.doc, before);
    let id = app.panels[2].id;
    let i = app.panels[2].i;
    let _ = app.update(Msg::Panel(id, Event::Edit("value", "-3".into())));
    let _ = app.update(Msg::Panel(id, Event::Apply));
    assert_eq!(app.panels.len(), 3);
    let _ = app.update(Msg::Panel(id, Event::Edit("value", "22n".into())));
    let _ = app.update(Msg::Panel(id, Event::Apply));
    assert!((value(&parts(app.sheet())[i]) - 22e-9).abs() < 1e-18);
    assert_eq!(app.panels.len(), 2);
    let _ = app.update(Msg::Home);
    assert!(app.panels.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn pinch_keeps_cursor_fixed_in_all_workspaces() {
    use crate::{App, Msg};
    use iced::{Point, Rectangle};
    let mut a = App::new();
    a.load(example("light-divider"), "light.csin".into());
    let bounds = Rectangle {
        x: 5.,
        y: 72.,
        width: 870.,
        height: 550.,
    };
    let cursor = Point::new(614., 204.);
    let local = Point::new(cursor.x - bounds.x, cursor.y - bounds.y);
    for msg in [Msg::Schematic, Msg::Pcb, Msg::NewMask] {
        let _ = a.update(msg);
        let view = |app: &App| app.physical.as_ref().map_or(app.viewport, |w| w.viewport);
        let before = view(&a);
        let fixed = before.map(bounds).world(local);
        let _ = a.update(Msg::Magnify(0.25, cursor, Some(bounds)));
        assert!(view(&a).zoom > before.zoom);
        assert!(distance(fixed, view(&a).map(bounds).world(local)) < 1e-8);
        let _ = a.update(Msg::Magnify(-0.25, cursor, Some(bounds)));
        assert!((view(&a).zoom - before.zoom).abs() < 1e-10);
        let _ = a.update(Msg::Magnify(0.25, Point::ORIGIN, Some(bounds)));
        assert!((view(&a).zoom - before.zoom).abs() < 1e-10);
        let before_pan = view(&a);
        let _ = a.update(Msg::ScrollPad((80., -10.), Some(bounds)));
        let moved = view(&a).map(bounds).pt(fixed);
        assert_eq!(view(&a).zoom, before_pan.zoom);
        assert!((moved.x - local.x - 80.).abs() < 1e-4 && (moved.y - local.y + 10.).abs() < 1e-4);
    }
}

#[test]
fn edit_commands_and_legacy_tabs_undo_cleanly() {
    use crate::{App, Msg, Selection};
    let mut a = App::new();
    a.load(example("logic-gates"), "logic.csin".into());
    let legacy = a.doc.clone();
    let _ = a.update(Msg::AddSheet);
    assert_eq!(list(&a.doc, "sheets").len(), 2);
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, legacy);
    let n = parts(a.sheet()).len();
    for event in [
        Msg::Select(Some(Selection::Part(0))),
        Msg::Copy,
        Msg::Paste,
        Msg::Duplicate,
        Msg::Cut,
    ] {
        let _ = a.update(event);
    }
    assert_eq!(parts(a.sheet()).len(), n + 1);
    let _ = a.update(Msg::Undo);
    assert_eq!(parts(a.sheet()).len(), n + 2);
}

fn index(s: &Value, id: &str) -> usize {
    parts(s).iter().position(|c| name(c) == id).unwrap()
}

#[test]
fn simulate_active_filters_without_open_instruments() {
    use crate::{App, Msg, acquisition::Capture};
    let mut app = App::new();
    app.load(example("active-filters"), "Filtros Activos.csin".into());
    let _acquisition = app.update(Msg::Toggle);
    assert!(app.busy && app.requested.is_none());
    let s = app.sheet();
    let r = run(s, automatic(s)).unwrap();
    assert_eq!(r.mode, Analysis::Transient(0.008));
    for (id, expected) in [("XSC1", 19.96), ("XSC2", 0.012)] {
        let i = index(s, id);
        let capture = Capture::scope(&parts(s)[i], Some(&r), i, s, true);
        assert!(capture.triggered && !capture.incomplete);
        assert!((capture.channels[0].frequency(capture.time_div).unwrap() - 1000.).abs() < 0.1);
        let (lo, hi) = capture.channels[0].range().unwrap();
        assert!(((hi - lo) / expected - 1.).abs() < 0.01, "{id}: {lo}..{hi}");
        assert!(capture.channels[1].points.is_empty());
        assert!(capture.channels[0].divisions().all(|(_, v)| v.abs() < 4.));
    }
    let led = index(s, "LED1");
    assert!(r.rows.last().unwrap()[led].current.unwrap() < 1e-6);
    assert!((0.006..0.008).contains(&r.led_current(led).unwrap()));
    assert!(r.led_current(index(s, "LED2")).unwrap() < 1e-6);
    let _ = app.update(Msg::Result(app.revision, Ok(std::sync::Arc::new(r))));
    let _ = app.update(Msg::Toggle);
    assert!(app.paused && app.report.is_none());
}

#[test]
fn frequency_change_is_local_to_the_selected_generator() {
    use crate::{App, Msg, acquisition::Capture, panels::Event};
    let mut a = App::new();
    a.load(example("active-filters"), "filters.csin".into());
    for id in ["FGEN2", "XSC2"] {
        let _ = a.update(Msg::Activate(index(a.sheet(), id)));
    }
    let gen_id = a.panels[0].id;
    let _ = a.update(Msg::Panel(gen_id, Event::Edit("frequency", "-1".into())));
    let _ = a.update(Msg::Toggle);
    assert!(a.error && !a.busy && !a.dirty());
    let _ = a.update(Msg::Panel(gen_id, Event::Edit("frequency", "100k".into())));
    let _acquisition = a.update(Msg::Toggle);
    assert!(a.busy && a.requested.is_none());
    let s = a.sheet();
    let r = run(s, automatic(s)).unwrap();
    for (id, hz) in [("XSC1", 1000.), ("XSC2", 100000.)] {
        let i = index(s, id);
        assert_eq!(r.scope_frequency(s, i), hz);
        let capture = Capture::scope(&parts(s)[i], Some(&r), i, s, true);
        assert!(!capture.incomplete);
        let (lo, hi) = capture.channels[0].range().unwrap();
        assert!(hi - lo > 14., "{id} {lo}..{hi}");
    }
    for id in ["LED1", "LED2"] {
        assert!(r.led_current(index(s, id)).unwrap() > 0.002);
    }
    let _ = a.update(Msg::Result(a.revision, Ok(std::sync::Arc::new(r))));
    let _ = a.update(Msg::Panel(gen_id, Event::Edit("frequency", "1k".into())));
    let _ = a.update(Msg::Panel(gen_id, Event::Apply));
    assert!(a.busy && a.report.is_none() && a.requested.is_none());
}

#[test]
fn transient_source_and_scope_share_the_solved_signal() {
    use crate::acquisition::Capture;
    for wave in ["square", "triangle", "sin"] {
        let s = json!({"components":[
            {"type":"FGEN","name":"G","node1":"0","node2":"out","x":0,"y":0,"value":2.,"frequency":2000.,
            "fgen_waveform":wave,"phase_deg":90.,"fgen_offset":0.75,"fgen_duty":0.25},
            {"type":"OSC","name":"X","node1":"out","node2":"0","x":200,"y":0}
        ],"wires":[]});
        let r = run(&s, automatic(&s)).unwrap();
        let c = &parts(&s)[0];
        let scope = &parts(&s)[1];
        assert!(Capture::generator(c, None, 0).channels[0].points.is_empty());
        assert!(
            Capture::scope(scope, None, 1, &s, true).channels[0]
                .points
                .is_empty()
        );
        assert_eq!(Capture::scope(scope, None, 1, &s, true).time_div, 0.001);
        let fg = Capture::generator(c, Some(&r), 0);
        // The reference display spans one full cycle, using only solved values.
        assert!((fg.time_div * 10. * 2000. - 1.).abs() < 1e-10);
        for (j, &(_, actual)) in fg.channels[0].points.iter().enumerate() {
            let phase = (j as f64 / 256. + 0.25).fract();
            let shape = match wave {
                "square" if phase < 0.25 => 1.,
                "square" => -1.,
                "triangle" => 1. - 4. * (phase - 0.5).abs(),
                _ => (std::f64::consts::TAU * phase).sin(),
            };
            assert!(
                (actual - (0.75 + 2. * shape)).abs() < 1e-8,
                "{j} {wave}: {actual}"
            );
            assert!((actual - r.rows[j][1].difference).abs() < 1e-8);
        }
        let mut d = scope.clone();
        d["osc_trig_level"] = json!(100.);
        d["osc_trig_mode"] = json!("normal");
        assert!(
            Capture::scope(&d, Some(&r), 1, &s, true).channels[0]
                .points
                .is_empty()
        );
        d["osc_trig_mode"] = json!("auto");
        d["osc_invert_a"] = json!(true);
        d["osc_coupling_a"] = json!("AC");
        let cap = Capture::scope(&d, Some(&r), 1, &s, true);
        let (lo, hi) = cap.channels[0].range().unwrap();
        let expected = if wave == "square" {
            (-3., 1.)
        } else {
            (-2., 2.)
        };
        assert!(
            (lo - expected.0).abs() < 1e-7 && (hi - expected.1).abs() < 1e-7,
            "{wave}: {lo}..{hi}"
        );
    }
}

#[test]
fn high_frequency_exchanges_led_conduction() {
    let mut d = example("active-filters");
    for c in d["sheets"][0]["components"].as_array_mut().unwrap() {
        if kind(c) == "FGEN" {
            c["frequency"] = json!(100000.);
        }
    }
    let s = sheet(&d, 0);
    let r = run(s, automatic(s)).unwrap();
    assert!(r.led_current(index(s, "LED1")).unwrap() < 1e-6);
    assert!(r.led_current(index(s, "LED2")).unwrap() > 0.004);
}

#[test]
fn shared_input_sallen_key_cutoffs_and_scope_scaling() {
    use crate::acquisition::Capture;
    use std::f64::consts::{SQRT_2, TAU};
    // Connect C3 to the same source as R2. Leave the unused generator at
    // 1 kHz and measure both filter outputs on one scope.
    let mut d = example("active-filters");
    let s = sheet_mut(&mut d, 0);
    let g = index(s, "FGEN1");
    let x = index(s, "XSC1");
    let wires = s["wires"].as_array_mut().unwrap();
    wires.retain(|w| !wire(w).contains(&(-380., 480.)));
    wires.extend([
        line((-420., -80.), (-420., 580.)),
        line((-420., 580.), (-380., 580.)),
        line((140., -60.), (180., -60.)),
        line((180., -60.), (180., 400.)),
        line((180., 400.), (100., 400.)),
        line((100., 400.), (100., 540.)),
        line((140., -20.), (140., 0.)),
        line((140., 0.), (60., 0.)),
    ]);
    let lp = 1. / (TAU * 5600. * 1e-9);
    let hp = 1. / (TAU * 3900. * 1e-9);
    let offset = (SQRT_2 - 1.).sqrt();
    for f in [10_000., lp * offset, lp, hp, hp / offset] {
        s["components"][g]["frequency"] = json!(f);
        let mode = automatic(s);
        assert_eq!(mode, Analysis::Transient(8. / f));
        let ac = run(s, Analysis::Ac(f)).unwrap();
        let t = run(s, mode).unwrap();
        let c = &parts(s)[x];
        let scope = Capture::scope(c, Some(&t), x, s, true);
        assert_eq!(scope.channels[0].scale, scope.channels[1].scale);
        // Equal R and C and unity feedback give Q=1/2 in each stage.
        let expected = [1. / (1. + (f / lp).powi(2)), 1. / (1. + (hp / f).powi(2))];
        for (ch, ideal) in expected.into_iter().enumerate() {
            let gain = ac.rows[0][x].channel(ch == 1).unwrap().0 / ac.rows[0][g].difference;
            let (lo, hi) = scope.channels[ch].range().unwrap();
            assert!((gain - ideal).abs() < 2e-5, "{f} Hz: {gain} vs {ideal}");
            assert!(
                ((hi - lo) / 20. - gain).abs() < 0.0003,
                "{f} Hz: {lo}..{hi} V, gain {gain}"
            );
        }
        let mut manual = c.clone();
        manual["osc_v_div_a"] = json!(5.);
        manual["osc_v_div_b"] = json!(0.2);
        let fixed = Capture::scope(&manual, Some(&t), x, s, false);
        assert_eq!(fixed.channels.map(|ch| ch.scale), [5., 0.2]);
    }
}

#[test]
fn reactive_probe_current_follows_the_accepted_step() {
    for (element, value) in [("C", 1e-9), ("L", 0.01)] {
        let s = json!({"components":[
            {"type":"FGEN","frequency":10000,"value":1,"x":0,"y":0,"node1":"0","node2":"in"},
            {"type":"R","value":5600,"x":200,"y":0,"node1":"in","node2":"tap"},
            {"type":element,"value":value,"x":400,"y":0,"node1":"tap","node2":"0"}],"wires":[]});
        let r = run(&s, automatic(&s)).unwrap();
        for row in &r.rows[1..] {
            let residual = row[1].current.unwrap() - row[2].current.unwrap();
            assert!(residual.abs() < 1.1e-9, "{element}: {residual}");
        }
    }
}

#[test]
fn probes_survive_inspection_and_are_undoable_outside_properties() {
    use crate::{App, Msg, panels::Event};
    let mut a = App::new();
    a.load(example("light-divider"), "light.csin".into());
    let i = index(a.sheet(), "R2");
    let old = a.doc.clone();
    let _ = a.update(Msg::Context(i, 20., 40.));
    assert_eq!(a.selected(), Some(i));
    assert!(
        a.menu_items("context")
            .iter()
            .any(|(_, m)| matches!(m, Msg::Menu("probes", ..)))
    );
    let _ = a.update(Msg::Activate(i));
    let id = a.panels[0].id;
    let _ = a.update(Msg::Panel(id, Event::Edit("name", "draft".to_owned())));
    let _ = a.update(Msg::Probe("I2".into()));
    let _ = a.update(Msg::Dismiss);
    assert_eq!(old, a.doc);
    let report = std::sync::Arc::new(run(a.sheet(), Analysis::Dc).unwrap());
    a.accept(Ok(report.clone()));
    let (_, toggle) = a
        .menu_items("probes")
        .into_iter()
        .find(|(_, msg)| matches!(msg,Msg::Probe(k) if k=="I2"))
        .unwrap();
    let _ = a.update(toggle);
    assert!(!list(&parts(a.sheet())[i], "probes").contains(&json!("I2")));
    assert!(std::sync::Arc::ptr_eq(&report, a.report.as_ref().unwrap()));
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, old);
}
#[test]
fn meter_uses_time_average_and_ac_rms_of_linear_segments() {
    let mut c = json!({"type":"MULTIMETER"});
    let report = Report {
        start: 0.,
        mode: Analysis::Transient(1.),
        nets: vec![],
        rows: [1., 5., 1.]
            .into_iter()
            .map(|difference| {
                vec![Reading {
                    difference,
                    current: Some(difference / 2.),
                    ..Reading::default()
                }]
                .into()
            })
            .collect(),
    };
    assert_eq!(report.meter_value(&c, 0, 2), Some(3.));
    c["meter_coupling"] = json!("AC");
    assert!((report.meter_value(&c, 0, 0).unwrap() - 2. / 3f64.sqrt()).abs() < 1e-10);
    c["meter_quantity"] = json!("A");
    assert!((report.meter_value(&c, 0, 1).unwrap() - 1. / 3f64.sqrt()).abs() < 1e-10);
    let trace = crate::acquisition::Trace {
        points: vec![(0., 1.), (0.5, 5.), (1., 1.)],
        ..Default::default()
    };
    assert_eq!(trace.at(0.25), Some(3.));
    let (mean, rms) = trace.statistics().unwrap();
    assert_eq!(mean, 3.);
    assert!((rms - (31f64 / 3.).sqrt()).abs() < 1e-10);
}
#[test]
fn meter_measures_unpowered_network_and_rejects_sources() {
    let mut s = json!({"components":[
        {"type":"MULTIMETER","meter_quantity":"OHM","x":0,"node1":"A","node2":"B"},
        {"type":"R","value":1000,"x":400,"node1":"A","node2":"B"},
        {"type":"R","value":1000,"x":800,"node1":"A","node2":"B"}],"wires":[]});
    let read = |s: &Value| {
        run(s, automatic(s))
            .unwrap()
            .meter_value(&parts(s)[0], 0, 0)
    };
    assert!((read(&s).unwrap() - 500.).abs() < 1e-4);
    s["components"][0]["node2"] = json!("C");
    assert_eq!(read(&s), None);
    s["components"][0]["node2"] = json!("A");
    assert_eq!(read(&s), Some(0.));
    s["components"][1]["type"] = json!("V");
    assert!(run(&s, Analysis::Dc).is_err());
}

#[test]
fn generator_units_preserve_si_and_localized_input() {
    use crate::{App, Msg, panels::Event};
    let mut a = App::new();
    a.load(example("active-filters"), "filters.csin".into());
    let i = index(a.sheet(), "FGEN1");
    let _ = a.update(Msg::Activate(i));
    let id = a.panels[0].id;
    for (unit, raw, hz) in [
        (1e3, "2,5", 2500.),
        (1e6, "0.003", 3000.),
        (1e6, "5k", 5000.),
    ] {
        let _ = a.update(Msg::Panel(id, Event::FrequencyUnit(unit)));
        let _ = a.update(Msg::Panel(id, Event::Edit("frequency", raw.into())));
        let _ = a.update(Msg::Panel(id, Event::Apply));
        assert_eq!(parts(a.sheet())[i]["frequency"], hz);
        assert!(a.paused);
    }
}
#[test]
fn sensor_properties_use_catalog_limits_and_preserve_stored_probes() {
    use crate::{App, Msg, panels::Event};
    let mut a = App::new();
    a.load(example("light-divider"), "light.csin".into());
    let i = index(a.sheet(), "R2");
    let before = a.doc.clone();
    let _ = a.update(Msg::Activate(i));
    let id = a.panels[0].id;
    for (field, v) in [
        ("cal.r10", "20k"),
        ("cal.dark", "1k"),
        ("drive.target", "250"),
        ("drive.duration", "0.5"),
    ] {
        let _ = a.update(Msg::Panel(id, Event::Edit(field, v.into())));
    }
    let _ = a.update(Msg::Panel(id, Event::Set("drive.mode", json!("ramp"))));
    assert_eq!(a.doc, before); // the dialog still owns the draft
    let _ = a.update(Msg::Panel(id, Event::Apply));
    assert!(a.panels.is_empty());
    let part = &parts(a.sheet())[i];
    assert_eq!(part["sensor_params"]["dark"], 20000.); // Qt clamps up to r10
    assert_eq!(crate::sensors::ohms(part, 10.), Some(20000.));
    assert_eq!(crate::sensors::advance(part, 10., 0., 0.5, 0.01), 250.);
    assert_eq!(part["probes"], parts(sheet(&before, 0))[i]["probes"]);
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, before);
}

#[test]
fn preferences_work_in_each_workspace_without_editing_the_design() {
    use crate::{App, Msg};
    let mut a = App::new();
    for command in [Msg::Home, Msg::Schematic, Msg::Pcb, Msg::NewMask] {
        let _ = a.update(command);
        let initial = a.english;
        let _ = a.update(Msg::Preferences);
        assert!(a.preferences && !a.settings);
        let _ = a.update(Msg::Language);
        assert_ne!(a.english, initial);
        let _ = a.update(Msg::AddSheet);
        let _ = a.update(Msg::Dismiss);
        assert!(!a.preferences);
        assert_eq!(a.doc, a.saved);
    }
}

#[test]
fn live_reactive_history_continues_across_windows_and_edits() {
    let mut s = json!({"components":[
        {"type":"FGEN","frequency":1,"fgen_waveform":"square","value":1,"x":0,"y":0,"node1":"0","node2":"input"},
        {"type":"R","value":1000,"x":200,"y":0,"node1":"input","node2":"tap"},
        {"type":"C","value":0.000001,"x":400,"y":0,"node1":"tap","node2":"0"}],"wires":[]});
    let mode = Analysis::Transient(0.001);
    let mut solver = Analog::new(&s, mode, None).unwrap();
    let first = solver.advance(&s).unwrap();
    let second = solver.advance(&s).unwrap();
    let v1 = first.rows.last().unwrap()[2].difference;
    let v2 = second.rows.last().unwrap()[2].difference;
    assert!((v1 - 0.63212).abs() < 0.002);
    assert!((v2 - 0.86466).abs() < 0.002);
    assert_eq!(first.rows.len(), second.rows.len());
    assert_eq!(second.start, first.time_at(first.rows.len() - 1));
    assert!(second.csv(&s).lines().nth(1).unwrap().starts_with("0.001,"));
    s["components"][0]["value"] = json!(0.);
    let mut solver = Analog::new(&s, mode, Some(&solver)).unwrap();
    let changed = solver.advance(&s).unwrap();
    assert!(changed.start > second.time_at(second.rows.len() - 1));
    assert!((changed.rows[0][2].difference - v2).abs() < 0.003);
    assert!((changed.rows.last().unwrap()[2].difference - v2 / std::f64::consts::E).abs() < 0.003);
}

#[test]
fn live_light_cycle_retains_sensor_state_and_absolute_time() {
    let doc = example("light-cycle");
    let s = sheet(&doc, 0);
    let mode = automatic(s);
    assert!(matches!(mode, Analysis::Transient(_)));
    let mut solver = Analog::new(s, mode, None).unwrap();
    let first = solver.advance(s).unwrap();
    let mut last = first.clone();
    for _ in 0..9 {
        last = solver.advance(s).unwrap();
    }
    assert!((last.time_at(last.rows.len() - 1) - 0.5).abs() < 1e-10);
    assert!(last.rows.last().unwrap()[2].sensor.unwrap().0 > 30.);
    assert!(first.rows.last().unwrap()[2].sensor.unwrap().0 < 11.);
    assert_eq!(first.rows.len(), last.rows.len());
}

#[test]
fn live_clock_retains_counter_between_ticks() {
    let mut doc = example("binary-counter");
    let s = sheet_mut(&mut doc, 0);
    assert_eq!(automatic(s), Analysis::Dc);
    let clk = index(s, "CLK1");
    s["components"][clk]["clk_running"] = json!(true);
    let mut solver =
        crate::logic::Digital::new(parts(s), nets(s).unwrap().1, automatic(s)).unwrap();
    for tick in 1..=31 {
        let r = solver.advance().unwrap();
        let end = r.rows.last().unwrap();
        // CNT1 pins are Q0, CLK, Q1, Q2, Q3 in the project format.
        assert!((r.time_at(r.rows.len() - 1) - tick as f64 * 0.05).abs() < 1e-10);
        assert_eq!(end[0].volts[0], f64::from((10..30).contains(&tick)));
        assert_eq!(end[0].volts[1], f64::from((tick / 10) % 2));
        assert_eq!(end[0].volts[2], f64::from(tick >= 30));
    }
}

#[test]
fn scope_controls_never_start_the_schematic_and_autoscale_uses_measurements() {
    use crate::{App, Msg, panels::Event};
    let mut a = App::new();
    a.load(example("active-filters"), "filters.csin".into());
    let i = index(a.sheet(), "XSC1");
    let _ = a.update(Msg::Activate(i));
    let id = a.panels[0].id;
    for e in [
        Event::Set("osc_trig_mode", json!("single")),
        Event::Arm,
        Event::Clear,
        Event::AutoScale,
    ] {
        let _ = a.update(Msg::Panel(id, e));
        assert!(a.paused && !a.busy && a.live.is_none() && a.report.is_none());
    }
    assert!(
        !a.menu_items("tools")
            .iter()
            .any(|(_, m)| matches!(m, Msg::Toggle))
    );
    let _ = a.update(Msg::Panel(id, Event::Set("osc_trig_mode", json!("auto"))));
    a.reset_acquisition();
    a.accept(run(a.sheet(), automatic(a.sheet())).map(std::sync::Arc::new));
    let _ = a.update(Msg::Panel(id, Event::AutoScale));
    a.sync_instruments().unwrap();
    let scope = &parts(a.sheet())[i];
    assert!((num(scope, "osc_time_div", 0.) - 0.0002).abs() < 1e-12);
    assert_eq!(num(scope, "osc_v_div_a", 0.), 5.);
}

#[test]
fn multi_selection_align_distribute_and_undo() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(
        json!({"components":[
        {"name":"R1","type":"R","x":0,"y":20},
        {"name":"R2","type":"R","x":180,"y":200},
        {"name":"R3","type":"R","x":600,"y":150}
    ],"wires":[]}),
        "test.csin".into(),
    );
    let _ = a.update(Msg::SelectAll);
    let _ = a.update(Msg::Arrange("top"));
    let _ = a.update(Msg::Arrange("x"));
    assert_eq!(pos(&parts(a.sheet())[1]), (300., 20.));
    let _ = a.update(Msg::Undo);
    assert_eq!(pos(&parts(a.sheet())[1]), (180., 20.));
    let _ = a.update(Msg::Undo);
    assert_eq!(pos(&parts(a.sheet())[2]), (600., 150.));
}
#[test]
fn move_and_duplicate_all_preserves_wiring() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(example("light-divider"), "test.csin".into());
    let original = nets(a.sheet()).unwrap();
    let n = parts(a.sheet()).len();
    let m = wires(a.sheet()).len();
    let _ = a.update(Msg::SelectAll);
    let _ = a.update(Msg::Move(0, (300., 300.)));
    assert_eq!(original, nets(a.sheet()).unwrap());
    let _ = a.update(Msg::Copy);
    let _ = a.update(Msg::Paste);
    assert_eq!(
        (parts(a.sheet()).len(), wires(a.sheet()).len()),
        (2 * n, 2 * m)
    );
    let _ = a.update(Msg::Delete);
    assert_eq!(original, nets(a.sheet()).unwrap());
    assert_eq!(wires(a.sheet()).len(), m);
}
#[test]
fn simultaneous_switch_keys_take_precedence_and_undo_together() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(
        json!({"components":[
        {"name":"S1","type":"SPST","switch_key":"R","value":0},
        {"name":"S2","type":"SPDT3","switch_on1_key":"R","switch_on2_key":"SPACE","value":0}
    ],"wires":[]}),
        "test.csin".into(),
    );
    let _ = a.update(Msg::Hotkey("R".into()));
    assert_eq!(value(&parts(a.sheet())[0]), 1.);
    assert_eq!(value(&parts(a.sheet())[1]), -1.);
    let _ = a.update(Msg::Hotkey("SPACE".into()));
    assert_eq!(value(&parts(a.sheet())[1]), 1.);
    let _ = a.update(Msg::Undo);
    let _ = a.update(Msg::Undo);
    assert!(parts(a.sheet()).iter().all(|c| value(c) == 0.));
}
#[test]
fn stopped_generator_preview_never_becomes_measured_data() {
    use crate::acquisition::Capture;
    let mut c = json!({"type":"FGEN","value":2.,"phase_deg":90.,"fgen_offset":1.});
    assert_eq!(Capture::generator_preview(&c).channels[0].points[0].1, 3.);
    c["phase_deg"] = json!(0);
    c["fgen_waveform"] = json!("triangle");
    let preview = Capture::generator_preview(&c);
    assert_eq!(preview.channels[0].points[0].1, -1.);
    assert_eq!(preview.channels[0].points[120].1, 3.);
    c["fgen_waveform"] = json!("square");
    c["fgen_duty"] = json!(0.25);
    let preview = Capture::generator_preview(&c);
    assert_eq!(preview.channels[0].points[59].1, 3.);
    assert_eq!(preview.channels[0].points[60].1, -1.);
    assert!(
        Capture::generator(&c, None, 0).channels[0]
            .points
            .is_empty()
    );
}

#[test]
fn insertion_defaults_match_original() {
    use crate::catalog::{GROUPS, create, models};
    let mut defaults = serde_json::Map::new();
    for k in GROUPS
        .iter()
        .flat_map(|(_, items)| items.iter().map(|c| c.0))
        .chain(models().keys().map(String::as_str))
    {
        if k != "TL082" {
            defaults.insert(k.into(), create(&Value::Null, k, (0., 0.)));
        }
    }
    assert_eq!(defaults["FGEN"]["frequency"], 1000.);
    assert_eq!(defaults["VAC"]["ac_mode"], "rms");
    fixture(
        "defaults.json",
        Value::Object(defaults).to_string().as_bytes(),
    );
}

#[test]
fn partial_group_keeps_bends_and_unselected_taps_connected() {
    let mut s = json!({"components":[
        {"type":"R","name":"R1","x":0,"y":0},
        {"type":"R","name":"R2","x":240,"y":120},
        {"type":"R","name":"R3","x":160,"y":60}],
        "wires":[line((40.,0.),(120.,0.)),line((120.,0.),(120.,120.)),line((120.,120.),(200.,120.))]});
    let net = extract(&s, false).unwrap();
    assert_eq!(net.1[0][1], net.1[2][0]);
    transform_selection(
        &mut s,
        &[(0, (0., 200.)), (1, (240., 320.))],
        0.,
        &[0, 1, 2],
        (0., 200.),
    );
    assert_eq!(wire(&wires(&s)[1]), [(120., 200.), (120., 320.)]);
    assert_eq!(extract(&s, false).unwrap(), net);
}

#[test]
fn bode_active_filters_per_generator() {
    use crate::sim::sweep::Request;
    let doc = example("active-filters");
    let s = sheet(&doc, 0);
    for (generator, part) in [("FGEN1", "U1A"), ("FGEN2", "U2B")] {
        let req = Request {
            ac: true,
            source: index(s, generator),
            out: (index(s, part), 0),
            reference: None,
            start: 1.,
            stop: 1e5,
            count: 400,
            log: true,
            kelvin: None,
            resistor: None,
            load: None,
        };
        let result = req
            .solve(s.clone(), &std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        if generator == "FGEN1" {
            assert!((result.cutoff.unwrap() - 18250.).abs() < 80.);
        } else {
            assert!(result.points[0][1] < -150. && result.points.last().unwrap()[1] > -2.);
        }
        fixture(&format!("{part}.csv"), result.csv().as_bytes());
    }
}

#[test]
fn linked_logic_sheets_and_hierarchy() {
    let mut truth = vec![];
    for mask in 0..8 {
        let [a, b, c] = [4, 2, 1].map(|bit| mask & bit != 0);
        for (file, index) in [("sheets-net-labels", 1), ("subcircuit", 0)] {
            let mut doc = example(file);
            for part in sheet_mut(&mut doc, index)["components"]
                .as_array_mut()
                .unwrap()
            {
                let state = match name(part) {
                    "LS1" => a,
                    "LS2" => b,
                    "LS3" => c,
                    _ => continue,
                };
                part["value"] = json!(u8::from(state));
            }
            let r = crate::project::run(&doc, index, Analysis::Dc).unwrap();
            let row = &r.rows[0];
            if index == 1 {
                assert_eq!(row[2].volts[0] > 0., a && b);
                assert_eq!(
                    crate::project::run(&doc, 0, Analysis::Dc).unwrap().rows[0][0].volts[0] > 0.,
                    a && b
                );
            } else {
                truth.push([1, 2, 3].map(|i| row[i].volts[0] > 0.));
                let y = (!a && (c || !b)) || (a && b && !c);
                let x = (b && c) || (!a && (c || b)) || (a && !b && !c);
                let z = b && (a || c);
                assert_eq!(
                    [1, 2, 3].map(|i| row[i].volts[0] > 0.),
                    [y, x, z],
                    "mask {mask}"
                );
            }
            let csv = r.csv(sheet(&doc, index));
            assert_eq!(
                csv.lines().next().unwrap().split(',').count(),
                csv.lines().nth(1).unwrap().split(',').count()
            );
        }
    }
    fixture("hierarchy.json", &serde_json::to_vec(&truth).unwrap());
}

#[test]
fn cmos_logic_instruments_and_flip_flops() {
    for k in ["DFF", "TFF", "JKFF", "SRFF"] {
        let s = json!({"components":[
            {"name":"A","type":"LOGIC_STATE","value":1,"node1":"A","x":0},
            {"name":"CLK1","type":"CLK","frequency":10,"clk_running":true,"node1":"CLK","x":200},
            {"name":"U1","type":k,"node1":"Q","node2":"A","node3":if k=="DFF"||k=="TFF"{"CLK"}else{"0"},"node6":"QN","x":400},
            {"name":"XSC1","type":"OSC","node1":"Q","node2":"0","node3":"QN","node4":"0","x":600},
            {"name":"XMM1","type":"MULTIMETER","node1":"Q","node2":"0","x":800},
            {"name":"XSC2","type":"OSC","node1":"Q","node2":"0","x":1000}
        ],"wires":[]});
        let r = run(&s, Analysis::Transient(0.2)).unwrap();
        for (i, row) in r.rows.iter().enumerate() {
            let time = r.time_at(i);
            let high = k == "SRFF" || time >= 0.05 && (k != "TFF" || time < 0.15);
            assert_eq!(row[2].volts[0], f64::from(high), "{k} t={time}");
            assert_eq!(row[3].difference, if high { 4.9 } else { 0.1 });
            assert_eq!(
                row[3].channel(true).unwrap().0,
                if high { 0.1 } else { 4.9 }
            );
            assert_eq!(row[4].difference, row[3].difference);
            assert_eq!(row[5].channel(true), None);
        }
    }
}
#[test]
fn mixed_drive_and_sense() {
    let mut s = json!({"components":[
        {"name":"CLK1","type":"CLK","frequency":100,"clk_running":true,"node1":"clk","x":0},
        {"name":"R1","type":"R","value":1000,"node1":"clk","node2":"a","x":200},
        {"name":"C1","type":"C","value":1e-6,"node1":"a","node2":"0","x":400},
        {"name":"NOT1","type":"NOT","node1":"b","node2":"a","x":600},
        {"name":"XSC1","type":"OSC","node1":"a","node2":"0","node3":"b","node4":"0","x":800}
    ],"wires":[]});
    let r = run(&s, Analysis::Transient(0.02)).unwrap();
    for (t, v, out) in [
        (0., 0.1, 4.9),
        (0.006, 4.9 - 4.8 / std::f64::consts::E, 4.9),
        (0.009, 4.9 - 4.8 * (-4f64).exp(), 0.1),
    ] {
        let j = (t / 0.02_f64 * (r.rows.len() - 1) as f64).round() as usize;
        let read = &r.rows[j][4];
        assert!((read.difference - v).abs() < 0.11, "t={t} {:?}", read);
        assert!((read.channel(true).unwrap().0 - out).abs() < 1e-7);
    }
    s["components"][0]["value"] = json!(1);
    let dc = run(&s, Analysis::Dc).unwrap();
    assert!((dc.rows[0][4].channel(true).unwrap().0 - 0.1).abs() < 1e-7);
}
#[test]
fn shipped_schematics_open_stopped_and_run() {
    let mut count = 0;
    for path in std::fs::read_dir("../examples")
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|s| s == "csin"))
    {
        let mut a = crate::App::new();
        a.load(
            parse(&std::fs::read(&path).unwrap()).unwrap(),
            path.to_string_lossy().into_owned(),
        );
        assert!(a.paused && a.report.is_none());
        let r = crate::project::run(&a.doc, 0, crate::project::automatic(&a.doc, 0))
            .unwrap_or_else(|e| panic!("{} {e}", path.display()));
        assert!(!r.rows.is_empty());
        count += 1;
    }
    assert!(count >= 16);
}

#[test]
fn manual_clock_samples_d_and_holds_until_next_rising_edge() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(
        json!({"components":[
        {"type":"LOGIC_STATE","name":"LS1","node1":"D","value":1,"x":0,"y":0},
        {"type":"CLK","name":"CLK1","node1":"CLK","value":0,"x":200,"y":0},
        {"type":"DFF","name":"U1","node2":"D","node3":"CLK","x":400,"y":0}
    ],"wires":[]}),
        "manual".into(),
    );
    let _ = a.update(Msg::Toggle);
    for (i, q) in [(1, 1.), (0, 1.), (1, 1.), (1, 0.)] {
        let _ = a.update(Msg::Activate(i));
        assert_eq!(a.reading(2).unwrap().volts[0], q);
    }
    let _ = a.update(Msg::Toggle);
    assert!(a.manual.is_none());
}

#[test]
fn create_place_and_edit_block_preserving_connections() {
    use crate::{
        App, Msg, Tool,
        dialogs::{Event, Kind},
        project,
    };
    let doc = example("subcircuit");
    let source = sheet(&doc, 1);
    let def = project::definition(source, "Demo", &[]).unwrap();
    assert_eq!(parts(&def).len(), 15);
    assert_eq!(list(&def, "ports").len(), 6);
    assert_eq!(wires(&def), wires(source));
    assert!(project::definition(source, "../bad", &[]).is_err());
    let just_inverter = project::definition(source, "Inverter", &[1]).unwrap();
    assert_eq!(parts(&just_inverter).len(), 1);
    assert_eq!(
        pins(&project::instance(source, &just_inverter, (0., 0.))).len(),
        2
    );

    let mut a = App::new();
    a.load(doc, "test".into());
    let before = a.doc.clone();
    let topology = nets(a.sheet()).unwrap();
    let _ = a.open_dialog(Kind::Symbol(0));
    let _ = a.dialog_event(Event::Edit("ic_label", "Logic".into()));
    let _ = a.dialog_event(Event::Side(0, "top".into()));
    let _ = a.dialog_event(Event::Accept);
    assert_eq!(parts(a.sheet())[0]["ic_label"], "Logic");
    assert_eq!(parts(a.sheet())[0]["ic_pins"][0]["side"], "top");
    assert_eq!(nets(a.sheet()).unwrap(), topology);
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, before);
    let _ = a.open_dialog(Kind::Library);
    let _ = a.dialog_event(Event::Edit("block", "LOGICA".into()));
    let _ = a.dialog_event(Event::Accept);
    assert!(matches!(a.tool, Tool::Place("SUBCKT")));
    assert_eq!(
        pins(&project::instance(a.sheet(), &a.block, (0., 0.))).len(),
        6
    );
}

#[test]
fn wire_bend_merge_drag_undo_preserve_taps_and_history() {
    use crate::{App, Msg, Selection};
    let mut a = App::new();
    let start = (40., 0.);
    let end = (160., 100.);
    let corner = (40., 100.);
    let mut doc = json!({"components":[{"type":"R","x":0,"y":0},{"type":"GND","x":160,"y":100}],"wires":[line(start,end)]});
    doc["wires"][0]["color"] = json!("copper");
    a.load(doc.clone(), "wire".into());
    let net = nets(a.sheet()).unwrap();
    let _ = a.update(Msg::Vertex(0, (95., 50.)));
    assert_eq!(wire(&wires(a.sheet())[0]), [start, corner]);
    assert_eq!(wire(&wires(a.sheet())[1]), [corner, end]);
    assert_eq!(a.selections().len(), 2);
    let _ = a.update(Msg::Vertex(1, corner));
    assert_eq!(wires(a.sheet()).len(), 1);
    assert_eq!(wires(a.sheet())[0]["color"], "copper");
    assert_eq!(nets(a.sheet()).unwrap(), net);
    let _ = a.update(Msg::Undo);
    let _ = a.update(Msg::Undo);
    assert_eq!(*a.sheet(), doc);
    a.select(Some(Selection::Wire(0)));
    let _ = a.update(Msg::MoveWire(0, (0., 60.)));
    assert_eq!(wires(a.sheet()).len(), 3);
    assert_eq!(nets(a.sheet()).unwrap(), net);
    doc["wires"] = json!([
        line(start, corner),
        line(corner, end),
        line(corner, (0., 100.))
    ]);
    a.load(doc.clone(), "branch".into());
    let _ = a.update(Msg::Vertex(1, corner));
    assert_eq!(*a.sheet(), doc);
    doc["wires"] = json!([line(start, end)]);
    doc["components"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"LOGIC_STATE","x":0,"y":100}));
    a.load(doc.clone(), "avoid-short".into());
    let _ = a.update(Msg::Vertex(0, (95., 50.)));
    assert_eq!(*a.sheet(), doc);
}

#[test]
fn key_capture_applies_only_on_ok_and_preserves_space() {
    use crate::{App, Msg, catalog, panels::Event};
    let mut app = App::new();
    let _ = app.update(Msg::New);
    let part = catalog::create(app.sheet(), "SPST", (0., 0.));
    app.edit()["components"] = json!([part]);
    let _ = app.open_panel(0);
    let id = app.panels[0].id;
    let _ = app.update(Msg::Panel(id, Event::CaptureKey("switch_key")));
    let _ = app.update(Msg::Hotkey("SPACE".into()));
    assert_eq!(string(&parts(app.sheet())[0], "switch_key"), "");
    let _ = app.update(Msg::Panel(id, Event::CaptureKey("switch_key")));
    let _ = app.update(Msg::Dismiss);
    assert_eq!(app.panels.len(), 1);
    let _ = app.update(Msg::Panel(id, Event::Apply));
    assert_eq!(string(&parts(app.sheet())[0], "switch_key"), "Space");
}

#[test]
fn converter_named_binary_bus_and_comparator() {
    let mut s = json!({"components":[
        {"name":"V1","type":"V","value":2.75,"node1":"0","node2":"in","x":0},
        {"name":"A","type":"ADC_BRIDGE","dig_analog_node":"in","dig_bits_adc":3,"dig_vref":4.0,"node2":"lo","x":200},
        {"name":"D","type":"DAC_BRIDGE","dig_bits_adc":3,"dig_vref":4.0,"node1":"out","node2":"lo","x":400},
        {"name":"BUF","type":"AND","node1":"D_D2","node2":"A_D2","node3":"A_D2","x":600},
        {"name":"R","type":"R","node1":"out","node2":"0","value":1000,"x":800},
        {"name":"C","type":"COMPARATOR","node1":"Y","node2":"in","node3":"out","x":1000},
        {"name":"X","type":"OSC","node1":"Y","node2":"0","node3":"lo","node4":"0","x":1200}
    ],"wires":[]});
    for (v, dac, cmp, lsb) in [
        (2.75, 2.5, 4.9, 4.9),
        (-0.1, 0., 0.1, 0.1),
        (6., 2.5, 4.9, 4.9),
        (0.4, 0., 4.9, 0.1),
    ] {
        s["components"][0]["value"] = json!(v);
        let report = run(&s, Analysis::Dc).unwrap();
        let row = &report.rows[0];
        assert!((row[4].difference - dac).abs() < 1e-6, "{:?}", row[4]);
        assert!((row[6].difference - cmp).abs() < 1e-6);
        assert!((row[6].channel(true).unwrap().0 - lsb).abs() < 1e-6);
    }
    s["components"][1]["dig_bits_adc"] = json!(25);
    assert!(run(&s, Analysis::Dc).is_err());
}

#[test]
fn meter_changeover_and_wheatstone_networks() {
    let mut s = json!({"components":[
        {"type":"MULTIMETER","meter_quantity":"OHM","node1":"A","node2":"B","x":0},
        {"type":"SPDT3","value":-1,"node1":"A","node2":"X","node3":"Y","x":200},
        {"type":"R","value":1000,"node1":"X","node2":"B","x":400},
        {"type":"R","value":2000,"node1":"Y","node2":"B","x":600}
    ],"wires":[]});
    let ohms = |s: &Value| {
        run(s, automatic(s))
            .unwrap()
            .meter_value(&parts(s)[0], 0, 0)
            .unwrap()
    };
    for (position, expected) in [(-1, 1000.), (1, 2000.), (0, 500_000_750.)] {
        s["components"][1]["value"] = json!(position);
        assert!((ohms(&s) - expected).abs() < 0.01);
    }
    s["components"][1] = json!({"type":"R","node1":"A","node2":"X","x":200,"value":1000});
    let cs = s["components"].as_array_mut().unwrap();
    cs.push(json!({"type":"R","value":2000,"node1":"A","node2":"Y","x":800}));
    cs.push(json!({"type":"R","value":100,"node1":"X","node2":"Y","x":1000}));
    assert!((ohms(&s) - 4000. / 3.).abs() < 1e-5);
}

#[test]
fn clocked_dac_samples_on_rising_edge_and_holds_the_word() {
    let s = json!({"components":[
        {"type":"CLK","name":"CK","node1":"clk","value":0,"clk_running":true,"frequency":100,"x":0},
        {"type":"CLK","name":"DATA","node1":"D_D0","value":1,"clk_running":true,"frequency":75,"x":200},
        {"type":"DAC_BRIDGE","name":"D","node1":"out","node2":"D_D0","dig_clk":"clk","dig_bits_adc":1,"dig_vref":4.,"x":400},
        {"type":"R","name":"R","node1":"out","node2":"0","value":1000,"x":600}
    ],"wires":[]});
    let r = run(&s, Analysis::Transient(0.03)).unwrap();
    for (t, v) in [
        (0.004, 0.),
        (0.006, 2.),
        (0.009, 2.),
        (0.016, 2.),
        (0.026, 0.),
    ] {
        let idx = (t / 0.03_f64 * (r.rows.len() - 1) as f64).round() as usize;
        assert!(
            (r.rows[idx][3].difference - v).abs() < 1e-7,
            "{t} {:?}",
            r.rows[idx][3]
        );
    }
}

#[test]
fn mixed_unconnected_dac_is_not_a_zero_volt_generator() {
    let s = json!({"components":[
        {"type":"DAC_BRIDGE","name":"D","node1":"out","x":0},
        {"type":"R","value":1000,"node1":"out","node2":"0","x":400}
    ],"wires":[]});
    assert!(run(&s, Analysis::Dc).unwrap_err().contains("D0"));
}

#[test]
fn qt_opening_scale_last_sheet_and_reset_are_independent_of_window_size() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.capture = Some("no-recents".into());
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/sheets-net-labels.csin");
    let _ = a.update(Msg::File(path));
    assert_eq!(a.idx, 1);
    assert!(a.paused && a.report.is_none());
    for w in [640., 1040., 1800.] {
        let map = a
            .viewport
            .map(iced::Rectangle::with_size(iced::Size::new(w, 720.)));
        assert_eq!(map.scale, 1.);
        assert_eq!(map.pt((0., 0.)), iced::Point::new(w / 2., 360.));
    }
    let _ = a.update(Msg::FitContents);
    assert!(a.viewport.span.0 > 0.);
    let _ = a.update(Msg::Fit);
    assert_eq!(a.viewport.span, (0., 0.));
    assert!(!a.dirty());
}
#[test]
fn changing_sheet_commits_valid_instrument_drafts_but_keeps_invalid_edits() {
    use crate::{App, Msg, panels, tabs};
    let mut doc = example("active-filters");
    let other = doc["sheets"][0].clone();
    doc["sheets"].as_array_mut().unwrap().push(other.clone());
    let mut a = App::new();
    a.load(doc, "two".into());
    let i = parts(a.sheet())
        .iter()
        .position(|c| name(c) == "FGEN1")
        .unwrap();
    let _ = a.open_panel(i);
    let id = a.panels[0].id;
    for input in ["invalid", "2k"] {
        let _ = a.update(Msg::Panel(
            id,
            panels::Event::Edit("frequency", input.into()),
        ));
        let _ = a.update(Msg::Tab(tabs::Action::Press(1)));
        if input == "invalid" {
            assert_eq!(a.idx, 0);
            assert_eq!(a.panels.len(), 1);
        }
    }
    assert_eq!(a.idx, 1);
    assert_eq!(a.sheet(), &other);
    assert_eq!(a.doc["sheets"][0]["components"][i]["frequency"], 2000.);
}
#[test]
fn settings_and_hardware_close_without_closing_their_owner() {
    use crate::{App, Msg};
    let mut a = App::new();
    a.load(example("active-filters"), "filters".into());
    let _ = a.update(Msg::Preferences);
    let id = a.settings_window.unwrap();
    let _ = a.update(Msg::WindowClose(id));
    assert!(a.settings_window.is_none() && !a.preferences);
    let _ = a.open_requested_panel("XSC1/hardware");
    let (owner, child) = a.hardware_dialog().unwrap();
    assert_ne!(owner, child);
    let _ = a.update(Msg::AddSheet);
    assert_eq!(a.sheet_count(), 1);
    let _ = a.update(Msg::WindowClose(child));
    assert!(a.hardware_dialog().is_none());
    assert_eq!(a.panels[0].id, owner);
    assert!(!a.dirty());
}
#[test]
fn rtl_route_opens_the_panel_on_the_first_click() {
    use crate::{App, Msg, dialogs::Kind};
    let mut a = App::new();
    let _ = a.update(Msg::Show(Kind::Rtl));
    assert!(a.rtl_route && !a.home && a.paused && !a.busy && a.live.is_none());
    assert!(a.dialog.as_ref().unwrap().is_rtl());
    let _ = a.update(Msg::Dismiss);
    assert!(a.dialog.is_none());
}

#[test]
fn multimeter_display_ranges_for_qt() {
    let mut cases = vec![];
    for unit in ["V", "A", "Ω"] {
        for value in [-2.35e6_f64, -1e3, -1e-9, 0., 1e-6, 1.2e-3, 1., 2500., 1e6] {
            let reading = crate::panels::meter_text(value, unit);
            assert!(reading.ends_with(unit));
            cases.push(json!([value, unit, reading]));
        }
    }
    fixture("meter-text.json", json!(cases).to_string().as_bytes());
}

#[test]
fn phasor_result_action_requires_a_linear_single_frequency_sheet() {
    let mut s = json!({"components":[{"type":"VAC","frequency":60,"value":2},{"type":"R","value":500}],"wires":[]});
    assert!(crate::dialogs::power::supports_triangle(&s));
    s["components"][1]["type"] = json!("LED");
    assert!(!crate::dialogs::power::supports_triangle(&s));
    s["components"][1] = json!({"type":"FGEN","value":3,"frequency":100});
    assert!(!crate::dialogs::power::supports_triangle(&s));
}

#[test]
fn files_open_the_destination_tab_and_leave_other_designs_and_sources_intact() {
    use crate::{
        App, Msg,
        physical::{Event, Mode},
        workspaces::Kind,
    };
    use std::fs;

    let scratch = tempfile::tempdir().unwrap();
    let files = [
        ("../examples/sheets-net-labels.csin", "two-sheets.csin"),
        (
            "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
            "routed.KPCB",
        ),
        ("../examples/asic/mask-inverter/INV.gds", "inverter.GDS"),
    ]
    .map(|(original, name)| {
        let path = scratch.path().join(name);
        let bytes = fs::read(original).unwrap();
        fs::write(&path, &bytes).unwrap();
        (path, bytes)
    });
    let mut a = App::new();
    a.capture = Some("no-recents".into());
    a.workspaces.confirm_in_tests = Some(false);
    let _ = a.update(Msg::File(files[0].0.clone()));
    let sheet = a.idx;
    assert_eq!(sheet, 1);
    let _ = a.update(Msg::AddSheet);
    let (sheets, edited_sheet) = (a.doc.clone(), a.idx);
    assert!(a.dirty() && edited_sheet != sheet);

    let _ = a.update(Msg::File(files[1].0.clone()));
    for event in [
        Event::Mode(Mode::Track),
        Event::Click((41.27, 10.)),
        Event::Click((41., 27.)),
    ] {
        let _ = a.update(Msg::Physical(event));
    }
    assert!(a.physical.as_ref().unwrap().dirty());
    let _ = a.update(Msg::File(files[2].0.clone()));
    assert_eq!(a.active_workspace(), Some(Kind::Silicon));
    assert_eq!(a.physical.as_ref().unwrap().title, "inverter.GDS");
    assert!(!a.physical.as_ref().unwrap().dirty());
    let _ = a.update(Msg::Physical(Event::Pan((137., 24.))));
    let center = a.physical.as_ref().unwrap().viewport.center;
    // The target PCB has an unsaved track. Cancel its replacement from
    // the other tab; neither the current layout nor the parked PCB changes.
    let _ = a.update(Msg::File(files[1].0.clone()));
    assert_eq!(a.active_workspace(), Some(Kind::Silicon));
    assert_eq!(a.physical.as_ref().unwrap().viewport.center, center);

    let _ = a.update(Msg::Home);
    assert_eq!(a.active_workspace(), None);
    assert_eq!(
        a.workspace_tabs(),
        &[Kind::Schematic, Kind::Pcb, Kind::Silicon]
    );
    let _ = a.update(Msg::Resume);
    assert_eq!(a.active_workspace(), Some(Kind::Silicon));
    assert_eq!(a.physical.as_ref().unwrap().viewport.center, center);
    let _ = a.update(Msg::Pcb);
    assert_eq!(a.physical.as_ref().unwrap().title, "routed.KPCB");
    assert!(a.physical.as_ref().unwrap().dirty());
    let _ = a.update(Msg::Undo);
    assert!(!a.physical.as_ref().unwrap().dirty(), "undo must reach PCB");
    let _ = a.update(Msg::Redo);
    assert!(a.physical.as_ref().unwrap().dirty(), "redo must reach PCB");
    let _ = a.update(Msg::Schematic);
    assert_eq!((a.doc.as_ref(), a.idx), (sheets.as_ref(), edited_sheet));
    let _ = a.update(Msg::Undo);
    assert_eq!(a.idx, sheet, "schematic has its own undo history");
    assert_eq!(a.workspace_tabs().len(), 3);
    for (path, bytes) in files {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn native_workspaces_menu_roundtrips_between_real_open_tabs() {
    use crate::{App, Msg, workspaces::Kind};
    let mut a = App::new();
    a.english = true;
    for (label, kind) in [
        ("Schematic", Some(Kind::Schematic)),
        ("PCB", Some(Kind::Pcb)),
        ("Microelectronics", Some(Kind::Silicon)),
        ("Home", None),
        ("Resume project", Some(Kind::Silicon)),
        ("PCB", Some(Kind::Pcb)),
        ("Schematic", Some(Kind::Schematic)),
    ] {
        let index = a
            .menu_items("workspaces")
            .iter()
            .position(|(l, _)| l == label)
            .unwrap();
        let _ = a.update(Msg::Command("workspaces", index));
        assert_eq!(a.active_workspace(), kind, "{label}");
    }
    assert_eq!(
        a.workspace_tabs(),
        &[Kind::Schematic, Kind::Pcb, Kind::Silicon]
    );
}
