//! Per-oscilloscope input selection. Saving settings never opens a port.
mod screen;
mod stream;
use super::*;
use iced::widget::column;
use serial2::SerialPort;

pub(super) const MOCK: &str = "⟨Mock device⟩";
const BAUD: [u32; 6] = [115200, 230400, 460800, 921600, 1000000, 2000000];
const NUMBERS: [(&str, f64, f64, f64); 7] = [
    ("gain_a", 1., -1e6, 1e6),
    ("offset_a", 0., -1e6, 1e6),
    ("gain_b", 1., -1e6, 1e6),
    ("offset_b", 0., -1e6, 1e6),
    ("mock_freq", 1000., 0.1, 1e6),
    ("mock_amp", 1., 0., 100.),
    ("mock_rate", 50000., 100., 1e6),
];

#[derive(Debug, Clone)]
pub enum Command {
    Toggle,
    Retry,
    Refresh,
    Port(String),
    Baud(u32),
    Wave(&'static str),
    Edit(&'static str, String),
    Connect,
    Cancel,
}

pub(super) struct Form {
    id: window::Id,
    ports: Vec<String>,
    port: String,
    baud: u32,
    wave: &'static str,
    fields: BTreeMap<&'static str, String>,
    error: String,
}

impl Form {
    fn new(c: &Value, id: window::Id) -> Self {
        let port = match string(c, "port") {
            "" => MOCK,
            p => p,
        };
        let wave = match string(c, "mock_wave") {
            "square" | "Cuadrada" => "square",
            "triangle" | "Triangular" => "triangle",
            _ => "sine",
        };
        let mut form = Self {
            id,
            ports: vec![],
            port: port.into(),
            wave,
            baud: BAUD.into_iter().find(|&b| c["baud"] == b).unwrap_or(921600),
            fields: NUMBERS
                .into_iter()
                .map(|(key, v, _, _)| {
                    let n = num(c, key, v);
                    let digits = match key {
                        "mock_freq" => 2,
                        "mock_rate" => 0,
                        "mock_amp" => 3,
                        _ => 6,
                    };
                    (key, format!("{n:.digits$}"))
                })
                .collect(),
            error: String::new(),
        };
        form.refresh();
        form
    }
    fn refresh(&mut self) {
        self.ports.clear();
        match SerialPort::available_ports() {
            Ok(ports) => {
                self.ports = ports
                    .into_iter()
                    .filter_map(|p| p.into_os_string().into_string().ok())
                    .collect();
                self.ports.sort();
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn config(&self, a: &App) -> Result<Value, String> {
        let mock = self.port == MOCK;
        if !mock && !self.ports.contains(&self.port) {
            return Err(a.tr("Port unavailable", "Puerto no disponible").into());
        }
        let mut cfg =
            json!({"port":self.port,"baud":self.baud,"mock_wave":self.wave,"is_mock":mock});
        for (key, _, lo, hi) in NUMBERS {
            let value = self.fields[key]
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| (lo..=hi).contains(v))
                .ok_or_else(|| format!("{key} · {lo} … {hi}"))?;
            cfg[key] = json!(value);
        }
        Ok(cfg)
    }
    pub fn view<'a>(&'a self, a: &'a App, id: window::Id) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let msg = move |cmd| Msg::Panel(id, Event::Hardware(cmd));
        let mock = t("Mock device", "Dispositivo de prueba");
        let unavailable = self.port != MOCK && !self.ports.contains(&self.port);
        let selected = if self.port == MOCK {
            mock.into()
        } else {
            self.port.clone()
        };
        let ports = std::iter::once(mock.to_string())
            .chain(self.ports.iter().cloned())
            .collect::<Vec<_>>();
        let list = pick_list(ports, Some(selected), move |s: String| {
            msg(Command::Port(if s == mock { MOCK.into() } else { s }))
        })
        .width(Fill)
        .style(ui::selector)
        .text_size(12)
        .padding(5);
        let port = group(
            t("Port", "Puerto"),
            column![
                row![
                    text(t("Port", "Puerto")).size(12).width(83),
                    list,
                    action(t("Refresh", "Actualizar"), msg(Command::Refresh)).padding([4, 7])
                ]
                .align_y(Center)
                .spacing(4),
                row![
                    text(t("Baud rate", "Baudios")).size(12).width(87),
                    pick_list(BAUD, Some(self.baud), move |b| msg(Command::Baud(b)))
                        .style(ui::selector)
                        .width(Fill)
                        .text_size(12)
                        .padding(5)
                ]
                .align_y(Center),
                text(t(
                    "Match the firmware baud rate for UART. USB-CDC may ignore this setting.",
                    "Usa la velocidad del firmware en UART. USB-CDC puede ignorar este ajuste."
                ))
                .size(11)
                .color(MUTED)
            ]
            .spacing(5),
        );
        let field = |key: &'static str, label: &'static str| {
            let (_, default, lo, hi) = NUMBERS.iter().copied().find(|(k, ..)| *k == key).unwrap();
            let digits = match key {
                "mock_freq" => 2,
                "mock_rate" => 0,
                "mock_amp" => 3,
                _ => 6,
            };
            let value = parse_si(&self.fields[key]).unwrap_or(default);
            row![
                text(label).size(12).width(157),
                stepped(
                    iced::widget::container(
                        crate::number_input::input(
                            "",
                            &self.fields[key],
                            crate::number_input::Step::localized(1, 0).bounded(lo, hi),
                            move |s| msg(Command::Edit(key, s))
                        )
                        .size(12)
                        .padding(5)
                        .style(field_style)
                        .on_submit(msg(Command::Connect))
                    )
                    .id(iced::widget::container::Id::new(format!(
                        "hardware-number-{key}"
                    ))),
                    value,
                    (lo, hi),
                    1.,
                    digits,
                    move |s| msg(Command::Edit(key, s))
                )
            ]
            .align_y(Center)
        };
        let calibration = group(
            t(
                "Calibration (HW mV to displayed V)",
                "Calibración (mV de entrada a V)",
            ),
            column![
                field("gain_a", t("Channel A — gain", "Canal A — ganancia")),
                field(
                    "offset_a",
                    t("Channel A — offset (V)", "Canal A — offset (V)")
                ),
                field("gain_b", t("Channel B — gain", "Canal B — ganancia")),
                field(
                    "offset_b",
                    t("Channel B — offset (V)", "Canal B — offset (V)")
                )
            ]
            .spacing(5),
        );
        let waves = [
            t("Sine", "Senoidal"),
            t("Square", "Cuadrada"),
            t("Triangle", "Triangular"),
        ];
        let keys = ["sine", "square", "triangle"];
        let mock_settings = group(
            t("Mock device only", "Solo para el dispositivo de prueba"),
            column![
                row![
                    text(t("Waveform A", "Forma de onda A")).size(12).width(157),
                    pick_list(
                        waves,
                        Some(waves[keys.iter().position(|&k| k == self.wave).unwrap()]),
                        move |v| msg(Command::Wave(
                            keys[waves.iter().position(|&w| w == v).unwrap()]
                        ))
                    )
                    .style(ui::selector)
                    .text_size(12)
                    .padding(5)
                    .width(Fill)
                ]
                .align_y(Center),
                field("mock_freq", t("Frequency (Hz)", "Frecuencia (Hz)")),
                field(
                    "mock_amp",
                    t("Channel A amplitude (V)", "Amplitud del canal A (V)")
                ),
                field("mock_rate", t("Sample rate (Sps)", "Muestreo (Sps)"))
            ]
            .spacing(5),
        );
        let mut body = column![port, calibration, mock_settings].spacing(8);
        if !self.error.is_empty() {
            body = body.push(text(&self.error).size(12).color(RED));
        } else if unavailable {
            body = body.push(
                text(t("Port unavailable", "Puerto no disponible"))
                    .size(12)
                    .color(RED),
            );
        }
        let dialog = container(
            column![
                scrollable(body.padding([0, 4])).height(Fill),
                row![
                    horizontal_space(),
                    choice(t("OK", "Aceptar"), msg(Command::Connect), true)
                        .on_press_maybe((!unavailable).then_some(msg(Command::Connect))),
                    action(t("Cancel", "Cancelar"), msg(Command::Cancel))
                ]
                .spacing(7)
            ]
            .spacing(8),
        )
        .padding(13)
        .width(Fill)
        .height(Fill);
        dialog.into()
    }
}

pub(super) struct Device {
    feed: stream::Feed,
    pub screen: screen::Screen,
    pub mock: bool,
    port: String,
    connected: bool,
    error: Option<String>,
}
impl Device {
    pub(super) fn failed(&self) -> bool {
        self.error.is_some()
    }
    pub fn status(&self, a: &App) -> (String, Color) {
        if let Some(err) = &self.error {
            return (format!("HW · {} · {err}", self.port), RED);
        }
        let label = if self.mock {
            a.tr("Mock device", "Dispositivo de prueba")
        } else {
            &self.port
        };
        let state = if !self.connected {
            a.tr("Connecting…", "Conectando…")
        } else if self.screen.lost {
            a.tr("Samples lost", "Muestras perdidas")
        } else if self.screen.empty() {
            a.tr("Waiting", "En espera")
        } else {
            a.tr("Connected", "Conectado")
        };
        (
            format!("{label} · {state}"),
            if self.screen.lost { RED } else { rgb(0x54c98b) },
        )
    }
}

impl App {
    pub(crate) fn hardware_dialog(&self) -> Option<(window::Id, window::Id)> {
        self.panels
            .iter()
            .find_map(|p| p.hardware_form.as_ref().map(|f| (p.id, f.id)))
    }
    pub(crate) fn hardware_owner(&self, id: window::Id) -> Option<&Panel> {
        self.panels
            .iter()
            .find(|p| p.hardware_form.as_ref().is_some_and(|f| f.id == id))
    }
    pub(crate) fn cancel_hardware(&mut self, owner: window::Id) -> Task<Msg> {
        if let Some(p) = self.panels.iter_mut().find(|p| p.id == owner)
            && let Some(f) = p.hardware_form.take()
        {
            self.focused = Some(owner);
            return dismiss(f.id).chain(window::gain_focus(owner));
        }
        Task::none()
    }
    pub(in crate::panels) fn hardware_command(&mut self, j: usize, cmd: Command) -> Task<Msg> {
        let p = &mut self.panels[j];
        if p.kind != "OSC" {
            return Task::none();
        }
        let (i, id) = (p.i, p.id);
        if matches!(cmd, Command::Toggle) {
            if let Some(device) = p.device.take() {
                p.scope_paused = device.screen.paused;
                p.cleared = p.scope_paused;
            } else {
                let cfg = &parts(sheet(&self.doc, self.idx))[i]["osc_hw_config"];
                let (child, open) = form_window(395., 570.);
                p.hardware_form = Some(Box::new(Form::new(cfg, child)));
                return open;
            }
            return Task::none();
        }
        if matches!(cmd, Command::Retry) {
            if p.device.as_ref().is_none_or(|d| d.error.is_none()) {
                return Task::none();
            }
            let cfg = &parts(sheet(&self.doc, self.idx))[i]["osc_hw_config"];
            let (child, open) = form_window(395., 570.);
            p.hardware_form = Some(Box::new(Form::new(cfg, child)));
            return open;
        }
        let Some(form) = &mut p.hardware_form else {
            return Task::none();
        };
        form.error.clear();
        match cmd {
            Command::Refresh => form.refresh(),
            Command::Port(port) => form.port = port,
            Command::Baud(baud) => form.baud = baud,
            Command::Wave(wave) => form.wave = wave,
            Command::Edit(key, s) => {
                form.fields.insert(key, s);
            }
            Command::Cancel => return self.cancel_hardware(id),
            Command::Connect => {
                let cfg = match self.panels[j].hardware_form.as_ref().unwrap().config(self) {
                    Ok(c) => c,
                    Err(e) => {
                        self.panels[j].hardware_form.as_mut().unwrap().error = e;
                        return Task::none();
                    }
                };
                let mock = cfg["is_mock"] == true;
                let port = string(&cfg, "port").to_owned();
                if !mock
                    && self.panels.iter().any(|p| {
                        p.device
                            .as_ref()
                            .is_some_and(|dev| dev.port == port && dev.error.is_none())
                    })
                {
                    let e = self.tr("Port already in use", "Puerto en uso").into();
                    self.panels[j].hardware_form.as_mut().unwrap().error = e;
                    return Task::none();
                }
                let (feed, rx) = match stream::Feed::start(cfg.clone()) {
                    Ok(pair) => pair,
                    Err(e) => {
                        self.panels[j].hardware_form.as_mut().unwrap().error = e.to_string();
                        return Task::none();
                    }
                };
                if parts(self.sheet())[i]["osc_hw_config"] != cfg {
                    self.save_history();
                    self.edit()["components"][i]["osc_hw_config"] = cfg;
                }
                let p = &mut self.panels[j];
                p.hold = None;
                p.latched = None;
                p.armed_after = None;
                p.hold_after = None;
                p.cleared = p.scope_paused;
                p.live_edit = None;
                let child = p.hardware_form.take().unwrap().id;
                let mut screen = screen::Screen::default();
                screen.paused = p.scope_paused;
                p.device = Some(Box::new(Device {
                    feed,
                    screen,
                    mock,
                    port,
                    connected: false,
                    error: None,
                }));
                return Task::batch([
                    dismiss(child),
                    window::gain_focus(id),
                    Task::run(rx, move |_| Msg::Panel(id, Event::HardwareReady)),
                ]);
            }
            Command::Toggle | Command::Retry => unreachable!(),
        }
        Task::none()
    }
    pub(crate) fn hardware_ready(&mut self, id: window::Id) {
        let Some(p) = self.panels.iter_mut().find(|p| p.id == id) else {
            return;
        };
        let s = sheet(&self.doc, self.idx);
        let d = p.draft(s).unwrap_or_else(|_| parts(s)[p.i].clone());
        if let Some(dev) = &mut p.device {
            let mut pending = dev.feed.take();
            dev.connected |= pending.connected;
            if let Some(e) = pending.error.take() {
                dev.error = Some(e);
            }
            dev.screen.push(&d, pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn scope_settings_and_live_controls_are_independent_of_the_sheet() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../../examples/active-filters.csin")).unwrap(),
            "filters.csin".into(),
        );
        let i = parts(app.sheet())
            .iter()
            .position(|c| name(c) == "XSC1")
            .unwrap();
        let _ = app.open_requested_panel("XSC1/hardware");
        let id = app.panels[0].id;
        let send = |a: &mut App, e| {
            let _ = a.update(Msg::Panel(id, e));
        };
        let cmd = |a: &mut App, c| send(a, Event::Hardware(c));
        cmd(&mut app, Command::Cancel);
        assert!(app.panels[0].device.is_none() && !app.dirty());
        cmd(&mut app, Command::Toggle);
        cmd(&mut app, Command::Port("not-a-port".into()));
        cmd(&mut app, Command::Connect);
        assert!(
            !app.panels[0]
                .hardware_form
                .as_ref()
                .unwrap()
                .error
                .is_empty()
        );
        assert!(app.panels[0].device.is_none());
        cmd(&mut app, Command::Port(MOCK.into()));
        cmd(&mut app, Command::Edit("gain_a", "NaN".into()));
        cmd(&mut app, Command::Connect);
        assert!(app.panels[0].device.is_none());
        cmd(&mut app, Command::Edit("gain_a", "2,5".into()));
        cmd(&mut app, Command::Connect);
        assert!(app.panels[0].device.as_ref().unwrap().mock);
        let wait = |a: &mut App| {
            let start = Instant::now();
            while a.panels[0].device.as_ref().unwrap().screen.empty() {
                thread::sleep(Duration::from_millis(10));
                send(a, Event::HardwareReady);
                assert!(start.elapsed() < Duration::from_secs(2));
            }
        };
        wait(&mut app);
        let capture = |a: &App| a.panels[0].capture(a, &parts(a.sheet())[i]);
        let c = capture(&app);
        assert!((c.channels[0].frequency(c.time_div).unwrap() - 1000.).abs() < 1e-6);
        assert!(c.channels[0].range().unwrap().1 > 2.49);
        assert!(app.live.is_none() && app.report.is_none());
        send(&mut app, Event::Hold);
        thread::sleep(Duration::from_millis(40));
        send(&mut app, Event::HardwareReady);
        assert_eq!(capture(&app).channels[0].points, c.channels[0].points);
        send(&mut app, Event::Hold);
        wait(&mut app);
        send(&mut app, Event::Clear);
        assert!(capture(&app).channels[0].points.is_empty());
        wait(&mut app);
        app.accept(Ok(Arc::new(
            sim::run(app.sheet(), sim::automatic(app.sheet())).unwrap(),
        )));
        assert!(app.panels[0].display_report(&app).is_none());
        cmd(&mut app, Command::Toggle);
        assert!(app.panels[0].display_report(&app).is_some());
        let bytes = serde_json::to_vec(app.doc.as_ref()).unwrap();
        crate::tests::fixture("hardware.csin", &bytes);
        let _ = app.close_panel(id);
        app.load(parse(&bytes).unwrap(), "reopened.csin".into());
        let _ = app.open_panel(i);
        assert!(app.panels[0].device.is_none());
        assert_eq!(parts(app.sheet())[i]["osc_hw_config"]["gain_a"], 2.5);
        let id = app.panels[0].id;
        let _ = app.hardware_command(0, Command::Toggle);
        let _ = app.hardware_command(0, Command::Connect);
        assert!(app.panels[0].device.is_some());
        let _ = app.close_panel(id);
        assert!(app.panels.is_empty());
        app.hardware_ready(id);
    }

    #[test]
    fn reconnect_requires_confirmation_and_starts_with_empty_acquisition() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../../examples/active-filters.csin")).unwrap(),
            "filters".into(),
        );
        let _ = app.open_requested_panel("XSC1/hardware");
        let _ = app.hardware_command(0, Command::Connect);
        let id = app.panels[0].id;
        let dev = app.panels[0].device.as_mut().unwrap();
        dev.error = Some("Lost connection".into());
        dev.screen.end = 99.;
        let _ = app.hardware_command(0, Command::Retry);
        assert_eq!(app.hardware_dialog().unwrap().0, id);
        let _ = app.hardware_command(0, Command::Cancel);
        assert!(app.panels[0].device.as_ref().unwrap().failed());
        let _ = app.hardware_command(0, Command::Retry);
        let _ = app.hardware_command(0, Command::Connect);
        let dev = app.panels[0].device.as_ref().unwrap();
        assert!(!dev.failed() && dev.screen.empty());
        assert_eq!(dev.screen.end, 0.);
        assert!(app.hardware_dialog().is_none());
        let _ = app.close_panel(id);
    }
    #[test]
    fn single_capture_holds_until_rearmed_and_roll_follows_latest_sample() {
        let mut s = screen::Screen::default();
        let mut d = json!({"osc_trig_mode":"single"});
        let block = |start: f64| stream::Pending {
            samples: (0..200)
                .map(|i| [start + i as f64 / 10000., if i < 30 { -1. } else { 1. }, 0.])
                .collect(),
            ..Default::default()
        };
        s.push(&d, block(0.));
        assert!(s.triggered);
        let t = s.end;
        s.push(&d, block(0.02));
        assert_eq!(s.end, t);
        s.action(&Event::Arm);
        s.push(&d, block(0.04));
        assert!(s.end > t);
        d["osc_trig_mode"] = json!("auto");
        d["osc_time_div"] = json!(0.1);
        s.push(&d, block(0.06));
        assert!(!s.triggered);
        assert!((s.end - 0.0799).abs() < 1e-9);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod numeric_keyboard_tests {
    use super::*;
    use crate::dialogs::numeric_keyboard_tests::press;
    use iced::keyboard::key::Named;

    #[test]
    fn app31_hardware_calibration_keyboard_preserves_decimal_and_never_connects() {
        let a = App::new();
        let id = window::Id::unique();
        let mut f = Form {
            id,
            ports: vec![],
            port: MOCK.into(),
            baud: 921600,
            wave: "sine",
            error: String::new(),
            fields: NUMBERS
                .iter()
                .map(|(k, v, ..)| (*k, v.to_string()))
                .collect(),
        };
        f.fields.insert("gain_a", "2,500001".into());
        let m = press(f.view(&a, id), "hardware-number-gain_a", Named::ArrowUp);
        let [Msg::Panel(got, Event::Hardware(Command::Edit("gain_a", raw)))] = m.as_slice() else {
            panic!("unexpected hardware action {m:?}");
        };
        assert_eq!(*got, id);
        assert_eq!(raw, "3,500001");
        f.fields.insert("gain_a", raw.clone());
        assert_eq!(f.config(&a).unwrap()["gain_a"], 3.500001);
        f.fields.insert("mock_amp", "".into());
        assert!(press(f.view(&a, id), "hardware-number-mock_amp", Named::ArrowDown).is_empty());
    }
}
