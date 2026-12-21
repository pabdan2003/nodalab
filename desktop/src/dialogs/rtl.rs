//! A bounded, data-only interpreter for clocked register wiring, plus opt-in Icarus.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
mod firmware;
struct Backend {
    // Stop vvp before dropping its temporary working directory.
    runner: nodalab_engine::desktop::RtlBridge,
    _work: tempfile::TempDir,
}
use super::*;
use iced::widget::column;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone)]
struct Clock {
    name: String,
    half: u64,
    next: u64,
    high: bool,
}
#[derive(Clone)]
enum Origin {
    Net(String),
    Stored(String),
    Literal(Option<bool>),
}
#[derive(Clone, Copy)]
enum BitOp {
    And,
    Xor,
    Or,
}
#[derive(Clone)]
enum Lane {
    Bit(Origin),
    Not(Box<Self>),
    Binary(BitOp, Box<Self>, Box<Self>),
}
impl Lane {
    fn eval(
        &self,
        input: &impl Fn(&str) -> Option<bool>,
        stored: &BTreeMap<String, Option<bool>>,
    ) -> Option<bool> {
        match self {
            Self::Bit(Origin::Net(name)) => input(name),
            Self::Bit(Origin::Stored(name)) => stored[name],
            Self::Bit(Origin::Literal(value)) => *value,
            Self::Not(x) => x.eval(input, stored).map(|b| !b),
            Self::Binary(op, a, b) => {
                let a = a.eval(input, stored);
                let b = b.eval(input, stored);
                // As in Verilog, 0 & X is 0 and 1 | X is 1.
                match (op, a, b) {
                    (BitOp::And, Some(false), _) | (BitOp::And, _, Some(false)) => Some(false),
                    (BitOp::Or, Some(true), _) | (BitOp::Or, _, Some(true)) => Some(true),
                    (_, Some(a), Some(b)) => Some(match op {
                        BitOp::And => a & b,
                        BitOp::Or => a | b,
                        BitOp::Xor => a ^ b,
                    }),
                    _ => None,
                }
            }
        }
    }
}
#[derive(Clone)]
struct Register {
    clock: usize,
    // The optional external backend provides its own outputs.
    lane: Option<Lane>,
    output: String,
    rising: bool,
    bit: Option<bool>,
    high_z: bool,
}
#[derive(Default, Clone)]
pub(super) struct Session {
    backend: Option<Arc<Mutex<Backend>>>,
    clocks: Vec<Clock>,
    registers: Vec<Register>,
    inputs: BTreeSet<String>,
    voltage: f64,
    threshold: f64,
    log: VecDeque<String>,
    top: String,
    ports: BTreeMap<String, String>,
    sampled_inputs: Vec<char>,
    samples: VecDeque<(u64, Vec<char>)>,
    last_edges: Vec<String>,
    cycle: u64,
    per_edge: bool,
    firmware_ref: Option<String>,
    runner: Option<Arc<Mutex<firmware::Runner>>>,
    gpio: firmware::Ports,
    restart_required: bool,
}
fn read(path: &Path) -> Result<String, String> {
    use std::io::Read;
    if !path.is_file() {
        return Err("Archivo RTL inválido".into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(262145).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    if text.len() > 262144 {
        return Err("Archivo RTL mayor de 256 KiB".into());
    }
    Ok(text)
}
fn ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
// The native grammar deliberately does not evaluate arbitrary HDL. It accepts
// bit/word transfers, lane selection, inversion, bitwise logic and concatenation.
// Words are little-endian here, matching the JSON nets convention.
fn term<'a>(
    it: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
    signals: &BTreeMap<&str, Vec<Origin>>,
    depth: u8,
) -> Result<Vec<Lane>, String> {
    if depth >= 16 {
        return Err("Expresión RTL demasiado anidada".into());
    }
    let name = it.next().ok_or("Falta el dato del registro")?;
    if name == "~" {
        return Ok(term(it, signals, depth + 1)?
            .into_iter()
            .map(|a| Lane::Not(Box::new(a)))
            .collect());
    }
    if name == "(" {
        let lanes = expression(it, signals, depth + 1, 0)?;
        if it.next() != Some(")") {
            return Err("Paréntesis RTL incompletos".into());
        }
        return Ok(lanes);
    }
    if name == "{" {
        // HDL writes the most significant group first.
        let mut groups = vec![];
        let mut width = 0;
        loop {
            let bits = expression(it, signals, depth + 1, 0)?;
            width += bits.len();
            if width > 32 {
                return Err("Concatenación mayor de 32 bits".into());
            }
            groups.push(bits);
            match it.next() {
                Some("}") => break,
                Some(",") => (),
                _ => return Err("Concatenación RTL inválida".into()),
            }
        }
        return Ok(groups.into_iter().rev().flatten().collect());
    }
    let literal = match name {
        "1'b0" | "1'B0" => Some(Some(false)),
        "1'b1" | "1'B1" => Some(Some(true)),
        "1'bx" | "1'bX" | "1'Bx" | "1'BX" => Some(None),
        _ => None,
    };
    let word = if let Some(bit) = literal {
        vec![Origin::Literal(bit)]
    } else {
        let word = signals
            .get(name)
            .ok_or("Dato RTL no declarado o expresión no admitida")?;
        if it.next_if_eq(&"[").is_some() {
            let pos = it
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or("Índice de bit inválido")?;
            if it.next() != Some("]") {
                return Err("Índice RTL incompleto".into());
            }
            vec![word.get(pos).ok_or("Índice fuera del vector RTL")?.clone()]
        } else {
            word.clone()
        }
    };
    Ok(word.into_iter().map(Lane::Bit).collect())
}
fn expression<'a>(
    it: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
    signals: &BTreeMap<&str, Vec<Origin>>,
    depth: u8,
    min_precedence: u8,
) -> Result<Vec<Lane>, String> {
    let mut left = term(it, signals, depth + 1)?;
    let mut ops = 0;
    loop {
        let (op, p) = match it.peek().copied() {
            Some("&") => (BitOp::And, 3),
            Some("^") => (BitOp::Xor, 2),
            Some("|") => (BitOp::Or, 1),
            _ => break,
        };
        if p < min_precedence {
            break;
        }
        ops += 1;
        if ops > 16 {
            return Err("Expresión RTL demasiado extensa".into());
        }
        it.next();
        let right = expression(it, signals, depth + 1, p + 1)?;
        if left.len() != right.len() {
            return Err("Operación RTL con anchos distintos".into());
        }
        left = left
            .into_iter()
            .zip(right)
            .map(|(a, b)| Lane::Binary(op, Box::new(a), Box::new(b)))
            .collect();
    }
    Ok(left)
}
fn ground(net: &str) -> bool {
    net == "0" || net.eq_ignore_ascii_case("gnd")
}
impl Session {
    fn port_labels(project: &Value) -> BTreeMap<String, String> {
        let mut labels = BTreeMap::new();
        for port in list(project, "ports") {
            let name = string(port, "name");
            let nets = list(port, "nets");
            for (i, net) in nets.iter().enumerate() {
                if let Some(net) = net.as_str() {
                    let label = if nets.len() > 1 {
                        format!("{name}[{i}]")
                    } else {
                        name.into()
                    };
                    labels
                        .entry(net.to_owned())
                        .and_modify(|s: &mut String| {
                            s.push_str(", ");
                            s.push_str(&label);
                        })
                        .or_insert(label);
                }
            }
        }
        labels
    }

