//! One optional, separately installed AVR process. HDL and firmware projects
//! cannot choose the executable. Only a HEX selected in this dialog is sent.
use super::{serial, *};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) use serial::Ports;

#[derive(Clone, Copy)]
struct Pin {
    index: usize,
    gpio: Option<(u8, u8)>,
    adc: Option<u8>,
    net: isize,
}

pub(super) struct Board {
    pub index: usize,
    pub chip: String,
    pub hz: u32,
    aref: Option<isize>,
    io: Vec<Pin>,
}

impl Board {
    pub(super) fn new(s: &Value, raw: &[Vec<isize>], target: &str) -> Result<Self, String> {
        let mut matches = parts(s)
            .iter()
            .enumerate()
            .filter(|(_, c)| name(c) == target);
        let (index, c) = matches
            .next()
            .ok_or_else(|| format!("No existe la placa AVR {target}"))?;
        if matches.next().is_some() {
            return Err("Referencia de placa AVR repetida".into());
        }
        let chip = boards::chip(c)
            .filter(|c| *c != "RP2040")
            .ok_or("El firmware requiere una placa AVR")?;
        let def = &c["external_definition"];
        let hz = def["clock_hz"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1_000_000..=25_000_000).contains(n))
            .ok_or("Reloj AVR inválido")?;
        let g = boards::geometry(c).ok_or("Pines de la placa AVR inválidos")?;
        let by_name = |label| {
            g.pins
                .iter()
                .zip(&raw[index])
                .find_map(|((p, _), &n)| (name(p) == label).then_some(n))
        };
        let mut io = Vec::new();
        let mut seen = BTreeSet::new();
        for (index, ((spec, _), &net)) in g.pins.iter().zip(&raw[index]).enumerate() {
            let gpio = match string(spec, "mcu_pin").as_bytes() {
                [b'P', port @ b'A'..=b'L', bit @ b'0'..=b'7'] => Some((*port, *bit - b'0')),
                _ => None,
            };
            let adc = spec["adc_channel"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|&n| n < 16);
            if (gpio.is_some() || adc.is_some()) && seen.insert((gpio, adc, net)) {
                io.push(Pin {
                    index,
                    gpio,
                    adc,
                    net,
                });
            }
        }
        if io.is_empty() {
            return Err("La placa no tiene contactos GPIO".into());
        }
        Ok(Self {
            index,
            chip: chip.into(),
            hz,
            aref: by_name("AREF"),
            io,
        })
    }

    // Set ephemeral contacts on the simulation copy only. The same board-power
    // solver used by the schematic decides whether to energize or release them.
    pub(super) fn set_outputs(&self, component: &mut Value, gpio: &Ports) {
        let mut outputs = Vec::new();
        for &Pin {
            index, gpio: key, ..
        } in &self.io
        {
            if let Some((port, bit)) = key
                && let Some(&(ddr, levels)) = gpio.get(&port)
                && ddr & (1 << bit) != 0
            {
                outputs.push((index, u8::from(levels & (1 << bit) != 0)));
            }
        }
        component["_nodalab_gpio_outputs"] = json!(outputs);
    }

    pub(super) fn supply(&self, sample: &Sample) -> Result<f64, String> {
        use boards::PowerState;
        let power = sample
            .report
            .rows
            .last()
            .and_then(|r| r.get(self.index))
            .and_then(|r| r.board_power.as_ref())
            .ok_or("Sin medición de alimentación de la placa AVR")?;
        match power.state {
            PowerState::Ready => Ok(power.volts),
            PowerState::Off => Err(format!(
                "La placa AVR está sin alimentación o fuera de rango ({:.3} V)",
                power.volts
            )),
            PowerState::Reset => Err("La placa AVR está en reset".into()),
            PowerState::Overload => Err("Sobrecarga de salidas de la placa AVR".into()),
        }
    }

    pub(super) fn signals(&self, sample: &Sample, gpio: &Ports) -> Result<Signals, String> {
        let vcc = self.supply(sample)?;
        let voltages = &sample.volts;
        let mv = |v: f64| (v * 1000.).round().clamp(0., 5500.) as u16;
        let aref = self
            .aref
            .and_then(|n| voltages.get(&n).copied())
            .unwrap_or(vcc);
        let mut signals = Signals {
            rails: (mv(vcc), mv(aref).max(1)),
            ..Signals::default()
        };
        for &Pin {
            gpio: key,
            adc,
            net,
            ..
        } in &self.io
        {
            let Some(&v) = voltages.get(&net) else {
                continue;
            };
            if let Some(key @ (port, bit)) = key
                && !gpio
                    .get(&port)
                    .is_some_and(|&(ddr, _)| ddr & (1 << bit) != 0)
            {
                signals.digital.insert(key, v >= vcc / 2.);
            }
            if let Some(channel) = adc {
                // The ADC can measure an electrically driven contact even when
                // it is also a GPIO output. Pass the measured millivolts once
                // so the firmware's reference/mux selects the one quantization.
                signals.adc.insert(channel, mv(v));
            }
        }
        Ok(signals)
    }
}

