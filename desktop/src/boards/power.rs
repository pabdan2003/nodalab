//! SPDX-License-Identifier: MIT
//! DC equivalents of the five bundled board profiles, matching the schematic
//! reference. No firmware is required to measure a rail. Rails and loads share
//! the same MNA problem; reset and supply drop release output pins.
use crate::document::{kind, list, name, string};
use nodalab_engine::desktop::Circuit;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerState {
    Ready,
    Off,
    Reset,
    Overload,
}
#[derive(Clone, Copy, Debug)]
pub struct PowerReading {
    pub state: PowerState,
    pub volts: f64,
}
#[derive(Debug)]
pub(crate) enum Inputs {
    Avr {
        vin: isize,
        aux: isize,
    },
    Pico {
        vsys: isize,
        bus: isize,
        enable: isize,
        vref: isize,
    },
}
#[derive(Debug)]
pub(crate) struct Supply {
    rail: isize,
    reset: isize,
    input: Inputs,
    usb: bool,
    outputs: Vec<(isize, f64)>,
}
fn profile(c: &Value) -> Option<bool> {
    Some(match string(&c["external_definition"], "id") {
        "rp2040-40-pin" => true,
        "avr-328p-standard" | "avr-328p-compact" | "avr-2560-extended" | "avr-32u4-usb" => false,
        _ => return None,
    })
}
fn physical(profile: bool, label: &str) -> bool {
    if profile {
        matches!(
            label,
            "VBUS" | "VSYS" | "3V3_EN" | "3V3" | "RUN" | "ADC_VREF"
        )
    } else {
        matches!(label, "VIN" | "5V" | "RESET" | "3V3")
    }
}
/// Only electrical and driven header pins introduce an analog node. An unused
/// Mega header must not allocate 92 MNA unknowns. A wired input is allocated
/// by whatever external component actually drives or loads it.
pub(crate) fn electrical(c: &Value, ns: &[isize]) -> Option<BTreeSet<isize>> {
    let pico = profile(c)?;
    let geom = super::geometry(c)?;
    let mut nodes: BTreeSet<_> = geom
        .pins
        .iter()
        .zip(ns)
        .filter_map(|((p, _), &n)| physical(pico, name(p)).then_some(n))
        .collect();
    for (n, _) in drives(c, ns, &geom) {
        nodes.insert(n);
    }
    Some(nodes)
}
fn drives(c: &Value, ns: &[isize], geom: &super::Geometry<'_>) -> Vec<(isize, f64)> {
    // One stamp per physical GPIO, even if e.g. D13 and ICSP SCK are
    // named twice. Two genuinely different pins driving the same net each
    // retain their own source impedance.
    let mut out = BTreeMap::new();
    for pair in list(c, "_nodalab_gpio_outputs") {
        let (Some(i), Some(r)) = (
            pair[0].as_u64().and_then(|x| usize::try_from(x).ok()),
            pair[1].as_f64(),
        ) else {
            continue;
        };
        if !(0.0..=1.0).contains(&r) {
            continue;
        }
        let Some((spec, _)) = geom.pins.get(i) else {
            continue;
        };
        if let (Some(gpio), Some(&n)) = (spec["gpio"].as_u64(), ns.get(i)) {
            out.entry(gpio).or_insert((n, r));
        }
    }
    out.into_values().collect()
}
pub(crate) fn supplies(cs: &[Value], ns: &[Vec<isize>]) -> Result<BTreeMap<usize, Supply>, String> {
    if !cs.iter().any(|c| profile(c).is_some()) {
        return Ok(BTreeMap::new());
    }
    let mut uses = BTreeMap::<isize, usize>::new();
    let mut sources = BTreeSet::new();
    for (c, pins) in cs.iter().zip(ns) {
        for &n in pins {
            *uses.entry(n).or_default() += 1;
        }
        if kind(c) == "V" {
            sources.extend(pins.iter().copied().filter(|n| *n >= 0));
        }
    }
    let mut result = BTreeMap::new();
    for (i, (c, pins)) in cs.iter().zip(ns).enumerate() {
        let Some(pico) = profile(c) else { continue };
        let geom =
            super::geometry(c).ok_or_else(|| format!("{}: cabecera de placa inválida", name(c)))?;
        let get = |key: &str| {
            geom.pins
                .iter()
                .zip(pins)
                .find_map(|((p, _), &n)| (name(p) == key).then_some(n))
                .ok_or_else(|| format!("{}: falta el pin {key}", name(c)))
        };
        let rail = get(if pico { "3V3" } else { "5V" })?;
        let reset = get(if pico { "RUN" } else { "RESET" })?;
        let wired =
            |n: isize| n < 0 || uses.get(&n).is_some_and(|x| *x > 1) || sources.contains(&n);
        // Explicit rail supplies suppress the virtual USB cable in auto mode.
        let direct = rail < 0 || sources.contains(&rail);
        let (wiring, input) = if pico {
            let (vsys, bus) = (get("VSYS")?, get("VBUS")?);
            (
                wired(vsys) || wired(bus),
                Inputs::Pico {
                    vsys,
                    bus,
                    enable: get("3V3_EN")?,
                    vref: get("ADC_VREF")?,
                },
            )
        } else {
            let vin = get("VIN")?;
            (
                wired(vin),
                Inputs::Avr {
                    vin,
                    aux: get("3V3")?,
                },
            )
        };
        let usb = match string(&c["external_definition"], "supply_mode") {
            "usb" => true,
            "" | "auto" => !wiring && !direct,
            _ => false,
        };
        result.insert(
            i,
            Supply {
                rail,
                reset,
                input,
                usb,
                outputs: drives(c, pins, &geom),
            },
        );
    }
    Ok(result)
}
fn resistor(sys: &mut Circuit, a: isize, b: isize, r: f64) -> Result<(), String> {
    if a != b {
        sys.push(12, &[a, b], &[r])?;
    }
    Ok(())
}
// Norton equivalent of an ideal voltage source followed by its specified series
// resistance. A short to ground is well-defined; no parallel ideal sources.
fn drive(sys: &mut Circuit, n: isize, v: f64, r: f64) -> Result<(), String> {
    if n >= 0 {
        resistor(sys, n, -1, r)?;
        sys.push(2, &[-1, n], &[v / r, 0.0])?;
    }
    Ok(())
}
fn regulator(
    sys: &mut Circuit,
    src: isize,
    dst: isize,
    v: f64,
    dropout: f64,
) -> Result<(), String> {
    if src >= 0 && src != dst {
        sys.push(18, &[src, -1, dst], &[v, dropout, 0.0])?;
    }
    Ok(())
}
fn voltage(x: &[f64], n: isize) -> f64 {
    if n < 0 { 0. } else { x[n as usize] }
}
impl Supply {
    pub(crate) fn remap(&mut self, ids: &BTreeMap<isize, isize>) {
        let m = |n: &mut isize| {
            if *n >= 0 {
                *n = ids[n]
            }
        };
        m(&mut self.rail);
        m(&mut self.reset);
        match &mut self.input {
            Inputs::Avr { vin, aux, .. } => {
                m(vin);
                m(aux);
            }
            Inputs::Pico {
                vsys,
                bus,
                enable,
                vref,
            } => {
                m(vsys);
                m(bus);
                m(enable);
                m(vref);
            }
        }
        for (n, _) in &mut self.outputs {
            m(n);
        }
    }
    fn stamp(&self, sys: &mut Circuit) -> Result<(), String> {
        resistor(sys, self.rail, -1, 1e6)?;
        match self.input {
            Inputs::Avr { vin, aux } => {
                if self.usb {
                    drive(sys, self.rail, 5., 0.15)?
                }
                resistor(sys, vin, -1, 1e6)?;
                if !self.usb {
                    regulator(sys, vin, self.rail, 5., 1.1)?;
                }
                regulator(sys, self.rail, aux, 3.3, 0.3)?;
                resistor(sys, self.rail, self.reset, 1e4)?;
            }
            Inputs::Pico {
                vsys,
                bus,
                enable,
                vref,
            } => {
                if self.usb {
                    drive(sys, bus, 5., 0.15)?
                }
                resistor(sys, bus, -1, 1e6)?;
                resistor(sys, vsys, -1, 1e4)?;
                if bus >= 0 && bus != vsys {
                    let t = 1.2_f64 * 0.02585;
                    let is = 1e-7;
                    sys.push(
                        10,
                        &[bus, vsys],
                        &[
                            is,
                            t,
                            0.02585,
                            5.,
                            0.15,
                            0.,
                            0.,
                            t * (t / (std::f64::consts::SQRT_2 * is)).ln(),
                        ],
                    )?;
                }
                resistor(sys, vsys, enable, 1e5)?;
                resistor(sys, self.rail, self.reset, 5e4)?;
                resistor(sys, self.rail, vref, 200.)?;
            }
        }
        Ok(())
    }
    fn enabled(&self, x: &[f64]) -> bool {
        matches!(self.input,Inputs::Pico{vsys,enable,..} if (1.8..=5.5).contains(&voltage(x,vsys))&&voltage(x,enable)>1.)
    }
    fn read(&self, x: &[f64]) -> PowerReading {
        let volts = voltage(x, self.rail);
        let ok = match self.input {
            Inputs::Pico { .. } => (3.0..=3.6).contains(&volts),
            Inputs::Avr { .. } => (4.5..=5.5).contains(&volts),
        };
        let state = if !ok {
            PowerState::Off
        } else if voltage(x, self.reset) < 0.5 * volts {
            PowerState::Reset
        } else {
            PowerState::Ready
        };
        PowerReading { volts, state }
    }
    fn outputs(&self, sys: &mut Circuit, v: f64) -> Result<(), String> {
        for &(n, r) in &self.outputs {
            if r == 1. {
                resistor(sys, self.rail, n, 1.)?
            } else if r == 0. {
                resistor(sys, -1, n, 1.)?
            } else {
                drive(sys, n, r * v, 1.)?
            }
        }
        Ok(())
    }
}
/// Return the measured DC status; leave actual powered loads in 'sys' for the
/// normal report, subsequent transient samples, or small-signal linearization.
pub(crate) fn resolve(
    sys: &mut Circuit,
    boards: &BTreeMap<usize, Supply>,
    mut settle: impl FnMut(&mut Circuit) -> Result<(), String>,
) -> Result<BTreeMap<usize, PowerReading>, String> {
    let mut out = BTreeMap::new();
    if boards.is_empty() {
        return Ok(out);
    }
    for b in boards.values() {
        b.stamp(sys)?;
    }
    settle(sys)?;
    let enabled: Vec<_> = boards
        .values()
        .filter(|b| b.enabled(sys.solution()))
        .collect();
    if !enabled.is_empty() {
        for b in enabled {
            drive(sys, b.rail, 3.3, 0.08)?
        }
        settle(sys)?;
    }
    let mut active: BTreeSet<_> = boards
        .iter()
        .filter_map(|(&i, b)| (b.read(sys.solution()).state == PowerState::Ready).then_some(i))
        .collect();
    if boards.values().any(|b| !b.outputs.is_empty()) {
        let base = sys.stamp_count();
        for _ in 0..=boards.len() {
            sys.remove_output_stamps(base)?;
            for &i in &active {
                let b = &boards[&i];
                let volts = voltage(sys.solution(), b.rail);
                b.outputs(sys, volts)?;
            }
            settle(sys)?;
            let before = active.len();
            active.retain(|i| boards[i].read(sys.solution()).state == PowerState::Ready);
            if before == active.len() {
                break;
            }
        }
    }
    for (&i, b) in boards {
        let mut r = b.read(sys.solution());
        if r.state == PowerState::Ready && !active.contains(&i) {
            r.state = PowerState::Overload
        }
        out.insert(i, r);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        boards,
        sim::{self, Analysis},
    };
    use serde_json::json;

    fn fixture(
        profile: &str,
        mode: &str,
        inputs: &[(&str, f64)],
        load: f64,
        ratio: f64,
    ) -> (Value, usize) {
        let mut board = boards::make(&Value::Null, profile, (0., 0.));
        if !mode.is_empty() {
            board["external_definition"]["supply_mode"] = json!(mode)
        }
        let geom = boards::geometry(&board).unwrap();
        let numbers: BTreeMap<_, _> = geom
            .pins
            .iter()
            .enumerate()
            .map(|(i, (p, _))| (name(p).to_string(), i))
            .collect();
        let gpio = geom
            .pins
            .iter()
            .position(|(s, _)| s["gpio"].as_u64() == Some(0))
            .unwrap();
        let count = geom.pins.len();
        board["_nodalab_gpio_outputs"] = json!([[gpio, ratio]]);
        let mut cs = vec![board, json!({"type":"R","name":"LOAD","value":load})];
        let mut ns = vec![
            (0..count as isize).collect::<Vec<_>>(),
            vec![gpio as isize, -1],
        ];
        for &(label, v) in inputs {
            ns.push(vec![-1, numbers[label] as isize]);
            cs.push(json!({"type":"V","name":format!("V_{label}"),"value":v}));
        }
        (json!({"components":cs,"connections":ns}), gpio)
    }
    fn check(
        profile: &str,
        mode: &str,
        inputs: &[(&str, f64)],
        expected: PowerState,
        expected_out: f64,
    ) {
        let (s, gpio) = fixture(profile, mode, inputs, 1000., 1.);
        let rep =
            sim::run(&s, Analysis::Dc).unwrap_or_else(|e| panic!("{profile} {inputs:?}: {e}"));
        let row = &rep.rows[0];
        let power = row[0].board_power.unwrap();
        assert_eq!(power.state, expected, "{profile} {inputs:?}: {power:?}");
        assert!(
            (row[1].difference - expected_out).abs() < 0.02,
            "{profile} {inputs:?}: {} V",
            row[1].difference
        );
        assert!((row[1].difference - row[0].volts[gpio]).abs() < 1e-8);
        if expected == PowerState::Ready {
            assert!((power.volts - expected_out).abs() < 0.02)
        }
    }
    #[test]
    fn five_qt_dc_supply_profiles_drive_real_resistor_only_when_ready() {
        for profile in boards::TYPES {
            let pico = profile == "RP2040";
            let input = if pico { "VSYS" } else { "VIN" };
            let reset = if pico { "RUN" } else { "RESET" };
            let v = if pico { 3.3 } else { 5. };
            let supply = if pico { 3. } else { 9. };
            check(profile, "", &[], PowerState::Ready, v);
            check(profile, "", &[(reset, 0.)], PowerState::Reset, 0.);
            check(profile, "", &[(input, 0.)], PowerState::Off, 0.);
            check(profile, "", &[(input, supply)], PowerState::Ready, v);
            check(
                profile,
                "",
                &[(input, supply), (reset, 0.)],
                PowerState::Reset,
                0.,
            );
            if pico {
                check(
                    profile,
                    "",
                    &[(input, supply), ("3V3_EN", 0.)],
                    PowerState::Off,
                    0.,
                )
            } else {
                check(profile, "", &[(input, 3.)], PowerState::Off, 0.)
            }
            check(profile, "external", &[], PowerState::Off, 0.);
        }
    }
    #[test]
    fn usb_rails_and_loaded_gpio_match_pyqt_reference_within_ten_microvolts() {
        // Physical Qt reference (tests/test_board_power.py): actual MNA
        // operating point with the board driving HIGH into 1 kΩ to ground.
        for k in boards::TYPES {
            let (s, _) = fixture(k, "auto", &[], 1000., 1.);
            let r = sim::run(&s, Analysis::Dc).unwrap();
            let b = &r.rows[0][0];
            let pins = boards::geometry(&s["components"][0]).unwrap();
            let pin = |label: &str| {
                b.volts[pins
                    .pins
                    .iter()
                    .position(|(p, _)| name(p) == label)
                    .unwrap()]
            };
            let eq = |a: f64, e: f64| assert!((a - e).abs() < 1e-5, "{k}: {a} vs {e}");
            if k == "RP2040" {
                eq(pin("VBUS"), 4.99992818803);
                eq(pin("VSYS"), 4.73732065793);
                eq(pin("3V3"), 3.29973601980);
                eq(r.rows[0][1].difference, 3.29643957693);
            } else {
                eq(pin("5V"), 4.99925010899);
                eq(pin("3V3"), 3.29999999984);
                eq(r.rows[0][1].difference, 4.99425584815);
            }
        }
    }
    #[test]
    fn short_on_one_boards_output_does_not_release_other_boards_drivers() {
        let (a, _) = fixture("AVR_328P_STANDARD", "usb", &[], 0.01, 1.);
        let (b, _) = fixture("RP2040", "usb", &[], 1000., 1.);
        let components = [
            &a["components"][0],
            &a["components"][1],
            &b["components"][0],
            &b["components"][1],
        ];
        let mut ns: Vec<Vec<isize>> = serde_json::from_value(a["connections"].clone()).unwrap();
        let mut extra: Vec<Vec<isize>> = serde_json::from_value(b["connections"].clone()).unwrap();
        for n in extra.iter_mut().flatten().filter(|n| **n >= 0) {
            *n += 128;
        }
        ns.extend(extra);
        let r = sim::run(
            &json!({"components":components,"connections":ns}),
            Analysis::Dc,
        )
        .unwrap();
        assert_eq!(
            r.rows[0][0].board_power.unwrap().state,
            PowerState::Overload
        );
        assert!(r.rows[0][1].difference.abs() < 1e-7);
        assert_eq!(r.rows[0][2].board_power.unwrap().state, PowerState::Ready);
        assert!((r.rows[0][3].difference - 3.29643957693).abs() < 1e-5);
    }
    #[test]
    fn pico_vbus_external_rail_pwm_and_overload_use_solved_dc() {
        check(
            "RP2040",
            "external",
            &[("VBUS", 5.)],
            PowerState::Ready,
            3.3,
        );
        check("RP2040", "external", &[("VSYS", 6.)], PowerState::Off, 0.);
        check(
            "AVR_328P_STANDARD",
            "auto",
            &[("5V", 4.8)],
            PowerState::Ready,
            4.8,
        );
        let (s, _) = fixture("AVR_328P_STANDARD", "usb", &[], 0.01, 1.);
        let rep = sim::run(&s, Analysis::Dc).unwrap();
        assert_eq!(
            rep.rows[0][0].board_power.unwrap().state,
            PowerState::Overload
        );
        assert!(rep.rows[0][1].difference.abs() < 1e-7);
        let (s, _) = fixture("AVR_328P_STANDARD", "auto", &[("5V", 4.8)], 1000., 0.25);
        let rep = sim::run(&s, Analysis::Dc).unwrap();
        assert!((rep.rows[0][1].difference - 1.2 * 1000. / 1001.).abs() < 1e-5);
    }
    #[test]
    fn reset_releases_gpio_to_external_pullup_without_grounding_it() {
        let (mut s, gpio) = fixture("RP2040", "usb", &[("RUN", 0.)], 1000., 0.);
        let cs = s["components"].as_array_mut().unwrap();
        cs.push(json!({"type":"V","name":"EXT","value":2.7}));
        let nets = s["connections"].as_array_mut().unwrap();
        nets[1] = json!([gpio, 111]);
        nets.push(json!([-1, 111]));
        let rep = sim::run(&s, Analysis::Dc).unwrap();
        assert_eq!(rep.rows[0][0].board_power.unwrap().state, PowerState::Reset);
        assert!((rep.rows[0][0].volts[gpio] - 2.7).abs() < 1e-5);
    }
}
