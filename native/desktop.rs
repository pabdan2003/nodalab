//! Safe, in-process entry points for the Rust desktop. The C ABI and this
//! client use the same MNA stamps, Newton iteration and LU factorization.
use crate::{dc, dense::DenseLu, netlist::*};
use faer::c64;

pub use crate::mask::cmos;
pub use crate::pcb_fabrication::{Drill, PlotPoint, PlotShape, excellon, gerber, mechanical_dxf};
pub use crate::pcb_high_speed::impedance as pcb_impedance;
pub use crate::pcb_high_speed::tune as pcb_tune;
pub use crate::pcb_ipc356::export as pcb_ipc;
pub use crate::pcb_odb::odb_json as pcb_odb;
pub use crate::pcb_pair::route as pcb_pair;
pub use crate::pcb_routing::{bga as pcb_bga, move_end as pcb_move_end, shove as pcb_shove};
pub use crate::pcb_stack::{microvia, stacked_interface, stacked_laser};
pub use crate::pcb_step::export as pcb_step_assembly;
pub use crate::pcb_zones::copper_union;
pub use crate::pcb_zones::{fill_json as pcb_fill, track_contours};

pub struct NoiseProbe {
    pub output: [isize; 2],
    pub source: usize,
    pub kelvin: f64,
    pub reference: Option<usize>,
    pub load: Option<usize>,
}

pub fn band_rms(hz: &[f64], density: &[f64]) -> f64 {
    if hz.len() != density.len() {
        return f64::NAN;
    }
    // Both slices have exactly the length supplied to the shared kernel.
    unsafe { crate::ac::nodalab_noise_band_rms_v1(hz.len(), hz.as_ptr(), density.as_ptr()) }
}

pub struct Circuit {
    nodes: usize,
    commands: Vec<isize>,
    parameters: Vec<f64>,
    noise: Vec<f64>,
    history: Vec<f64>,
    x: Vec<f64>,
    smooth_ac: bool,
    switching: bool,
}

