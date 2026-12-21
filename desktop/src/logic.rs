mod converters;
use crate::{
    document::*,
    sim::{Analysis, Reading, Report},
};
use converters::Converter;
pub use converters::converter;
use nodalab_engine::desktop::Logic;
use serde_json::Value;
use std::collections::HashSet;
pub fn digital(k: &str) -> bool {
    matches!(
        k,
        "DFF"
            | "TFF"
            | "SRFF"
            | "JKFF"
            | "LOGIC_STATE"
            | "CLK"
            | "AND"
            | "OR"
            | "NAND"
            | "NOR"
            | "XOR"
            | "NOT"
            | "MUX2"
            | "COUNTER"
    )
}
pub fn standalone(cs: &[Value]) -> bool {
    cs.iter().any(|c| digital(kind(c)))
        && cs.iter().all(|c| {
            digital(kind(c))
                || matches!(
                    kind(c),
                    "GND"
                        | "PORT"
                        | "SUBCKT"
                        | "NET_LABEL_IN"
                        | "NET_LABEL_OUT"
                        | "NODE"
                        | "LED"
                        | "OSC"
                        | "KEYPAD4X4"
                )
                || (kind(c) == "MULTIMETER" && matches!(string(c, "meter_quantity"), "" | "V"))
        })
}
/// Each row is the settled logic state after a stimulus, never a fabricated
/// analog voltage. A counter starts cleared and advances on rising edges.
pub struct Digital {
    logic: Logic,
    devices: Vec<Value>,
    inputs: Vec<u32>,
    initial: Vec<u8>,
    clocks: Vec<(usize, f64)>,
    nets: Vec<Vec<isize>>,
    mode: Analysis,
    steps: usize,
    dt: f64,
    elapsed: u64,
    instruments: Vec<bool>,
    drivers: HashSet<u32>,
    sense: Vec<(usize, usize)>,
    converters: Vec<Converter>,
}
impl Digital {
    pub fn new(cs: &[Value], nets: Vec<Vec<isize>>, mode: Analysis) -> Result<Self, String> {
        Self::build(cs, nets, mode, false)
    }
    fn build(
        cs: &[Value],
        nets: Vec<Vec<isize>>,
        mode: Analysis,
        mixed: bool,
    ) -> Result<Self, String> {
        if mode.frequency(0).is_some() {
            return Err("El análisis CA requiere un circuito analógico".into());
        }
        let mut logic = Logic::default();
        let mut instruments = Vec::new();
        let named = |key: &str| {
            cs.iter().zip(&nets).find_map(|(c, ns)| {
                if matches!(kind(c), "NET_LABEL_IN" | "NET_LABEL_OUT")
                    && string(c, "sheet_label") == key
                {
                    return Some((ns[0] + 1) as u32);
                }
                ns.iter().enumerate().find_map(|(i, n)| {
                    (string(c, &format!("node{}", i + 1)) == key).then_some((n + 1) as u32)
                })
            })
        };
        let mut inputs = vec![0];
        let mut levels = vec![0];
        let mut clocks = vec![];
        let mut drivers = HashSet::from([0u32]);
        let mut required = vec![];
        let mut analog = HashSet::new();
        let mut converters = Vec::new();
        let mut fastest: f64 = 1.;
        for (c, ns) in cs.iter().zip(&nets) {
            if mixed && converter(kind(c)) {
                let mut device = Converter::new(c, ns, &named)?;
                device.register(ns, &named, &mut drivers, &mut inputs, &mut levels)?;
                if kind(c) == "DAC_BRIDGE" {
                    analog.insert((ns[0] + 1) as u32);
                }
                converters.push(device);
                continue;
            }
            if mixed && !digital(kind(c)) {
                if !matches!(
                    kind(c),
                    "NODE"
                        | "PORT"
                        | "SUBCKT"
                        | "NET_LABEL_IN"
                        | "NET_LABEL_OUT"
                        | "OSC"
                        | "KEYPAD4X4"
                ) {
                    if let Some(nodes) = crate::boards::power::electrical(c, ns) {
                        analog.extend(nodes.iter().filter(|n| **n >= 0).map(|n| (n + 1) as u32));
                    } else {
                        analog.extend(ns.iter().map(|n| (n + 1) as u32));
                    }
                }
                continue;
            }
            let p = ns.iter().map(|n| (n + 1) as u32).collect::<Vec<_>>();
            instruments.push(matches!(kind(c), "OSC" | "MULTIMETER"));
            let mut outputs = vec![p[0]];
            let mut pins = p[1..].to_vec();
            let op = match kind(c) {
                "LOGIC_STATE" | "CLK" => {
                    if kind(c) == "CLK" && c["clk_running"] == true {
                        let hz = num(c, "frequency", 1.);
                        if hz <= 0. {
                            return Err("Frecuencia de reloj inválida".into());
                        }
                        fastest = fastest.max(hz);
                        clocks.push((levels.len(), hz));
                    }
                    inputs.push(p[0]);
                    levels.push(u8::from(value(c) > 0.));
                    None
                }
                "AND" => Some(0),
                "OR" => Some(1),
                "NAND" => Some(2),
                "NOR" => Some(3),
                "XOR" => Some(4),
                "NOT" => Some(7),
                "MUX2" => Some(16),
                "DFF" | "SRFF" | "TFF" | "JKFF" => {
                    outputs.push(p[5]);
                    pins.truncate(2);
                    let op = match kind(c) {
                        "DFF" => 10,
                        "SRFF" => 11,
                        "JKFF" => 12,
                        _ => 13,
                    };
                    if op == 12 {
                        let key = string(c, "dig_clk").trim();
                        pins.push(
                            named(if key.is_empty() { "CLK" } else { key })
                                .ok_or_else(|| format!("{} · falta la red de reloj", name(c)))?,
                        );
                    }
                    if op != 11 {
                        required.extend(pins.iter().copied());
                        // Unwired asynchronous controls are inactive in Qt.
                        pins.extend([p[4], p[3]]);
                    }
                    Some(op)
                }
                "OSC" => continue,
                "MULTIMETER" if matches!(string(c, "meter_quantity"), "" | "V") => continue,
                "COUNTER" => {
                    outputs.extend(&pins[1..]);
                    pins.truncate(1);
                    Some(15)
                }
                "GND" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "NODE" | "PORT" | "SUBCKT"
                | "KEYPAD4X4" => continue,
                "LED" => {
                    required.extend(p);
                    continue;
                }
                _ => {
                    return Err(format!(
                        "{} requiere simulación mixta, todavía no disponible",
                        name(c)
                    ));
                }
            };
            if outputs.iter().any(|n| !drivers.insert(*n)) {
                return Err(format!("Conflicto de salidas en {}", name(c)));
            }
            if let Some(op) = op {
                let invert = list(c, "dig_input_neg")
                    .iter()
                    .map(|v| u8::from(v == true))
                    .collect::<Vec<_>>();
                logic.add(
                    op,
                    &pins,
                    &outputs,
                    &invert,
                    num(c, "dig_tpd_ns", 1.) * 1e-9,
                )?;
                if !matches!(op, 10 | 12 | 13) {
                    required.extend(pins);
                }
            }
        }
        for device in &converters {
            device.validate_inputs(&drivers, &analog)?;
        }
        let mut sense = vec![];
        if mixed {
            for n in analog.difference(&drivers).copied() {
                sense.push((levels.len(), n as usize - 1));
                inputs.push(n);
                levels.push(0);
            }
        }
        if required
            .iter()
            .any(|n| !drivers.contains(n) && !analog.contains(n))
        {
            return Err("Entrada digital sin conectar".into());
        }
        let (steps, dt) = if let Analysis::Transient(duration) = mode {
            if !(duration > 0. && duration.is_finite()) {
                return Err("Duración inválida".into());
            }
            let steps = (duration * fastest * 32.).ceil().max(128.) as usize;
            if steps > 8192 || steps * cs.len() > 500000 {
                return Err("Acorta el intervalo del reloj".into());
            }
            (steps, duration / steps as f64)
        } else {
            (0, 0.)
        };
        Ok(Self {
            logic,
            devices: cs
                .iter()
                .map(|c| {
                    serde_json::json!([
                        name(c),
                        kind(c),
                        c["dig_input_neg"],
                        c["dig_tpd_ns"],
                        c["dig_clk"]
                    ])
                })
                .collect(),
            inputs,
            initial: levels,
            clocks,
            nets,
            mode,
            steps,
            dt,
            elapsed: 0,
            instruments,
            drivers,
            sense,
            converters,
        })
    }
    // Keep latches and counter history when only an input changes.
    pub fn resume(&mut self, old: &mut Self) {
        if self.devices == old.devices
            && self.nets == old.nets
            && self.mode == old.mode
            && self.dt == old.dt
            && self.clocks == old.clocks
        {
            std::mem::swap(&mut self.logic, &mut old.logic);
            self.elapsed = old.elapsed;
        }
    }
    fn settle(&mut self, t: f64, solution: &[f64]) -> Result<(), String> {
        let mut levels = self.initial.clone();
        for &(idx, hz) in &self.clocks {
            levels[idx] ^= ((t * hz * 2. + 1e-10).floor() as usize & 1) as u8;
        }
        for &(idx, node) in &self.sense {
            // CMOS 5 V hysteresis holds the previous bit inside the threshold band.
            if solution[node] > 3.5 {
                self.initial[idx] = 1;
            } else if solution[node] < 1.5 {
                self.initial[idx] = 0;
            }
            levels[idx] = self.initial[idx];
        }
        if !self.converters.is_empty() {
            if self.converters.iter().any(Converter::clocked) {
                self.logic.settle(&self.inputs, &levels)?;
            }
            for device in &mut self.converters {
                device.read(&self.logic, solution, &mut levels)?;
                for &(idx, _) in device.output_slots() {
                    self.initial[idx] = levels[idx];
                }
            }
        }
        self.logic.settle(&self.inputs, &levels)?;
        Ok(())
    }
    pub fn advance(&mut self) -> Result<Report, String> {
        let start = self.elapsed as f64 * self.dt;
        let mut rows = vec![];
        for i in 0..=self.steps as u64 {
            self.settle((self.elapsed + i) as f64 * self.dt, &[])?;
            let mut row = vec![];
            for (idx, ns) in self.nets.iter().enumerate() {
                if self.instruments[idx] {
                    let mut open = 0;
                    let volts = ns
                        .iter()
                        .enumerate()
                        .map(|(j, n)| {
                            let net = (n + 1) as u32;
                            if !self.drivers.contains(&net) {
                                open |= 1 << j;
                                return 0.;
                            }
                            if net == 0 {
                                0.
                            } else if self.logic.level(net) == Some(1) {
                                4.9
                            } else {
                                0.1
                            }
                        })
                        .collect::<Vec<_>>();
                    row.push(Reading {
                        open,
                        difference: volts[0] - volts[1],
                        channel_b: (volts.len() == 4 && open & 12 == 0)
                            .then(|| (volts[2] - volts[3], None)),
                        volts,
                        ..Default::default()
                    });
                    continue;
                }
                let volts = ns
                    .iter()
                    .map(|n| self.logic.level((n + 1) as u32).unwrap_or(0) as f64)
                    .collect::<Vec<_>>();
                row.push(Reading {
                    difference: volts[0],
                    volts,
                    logic: true,
                    ..Default::default()
                });
            }
            rows.push(row.into());
        }
        self.elapsed += self.steps as u64;
        Ok(Report {
            mode: self.mode,
            rows,
            nets: self.nets.clone(),
            start,
        })
    }
}

