//! Standalone AVR console. Start only on an explicit user action. The
//! optional simavr helper is never taken from the opened project.
use super::*;
mod header;
mod pico;
use iced::{
    futures::channel::mpsc,
    widget::{checkbox, column},
};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

const CHIPS: [&str; 3] = ["atmega328p", "atmega2560", "atmega32u4"];
const PORTS: [&str; 4] = [
    "USB / UART0 · RX D0 / TX D1",
    "UART1 · RX D19 / TX D18",
    "UART2 · RX D17 / TX D16",
    "UART3 · RX D15 / TX D14",
];
fn ports(chip: &str) -> &'static [usize] {
    match chip {
        "atmega2560" => &[0, 1, 2, 3],
        "atmega32u4" => &[1],
        _ => &[0],
    }
}
fn hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return Err("HEX inválido".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}
pub(super) fn flash(data: &str, chip: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut base = 0u64;
    let mut eof = false;
    let max = if chip == "atmega2560" { 262144 } else { 32768 };
    let mut seen = vec![false; max];
    for (i, line) in data.lines().enumerate() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let bad = || format!("Intel HEX inválido en la línea {}", i + 1);
        if eof || s.len() > 521 {
            return Err(bad());
        }
        let bytes = hex(s.strip_prefix(':').ok_or_else(bad)?)?;
        if bytes.len() < 5
            || bytes.len() != bytes[0] as usize + 5
            || bytes.iter().copied().fold(0u8, u8::wrapping_add) != 0
        {
            return Err(bad());
        }
        let address = u16::from_be_bytes([bytes[1], bytes[2]]) as u64;
        let block = &bytes[4..bytes.len() - 1];
        match (bytes[3], block, address) {
            (0, b, off) => {
                let end = base + off + b.len() as u64;
                if end > max as u64 || b.is_empty() {
                    return Err(bad());
                }
                let range = (base + off) as usize..end as usize;
                if seen[range.clone()].contains(&true) {
                    return Err(bad());
                }
                seen[range.clone()].fill(true);
                out.resize(out.len().max(end as usize), 0xff);
                out[range].copy_from_slice(b);
            }
            (1, [], 0) => eof = true,
            (k @ (2 | 4), [a, b], 0) => {
                base = (u16::from_be_bytes([*a, *b]) as u64) << if k == 2 { 4 } else { 16 }
            }
            (3 | 5, [_, _, _, _], 0) => (),
            _ => return Err(bad()),
        }
    }
    if !eof || out.is_empty() {
        return Err("Firmware HEX incompleto".into());
    }
    Ok(out)
}
pub(super) fn helper(selected: Option<&Path>) -> Result<PathBuf, String> {
    // Only an explicit user selection, the process environment or a fixed
    // per-user installation may supply an executable. Never read it from .csin.
    let path = selected
        .map(Path::to_owned)
        .or_else(|| std::env::var_os("NODALAB_AVR_RUNNER").map(PathBuf::from))
        .or_else(|| std::env::home_dir().map(|p| p.join(".nodalab/bin/nodalab-avr-sim")));
    path.filter(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| "Selecciona el simulador AVR opcional (nodalab-avr-sim)".into())
}

pub(super) type Ports = BTreeMap<u8, (u8, u8)>;
pub(super) fn port_snapshot(line: &str) -> io::Result<(u8, (u8, u8))> {
    let invalid = || io::Error::other("GPIO inválido");
    let mut fields = line.split_whitespace();
    if fields.next() != Some("P") {
        return Err(invalid());
    }
    let [port] = fields.next().ok_or_else(invalid)?.as_bytes() else {
        return Err(invalid());
    };
    if !port.is_ascii_uppercase() {
        return Err(invalid());
    }
    let mut byte = || {
        fields
            .next()
            .and_then(|s| s.parse::<u8>().ok())
            .ok_or_else(invalid)
    };
    let mask = byte()?;
    let value = byte()?;
    if fields.next().is_some() {
        return Err(invalid());
    }
    Ok((*port, (mask, value)))
}

// A logic source named PB5 (or with that node label) follows PB5 only while
// firmware configures it as output. Never write live samples to the user's file.
type PinInputs = BTreeMap<(u8, u8), bool>;