impl Circuit {
    pub fn new(nodes: usize) -> Result<Self, &'static str> {
        if !(1..=512).contains(&nodes) {
            return Err("Se requieren entre 1 y 512 nodos independientes");
        }
        Ok(Self {
            nodes,
            commands: vec![],
            parameters: vec![],
            noise: vec![],
            history: vec![],
            x: vec![0.; nodes],
            smooth_ac: false,
            switching: false,
        })
    }

    /// Terminals are zero-based. -1 is ground. Returns the auxiliary branch
    /// index for elements that add an equation.
    pub fn push(
        &mut self,
        op: isize,
        pins: &[isize],
        parameters: &[f64],
    ) -> Result<Option<usize>, &'static str> {
        let count = match op {
            1..=5 | 10 | 12..=15 | 19 => 2,
            6 | 16 | 17 => 4,
            7 => 8,
            8 | 9 | 18 => 3,
            11 => 5,
            _ => return Err("Modelo eléctrico desconocido"),
        };
        if pins.len() != count
            || pins.iter().any(|&n| n < -1 || n >= self.nodes as isize)
            || parameters.len() > 8
            || parameters.iter().any(|p| !p.is_finite())
        {
            return Err("Terminales o parámetros inválidos");
        }
        let mut cmd = [-1; 10];
        cmd[0] = op;
        cmd[1..=count].copy_from_slice(pins);
        let branch = if matches!(op, 1 | 4 | 5 | 16 | 17 | 18) {
            if self.x.len() >= 512 {
                return Err("Más de 512 incógnitas");
            }
            cmd[9] = self.x.len() as isize;
            self.x.push(0.);
            Some(cmd[9] as usize)
        } else {
            None
        };
        let mut p = [0.; 8];
        p[..parameters.len()].copy_from_slice(parameters);
        // Pulses, relays and timers need damping at abrupt transitions.
        self.smooth_ac |= op == 5 && p[5] == 0.;
        self.switching |= matches!(op, 6 | 7) || (op == 5 && p[5] != 0.);
        self.commands.extend(cmd);
        self.parameters.extend(p);
        self.noise.extend([0., 1., 1.]);
        self.history.extend([0.; 2]);
        Ok(branch)
    }

    /// Attach the normalized SPICE 1/f spectrum to a transistor stamp.
    pub fn set_flicker(&mut self, index: usize, spectrum: [f64; 3]) -> Result<(), &'static str> {
        let offset = index.checked_mul(10).ok_or("Modelo de ruido inválido")?;
        if !matches!(self.commands.get(offset), Some(8 | 9))
            || !spectrum.iter().all(|n| n.is_finite() && *n >= 0.)
            || spectrum[2] <= 0.
        {
            return Err("Modelo de ruido inválido");
        }
        self.noise[3 * index..3 * index + 3].copy_from_slice(&spectrum);
        Ok(())
    }

    pub fn set_resistance(&mut self, index: usize, ohms: f64) -> Result<(), &'static str> {
        if index >= self.commands.len() / 10
            || self.commands[10 * index] != 12
            || !(ohms > 0. && ohms.is_finite())
        {
            return Err("Resistencia inválida");
        }
        self.parameters[index * 8] = ohms;
        Ok(())
    }

    /// For retrying DC board drivers after a supply sag. Only discard the
    /// trailing resistor/current-source stamps; keep all preexisting sources,
    /// including the levels of any mixed-signal bridge that just settled.
    pub fn stamp_count(&self) -> usize {
        self.commands.len() / 10
    }
    pub fn remove_output_stamps(&mut self, from: usize) -> Result<(), &'static str> {
        if from > self.stamp_count()
            || self.commands[10 * from..]
                .chunks_exact(10)
                .any(|cmd| !matches!(cmd[0], 2 | 12))
        {
            return Err("No se puede retirar un elemento con estado");
        }
        self.commands.truncate(10 * from);
        self.parameters.truncate(8 * from);
        self.noise.truncate(3 * from);
        self.history.truncate(2 * from);
        Ok(())
    }

    pub fn solution(&self) -> &[f64] {
        &self.x
    }

    /// Copy accepted state only when every stamp still addresses the same
    /// nodes and auxiliary equations. Keep the new component parameters.
    pub fn resume_from(&mut self, prior: &Self) -> bool {
        if self.nodes != prior.nodes || self.commands != prior.commands {
            return false;
        }
        self.x.clone_from(&prior.x);
        self.history.clone_from(&prior.history);
        true
    }

    pub fn dc_source(&mut self, index: usize, value: f64) -> Result<(), &'static str> {
        self.drive(index, value)?;
        self.dc()
    }

    // Update a source without resetting the dynamic state of C and L.
    pub fn drive(&mut self, index: usize, value: f64) -> Result<(), &'static str> {
        if index >= self.commands.len() / 10
            || !matches!(self.commands[index * 10], 1 | 2)
            || !value.is_finite()
        {
            return Err("Fuente de continua inválida");
        }
        self.parameters[index * 8] = value;
        Ok(())
    }

    pub fn dc(&mut self) -> Result<(), &'static str> {
        self.history.fill(0.);
        self.x.fill(0.);
        self.solve(0., 0.)
    }

    /// Bias a self-oscillating circuit with source stepping, then apply an
    /// initial node displacement (not an extra source). Used only when the
    /// schematic explicitly requests an oscillator startup.
    pub fn start_oscillation(&mut self, node: usize, delta: f64) -> Result<(), &'static str> {
        if node >= self.nodes || !delta.is_finite() {
            return Err("Condición inicial de tensión inválida");
        }
        self.history.fill(0.);
        self.x.fill(0.);
        let size = self.x.len();
        let mut matrix = vec![0.; size * size];
        let mut rhs = vec![0.; size];
        let mut next = vec![0.; size];
        for step in 1..=10 {
            matrix.fill(0.);
            rhs.fill(0.);
            assemble(
                RAMP,
                f64::from(step) / 10.,
                0.,
                &self.commands,
                &self.parameters,
                &mut self.history,
                &self.x,
                &mut matrix,
                &mut rhs,
            );
            for i in 0..self.nodes {
                matrix[i * (size + 1)] += 1e-9;
            }
            if !DenseLu::new(size, &matrix).is_some_and(|lu| lu.solve(&rhs, &mut next))
                || !next.iter().all(|x| x.is_finite())
            {
                return Err("No se pudo polarizar el oscilador");
            }
            self.x.copy_from_slice(&next);
        }
        self.solve(0., 0.)?;
        self.x[node] += delta;
        Ok(())
    }

    /// Use the reference trapezoidal integration for an autonomous oscillator.
    /// Discontinuous sources and switching models still use backward Euler.
    pub fn prefer_trapezoidal(&mut self) {
        self.smooth_ac = true;
    }

    /// Current from the same companion model that solved the capacitor voltage.
    pub fn capacitor_current(&self, command: usize) -> Option<f64> {
        (self.commands.get(10 * command) == Some(&3)).then(|| self.history[2 * command + 1])
    }

    /// Last accepted contact state of the relay stamp, including hysteresis.
    pub fn relay_contact_closed(&self, command: usize) -> Option<bool> {
        let ix = command.checked_mul(10)?;
        (self.commands.get(ix) == Some(&6)).then(|| self.history[2 * command] != 0.)
    }

    /// Use the shared trapezoidal stamp on smooth AC drives. Backward Euler
    /// initializes the right-hand limit and damps discontinuous circuits.
    pub fn step(&mut self, seconds: f64, dt: f64) -> Result<(), &'static str> {
        if !(dt > 0. && dt.is_finite() && seconds.is_finite()) {
            return Err("Paso temporal inválido");
        }
        self.solve(seconds, dt)
    }

    fn solve(&mut self, t: f64, dt: f64) -> Result<(), &'static str> {
        let n = self.x.len();
        let mut matrix = vec![0.; n * n];
        let mut rhs = vec![0.; n];
        let mut x = self.x.clone();
        let mut history = self.history.clone();
        if dt > 0. {
            let v = |i: isize| if i < 0 { 0. } else { x[i as usize] };
            for (cmd, s) in self
                .commands
                .chunks_exact(10)
                .zip(history.chunks_exact_mut(2))
            {
                match cmd[0] {
                    3 | 19 => s[0] = v(cmd[1]) - v(cmd[2]),
                    4 => s[0] = v(cmd[9]),
                    _ => (),
                }
            }
            assemble(
                PREPARE,
                t,
                dt,
                &self.commands,
                &self.parameters,
                &mut history,
                &x,
                &mut [],
                &mut [],
            );
        }
        // Same shunt as the existing nonlinear and transient MNA paths.
        // In particular the 555 CTRL input can be deliberately left open.
        let gmin = dt > 0.
            || self
                .commands
                .chunks_exact(10)
                .any(|c| matches!(c[0], 6..=11 | 18 | 19));
        let trapezoidal = self.smooth_ac && !self.switching && t > 0. && dt > 0.;
        let mut iter = 0;
        let status = dc::iterate(self.nodes, 160, 1e-9, &mut x, &mut 0, |old, next| {
            matrix.fill(0.);
            rhs.fill(0.);
            let (mode, value) = if dt > 0. {
                (if trapezoidal { TRAP } else { BE }, t)
            } else {
                (DC_NEWTON, iter as f64)
            };
            assemble(
                mode,
                value,
                dt,
                &self.commands,
                &self.parameters,
                &mut history,
                old,
                &mut matrix,
                &mut rhs,
            );
            if gmin {
                for i in 0..self.nodes {
                    matrix[i * (n + 1)] += 1e-9;
                }
            }
            iter += 1;
            // The solution can look stationary while pnjlim still advances
            // a junction by a small fraction of the requested voltage.
            let v = |i: isize| if i < 0 { 0. } else { old[i as usize] };
            let settled = self
                .commands
                .chunks_exact(10)
                .zip(history.chunks_exact(2))
                .zip(self.parameters.chunks_exact(8))
                .all(|((cmd, s), p)| match cmd[0] {
                    8 => {
                        (p[0] * (v(cmd[2]) - v(cmd[3])) - s[0]).abs() < 1e-8
                            && (p[0] * (v(cmd[2]) - v(cmd[1])) - s[1]).abs() < 1e-8
                    }
                    10 => (v(cmd[1]) - v(cmd[2]) - s[0]).abs() < 1e-8,
                    _ => true,
                });
            let ok = DenseLu::new(n, &matrix).is_some_and(|lu| lu.solve(&rhs, next));
            (u8::from(!ok), settled)
        });
        match status {
            0 => {
                // Never advance reactive state during a Newton iteration or a failed step.
                if trapezoidal {
                    assemble(
                        COMMIT,
                        t,
                        dt,
                        &self.commands,
                        &self.parameters,
                        &mut history,
                        &x,
                        &mut [],
                        &mut [],
                    );
                } else if dt > 0. {
                    let v = |i: isize| if i < 0 { 0. } else { x[i as usize] };
                    for ((cmd, p), state) in self
                        .commands
                        .chunks_exact(10)
                        .zip(self.parameters.chunks_exact(8))
                        .zip(history.chunks_exact_mut(2))
                    {
                        let next = match cmd[0] {
                            3 => v(cmd[1]) - v(cmd[2]),
                            4 => v(cmd[9]),
                            19 => {
                                let voltage = v(cmd[1]) - v(cmd[2]);
                                let next = crate::junction::charge(p, voltage).0;
                                let prev = crate::junction::charge(p, state[0]).0;
                                state.copy_from_slice(&[voltage, (next - prev) / dt]);
                                continue;
                            }
                            _ => continue,
                        };
                        state[1] = (next - state[0]) * p[0] / dt;
                        state[0] = next;
                    }
                }
                self.x = x;
                self.history = history;
                Ok(())
            }
            3 => Err("Sin convergencia. Revisa los modelos y la polarización"),
            _ => Err("Matriz singular. Revisa tierra, pines flotantes y fuentes en paralelo"),
        }
    }

    /// Linear AC stamps do not use the DC solution. Requiring DC for them
    /// would reject valid cases such as an ideal AC source across an inductor.
    pub fn needs_ac_bias(&self) -> bool {
        self.commands
            .chunks_exact(10)
            .any(|cmd| matches!(cmd[0], 6..=11 | 18 | 19))
    }

    /// Solve a phasor at the chosen frequency. Nonlinear stamps use the
    /// operating point; AC coils use admittance rather than DC branch slots.
    pub fn ac(&self, hz: f64) -> Result<Vec<c64>, &'static str> {
        self.ac_sample(hz, None).map(|(x, _)| x)
    }

    pub fn ac_sample(
        &self,
        hz: f64,
        probe: Option<&NoiseProbe>,
    ) -> Result<(Vec<c64>, [f64; 3]), &'static str> {
        if !(hz > 0. && hz.is_finite()) {
            return Err("Frecuencia inválida");
        }
        let n = self.x.len();
        let mut a = vec![0.; 2 * n * n];
        let mut b = vec![0.; 2 * n];
        assemble(
            AC,
            std::f64::consts::TAU * hz,
            0.,
            &self.commands,
            &self.parameters,
            &mut self.history.clone(),
            &self.x,
            &mut a,
            &mut b,
        );
        for cmd in self.commands.chunks_exact(10).filter(|cmd| cmd[0] == 4) {
            a[2 * (n + 1) * cmd[9] as usize] = 1.;
        }
        let complex = |z: &[f64]| {
            z.chunks_exact(2)
                .map(|p| c64::new(p[0], p[1]))
                .collect::<Vec<_>>()
        };
        let mut x = vec![c64::default(); n];
        let mut matrix = complex(&a);
        let mut noise = [f64::NAN; 3];
        if let Some(p) = probe {
            let [hi, lo] = p.output.map(|j| if j == -1 { n } else { j as usize });
            let count = self.commands.len() / 10;
            for i in 0..n {
                for j in 0..i {
                    matrix.swap(i * n + j, j * n + i);
                }
            }
            // Same adjoint solve as the Qt client. Circuit::push validates
            // pins and maintains 10 command and 8 parameter slots per stamp.
            // The kernel consumes n² matrix entries, n bias values and writes 3 densities.
            let ok = unsafe {
                crate::ac::nodalab_noise_sample_v2(
                    n,
                    matrix.as_ptr(),
                    self.commands.as_ptr(),
                    self.parameters.as_ptr(),
                    count,
                    self.noise.as_ptr(),
                    self.x.as_ptr(),
                    std::f64::consts::TAU * hz,
                    hi,
                    lo,
                    p.source,
                    p.kelvin,
                    p.reference.unwrap_or(count),
                    p.load.unwrap_or(count),
                    noise.as_mut_ptr(),
                )
            };
            if !ok {
                return Err("No se pudo calcular el ruido");
            }
            for i in 0..n {
                for j in 0..i {
                    matrix.swap(i * n + j, j * n + i);
                }
            }
        }
        if DenseLu::new(n, &matrix).is_some_and(|lu| lu.solve(&complex(&b), &mut x)) {
            Ok((x, noise))
        } else {
            Err("Matriz singular en CA")
        }
    }
}

