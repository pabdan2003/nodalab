//! Ideal unipolar converters. Net numbers use the digital engine convention
//! (0 is GND). Analog pins are remapped to MNA indices once, before settling.
use super::*;
use nodalab_engine::desktop::Circuit;
use std::collections::BTreeMap;

pub fn converter(k: &str) -> bool {
    matches!(k, "ADC_BRIDGE" | "DAC_BRIDGE" | "COMPARATOR")
}

pub(super) struct Converter {
    label: String,
    pins: [isize; 2],
    clock: Option<u32>,
    was_high: bool,
    lsb: f64,
    width: u32,
    code: u32,
    // ADC/compare: (input slot, bit) driving the event simulator.
    outputs: Vec<(usize, u32)>,
    // DAC: (digital net, bit). Unused bits are low.
    inputs: Vec<(u32, u32)>,
    dac: bool,
    compare: bool,
    command: usize,
}

impl Converter {
    pub fn clocked(&self) -> bool {
        self.clock.is_some()
    }
    pub fn output_slots(&self) -> &[(usize, u32)] {
        &self.outputs
    }
    pub fn new(
        c: &Value,
        pins: &[isize],
        named: &impl Fn(&str) -> Option<u32>,
    ) -> Result<Self, String> {
        let label = name(c).to_owned();
        let width = num(c, "dig_bits_adc", 8.);
        let reference = num(c, "dig_vref", 3.3);
        if width.fract() != 0.
            || !(1.0..=24.).contains(&width)
            || !(0.1..=100.).contains(&reference)
        {
            return Err(format!("{label} · Resolución o Vref inválida"));
        }
        let width = width as u32;
        let compare = kind(c) == "COMPARATOR";
        let dac = kind(c) == "DAC_BRIDGE";
        let clock_name = string(c, "dig_clk").trim();
        // Legacy Qt writes CLK even on a free-running bridge.
        let clock = if clock_name.is_empty() {
            None
        } else {
            named(clock_name)
        };
        if clock.is_none() && !matches!(clock_name, "" | "CLK") {
            return Err(format!("{label} · Falta el reloj {clock_name}"));
        }
        let mut inputs = vec![];
        if dac {
            for bit in 0..width {
                if let Some(net) = named(&format!("{label}_D{bit}"))
                    .or_else(|| (bit == 0).then_some((pins[1] + 1) as u32))
                {
                    inputs.push((net, bit));
                }
            }
        }
        Ok(Self {
            label,
            clock,
            was_high: false,
            width,
            compare,
            dac,
            inputs,
            code: 0,
            outputs: vec![],
            command: 0,
            lsb: reference / (1u32 << width) as f64,
            pins: if compare {
                [pins[1], pins[2]]
            } else {
                [pins[0], -1]
            },
        })
    }
    pub fn register(
        &mut self,
        pins: &[isize],
        named: &impl Fn(&str) -> Option<u32>,
        drivers: &mut HashSet<u32>,
        inputs: &mut Vec<u32>,
        levels: &mut Vec<u8>,
    ) -> Result<(), String> {
        if self.dac {
            return Ok(());
        }
        let mut bind = |n: u32, bit: u32| -> Result<(), String> {
            if !drivers.insert(n) {
                return Err(format!("Conflicto de salidas en {}", self.label));
            }
            self.outputs.push((levels.len(), bit));
            inputs.push(n);
            levels.push(0);
            Ok(())
        };
        let pin = (pins[usize::from(!self.compare)] + 1) as u32;
        bind(pin, 0)?;
        if self.compare {
            if let Some(n) = named(&format!("{}_OUT", self.label))
                && n != pin
            {
                bind(n, 0)?
            }
        } else {
            for bit in 0..self.width {
                if let Some(n) = named(&format!("{}_D{bit}", self.label))
                    && !(bit == 0 && n == pin)
                {
                    bind(n, bit)?
                }
            }
        }
        Ok(())
    }
    pub fn validate_inputs(
        &self,
        drivers: &HashSet<u32>,
        analog: &HashSet<u32>,
    ) -> Result<(), String> {
        for &(net, bit) in &self.inputs {
            if !drivers.contains(&net) && !analog.contains(&net) {
                return Err(format!("{} · D{bit} sin conectar", self.label));
            }
        }
        if let Some(n) = self.clock
            && !drivers.contains(&n)
            && !analog.contains(&n)
        {
            return Err(format!("{} · Reloj sin conectar", self.label));
        }
        Ok(())
    }
    pub fn stamp(
        &mut self,
        sys: &mut Circuit,
        indices: &BTreeMap<isize, isize>,
        next: &mut usize,
    ) -> Result<(), String> {
        for pin in &mut self.pins {
            if *pin >= 0 {
                *pin = *indices
                    .get(pin)
                    .ok_or_else(|| format!("{} · Entrada analógica sin conectar", self.label))?;
            }
        }
        if self.dac {
            if self.pins[0] < 0 {
                return Err(format!("{} · Salida conectada a tierra", self.label));
            }
            self.command = *next;
            *next += 1;
            sys.push(1, &self.pins, &[0., 0.])?;
        }
        Ok(())
    }
    fn sample(&mut self, logic: &Logic) -> Result<bool, String> {
        let Some(clock) = self.clock else {
            return Ok(true);
        };
        let high = logic
            .level(clock)
            .ok_or_else(|| format!("{} · Reloj sin señal", self.label))?
            == 1;
        let edge = high && !self.was_high;
        self.was_high = high;
        Ok(edge)
    }
    pub fn read(
        &mut self,
        logic: &Logic,
        solution: &[f64],
        levels: &mut [u8],
    ) -> Result<(), String> {
        if self.dac {
            return Ok(());
        }
        if self.sample(logic)? {
            let [a, b] = self
                .pins
                .map(|p| if p < 0 { 0. } else { solution[p as usize] });
            if self.compare {
                if a != b {
                    self.code = u32::from(a > b)
                }
            } else {
                self.code = (((a - b).max(0.) / self.lsb) as u32).min((1 << self.width) - 1);
            }
        }
        for &(idx, bit) in &self.outputs {
            levels[idx] = ((self.code >> bit) & 1) as u8;
        }
        Ok(())
    }
    pub fn write(&mut self, logic: &Logic, sys: &mut Circuit) -> Result<bool, String> {
        if !self.dac || !self.sample(logic)? {
            return Ok(false);
        }
        let mut code = 0;
        for &(net, bit) in &self.inputs {
            if logic.level(net) == Some(1) {
                code |= 1 << bit;
            }
        }
        if code == self.code {
            return Ok(false);
        }
        self.code = code;
        sys.drive(self.command, self.lsb * f64::from(code))?;
        Ok(true)
    }
}
