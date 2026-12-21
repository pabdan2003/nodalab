// SPDX-License-Identifier: MIT
//! NODALAB generic four-terminal MOS preview. All parameters are illustrative,
//! independent of any process library. Uses the schematic Level 1 channel.
use crate::{dense::DenseLu, mosfet::channel};
use serde::Deserialize;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const INVERTER: &str = include_str!("../../nodalab/assets/cmos-demo.spice");
pub const MAX_BYTES: usize = 512 * 1024;
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Card {
    Rc(String, String, String, f64),
    Fet(
        String,
        String,
        String,
        String,
        String,
        String,
        f64,
        f64,
        [f64; 4],
    ),
}

#[derive(Clone, Debug, Deserialize)]
pub struct Model {
    pub ports: Vec<String>,
    devices: Vec<Card>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Stimulus {
    pub pins: [String; 4],
    pub voltage: f64,
    pub period: f64,
    pub temp: f64,
    pub corner: String,
    pub seed: u32,
}
#[derive(Clone, Debug)]
pub struct Trace {
    pub time: Vec<f64>,
    pub input: Vec<f64>,
    pub output: Vec<f64>,
}
impl Model {
    pub fn parse(text: &str) -> Result<Self, String> {
        let m: Model = serde_json::from_value(super::pex(text)?).map_err(|e| e.to_string())?;
        if !(3..=4).contains(&m.ports.len()) || (m.has_mos() && m.ports.len() != 4) {
            return Err("Expected three RC ports or four CMOS ports".into());
        }
        Ok(m)
    }
    pub fn has_mos(&self) -> bool {
        self.devices.iter().any(|c| matches!(c, Card::Fet(..)))
    }
    pub fn counts(&self) -> [usize; 3] {
        let mut n = [0; 3];
        for c in &self.devices {
            n[match c {
                Card::Rc(k, ..) if k.starts_with('R') => 0,
                Card::Rc(..) => 1,
                _ => 2,
            }] += 1;
        }
        n
    }
}

impl Default for Stimulus {
    fn default() -> Self {
        Self {
            pins: ["A", "Y", "VSS", "VDD"].map(String::from),
            voltage: 1.2,
            period: 1e-9,
            temp: 27.,
            corner: "tt".into(),
            seed: 1,
        }
    }
}
struct Fet {
    pins: [usize; 4],
    channel: [f64; 5],
}
struct Network {
    // Ground, input and supply are prescribed. Output is the first unknown.
    size: usize,
    conductance: Vec<f64>,
    capacitance: Vec<f64>,
    mos: Vec<Fet>,
}
fn branch(m: &mut [f64], n: usize, a: usize, b: usize, g: f64) {
    m[a * n + a] += g;
    m[b * n + b] += g;
    m[a * n + b] -= g;
    m[b * n + a] -= g;
}
fn variation(seed: &mut u64) -> f64 {
    // Reproducible bounded parameter experiment, not a foundry distribution.
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*seed >> 32) as f64 / u32::MAX as f64 * 2. - 1.
}
impl Network {
    fn build(m: &Model, s: &Stimulus) -> Result<Self, String> {
        let [input, output, ground, vdd] = &s.pins;
        if !(0.01..=5.).contains(&s.voltage)
            || !(1e-12..=1e-3).contains(&s.period)
            || !(-40.0..=125.).contains(&s.temp)
            || !matches!(
                s.corner.as_str(),
                "tt" | "ss" | "ff" | "fs" | "sf" | "tt_stat"
            )
            || (s.corner == "tt_stat" && !(1..=2147483647).contains(&s.seed))
        {
            return Err("Invalid voltage, period, temperature, corner or seed".into());
        }
        let mut nodes =
            HashMap::from([(ground.clone(), 0), (input.clone(), 1), (output.clone(), 3)]);
        if !vdd.is_empty() && nodes.insert(vdd.clone(), 2).is_some() {
            return Err("Duplicate supply port".into());
        }
        if nodes.len() != if vdd.is_empty() { 3 } else { 4 }
            || nodes.len() != m.ports.len()
            || nodes.keys().any(|k| k.is_empty() || !m.ports.contains(k))
            || (vdd.is_empty() && m.has_mos())
            || nodes.get("0").is_some_and(|&i| i != 0)
        {
            return Err("Select distinct ports. Node 0 must be ground.".into());
        }
        if m.devices.is_empty() || m.devices.len() > 4096 {
            return Err("Invalid device count".into());
        }
        let mut n = 4;
        for card in &m.devices {
            let pins: &[&String] = match card {
                Card::Rc(_, a, b, ..) => &[a, b],
                Card::Fet(_, d, g, src, b, ..) => &[d, g, src, b],
            };
            for &pin in pins {
                if pin.is_empty() || (pin == "0" && ground != "0") {
                    return Err("Invalid ground reference".into());
                }
                nodes.entry(pin.clone()).or_insert_with(|| {
                    n += 1;
                    n - 1
                });
            }
        }
        if n > 128 {
            return Err("Transient preview limited to 128 nodes".into());
        }
        let mut net = Self {
            size: n,
            conductance: vec![0.; n * n],
            capacitance: vec![0.; n * n],
            mos: vec![],
        };
        let mut seed = u64::from(s.seed);
        for card in &m.devices {
            match card {
                Card::Rc(name, a, b, value) => {
                    if !value.is_finite() || *value <= 0. {
                        return Err(format!("Invalid value on {name}"));
                    }
                    let (mat, k) = match name.as_bytes().first() {
                        Some(b'R') => (&mut net.conductance, 1. / value),
                        Some(b'C') => (&mut net.capacitance, *value),
                        _ => return Err(format!("Unsupported device {name}")),
                    };
                    branch(mat, n, nodes[a], nodes[b], k);
                }
                Card::Fet(name, d, g, src, body, kind, w, l, geometry) => {
                    if !matches!(kind.as_str(), "NMOS" | "PMOS")
                        || ![w, l].iter().all(|x| (1e-9..=1.).contains(*x))
                        || geometry.iter().any(|v| !(0.0..=1.).contains(v))
                    {
                        return Err(format!("Invalid MOS geometry on {name}"));
                    }
                    let [d, g, src, b] = [d, g, src, body].map(|key| nodes[key]);
                    let p = kind == "PMOS";
                    let factor = match s.corner.as_str() {
                        "tt_stat" => variation(&mut seed),
                        "tt" => 0.,
                        c => {
                            if c.as_bytes()[usize::from(p)] == b'f' {
                                1.
                            } else {
                                -1.
                            }
                        }
                    };
                    let vt = 0.4 - 0.03 * factor - 0.001 * (s.temp - 27.);
                    let beta = if p { 90e-6 } else { 200e-6 }
                        * (w / l)
                        * (1. + 0.15 * factor)
                        * ((s.temp + 273.15) / 300.15).powf(-1.5);
                    net.mos.push(Fet {
                        pins: [d, g, src, b],
                        channel: [if p { -1. } else { 1. }, vt, beta, 0.035, 1.],
                    });
                    // Fixed gate and junction capacitances (SI units) in addition
                    // to the explicitly extracted interconnect capacitors.
                    for (i, terminal) in [src, d].into_iter().enumerate() {
                        branch(
                            &mut net.capacitance,
                            n,
                            g,
                            terminal,
                            0.5 * 0.008 * w * l + 2e-10 * w,
                        );
                        branch(
                            &mut net.capacitance,
                            n,
                            terminal,
                            b,
                            geometry[i] * 1e-3 + geometry[i + 2] * 2e-10,
                        );
                    }
                }
            }
        }
        Ok(net)
    }