pub fn diode_current(parameters: &[f64; 8], v: f64) -> f64 {
    diode_response(parameters, v).0
}

/// Discrete logic uses the same event queue as live digital simulation.
#[derive(Default)]
pub struct Logic(crate::digital::Digital);

impl Logic {
    pub fn add(
        &mut self,
        kind: u32,
        pins: &[u32],
        outputs: &[u32],
        invert: &[u8],
        delay: f64,
    ) -> Result<(), &'static str> {
        if pins.iter().chain(outputs).any(|&p| p > 8192)
            || outputs.is_empty()
            || invert.iter().any(|&v| v > 1)
            || !delay.is_finite()
            || delay < 0.
        {
            return Err("Invalid digital terminals");
        }
        let width = match kind {
            10..=13 if outputs.len() == 2 => 1,
            15 => outputs.len() as u32,
            16 => 2,
            0..=7 => 0,
            _ => return Err("Unsupported digital operation"),
        };
        let active = if kind == 15 {
            pins.first().ok_or("Missing clock")?;
            vec![pins[0], u32::MAX, u32::MAX]
        } else {
            pins.to_vec()
        };
        if crate::digital::add(
            &mut self.0,
            kind,
            width,
            delay,
            &active,
            outputs,
            pins,
            invert,
        ) == u32::MAX
        {
            return Err("Invalid digital component");
        }
        Ok(())
    }
    pub fn settle(&mut self, nets: &[u32], levels: &[u8]) -> Result<(), &'static str> {
        if nets.len() != levels.len()
            || nets.iter().any(|&n| n > 8192)
            || levels.iter().any(|&v| v > 1)
        {
            return Err("Invalid logic input");
        }
        if !crate::digital::settle(&mut self.0, nets, levels, 10000) {
            return Err("Digital circuit did not settle");
        }
        Ok(())
    }
    pub fn level(&self, net: u32) -> Option<u8> {
        let v = crate::digital::nodalab_digital_level_v1(&self.0, net);
        (v <= 1).then_some(v)
    }
}

