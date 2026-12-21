use super::*;

// Physical pin indexes must stay in Qt's pin-number order, independent of
// how headers are drawn. Inputs sample only solved nets or explicit stimuli.
pub(super) fn bindings(
    s: &Value,
    i: usize,
    ports: &Ports,
    inputs: &mut PinInputs,
    report: Option<&Report>,
) -> Option<Vec<(usize, bool)>> {
    let c = parts(s).get(i)?;
    let geometry = boards::geometry(c)?;
    let mut levels = vec![];
    for (pin, (spec, _)) in geometry.pins.iter().enumerate() {
        let key = if boards::chip(c) == Some(pico::CHIP) {
            pico::pin(name(spec))
        } else {
            match string(spec, "mcu_pin").as_bytes() {
                [b'P', p, n @ b'0'..=b'7'] => Some((*p, n - b'0')),
                _ => None,
            }
        };
        let Some((port, bit)) = key else { continue };
        let Some(&(mask, level)) = ports.get(&port) else {
            continue;
        };
        if mask & (1 << bit) != 0 {
            levels.push((pin, level & (1 << bit) != 0));
            continue;
        }
        // Sample the actual board contact. The analog solver maps isolated/ground
        // and shared contacts and supplies its own rail; never assume nominal Vcc.
        if let Some(r) = report
            && r.nets.get(i)?.get(pin).is_some_and(|&n| n >= -1)
            && let Some(reading) = r.rows.last()?.get(i)
            && let Some(power) = reading.board_power.as_ref()
            && power.state == boards::PowerState::Ready
            && let Some(v) = reading.volts.get(pin).filter(|v| v.is_finite())
        {
            inputs.insert((port, bit), *v >= power.volts * 0.5);
        }
    }
    Some(levels)
}