    fn compile(path: &Path) -> Result<Self, String> {
        let mut p: Value = serde_json::from_str(&read(path)?).map_err(|e| e.to_string())?;
        if !p.is_object() {
            return Err("Proyecto RTL inválido".into());
        }
        let firmware_ref = Self::board_ref(&p)?;
        let root = path
            .parent()
            .ok_or("Ruta inválida")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        for key in ["sources", "includes"] {
            if key == "includes" && p.get(key).is_none() {
                continue;
            }
            for val in p[key].as_array_mut().ok_or("Lista RTL inválida")? {
                let local = val.as_str().ok_or("Ruta RTL inválida")?;
                let child = root.join(local).canonicalize().map_err(|e| e.to_string())?;
                if !child.starts_with(&root)
                    || if key == "sources" {
                        !child.is_file()
                            || !matches!(
                                child.extension().and_then(|s| s.to_str()),
                                Some("v" | "sv")
                            )
                    } else {
                        !child.is_dir()
                    }
                {
                    return Err("Se requieren fuentes e inclusiones locales al proyecto".into());
                }
                *val = json!(child);
            }
        }
        // Never accept executable names or writable directories from a project.
        let work = tempfile::tempdir().map_err(|e| e.to_string())?;
        p["work"] = json!(work.path());
        for tool in ["iverilog", "vvp"] {
            let name = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
            let user = std::env::home_dir().map(|h| h.join(".nodalab/eda/icarus/bin"));
            let path = std::env::var_os("PATH").unwrap_or_default();
            let file = user
                .into_iter()
                .chain(std::env::split_paths(&path))
                .filter(|d| d.is_absolute())
                .map(|d| d.join(&name))
                .find(|p| p.is_file())
                .ok_or_else(|| format!("Instala Icarus Verilog · {tool}"))?;
            p[tool] = json!(file);
        }
        let mut result = Self {
            ports: Self::port_labels(&p),
            top: string(&p, "top").into(),
            voltage: num(&p, "voltage", 3.3),
            per_edge: !list(&p, "clocks").is_empty(),
            firmware_ref,
            ..Default::default()
        };
        p["voltage"] = json!(result.voltage);
        if p.get("threshold").is_none() {
            p["threshold"] = json!(result.voltage / 2.);
        }
        result.threshold = num(&p, "threshold", result.voltage / 2.);
        for port in list(&p, "ports") {
            for val in list(port, "nets") {
                let net = val.as_str().ok_or("Red RTL inválida")?.to_owned();
                if port["direction"] == "input" {
                    result.inputs.insert(net);
                } else {
                    result.registers.push(Register {
                        output: net,
                        clock: 0,
                        lane: None,
                        rising: false,
                        bit: None,
                        high_z: false,
                    });
                }
            }
        }
        let runner = nodalab_engine::desktop::RtlBridge::open(&p.to_string())?;
        result.backend = Some(Arc::new(Mutex::new(Backend {
            runner,
            _work: work,
        })));
        Ok(result)
    }
    fn load(path: &Path) -> Result<Self, String> {
        let project: Value = serde_json::from_str(&read(path)?).map_err(|e| e.to_string())?;
        let [src] = list(&project, "sources") else {
            return Err("Se admite un archivo .sv o .v junto al proyecto".into());
        };
        let source = Path::new(src.as_str().unwrap_or(""));
        let dir = path
            .parent()
            .ok_or("Ruta inválida")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if source.file_name() != Some(source.as_os_str())
            || !matches!(
                source.extension().and_then(|s| s.to_str()),
                Some("v" | "sv")
            )
        {
            return Err("La fuente RTL debe estar junto al JSON".into());
        }
        let file = dir.join(source);
        if file.is_symlink() {
            return Err("Fuente RTL enlazada".into());
        }
        Self::parse(&project, &read(&file)?)
    }
    fn parse(p: &Value, source: &str) -> Result<Self, String> {
        let invalid = "El modo nativo admite transferencias de registros por flanco (1–32 bits); otras construcciones requieren Icarus";
        let firmware_ref = Self::board_ref(p)?;
        for key in ["threshold", "voltage", "half_period_ns"] {
            if p.get(key).is_some_and(|v| !v.is_number()) {
                return Err(format!("Valor RTL inválido · {key}"));
            }
        }
        if list(p, "ports").len() > 128 || list(p, "clocks").len() > 64 {
            return Err("Demasiados puertos o relojes".into());
        }
        let voltage = num(p, "voltage", 3.3);
        let mut session = Self {
            ports: Self::port_labels(p),
            top: string(p, "top").into(),
            voltage,
            threshold: num(p, "threshold", voltage / 2.),
            per_edge: p.get("clocks").is_some(),
            firmware_ref,
            ..Self::default()
        };
        if !(session.threshold > 0.
            && session.threshold < session.voltage
            && session.voltage <= 100.)
        {
            return Err("Tensión o umbral inválidos".into());
        }
        let mut ports = BTreeMap::new();
        let mut driven = BTreeSet::new();
        let mut outputs = BTreeMap::new();
        let mut signals = BTreeMap::new();
        for port in list(p, "ports") {
            let name = string(port, "name");
            let dir = string(port, "direction");
            let wires = list(port, "nets");
            if !ident(name)
                || !matches!(dir, "input" | "output")
                || !(1..=32).contains(&wires.len())
                || ports.insert(name, (dir, wires.len())).is_some()
            {
                return Err("Puerto RTL inválido o repetido".into());
            }
            let mut bits = vec![];
            let mut out = vec![];
            for wire in wires {
                let net = wire
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && s.len() <= 256)
                    .ok_or("Nombre de red RTL inválido")?;
                if dir == "input" {
                    session.inputs.insert(net.to_owned());
                    bits.push(Origin::Net(net.to_owned()));
                } else {
                    if ground(net) || !driven.insert(net) {
                        return Err("Red de salida a tierra o repetida".into());
                    }
                    bits.push(Origin::Stored(net.to_owned()));
                    out.push(net.to_owned());
                }
            }
            if dir == "output" {
                outputs.insert(name, out);
            }
            signals.insert(name, bits);
        }
        let mut clock = |name: &str, half: u64, first: u64| -> Result<(), String> {
            const TIMING_PS: std::ops::RangeInclusive<u64> = 1..=1_000_000_000_000;
            if !TIMING_PS.contains(&half)
                || !TIMING_PS.contains(&first)
                || !ident(name)
                || ports.contains_key(name)
            {
                return Err("Reloj inválido".into());
            }
            session.clocks.push(Clock {
                name: name.into(),
                half,
                next: first,
                high: false,
            });
            Ok(())
        };
        if session.per_edge {
            if p.get("clock").is_some() {
                return Err("Elige clock o clocks".into());
            }
            for c in list(p, "clocks") {
                let half = c["half_period_ps"]
                    .as_u64()
                    .ok_or("Semiperiodo RTL inválido")?;
                let first = c
                    .get("first_edge_ps")
                    .map(|n| n.as_u64().ok_or("Primer flanco RTL inválido"))
                    .transpose()?
                    .unwrap_or(half);
                clock(string(c, "port"), half, first)?;
            }
        } else {
            let half = num(p, "half_period_ns", 0.) * 1000.;
            if half.fract() != 0. || half <= 0. {
                return Err("Periodo inválido".into());
            }
            clock(string(p, "clock"), half as u64, half as u64)?;
        }
        for c in &session.clocks {
            if ports.insert(&c.name, ("input", 1)).is_some() {
                return Err("Reloj duplicado".into());
            }
        }
        // Keep punctuation as tokens, including compact syntax q<=d.
        let mut tokens = Vec::new();
        for part in source.lines() {
            for chunk in part.split("//").next().unwrap_or("").split_whitespace() {
                let mut start = 0;
                for (i, c) in chunk.char_indices() {
                    if "(),;@<=~[]:{}&^|".contains(c) {
                        if start < i {
                            tokens.push(&chunk[start..i]);
                        }
                        tokens.push(&chunk[i..i + 1]);
                        start = i + 1;
                    }
                }
                if start < chunk.len() {
                    tokens.push(&chunk[start..]);
                }
            }
        }
        let mut it = tokens.into_iter().peekable();
        let top = string(p, "top");
        if !ident(top)
            || it.next() != Some("module")
            || it.next() != Some(top)
            || it.next() != Some("(")
        {
            return Err(invalid.into());
        }
        let mut declaration = None;
        loop {
            if matches!(it.peek().copied(), Some("input" | "output")) {
                let dir = it.next().unwrap();
                match (dir, it.peek().copied()) {
                    ("input", Some("logic" | "wire" | "reg"))
                    | ("output", Some("logic" | "reg")) => {
                        it.next();
                    }
                    ("input", _) => (),
                    _ => return Err(invalid.into()),
                }
                let width = if it.next_if_eq(&"[").is_some() {
                    let high = it
                        .next()
                        .and_then(|n| n.parse::<usize>().ok())
                        .filter(|&n| n < 32)
                        .ok_or(invalid)?;
                    if it.next() != Some(":") || it.next() != Some("0") || it.next() != Some("]") {
                        return Err("Se admite el orden de bits [N:0]".into());
                    }
                    high + 1
                } else {
                    1
                };
                declaration = Some((dir, width));
            }
            if declaration.is_none() || ports.remove(it.next().ok_or(invalid)?) != declaration {
                return Err("Sentido o ancho de puertos distinto del proyecto".into());
            }
            match it.next() {
                Some(")") => break,
                Some(",") => (),
                _ => return Err(invalid.into()),
            }
        }
        if !ports.is_empty() || it.next() != Some(";") {
            return Err(invalid.into());
        }
        loop {
            match it.next() {
                Some("endmodule") => break,
                Some("always_ff" | "always") => (),
                _ => return Err(invalid.into()),
            }
            if it.next() != Some("@") || it.next() != Some("(") {
                return Err(invalid.into());
            }
            let rising = match it.next() {
                Some("posedge") => true,
                Some("negedge") => false,
                _ => return Err(invalid.into()),
            };
            let clk = it.next().ok_or(invalid)?;
            let clock = session
                .clocks
                .iter()
                .position(|c| c.name == clk)
                .ok_or(invalid)?;
            if it.next() != Some(")") {
                return Err(invalid.into());
            }
            let block = it.next_if_eq(&"begin").is_some();
            loop {
                let word = outputs.remove(it.next().ok_or(invalid)?).ok_or(invalid)?;
                if it.next() != Some("<") || it.next() != Some("=") {
                    return Err(invalid.into());
                }
                let value = expression(&mut it, &signals, 0, 0)?;
                if value.len() != word.len() || it.next() != Some(";") {
                    return Err(invalid.into());
                }
                for (output, lane) in word.into_iter().zip(value) {
                    session.registers.push(Register {
                        clock,
                        lane: Some(lane),
                        output,
                        rising,
                        bit: None,
                        high_z: false,
                    });
                }
                if !block || it.next_if_eq(&"end").is_some() {
                    break;
                }
            }
        }
        if it.next().is_some() || !outputs.is_empty() || session.registers.is_empty() {
            return Err(invalid.into());
        }
        Ok(session)
    }
    fn board_ref(p: &Value) -> Result<Option<String>, String> {
        if p["firmware"].is_null() {
            return Ok(None);
        }
        p["firmware"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 128)
            .map(|s| Some(s.to_owned()))
            .ok_or("Referencia de placa AVR inválida".into())
    }

    fn open_firmware(&mut self, sheet: &Value, path: &Path) -> Result<(), String> {
        let name = self
            .firmware_ref
            .as_deref()
            .ok_or("El proyecto RTL no indica una placa AVR")?;
        if self.cycle > 0 || self.runner.is_some() || self.restart_required {
            return Err("Vuelve a cargar el proyecto antes de cambiar el firmware".into());
        }
        let work = Wiring::new(sheet, self)?;
        let board = work
            .board
            .as_ref()
            .ok_or_else(|| format!("No se encontró la placa {name}"))?;
        // Confirm that its rails and connections solve first. No child is
        // started for a wrong, unpowered or unsupported schematic.
        let before = work.solve(self)?;
        board.supply(&before)?;
        self.runner = Some(Arc::new(Mutex::new(firmware::Runner::open(board, path)?)));
        Ok(())
    }

    fn next_edge(&self) -> Result<u64, String> {
        if let Some(backend) = &self.backend {
            return backend
                .lock()
                .map_err(|_| "Error de sesión Icarus")?
                .runner
                .next_edge()
                .ok_or("Icarus no tiene un flanco pendiente".into());
        }
        self.clocks
            .iter()
            .map(|c| c.next)
            .min()
            .ok_or("Falta reloj".into())
    }

    fn advance(&mut self, before: &Sample, full_cycle: bool) -> Result<u64, String> {
        self.sampled_inputs = self
            .inputs
            .iter()
            .map(|net| match before.named.get(net) {
                Some(v) if *v >= self.threshold => '1',
                Some(v) if v.is_finite() => '0',
                _ => 'X',
            })
            .collect();
        self.last_edges.clear();
        if let Some(handle) = &self.backend {
            let mut backend = handle.lock().map_err(|_| "Error de sesión Icarus")?;
            let v = backend
                .runner
                .advance(&json!(before.named).to_string(), full_cycle)?;
            if !full_cycle {
                self.last_edges.extend(list(&v, "changes").iter().map(|c| {
                    format!(
                        "{} {}",
                        string(c, "port"),
                        if c["high"] == true { "↑" } else { "↓" }
                    )
                }));
            }
            let time = v["time_ps"].as_u64().ok_or("Tiempo RTL inválido")?;
            for reg in &mut self.registers {
                let bit = &v["logic"][&reg.output];
                reg.high_z = bit == "Z";
                reg.bit = match bit.as_str() {
                    Some("1") => Some(true),
                    Some("0") => Some(false),
                    _ => None,
                };
            }
            return Ok(time);
        }
        let mut time = 0;
        for _ in 0..if full_cycle { 2 } else { 1 } {
            time = self.next_edge()?;
            if time >= (1 << 53) {
                return Err("Tiempo RTL fuera de rango".into());
            }
            // One snapshot for every nonblocking assignment on a shared edge.
            let old: BTreeMap<_, _> = self
                .registers
                .iter()
                .map(|r| (r.output.clone(), r.bit))
                .collect();
            for (i, c) in self
                .clocks
                .iter_mut()
                .enumerate()
                .filter(|(_, c)| c.next == time)
            {
                c.high = !c.high;
                if !full_cycle {
                    self.last_edges
                        .push(format!("{} {}", c.name, if c.high { "↑" } else { "↓" }));
                }
                c.next += c.half;
                for reg in self
                    .registers
                    .iter_mut()
                    .filter(|r| r.clock == i && r.rising == c.high)
                {
                    let lane = reg.lane.as_ref().ok_or("Registro nativo inválido")?;
                    reg.bit = lane.eval(
                        &|name| before.named.get(name).map(|v| *v >= self.threshold),
                        &old,
                    );
                }
            }
        }
        Ok(time)
    }

    fn record(&mut self, time: u64, after: &Sample) {
        self.cycle += 1;
        let mut line = format!("{} · {} ps", self.cycle, time);
        let mut bits = self.sampled_inputs.clone();
        for r in &self.registers {
            let logic = match r.bit {
                None if r.high_z => "Z",
                None => "X",
                Some(true) => "1",
                Some(false) => "0",
            };
            bits.push(logic.as_bytes()[0] as char);
            line.push_str(&format!("   {} = {}", r.output, logic));
            if let Some(v) = after.named.get(&r.output) {
                line.push_str(&format!(" ({v:.3} V)"));
            }
        }
        if !self.last_edges.is_empty() {
            line.push_str("   ");
            line.push_str(&self.last_edges.join(", "));
        }
        if self.samples.len() >= 24 {
            self.samples.pop_front();
        }
        self.samples.push_back((time, bits));
        self.push_line(line);
    }

    // Discrete observations only. Different clocks need not be evenly spaced.
    fn timing(&self, en: bool) -> Element<'_, Msg> {
        let mut rows = Column::new().spacing(3);
        let monospace = |label: String| text(label).font(iced::Font::MONOSPACE).size(12);
        let mut names = column![monospace(format!(
            "{} · ps",
            if en { "Time" } else { "Tiempo" }
        ))]
        .spacing(4);
        let mut columns = row![].spacing(14);
        for (time, bits) in self.samples.iter().rev() {
            let mut col = column![monospace(time.to_string()).color(WHITE)]
                .align_x(iced::Alignment::Center)
                .spacing(4);
            for &bit in bits {
                let color = match bit {
                    '1' => rgb(0x60dfb9),
                    '0' => rgb(0x93caff),
                    _ => rgb(0xf9bf64),
                };
                col = col.push(monospace(bit.to_string()).color(color));
            }
            columns = columns.push(col);
        }
        for (port, net) in self
            .inputs
            .iter()
            .map(|v| ("IN ", v))
            .chain(self.registers.iter().map(|r| ("OUT", &r.output)))
        {
            let pin = self.ports.get(net).map_or("?", String::as_str);
            let label = if port == "OUT" {
                format!("OUT  {pin} → {net}")
            } else {
                format!("IN   {net} → {pin}")
            };
            names = names.push(monospace(label));
        }
        rows = rows.push(row![names, columns].spacing(20));
        let view = iced::widget::scrollable(rows)
            .direction(iced::widget::scrollable::Direction::Both {
                vertical: Default::default(),
                horizontal: Default::default(),
            })
            .height(Fill);
        container(view)
            .padding(9)
            .width(Fill)
            .style(|_| container::Style::default().background(INK).color(WHITE))
            .into()
    }

    fn push_line(&mut self, line: String) {
        if self.log.len() >= 500 {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    fn step_inner(
        &mut self,
        wiring: Wiring,
        mut state: Sample,
        progressed: &mut bool,
    ) -> Result<Report, String> {
        if let Some(board) = &wiring.board {
            let signals = board.signals(&state, &self.gpio)?;
            let (cycles, tick, snapshot) = {
                let mut r = self
                    .runner
                    .as_ref()
                    .ok_or("Selecciona un archivo Intel HEX")?
                    .lock()
                    .map_err(|_| "Error de sesión AVR")?;
                if r.hz != board.hz || r.chip != board.chip {
                    return Err("Cambió la placa del esquema; vuelve a cargar el proyecto".into());
                }
                *progressed = true;
                r.step(signals)?
            };
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut edges = 0;
            while self.next_edge()? < tick {
                edges += 1;
                if edges > 4096 || Instant::now() > deadline {
                    return Err("Demasiados flancos RTL en una instrucción AVR".into());
                }
                let time = self.advance(&state, false)?;
                state = wiring.solve(self)?;
                board.supply(&state)?;
                self.record(time, &state);
            }
            // The newly accepted AVR GPIO takes effect before any RTL edge
            // exactly at this instruction's ending timestamp.
            self.gpio = snapshot;
            state = wiring.solve(self)?;
            board.supply(&state)?;
            if self.next_edge()? == tick {
                let time = self.advance(&state, false)?;
                state = wiring.solve(self)?;
                board.supply(&state)?;
                self.record(time, &state);
            }
            self.push_line(format!("AVR · {tick} ps · {cycles} cycles"));
        } else {
            *progressed = true;
            let time = self.advance(&state, !self.per_edge)?;
            state = wiring.solve(self)?;
            self.record(time, &state);
        }
        Ok(state.report)
    }

    pub(super) fn step(&mut self, sheet: &Value) -> Result<Report, String> {
        if self.restart_required {
            return Err("Vuelve a cargar el proyecto RTL".into());
        }
        let wiring = Wiring::new(sheet, self)?;
        let before = wiring.solve(self)?;
        if let Some(board) = &wiring.board
            && let Err(why) = board.supply(&before)
        {
            // Pre-step power loss / RESET is just as real as a change caused
            // by an HDL edge. Never resume the old firmware's registers/PC.
            if self.runner.is_some() {
                self.invalidate();
            }
            return Err(why);
        }
        let mut next = self.clone();
        let mut progressed = false;
        match next.step_inner(wiring, before, &mut progressed) {
            Ok(report) => {
                *self = next;
                Ok(report)
            }
            Err(e) => {
                if progressed && (self.backend.is_some() || self.runner.is_some()) {
                    // A process-level instruction cannot be undone. Close
                    // both processes rather than continuing with split clocks.
                    self.invalidate();
                }
                Err(e)
            }
        }
    }
    fn invalidate(&mut self) {
        self.restart_required = true;
        self.backend = None;
        self.runner = None;
        self.gpio.clear();
    }
}

#[derive(Clone)]
struct Stamps {
    components: Vec<Value>,
    pins: Vec<Vec<isize>>,
    next: isize,
}
impl Stamps {
    fn resistor(&mut self, a: isize, b: isize, ohms: f64) {
        if a != b {
            self.append("R", ohms, vec![a, b]);
        }
    }
    fn append(&mut self, ty: &str, value: f64, pins: Vec<isize>) {
        self.components
            .push(json!({"type":ty,"name":format!("__RTL{}",self.components.len()),"value":value}));
        self.pins.push(pins);
    }
    fn drive(&mut self, node: isize, voltage: f64, ohms: f64) {
        let internal = self.next;
        self.next += 1;
        self.append("V", voltage, vec![-1, internal]);
        self.resistor(internal, node, ohms);
    }
}
struct Wiring {
    stamps: Stamps,
    names: BTreeMap<String, isize>,
    board: Option<firmware::Board>,
}
struct Sample {
    report: Report,
    volts: BTreeMap<isize, f64>,
    named: BTreeMap<String, f64>,
}
impl Wiring {
    fn new(sheet: &Value, session: &Session) -> Result<Self, String> {
        if parts(sheet).iter().any(|c| {
            matches!(kind(c), "VAC" | "FGEN")
                || logic::converter(kind(c))
                || (kind(c) == "CLK" && c["clk_running"] == true)
        }) {
            return Err("La cosimulación RTL usa redes de continua, sin fuentes variables ni puentes analógicos-digitales".into());
        }
        let (count, pins) = extract(sheet, false)?;
        let board = session
            .firmware_ref
            .as_deref()
            .map(|name| firmware::Board::new(sheet, &pins, name))
            .transpose()?;
        let mut names = BTreeMap::new();
        let mut by_name = BTreeMap::new();
        for (c, pins) in parts(sheet).iter().zip(&pins) {
            for (i, &id) in pins.iter().enumerate() {
                let label = match kind(c) {
                    "NET_LABEL_IN" | "NET_LABEL_OUT" => string(c, "sheet_label"),
                    "IC555" => c["timer_nodes"][i].as_str().unwrap_or(""),
                    "AND" | "OR" | "XOR" | "NAND" | "NOR" if i >= 3 => {
                        c["dig_input_nodes"][i - 3].as_str().unwrap_or("")
                    }
                    _ => string(c, &format!("node{}", i + 1)),
                }
                .trim();
                for alias in [
                    format!("{}__p{}", name(c), i + 1),
                    format!("net_{}__p{}", name(c), i + 1),
                    label.to_owned(),
                ] {
                    if !alias.is_empty() {
                        by_name
                            .entry(alias)
                            .and_modify(|old| {
                                if *old != Some(id) {
                                    *old = None;
                                }
                            })
                            .or_insert(Some(id));
                    }
                }
            }
        }
        for net in session
            .inputs
            .iter()
            .chain(session.registers.iter().map(|r| &r.output))
        {
            let id = if ground(net) {
                -1
            } else {
                by_name
                    .get(net)
                    .ok_or_else(|| format!("Red ausente en la hoja · {net}"))?
                    .ok_or_else(|| format!("La red RTL {net} es ambigua"))?
            };
            names.insert(net.clone(), id);
        }
        for r in &session.registers {
            if names[&r.output] == -1 {
                return Err(format!("La salida RTL {} está a tierra", r.output));
            }
        }
        let components = parts(sheet).to_vec();
        for (i, c) in components.iter().enumerate() {
            if !c["external_definition"].is_null() && board.as_ref().is_none_or(|b| b.index != i) {
                return Err(format!(
                    "La placa {} no está vinculada a este paso RTL",
                    name(c)
                ));
            }
        }
        Ok(Self {
            stamps: Stamps {
                components,
                pins,
                next: count as isize,
            },
            names,
            board,
        })
    }
    fn solve(&self, session: &Session) -> Result<Sample, String> {
        let mut work = self.stamps.clone();
        if let Some(b) = &self.board {
            b.set_outputs(&mut work.components[b.index], &session.gpio);
        }
        for r in &session.registers {
            if let Some(bit) = r.bit {
                work.drive(
                    self.names[&r.output],
                    if bit { session.voltage } else { 0. },
                    1.,
                );
            }
        }
        let mut report = sim::run(
            &json!({"components":work.components,"connections":work.pins}),
            Analysis::Dc,
        )?;
        let mut volts = BTreeMap::from([(-1, 0.)]);
        for ((raw, solved), reading) in work
            .pins
            .iter()
            .zip(&report.nets)
            .zip(report.rows[0].iter())
        {
            for (i, (&node, &index)) in raw.iter().zip(solved).enumerate() {
                // OPEN (-2) is not ground. Read electrically resolved indexes
                // even on a board with more than eight pins.
                let v = reading.volts[i];
                if node >= 0 && index >= 0 && reading.measured(i) && v.is_finite() {
                    volts.entry(node).or_insert(if reading.logic {
                        v * session.voltage
                    } else {
                        v
                    });
                }
            }
        }
        let named = self
            .names
            .iter()
            .filter_map(|(name, node)| volts.get(node).map(|v| (name.clone(), *v)))
            .collect();
        let n = self.stamps.components.len();
        report.nets.truncate(n);
        report.rows[0] = Arc::from(&report.rows[0][..n]);
        Ok(Sample {
            report,
            named,
            volts,
        })
    }
}

impl Dialog {
    pub(super) fn can_load_rtl_firmware(&self) -> bool {
        self.rtl
            .as_ref()
            .is_some_and(|s| s.firmware_ref.is_some() && s.runner.is_none() && !s.restart_required)
    }
    pub(super) fn load_rtl_firmware(&mut self, sheet: &Value, path: &Path) -> Result<(), String> {
        self.rtl
            .as_mut()
            .ok_or("Abre un proyecto RTL primero")?
            .open_firmware(sheet, path)
    }
    pub(super) fn rtl_view<'a>(&'a self, a: &App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let rtl = self.rtl.as_ref();
        let board = rtl.and_then(|r| r.firmware_ref.as_deref());
        let enabled =
            rtl.is_some_and(|r| !r.restart_required && (board.is_none() || r.runner.is_some()));
        let label = if board.is_some() {
            t("Step AVR instruction", "Avanzar instrucción AVR")
        } else if rtl.is_some_and(|r| r.per_edge) {
            t("Advance to next clock edge", "Avanzar al próximo flanco")
        } else {
            t("Advance one clock cycle", "Avanzar un ciclo de reloj")
        };
        let lines = self
            .rtl
            .as_ref()
            .map(|r| r.log.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default();
        let adc_hint = board.map(|_| {
            text(t(
                "ADC conversion takes clock cycles; one advance executes one AVR instruction.",
                "El ADC tarda varios ciclos; cada avance ejecuta una sola instrucción AVR.",
            ))
            .size(12)
        });
        let firmware = board.map(|name| {
            let ready = rtl.is_some_and(|r| r.runner.is_some());
            let status = if rtl.is_some_and(|r| r.restart_required) {
                t(
                    "Reload the RTL project, then select the HEX again",
                    "Vuelve a cargar el proyecto RTL y selecciona el HEX otra vez",
                )
            } else if ready {
                t("Intel HEX attached", "Intel HEX vinculado")
            } else {
                t(
                    "Select an Intel HEX for the AVR",
                    "Selecciona el Intel HEX de la placa",
                )
            };
            row![
                text(format!("{name} · {status}")).size(13),
                horizontal_space(),
                choice(
                    t("Select HEX…", "Elegir HEX…"),
                    msg(Event::LoadRtlFirmware),
                    true
                )
                .on_press_maybe(
                    self.can_load_rtl_firmware()
                        .then(|| msg(Event::LoadRtlFirmware))
                ),
            ]
            .spacing(6)
        });
        column![
            text(if rtl.is_some_and(|s| s.backend.is_some()) {
                t(
                    "Icarus Verilog · DC operating point at each step",
                    "Icarus Verilog · punto de operación CC en cada paso",
                )
            } else {
                t(
                    "Native clocked registers (1–32 bits) · DC at each step",
                    "Registros nativos por flanco (1–32 bits) · CC en cada paso",
                )
            })
            .size(13),
            firmware.unwrap_or_else(|| row![]),
            rtl.map(|s| -> Element<'_, Msg> {
                text(format!(
                    "{}   ·   {}",
                    s.top,
                    t(
                        "Last samples, newest first",
                        "Últimas muestras, más reciente primero"
                    )
                ))
                .size(13)
                .into()
            })
            .unwrap_or_else(|| text(t(
                "Load a project and advance the clock to see the mapped nets.",
                "Abre un proyecto y avanza el reloj para ver las redes asignadas."
            ))
            .size(13)
            .into()),
            rtl.map(|s| s.timing(a.english))
                .unwrap_or_else(|| row![].into()),
            adc_hint.map(Element::from).unwrap_or_else(|| row![].into()),
            container(scrollable(text(lines).font(iced::Font::MONOSPACE).size(13)).anchor_bottom())
                .height(Fill)
                .width(Fill)
                .padding(8)
                .style(|_| container::Style::default().background(INK)),
            row![
                action(t("Native RTL…", "RTL nativo…"), msg(Event::LoadRtl)),
                action("Icarus…", msg(Event::CompileRtl)),
                choice(label, msg(Event::Accept), true)
                    .on_press_maybe(enabled.then(|| msg(Event::Accept))),
                horizontal_space(),
                action(t("Close", "Cerrar"), msg(Event::Cancel))
            ]
            .spacing(6)
        ]
        .spacing(8)
        .into()
    }
    pub(super) fn load_rtl(&mut self, path: &Path, external: bool) -> Result<(), String> {
        // Rejected projects must not discard a session the user can still step.
        self.rtl = Some(if external {
            Session::compile(path)?
        } else {
            Session::load(path)?
        });
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const PIPE: &str =
        "module test(input a, input b, input wire d, output reg [1:0] q, output logic p);
        always @(posedge a) q <= {~d,d};
        always_ff @(posedge b) p<=q[0];
        endmodule";
    fn pipeline() -> (Value, Value) {
        let config = json!({
            "top":"test","sources":["test.sv"],"voltage":1.2,
            "clocks":[{"port":"a","half_period_ps":10,"first_edge_ps":7},
                      {"port":"b","half_period_ps":10,"first_edge_ps":7}],
            "ports":[{"name":"d","direction":"input","nets":["DIN"]},
                     {"name":"q","direction":"output","nets":["A","B"]},
                     {"name":"p","direction":"output","nets":["OUT"]}]
        });
        // At 0.7 V sampling must be high for 1.2 V CMOS. A 1 Ω load
        // against the specified 1 Ω output impedance reads only 0.6 V;
        // feedback inside the HDL must use the register, not that voltage.
        let sheet = json!({"components":[
            {"type":"V","name":"V1","value":0.7,"node2":"DIN"},
            {"type":"R","name":"R1","value":1.0,"node1":"A"},
            {"type":"R","name":"R2","value":1.0,"node1":"B"},
            {"type":"R","name":"R3","value":1.0,"node1":"OUT"}
        ], "connections":[[-1,0],[1,-1],[2,-1],[3,-1]]});
        (config, sheet)
    }
    fn exercise_pipeline(mut run: Session, mut sheet: Value) -> Vec<String> {
        let hi = Some(true);
        let lo = Some(false);
        assert!(run.per_edge);
        let original_len = parts(&sheet).len();
        for (vin, time, expected) in [
            (0.7, 7, [hi, lo, None]),
            (0.2, 17, [hi, lo, None]),
            (0.2, 27, [lo, hi, hi]),
            (0.7, 37, [lo, hi, hi]),
            (0.7, 47, [hi, lo, lo]),
        ] {
            sheet["components"][0]["value"] = json!(vin);
            let before = sheet.clone();
            let report = run.step(&sheet).unwrap();
            assert_eq!(sheet, before);
            assert_eq!(report.rows[0].len(), original_len);
            assert_eq!(report.nets.len(), original_len);
            assert!(run.log.back().unwrap().contains(&format!(" · {time} ps")));
            assert_eq!(
                run.registers.iter().map(|r| r.bit).collect::<Vec<_>>(),
                expected
            );
            for i in 0..3 {
                let want = if expected[i] == hi { 0.6 } else { 0.0 };
                assert!((report.rows[0][1 + i].volts[0] - want).abs() < 1e-7);
            }
        }
        run.log.into_iter().collect()
    }
    #[test]
    fn native_vector_pipeline_samples_simultaneous_edges_and_models_output_loading() {
        let (p, s) = pipeline();
        assert_eq!(
            exercise_pipeline(Session::parse(&p, PIPE).unwrap(), s).len(),
            5
        );
    }
    #[test]
    #[ignore = "requires Icarus Verilog"]
    fn compare_native_pipeline_trace_to_separate_icarus_process() {
        let (p, s) = pipeline();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipeline.json");
        std::fs::write(dir.path().join("test.sv"), PIPE).unwrap();
        std::fs::write(&path, p.to_string()).unwrap();
        let native = exercise_pipeline(Session::load(&path).unwrap(), s.clone());
        let external = exercise_pipeline(Session::compile(&path).unwrap(), s);
        assert_eq!(native, external);
    }
    #[test]
    fn native_rejects_unsupported_hdl_and_invalid_clock_or_vector_width() {
        let (p, _) = pipeline();
        for bad in [
            PIPE.replace("q[0]", "q[2]"),
            PIPE.replace("{~d,d}", "{~d,d,d}"),
            PIPE.replace("[1:0]", "[0:1]"),
            PIPE.replace("~d,d", "d + 1,d"),
            PIPE.replace("endmodule", "initial $display(123); endmodule"),
        ] {
            assert!(Session::parse(&p, &bad).is_err(), "{bad}");
        }
        for first in [json!(0), json!("7"), json!(1_000_000_000_001u64)] {
            let mut bad = p.clone();
            bad["clocks"][0]["first_edge_ps"] = first;
            assert!(Session::parse(&bad, PIPE).is_err());
        }
        let mut bad = p.clone();
        bad["ports"][1]["nets"][0] = json!("GND");
        assert!(Session::parse(&bad, PIPE).is_err());
    }
    #[test]
    fn native_reads_mapped_open_as_unknown_not_as_ground_or_another_net() {
        let (p, mut s) = pipeline();
        let mut session = Session::parse(&p, PIPE).unwrap();
        // An existing named terminal with no source/sink is different from
        // an input explicitly bound to GND, or a misspelt net name.
        s["components"][0] = json!({"type":"NET_LABEL_IN","name":"PORT","sheet_label":"DIN"});
        s["connections"][0] = json!([0]);
        assert!(session.step(&s).is_ok());
        assert_eq!(session.registers[0].bit, None);
        assert_eq!(session.registers[1].bit, None);
        let mut low = p.clone();
        low["ports"][0]["nets"][0] = json!("GND");
        let mut grounded = Session::parse(&low, PIPE).unwrap();
        grounded.step(&s).unwrap();
        assert_eq!(grounded.registers[0].bit, Some(false));
        s["components"][0]["sheet_label"] = json!("TYPO");
        assert!(session.step(&s).is_err());
        assert_eq!(session.cycle, 1);
    }
    #[test]
    fn invalid_second_project_preserves_loaded_dialog_session() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("valid.json");
        let bad = dir.path().join("invalid.json");
        let (p, s) = pipeline();
        std::fs::write(dir.path().join("test.sv"), PIPE).unwrap();
        std::fs::write(&old, p.to_string()).unwrap();
        std::fs::write(&bad, "{}").unwrap();
        let app = App::new();
        let mut dlg = Dialog::new(&app, window::Id::unique(), Kind::Rtl);
        dlg.load_rtl(&old, false).unwrap();
        dlg.rtl.as_mut().unwrap().step(&s).unwrap();
        assert!(dlg.load_rtl(&bad, false).is_err());
        let run = dlg.rtl.as_mut().unwrap();
        assert_eq!(run.cycle, 1);
        run.step(&s).unwrap();
        assert!(run.log.back().unwrap().contains("17 ps"));
    }
    #[test]
    fn native_grouped_ports_and_blocks_preserve_x_and_precedence() {
        let (mut p, mut s) = pipeline();
        p["ports"][0]["name"] = json!("a_data");
        p["ports"].as_array_mut().unwrap().insert(
            1,
            json!({"name":"b_data","direction":"input","nets":["SENSE"]}),
        );
        s["components"].as_array_mut().unwrap().push(json!({
            "type":"NET_LABEL_IN","name":"SENSE","sheet_label":"SENSE"
        }));
        s["connections"].as_array_mut().unwrap().push(json!([4]));
        let code = "module test(input wire a,b,a_data,b_data, output logic [1:0] q,output logic p);
            always_ff @(posedge a) begin
                q <= {a_data | b_data & 1'b0, (a_data | b_data) & 1'b0};
                p <= a_data ^ (b_data & 1'b1);
            end
            endmodule";
        let mut d = Session::parse(&p, code).unwrap();
        d.step(&s).unwrap();
        assert_eq!(
            d.registers.iter().map(|r| r.bit).collect::<Vec<_>>(),
            [Some(false), Some(true), None]
        );
        let too_deep = code.replace(
            "(a_data | b_data)",
            &format!("{}a_data{}", "(".repeat(32), ")".repeat(32)),
        );
        assert!(Session::parse(&p, &too_deep).is_err());
    }

    #[test]
    fn firmware_requires_a_matching_supported_board_and_original_pin_voltages() {
        let (mut p, mut s) = pipeline();
        p["firmware"] = json!("AVR1");
        let run = Session::parse(&p, PIPE).unwrap();
        assert!(Wiring::new(&s, &run).is_err());
        let mut board = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
        board["node9"] = json!("DIN"); // physical A0, not a standalone GPIO pin
        s.as_object_mut().unwrap().remove("connections");
        s["wires"] = json!([]);
        for (i, c) in s["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            c["x"] = json!(400. + i as f64 * 140.);
            c["y"] = json!(0.);
            if kind(c) == "V" {
                c["node1"] = json!("0");
            } else {
                c["node2"] = json!("0");
            }
        }
        s["components"].as_array_mut().unwrap().push(board);
        let wiring = Wiring::new(&s, &run).unwrap();
        let original = s.clone();
        let before = wiring.solve(&run).unwrap();
        let board = wiring.board.as_ref().unwrap();
        let input = board.signals(&before, &run.gpio).unwrap();
        assert_eq!(input.adc_input(0), Some(700)); // actual contact voltage, not an ADC code
        assert_eq!(before.report.nets.last().unwrap().len(), 38);
        assert_eq!(s, original);
        assert!(run.clone().step(&s).is_err()); // choosing JSON must never start firmware
        s["components"][4]["node3"] = json!("0"); // active-low reset
        let wiring = Wiring::new(&s, &run).unwrap();
        let before = wiring.solve(&run).unwrap();
        assert!(
            wiring
                .board
                .as_ref()
                .unwrap()
                .signals(&before, &run.gpio)
                .is_err()
        );
    }

    #[test]
    fn rtl_firmware_uses_the_schematic_vin_regulator_reset_and_gpio_protection() {
        use boards::PowerState;
        let (mut p, _) = pipeline();
        p["firmware"] = json!("AVR1");
        let mut run = Session::parse(&p, PIPE).unwrap();
        run.gpio.insert(b'B', (32, 32)); // D13 output high.
        let mut brd = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
        brd["node8"] = json!("VIN_EXT");
        brd["node28"] = json!("LED_LOAD");
        brd["node9"] = json!("DIN"); // A0 receives 0.7 V, A1 is open.
        let mut s = json!({"components":[brd,
            {"type":"V","name":"V1","node1":"0","node2":"VIN_EXT","value":9.0,"x":500,"y":0},
            {"type":"R","name":"LOAD","node1":"LED_LOAD","node2":"0","value":1000.0,"x":700,"y":0},
            {"type":"V","name":"VIN_A0","node1":"0","node2":"DIN","value":0.7,"x":900,"y":0},
            {"type":"R","name":"A","node1":"A","node2":"0","value":1000,"x":1100,"y":0},
            {"type":"R","name":"B","node1":"B","node2":"0","value":1000,"x":1300,"y":0},
            {"type":"R","name":"OUT","node1":"OUT","node2":"0","value":1000,"x":1500,"y":0}
        ],"wires":[]});
        let check = |s: &Value, expected: PowerState| {
            let original = s.clone();
            let w = Wiring::new(s, &run).unwrap();
            let data = w.solve(&run).unwrap();
            let b = w.board.as_ref().unwrap();
            let ref_dc = sim::run(s, Analysis::Dc).unwrap();
            let power = data.report.rows[0][0].board_power.unwrap();
            assert_eq!(power.state, expected);
            let driven = data.report.rows[0][2].volts[0];
            if expected == PowerState::Ready {
                let sig = b.signals(&data, &run.gpio).unwrap();
                assert!((power.volts - ref_dc.rows[0][0].board_power.unwrap().volts).abs() < 0.01);
                assert!(driven > 4.5 && driven <= power.volts);
                assert_eq!(sig.adc_input(0), Some(700));
                assert_eq!(sig.adc_input(1), None, "floating A1");
            } else {
                assert!(driven.abs() < 1e-5, "GPIO not released: {driven}");
                assert!(b.signals(&data, &run.gpio).is_err());
            }
            assert_eq!(s, &original);
        };
        check(&s, PowerState::Ready); // 9 V VIN is regulated before GPIO/ADC.
        s["components"][0]["node3"] = json!("0");
        check(&s, PowerState::Reset);
        s["components"][0].as_object_mut().unwrap().remove("node3");
        s["components"][1]["value"] = json!(3.);
        check(&s, PowerState::Off);
        s["components"][0].as_object_mut().unwrap().remove("node8");
        s["components"][0]["node5"] = json!("VIN_EXT");
        s["components"][1]["value"] = json!(4.8);
        check(&s, PowerState::Ready); // direct regulated rail
        s["components"][0].as_object_mut().unwrap().remove("node5");
        s["components"][2]["value"] = json!(0.01);
        check(&s, PowerState::Overload); // USB rail droops under requested output; released
    }

    /// Complete conversion through the same dialog event used by the step
    /// button. The firmware publishes all ten result bits on physical,
    /// resistively loaded GPIOs and a separate data-valid strobe.
    #[test]
    #[ignore = "requires separately installed simavr"]
    fn avr_adc_finishes_on_instruction_steps_and_honors_firmware_reference() {
        use std::fmt::Write;
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("adc.json");
        let source = dir.path().join("adc.sv");
        let hex = dir.path().join("adc.hex");
        std::fs::write(
            source,
            "module dut(input clk, input d, output reg q);
                 always @(posedge clk) q <= d;
             endmodule",
        )
        .unwrap();
        std::fs::write(
            &project,
            json!({
                "top":"dut","sources":["adc.sv"],"firmware":"AVR1",
                "clocks":[{"port":"clk","first_edge_ps":62500,"half_period_ps":125000}],
                "ports":[{"name":"d","direction":"input","nets":["VALID"]},
                         {"name":"q","direction":"output","nets":["Q"]}]
            })
            .to_string(),
        )
        .unwrap();
        let scenarios = [
            // Actual resistor-divider output, optional external AREF, expected 10-bit code.
            (30000.0, 10000.0, 1.2, None, 245),
            (10000.0, 70000.0, 4.2, None, 859),
            (50000.0, 10000.0, 0.7, Some(3.3), 217),
        ];
        for (upper, lower, expected_volts, aref, expected_code) in scenarios {
            let admux = if aref.is_some() { 0xe000 } else { 0xe400 };
            // DDRD = 0xff and DDRB = 0x13. Start A0 conversion;
            // poll ADSC (LDS + SBRC + RJMP) until complete. Latch
            // ADCL into PORTD, ADCH+VALID (B4) into PORTB, then spin.
            let words: [u16; 22] = [
                0xef0f, 0xb90a, 0xe103, 0xb904, admux, 0x9300, 0x007c, 0xec01, 0x9300, 0x007a,
                0x9100, 0x007a, 0xfd06, 0xcffc, 0x9100, 0x0078, 0xb90b, 0x9100, 0x0079, 0x6100,
                0xb905, 0xcfff,
            ];
            let flash: Vec<_> = words.into_iter().flat_map(u16::to_le_bytes).collect();
            let mut intel_hex = String::new();
            for (row, bytes) in flash.chunks(16).enumerate() {
                let offset = (row * 16) as u8;
                let len = bytes.len() as u8;
                write!(intel_hex, ":{len:02X}00{offset:02X}00").unwrap();
                let mut sum = len.wrapping_add(offset);
                for b in bytes {
                    write!(intel_hex, "{b:02X}").unwrap();
                    sum = sum.wrapping_add(*b);
                }
                writeln!(intel_hex, "{:02X}", sum.wrapping_neg()).unwrap();
            }
            intel_hex.push_str(":00000001FF\n");
            std::fs::write(&hex, intel_hex).unwrap();
            let mut board = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
            board["node8"] = json!("VIN");
            board["node9"] = json!("SENSE");
            board["node27"] = json!("VALID");
            let mut components = vec![
                board,
                json!({"type":"V","name":"VIN","value":9,"node1":"0","node2":"VIN","x":500,"y":0}),
                json!({"type":"V","name":"DRIVE","value":if aref.is_some() {4.2} else {4.8},"node1":"0","node2":"DRIVE","x":700,"y":0}),
                json!({"type":"R","name":"R1","value":upper,"node1":"DRIVE","node2":"SENSE","x":900,"y":0}),
                json!({"type":"R","name":"R2","value":lower,"node1":"SENSE","node2":"0","x":1100,"y":0}),
                json!({"type":"R","name":"VALID","value":1000,"node1":"VALID","node2":"0","x":1300,"y":0}),
                json!({"type":"R","name":"Q","value":1000,"node1":"Q","node2":"0","x":1500,"y":0}),
            ];
            if let Some(v) = aref {
                components[0]["node30"] = json!("REF");
                components.push(json!({"type":"V","name":"AREF","value":v,"node1":"0","node2":"REF","x":1700,"y":0}));
            }
            let first_load = components.len();
            for (bit, contact) in (15..=24).enumerate() {
                let net = format!("BIT{bit}");
                components[0][format!("node{contact}")] = json!(net);
                components.push(json!({"type":"R","name":net,"value":1000,"node1":net,"node2":"0","x":1900+bit*200,"y":0}));
            }
            let doc = json!({"sheets":[{"name":"ADC","components":components,"wires":[]}]});
            let mut app = App::new();
            app.load(
                document::parse(&serde_json::to_vec(&doc).unwrap()).unwrap(),
                "adc-test.csin".into(),
            );
            let original = app.doc.clone();
            let mut dialog = Dialog::new(&app, window::Id::unique(), Kind::Rtl);
            dialog.load_rtl(&project, false).unwrap();
            dialog.load_rtl_firmware(app.sheet(), &hex).unwrap();
            app.dialog = Some(dialog);
            let mut previous = 0;
            let mut complete = None;
            for count in 1..=1024 {
                let _ = app.update(Msg::Dialog(Event::Accept));
                let dlg = app.dialog.as_ref().unwrap();
                assert_eq!(dlg.error, "");
                let session = dlg.rtl.as_ref().unwrap();
                let stamp = session
                    .log
                    .back()
                    .unwrap()
                    .split(" · ")
                    .nth(2)
                    .unwrap()
                    .strip_suffix(" cycles")
                    .unwrap()
                    .parse::<u64>()
                    .unwrap();
                let delta = stamp - previous;
                previous = stamp;
                // These init and first polling instructions have known
                // cycle lengths. No command may accumulate several steps.
                const BEGIN: [u64; 11] = [1, 1, 1, 1, 1, 2, 1, 2, 2, 1, 2];
                if count <= BEGIN.len() {
                    assert_eq!(delta, BEGIN[count - 1], "AVR instruction {count}");
                } else {
                    assert!((1..=2).contains(&delta), "AVR instruction {count}");
                }
                let readings = &app.report.as_ref().unwrap().rows[0];
                assert!(
                    (readings[4].volts[0] - expected_volts).abs() < 1e-4,
                    "step {count}: {:.8} V at A0, expected {expected_volts} V",
                    readings[4].volts[0],
                );
                if readings[5].volts[0] > 4.5 {
                    let code = (0..10)
                        .map(|bit| u16::from(readings[first_load + bit].volts[0] > 4.5) << bit)
                        .sum::<u16>();
                    assert!(count > BEGIN.len(), "ADC cannot complete at initialization");
                    assert_eq!(code, expected_code, "ADC with AREF={aref:?}");
                    println!(
                        "{expected_volts:.3} V, AREF={aref:?}, conversion latched after {count} steps ({stamp} cycles): {code}"
                    );
                    complete = Some(stamp);
                    break;
                }
            }
            assert!(complete.is_some(), "ADC never completed");
            assert_eq!(app.doc, original);
        }
    }

    #[test]
    #[ignore = "requires separately installed simavr and Icarus"]
    fn rtl_and_avr_instruction_timing_matches_over_real_dialog_updates() {
        let dir = tempfile::tempdir().unwrap();
        let hdl = dir.path().join("joint.sv");
        let hex = dir.path().join("blink.hex");
        let project = dir.path().join("joint.json");
        let hdl_text = "module joint(input logic early, input logic tie, input logic d,
                        output logic q_early, output logic q_tie);
            always_ff @(posedge early) q_early <= d;
            always_ff @(posedge tie) q_tie <= d;
            endmodule";
        std::fs::write(hdl, hdl_text).unwrap();
        // SBI DDRB,5; SBI PORTB,5; CBI PORTB,5; RJMP .
        std::fs::write(&hex, ":08000000259A2D9A2D98FFCFDF\n:00000001FF\n").unwrap();
        std::fs::write(
            &project,
            json!({
                "top":"joint","sources":["joint.sv"],"firmware":"AVR1",
                "clocks":[{"port":"early","first_edge_ps":200000,"half_period_ps":100000},
                          {"port":"tie","first_edge_ps":250000,"half_period_ps":100000}],
                "ports":[{"name":"d","direction":"input","nets":["DIN"]},
                         {"name":"q_early","direction":"output","nets":["EARLY"]},
                         {"name":"q_tie","direction":"output","nets":["TIE"]}]
            })
            .to_string(),
        )
        .unwrap();
        let mut board = boards::make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
        board["node28"] = json!("DIN"); // D13 is B5 on this board
        board["node8"] = json!("VIN_EXT"); // actual VIN regulator, not implied USB.
        let doc = json!({"sheets":[{"name":"RTL and AVR",
            "components":[board,{"type":"R","name":"R1","value":1000,"node1":"DIN","node2":"0","x":500,"y":0},
                {"type":"R","name":"R2","value":1000,"node1":"EARLY","node2":"0","x":700,"y":0},
                {"type":"R","name":"R3","value":1000,"node1":"TIE","node2":"0","x":900,"y":0},
                {"type":"V","name":"SUPPLY","value":9,"node1":"0","node2":"VIN_EXT","x":1100,"y":0}],
            "wires":[]}]});
        let run = |external| {
            let mut app = App::new();
            app.load(
                document::parse(&serde_json::to_vec(&doc).unwrap()).unwrap(),
                "virtual.csin".into(),
            );
            let original = app.doc.clone();
            let mut dialog = Dialog::new(&app, window::Id::unique(), Kind::Rtl);
            dialog.load_rtl(&project, external).unwrap();
            assert!(dialog.can_load_rtl_firmware());
            dialog.load_rtl_firmware(app.sheet(), &hex).unwrap();
            app.dialog = Some(dialog);
            for i in 0..3 {
                let _ = app.update(Msg::Dialog(Event::Accept));
                let d = app.dialog.as_ref().unwrap();
                assert_eq!(d.error, "");
                let report = app.report.as_ref().unwrap();
                assert_eq!(report.nets.len(), 5);
                assert_eq!(report.rows[0].len(), 5);
                assert!((report.rows[0][0].board_power.unwrap().volts - 5.).abs() < 0.01);
                assert_eq!(report.rows[0][1].volts[0] > 4., i == 1);
            }
            let log = app
                .dialog
                .as_ref()
                .unwrap()
                .rtl
                .as_ref()
                .unwrap()
                .log
                .clone();
            let text = log.into_iter().collect::<Vec<_>>().join("\n");
            println!("{text}");
            assert!(text.contains("AVR · 125000 ps · 2 cycles"));
            assert!(text.contains("200000 ps   EARLY = 0 (0.000 V)   TIE = X (0.000 V)"));
            assert!(text.contains("250000 ps   EARLY = 0 (0.000 V)   TIE = 1 (3.297 V)"));
            assert!(text.contains("AVR · 375000 ps · 6 cycles"));
            assert_eq!(app.doc, original);
            // Assert reset between two user steps. A later release alone is not
            // permission to carry the stale firmware PC / RTL registry onward.
            let mut reset = app.sheet().clone();
            reset["components"][0]["node3"] = json!("0");
            let session = app.dialog.as_mut().unwrap().rtl.as_mut().unwrap();
            assert!(session.step(&reset).unwrap_err().contains("reset"));
            assert!(
                session.restart_required && session.runner.is_none() && session.gpio.is_empty()
            );
            assert!(session.step(&doc["sheets"][0]).is_err());
            let _ = app.update(Msg::Dialog(Event::Cancel));
            assert!(app.report.is_none());
            text
        };
        assert_eq!(run(false), run(true));
    }

    #[test]
    #[ignore = "requires Icarus Verilog"]
    fn icarus_handles_vector_logic_and_multiple_clocks() {
        let root = Path::new("../examples/rtl-cosimulation");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logic.json");
        std::fs::write(dir.path().join("logic.sv"),"module dut(input wire clk,d, output reg [1:0] q); always @(posedge clk) begin q <= {~(d & 1'b1),d | 1'b0}; end endmodule").unwrap();
        let p = json!({"sources":["logic.sv"],"top":"dut","clock":"clk","half_period_ns":5,"iverilog":"/ignored","ports":[{"name":"d","direction":"input","nets":["DIN"]},{"name":"q","direction":"output","nets":["FAST","SLOW"]}]});
        std::fs::write(&file, p.to_string()).unwrap();
        let mut native = Session::load(&file).unwrap();
        let mut session = Session::compile(&file).unwrap();
        let mut s = sheet(
            &parse(&std::fs::read(root.join("register.csin")).unwrap()).unwrap(),
            0,
        )
        .clone();
        s["components"][1]["sheet_label"] = json!("FAST");
        s["components"][2]["node1"] = json!("FAST");
        s["components"].as_array_mut().unwrap().push(json!({"type":"R","value":10000,"node1":"SLOW","node2":"0","name":"R2","x":600,"y":300}));
        for value in [1, 0, 1] {
            s["components"][0]["value"] = json!(value);
            session.step(&s).unwrap();
            native.step(&s).unwrap();
            assert_eq!(session.log.back(), native.log.back());
            assert_eq!(session.registers[0].bit, Some(value == 1));
            assert_eq!(session.registers[1].bit, Some(value != 1));
        }
        let mut session = Session::compile(&root.join("multi-clock.json")).unwrap();
        for time in [100000, 200000, 250000, 300000, 400000, 500000, 600000] {
            session.step(&s).unwrap();
            assert!(
                session
                    .log
                    .back()
                    .unwrap()
                    .contains(&format!("· {time} ps"))
            );
        }
    }
    #[test]
    fn register_follows_clock_and_does_not_persist_drivers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/rtl-cosimulation");
        let doc =
            crate::document::parse(&std::fs::read(root.join("register.csin")).unwrap()).unwrap();
        let mut s = sheet(&doc, 0).clone();
        let mut session = Session::load(&root.join("schematic-rtl.json")).unwrap();
        for i in [1, 0, 1] {
            s["components"][0]["value"] = json!(i);
            let report = session.step(&s).unwrap();
            assert_eq!(report.rows[0].len(), parts(&s).len());
            let expected = i as f64 * 3.3 * 10000. / (10000. + 1.);
            assert!((report.rows[0][2].volts[0] - expected).abs() < 1e-5);
        }
        assert_eq!(session.clocks[0].next, 35000);
        assert_eq!(
            session.samples.iter().cloned().collect::<Vec<_>>(),
            vec![
                (10000, vec!['1', '1']),
                (20000, vec!['0', '0']),
                (30000, vec!['1', '1'])
            ]
        );
        assert_eq!(&s, sheet(&doc, 0));
        let mut multi = Session::load(&root.join("multi-clock.json")).unwrap();
        assert!(multi.step(&s).is_err());
        assert_eq!(multi.cycle, 0);
        s["components"][1]["sheet_label"] = json!("FAST");
        s["components"][2]["node1"] = json!("FAST");
        s["components"].as_array_mut().unwrap().push(json!({"type":"R","value":10000,"node1":"SLOW","node2":"0","name":"R2","x":600,"y":300}));
        multi.step(&s).unwrap();
        assert_eq!(multi.registers[0].bit, Some(true));
        assert_eq!(multi.registers[1].bit, None);
        s["components"][0]["value"] = json!(0);
        multi.step(&s).unwrap();
        multi.step(&s).unwrap();
        assert_eq!(multi.registers[0].bit, Some(true));
        assert_eq!(multi.registers[1].bit, Some(false));
        let cfg = serde_json::from_str(include_str!(
            "../../../examples/rtl-cosimulation/schematic-rtl.json"
        ))
        .unwrap();
        let source = include_str!("../../../examples/rtl-cosimulation/register.sv");
        assert!(Session::parse(&cfg, &source.replace("<= data_in", "<= data_in + 1")).is_err());
    }
}