// Board aliases are project data. The optional Python package is never loaded.
fn board_pin(chip: &str, key: &str) -> Option<&'static str> {
    type Mapping = BTreeMap<(String, String), String>;
    static PINS: std::sync::OnceLock<Mapping> = std::sync::OnceLock::new();
    let pins = PINS.get_or_init(|| {
        let specs: Value = serde_json::from_str(include_str!(
            "../../../backends/nodalab-avr-backend/src/nodalab_avr_backend/data/boards.json"
        ))
        .expect("AVR pin map");
        let mut result = Mapping::new();
        for board in specs.as_object().unwrap().values() {
            for pin in list(board, "pins") {
                let Some(physical) = pin["mcu_pin"].as_str() else {
                    continue;
                };
                for alias in std::iter::once(string(pin, "name"))
                    .chain(list(pin, "aliases").iter().filter_map(Value::as_str))
                {
                    if alias.starts_with(['A', 'D'])
                        && alias.len() > 1
                        && alias[1..].bytes().all(|c| c.is_ascii_digit())
                    {
                        result.insert(
                            (string(board, "mcu").to_owned(), alias.into()),
                            physical.into(),
                        );
                    }
                }
            }
        }
        result
    });
    pins.get(&(chip.into(), key.into())).map(String::as_str)
}
fn gpio_bindings(sheet: &Value, ports: &Ports, chip: &str) -> (Vec<(usize, bool)>, PinInputs) {
    let mut inputs = PinInputs::new();
    let mut outputs = Vec::new();
    for (i, c) in parts(sheet).iter().enumerate() {
        if kind(c) != "LOGIC_STATE" {
            continue;
        }
        let node = string(c, "node1").trim();
        let key = if node.is_empty() { name(c) } else { node };
        let (port, bit) = if chip == pico::CHIP {
            let Some(pair) = pico::pin(key) else { continue };
            pair
        } else {
            let key = board_pin(chip, key).unwrap_or(key);
            let [b'P', port, bit @ b'0'..=b'7'] = key.as_bytes() else {
                continue;
            };
            (*port, *bit - b'0')
        };
        let Some((mask, level)) = ports.get(&port) else {
            continue;
        };

        let flag = 1u8 << bit;
        if mask & flag != 0 {
            outputs.push((i, level & flag != 0));
        } else {
            inputs.insert((port, bit), value(c) > 0.);
        }
    }
    (outputs, inputs)
}

impl App {
    pub(crate) fn sync_gpio(&mut self) {
        let mut levels = Vec::new();
        let mut header = None;
        if let Some(d) = &self.dialog
            && d.serial.sheet == self.idx
            && let Some(s) = &d.serial.session
        {
            let mut b = s.buffers.lock().unwrap();
            if d.serial.linked && !b.finished && !self.paused {
                if d.serial.board.is_some() {
                    let mut inputs = PinInputs::new();
                    if let Some(i) = d.serial.board_index(self)
                        && d.serial
                            .power(self)
                            .is_some_and(|p| p.state == boards::PowerState::Ready)
                    {
                        header = header::bindings(
                            self.sheet(),
                            i,
                            &b.ports,
                            &mut inputs,
                            self.report.as_deref(),
                        )
                        .map(|v| (i, v));
                    }
                    b.inputs = inputs;
                } else {
                    (levels, b.inputs) = gpio_bindings(self.sheet(), &b.ports, &d.fields["chip"]);
                }
            } else {
                b.inputs.clear();
            }
        } else if let Some(s) = self.dialog.as_ref().and_then(|d| d.serial.session.as_ref()) {
            s.buffers.lock().unwrap().inputs.clear();
        }
        if self.avr_levels != levels || self.header_levels != header {
            self.header_levels = header;
            self.avr_levels = levels;
            if !self.paused {
                self.refresh_simulation();
            }
        }
    }
    pub(crate) fn simulation_doc(&self) -> Arc<Value> {
        let mut doc = self.doc.clone();
        if let Some((i, outputs)) = self.header_levels.as_ref()
            && self
                .dialog
                .as_ref()
                .and_then(|d| d.serial.board_index(self))
                == Some(*i)
        {
            header::overlay(
                sheet_mut(Arc::make_mut(&mut doc), self.idx),
                Some((*i, outputs)),
            );
        }
        if !self.avr_levels.is_empty() {
            let sheet = sheet_mut(Arc::make_mut(&mut doc), self.idx);
            for &(i, on) in &self.avr_levels {
                if let Some(c) = sheet["components"]
                    .get_mut(i)
                    .filter(|c| kind(c) == "LOGIC_STATE")
                {
                    c["value"] = json!(u8::from(on));
                }
            }
        }
        doc
    }
}

