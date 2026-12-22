use super::{catalog, document::*, sensors};
use nodalab_engine::desktop::{Circuit, diode_current};
use serde_json::Value;
use std::f64::consts::{SQRT_2, TAU};
use std::sync::Arc;
mod spice_models;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Analysis {
    Dc,
    Ac(f64),
    Sweep(f64, f64),
    Transient(f64),
}
const SWEEP_STEPS: usize = 200;
impl Analysis {
    pub fn frequency(self, index: usize) -> Option<f64> {
        match self {
            Self::Ac(f) => Some(f),
            Self::Sweep(low, high) => Some(match index {
                0 => low,
                SWEEP_STEPS => high,
                _ => (low.ln() + (high.ln() - low.ln()) * index as f64 / SWEEP_STEPS as f64).exp(),
            }),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Reading {
    // Unconnected ideal instrument pins have no electrical solution.
    pub open: u8,
    /// DC operating-point state; independent of the firmware emulator.
    pub board_power: Option<crate::boards::PowerReading>,
    pub logic: bool,
    pub ac: bool,
    pub phase_deg: Option<f64>,
    pub channel_b: Option<(f64, Option<f64>)>,
    pub volts: Vec<f64>,
    pub current: Option<f64>,
    pub supplied: Option<[f64; 2]>,
    pub difference: f64,
    pub sensor: Option<(f64, f64)>,
    pub relay_closed: Option<bool>,
}
impl Reading {
    pub fn measured(&self, pin: usize) -> bool {
        self.open & 1u8.checked_shl(pin as u32).unwrap_or_default() == 0
    }
    pub fn has_difference(&self) -> bool {
        self.open & 3 == 0
    }
    pub fn channel(&self, second: bool) -> Option<(f64, Option<f64>)> {
        if second {
            self.channel_b
        } else {
            self.has_difference()
                .then_some((self.difference, self.phase_deg))
        }
    }
    #[cfg(test)]
    pub fn probe(&self, key: &str) -> Option<f64> {
        let n = key.get(1..)?.parse::<usize>().ok()?.checked_sub(1)?;
        match key.as_bytes().first()? {
            b'V' => self.pin_value(n, false),
            b'I' => self.pin_value(n, true),
            _ => None,
        }
    }
    pub fn pin_value(&self, n: usize, current: bool) -> Option<f64> {
        if !current {
            self.volts.get(n).copied().filter(|_| self.measured(n))
        } else if n < 2 {
            self.current.map(|i| if self.ac || n == 0 { i } else { -i })
        } else {
            None
        }
    }
}
#[derive(Clone, Debug)]
pub struct Report {
    pub nets: Vec<Vec<isize>>,
    pub mode: Analysis,
    // Held instruments and decoders can retain a window without copying
    // the electrical readings for every overlapping sample.
    pub rows: Vec<Arc<[Reading]>>,
    pub start: f64,
}
const TEST_CURRENT: f64 = 1e-6;
fn ohmmeter(c: &Value) -> bool {
    kind(c) == "MULTIMETER" && c["meter_quantity"] == "OHM"
}

// Use exactly the same contact positions for normal MNA and resistance tests.
fn changeover(c: &Value) -> impl Iterator<Item = (usize, usize, bool)> {
    let v = value(c);
    let centered = kind(c) == "SPDT3";
    let poles = if kind(c) == "DPDT" { 2 } else { 1 };
    (0..poles).flat_map(move |pole| {
        let common = 3 * pole;
        let first = if centered { v < 0. } else { v == 0. };
        let second = if centered { v > 0. } else { !first };
        [(common, common + 1, first), (common, common + 2, second)]
    })
}

// Measure a floating resistor network with the black lead as the local reference.
// Never energize a circuit that has its own source or an unsupported active part.
fn resistance_test(s: &Value, meter: usize, mode: Analysis) -> Result<Report, String> {
    let cs = parts(s);
    if mode != Analysis::Dc
        || cs.iter().enumerate().any(|(i, c)| {
            i != meter
                && !matches!(
                    catalog::symbol(kind(c)),
                    "GND"
                        | "NODE"
                        | "PORT"
                        | "SUBCKT"
                        | "NET_LABEL_IN"
                        | "NET_LABEL_OUT"
                        | "C"
                        | "OSC"
                        | "R"
                        | "POT"
                        | "SPST"
                        | "SPDT"
                        | "SPDT3"
                        | "DPDT"
                        | "LAMP"
                        | "KEYPAD4X4"
                )
                && sensors::ohms(c, value(c)).is_none()
        })
    {
        return Err("Ω · Usa un único óhmetro en CC y una red resistiva sin alimentación".into());
    }
    let (_, nets) = extract(s, false)?;
    let red = nets[meter][0];
    let black = nets[meter][1];
    let mut branches = Vec::new();
    for (i, c) in cs.iter().enumerate() {
        if i == meter {
            continue;
        }
        if !c["external_definition"].is_null() {
            return Err(format!(
                "Ω · Modelo externo sin caracterizar en {}",
                name(c)
            ));
        }
        if matches!(kind(c), "SPDT" | "SPDT3" | "DPDT") {
            for (a, b, on) in changeover(c) {
                branches.push((i, nets[i][a], nets[i][b], if on { 1e-3 } else { 1e9 }));
            }
        } else if let Some(r) = resistance(c, value(c)) {
            if !(r > 0. && r.is_finite()) || nets[i].len() != 2 {
                return Err(format!("Resistencia inválida en {}", name(c)));
            }
            branches.push((i, nets[i][0], nets[i][1], r));
        }
    }
    let mut ids = std::collections::BTreeMap::from([(black, -1isize)]);
    loop {
        let before = ids.len();
        for &(_, a, b, _) in &branches {
            for (u, v) in [(a, b), (b, a)] {
                if ids.contains_key(&u) {
                    let next = ids.len() as isize - 1;
                    ids.entry(v).or_insert(next);
                }
            }
        }
        if ids.len() == before {
            break;
        }
    }
    let mut row = vec![
        Reading {
            open: 255,
            ..Reading::default()
        };
        cs.len()
    ];
    if ids.contains_key(&red) {
        let mut potentials = std::collections::BTreeMap::from([(black, 0.)]);
        if red != black {
            let mut sys = Circuit::new(ids.len() - 1)?;
            for &(_, a, b, r) in &branches {
                if ids.contains_key(&a) {
                    sys.push(12, &[ids[&a], ids[&b]], &[r])?;
                }
            }
            sys.push(2, &[ids[&red], -1], &[TEST_CURRENT, 0.])?;
            sys.dc()?;
            for (&node, &id) in &ids {
                if id >= 0 {
                    potentials.insert(node, sys.solution()[id as usize]);
                }
            }
        } else {
            for n in ids.keys() {
                potentials.insert(*n, 0.);
            }
        }
        let reference = potentials.get(&-1).copied().unwrap_or_default();
        for (r, pins) in row.iter_mut().zip(&nets) {
            if pins.iter().all(|n| potentials.contains_key(n)) {
                r.volts = pins.iter().map(|n| potentials[n] - reference).collect();
                r.open = 0;
                if pins.len() == 2 {
                    r.difference = r.volts[0] - r.volts[1];
                }
            }
        }
        for (i, _, _, r) in branches {
            if nets[i].len() == 2 && row[i].has_difference() {
                row[i].current = Some(row[i].difference / r);
            }
        }
    }
    Ok(Report {
        nets,
        mode,
        rows: vec![row.into()],
        start: 0.,
    })
}

impl Report {
    pub fn time_at(&self, index: usize) -> f64 {
        match self.mode {
            Analysis::Transient(d) => self.start + d * index as f64 / (self.rows.len() - 1) as f64,
            _ => self.mode.frequency(index).unwrap_or(0.),
        }
    }
    pub fn meter_value(&self, c: &Value, i: usize, sample: usize) -> Option<f64> {
        let r = self.rows.get(sample)?.get(i)?;
        if !r.has_difference() {
            return None;
        }
        if ohmmeter(c) {
            return Some(r.difference.abs() / TEST_CURRENT);
        }
        let ac = c["meter_coupling"] == "AC";
        let read = |r: &Reading| {
            if c["meter_quantity"] == "A" {
                r.current
            } else {
                Some(r.difference)
            }
        };
        if matches!(self.mode, Analysis::Transient(_)) {
            // Samples have uniform spacing. Integrate the linear interpolant,
            // removing DC before squaring to avoid loss of small AC signals.
            let count = (self.rows.len() - 1) as f64;
            let mut mean = 0.;
            for p in self.rows.windows(2) {
                mean += (read(&p[0][i])? + read(&p[1][i])?) * 0.5 / count;
            }
            if !ac {
                return Some(mean);
            }
            let mut power = 0.;
            for p in self.rows.windows(2) {
                let a = read(&p[0][i])? - mean;
                let b = read(&p[1][i])? - mean;
                power += (a * a + a * b + b * b) / 3.;
            }
            return Some((power / count).sqrt());
        }
        if ac != r.ac {
            return Some(0.);
        }
        read(r)
    }
    pub fn csv(&self, s: &Value) -> String {
        let ac = self.mode.frequency(0).is_some();
        let mut out = String::from(if ac { "frequency_Hz" } else { "time_s" });
        for (c, r) in parts(s).iter().zip(self.rows[0].iter()) {
            let id = name(c).replace('"', "\"\"");
            for n in 1..=r.volts.len() {
                out.push_str(&format!(
                    ",\"{}({id}:{n})\"",
                    if r.logic { "bit" } else { "V" }
                ));
            }
            if ac {
                out.push_str(&format!(",\"Vrms({id}:1-2)\",\"phase_deg({id}:1-2)\""));
            }
            if r.channel_b.is_some() && ac {
                out.push_str(&format!(",\"Vrms({id}:3-4)\",\"phase_deg({id}:3-4)\""));
            }
            if r.current.is_some() {
                out.push_str(&format!(",\"I({id}:1)\""));
            }
            if r.sensor.is_some() {
                out.push_str(&format!(",\"input({id})\",\"R({id})\""));
            }
        }
        out.push('\n');
        for (index, row) in self.rows.iter().enumerate() {
            let t = self.time_at(index);
            out.push_str(&t.to_string());
            for r in row.iter().take(parts(s).len()) {
                for (j, n) in r.volts.iter().enumerate() {
                    if r.measured(j) {
                        out.push_str(&format!(",{n}"));
                    } else {
                        out.push(',');
                    }
                }
                if ac {
                    if r.has_difference() {
                        out.push_str(&format!(",{},", r.difference));
                    } else {
                        out.push_str(",,");
                    }
                    if let Some(p) = r.phase_deg {
                        out.push_str(&p.to_string());
                    }
                }
                if ac && let Some((v, phase)) = r.channel_b {
                    out.push_str(&format!(",{v},"));
                    if let Some(p) = phase {
                        out.push_str(&p.to_string());
                    }
                }
                if let Some(i) = r.current {
                    out.push_str(&format!(",{i}"));
                }
                if let Some((x, r)) = r.sensor {
                    out.push_str(&format!(",{x},{r}"));
                }
            }
            out.push('\n');
        }
        out
    }
}

fn diode(c: &Value) -> [f64; 8] {
    if let Some(d) = catalog::model(kind(c))["diode"].as_array() {
        let is = d[0].as_f64().unwrap();
        let vt = d[1].as_f64().unwrap() * 0.02585;
        return [
            is,
            vt,
            0.02585,
            5.,
            d[2].as_f64().unwrap(),
            d[3].as_f64().unwrap(),
            d[4].as_f64().unwrap(),
            vt * (vt / (SQRT_2 * is)).ln(),
        ];
    }
    let led = kind(c) == "LED";
    let (is, n) = if led {
        match string(c, "led_color") {
            "orange" => (1e-19, 2.1),
            "yellow" => (1e-20, 2.2),
            "green" => (1e-23, 2.5),
            "blue" | "white" => (1e-27, 3.),
            _ => (1e-18, 2.),
        }
    } else {
        (
            if kind(c) == "D" && value(c) > 0. {
                value(c)
            } else {
                1e-14
            },
            1.,
        )
    };
    let vt = 0.02585 * n;
    [
        is,
        vt,
        0.02585,
        if led { 5. } else { 2. },
        0.,
        0.,
        0.,
        vt * (vt / (SQRT_2 * is)).ln(),
    ]
}
fn impedance(c: &Value) -> (f64, f64) {
    if string(c, "z_mode") == "phasor" {
        let (sn, cs) = num(c, "z_phase", 0.).to_radians().sin_cos();
        let mag = num(c, "z_mag", 1.);
        (mag * cs, mag * sn)
    } else {
        (num(c, "z_real", 100.), num(c, "z_imag", 0.))
    }
}
fn resistance(c: &Value, x: f64) -> Option<f64> {
    Some(match kind(c) {
        "LAMP" => 100.,
        "R" => value(c),
        "POT" => (value(c) * num(c, "pot_wiper", 0.5)).max(1e-3),
        "SPST" => {
            if value(c) != 0. {
                1e-3
            } else {
                1e9
            }
        }
        "MULTIMETER" => {
            if c["meter_quantity"] == "A" {
                1e-3
            } else {
                1e7
            }
        }
        _ => return sensors::ohms(c, x),
    })
}

pub(crate) fn rms_mode(c: &Value) -> bool {
    // Legacy VAC files omitted ac_mode; PyQt6 opens those as RMS.
    c["ac_mode"]
        .as_str()
        .map_or(kind(c) == "VAC", |mode| mode == "rms")
}

pub fn source_peak(c: &Value) -> f64 {
    value(c) * if rms_mode(c) { SQRT_2 } else { 1. }
}

pub fn fastest(s: &Value) -> f64 {
    parts(s)
        .iter()
        .filter(|c| matches!(kind(c), "FGEN" | "VAC"))
        .map(|c| num(c, "frequency", 60.))
        .fold(0., f64::max)
}

fn samples_per_second(s: &Value) -> f64 {
    parts(s)
        .iter()
        .filter(|c| matches!(kind(c), "VAC" | "FGEN"))
        .map(|c| {
            // A narrow pulse needs at least two samples even at 1% duty.
            let duty = num(c, "fgen_duty", 0.5);
            let minimum = if c["fgen_waveform"] == "square" {
                64_f64.max(2. / duty.min(1. - duty))
            } else {
                64.
            };
            minimum * num(c, "frequency", 60.)
        })
        .fold(0., f64::max)
}
fn limit(s: &Value) -> f64 {
    (500000 / parts(s).len().max(1)).min(16384) as f64
}

// A spare source with an open terminal must not set the capture window
// for the circuit. Still solve and sample every source, including spare ones.
fn slowest_drive(s: &Value) -> f64 {
    let sources = || {
        parts(s)
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(kind(c), "FGEN" | "VAC"))
    };
    let slow = sources()
        .map(|(_, c)| num(c, "frequency", 60.))
        .fold(f64::INFINITY, f64::min);
    if slow >= fastest(s) {
        return slow;
    }
    let Ok((count, nets)) = nets(s) else {
        return slow;
    };
    let mut uses = vec![0; count];
    for (c, pins) in parts(s).iter().zip(&nets) {
        if matches!(
            kind(c),
            "NODE" | "PORT" | "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT"
        ) {
            continue;
        }
        for &n in pins.iter().filter(|&&n| n >= 0) {
            uses[n as usize] += 1;
        }
    }
    sources()
        .filter(|(i, c)| {
            !list(c, "probes").is_empty() || nets[*i].iter().all(|&n| n < 0 || uses[n as usize] > 1)
        })
        .map(|(_, c)| num(c, "frequency", 60.))
        .reduce(f64::min)
        .unwrap_or(slow)
}

pub(crate) const TORII_RC_STARTUP: &str = "torii-lm741-rc-v1";

fn rc_startup_marked(c: &Value) -> bool {
    kind(c) == "C" && c["oscillator_start"] == TORII_RC_STARTUP
}

// The marker moves with C1. Require the actual three RC stages and feedback
// to the same LM741 so copying a capacitor cannot change an unrelated circuit.
fn rc_oscillator_seed(s: &Value, nets: &[Vec<isize>]) -> Option<usize> {
    let components = parts(s);
    if components.len() > 160 {
        return None;
    }
    let connected = |k: &'static str| {
        components
            .iter()
            .zip(nets)
            .filter_map(move |(c, n)| (kind(c) == k).then_some(n.as_slice()))
    };
    let other_side = |pins: &[isize], node| match *pins {
        [a, b] if a == node => Some(b),
        [a, b] if b == node => Some(a),
        _ => None,
    };
    let resistor = |a, b| connected("R").any(|n| other_side(n, a) == Some(b));
    for (i, (c, net)) in components.iter().zip(nets).enumerate() {
        let [out, rc1] = net.as_slice() else { continue };
        let (out, rc1) = (*out, *rc1);
        if !rc_startup_marked(c) || out < 0 || rc1 < 0 || out == rc1 || !resistor(rc1, -1) {
            continue;
        }
        for amp in connected("LM741") {
            let [wanted_out, inv, -1, plus, minus] = *amp else {
                continue;
            };
            if wanted_out != out
                || inv < 0
                || [out, rc1].contains(&inv)
                || plus < 0
                || minus < 0
                || plus == minus
                || !resistor(out, inv)
            {
                continue;
            }
            for rc2 in connected("C").filter_map(|n| other_side(n, rc1)) {
                if rc2 < 0 || [out, rc1, inv].contains(&rc2) || !resistor(rc2, -1) {
                    continue;
                }
                if connected("C")
                    .filter_map(|n| other_side(n, rc2))
                    .any(|rc3| {
                        rc3 >= 0 && ![out, rc1, rc2, inv].contains(&rc3) && resistor(rc3, inv)
                    })
                {
                    return Some(i);
                }
            }
        }
    }
    None
}

// A common capture must include the slower generator too. Only shorten
// automatic timebases. Never silently change a requested manual interval.
pub fn automatic(s: &Value) -> Analysis {
    if parts(s).iter().any(ohmmeter) {
        return Analysis::Dc;
    }
    if crate::logic::standalone(parts(s))
        || parts(s)
            .iter()
            .any(|c| kind(c) == "CLK" && c["clk_running"] == true)
    {
        let hz = parts(s)
            .iter()
            .filter(|c| kind(c) == "CLK" && c["clk_running"] == true)
            .map(|c| num(c, "frequency", 1.))
            .reduce(f64::max);
        let scope = parts(s)
            .iter()
            .filter(|c| kind(c) == "OSC")
            .map(|c| num(c, "osc_time_div", 0.) * 20.)
            .fold(0., f64::max);
        if scope > 0. || (hz.is_none() && parts(s).iter().any(|c| kind(c) == "OSC")) {
            return Analysis::Transient(if scope > 0. { scope } else { 0.02 });
        }
        return hz.map_or(Analysis::Dc, |hz| {
            Analysis::Transient(0.05_f64.min(4. / hz))
        });
    }
    let slow = slowest_drive(s);
    let scopes = || parts(s).iter().filter(|c| kind(c) == "OSC");
    let manual = scopes()
        .filter_map(|c| c["osc_time_div"].as_f64())
        .fold(0., f64::max);
    let automatic = if slow.is_finite() {
        (8. / slow).min(limit(s) / samples_per_second(s))
    } else if parts(s).iter().any(|c| {
        let drive = &c["sensor_drive"];
        sensors::heating(c)
            || drive["lag"] == true
            || matches!(string(drive, "mode"), "step" | "ramp" | "cycle")
    }) {
        0.05
    } else if parts(s).iter().any(rc_startup_marked)
        && nets(s).is_ok_and(|(_, connections)| rc_oscillator_seed(s, &connections).is_some())
    {
        0.8
    } else if scopes().next().is_some() || parts(s).iter().any(|c| kind(c) == "IC555") {
        0.02
    } else {
        0.
    };
    let span = if manual > 0. && scopes().all(|c| c["osc_time_div"].is_number()) {
        20. * manual
    } else {
        automatic.max(20. * manual)
    };
    if span > 0. {
        Analysis::Transient(span)
    } else {
        Analysis::Dc
    }
}

impl Report {
    // Follow signal nets, keeping independent filters sharing ground separate.
    // This only selects the display timescale. Voltages always come from MNA.
    pub fn scope_frequency(&self, s: &Value, i: usize) -> f64 {
        let fallback = fastest(s);
        if parts(s)
            .iter()
            .filter(|c| matches!(kind(c), "FGEN" | "VAC"))
            .all(|c| num(c, "frequency", 60.) == fallback)
        {
            return fallback;
        }
        let mut connected = self.nets[i]
            .iter()
            .copied()
            .filter(|n| *n >= 0)
            .collect::<std::collections::HashSet<_>>();
        loop {
            let old = connected.len();
            for (c, pins) in parts(s).iter().zip(&self.nets) {
                if matches!(kind(c), "OSC" | "V" | "GND" | "MULTIMETER") {
                    continue;
                }
                let signal = if catalog::symbol(kind(c)) == "TL082" {
                    &pins[..3]
                } else {
                    pins.as_slice()
                };
                if signal.iter().any(|n| connected.contains(n)) {
                    connected.extend(signal.iter().copied().filter(|n| *n >= 0));
                }
            }
            if connected.len() == old {
                break;
            }
        }
        let hz = parts(s)
            .iter()
            .zip(&self.nets)
            .filter(|(c, pins)| {
                matches!(kind(c), "FGEN" | "VAC") && pins.iter().any(|n| connected.contains(n))
            })
            .map(|(c, _)| num(c, "frequency", 60.))
            .fold(0., f64::max);
        if hz > 0. { hz } else { fallback }
    }
    pub fn led_current(&self, i: usize) -> Option<f64> {
        if !matches!(self.mode, Analysis::Transient(_)) {
            return None;
        }
        // Average only forward conduction over the latter half of the capture.
        // Keep cursor readings and CSV samples instantaneous.
        let last = self.rows.len().checked_sub(1)?;
        let start = last / 2;
        let mut sum = 0.;
        for row in &self.rows[start..last] {
            sum += row[i].current?.max(0.);
        }
        Some(sum / (last - start) as f64)
    }
}

pub fn run(s: &Value, mode: Analysis) -> Result<Report, String> {
    if let Analysis::Sweep(low, high) = mode
        && !(low > 0. && low < high && high.is_finite())
    {
        return Err("El barrido requiere 0 < inicio < fin en Hz".into());
    }
    let cs = parts(s);
    if let Some(i) = cs.iter().position(ohmmeter) {
        return resistance_test(s, i, mode);
    }
    if crate::logic::standalone(cs) {
        return crate::logic::Digital::new(cs, nets(s)?.1, mode)?.advance();
    }
    Analog::new(s, mode, None)?.advance(s)
}

const OPEN: isize = -2;

// Bode builds the analog-only netlist, unlike a live mixed simulation.
fn digital_only_for_bode(k: &str) -> bool {
    crate::logic::digital(k)
        || matches!(
            k,
            "IC555" | "ADC_BRIDGE" | "DAC_BRIDGE" | "COMPARATOR" | "PWM"
        )
}

pub struct Analog {
    sys: Circuit,
    power: std::collections::BTreeMap<usize, crate::boards::PowerReading>,
    mixed: Option<Box<crate::logic::Bridge>>,
    branches: Vec<Option<usize>>,
    commands: Vec<usize>,
    states: Vec<f64>,
    steps: usize,
    dt: f64,
    origin: f64,
    next: u64,
    report: Report,
    previous: Option<Arc<[Reading]>>,
}

impl Analog {
    pub fn new(s: &Value, mode: Analysis, prior: Option<&Self>) -> Result<Self, String> {
        Self::build(s, mode, prior, false)
    }
    fn build(
        s: &Value,
        mode: Analysis,
        prior: Option<&Self>,
        analog_only: bool,
    ) -> Result<Self, String> {
        let cs = parts(s);
        let (_, mut nets) = nets(s)?;
        let mut supplies = crate::boards::power::supplies(cs, &nets)?;
        // Keep only nets that appear in an electrical element. An ideal scope
        // observes existing nodes, but its free terminals must not add zero rows.
        let mut mixed = if analog_only {
            None
        } else {
            crate::logic::Bridge::new(cs, &nets, mode)?.map(Box::new)
        };
        let mut indices = std::collections::BTreeMap::new();
        for (c, pins) in cs.iter().zip(&nets) {
            if analog_only && digital_only_for_bode(kind(c)) {
                continue;
            }
            if crate::logic::digital(kind(c)) || crate::logic::converter(kind(c)) {
                if kind(c) == "DAC_BRIDGE" && pins[0] >= 0 {
                    let id = indices.len() as isize;
                    indices.entry(pins[0]).or_insert(id);
                }
                for &n in pins
                    .iter()
                    .filter(|&&p| p >= 0 && mixed.as_ref().is_some_and(|b| b.drives(p)))
                {
                    let id = indices.len() as isize;
                    indices.entry(n).or_insert(id);
                }
                continue;
            }
            if let Some(nodes) = crate::boards::power::electrical(c, pins) {
                for n in nodes.into_iter().filter(|n| *n >= 0) {
                    let id = indices.len() as isize;
                    indices.entry(n).or_insert(id);
                }
                continue;
            }
            if matches!(
                kind(c),
                "NODE" | "PORT" | "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "OSC" | "KEYPAD4X4"
            ) {
                continue;
            }
            for &n in pins.iter().filter(|&&p| p >= 0) {
                let id = indices.len() as isize;
                indices.entry(n).or_insert(id);
            }
        }
        let nodes = indices.len();
        for b in supplies.values_mut() {
            b.remap(&indices);
        }
        for n in nets.iter_mut().flatten().filter(|p| **p >= 0) {
            *n = indices.get(n).copied().unwrap_or(OPEN);
        }
        if matches!(mode, Analysis::Transient(_) | Analysis::Sweep(..))
            && (cs.len() > 160 || nodes > 100)
        {
            return Err("Análisis limitado a 160 elementos y 100 nodos".into());
        }
        let mut sys = Circuit::new(nodes)?;
        let mut branches = vec![];
        let states = cs.iter().map(value).collect::<Vec<_>>();
        let mut commands = vec![];
        let mut index = 0;
        for (i, (c, n)) in cs.iter().zip(&nets).enumerate() {
            let v = value(c);
            let id = kind(c);
            let k = catalog::symbol(id);
            let model = catalog::model(id);
            commands.push(index);
            if supplies.contains_key(&i)
                || id == "KEYPAD4X4"
                || (analog_only && digital_only_for_bode(id))
            {
                branches.push(None);
                continue;
            }
            let mut add = |op, p: &[isize], args: &[f64]| {
                index += 1;
                sys.push(op, p, args)
            };
            let mut flicker = None;
            if !c["external_definition"].is_null()
                || (!c["spice_transistor_model"].is_null()
                    && !matches!(k, "BJT_NPN" | "BJT_PNP" | "NMOS" | "PMOS"))
                || (!c["spice_diode_model"].is_null() && id != "D")
            {
                return Err(format!(
                    "{} utiliza un modelo externo pendiente de migración",
                    name(c)
                ));
            }
            // These two R aliases store degrees Celsius, not ohms. Their
            // converted resistance is still checked for positive/finite below.
            let temperature_resistance = k == "R"
                && c["value"].is_number()
                && (model["RTD_RESISTANCES"].is_number() || model["NTC_MODELS"].is_array());
            if matches!(
                k,
                "C" | "L" | "R" | "POT" | "NMOS" | "PMOS" | "BJT_NPN" | "BJT_PNP"
            ) && v <= 0.
                && !temperature_resistance
            {
                return Err(format!("{} requiere un valor positivo", name(c)));
            }
            if matches!(k, "FGEN" | "VAC") {
                if num(c, "frequency", 60.) <= 0. || v < 0. {
                    return Err(format!("{} · Frecuencia o amplitud inválida", name(c)));
                }
                match string(c, "fgen_waveform") {
                    "sin" | "" | "triangle" => (),
                    "square" if (0.01..=0.99).contains(&num(c, "fgen_duty", 0.5)) => (),
                    _ => {
                        return Err(format!(
                            "{} · Forma de onda o ciclo de trabajo inválido",
                            name(c)
                        ));
                    }
                }
            }
            let b = if let Some(r) = resistance(c, states[i]) {
                if !(r > 0. && r.is_finite()) {
                    return Err(format!("Resistencia inválida en {}", name(c)));
                }
                if k == "MULTIMETER" && !matches!(string(c, "meter_quantity"), "V" | "A" | "") {
                    return Err("Multímetro disponible en V y A".into());
                }
                add(12, n, &[r])?
            } else if let Some(a) = model["FIXED_REGULATORS"].as_array() {
                add(
                    18,
                    n,
                    &[
                        a[0].as_f64().unwrap(),
                        a[1].as_f64().unwrap(),
                        a[2].as_f64().unwrap(),
                    ],
                )?
            } else if let Some(a) = model["OP_AMPS"].as_array() {
                add(
                    11,
                    &[n[0], n[4], n[3], n[2], n[1]],
                    &[
                        v,
                        0.,
                        a[0].as_f64().unwrap(),
                        a[1].as_f64().unwrap(),
                        a[2].as_f64().unwrap(),
                    ],
                )?
            } else if let Some(a) = model["VOLTAGE_SENSORS"].as_array() {
                let (lo, hi) = sensors::range(c).unwrap();
                add(
                    11,
                    &[n[0], n[1], n[2], -1, -1],
                    &[
                        0.,
                        a[1].as_f64().unwrap() + v.clamp(lo, hi) * a[2].as_f64().unwrap(),
                        a[0].as_f64().unwrap(),
                        0.,
                        0.,
                    ],
                )?
            } else {
                match k {
                    "RELAY" => {
                        let th = num(c, "relay_activation_voltage", 3.);
                        add(6, n, &[v.max(0.001), th, th * 0.6])?
                    }
                    "DPDT" | "SPDT" | "SPDT3" => {
                        for (a, b, on) in changeover(c) {
                            add(14, &[n[a], n[b]], &[if on { 1. } else { 0. }])?;
                        }
                        None
                    }
                    "XFMR_CT" => {
                        let ratio = num(c, "xfmr_ratio", 1.) * 2.;
                        for (a, b) in [(2, 4), (4, 3)] {
                            add(17, &[n[0], n[1], n[a], n[b]], &[ratio, 2e-3])?;
                        }
                        None
                    }
                    "GND" | "NODE" | "PORT" | "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT"
                    | "OSC" => None,
                    id if crate::logic::digital(id) || crate::logic::converter(id) => None,
                    "V" => add(1, &[n[1], n[0]], &[v, 0.])?,
                    "I" => add(2, n, &[v, 0.])?,
                    "C" => add(3, n, &[v])?,
                    "L" => add(4, n, &[v])?,
                    "VAC" | "FGEN" => add(
                        5,
                        &[n[1], n[0]],
                        &[
                            v,
                            num(c, "frequency", 60.),
                            num(c, "phase_deg", 0.),
                            num(c, "fgen_offset", num(c, "spice_dc_bias", 0.)),
                            num(c, "fgen_duty", 0.5),
                            match string(c, "fgen_waveform") {
                                "square" => 1.,
                                "triangle" => 2.,
                                _ => 0.,
                            },
                            if rms_mode(c) { 1. } else { 0. },
                        ],
                    )?,
                    "D" | "LED" => {
                        add(10, n, &spice_models::diode(c)?.unwrap_or_else(|| diode(c)))?
                    }
                    "BJT_NPN" | "BJT_PNP" | "NMOS" | "PMOS" => {
                        flicker = Some(spice_models::transistor(c, k, n, &mut add)?);
                        None
                    }
                    "IC555" => add(7, n, &[])?,
                    "OPAMP" | "TL082" => add(
                        16,
                        &[n[0], n[2], n[1], -1],
                        &[if v > 0. { v } else { 1e5 }, 1e12, 75.],
                    )?,
                    "Z" => {
                        let (r, x) = impedance(c);
                        add(15, n, &[r, x])?
                    }
                    "XFMR" => add(17, n, &[num(c, "xfmr_ratio", 1.), 1e-3])?,
                    "BRIDGE" => {
                        for (a, b) in [(0, 2), (1, 2), (3, 0), (3, 1)] {
                            add(10, &[n[a], n[b]], &diode(c))?;
                        }
                        None
                    }
                    _ => return Err(format!("{} ({k}) aún no tiene simulación en Rust", name(c))),
                }
            };
            if let Some(spectrum) = flicker {
                sys.set_flicker(commands[i], spectrum)?;
            }
            branches.push(b);
        }

        if let Some(bridge) = mixed.as_mut() {
            bridge.stamp(&mut sys, &indices, index)?;
        }
        let power = crate::boards::power::resolve(&mut sys, &supplies, |sys| {
            sys.dc()?;
            if let Some(bridge) = mixed.as_mut() {
                bridge.bias(sys)?;
            }
            Ok(())
        })?;
        let (steps, dt) = if let Analysis::Transient(duration) = mode {
            if !(duration > 0. && duration.is_finite()) {
                return Err("Duración inválida".into());
            }
            let mut count = 400.;
            for c in cs {
                if kind(c) == "CLK" && c["clk_running"] == true {
                    count = f64::max(count, duration * num(c, "frequency", 1.) * 64.);
                }
                let p = &c["sensor_drive"];
                if sensors::heating(c) || p["lag"] == true {
                    count = f64::max(count, duration * 20. / num(p, "tau", 0.1));
                }
                if matches!(string(p, "mode"), "cycle" | "ramp") {
                    count = f64::max(count, duration * 64. / num(p, "duration", 1.));
                }
            }
            let rate = samples_per_second(s);
            count = count
                .max(duration * rate)
                .max((duration * fastest(s) * 256.).min(2048.));
            if count > limit(s) + 1e-9 {
                return Err(if rate > 0. && duration * rate > limit(s) {
                    format!(
                        "Intervalo demasiado largo. Usa hasta {} por división o {} de captura.",
                        si(limit(s) / rate / 20., "s"),
                        si(limit(s) / rate, "s")
                    )
                } else {
                    "Acorta el intervalo para resolver la señal con suficiente precisión".into()
                });
            }
            let count = (count - 1e-9).ceil() as usize;
            (count, duration / count as f64)
        } else if matches!(mode, Analysis::Sweep(..)) {
            (SWEEP_STEPS, 0.)
        } else {
            (0, 0.)
        };
        let seed = if dt > 0. && !analog_only {
            rc_oscillator_seed(s, &nets).map(|part| nets[part][1] as usize)
        } else {
            None
        };
        if seed.is_some() {
            // Re-enable it on compatible solver rebuilds without perturbing the
            // already evolved state a second time.
            sys.prefer_trapezoidal();
        }
        let mut origin = 0.;
        let mut previous = None;
        if let Some(old) = prior
            .filter(|_| mixed.is_none())
            .filter(|old| dt > 0. && old.report.nets == nets)
            && let Some(last) = old.report.rows.last()
            && sys.resume_from(&old.sys)
        {
            origin = old.report.time_at(old.steps);
            previous = Some(last.clone());
        } else {
            if let Some(node) = seed {
                sys.start_oscillation(node, 0.010)?;
            } else if power.is_empty() && (mode.frequency(0).is_none() || sys.needs_ac_bias()) {
                sys.dc()?;
            }
            if let Some(bridge) = mixed.as_mut() {
                bridge.bias(&mut sys)?;
            }
            // DC bias is not the first sample of a phased or pulsed source.
            if dt > 0. && fastest(s) > 0. {
                sys.step(0., dt * 1e-6)?;
            }
        }
        Ok(Self {
            sys,
            power,
            mixed,
            branches,
            commands,
            states,
            steps,
            dt,
            origin,
            next: u64::from(previous.is_some()),
            report: Report {
                nets,
                mode,
                rows: Vec::with_capacity(steps + 1),
                start: origin,
            },
            previous,
        })
    }