    fn step(&self, prev: &[f64], input: f64, dt: Option<f64>) -> Result<Vec<f64>, String> {
        let n = self.size;
        let count = n - 3;
        let mut x = prev.to_vec();
        x[1] = input;
        let mut jac = vec![0.; count * count];
        let mut rhs = vec![0.; count];
        let mut delta = vec![0.; count];
        for _ in 0..64 {
            for (r, b) in rhs.iter_mut().enumerate() {
                *b = 0.;
                for c in 0..n {
                    let i = (r + 3) * n + c;
                    let g = self.conductance[i];
                    let h = dt.map_or(0., |dt| self.capacitance[i] / dt);
                    *b -= g * x[c] + h * (x[c] - prev[c]);
                    if c >= 3 {
                        jac[r * count + c - 3] = g + h;
                    }
                }
            }
            for fet in &self.mos {
                let [mut d, g, mut s, b] = fet.pins;
                let mut params = fet.channel;
                let sign = params[0];
                if sign * (x[d] - x[s]) < 0. {
                    std::mem::swap(&mut d, &mut s);
                }
                let vsb = sign * (x[s] - x[b]);
                let root = (0.65 + vsb.max(0.)).sqrt();
                params[1] += 0.4 * (root - 0.65_f64.sqrt());
                let (ids, gm, gd) = channel(&params, sign * (x[g] - x[s]), sign * (x[d] - x[s]));
                let gb = if vsb > 0. { gm * 0.2 / root } else { 0. };
                for (row, dir) in [(d, 1.), (s, -1.)] {
                    if row < 3 {
                        continue;
                    }
                    rhs[row - 3] -= dir * sign * ids;
                    for (col, k) in [(d, gd), (g, gm), (b, gb), (s, -gd - gm - gb)] {
                        if col >= 3 {
                            jac[(row - 3) * count + col - 3] += dir * k;
                        }
                    }
                }
            }
            if !DenseLu::new(count, &jac).is_some_and(|lu| lu.solve(&rhs, &mut delta)) {
                return Err("Singular circuit. Check floating terminals and DC paths.".into());
            }
            let max = delta.iter().map(|v| v.abs()).fold(0., f64::max);
            let scale = if max > 0.3 { 0.3 / max } else { 1. };
            for (v, d) in x[3..].iter_mut().zip(&delta) {
                *v += d * scale;
            }
            if max < 1e-8 && x.iter().all(|v| v.is_finite()) {
                return Ok(x);
            }
        }
        Err("MOS iteration did not converge".into())
    }
}

