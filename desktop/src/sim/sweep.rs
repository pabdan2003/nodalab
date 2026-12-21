//! Finite sweeps use an isolated copy of the sheet and never edit the live solver.
use super::*;
use nodalab_engine::desktop::{NoiseProbe, band_rms};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

pub type Pin = (usize, usize);
pub const GROUND_PIN: Pin = (usize::MAX, 0);
pub fn nodes(s: &Value) -> Result<BTreeMap<String, Pin>, String> {
    let (_, net) = extract(s, false)?;
    let mut names = BTreeMap::new();
    for (i, (c, pins)) in parts(s).iter().zip(net).enumerate() {
        if matches!(kind(c), "OSC" | "NODE" | "GND") {
            continue;
        }
        for (j, n) in pins.into_iter().enumerate() {
            if n < 0 {
                continue;
            }
            let key = match kind(c) {
                "NET_LABEL_IN" | "NET_LABEL_OUT" => string(c, "sheet_label"),
                "IC555" => c["timer_nodes"][j].as_str().unwrap_or(""),
                _ => string(c, &format!("node{}", j + 1)),
            }
            .trim();
            let label = if key.is_empty() {
                format!("net_{}__p{}", name(c), j + 1)
            } else {
                key.into()
            };
            let candidate = (key.is_empty(), label, (i, j));
            let old = names.entry(n).or_insert_with(|| candidate.clone());
            if candidate < *old {
                *old = candidate;
            }
        }
    }
    Ok(names
        .into_values()
        .map(|(_, label, pin)| (label, pin))
        .collect())
}

#[derive(Clone, Debug)]
pub struct Request {
    pub ac: bool,
    pub source: usize,
    pub out: Pin,
    pub reference: Option<Pin>,
    pub start: f64,
    pub stop: f64,
    pub count: usize,
    pub log: bool,
    pub kelvin: Option<f64>,
    pub resistor: Option<usize>,
    pub load: Option<usize>,
}
#[derive(Debug)]
pub struct Sweep {
    pub points: Vec<[f64; 6]>, // Hz, gain, unwrapped phase, noise out/in, noise figure. DC uses only x,y.
    // Cursor uses the actual complex response, not the floored dB or the
    // unwrapped graph phase. Empty for DC (which has no Bode cursor).
    pub transfer: Vec<[f64; 2]>, // magnitude in V/V, principal phase in degrees
    pub headers: String,
    pub cutoff: Option<f64>,
    pub slope: f64,
    pub band: Option<[f64; 2]>,
    pub log: bool,
}
// Use the same x-axis as the plot. A trace exactly on the threshold
// contributes its first crossing only.
fn crossing(a: [f64; 2], b: [f64; 2], level: f64, log: bool) -> Option<f64> {
    if a[1] == b[1] || !level.is_finite() {
        return None;
    }
    let t = (level - a[1]) / (b[1] - a[1]);
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(if log {
        a[0] * (b[0] / a[0]).powf(t)
    } else {
        a[0] + (b[0] - a[0]) * t
    })
}

impl Sweep {
    /// Fraction of the full displayed x-axis -> nearest measured frequency
    /// in Hz. A logarithmic plot maps the pointer to Hz *before* snapping;
    /// rounding its sample index instead picks a different point near a decade.
    pub fn nearest_frequency_sample(&self, axis_fraction: f64) -> usize {
        let [Some(first), Some(last)] = [self.points.first(), self.points.last()] else {
            return 0;
        };
        let t = axis_fraction.clamp(0., 1.);
        let target = if self.log {
            first[0] * (last[0] / first[0]).powf(t)
        } else {
            first[0] + (last[0] - first[0]) * t
        };
        let next = self.points.partition_point(|row| row[0] < target);
        match next {
            0 => 0,
            i if i == self.points.len() => i - 1,
            i if target - self.points[i - 1][0] <= self.points[i][0] - target => i - 1,
            i => i,
        }
    }

