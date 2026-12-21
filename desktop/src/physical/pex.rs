// SPDX-License-Identifier: MIT
//! Simulation of selected netlists only. Never infer a circuit from the open GDS.
use super::*;
use crate::ui::{action, field_style, selector};
use engine::cmos::{self, Model, Stimulus, Trace};
use iced::{
    Alignment::Center,
    Point, Rectangle, Renderer, mouse,
    widget::{
        canvas::{Frame, Path as Curve, Stroke},
        column, container, horizontal_space, pick_list, row, scrollable, text, text_input,
    },
};
use std::{
    fmt::Write,
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_RUN: AtomicU64 = AtomicU64::new(1);
#[derive(Debug, Clone)]
pub enum Action {
    Load(bool),
    Set(usize, String),
    Run,
    Done(u64, Result<Arc<Vec<Trace>>, String>),
    Export,
    Close,
}
fn msg(a: Action) -> Msg {
    Msg::Physical(Event::Pex(a))
}
pub(super) struct Preview {
    model: Model,
    name: String,
    fields: [String; 10],
    active: Option<Arc<u64>>,
    traces: Option<Arc<Vec<Trace>>>,
    error: Option<String>,
}
pub(super) fn read(path: &Path) -> Result<Model, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !f
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= cmos::MAX_BYTES as u64)
    {
        return Err("PEX · 512 KiB max.".into());
    }
    let mut text = String::new();
    f.take(cmos::MAX_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    Model::parse(&text)
}
fn csv(traces: &[Trace], seed: u32) -> String {
    let mut out = String::new();
    if traces.len() > 1 {
        out.push_str("seed,");
    }
    out.push_str("t_s,input_V,output_V\n");
    for (i, t) in traces.iter().enumerate() {
        for ((time, input), output) in t.time.iter().zip(&t.input).zip(&t.output) {
            if traces.len() > 1 {
                write!(out, "{},", seed + i as u32).unwrap();
            }
            writeln!(out, "{time:e},{input:e},{output:e}").unwrap();
        }
    }
    out
}
pub(crate) fn command_line(args: &[PathBuf]) -> Result<(), String> {
    let [file, dest, input, output, gnd, vdd] = args else {
        return Err(
            "Usage: --pex input.spice output.csv IN OUT GND VDD (use - for RC supply)".into(),
        );
    };
    if dest.exists() {
        return Err("CSV already exists".into());
    }
    let model = read(file)?;
    let mut pins = [input, output, gnd, vdd].map(|p| p.to_string_lossy().to_ascii_uppercase());
    if pins[3] == "-" {
        pins[3].clear();
    }
    let s = Stimulus {
        pins,
        ..Default::default()
    };
    let trace = cmos::simulate(&model, &s)?;
    atomic_write(dest, csv(&[trace], s.seed).as_bytes())?;
    println!("NODALAB CMOS · generic model · TT · 27 °C · 1.2 V · 1 ns");
    Ok(())
}