// A short-lived overlay contains *requested* drive ratios, not independent
// voltage sources. The solver gates them on the physical VCC and RESET/RUN.
pub(super) fn overlay(s: &mut Value, active: Option<(usize, &[(usize, bool)])>) {
    if let Some((i, outputs)) = active
        && let Some(board) = s["components"].get_mut(i)
        && boards::chip(board).is_some()
    {
        board["_nodalab_gpio_outputs"] = json!(
            outputs
                .iter()
                .map(|&(pin, on)| (pin, f64::from(u8::from(on))))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn physical_header_reads_a_logic_input_and_drives_a_resistive_load() {
    let mut board = boards::make(&Value::Null, "RP2040", (0., 0.));
    board["node1"] = json!("DIN");
    board["node2"] = json!("OUT");
    let doc = json!({"components":[board,{"type":"LOGIC_STATE","name":"IN","value":1,"node1":"DIN","x":400,"y":20},
        {"type":"R","name":"R1","node1":"OUT","node2":"0","value":1000,"x":600,"y":80}],"wires":[]});
    let mut inputs = PinInputs::new();
    let dc = sim::run(&doc, Analysis::Dc).unwrap();
    let outputs = bindings(
        &doc,
        0,
        &Ports::from([(b'A', (2, 2))]),
        &mut inputs,
        Some(&dc),
    )
    .unwrap();
    assert!(inputs[&(b'A', 0)]);
    assert_eq!(outputs, [(1, true)]);
    let mut saved = doc.clone();
    overlay(&mut saved, Some((0, &outputs)));
    let r = sim::run(&saved, Analysis::Dc).unwrap();
    assert!((r.rows[0][2].volts[0] - 3.3 / 1.00108).abs() < 0.001);
    assert_eq!(parts(&doc)[0]["type"], "RP2040");
}

#[test]
fn aliased_output_contacts_drive_only_one_source() {
    let mut board = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
    board["node28"] = json!("D13NET"); // D13 and ICSP SCK are both PB5
    board["node35"] = json!("ICSPNET");
    let original = json!({"components":[board,
        {"type":"R","name":"R1","node1":"D13NET","node2":"0","value":1000,"x":600,"y":80},
        {"type":"R","name":"R2","node1":"ICSPNET","node2":"0","value":1000,"x":800,"y":80}],"wires":[]});
    let mut simulated = original.clone();
    let drives = bindings(
        &original,
        0,
        &Ports::from([(b'B', (32, 32))]),
        &mut PinInputs::new(),
        None,
    )
    .unwrap();
    overlay(&mut simulated, Some((0, &drives)));
    assert_eq!(parts(&simulated).len(), parts(&original).len());
    let result = sim::run(&simulated, Analysis::Dc).unwrap();
    for n in [1, 2] {
        assert!((result.rows[0][n].volts[0] - 5. * 500. / 501.15).abs() < 0.001);
    }
    assert_eq!(parts(&original)[0]["type"], "AVR_328P_STANDARD");
}

#[test]
fn supported_idle_boards_preserve_the_schematic_and_report_their_supplies() {
    let a = boards::make(&Value::Null, "RP2040", (0., 0.));
    let b = boards::make(&Value::Null, "AVR_328P_STANDARD", (800., 0.));
    let mut app = App::new();
    app.load(
        json!({"components":[a,b,
        {"type":"V","name":"V1","node1":"0","node2":"VCC","x":1400,"y":200,"value":5},
        {"type":"R","name":"R1","node1":"VCC","node2":"0","x":1600,"y":200,"value":1000},
        {"type":"LOGIC_STATE","name":"START","node1":"U","x":1800,"y":200,"value":0}
    ],"wires":[]}),
        "no-firmware.csin".into(),
    );
    let before = app.doc.clone();
    assert!(app.paused);
    let _ = app.update(Msg::Toggle);
    assert!(!app.paused, "initial solve failed: {}", app.notice);
    let report = app.report.as_ref().unwrap();
    assert!((report.rows[0][3].volts[0] - 5.).abs() < 1e-8);
    for i in [0, 1] {
        assert_eq!(
            report.rows[0][i].board_power.as_ref().unwrap().state,
            boards::PowerState::Ready
        );
    }
    let simulated = app.simulation_doc();
    assert_eq!(
        parts(sheet(&simulated, app.idx))
            .iter()
            .filter(|c| kind(c) == "V")
            .count(),
        1
    );
    assert_eq!(before, app.doc);
}

#[test]
fn external_board_gpio_drives_a_logic_gate_only_while_ready() {
    let mut b = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
    b["external_definition"]["supply_mode"] = json!("external");
    b["node5"] = json!("REG");
    b["node28"] = json!("DIN");
    let mut s = json!({"components":[b,
        {"type":"V","name":"SUPPLY","node1":"0","node2":"REG","value":4.8,"x":500,"y":0},
        {"type":"NOT","name":"U1","node1":"Y","node2":"DIN","x":800,"y":0},
        {"type":"R","name":"PULL","node1":"DIN","node2":"0","value":1000,"x":1100,"y":0}],"wires":[]});
    let outputs = [(27, true)];
    overlay(&mut s, Some((0, &outputs)));
    for (reset, volts, expected, high) in [
        ("", 4.8, boards::PowerState::Ready, true),
        ("0", 4.8, boards::PowerState::Reset, false),
        ("", 0., boards::PowerState::Off, false),
    ] {
        s["components"][0]["node3"] = json!(reset);
        s["components"][1]["value"] = json!(volts);
        let r = sim::run(&s, Analysis::Dc).unwrap();
        assert_eq!(r.rows[0][0].board_power.unwrap().state, expected);
        assert_eq!(r.rows[0][3].volts[0] > 4., high);
        assert_eq!(r.rows[0][2].volts[0] > 2., !high);
    }
}

#[test]
fn selecting_supply_is_undoable_and_does_not_arm_a_project() {
    let b = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
    let mut a = App::new();
    a.load(json!({"components":[b],"wires":[]}), "power.csin".into());
    let initial = a.doc.clone();
    let mut d = Dialog::new(&a, window::Id::unique(), Kind::Serial);
    d.serial.bind(&a, 0);
    a.dialog = Some(d);
    let _ = a.update(event(Action::Supply("external")));
    assert_eq!(
        a.sheet()["components"][0]["external_definition"]["supply_mode"],
        "external"
    );
    assert_eq!(a.undo.len(), 1);
    assert!(a.dialog.as_ref().unwrap().serial.armed.is_none());
    let encoded = serde_json::to_vec(a.doc.as_ref()).unwrap();
    assert_eq!(
        parse(&encoded).unwrap()["components"][0]["external_definition"]["supply_mode"],
        "external"
    );
    let _ = a.update(Msg::Dismiss); // Modal edits go into global schematic history.
    let _ = a.update(Msg::Undo);
    assert_eq!(a.doc, initial);
}

#[test]
#[ignore = "requires optional user-installed simavr executable"]
fn powered_avr_reset_reboots_only_approved_firmware_and_releases_outputs() {
    let mut b = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
    b["external_definition"]["supply_mode"] = json!("external");
    b["node5"] = json!("REG");
    b["node3"] = json!("RST");
    b["node28"] = json!("OUT");
    let mut a = App::new();
    a.load(json!({"components":[b,
        {"type":"V","name":"SUPPLY","value":4.8,"node1":"0","node2":"REG","x":500,"y":0},
        {"type":"LOGIC_STATE","name":"RESET_N","value":0,"node1":"RST","x":800,"y":0},
        {"type":"R","name":"LOAD","value":1000,"node1":"OUT","node2":"0","x":1000,"y":0}],"wires":[]}),"powered.csin".into());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blink.hex");
    std::fs::write(&path, ":06000000259a2d9affcfa6\n:00000001ff").unwrap();
    let mut d = Dialog::new(&a, window::Id::unique(), Kind::Serial);
    d.serial.bind(&a, 0);
    d.serial.path = Some(path.clone());
    a.dialog = Some(d);
    // Keep real event subscriptions alive while stepping the visible controls.
    let mut tasks = vec![a.update(event(Action::Start)), a.update(Msg::Toggle)];
    assert!(!a.paused);
    assert!(a.dialog.as_ref().unwrap().serial.waiting);
    assert!(a.dialog.as_ref().unwrap().serial.session.is_none());
    // An unrelated on-disk edit must never replace the approved program.
    std::fs::write(path, "THIS IS NOT HEX").unwrap();
    let mut last = None;
    for _ in 0..2 {
        tasks.push(a.update(Msg::Activate(2)));
        let until = Instant::now() + Duration::from_secs(4);
        while a.operating_point().unwrap().rows[0][3].volts[0] < 4.7 {
            a.sync_gpio();
            assert!(
                Instant::now() < until,
                "{}",
                a.dialog.as_ref().unwrap().error
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let pid = a
            .dialog
            .as_ref()
            .unwrap()
            .serial
            .session
            .as_ref()
            .unwrap()
            .child
            .id();
        assert_ne!(last, Some(pid));
        last = Some(pid);
        tasks.push(a.update(Msg::Activate(2)));
        assert!(a.dialog.as_ref().unwrap().serial.waiting);
        assert!(a.dialog.as_ref().unwrap().serial.session.is_none());
        assert!(a.header_levels.is_none());
        assert!(a.operating_point().unwrap().rows[0][3].volts[0].abs() < 0.001);
    }
    // A manual Stop while waiting disarms it permanently, even after reset lifts.
    tasks.push(a.update(event(Action::Start)));
    tasks.push(a.update(Msg::Activate(2)));
    assert!(a.dialog.as_ref().unwrap().serial.armed.is_none());
    assert!(a.dialog.as_ref().unwrap().serial.session.is_none());
}