// The scope of this permission is one explicitly started session. Power/reset may
// replay exactly these already approved bytes in memory; no path stored in a
// schematic is opened as executable content when a file is loaded or edited.
enum AuthorizedFirmware {
    Avr {
        chip: String,
        image: String,
        helper: PathBuf,
    },
    Pico {
        source: String,
        library: PathBuf,
        python: PathBuf,
    },
}
impl AuthorizedFirmware {
    fn launch(&self) -> Result<(Session, mpsc::UnboundedReceiver<()>), String> {
        match self {
            Self::Avr {
                chip,
                image,
                helper,
            } => Session::start(chip, image, Some(helper)),
            Self::Pico {
                source,
                library,
                python,
            } => pico::start(source, library, python),
        }
    }
}
impl App {
    pub(crate) fn service_board_firmware(&mut self) -> Task<Msg> {
        let Some(d) = self.dialog.as_ref().filter(|d| d.serial.armed.is_some()) else {
            return Task::none();
        };
        let present = d.serial.board_index(self).is_some();
        let waiting = d.serial.waiting;
        let state = d.serial.power(self).map(|p| p.state);
        let d = self.dialog.as_mut().unwrap();
        let c = &mut d.serial;
        if !present {
            c.stop();
            return Task::none();
        }
        // The monitor may be left open when the user pauses the schematic.
        // A UI pause releases the GPIO link, but is NOT an electrical reset.
        if self.paused || self.busy {
            return Task::none();
        }
        match state {
            Some(boards::PowerState::Ready) if waiting => match c.launch_armed(d.id) {
                Ok(task) => return task,
                Err(err) => {
                    c.armed = None;
                    c.waiting = false;
                    d.error = err;
                }
            },
            Some(boards::PowerState::Ready) => {
                if !c.running() {
                    c.armed = None;
                }
            }
            Some(boards::PowerState::Overload) => {
                // Auto-retry would create an unbounded reboot loop against a
                // persistent short as soon as the released rail recovered.
                c.stop();
                d.error =
                    String::from("Sobrecarga: corrige la carga y vuelve a iniciar el firmware.");
            }
            Some(_) => {
                c.archive_session();
                c.waiting = true;
            }
            None => {
                // AC/sweep/error has no valid DC power result: never start or
                // keep driving while claiming a healthy board.
                c.archive_session();
                c.waiting = true;
            }
        }
        Task::none()
    }
}