    // The first acquisition fills a window. Subsequent updates retain the
    // overlap, advance only NEW samples, and keep absolute time across edits.
    pub fn advance(&mut self, s: &Value) -> Result<Report, String> {
        let cs = parts(s);
        let dt = self.dt;
        let mode = self.report.mode;
        let rows = &mut self.report.rows;
        if !rows.is_empty() {
            let batch = ((0.05 / dt).ceil() as usize).clamp(1, 400).min(self.steps);
            rows.drain(..batch);
        }
        self.report.start = self.origin + (self.next - rows.len() as u64) as f64 * dt;
        let sys = &mut self.sys;
        let commands = &self.commands;
        let states = &mut self.states;
        let branches = &self.branches;
        let nets = &self.report.nets;
        for step in rows.len()..=self.steps {
            let t = self.origin + self.next as f64 * dt;
            let hz = mode.frequency(step);
            let ac = hz
                .map(|f| sys.ac(f).map_err(|e| format!("{e} · {}", si(f, "Hz"))))
                .transpose()?;
            if dt > 0.
                && let Some(last) = rows.last().or(self.previous.as_ref())
            {
                for (i, c) in cs.iter().enumerate() {
                    if sensors::is_generic(kind(c))
                        && let Some((old, r)) = last[i].sensor
                    {
                        let w = last[i].difference.powi(2) / r;
                        states[i] = sensors::advance(c, old, w, t, dt);
                        sys.set_resistance(commands[i], sensors::ohms(c, states[i]).unwrap())?;
                    }
                }
                if let Some(bridge) = self.mixed.as_mut() {
                    bridge.drive(sys, t)?;
                }
                sys.step(t, dt)
                    .map_err(|e| format!("{e} en t = {}", si(t, "s")))?;
            }
            let x = sys.solution();
            let mut row = Vec::with_capacity(cs.len());
            for (i, (c, n)) in cs.iter().zip(nets).enumerate() {
                let volts = n
                    .iter()
                    .map(|&j| {
                        if j < 0 {
                            0.
                        } else if let Some(z) = &ac {
                            z[j as usize].norm()
                        } else {
                            x[j as usize]
                        }
                    })
                    .collect::<Vec<_>>();
                let open = n
                    .iter()
                    .enumerate()
                    .filter(|&(_, id)| *id == OPEN)
                    .fold(0u8, |bits, (i, _)| {
                        bits | 1u8.checked_shl(i as u32).unwrap_or_default()
                    });
                // Subtract complex voltages before taking either the RMS magnitude
                // or phase. The scope inputs are differential on both channels.
                let differential = |j: usize| {
                    if let Some(z) = &ac {
                        let at = |i: usize| {
                            n.get(i)
                                .filter(|&&node| node >= 0)
                                .map(|&node| z[node as usize])
                                .unwrap_or_default()
                        };
                        let v = at(j) - at(j + 1);
                        let mag = v.norm();
                        (mag, (mag > 0.).then(|| v.im.atan2(v.re).to_degrees()))
                    } else {
                        (volts[j] - volts.get(j + 1).copied().unwrap_or(0.), None)
                    }
                };
                let (diff, phase_deg) = if open & 3 == 0 {
                    differential(0)
                } else {
                    (0., None)
                };
                let channel_b = (kind(c) == "OSC" && open & 12 == 0).then(|| differential(2));
                let current = if let Some(r) = resistance(c, states[i]) {
                    Some(diff / r)
                } else {
                    match catalog::symbol(kind(c)) {
                        "V" | "VAC" | "FGEN" => {
                            branches[i].map(|b| ac.as_ref().map_or(-x[b], |z| z[b].norm()))
                        }
                        "I" => Some(if ac.is_some() { 0. } else { value(c) }),
                        "L" => branches[i].map(|b| {
                            if let Some(f) = hz {
                                diff / (TAU * f * value(c))
                            } else {
                                x[b]
                            }
                        }),
                        "C" => Some(if let Some(f) = hz {
                            diff * TAU * f * value(c)
                        } else {
                            sys.capacitor_current(commands[i]).expect("capacitor stamp")
                        }),
                        "D" | "LED" if ac.is_none() => Some(diode_current(&diode(c), diff)),
                        "Z" => {
                            let (r, x) = impedance(c);
                            let d = if ac.is_some() { r.hypot(x) } else { r };
                            (d.abs() > 1e-12).then(|| diff / d)
                        }
                        _ => None,
                    }
                };
                let sensor = sensors::ohms(c, states[i]).map(|r| (states[i], r));
                // VAC/FGEN: pin 2 is positive, branch current points into that
                // terminal. Power delivered to the circuit is -V * conj(I).
                let supplied = if matches!(kind(c), "VAC" | "FGEN") {
                    ac.as_ref().zip(branches[i]).map(|(z, b)| {
                        let v = |j: isize| z.get(j as usize).copied().unwrap_or_default();
                        let power = (v(n[0]) - v(n[1])) * z[b].conj();
                        [power.re, power.im]
                    })
                } else {
                    None
                };
                row.push(Reading {
                    supplied,
                    board_power: self.power.get(&i).copied(),
                    open,
                    channel_b,
                    logic: false,
                    ac: ac.is_some(),
                    phase_deg,
                    volts,
                    current,
                    difference: diff,
                    sensor,
                    relay_closed: if kind(c) == "RELAY" {
                        sys.relay_contact_closed(commands[i])
                    } else {
                        None
                    },
                });
            }
            rows.push(row.into());
            self.next += 1;
        }
        self.previous = None;
        Ok(self.report.clone())
    }
}
pub mod sweep;