pub use crate::eda_exchange::{MAX_VCD_BYTES, Vcd};
pub use crate::eda_jobs::run_desktop_job;

pub fn inspect_hierarchy(bytes: &[u8]) -> Result<serde_json::Value, String> {
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("GDSII exceeds 64 MiB".into());
    }
    crate::eda_exchange::gds(bytes, false)
}

pub fn inspect_vcd(data: &[u8]) -> Result<Vcd, String> {
    crate::eda_exchange::vcd(data)
}

pub fn read_layout(data: &[u8]) -> Result<serde_json::Value, String> {
    let mut report = crate::eda_exchange::gds(data, true)?;
    if report["cyclic"] == true || report["missing"].as_array().is_some_and(|v| !v.is_empty()) {
        return Err("Invalid GDSII hierarchy".into());
    }
    report["editor_date"] = serde_json::json!(layout_date()?);
    // Stable record numbers let the writer retain properties, paths, transforms
    // and unknown records when another element is removed from the same cell.
    for cell in report["cells"].as_array_mut().unwrap() {
        for (i, shape) in cell["shapes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            shape["original"] = serde_json::json!(i);
        }
    }
    Ok(report)
}

/// Insert additions just before ENDSTR. Leave every original record, including
/// unknown annotations, timestamps, transforms and property records, intact.
pub fn append_layout(
    original: &[u8],
    cell: &str,
    shapes: &[serde_json::Value],
) -> Result<Vec<u8>, String> {
    read_layout(original)?;
    let data = crate::layout_write::append_to_cell(original, cell, shapes)
        .map_err(|()| "GDSII encoding failed")?;
    read_layout(&data)?;
    Ok(data)
}