// Qt DEFAULT_STANDARD. Logic outputs are ideal voltage sources, never
// overwritten samples in the analog solution.
pub struct Bridge {
    digital: Digital,
    commands: Vec<(u32, usize, u8)>,
}
impl Bridge {
    pub fn new(cs: &[Value], nets: &[Vec<isize>], mode: Analysis) -> Result<Option<Self>, String> {
        if !cs.iter().any(|c| digital(kind(c)) || converter(kind(c))) {
            return Ok(None);
        }
        if mode.frequency(0).is_some() {
            return Err("El análisis mixto admite CC y transitorio".into());
        }
        let digital = Digital::build(cs, nets.to_vec(), Analysis::Dc, true)?;
        Ok(Some(Self {
            digital,
            commands: vec![],
        }))
    }
    pub fn drives(&self, n: isize) -> bool {
        self.digital.drivers.contains(&((n + 1) as u32))
    }
    pub fn stamp(
        &mut self,
        sys: &mut nodalab_engine::desktop::Circuit,
        indices: &std::collections::BTreeMap<isize, isize>,
        start: usize,
    ) -> Result<(), String> {
        for (_, n) in &mut self.digital.sense {
            *n = *indices
                .get(&(*n as isize))
                .ok_or("Entrada mixta sin nodo analógico")? as usize;
        }
        for (&n, &mapped) in indices {
            if self.drives(n) {
                self.commands
                    .push(((n + 1) as u32, start + self.commands.len(), 0));
                sys.push(1, &[mapped, -1], &[0.1, 0.])?;
            }
        }
        let mut next = start + self.commands.len();
        for device in &mut self.digital.converters {
            device.stamp(sys, indices, &mut next)?;
        }
        Ok(())
    }
    pub fn bias(&mut self, sys: &mut nodalab_engine::desktop::Circuit) -> Result<(), String> {
        for _ in 0..32 {
            if !self.drive(sys, 0.)? {
                return Ok(());
            }
            sys.dc()?;
        }
        Err("La realimentación mixta no se estabilizó en CC".into())
    }
    pub fn drive(
        &mut self,
        sys: &mut nodalab_engine::desktop::Circuit,
        t: f64,
    ) -> Result<bool, String> {
        self.digital.settle(t, sys.solution())?;
        let mut changed = false;
        for (n, cmd, old) in &mut self.commands {
            let bit = self.digital.logic.level(*n).ok_or("Salida sin resolver")?;
            if bit != *old {
                sys.drive(*cmd, if bit == 1 { 4.9 } else { 0.1 })?;
                *old = bit;
                changed = true;
            }
        }
        for device in &mut self.digital.converters {
            changed |= device.write(&self.digital.logic, sys)?;
        }
        Ok(changed)
    }
}