impl Preview {
    pub(super) fn new(model: Model, name: String) -> Self {
        let mut fields = ["", "", "", "", "1.2", "1", "27", "TT", "1", "1"].map(String::from);
        for (i, aliases) in [
            &["A", "IN", "VIN"][..],
            &["Y", "OUT", "VOUT", "B"],
            &["VSS", "GND", "SUB!", "0"],
            &["VDD", "VCC", "VDD!"],
        ]
        .iter()
        .enumerate()
        .take(model.ports.len())
        {
            if let Some(p) = aliases
                .iter()
                .find(|p| model.ports.iter().any(|n| n == **p))
            {
                fields[i] = p.to_string()
            }
        }
        Self {
            model,
            name,
            fields,
            active: None,
            traces: None,
            error: None,
        }
    }
    fn settings(&self) -> Result<(Stimulus, usize), String> {
        let f = &self.fields;
        let value = |i: usize| {
            f[i].trim()
                .replace(',', ".")
                .parse::<f64>()
                .map_err(|_| format!("Invalid number: {}", f[i]))
        };
        let corner = f[7].to_ascii_lowercase();
        let (seed, n) = if corner == "tt_stat" {
            let a = f[8].parse::<u32>().map_err(|_| "Invalid seed")?;
            let n = f[9].parse::<usize>().map_err(|_| "Invalid sample count")?;
            if !(1..=64).contains(&n) || a == 0 || u64::from(a) + n as u64 > 2147483648 {
                return Err("Seed 1–2147483647 · 1–64 samples".into());
            }
            (a, n)
        } else {
            (1, 1)
        };
        Ok((
            Stimulus {
                pins: std::array::from_fn(|i| f[i].clone()),
                voltage: value(4)?,
                period: value(5)? * 1e-9,
                temp: value(6)?,
                corner,
                seed,
            },
            n,
        ))
    }
    fn export(&self) -> Result<(), String> {
        if let Some(t) = &self.traces
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name("transient.csv")
                .save_file()
        {
            atomic_write(&file, csv(t, self.settings()?.0.seed).as_bytes())?;
        }
        Ok(())
    }
    pub(super) fn view(&self, en: bool) -> Element<'_, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let f = &self.fields;
        let [r, c, m] = self.model.counts();
        let controls = |i: usize, label: &'static str| {
            row![
                text(label).size(13).width(146),
                text_input("", &f[i])
                    .on_input(move |v| msg(Action::Set(i, v)))
                    .size(14)
                    .padding(6)
                    .style(field_style)
            ]
            .align_y(Center)
        };
        let mut form = column![text(tr("Connections", "Conexiones")).size(16)].spacing(10);
        for (i, title) in [
            tr("Input", "Entrada"),
            tr("Output", "Salida"),
            tr("Ground", "Tierra"),
            tr("Supply", "Alimentación"),
        ]
        .into_iter()
        .enumerate()
        .take(self.model.ports.len())
        {
            form = form.push(
                row![
                    text(title).size(13).width(146),
                    pick_list(
                        self.model.ports.as_slice(),
                        (!f[i].is_empty()).then_some(&f[i]),
                        move |v| msg(Action::Set(i, v))
                    )
                    .style(selector)
                    .text_size(14)
                    .width(Fill)
                ]
                .align_y(Center),
            );
        }
        form = form
            .push(text(tr("Square pulse", "Pulso cuadrado")).size(16))
            .push(controls(4, tr("High level (V)", "Nivel alto (V)")))
            .push(controls(5, tr("Period (ns)", "Periodo (ns)")));
        if m > 0 {
            form = form
                .push(controls(6, tr("Temperature (°C)", "Temperatura (°C)")))
                .push(
                    row![
                        text(tr("Variation", "Variación")).size(13).width(146),
                        pick_list(
                            ["TT", "SS", "FF", "SF", "FS", "TT_STAT"],
                            Some(f[7].as_str()),
                            |v| msg(Action::Set(7, v.to_string()))
                        )
                        .style(selector)
                        .text_size(14)
                        .width(Fill)
                    ]
                    .align_y(Center),
                );
            if f[7] == "TT_STAT" {
                form = form
                    .push(controls(8, tr("First seed", "Semilla inicial")))
                    .push(controls(9, tr("Samples (1–64)", "Muestras (1–64)")));
            }
        }
        let mut buttons = row![].spacing(8);
        if self.active.is_some() {
            buttons = buttons.push(text(tr("Solving…", "Calculando…")));
        } else {
            buttons = buttons.push(action(tr("Simulate", "Simular"), msg(Action::Run)));
        }
        if self.traces.is_some() {
            buttons = buttons.push(action(
                tr("Export CSV…", "Exportar CSV…"),
                msg(Action::Export),
            ));
        }
        form = form.push(buttons);
        if let Some(e) = &self.error {
            form = form.push(text(e).size(13).color(RED));
        }
        let plot: Element<'_, Msg> = if let Some(t) = &self.traces {
            canvas::Canvas::new(Graph(t))
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            container(
                text(if self.active.is_some() {
                    tr("Solving…", "Calculando…")
                } else {
                    tr(
                        "Select the ports and press Simulate.",
                        "Selecciona los puertos y pulsa Simular.",
                    )
                })
                .size(15)
                .color(MUTED),
            )
            .center(Fill)
            .into()
        };
        let count = self.traces.as_ref().map_or(0, |v| v.len());
        let label = if count == 1 {
            tr("run", "simulación")
        } else {
            tr("runs", "simulaciones")
        };
        let graph = column![
            row![
                text(format!("{} · V", f[0])).color(VIN),
                text(format!("{} · V", f[1])).color(VOUT),
                horizontal_space(),
                text(format!("{count} {label}")).color(MUTED)
            ]
            .spacing(18),
            plot
        ]
        .spacing(8);
        let header = row![
            text(tr("Post-layout simulation", "Simulación poslayout")).size(21),
            horizontal_space(),
            action(tr("Close", "Cerrar"), msg(Action::Close))
        ]
        .align_y(Center);
        column![header,text(format!("{}    ·    {r} R    ·    {c} C    ·    {m} MOS",self.name)).size(14),
            text(if m>0{tr("NODALAB CMOS · Generic Level 1 model and illustrative variations. No foundry calibration.","NODALAB CMOS · Modelo genérico de nivel 1 y variaciones ilustrativas. Sin calibración de fundición.")}else{tr("Extracted RC","RC extraído")}).size(13),
            row![scrollable(form).width(290).height(Fill),container(graph).padding(15).width(Fill).height(Fill).style(|_|container::Style::default().background(INK))].height(Fill).spacing(18)]
            .padding(20).spacing(12).into()
    }
}
const VIN: Color = rgb(0x54b5ff);
const VOUT: Color = rgb(0xffac55);
struct Graph<'a>(&'a [Trace]);
impl canvas::Program<Msg> for Graph<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        if b.width < 125. || b.height < 80. || self.0.is_empty() {
            return vec![];
        }
        let mut frame = Frame::new(renderer, b.size());
        let (w, h) = (b.width - 92., b.height - 47.);
        let mut lo = 0.0_f64;
        let mut hi = 0.01_f64;
        for t in self.0 {
            for &v in t.input.iter().chain(&t.output) {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        let stop = *self.0[0].time.last().unwrap();
        let point = |t: f64, v: f64| {
            Point::new(
                60. + w * (t / stop) as f32,
                10. + h * ((hi - v) / (hi - lo)) as f32,
            )
        };
        for i in 0..=4 {
            let t = stop * i as f64 / 4.;
            let v = hi - (hi - lo) * i as f64 / 4.;
            for (a, b) in [(point(t, lo), point(t, hi)), (point(0., v), point(stop, v))] {
                frame.stroke(&Curve::line(a, b), Stroke::default().with_color(EDGE));
            }
            for (position, content) in [
                (Point::new(2., point(0., v).y - 7.), format!("{v:.3}")),
                (
                    Point::new(point(t, lo).x - 24., h + 21.),
                    if stop < 1e-9 {
                        format!("{:.2} ps", t * 1e12)
                    } else if stop >= 1e-3 {
                        format!("{:.3} ms", t * 1e3)
                    } else if stop >= 1e-6 {
                        format!("{:.3} µs", t * 1e6)
                    } else {
                        format!("{:.3} ns", t * 1e9)
                    },
                ),
            ] {
                frame.fill_text(canvas::Text {
                    position,
                    content,
                    color: MUTED,
                    size: iced::Pixels(11.),
                    ..Default::default()
                });
            }
        }
        for (i, t) in self.0.iter().enumerate().rev() {
            for (values, mut color) in [(&t.input, VIN), (&t.output, VOUT)] {
                if i != 0 {
                    if color == VIN {
                        continue;
                    }
                    color.a = 0.23;
                }
                let curve = Curve::new(|p| {
                    p.move_to(point(0., values[0]));
                    for (&time, &v) in t.time.iter().zip(values).skip(1) {
                        p.line_to(point(time, v));
                    }
                });
                frame.stroke(&curve, Stroke::default().with_width(1.7).with_color(color));
            }
        }
        vec![frame.into_geometry()]
    }
}