#[derive(Default)]
pub(super) struct Signals {
    rails: (u16, u16),
    digital: BTreeMap<(u8, u8), bool>,
    adc: BTreeMap<u8, u16>,
}

#[cfg(test)]
impl Signals {
    pub(super) fn adc_input(&self, i: u8) -> Option<u16> {
        self.adc.get(&i).copied()
    }
}

pub(super) struct Runner {
    child: Child,
    input: ChildStdin,
    output: mpsc::Receiver<String>,
    stamp: u64,
    pub chip: String,
    pub hz: u32,
    previous: Option<Signals>,
    _image: tempfile::NamedTempFile,
}

impl Drop for Runner {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Runner {
    pub(super) fn open(board: &Board, path: &Path) -> Result<Self, String> {
        if !path.is_file()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("hex"))
        {
            return Err("Selecciona un archivo Intel HEX".into());
        }
        let mut data = String::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(2_000_001).read_to_string(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() > 2_000_000 {
            return Err("Archivo HEX demasiado grande".into());
        }
        let mut image = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        image
            .write_all(&serial::flash(&data, &board.chip)?)
            .map_err(|e| e.to_string())?;
        let mut child = Command::new(serial::helper(None)?)
            .arg(&board.chip)
            .arg(board.hz.to_string())
            .arg(image.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let input = child.stdin.take().unwrap();
        let read = child.stdout.take().unwrap();
        let (out, output) = mpsc::sync_channel(40);
        let this = Self {
            child,
            input,
            output,
            stamp: 0,
            chip: board.chip.clone(),
            hz: board.hz,
            previous: None,
            _image: image,
        };
        std::thread::Builder::new()
            .name("nodalab-avr-step".into())
            .spawn(move || {
                let mut reader = BufReader::new(read);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.by_ref().take(8210).read_line(&mut line) {
                        Ok(_) if line.ends_with('\n') => {
                            if out.try_send(line.trim().to_owned()).is_err() {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let hello = this.receive(Instant::now() + Duration::from_secs(1))?;
        if hello != "READY UART" {
            return Err("El simulador AVR no admite pasos por instrucción".into());
        }
        Ok(this)
    }

    fn receive(&self, deadline: Instant) -> Result<String, String> {
        self.output
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| "No respondió el simulador AVR".into())
    }

    pub(super) fn step(&mut self, now: Signals) -> Result<(u64, u64, Ports), String> {
        // Lines are generated from validated board contacts and finite,
        // bounded levels; none of the hex/JSON is executed by the host.
        let mut commands = String::new();
        use std::fmt::Write as _;
        let prior = self.previous.as_ref();
        if prior.is_none_or(|p| now.rails != p.rails) {
            writeln!(commands, "V {} {}", now.rails.0, now.rails.1).unwrap();
        }
        for (&(port, bit), &on) in &now.digital {
            if prior.and_then(|p| p.digital.get(&(port, bit))) != Some(&on) {
                writeln!(commands, "I {} {bit} {}", char::from(port), u8::from(on)).unwrap();
            }
        }
        for (&adc, &mv) in &now.adc {
            if prior.and_then(|p| p.adc.get(&adc)) != Some(&mv) {
                writeln!(commands, "A {adc} {mv}").unwrap();
            }
        }
        // Match the desktop AVR runner: let input levels persist while not
        // externally driven, rather than silently forcing an open pin to 0.
        commands.push_str("T\n");
        self.input
            .write_all(commands.as_bytes())
            .and_then(|_| self.input.flush())
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut stamp = None;
        let mut ports = Ports::new();
        for _ in 0..32 {
            let line = self.receive(deadline)?;
            if line == "DONE" {
                let stamp = stamp
                    .filter(|&n| n > self.stamp)
                    .ok_or("Ciclo AVR inválido o sin marca temporal")?;
                if ports.is_empty() {
                    return Err("No se recibió ningún puerto AVR".into());
                }
                let ps = nodalab_engine::desktop::firmware_picoseconds(self.hz, stamp);
                if ps == 0 {
                    return Err("Reloj AVR fuera de rango".into());
                }
                self.stamp = stamp;
                self.previous = Some(now);
                return Ok((stamp, ps, ports));
            }
            if line.starts_with("P ") {
                let (port, snapshot) = serial::port_snapshot(&line).map_err(|e| e.to_string())?;
                if !(b'A'..=b'L').contains(&port) || ports.insert(port, snapshot).is_some() {
                    return Err("Puerto AVR inválido o repetido".into());
                }
            } else if let Some(n) = line.strip_prefix("C ") {
                if stamp.is_some() {
                    return Err("Marca temporal AVR repetida".into());
                }
                stamp = Some(
                    n.parse::<u64>()
                        .map_err(|_| "Marca temporal AVR inválida")?,
                );
            } else if !line.starts_with("U ") {
                return Err(format!("Simulador AVR detenido · {line}"));
            }
        }
        Err("Respuesta AVR demasiado larga".into())
    }
}
