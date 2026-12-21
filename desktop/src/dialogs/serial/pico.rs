//! Optional MicroPython compatibility runner. Only an explicit Run action starts
//! the selected firmware. Keep Python off the UI thread and out of the solver.
use super::*;

pub(super) const CHIP: &str = "RP2040";
pub(super) const USB: &str = "MicroPython · print / input";
pub(super) fn pin(key: &str) -> Option<(u8, u8)> {
    let n = key
        .strip_prefix("GPIO")
        .or_else(|| key.strip_prefix("GP"))?
        .parse::<u8>()
        .ok()?;
    (n < 30).then_some((b'A' + n / 8, n % 8))
}
pub(super) fn start(
    data: &str,
    folder: &Path,
    python: &Path,
) -> Result<(Session, mpsc::UnboundedReceiver<()>), String> {
    preferences::verify_pico_provider(folder)?;
    let child = Command::new(python)
        .args(["-I", "-B", "-u", "-c", include_str!("rp2040.py")])
        .arg(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let buffers = Arc::new(Mutex::new(Buffers::default()));
    let mut session = Session {
        child,
        buffers: buffers.clone(),
    };
    let mut input = session.child.stdin.take().unwrap();
    let mut reader = BufReader::new(session.child.stdout.take().unwrap());
    let (out, events) = mpsc::unbounded();
    let source = json!(data);
    std::thread::Builder::new()
        .name("nodalab-rp2040".into())
        .spawn(move || {
            let result = (|| -> io::Result<()> {
                writeln!(input, "{source}")?;
                let mut line = String::new();
                while !out.is_closed() {
                    let request = {
                        let mut b = buffers.lock().unwrap();
                        let inputs = b
                            .inputs
                            .iter()
                            .map(|(&(p, bit), &on)| (((p - b'A') * 8 + bit).to_string(), on))
                            .collect::<BTreeMap<_, _>>();
                        let rx = std::mem::take(&mut b.lines);
                        json!({"inputs":inputs,"rx":rx})
                    };
                    writeln!(input, "{request}")?;
                    input.flush()?;
                    line.clear();
                    reader.by_ref().take(65536).read_line(&mut line)?;
                    if !line.ends_with('\n') {
                        return Err(io::Error::other("RP2040 desconectado"));
                    }
                    let state: Value = serde_json::from_str(&line).map_err(io::Error::other)?;
                    let mut pins = Ports::new();
                    if let Some(modes) = state["modes"].as_object() {
                        for (gpio, mode) in modes {
                            let Some((port, bit)) = pin(&format!("GP{gpio}")) else {
                                continue;
                            };
                            let p = pins.entry(port).or_default();
                            if mode == "OUTPUT" {
                                p.0 |= 1 << bit;
                            }
                            if state["gpio"][gpio] == 1 {
                                p.1 |= 1 << bit;
                            }
                        }
                    }
                    let log: VecDeque<u8> =
                        serde_json::from_value(state["tx"].clone()).unwrap_or_default();
                    let mut b = buffers.lock().unwrap();
                    if b.ports != pins || b.tx[0] != log {
                        b.ports = pins;
                        b.tx[0] = log;
                        let _ = out.unbounded_send(());
                    }
                    drop(b);
                    if !string(&state, "error").is_empty() {
                        return Err(io::Error::other(string(&state, "error").to_owned()));
                    }
                    if state["done"] == true {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Ok(())
            })();
            let mut b = buffers.lock().unwrap();
            b.finished = true;
            b.status = result.err().map(|e| e.to_string()).unwrap_or_default();
            let _ = out.unbounded_send(());
        })
        .map_err(|e| e.to_string())?;
    Ok((session, events))
}

#[test]
fn pico_bindings_preserve_input_and_output_direction() {
    let doc = json!({"components":[{"name":"GP19","type":"LOGIC_STATE","value":0},{"name":"INPUT","node1":"GPIO18","type":"LOGIC_STATE","value":1}]});
    let (outputs, inputs) = gpio_bindings(&doc, &Ports::from([(b'C', (8, 8))]), CHIP);
    assert_eq!(outputs, vec![(0, true)]);
    assert_eq!(inputs, PinInputs::from([((b'C', 2), true)]));
    assert!(pin("GP30").is_none());
}

#[cfg(test)]
fn test_library() -> PathBuf {
    std::env::var_os("NODALAB_TEST_RP2040_LIBRARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| preferences::folder().unwrap().join("libraries"))
}

#[test]
#[ignore = "requires Python and an installed RP2040 backend"]
fn micropython_echo_with_gpio() {
    let folder = test_library();
    let (s,_updates)=start("from machine import Pin\np=Pin(19, Pin.OUT)\np.on()\nk=Pin(18, Pin.IN)\nprint('ready')\nx=input()\nprint(x,k.value())\np.off()\ninput()",&folder,&preferences::python().unwrap()).unwrap();
    let wait = |msg: &str| {
        for _ in 0..300 {
            {
                let mut b = s.buffers.lock().unwrap();
                assert!(!b.finished, "{}", b.status);
                if String::from_utf8_lossy(b.tx[0].make_contiguous()).contains(msg) {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("missing {msg}");
    };
    wait("ready");
    {
        let mut b = s.buffers.lock().unwrap();
        assert_eq!(b.ports[&b'C'].1 & 8, 8);
        b.inputs.insert((b'C', 2), true);
        b.lines.push(b"echo\n".to_vec());
    }
    wait("echo 1");
    assert_eq!(s.buffers.lock().unwrap().ports[&b'C'].1 & 8, 0);

    let app = App::new();
    let mut dialog = Dialog::new(&app, window::Id::unique(), Kind::Serial);
    dialog.fields.insert("chip", CHIP.into());
    dialog.serial.session = Some(s);
    assert!(dialog.serial.running());
    let _ = dialog.serial_event(Action::Start).unwrap(); // Stop button
    assert!(!dialog.serial.running());
    assert!(dialog.serial.snapshot().0.contains("echo 1"));

    let (short, _short_events) = start(
        "print('completed')",
        &folder,
        &preferences::python().unwrap(),
    )
    .unwrap();
    let timeout = Instant::now() + Duration::from_secs(3);
    while !short.buffers.lock().unwrap().finished {
        assert!(Instant::now() < timeout, "one-line firmware did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    dialog.serial.session = Some(short);
    assert!(!dialog.serial.running());
    assert!(dialog.serial.snapshot().0.contains("completed"));
    // A single click starts a new run (in this test it fails early for lack of
    // a selected file). It must not require first discarding the finished tab.
    assert_eq!(
        dialog.serial_event(Action::Start).err().as_deref(),
        Some("Selecciona un firmware")
    );
    assert!(dialog.serial.snapshot().0.contains("completed"));
}

#[test]
#[ignore = "requires Python and an installed RP2040 backend"]
fn micropython_schematic_header_roundtrip() {
    let mut board = boards::make(&Value::Null, "RP2040", (0., 0.));
    board["node1"] = json!("DIN"); // physical GP0
    board["node2"] = json!("OUT"); // physical GP1
    let mut app = App::new();
    app.load(json!({"components":[board,
        {"type":"LOGIC_STATE","name":"IN","node1":"DIN","value":0,"x":400,"y":0},
        {"type":"R","name":"LOAD","node1":"OUT","node2":"0","value":1000,"x":800,"y":0}],"wires":[]}),
        "pico-probe.csin".into());
    let program = "from machine import Pin\nfrom time import sleep_ms\ni = Pin(0, Pin.IN)\no = Pin(1, Pin.OUT)\nwhile True:\n o.value(i.value())\n sleep_ms(2)";
    let (session, _events) =
        start(program, &test_library(), &preferences::python().unwrap()).unwrap();
    let mut dialog = Dialog::new(&app, window::Id::unique(), Kind::Serial);
    dialog.fields.insert("chip", CHIP.into());
    dialog.serial.bind(&app, 0);
    dialog.serial.session = Some(session);
    app.dialog = Some(dialog);
    // Start through exactly the same event as the visible schematic button.
    let _ = app.update(Msg::Toggle);
    assert!(!app.paused, "initial solve failed: {}", app.notice);
    for high in [true, false, true] {
        let _ = app.update(Msg::Activate(1));
        assert_eq!(value(&parts(app.sheet())[1]), f64::from(u8::from(high)));
        let original = app.doc.clone();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            app.sync_gpio();
            if app
                .header_levels
                .as_ref()
                .is_some_and(|(i, pins)| *i == 0 && pins.contains(&(1, high)))
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "firmware did not mirror GP0 to GP1; {:?}",
                app.header_levels
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let report = app.operating_point().unwrap();
        assert!((report.rows[0][2].volts[0] - if high { 3.3 / 1.00108 } else { 0. }).abs() < 0.001);
        assert_eq!(app.doc, original, "GPIO must not edit the project");
    }
    let _ = app.update(Msg::Toggle);
    assert!(app.paused && app.header_levels.is_none());
    let paused_doc = app.simulation_doc();
    assert!(
        parts(sheet(&paused_doc, 0))
            .iter()
            .all(|p| !name(p).starts_with("__GPIO"))
    );
}

#[test]
#[ignore = "requires Python and the optional RP2040 backend"]
fn powered_pico_run_pin_restarts_authorized_script_without_reopening_files() {
    let mut b = boards::make(&Value::Null, "RP2040", (0., 0.));
    b["external_definition"]["supply_mode"] = json!("external");
    b["node39"] = json!("BAT");
    b["node30"] = json!("RUN");
    b["node2"] = json!("OUT");
    let mut a = App::new();
    a.load(json!({"components":[b,
        {"type":"V","name":"BATTERY","node1":"0","node2":"BAT","value":4.2,"x":500,"y":0},
        {"type":"LOGIC_STATE","name":"RUN_N","node1":"RUN","value":0,"x":800,"y":0},
        {"type":"R","name":"LOAD","node1":"OUT","node2":"0","value":1000,"x":1000,"y":0}],"wires":[]}),"pico-power.csin".into());
    let mut d = Dialog::new(&a, window::Id::unique(), Kind::Serial);
    d.serial.bind(&a, 0);
    d.fields.insert("chip", CHIP.into());
    // Inject exactly the state *after* clicking Run and confirming **trusted**.
    // Tests must not display the user confirmation dialog, nor bypass it in production.
    d.serial.armed = Some(AuthorizedFirmware::Pico {
        source: "from machine import Pin\np=Pin(1,Pin.OUT)\np.on()\nprint('boot')\ninput()".into(),
        library: test_library(),
        python: preferences::python().unwrap(),
    });
    d.serial.waiting = true;
    a.dialog = Some(d);
    let mut tasks = vec![a.update(Msg::Toggle)];
    assert!(!a.paused && a.dialog.as_ref().unwrap().serial.waiting);
    assert!(a.dialog.as_ref().unwrap().serial.session.is_none());
    let mut prior = None;
    for _ in 0..2 {
        tasks.push(a.update(Msg::Activate(2)));
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            a.sync_gpio();
            if a.operating_point().unwrap().rows[0][3].volts[0] > 3.25 {
                break;
            }
            assert!(
                Instant::now() < until,
                "{}",
                a.dialog.as_ref().unwrap().error
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let c = &a.dialog.as_ref().unwrap().serial;
        assert!(c.snapshot().0.contains("boot"));
        let pid = c.session.as_ref().unwrap().child.id();
        assert_ne!(prior, Some(pid));
        prior = Some(pid);
        // Schematic pause releases the link, but doesn't cycle the Pico.
        tasks.push(a.update(Msg::Toggle));
        assert!(a.paused && a.header_levels.is_none());
        assert_eq!(
            a.dialog
                .as_ref()
                .unwrap()
                .serial
                .session
                .as_ref()
                .unwrap()
                .child
                .id(),
            pid
        );
        tasks.push(a.update(Msg::Toggle));
        tasks.push(a.update(Msg::Activate(2)));
        assert!(a.dialog.as_ref().unwrap().serial.waiting);
        assert!(a.dialog.as_ref().unwrap().serial.session.is_none());
        assert!(a.operating_point().unwrap().rows[0][3].volts[0].abs() < 0.001);
    }
}