impl Workspace {
    pub(super) fn pex_event(&mut self, a: Action) -> Result<(), String> {
        if !self.mask {
            return Ok(());
        }
        if let Action::Load(demo) = a {
            let (model, name) = if demo {
                (Model::parse(cmos::INVERTER)?, "INV · CMOS demo".into())
            } else {
                let Some(file) = rfd::FileDialog::new()
                    .add_filter("SPICE / CDL", &["spice", "sp", "cir", "cdl", "pex"])
                    .pick_file()
                else {
                    return Ok(());
                };
                (
                    read(&file)?,
                    file.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
            };
            self.pex = Some(Preview::new(model, name));
            return Ok(());
        }
        let Some(p) = &mut self.pex else {
            return Ok(());
        };
        match a {
            Action::Close => self.pex = None,
            Action::Set(i, v) if i < p.fields.len() => {
                p.fields[i] = v;
                p.active = None;
                p.traces = None;
                p.error = None;
            }
            Action::Done(id, result) if p.active.as_deref() == Some(&id) => {
                p.active = None;
                match result {
                    Ok(data) => p.traces = Some(data),
                    Err(e) => p.error = Some(e),
                }
            }
            Action::Export => {
                if let Err(e) = p.export() {
                    p.error = Some(e);
                }
            }
            _ => (),
        }
        Ok(())
    }
    pub(crate) fn run_pex(&mut self) -> Task<Msg> {
        let Some(p) = &mut self.pex else {
            return Task::none();
        };
        if p.active.is_some() {
            return Task::none();
        }
        p.traces = None;
        p.error = None;
        let (mut s, n) = match p.settings() {
            Ok(v) => v,
            Err(e) => {
                p.error = Some(e);
                return Task::none();
            }
        };
        let model = p.model.clone();
        let id = NEXT_RUN.fetch_add(1, Ordering::Relaxed);
        let token = Arc::new(id);
        let current = Arc::downgrade(&token);
        p.active = Some(token);
        Task::perform(
            async move {
                let mut runs = Vec::with_capacity(n);
                let start = std::time::Instant::now();
                for _ in 0..n {
                    // Closing or changing inputs drops the only strong reference.
                    if current.strong_count() == 0 {
                        return Err("Cancelled".into());
                    }
                    if start.elapsed().as_secs() >= 30 {
                        return Err("Batch time limit".into());
                    }
                    runs.push(cmos::simulate(&model, &s)?);
                    s.seed += 1;
                }
                Ok(Arc::new(runs))
            },
            move |r| msg(Action::Done(id, r)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_runs_only_and_discard_obsolete_results() {
        let mut w = Workspace::new_mask().unwrap();
        w.event(Event::Pex(Action::Load(true)));
        assert!(w.pex.as_ref().unwrap().traces.is_none());
        for (i, x) in [(7, "TT_STAT"), (8, "17"), (9, "2"), (4, "1,2")] {
            w.event(Event::Pex(Action::Set(i, x.into())));
        }
        let p = w.pex.as_ref().unwrap();
        let (mut s, n) = p.settings().unwrap();
        assert_eq!(n, 2);
        let t = cmos::simulate(&p.model, &s).unwrap();
        s.seed += 1;
        let runs = Arc::new(vec![t, cmos::simulate(&p.model, &s).unwrap()]);
        let report = csv(&runs, 17);
        assert!(report.starts_with("seed,t_s,input_V,output_V\n17,"));
        assert_eq!(report.lines().count(), 2003);
        assert!(report.lines().last().unwrap().starts_with("18,"));
        let _job = w.run_pex();
        let id = *w.pex.as_ref().unwrap().active.as_deref().unwrap();
        w.event(Event::Pex(Action::Set(9, "65".into())));
        w.event(Event::Pex(Action::Done(id, Ok(runs))));
        assert!(w.pex.as_ref().unwrap().traces.is_none());
        let _bad = w.run_pex();
        assert!(w.pex.as_ref().unwrap().error.is_some());
        w.event(Event::Pex(Action::Close));
        assert!(w.pex.is_none() && !w.dirty());
    }
}