    // Find the contiguous passband around the highest sampled gain. No
    // extrapolation when a cutoff lies beyond the measured frequency range.
    pub fn peak_band(&self) -> (f64, [Option<f64>; 2]) {
        let mut peak = 0;
        for (i, p) in self.points.iter().enumerate() {
            if p[1] > self.points[peak][1] {
                peak = i;
            }
        }
        let gain = self.points[peak][1];
        let at =
            |p: &[[f64; 6]]| crossing([p[0][0], p[0][1]], [p[1][0], p[1][1]], gain - 3., self.log);
        (
            gain,
            [
                self.points[..=peak].windows(2).rev().find_map(at),
                self.points[peak..].windows(2).find_map(at),
            ],
        )
    }

    pub fn csv(&self) -> String {
        let n = self.headers.split(',').count();
        let mut result = format!("{}\n", self.headers);
        for row in &self.points {
            result.push_str(
                &row[..n]
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            result.push('\n');
        }
        result
    }
}
impl Request {
    pub fn solve(&self, mut sheet: Value, cancel: &AtomicBool) -> Result<Sweep, String> {
        let (a, b, n) = (self.start, self.stop, self.count);
        let valid = if self.ac {
            (10..=5000).contains(&n) && a >= 1e-3 && b <= 1e9 && a < b
        } else {
            (2..=10001).contains(&n) && a != b && a.abs() <= 1e6 && b.abs() <= 1e6
        };
        if !valid {
            return Err("Rango o número de muestras inválido".into());
        }
        let source = parts(&sheet)
            .get(self.source)
            .ok_or("Selecciona una fuente")?;
        let unit = match (self.ac, kind(source)) {
            (true, "VAC" | "FGEN") | (false, "V") => "V",
            (false, "I") => "A",
            _ => return Err("Fuente incompatible".into()),
        };
        if self.ac {
            for (i, c) in sheet["components"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                if matches!(kind(c), "VAC" | "FGEN") {
                    c["value"] = Value::from(if i == self.source { 1. } else { 0. });
                    c["ac_mode"] = Value::from("rms");
                    c["phase_deg"] = Value::from(0.);
                    c["frequency"] = Value::from(1.);
                    c["fgen_waveform"] = Value::from("sin");
                    c["fgen_offset"] =
                        Value::from(num(c, "spice_dc_bias", num(c, "fgen_offset", 0.)));
                }
            }
        } else {
            sheet["components"][self.source]["value"] = Value::from(a);
        }
        if self.kelvin.is_some()
            && let Some(c) = parts(&sheet).iter().find(|c| {
                let id = kind(c);
                !digital_only_for_bode(id)
                    && !matches!(
                        catalog::symbol(id),
                        "R" | "L"
                            | "C"
                            | "V"
                            | "I"
                            | "VAC"
                            | "FGEN"
                            | "D"
                            | "LED"
                            | "BRIDGE"
                            | "BJT_NPN"
                            | "BJT_PNP"
                            | "NMOS"
                            | "PMOS"
                            | "LAMP"
                            | "MULTIMETER"
                            | "NODE"
                            | "OSC"
                            | "PORT"
                            | "SUBCKT"
                            | "GND"
                            | "NET_LABEL_IN"
                            | "NET_LABEL_OUT"
                    )
                    && sensors::ohms(c, value(c)).is_none()
            })
        {
            return Err(format!(
                "{} ({}) no tiene un modelo de ruido de pequeña señal",
                name(c),
                kind(c)
            ));
        }
        let mut solver = Analog::build(
            &sheet,
            if self.ac {
                Analysis::Sweep(a, b)
            } else {
                Analysis::Dc
            },
            None,
            self.ac,
        )?;
        let nets = &solver.report.nets;
        let pin = |(i, j): Pin| {
            if (i, j) == GROUND_PIN {
                return Ok(-1);
            }
            nets.get(i)
                .and_then(|p| p.get(j))
                .copied()
                .filter(|&id| id != OPEN)
                .ok_or("Nodo sin conexión")
        };
        let hi = pin(self.out)?;
        let lo = self.reference.map(pin).transpose()?.unwrap_or(-1);
        if hi == lo || (!self.ac && hi < 0) {
            return Err("Elige dos nodos distintos".into());
        }
        let mut headers = if self.ac {
            "frequency_hz,gain_db,phase_deg".into()
        } else {
            format!("source_{unit},node_V")
        };
        let noise = if let Some(kelvin) = self.kelvin {
            if !(0.01..=2273.15).contains(&kelvin) || !self.ac {
                return Err("Temperatura inválida".into());
            }
            if let Some(r) = self.resistor
                && (parts(&sheet).get(r).is_none_or(|c| kind(c) != "R")
                    || nets[r][0] == nets[r][1]
                    || nets[r]
                        .iter()
                        .filter(|p| nets[self.source].contains(p))
                        .count()
                        != 1)
            {
                return Err(
                    "La resistencia de entrada debe compartir un terminal con la fuente".into(),
                );
            }
            if let Some(r) = self.load
                && (self.resistor.is_none()
                    || self.resistor == Some(r)
                    || parts(&sheet).get(r).is_none_or(|c| kind(c) != "R")
                    || !nets[r].contains(&hi)
                    || !nets[r].contains(&lo))
            {
                return Err("Selecciona una carga entre salida y referencia".into());
            }
            headers.push_str(",output_noise_v_sqrt_hz,input_noise_v_sqrt_hz");
            if self.resistor.is_some() {
                headers.push_str(",noise_figure_db_290k");
            }
            Some(NoiseProbe {
                output: [hi, lo],
                source: solver.branches[self.source].ok_or("Fuente inválida")?,
                kelvin,
                reference: self.resistor.map(|r| solver.commands[r]),
                load: self.load.map(|r| solver.commands[r]),
            })
        } else {
            None
        };
        let mut points = Vec::<[f64; 6]>::with_capacity(n);
        let mut transfer = Vec::with_capacity(if self.ac { n } else { 0 });
        let mut previous = 0.;
        let mut cutoff = None;
        for i in 0..n {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelado".into());
            }
            let t = i as f64 / (n - 1) as f64;
            let x = if i == 0 {
                a
            } else if i == n - 1 {
                b
            } else if self.ac && self.log {
                a * (b / a).powf(t)
            } else {
                a + (b - a) * t
            };
            if self.ac {
                let (z, [out, input, nf]) = solver
                    .sys
                    .ac_sample(x, noise.as_ref())
                    .map_err(|e| format!("{e} · {x} Hz"))?;
                let at = |node: isize| z.get(node as usize).copied().unwrap_or_default();
                let h = at(hi) - at(lo);
                let magnitude = h.norm();
                let gain = 20. * magnitude.max(1e-30).log10();
                let mut phase = h.im.atan2(h.re).to_degrees();
                transfer.push([magnitude, phase]);
                if let Some(last) = points.last() {
                    phase += 360. * ((previous - phase) / 360.).round();
                    let level = points[0][1] - 3.;
                    if cutoff.is_none() {
                        // Qt's first -3 dB crossing is interpolated in log-frequency
                        // even when the acquisition grid is linearly spaced.
                        cutoff = crossing([last[0], last[1]], [x, gain], level, true);
                    }
                }
                previous = phase;
                points.push([x, gain, phase, out, input, nf]);
            } else {
                if i > 0 {
                    solver
                        .sys
                        .dc_source(solver.commands[self.source], x)
                        .map_err(|e| format!("{e} · {x} {unit}"))?;
                    if let Some(bridge) = solver.mixed.as_mut() {
                        bridge.bias(&mut solver.sys)?;
                    }
                }
                points.push([x, solver.sys.solution()[hi as usize], 0., 0., 0., 0.]);
            }
        }
        let slope = if self.ac {
            (points[n - 1][1] - points[n - 2][1]) / (b / points[n - 2][0]).log10()
        } else {
            0.
        };
        let band = noise.map(|_| {
            let column = |k: usize| points.iter().map(|p| p[k]).collect::<Vec<_>>();
            let hz = column(0);
            [band_rms(&hz, &column(3)), band_rms(&hz, &column(4))]
        });
        Ok(Sweep {
            points,
            transfer,
            headers,
            cutoff,
            slope,
            band,
            log: self.log,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn circuit() -> (Value, Request) {
        (
            json!({"components":[
            {"type":"VAC","name":"V1","node1":"0","node2":"in","x":0,"y":0,"value":7,"frequency":1000,"phase_deg":45},
            {"type":"R","name":"R1","node1":"in","node2":"out","x":240,"y":0,"value":1000},
            {"type":"C","name":"C1","node1":"out","node2":"0","x":500,"y":0,"value":1e-6},
            {"type":"FGEN","name":"G1","node1":"0","node2":"ref","x":740,"y":0,"value":32,"frequency":300,"phase_deg":60}
        ],"wires":[]}),
            Request {
                ac: true,
                source: 0,
                out: (1, 1),
                reference: Some((3, 1)),
                start: 1.,
                stop: 1e5,
                count: 401,
                log: true,
                kelvin: Some(300.),
                resistor: Some(1),
                load: None,
            },
        )
    }

    #[test]
    fn isolated_rc_response_and_thermal_noise() {
        let (s, req) = circuit();
        let sweep = req.solve(s.clone(), &AtomicBool::new(false)).unwrap();
        assert!((sweep.cutoff.unwrap() - 158.78).abs() < 0.05);
        let input = (4. * 1.380649e-23_f64 * 300. * 1000.).sqrt();
        for [hz, db, phase, out, noise, nf] in &sweep.points {
            let w = TAU * hz * 1e-3;
            assert!((db + 10. * (1. + w * w).log10()).abs() < 1e-6);
            assert!((phase + w.atan().to_degrees()).abs() < 1e-6);
            assert!((out * (1. + w * w).sqrt() / input - 1.).abs() < 1e-6);
            assert!((noise / input - 1.).abs() < 1e-6 && nf.abs() < 1e-6);
        }
        crate::tests::fixture("bode.csv", sweep.csv().as_bytes());
        crate::tests::fixture("band.json", json!(sweep.band).to_string().as_bytes());
        assert!(req.solve(s, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn bode_linear_sweep_cutoff_matches_qt_log_frequency_interpolation() {
        let (s, mut request) = circuit();
        request.start = 1.;
        request.stop = 1000.;
        request.count = 10;
        request.log = false;
        request.kelvin = None;
        let sweep = request.solve(s, &AtomicBool::new(false)).unwrap();
        // Qt BodeDialog._update_notable_points on the same 1 kΩ / 1 µF RC.
        // Compute this independently of the solver and its crossing routine.
        let gain = |f: f64| -10. * (1. + (TAU * f * 0.001).powi(2)).log10();
        let t = (gain(1.) - 3. - gain(112.)) / (gain(223.) - gain(112.));
        let expected = (1. - t) * 112_f64.ln() + t * 223_f64.ln();
        assert!((sweep.cutoff.unwrap() - expected.exp()).abs() < 1e-5);
        assert!((sweep.cutoff.unwrap() - (112. + t * 111.)).abs() > 5.);
    }

    #[test]
    fn bode_cursor_retains_principal_phase_and_unfloored_ratio() {
        let (mut s, mut req) = circuit();
        let chain = s["components"].as_array_mut().unwrap();
        chain.extend([
            json!({"type":"R","name":"R2","node1":"out","node2":"mid","x":980,"y":0,"value":1000}),
            json!({"type":"C","name":"C2","node1":"mid","node2":"0","x":1220,"y":0,"value":1e-6}),
            json!({"type":"R","name":"R3","node1":"mid","node2":"end","x":1460,"y":0,"value":1000}),
            json!({"type":"C","name":"C3","node1":"end","node2":"0","x":1700,"y":0,"value":1e-6}),
        ]);
        req.out = (6, 1);
        req.reference = None;
        req.kelvin = None;
        let sweep = req.solve(s.clone(), &AtomicBool::new(false)).unwrap();
        let [ratio, phase] = sweep.transfer.last().copied().unwrap();
        let last = sweep.points.last().unwrap();
        assert!(last[2] < -240. && (80.0..120.).contains(&phase));
        assert!((phase - last[2] - 360.).abs() < 1e-8);
        // Values read independently from the same three-stage Qt schematic.
        assert!((phase - 90.4559424).abs() < 0.001 && (ratio - 4.031e-9).abs() < 1e-12);
        crate::tests::fixture(
            "bode-cursor-phase.json",
            json!({
                "frequency_hz": last[0], "gain_db": last[1], "linear_ratio": ratio,
                "cursor_phase_deg": phase, "plot_phase_deg": last[2]
            })
            .to_string()
            .as_bytes(),
        );
        assert!((20. * ratio.log10() - last[1]).abs() < 1e-8);
        // Zero output from an independent, unexcited source: the plotted dB
        // floor must not be reported as a nonzero linear signal.
        req.out = (3, 1);
        let zero = req.solve(s, &AtomicBool::new(false)).unwrap();
        assert_eq!(zero.points[0][1], -600.);
        assert_eq!(zero.transfer[0][0], 0.);
    }

    #[test]
    fn reversed_bode_reference_keeps_noise_and_reverses_phase() {
        let (mut s, mut req) = circuit();
        s["components"].as_array_mut().unwrap().push(json!({
            "type":"R","name":"RLOAD","node1":"out","node2":"0","x":1000,"y":0,"value":10000.
        }));
        req.load = Some(4);
        req.reference = None;
        req.count = 101;
        req.log = false;
        req.stop = 10000.;
        let cancel = AtomicBool::new(false);
        let normal = req.solve(s.clone(), &cancel).unwrap();
        req.reference = Some(req.out);
        req.out = GROUND_PIN;
        let inverted = req.solve(s.clone(), &cancel).unwrap();
        for (a, b) in normal.points.iter().zip(&inverted.points) {
            for column in [0, 1, 3, 4, 5] {
                assert!((a[column] - b[column]).abs() <= 1e-8 * a[column].abs().max(1e-30));
            }
            assert!(((a[2] - b[2]).abs() - 180.).abs() < 1e-6);
        }
        let doc = json!({"version":"2.1","format":"nodalab-schematic","sheets":[s]});
        crate::tests::fixture("spice-inverted.csin", doc.to_string().as_bytes());
        crate::tests::fixture("spice-inverted.csv", inverted.csv().as_bytes());
        req.reference = None;
        assert!(req.solve(doc["sheets"][0].clone(), &cancel).is_err());
    }

    #[test]
    fn saved_spice_models_keep_parasitics_and_flicker_in_bode() {
        for (model, device, offset, out) in [
            (
                "diode",
                json!({"type":"D", "name":"D1", "node1":"base", "node2":"0", "value":1.2e-14, "x":800,"y":0,
                       "spice_diode_model":{"name":"DEMO_D","n":1.2,"rs":6.}}),
                0.72,
                (1, 1),
            ),
            (
                "bjt",
                json!({"type":"BJT_NPN", "name":"Q1", "node1":"out", "node2":"0", "node3":"base", "value":120.,"x":800,"y":0,
                       "spice_transistor_model":{"name":"DEMO_BJT","kind":"NPN","is":1e-15,"br":3.,"nf":1.04,"nr":1.2,"vaf":40.,
                       "kf":2e-9,"af":1.,"cje":12e-12,"cjc":4e-12,"tf":400e-12}}),
                0.72,
                (2, 1),
            ),
            (
                "mos3",
                json!({"type":"NMOS", "name":"M1", "node1":"out", "node2":"0", "node3":"base", "value":0.01,"x":800,"y":0,
                       "spice_transistor_model":{"name":"DEMO_MOS","kind":"NMOS","vto":0.9,"level":3,"theta":0.12,"vmax":25000.,
                       "u0":500., "kf":9e-26,"af":1.,"l":1e-6,"w":25e-6,"tox":50e-9,
                       "cgso":1e-7,"cgdo":2e-7,"cgbo":4e-8,"cbd":8e-12}}),
                1.8,
                (2, 1),
            ),
        ] {
            let c = "spice_transistor_model";
            let mut s = json!({"components":[
                {"type":"VAC","name":"V1","node1":"0","node2":"in","value":7.,"frequency":1000.,"spice_dc_bias":offset,"x":0,"y":0},
                {"type":"R","name":"R1","node1":"in","node2":"base","value":1000.,"x":200,"y":0},
                {"type":"R","name":"R2","node1":"supply","node2":"out","value":1000.,"x":400,"y":0},
                {"type":"V","name":"V2","node1":"0","node2":"supply","value":5.,"x":600,"y":0},
                device,
                {"type":"LOGIC_STATE","name":"LS1","node1":"unrelated","value":1.,"x":1000,"y":0}
            ],"wires":[]});
            let req = Request {
                ac: true,
                source: 0,
                out,
                reference: None,
                start: 1.,
                stop: 1e8,
                count: 101,
                log: true,
                kelvin: Some(300.),
                resistor: Some(1),
                load: None,
            };
            let cancel = AtomicBool::new(false);
            let result = req.solve(s.clone(), &cancel).unwrap();
            assert!(result.points.iter().flatten().all(|x| x.is_finite()));
            crate::tests::fixture(&format!("spice-{model}.csv"), result.csv().as_bytes());
            let document =
                json!({"version":"2.1","format":"nodalab-schematic","sheets":[s.clone()]});
            crate::tests::fixture(
                &format!("spice-{model}.csin"),
                document.to_string().as_bytes(),
            );
            if model != "diode" {
                let mut reverse = s.clone();
                let (variant, kind, model_kind) = if model == "bjt" {
                    ("pnp", "BJT_PNP", "PNP")
                } else {
                    ("pmos", "PMOS", "PMOS")
                };
                reverse["components"][0]["spice_dc_bias"] = json!(-offset);
                reverse["components"][3]["value"] = json!(-5.);
                reverse["components"][4]["type"] = json!(kind);
                reverse["components"][4][c]["kind"] = json!(model_kind);
                if kind == "PMOS" {
                    reverse["components"][4][c]["vto"] = json!(-0.9);
                }
                let mirrored = req.solve(reverse.clone(), &cancel).unwrap();
                assert!(mirrored.points.iter().flatten().all(|v| v.is_finite()));
                crate::tests::fixture(&format!("spice-{variant}.csv"), mirrored.csv().as_bytes());
                crate::tests::fixture(
                    &format!("spice-{variant}.csin"),
                    json!({"version":"2.1","format":"nodalab-schematic","sheets":[reverse]})
                        .to_string()
                        .as_bytes(),
                );
                s["components"][4][c]["kf"] = json!(0.);
                let no_flicker = req.solve(s.clone(), &cancel).unwrap();
                assert!(
                    result.points[0][3] > 2. * no_flicker.points[0][3],
                    "user-provided flicker must raise low-frequency noise: {model}"
                );
                assert_eq!(result.points[0][1], no_flicker.points[0][1]);
                for param in ["cje", "cjc", "tf", "cgso", "cgdo", "cgbo", "cbd"] {
                    s["components"][4][c][param] = json!(0.);
                }
                let no_cap = req.solve(s.clone(), &cancel).unwrap();
                assert!(
                    (result.points[100][1] - no_cap.points[100][1]).abs() > 1.,
                    "user-provided capacitances must affect high-frequency gain: {model}"
                );
                s["components"][4][c]["level"] = json!(7);
                if model == "mos3" {
                    assert!(req.solve(s, &cancel).is_err());
                }
            }
        }
    }

    #[test]
    fn descending_dc_divider() {
        let (mut s, mut req) = circuit();
        s["components"].as_array_mut().unwrap().pop();
        s["components"][0]["type"] = json!("V");
        s["components"][2]["type"] = json!("R");
        s["components"][2]["name"] = json!("R2");
        s["components"][2]["value"] = json!(2000);
        req.ac = false;
        req.reference = None;
        req.kelvin = None;
        req.resistor = None;
        req.start = 5.;
        req.stop = -5.;
        req.count = 101;
        req.log = false;
        let sweep = req.solve(s, &AtomicBool::new(false)).unwrap();
        for p in &sweep.points {
            assert!((p[1] - p[0] * 2. / 3.).abs() < 1e-6, "{p:?}");
        }
        crate::tests::fixture("dc.csv", sweep.csv().as_bytes());
    }
}

#[test]
fn cutoff_reference_handles_high_pass_band_pass_and_linear_axes() {
    let mut s = Sweep {
        points: vec![],
        transfer: vec![],
        headers: String::new(),
        cutoff: None,
        slope: 0.,
        band: None,
        log: false,
    };
    let point = |hz, gain| [hz, gain, 0., 0., 0., 0.];
    s.points = vec![point(10., -6.), point(100., 0.), point(1000., 0.)];
    assert_eq!(s.peak_band(), (0., [Some(55.), None]));
    s.points[2][1] = -6.;
    assert_eq!(s.peak_band(), (0., [Some(55.), Some(550.)]));
    s.log = true;
    let (_, edges) = s.peak_band();
    assert!((edges[0].unwrap() - 1000f64.sqrt()).abs() < 1e-10);
    assert!((edges[1].unwrap() - 100000f64.sqrt()).abs() < 1e-10);
    s.points[0][1] = 0.;
    assert!(s.peak_band().1[0].is_none());
}