pub fn simulate(model: &Model, s: &Stimulus) -> Result<Trace, String> {
    let net = Network::build(model, s)?;
    let start = Instant::now();
    let mut x = vec![0.; net.size];
    x[2] = s.voltage;
    // Initial guess only. The DC operating point is solved before the pulse.
    x[3] = s.voltage / 2.;
    x = net.step(&x, 0., None)?;
    let mut trace = Trace {
        time: vec![0.],
        input: vec![0.],
        output: vec![x[3]],
    };
    let dt = s.period / 500.;
    for i in 1..=1000 {
        if start.elapsed() > Duration::from_secs(12) {
            return Err("Transient preview timed out".into());
        }
        let phase = i % 500;
        let gain = match phase {
            0..=5 => phase as f64 / 5.,
            6..=250 => 1.,
            251..=254 => (255 - phase) as f64 / 5.,
            _ => 0.,
        };
        let vin = s.voltage * gain;
        x = net
            .step(&x, vin, Some(dt))
            .map_err(|e| format!("Step {i}: {e}"))?;
        trace.time.push(dt * i as f64);
        trace.input.push(vin);
        trace.output.push(x[3]);
    }
    Ok(trace)
}

pub fn check_inverter() -> Result<(), String> {
    let m = Model::parse(INVERTER)?;
    for corner in ["tt", "ss", "ff", "fs", "sf", "tt_stat"] {
        let s = Stimulus {
            corner: corner.into(),
            ..Stimulus::default()
        };
        let t = simulate(&m, &s)?;
        if t.output[625].abs() > 0.1 || (t.output[875] - s.voltage).abs() > 0.1 {
            return Err(format!("Inverter validation failed: {corner}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverter_and_imported_parasitics() {
        check_inverter().unwrap();
        for text in [
            include_str!("../../nodalab/assets/inverter.spice"),
            include_str!("../../examples/asic/mask-inverter/INV.cdl"),
        ] {
            let m = Model::parse(text).unwrap();
            assert_eq!(m.counts()[2], 2);
            let t = simulate(&m, &Stimulus::default()).unwrap();
            assert!(t.output[625].abs() < 0.01 && (t.output[875] - 1.2).abs() < 0.01);
            assert_eq!(t.time.len(), 1001);
        }
    }
    #[test]
    fn response_depends_on_load_geometry_corner_and_temperature() {
        let run = |text: &str, c: &str, temp: f64, seed: u32| {
            let m = Model::parse(text).unwrap();
            let s = Stimulus {
                temp,
                seed,
                corner: c.into(),
                ..Default::default()
            };
            simulate(&m, &s).unwrap().output
        };
        let typical = run(INVERTER, "tt", 27., 1);
        for other in [
            run(&INVERTER.replace("12f", "30f"), "tt", 27., 1),
            run(&INVERTER.replace("1u", "500n"), "tt", 27., 1),
            run(INVERTER, "ss", 27., 1),
        ] {
            assert!(other[10] > typical[10]);
        }
        assert_ne!(typical, run(INVERTER, "tt", 85., 1));
        let sample = run(INVERTER, "tt_stat", 27., 7);
        assert_eq!(sample, run(INVERTER, "tt_stat", 27., 7));
        assert_ne!(sample, run(INVERTER, "tt_stat", 27., 8));
    }
    #[test]
    fn rc_step_matches_backward_euler_and_rejects_unsafe_or_incomplete_decks() {
        let text = ".subckt RC A Y VSS\nR1 A Y 1k\nC1 Y VSS 100f\n.ends";
        let m = Model::parse(text).unwrap();
        let mut s = Stimulus::default();
        s.pins[3].clear();
        let t = simulate(&m, &s).unwrap();
        let mut expected = 0.;
        for (&v, &y) in t.input.iter().zip(&t.output) {
            expected = (expected * 50. + v) / 51.;
            assert!((y - expected).abs() < 1e-10);
        }
        s.pins[1] = "A".into();
        assert!(simulate(&m, &s).is_err());
        for bad in [
            text.replace("R1", ".include"),
            text.replace(".ends", ".ends Wrong"),
            INVERTER.replace("1u", "1u W=1u"),
            INVERTER.replace("NMOS", "UNKNOWN"),
            INVERTER.replace("VDD VSS", "VDD VDD"),
        ] {
            assert!(Model::parse(&bad).is_err());
        }
        let floating = Model::parse(&INVERTER.replace("Rin A G", "Cin2 A G")).unwrap();
        assert!(simulate(&floating, &Stimulus::default()).is_err());
    }
}