pub fn transistor(
    pmos: bool,
    w: i64,
    l: i64,
    n: i64,
    p: [i64; 2],
) -> Result<serde_json::Value, String> {
    crate::mask::execute(
        &serde_json::json!({"op":"mos","pmos":pmos,"w":w,"l":l,"n":n,"origin":p}).to_string(),
    )
}
pub fn metal(
    layer: i64,
    width: i64,
    a: [i64; 2],
    b: [i64; 2],
    obstacles: &[[i64; 4]],
) -> Result<serde_json::Value, String> {
    crate::mask::execute(&serde_json::json!({"op":"route","layer":layer,"width":width,"start":a,"end":b,"obstacles":obstacles}).to_string())
}
pub fn minimum_width(layer: i64, width: i64) -> Result<i64, String> {
    let check = crate::mask::execute(
        &serde_json::json!({"op":"width","layer":layer,"width":width}).to_string(),
    )?;
    check["minimum"].as_i64().ok_or("Unknown layer".into())
}

/// Start a new single-cell GDSII library with UTC creation and modification
/// timestamps. The native writer uses a 1 nm database unit.
fn layout_date() -> Result<[u64; 6], String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let mut days = secs / 86400;
    let mut year = 1970;
    let leap = |y: u64| u64::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    while days >= 365 + leap(year) {
        days -= 365 + leap(year);
        year += 1;
    }
    let mut month = 1;
    for length in [31, 28 + leap(year), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    Ok([
        year,
        month,
        days + 1,
        secs / 3600 % 24,
        secs / 60 % 60,
        secs % 60,
    ])
}