#[derive(Default)]
struct Buffers {
    lines: Vec<Vec<u8>>,
    inputs: PinInputs,
    ports: Ports,
    rx: [VecDeque<u8>; 4],
    tx: [VecDeque<u8>; 4],
    status: String,
    finished: bool,
}
struct Session {
    child: Child,
    buffers: Arc<Mutex<Buffers>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Session {
    fn start(
        chip: &str,
        data: &str,
        selected: Option<&Path>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<()>), String> {
        let path = helper(selected)?;
        if !CHIPS.contains(&chip) {
            return Err("MCU inválida".into());
        }
        let mut image = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        image
            .write_all(&flash(data, chip)?)
            .map_err(|e| e.to_string())?;
        let child = Command::new(path)
            .args([chip, "16000000"])
            .arg(image.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let buffers = Arc::new(Mutex::new(Buffers::default()));
        let mut session = Self {
            child,
            buffers: buffers.clone(),
        };
        let mut input = session.child.stdin.take().unwrap();
        let mut reader = BufReader::new(session.child.stdout.take().unwrap());
        let channels = ports(chip);
        let (out, events) = mpsc::unbounded();
        std::thread::Builder::new()
            .name("nodalab-avr-uart".into())
            .spawn(move || {
                let _image = image;
                let mut paused = [true; 4];
                let mut line = String::new();
                let mut changed = false;
                let mut last = Instant::now();
                let mut read = |line: &mut String| -> io::Result<()> {
                    line.clear();
                    reader.by_ref().take(8210).read_line(line)?;
                    if !line.ends_with('\n') {
                        return Err(io::Error::other("AVR desconectado"));
                    }
                    Ok(())
                };
                let result = (|| -> io::Result<()> {
                    read(&mut line)?;
                    if line.trim() != "READY UART" {
                        return Err(io::Error::other("El simulador no admite UART"));
                    }
                    let mut last_inputs = PinInputs::new();
                    while !out.is_closed() {
                        let inputs = buffers.lock().unwrap().inputs.clone();
                        for (&(port, bit), &high) in &inputs {
                            if last_inputs.get(&(port, bit)) != Some(&high) {
                                writeln!(input, "I {} {bit} {}", char::from(port), u8::from(high))?;
                            }
                        }
                        // Release a previously asserted external input on unlink.
                        for &(port, bit) in last_inputs.keys() {
                            if !inputs.contains_key(&(port, bit)) {
                                writeln!(input, "I {} {bit} 0", char::from(port))?;
                            }
                        }
                        last_inputs = inputs;
                        let start = Instant::now();
                        for &i in channels {
                            if !paused[i]
                                && let Some(byte) = buffers.lock().unwrap().rx[i].pop_front()
                            {
                                writeln!(input, "U {i} {byte}")?;
                            }
                        }
                        writeln!(input, "S 80000")?;
                        input.flush()?;
                        let mut pins = Ports::new();
                        loop {
                            read(&mut line)?;
                            if line.trim() == "DONE" {
                                break;
                            }
                            if line.starts_with("P ") {
                                let (port, snapshot) = port_snapshot(&line)?;
                                pins.insert(port, snapshot);
                                continue;
                            }
                            let mut words = line.split_whitespace();
                            if words.next() != Some("U") {
                                return Err(io::Error::other(line.trim().to_owned()));
                            }
                            let channel = words
                                .next()
                                .and_then(|s| s.parse::<usize>().ok())
                                .filter(|i| *i < 4)
                                .ok_or(io::Error::other("UART inválida"))?;
                            paused[channel] = words.next() != Some("0");
                            if let Some(payload) = words.next() {
                                let bytes = hex(payload).map_err(io::Error::other)?;
                                let mut b = buffers.lock().unwrap();
                                let tx = &mut b.tx[channel];
                                tx.extend(bytes);
                                tx.drain(..tx.len().saturating_sub(8192));
                                changed = true;
                            }
                        }
                        {
                            let mut b = buffers.lock().unwrap();
                            if b.ports != pins {
                                b.ports = pins;
                                changed = true;
                            }
                        }
                        if changed && last.elapsed() >= Duration::from_millis(50) {
                            let _ = out.unbounded_send(());
                            changed = false;
                            last = Instant::now();
                        }
                        std::thread::sleep(
                            Duration::from_millis(5).saturating_sub(start.elapsed()),
                        );
                    }
                    Ok(())
                })();
                let mut state = buffers.lock().unwrap();
                state.finished = true;
                if let Err(e) = result {
                    state.status = e.to_string();
                }
                let _ = out.unbounded_send(());
            })
            .map_err(|e| e.to_string())?;
        Ok((session, events))
    }
    fn send(&self, i: usize, bytes: &[u8]) -> Result<(), String> {
        let mut b = self.buffers.lock().unwrap();
        if b.finished || bytes.is_empty() || b.rx[i].len() + bytes.len() > 1024 {
            return Err("No se pudo enviar. Comprueba el firmware y el búfer serie.".into());
        }
        b.rx[i].extend(bytes);
        Ok(())
    }
}
#[derive(Debug, Clone)]
pub enum Action {
    Choose,
    Helper,
    Link(bool),
    Supply(&'static str),
    Start,
    Port(usize),
    Lf(bool),
    Send,
    ReloadBackend,
    CopyLog,
    Refresh(window::Id),
}
struct BoardLink {
    index: usize,
    reference: String,
    chip: String,
}
#[derive(Default)]
pub struct Console {
    sheet: usize,
    board: Option<BoardLink>,
    pico_status: preferences::PicoStatus,
    archived: [VecDeque<u8>; 4],
    manual_stop: bool,
    waiting: bool,
    armed: Option<AuthorizedFirmware>,
    selected: Option<PathBuf>,
    linked: bool,
    session: Option<Session>,
    path: Option<PathBuf>,
    port: usize,
    lf: bool,
}
fn event(a: Action) -> Msg {
    msg(Event::Serial(a))
}
impl Dialog {
    pub(super) fn init_serial(&mut self) {
        self.serial.lf = true;
        self.serial.reload_pico();
        self.fields.insert("chip", CHIPS[0].into());
        self.fields.insert("line", String::new());
    }
    pub(super) fn serial_event(&mut self, action: Action) -> Result<Task<Msg>, String> {
        let c = &mut self.serial;
        let chip = &self.fields["chip"];
        let pico = chip == pico::CHIP;
        match action {
            Action::Supply(_) => (), // Validated against the selected component by App.
            Action::Link(on) => {
                c.linked = on;
                if c.board.is_some() {
                    c.stop();
                }
            }
            Action::ReloadBackend => c.reload_pico(),
            Action::CopyLog => return Ok(iced::clipboard::write(c.snapshot().0)),
            Action::Helper => {
                if !c.running()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("nodalab-avr-sim")
                        .pick_file()
                {
                    if !matches!(
                        path.file_name().and_then(|v| v.to_str()),
                        Some("nodalab-avr-sim" | "nodalab-avr-sim.exe")
                    ) {
                        return Err("Selecciona nodalab-avr-sim".into());
                    }
                    c.selected = Some(path);
                }
            }
            Action::Choose if !c.running() => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        if pico { "MicroPython" } else { "Intel HEX" },
                        &[if pico { "py" } else { "hex" }],
                    )
                    .pick_file()
                {
                    c.path = Some(path);
                }
            }
            Action::Choose => (),
            Action::Start if c.running() || c.waiting => c.stop(),
            Action::Start => {
                let path = c.path.as_ref().ok_or("Selecciona un firmware")?;
                if !path.is_file()
                    || !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case(if pico { "py" } else { "hex" }))
                {
                    return Err("El firmware no corresponde al microcontrolador".into());
                }
                let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
                let mut data = String::new();
                file.take(2_000_001)
                    .read_to_string(&mut data)
                    .map_err(|e| e.to_string())?;
                if data.len() > 2_000_000 {
                    return Err("Archivo de firmware demasiado grande".into());
                }
                let approved = if pico {
                    let folder = preferences::folder()
                        .ok_or("Biblioteca no disponible")?
                        .join("libraries");
                    preferences::verify_pico_provider(&folder)?;
                    if rfd::MessageDialog::new().set_title("RP2040 · MicroPython")
                            .set_description(format!("{}\n{}\n¿Ejecutar el firmware y el complemento local de confianza en Python?",path.display(),folder.display()))
                            .set_buttons(rfd::MessageButtons::YesNo).show()!=rfd::MessageDialogResult::Yes{return Ok(Task::none())}
                    AuthorizedFirmware::Pico {
                        source: data,
                        library: folder,
                        python: preferences::python()?,
                    }
                } else {
                    flash(&data, chip)?;
                    AuthorizedFirmware::Avr {
                        chip: chip.to_owned(),
                        image: data,
                        helper: helper(c.selected.as_deref())?,
                    }
                };
                c.port = ports(chip)[0];
                c.archived = Default::default();
                c.manual_stop = false;
                if c.board.is_some() && c.linked {
                    c.session = None;
                    c.armed = Some(approved);
                    c.waiting = true;
                    return Ok(Task::none());
                }
                let (session, updates) = approved.launch()?;
                c.session = Some(session);
                let id = self.id;
                return Ok(Task::run(updates, move |_| event(Action::Refresh(id))));
            }
            Action::Port(i) if ports(chip).contains(&i) => c.port = i,
            Action::Port(_) => return Err("UART no disponible".into()),
            Action::Lf(on) if !pico => c.lf = on,
            Action::Lf(_) => (),
            Action::Send => {
                let line = self.fields.get_mut("line").unwrap();
                let mut bytes = line.as_bytes().to_vec();
                if pico || c.lf {
                    bytes.push(10)
                }
                let session = c.session.as_ref().ok_or("Inicia el firmware")?;
                if pico {
                    let mut b = session.buffers.lock().unwrap();
                    if b.finished || b.lines.len() >= 32 || bytes.len() > 1024 {
                        return Err("No se pudo enviar a RP2040".into());
                    }
                    b.lines.push(bytes);
                } else {
                    session.send(c.port, &bytes)?;
                }
                line.clear();
            }
            Action::Refresh(_) => (),
        }
        Ok(Task::none())
    }
    pub(super) fn serial_view<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let c = &self.serial;
        let chip = &self.fields["chip"];
        let pico = chip == pico::CHIP;
        let (log, status, run) = c.snapshot();
        let engaged = run || c.waiting;
        let has_log = !log.is_empty();
        let backend_ready = if pico {
            c.pico_status == preferences::PicoStatus::Detected
        } else {
            helper(c.selected.as_deref()).is_ok()
        };
        let status_ok = status.is_empty();
        let status = if status_ok && c.session.is_some() && !run {
            t("Firmware finished", "El firmware terminó").into()
        } else if c.manual_stop {
            t("Firmware stopped", "Firmware detenido").into()
        } else {
            status
        };
        let config: Element<Msg> = if run || c.board.is_some() {
            text(if pico {
                "RP2040 · MicroPython · 3.3 V".into()
            } else {
                format!("{chip}   ·   16 MHz   ·   5 V")
            })
            .size(13)
            .into()
        } else {
            pick(
                &self.fields,
                "chip",
                CHIPS
                    .into_iter()
                    .chain([pico::CHIP])
                    .map(String::from)
                    .collect(),
            )
        };
        let names = if pico {
            vec![pico::USB]
        } else if chip == "atmega32u4" {
            vec!["UART1 · RX D0 / TX D1 (Serial1)"]
        } else {
            ports(chip).iter().map(|&i| PORTS[i]).collect()
        };
        let selected = if pico || chip == "atmega32u4" {
            names[0]
        } else {
            PORTS[c.port.min(names.len() - 1)]
        };
        column![
            row![
                config,
                action(t("Firmware…", "Firmware…"), event(Action::Choose))
                    .on_press_maybe((!engaged).then_some(event(Action::Choose))),
                choice(
                    if engaged {
                        t("Stop", "Detener")
                    } else if pico {
                        t("Run MicroPython", "Iniciar MicroPython")
                    } else {
                        t("Run AVR", "Iniciar AVR")
                    },
                    event(Action::Start),
                    true
                )
                .on_press_maybe(
                    (engaged || backend_ready && c.path.is_some()).then_some(event(Action::Start))
                )
            ]
            .spacing(8)
            .align_y(Center),
            text(
                c.path
                    .as_ref()
                    .and_then(|p| p.file_name()?.to_str())
                    .unwrap_or(if pico {
                        t(
                            "Select a MicroPython file (.py)",
                            "Selecciona un archivo MicroPython (.py)",
                        )
                    } else {
                        t(
                            "Choose an Intel HEX file",
                            "Selecciona un archivo Intel HEX",
                        )
                    })
            )
            .size(12),
            if pico {
                Element::from(
                    row![
                        text(c.pico_status.text(a)).size(11).width(Fill),
                        action(t("Reload", "Recargar"), event(Action::ReloadBackend))
                            .on_press_maybe((!run).then_some(event(Action::ReloadBackend)))
                    ]
                    .align_y(Center)
                    .spacing(8),
                )
            } else {
                Element::from(
                    row![
                        action(t("Simulator…", "Simulador…"), event(Action::Helper))
                            .on_press_maybe((!run).then_some(event(Action::Helper))),
                        text(helper(c.selected.as_deref()).map_or_else(
                            |_| t("AVR unavailable", "AVR no disponible").to_owned(),
                            |path| path.display().to_string()
                        ))
                        .size(11)
                        .width(Fill)
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
            },
            if let Some(i) = c.board_index(a) {
                let labels = [t("Automatic", "Automática"), t("USB cable", "Cable USB"), t("External only", "Solo externa")];
                let selected = match string(&parts(a.sheet())[i]["external_definition"], "supply_mode") {
                    "usb" => 1, "external" => 2, _ => 0,
                };
                let state = match c.power(a) {
                    Some(power) if !a.paused => format!("{} · {:.3} V", match power.state {
                        boards::PowerState::Ready => t("Ready", "Lista"),
                        boards::PowerState::Reset => t("Reset", "En reset"),
                        boards::PowerState::Off => t("Power off / out of range", "Sin alimentación / fuera de rango"),
                        boards::PowerState::Overload => t("Output overload", "Sobrecarga de salida"),
                    },power.volts),
                    _ => t("No active DC reading", "Sin lectura de continua activa").to_string(),
                };
                Element::from(row![text(t("Board supply", "Alimentación")).size(13),pick_list(labels,Some(labels[selected]),move |v| event(Action::Supply(if v == labels[1] { "usb" } else if v == labels[2] { "external" } else { "auto" }))).style(ui::selector),text(state).size(12)].spacing(8).align_y(Center))
            } else { Element::from(horizontal_space().height(0)) },
            checkbox(
                if c.board.is_some() {
                    t(
                        "Link sampled digital GPIO to this board",
                        "Vincular GPIO digital muestreado con esta placa",
                    )
                } else if pico {
                    t(
                        "Link GPIO to logic levels (GP0, GP19…)",
                        "Vincular GPIO con niveles lógicos (GP0, GP19…)",
                    )
                } else {
                    t(
                        "Link GPIO to schematic logic levels (PB5, D13…)",
                        "Vincular GPIO con niveles lógicos del esquema (PB5, D13…)",
                    )
                },
                c.linked
            )
            .style(ui::check_style)
            .on_toggle(|on| event(Action::Link(on))),
            text(
                if c.waiting {
                    t("Firmware armed; waiting for a powered board with reset released.", "Firmware preparado; en espera de alimentación y liberación de reset.")
                } else if c.linked && c.board.is_some() && c.board_index(a).is_none() {
                    t(
                        "Board not present on this sheet. GPIO disconnected.",
                        "La placa no está en esta hoja. GPIO desconectado.",
                    )
                } else if c.linked && run && a.paused {
                    t(
                        "GPIO paused. Start simulation in the schematic.",
                        "GPIO en pausa. Inicia la simulación en el esquema.",
                    )
                } else if c.linked && run {
                    t(
                        "GPIO active · sampled levels",
                        "GPIO activo · niveles muestreados",
                    )
                } else if c.board.is_some() {
                    t(
                        "DC board supply and reset govern linked digital GPIO. ADC/PWM exchange is not enabled here.",
                        "La alimentación CC y el reset gobiernan el GPIO digital vinculado. Este monitor no intercambia ADC/PWM.",
                    )
                } else if !pico {
                    t(
                        "Optional external AVR helper. No physical USB or USB CDC.",
                        "Simulador AVR externo opcional. No usa USB físico ni USB CDC.",
                    )
                } else {
                    t(
                        "Python compatibility runner. Not ARM, UF2 or Pico 2 emulation.",
                        "Compatibilidad en Python. No emula ARM, UF2 ni Pico 2.",
                    )
                }
            )
            .size(12)
            .color(MUTED),
            pick_list(names, Some(selected), |v| event(Action::Port(
                if v == pico::USB {
                    0
                } else {
                    PORTS.iter().position(|&p| p == v).unwrap_or(1)
                }
            )))
            .style(ui::selector)
            .width(Fill)
            .text_size(13),
            container(scrollable(text(log).font(iced::Font::MONOSPACE).size(13)).anchor_bottom())
                .padding(6)
                .height(Fill)
                .width(Fill)
                .style(|_| container::Style::default().background(INK)),
            row![
                text_input("", &self.fields["line"])
                    .style(field_style)
                    .padding(6)
                    .size(13)
                    .on_input(|v| msg(Event::Edit("line", v)))
                    .on_submit_maybe(run.then_some(event(Action::Send))),
                if pico {
                    Element::from(horizontal_space().width(0))
                } else {
                    Element::from(
                        checkbox("LF", c.lf)
                            .style(ui::check_style)
                            .on_toggle(|v| event(Action::Lf(v))),
                    )
                },
                action(t("Send", "Enviar"), event(Action::Send))
                    .on_press_maybe(run.then_some(event(Action::Send)))
            ]
            .spacing(8)
            .align_y(Center),
            row![
                text(status)
                    .color(if status_ok { MUTED } else { RED })
                    .size(12)
                    .width(Fill),
                action(t("Copy log", "Copiar registro"), event(Action::CopyLog))
                    .on_press_maybe(has_log.then_some(event(Action::CopyLog))),
                action(
                    if run {
                        t("Stop and close", "Detener y cerrar")
                    } else {
                        t("Close", "Cerrar")
                    },
                    msg(Event::Cancel)
                )
            ]
            .align_y(Center)
        ]
        .spacing(7)
        .into()
    }
}

#[test]
fn firmware_validation() {
    assert_eq!(
        flash(
            include_str!("../../../examples/mcu-simulation/avr_echo_328p.hex"),
            CHIPS[0]
        )
        .unwrap()
        .len(),
        16
    );
    assert!(flash(":01000000ff00\n:00000001FF", CHIPS[0]).is_ok());
    for invalid in [
        ":01000000ff01\n:00000001FF",
        ":01000000ff00",
        ":00000001FF",
        ":01800000ff80\n:00000001ff",
    ] {
        assert!(flash(invalid, CHIPS[0]).is_err());
    }
}
#[test]
#[ignore = "Uses the optional local simavr process"]
fn uart_echo_with_real_avr_instructions() {
    // Set UBRR0L=103 and enable RX/TX, wait for RXC0, copy UDR0 back to UDR0.
    let data =
        ":1e00000007e60093c40008e10093c1000091c00007fffccf0091c6000093c600f7cfc9\n:00000001ff";
    let (s, _events) = Session::start(CHIPS[0], data, None).unwrap();
    let bytes = "NODALAB\n".as_bytes();
    s.send(0, bytes).unwrap();
    let start = Instant::now();
    while s.buffers.lock().unwrap().tx[0].len() < bytes.len()
        && start.elapsed() < Duration::from_secs(3)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let b = s.buffers.lock().unwrap();
    assert_eq!(
        b.tx[0].iter().copied().collect::<Vec<_>>(),
        bytes,
        "{}",
        b.status
    );
}

#[test]
fn gpio_overlay_only_drives_outputs_and_never_edits_a_sheet() {
    let mut app = App::new();
    app.load(
        json!({"components":[
        {"type":"LOGIC_STATE","name":"PB5","value":0,"x":0},
        {"type":"LOGIC_STATE","name":"LS2","node1":"PB0","value":1,"x":200},
        {"type":"R","name":"PB3","value":1000,"x":400}
    ],"wires":[]}),
        "gpio.csin".into(),
    );
    let original = app.doc.clone();
    let ports = Ports::from([port_snapshot("P B 40 32").unwrap()]);
    let (outputs, inputs) = gpio_bindings(app.sheet(), &ports, "atmega328p");
    assert_eq!(inputs.get(&(b'B', 0)), Some(&true));
    app.avr_levels = outputs;
    assert_eq!(app.avr_levels, vec![(0, true)]);
    assert_eq!(parts(sheet(&app.simulation_doc(), app.idx))[0]["value"], 1);
    assert_eq!(app.doc, original);
    app.sync_gpio();
    assert_eq!(app.simulation_doc(), original);
    for bad in ["P A 256 0", "P B 0", "P BC 1 1", "P X -1 2", "P A 0 0 1"] {
        assert!(port_snapshot(bad).is_err());
    }
}
#[test]
#[ignore = "Uses optional local simavr process"]
fn gpio_with_real_avr_instructions() {
    // SBI DDRB,5; SBI PORTB,5; RJMP .
    let (s, _events) =
        Session::start(CHIPS[0], ":06000000259a2d9affcfa6\n:00000001ff", None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let b = s.buffers.lock().unwrap();
        if b.ports
            .get(&b'B')
            .is_some_and(|(ddr, pins)| ddr & pins & 32 != 0)
        {
            break;
        }
        assert!(
            !b.finished && Instant::now() < deadline,
            "{:?} {}",
            b.ports,
            b.status
        );
        drop(b);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "Uses optional local simavr process"]
fn gpio_roundtrip_real_avr_instructions() {
    // PB5 output mirrors PINB0. Execute the branch in the AVR helper.
    let (session, _events) = Session::start(
        CHIPS[0],
        ":0e000000259a189b02c02d9afccf2d98facf9e\n:00000001ff",
        None,
    )
    .unwrap();
    let mut app = App::new();
    app.load(
        json!({"components":[
        {"type":"LOGIC_STATE","node1":"D8","value":1,"name":"INPUT","x":0},
        {"type":"LOGIC_STATE","node1":"D13","value":0,"name":"OUTPUT","x":200},
        {"type":"NOT","node1":"INV","node2":"D13","name":"INV","x":400}
    ],"wires":[]}),
        "test.csin".into(),
    );
    app.paused = false;
    let mut d = Dialog::new(&app, window::Id::unique(), Kind::Serial);
    d.serial.session = Some(session);
    d.serial.linked = true;
    app.dialog = Some(d);
    for value in [true, false, true] {
        sheet_mut(Arc::make_mut(&mut app.doc), 0)["components"][0]["value"] =
            json!(u8::from(value));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            app.sync_gpio();
            if app.avr_levels == [(1, value)] {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "PB5 did not follow PB0: {:?}",
                app.avr_levels
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let report = app.operating_point().unwrap();
        assert_eq!(report.rows[0][2].volts[0], f64::from(u8::from(!value)));
        assert_eq!(app.sheet()["components"][1]["value"], 0);
    }
    app.dialog = None;
    app.sync_gpio();
    assert!(app.avr_levels.is_empty());
}

#[test]
fn serial_window_does_not_capture_schematic_run_or_logic_toggles() {
    let mut app = App::new();
    app.load(
        json!({"components":[{"type":"LOGIC_STATE","name":"PB0","x":0,"value":0}],"wires":[]}),
        "serial.csin".into(),
    );
    let _ = app.update(Msg::Show(Kind::Serial));
    assert!(app.paused);
    let _ = app.update(Msg::Toggle);
    assert!(!app.paused);
    let _ = app.update(Msg::Activate(0));
    assert_eq!(value(&parts(app.sheet())[0]), 1.);
    let _ = app.update(Msg::Toggle);
    assert!(app.paused && app.dialog.as_ref().is_some_and(Dialog::is_serial));
}

#[test]
fn header_aliases_follow_the_selected_microcontroller() {
    assert_eq!(board_pin("atmega328p", "D13"), Some("PB5"));
    assert_eq!(board_pin("atmega328p", "D8"), Some("PB0"));
    assert_eq!(board_pin("atmega2560", "D13"), Some("PB7"));
    assert_eq!(board_pin("atmega32u4", "A0"), Some("PF7"));
    assert_eq!(board_pin("atmega328p", "D100"), None);
}

impl Console {
    pub(super) fn origin(&mut self, a: &App) {
        self.sheet = a.idx;
    }
    pub(super) fn bind(&mut self, a: &App, i: usize) {
        self.origin(a);
        self.board = Some(BoardLink {
            index: i,
            reference: name(&parts(a.sheet())[i]).into(),
            chip: boards::chip(&parts(a.sheet())[i])
                .unwrap_or_default()
                .into(),
        });
        self.linked = true;
    }
    pub(super) fn board_reference(&self) -> Option<&str> {
        Some(&self.board.as_ref()?.reference)
    }
    fn board_index(&self, a: &App) -> Option<usize> {
        let b = self.board.as_ref()?;
        let current = parts(a.sheet()).get(b.index)?;
        (self.sheet == a.idx
            && name(current) == b.reference
            && boards::chip(current) == Some(b.chip.as_str()))
        .then_some(b.index)
    }
    fn power<'a>(&self, a: &'a App) -> Option<&'a boards::PowerReading> {
        let i = self.board_index(a)?;
        let r = a.report.as_ref()?;
        if !matches!(r.mode, Analysis::Dc | Analysis::Transient(_)) {
            return None;
        }
        r.rows.last()?.get(i)?.board_power.as_ref()
    }
    fn launch_armed(&mut self, id: window::Id) -> Result<Task<Msg>, String> {
        let (session, updates) = self
            .armed
            .as_ref()
            .ok_or("Firmware no autorizado")?
            .launch()?;
        self.session = Some(session);
        self.waiting = false;
        Ok(Task::run(updates, move |_| event(Action::Refresh(id))))
    }
    fn archive_session(&mut self) {
        if let Some(session) = self.session.take() {
            self.archived = session.buffers.lock().unwrap().tx.clone();
        }
    }

    pub(super) fn change_supply(&self, a: &mut App, mode: &str) -> bool {
        let Some(i) = self.board_index(a) else {
            return false;
        };
        if !matches!(mode, "auto" | "usb" | "external")
            || parts(a.sheet())[i]["external_definition"]["supply_mode"] == mode
        {
            return false;
        }
        a.checkpoint();
        sheet_mut(Arc::make_mut(&mut a.doc), a.idx)["components"][i]["external_definition"]["supply_mode"] =
            json!(mode);
        true
    }
    fn reload_pico(&mut self) {
        self.pico_status = preferences::installed_packages().pico(preferences::python().is_ok());
    }
    fn running(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| !s.buffers.lock().unwrap().finished)
    }
    fn snapshot(&self) -> (String, String, bool) {
        let decode = |bytes: &VecDeque<u8>| {
            let view = bytes.iter().copied().collect::<Vec<_>>();
            String::from_utf8_lossy(&view).into_owned()
        };
        if let Some(session) = &self.session {
            let b = session.buffers.lock().unwrap();
            (decode(&b.tx[self.port]), b.status.clone(), !b.finished)
        } else {
            (decode(&self.archived[self.port]), String::new(), false)
        }
    }
    fn stop(&mut self) {
        self.archive_session();
        self.armed = None;
        self.waiting = false;
        self.manual_stop = true;
    }
    pub(super) fn reset_chip(&mut self) {
        self.stop();
        self.archived = Default::default();
        self.manual_stop = false;
        self.path = None;
        self.board = None;
        self.linked = false;
        self.port = 0;
    }
}