pub fn new_layout() -> Result<Vec<u8>, String> {
    let request = serde_json::json!({"timestamp":layout_date()?,"cells":{"TOP":[]}});
    let mut packet = vec![0; 4];
    packet.extend(request.to_string().as_bytes());
    crate::layout_write::write(&packet).map_err(|()| "Could not create GDSII library".into())
}

// The native and C frontends use the same validated, slice-based analyzers.
pub use crate::fourier::{Harmonic, Sample, analyze as fourier};
pub use crate::serial_bus::{decode_bus, decode_spi};
pub use crate::uart::decode as decode_uart;

pub use crate::firmware_clock::nodalab_firmware_picoseconds_v1 as firmware_picoseconds;

// Use the same clock scheduler and simulator lifetime as the C frontend.
pub struct RtlBridge(crate::rtl::Session);
impl RtlBridge {
    pub fn open(config: &str) -> Result<Self, String> {
        crate::rtl::Session::start(config).map(Self)
    }

    pub fn advance(&mut self, nets: &str, cycle: bool) -> Result<serde_json::Value, String> {
        self.0.step(nets, cycle)
    }

    pub fn next_edge(&self) -> Option<u64> {
        self.0.next_edge()
    }
}

pub fn encode_layout(original: &[u8], design: &serde_json::Value) -> Result<Vec<u8>, String> {
    let mut cells = std::collections::BTreeMap::new();
    for c in design["cells"].as_array().ok_or("Missing cells")? {
        if cells
            .insert(c["name"].as_str().ok_or("Unnamed cell")?, &c["shapes"])
            .is_some()
        {
            return Err("Duplicate GDSII cell".into());
        }
    }
    let mut packet = (original.len() as u32).to_be_bytes().to_vec();
    packet.extend_from_slice(original);
    serde_json::to_writer(
        &mut packet,
        &serde_json::json!({"cells":cells,"timestamp":design["editor_date"]}),
    )
    .map_err(|e| e.to_string())?;
    let bytes = crate::layout_write::write(&packet).map_err(|()| "Cannot encode GDSII edits")?;
    read_layout(&bytes)?;
    Ok(bytes)
}
pub fn route_mask(job: &serde_json::Value) -> Result<serde_json::Value, String> {
    crate::mask::execute(&job.to_string())
}
pub fn verify_mask(job: &serde_json::Value) -> Result<serde_json::Value, String> {
    crate::asic::run_flow(&job.to_string())
}
