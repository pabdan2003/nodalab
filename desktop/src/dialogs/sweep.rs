use super::*;
use crate::number_input::{Step, input as number_input};
use crate::panels::{CYAN, YELLOW};
use crate::{
    panels::group,
    sim::sweep::{GROUND_PIN, Request, nodes},
};
use iced::{
    keyboard,
    widget::{checkbox, column},
};
mod figure;

#[derive(Debug, Clone)]
pub enum Navigation {
    Home,
    Back,
    Forward,
    PanMode(bool),
    BoxMode,
    Drag(DragMotion),
    CancelDrag,
    Hover(usize, Option<[f64; 2]>),
    Peak(bool),
    Vertical {
        plot: usize,
        anchor: f64,
        factor: f64,
        offset: f64,
    },
    #[cfg(target_os = "macos")]
    Pinch(window::Id, f64, f64),
    Zoom {
        anchor: f64,
        factor: f64,
    },
    Figure(figure::Edit),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Axes {
    x: [f64; 2],
    y: [[f64; 2]; 4],
}
impl Default for Axes {
    fn default() -> Self {
        Self {
            x: [0., 1.],
            y: [[0., 1.]; 4],
        }
    }
}
#[derive(Default)]
pub(super) struct Viewport {
    peak: bool,
    ranges: Vec<Axes>,
    index: usize,
    pan: bool,
    box_zoom: bool,
    live: Option<Axes>,
    coordinates: Option<(usize, [f64; 2])>,
    figure: figure::State,
}

impl Viewport {
    fn visible_axes(&self) -> Axes {
        self.live.unwrap_or_else(|| self.axes())
    }
    fn axes(&self) -> Axes {
        self.ranges.get(self.index).copied().unwrap_or_default()
    }
    fn range(&self) -> [f64; 2] {
        self.axes().x
    }

    fn apply(&mut self, command: Navigation, points: usize) {
        let mut axes = self.axes();
        let [left, right] = axes.x;
        let width = right - left;
        let (start, span) = match command {
            Navigation::Drag(motion) => {
                let next = motion.project(axes);
                if motion.finalize {
                    self.live = None;
                    self.push(next);
                } else {
                    self.live = Some(next);
                }
                return;
            }
            Navigation::Hover(plot, coordinate) => {
                if coordinate.is_some() || self.coordinates.is_some_and(|(i, _)| i == plot) {
                    self.coordinates = coordinate.map(|point| (plot, point));
                }
                return;
            }
            Navigation::CancelDrag => {
                self.live = None;
                return;
            }
            Navigation::Home => {
                axes = Axes::default();
                (0., 1.)
            }
            #[cfg(target_os = "macos")]
            Navigation::Pinch(_, anchor, factor) => {
                return self.apply(Navigation::Zoom { anchor, factor }, points);
            }
            Navigation::Vertical {
                plot,
                anchor,
                factor,
                offset,
            } => {
                let Some(axis) = axes.y.get_mut(plot) else {
                    return;
                };
                let height = axis[1] - axis[0];
                let new_height = (height * factor).clamp(1e-5, 1.);
                let top =
                    (axis[0] + height * offset + (height - new_height) * anchor.clamp(0., 1.))
                        .clamp(0., 1. - new_height);
                *axis = [top, top + new_height];
                (left, width)
            }
            Navigation::Back => {
                self.index = self.index.saturating_sub(1);
                return;
            }
            Navigation::Forward => {
                if self.index + 1 < self.ranges.len() {
                    self.index += 1;
                }
                return;
            }
            Navigation::Peak(peak) => {
                self.peak = peak;
                return;
            }
            Navigation::BoxMode => {
                self.pan = false;
                self.box_zoom = true;
                return;
            }
            Navigation::PanMode(pan) => {
                self.box_zoom = false;
                self.pan = pan;
                return;
            }
            Navigation::Zoom { anchor, factor } => {
                let minimum = (2. / points.saturating_sub(1).max(1) as f64).min(1.);
                let maximum = if left < 0. || right > 1. { 9. } else { 1. };
                let span = (width * factor).clamp(minimum, maximum);
                (left + (width - span) * anchor.clamp(0., 1.), span)
            }
            Navigation::Figure(_) => return,
        };
        // The toolbar never resets the active gesture's committed starting view.
        self.live = None;
        axes.x = fit(start, span, if left < 0. || right > 1. { 4. } else { 0. });
        self.push(axes);
    }

    fn push(&mut self, axes: Axes) {
        if axes == self.axes() {
            return;
        }
        if self.ranges.is_empty() {
            self.ranges.push(Axes::default());
        }
        self.ranges.truncate(self.index + 1);
        if self.ranges.len() == 64 {
            self.ranges.remove(0);
        }
        self.ranges.push(axes);
        self.index = self.ranges.len() - 1;
    }

    fn fraction(&self, full: f64) -> f64 {
        let [left, right] = self.range();
        ((full - left) / (right - left)).clamp(0., 1.)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Pan,
    Scale,
    In,
    Out,
    Axis,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lock {
    Both,
    X,
    Y,
    Aspect,
    Diagonal,
}
#[derive(Debug, Clone, Copy)]
pub struct DragMotion {
    plot: usize,
    x: [f64; 2],
    y: [f64; 2],
    aspect: f64,
    mode: DragMode,
    lock: Lock,
    finalize: bool,
}
impl DragMotion {
    fn project(self, mut view: Axes) -> Axes {
        let Some(vertical) = view.y.get_mut(self.plot) else {
            return view;
        };
        let [x0, x1] = self.x;
        let [y0, y1] = self.y;
        let (mut dx, mut dy) = (x1 - x0, y0 - y1); // Y points upward like Matplotlib.
        match self.lock {
            Lock::Aspect => {
                let ratio = if matches!(self.mode, DragMode::Pan | DragMode::Axis) {
                    self.aspect
                } else {
                    1.
                };
                if (dx * ratio).abs() > dy.abs() {
                    dy = dx * ratio;
                } else {
                    dx = dy / ratio;
                }
            }
            Lock::Diagonal => {
                let ratio = if self.mode == DragMode::Pan {
                    self.aspect
                } else {
                    1.
                };
                if (dx * ratio).abs() > 2. * dy.abs() {
                    dy = 0.;
                } else if dy.abs() > 2. * (dx * ratio).abs() {
                    dx = 0.;
                } else if (dx * ratio).abs() > dy.abs() {
                    dy = (dx * ratio).abs().copysign(dy);
                } else {
                    dx = (dy / ratio).abs().copysign(dx);
                }
            }
            _ => {}
        }
        let zoom = |axis: [f64; 2], a: f64, b: f64, d: f64| {
            let span = axis[1] - axis[0];
            match self.mode {
                DragMode::Pan | DragMode::Axis => fit(axis[0] - span * d, span, 4.),
                DragMode::Scale => {
                    let factor = 10_f64.powf((-d).clamp(-6., 6.));
                    let next = (span * factor).clamp(1e-6, 9.);
                    fit(axis[0] + (span - next) * a, next, 4.)
                }
                DragMode::In | DragMode::Out => {
                    let width = (b - a).abs();
                    if width <= 1e-6 {
                        return axis;
                    }
                    if self.mode == DragMode::In {
                        fit(axis[0] + span * a.min(b), span * width, 4.)
                    } else {
                        let next = (span / width).min(9.);
                        fit(axis[0] - next * a.min(b), next, 4.)
                    }
                }
            }
        };
        if self.mode != DragMode::Axis && self.lock != Lock::Y {
            view.x = zoom(view.x, x0, x1, dx);
        }
        if self.lock != Lock::X || self.mode == DragMode::Axis {
            // Top-down coordinates reverse pan, but not the direction of
            // dragging up to zoom in on the Y axis.
            *vertical = zoom(
                *vertical,
                y0,
                y1,
                if self.mode == DragMode::Scale {
                    dy
                } else {
                    -dy
                },
            );
        }
        view
    }
}

fn fit(start: f64, span: f64, overscan: f64) -> [f64; 2] {
    let span = span.clamp(1e-6, 1. + 2. * overscan);
    let start = start.clamp(-overscan, 1. + overscan - span);
    [if start == 0. { 0. } else { start }, start + span]
}

impl Dialog {
    fn sources(&self, a: &App) -> Vec<String> {
        parts(a.sheet())
            .iter()
            .filter(|c| match self.kind {
                Kind::Bode => matches!(kind(c), "VAC" | "FGEN"),
                _ => matches!(kind(c), "V" | "I"),
            })
            .map(|c| name(c).to_owned())
            .collect()
    }
    pub(super) fn init_sweep(&mut self, a: &App) {
        let ac = self.kind == Kind::Bode;
        let source = self.sources(a).into_iter().next().unwrap_or_default();
        let node = nodes(a.sheet())
            .unwrap_or_default()
            .into_keys()
            .next()
            .unwrap_or_default();
        self.fields.extend([
            ("source", source),
            ("node", node),
            ("ref", "0".into()),
            ("start", if ac { "1" } else { "0" }.into()),
            ("stop", if ac { "100000" } else { "5" }.into()),
            ("count", if ac { "400" } else { "101" }.into()),
            ("temperature", "27".into()),
            ("noise", "0".into()),
            ("scale", "log".into()),
            ("resistor", "—".into()),
            ("load", "—".into()),
        ]);
    }
    fn request(&self, a: &App) -> Result<Request, String> {
        let f = &self.fields;
        let ac = self.kind == Kind::Bode;
        let find = |k: &str| parts(a.sheet()).iter().position(|c| name(c) == f[k]);
        let val = |k: &str| {
            parse_si(&f[k])
                .ok_or_else(|| format!("{k} · {}", a.tr("Invalid value", "Valor inválido")))
        };
        let nodes = nodes(a.sheet())?;
        let pin = |k: &str| {
            if ac && f[k] == "0" {
                return Ok(GROUND_PIN);
            }
            nodes
                .get(&f[k])
                .copied()
                .ok_or(a.tr("Select an output node", "Elige un nodo de salida"))
        };
        let noise = ac && f["noise"] == "1";
        Ok(Request {
            ac,
            source: find("source").ok_or(a.tr(
                "Select an independent source",
                "Elige una fuente independiente",
            ))?,
            out: pin("node")?,
            reference: if ac && f["ref"] != "0" {
                Some(pin("ref")?)
            } else {
                None
            },
            start: val("start")?,
            stop: val("stop")?,
            count: f["count"]
                .parse()
                .map_err(|_| a.tr("Invalid sample count", "Número de muestras inválido"))?,
            log: ac && f["scale"] == "log",
            kelvin: if noise {
                Some(val("temperature")? + 273.15)
            } else {
                None
            },
            resistor: if noise { find("resistor") } else { None },
            load: if noise && find("resistor").is_some() {
                find("load")
            } else {
                None
            },
        })
    }
    pub(super) fn run(&mut self, a: &App) -> Task<Msg> {
        if self.busy() {
            self.cancel();
            self.error = a.tr("Sweep cancelled", "Barrido cancelado").into();
            return Task::none();
        }
        self.error.clear();
        self.sweep = None;
        self.cursor = 0;
        self.bode = Viewport {
            peak: self.bode.peak,
            ..Viewport::default()
        };
        let request = match self.request(a) {
            Ok(r) => r,
            Err(e) => {
                self.error = e;
                return Task::none();
            }
        };
        let mut sheet = a.sheet().clone();
        // Include pending instrument edits in the snapshot, without launching
        // the schematic or modifying the document.
        for p in &a.panels {
            if panels::instrument(&p.kind) {
                match p.draft(a.sheet()) {
                    Ok(c) => sheet["components"][p.i] = c,
                    Err(e) => {
                        self.error = e;
                        return Task::none();
                    }
                }
            }
        }
        let mut doc = a.doc.clone();
        let index = a.idx;
        *sheet_mut(Arc::make_mut(&mut doc), index) = sheet;
        let cancel = Arc::new(AtomicBool::new(false));
        self.running = Some(cancel.clone());
        Task::perform(
            async move {
                let result = crate::project::prepare(&doc, index)
                    .and_then(|s| request.solve(s.into_owned(), &cancel))
                    .map(Arc::new);
                Event::Done(cancel, result)
            },
            msg,
        )
    }
    pub(super) fn sweep_view<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let ac = self.kind == Kind::Bode;
        let f = &self.fields;
        let mut labels = nodes(a.sheet())
            .unwrap_or_default()
            .into_keys()
            .collect::<Vec<_>>();
        if ac {
            labels.insert(0, "0".into());
        }
        let sources = self.sources(a);
        let missing_ac = ac && sources.is_empty();
        let mut source = column![
            field(
                if ac {
                    t("AC source", "Fuente CA")
                } else {
                    t("Independent source", "Fuente independiente")
                },
                pick(f, "source", sources)
            ),
            field(
                if ac {
                    t("Output node (Vout)", "Nodo de salida")
                } else {
                    t("Observed node", "Nodo observado")
                },
                pick(f, "node", labels.clone())
            )
        ]
        .spacing(5);
        if ac {
            source = source.push(field(
                t("Reference node", "Referencia"),
                pick(f, "ref", labels),
            ));
        }
        let unit = if ac {
            "Hz"
        } else if parts(a.sheet())
            .iter()
            .any(|c| name(c) == f["source"] && kind(c) == "I")
        {
            "A"
        } else {
            "V"
        };
        let numeric = |key: &'static str, step: Step| {
            container(
                number_input("", &f[key], step, move |s| msg(Event::Edit(key, s)))
                    .size(13)
                    .padding(6)
                    .style(field_style)
                    .on_submit(msg(Event::Accept)),
            )
            .id(container::Id::new(format!("sweep-{key}")))
        };
        let (span, count) = if ac {
            (
                Step::precision().bounded(0.001, 1e9),
                Step::integer(10, 5000),
            )
        } else {
            (
                Step::engineering(1, 1).bounded(-1e6, 1e6),
                Step::integer(2, 10001),
            )
        };
        let mut form = column![
            field(
                format!("{} ({unit})", t("Start", "Inicio")),
                numeric("start", span)
            ),
            field(
                format!("{} ({unit})", t("Stop", "Fin")),
                numeric("stop", span)
            ),
            field(t("Samples", "Muestras"), numeric("count", count))
        ]
        .spacing(5);
        if ac {
            let scales = [t("Logarithmic", "Logarítmica"), t("Linear", "Lineal")];
            let on = f["noise"] == "1";
            form = form
                .push(field(
                    t("Frequency scale", "Escala"),
                    pick_list(
                        scales,
                        Some(scales[usize::from(f["scale"] == "linear")]),
                        move |s| {
                            msg(Event::Edit(
                                "scale",
                                if s == scales[0] { "log" } else { "linear" }.into(),
                            ))
                        },
                    )
                    .padding(5)
                    .style(ui::selector)
                    .text_size(12)
                    .width(Fill),
                ))
                .push(
                    checkbox(t("Small-signal noise", "Ruido de pequeña señal"), on)
                        .on_toggle(|v| msg(Event::Edit("noise", u8::from(v).to_string())))
                        .style(ui::check_style)
                        .size(15)
                        .text_size(13),
                );
            let mut rs = vec!["—".to_string()];
            rs.extend(
                parts(a.sheet())
                    .iter()
                    .filter(|c| kind(c) == "R")
                    .map(|c| name(c).to_owned()),
            );
            let muted = |key: &str| -> Element<'_, Msg> {
                container(text(f[key].clone()).size(12).color(MUTED))
                    .width(Fill)
                    .padding(6)
                    .style(|_| container::Style::default().background(INK))
                    .into()
            };
            form = form
                .push(field(
                    t("Temperature (°C)", "Temperatura (°C)"),
                    if on {
                        numeric(
                            "temperature",
                            Step::engineering(1, 0).bounded(-273.14, 2000.),
                        )
                        .into()
                    } else {
                        muted("temperature")
                    },
                ))
                .push(field(
                    t("Source resistor", "Resistencia fuente"),
                    if on {
                        pick(f, "resistor", rs.clone())
                    } else {
                        muted("resistor")
                    },
                ))
                .push(field(
                    t("Noiseless load", "Carga sin ruido"),
                    if on && f["resistor"] != "—" {
                        pick(f, "load", rs)
                    } else {
                        muted("load")
                    },
                ));
        }
        let run = choice(
            if self.busy() {
                t("Cancel sweep", "Cancelar barrido")
            } else if ac {
                t("Calculate", "Calcular")
            } else {
                t("Run sweep", "Ejecutar barrido")
            },
            msg(Event::Accept),
            true,
        )
        .width(Fill);
        let run = run.on_press_maybe((self.busy() || !missing_ac).then(|| msg(Event::Accept)));
        let close = action(t("Close", "Cerrar"), msg(Event::Cancel));
        let export = action(t("Export CSV…", "Exportar CSV…"), msg(Event::Export))
            .on_press_maybe(self.sweep.as_ref().map(|_| msg(Event::Export)))
            .width(Fill);
        if !ac {
            let header = |s: String| text(s).size(13).center().width(Fill);
            let mut table = column![
                row![
                    iced::widget::Space::new(43, 1),
                    header(format!("{} ({unit})", f["source"])),
                    header(format!("V({}) (V)", f["node"]))
                ]
                .padding([4, 8])
            ]
            .spacing(5);
            if let Some(s) = &self.sweep {
                // Three text runs keep a 10,001-point sweep scrollable without
                // constructing tens of thousands of independent text widgets.
                let mut columns = [String::new(), String::new(), String::new()];
                use std::fmt::Write;
                for (j, p) in s.points.iter().enumerate() {
                    let _ = writeln!(columns[0], "{}", j + 1);
                    for k in 0..2 {
                        let v = p[k];
                        let mut num = format!("{v:.9}");
                        if v != 0. && !(1e-6..1e6).contains(&v.abs()) {
                            num = format!("{v:.7e}");
                        } else {
                            num = num.trim_end_matches('0').trim_end_matches('.').to_owned();
                        }
                        let _ = writeln!(columns[k + 1], "{num}");
                    }
                }
                let [idx, source, volts] = columns.map(|s| {
                    text(s)
                        .font(iced::Font::MONOSPACE)
                        .size(13)
                        .line_height(iced::widget::text::LineHeight::Absolute(iced::Pixels(23.)))
                });
                let rows = row![
                    idx.width(43).color(MUTED),
                    source.width(Fill),
                    volts.width(Fill)
                ]
                .padding([4, 8])
                .width(Fill);
                table = table.push(scrollable(rows).width(Fill).height(Fill));
            }
            let status = if self.busy() {
                t(
                    "Solving DC operating points…",
                    "Calculando puntos de operación…",
                )
            } else if self.sweep.is_some() {
                t("Sweep complete", "Barrido completo")
            } else {
                ""
            };
            return column![
                source,
                form,
                run,
                text(status).size(12),
                container(table)
                    .padding(6)
                    .width(Fill)
                    .height(Fill)
                    .style(|_| container::Style::default().background(INK)),
                row![export, close].spacing(6)
            ]
            .spacing(6)
            .into();
        }
        let mut left = column![
            group(
                t("Input / Output Signal", "Señal de entrada y salida"),
                source
            ),
            group(t("Sweep", "Barrido"), form),
            row![run, close].spacing(6),
            export
        ]
        .spacing(8);
        if missing_ac {
            left = left.push(
                text(t(
                    "Add an AC voltage source or a function generator to run a sweep.",
                    "Añade una fuente de CA o un generador de funciones para calcular el barrido.",
                ))
                .size(13),
            );
        }
        if let Some(s) = &self.sweep {
            let [hz, gain, _, out, input, nf] = s.points[self.cursor];
            let [ratio, phase] = s.transfer[self.cursor];
            let mut readout = format!(
                "f: {}\n|H|: {gain:+.3} dB  ({} V/V)\n∠H: {phase:+.2}°",
                si(hz, "Hz"),
                gain_ratio(ratio)
            );
            if s.band.is_some() {
                readout.push_str(&format!(
                    "\nOUT {} /√Hz    IN {} /√Hz",
                    si(out, "V"),
                    si(input, "V")
                ));
                if nf.is_finite() {
                    readout.push_str(&format!("\nNF {nf:.3} dB"));
                }
            }
            let format_edge = |v: Option<f64>| {
                v.map_or_else(|| t("No crossing", "Sin cruce").into(), |hz| si(hz, "Hz"))
            };
            let (gain, cut) = if self.bode.peak {
                let (peak, [lower, upper]) = s.peak_band();
                (
                    peak,
                    format!(
                        "{}   {}\n{}   {}",
                        t("Lower", "Inferior"),
                        format_edge(lower),
                        t("Upper", "Superior"),
                        format_edge(upper)
                    ),
                )
            } else {
                (s.points[0][1], format_edge(s.cutoff))
            };
            let mut notes = column![
                checkbox(
                    t("−3 dB from peak gain", "−3 dB desde la ganancia máxima"),
                    self.bode.peak
                )
                .on_toggle(|v| msg(Event::Bode(Navigation::Peak(v))))
                .style(ui::check_style)
                .text_size(12),
                text(format!(
                    "{}   {gain:+.3} dB  ({} V/V)",
                    if self.bode.peak {
                        t("Peak gain", "Ganancia máxima")
                    } else {
                        t("Initial gain", "Ganancia inicial")
                    },
                    gain_ratio(if self.bode.peak {
                        s.transfer.iter().map(|r| r[0]).fold(0., f64::max)
                    } else {
                        s.transfer[0][0]
                    })
                ))
                .size(13),
                text(format!("−3 dB   {cut}")).size(13),
                text(format!(
                    "{}   {:+.2} dB/dec",
                    t("Final slope", "Pendiente final"),
                    s.slope
                ))
                .size(13)
            ]
            .spacing(4);
            if let Some([out, input]) = s.band {
                notes = notes.push(
                    text(format!(
                        "RMS · OUT {}    IN {}",
                        si(out, "V"),
                        si(input, "V")
                    ))
                    .size(12),
                );
            }
            left = left
                .push(group(
                    t("Cursor (click the chart)", "Cursor (clic en la gráfica)"),
                    text(readout).size(13),
                ))
                .push(group(t("Notable points", "Puntos destacados"), notes));
        }
        let nav = |label: &'static str, command: Navigation, enabled: bool, selected: bool| {
            let event = msg(Event::Bode(command));
            choice(label, event.clone(), selected)
                .on_press_maybe(enabled.then_some(event))
                .padding([5, 7])
        };
        let available = self.sweep.is_some();
        let center = self.sweep.as_ref().map_or(0.5, |s| {
            self.bode.fraction(
                self.bode
                    .figure
                    .appearance
                    .x_domain(s)
                    .fraction(s.points[self.cursor][0]),
            )
        });
        let toolbar = row![
            nav(
                t("Reset", "Restablecer"),
                Navigation::Home,
                available,
                false
            ),
            nav(
                t("Back", "Atrás"),
                Navigation::Back,
                self.bode.index > 0,
                false
            ),
            nav(
                t("Next", "Siguiente"),
                Navigation::Forward,
                self.bode.index + 1 < self.bode.ranges.len(),
                false
            ),
            nav(
                t("Cursor", "Cursor"),
                Navigation::PanMode(false),
                available,
                !self.bode.pan && !self.bode.box_zoom
            ),
            nav(
                t("Zoom box", "Área"),
                Navigation::BoxMode,
                available,
                self.bode.box_zoom
            ),
            nav(
                t("Pan", "Desplazar"),
                Navigation::PanMode(true),
                available,
                self.bode.pan
            ),
            nav(
                "−",
                Navigation::Zoom {
                    anchor: center,
                    factor: 1.5
                },
                available,
                false
            ),
            nav(
                "+",
                Navigation::Zoom {
                    anchor: center,
                    factor: 1. / 1.5
                },
                available,
                false
            ),
            nav(
                t("Save PNG…", "Guardar PNG…"),
                Navigation::Figure(figure::Edit::Export(figure::Export::Png, a.english)),
                available,
                false
            )
        ]
        .spacing(4);
        let f = &self.bode.figure;
        let count = self.sweep.as_ref().map_or(2, |s| figure::count(s));
        let mut plots = Column::new().spacing(f.appearance.gap);
        let opts = Navigation::Figure(figure::Edit::Show);
        let exports = row![
            nav(t("Format…", "Formato…"), opts, available, f.open()),
            nav(
                t("Save SVG…", "Guardar SVG…"),
                Navigation::Figure(figure::Edit::Export(figure::Export::Svg, a.english)),
                available,
                false
            ),
        ]
        .spacing(4);
        let exports = exports.push(nav(
            t("Save PDF…", "Guardar PDF…"),
            Navigation::Figure(figure::Edit::Export(figure::Export::Pdf, a.english)),
            available,
            false,
        ));
        let coordinates = match self.bode.coordinates {
            Some((i, [hz, v])) => format!(
                "{}  ·  {} {}",
                si(hz, "Hz"),
                format_tick(v),
                ["dB", "°", "nV/√Hz", "dB"][i]
            ),
            None => t("X/Y coordinates", "Coordenadas X/Y").into(),
        };
        let exports = exports
            .push(text(coordinates).size(12).color(MUTED))
            .align_y(Center);
        for i in 0..count {
            let title = f.appearance.caption(i, figure::titles(a.english)[i]);
            let heading: Element<'_, Msg> = if i == 2 {
                let (out, out_color) = f.appearance.legend(i, 0, t("Output", "Salida"));
                let (input, in_color) = f.appearance.legend(i, 1, t("Input", "Entrada"));
                row![
                    text(title).size(13).font(bold()),
                    text(format!("━ {out}")).size(12).color(out_color),
                    text(format!("┄ {input}")).size(12).color(in_color),
                ]
                .spacing(10)
                .align_y(Center)
                .into()
            } else {
                text(title).size(13).font(bold()).into()
            };
            plots = plots.push(
                column![
                    container(heading).center_x(Fill),
                    canvas::Canvas::new(self.bode_plot(i))
                        .height(Fill)
                        .width(Fill),
                ]
                .spacing(7)
                .height(Fill),
            );
        }
        let left = self
            .sweep
            .as_ref()
            .and_then(|s| f.options(s, a.english))
            .unwrap_or_else(|| scrollable(left.padding([0, 6])).width(334).into());
        row![
            left,
            column![
                toolbar.wrap(),
                exports.wrap(),
                container(plots.height(Fill).width(Fill))
                    .height(Fill)
                    .width(Fill)
            ]
            .spacing(5)
            .height(Fill)
            .width(Fill)
        ]
        .spacing(12)
        .into()
    }
}

impl Dialog {
    fn bode_plot(&self, index: usize) -> Plot {
        let view = self.bode.visible_axes();
        Plot {
            sweep: self.sweep.clone(),
            index,
            cursor: self.cursor,
            range: view.x,
            vertical: view.y[index],
            appearance: self.bode.figure.appearance.clone(),
            peak: self.bode.peak,
            #[cfg(target_os = "macos")]
            id: self.id,
            pan: self.bode.pan,
            box_zoom: self.bode.box_zoom,
        }
    }
    pub(super) fn navigate_bode(&mut self, command: Navigation) -> Task<Msg> {
        let Some(sweep) = &self.sweep else {
            return Task::none();
        };
        #[cfg(target_os = "macos")]
        if matches!(command,Navigation::Pinch(id,_,_) if id!=self.id) {
            return Task::none();
        }
        if let Navigation::Figure(change) = command {
            let result = if let figure::Edit::Export(format, english) = change {
                let extension = format.extension();
                rfd::FileDialog::new()
                    .add_filter(extension.to_uppercase(), &[extension])
                    .set_file_name(format!("bode.{extension}"))
                    .save_file()
                    .map_or(Ok(()), |path| self.export_figure(&path, format, english))
            } else {
                self.bode.figure.update(change, sweep).map(|reset| {
                    if reset {
                        self.bode.ranges.clear();
                        self.bode.index = 0;
                        self.bode.live = None;
                    }
                })
            };
            self.error = result.err().unwrap_or_default();
            return Task::none();
        }
        self.bode.apply(command, sweep.points.len());
        Task::none()
    }
    fn export_figure(
        &self,
        path: &Path,
        format: figure::Export,
        english: bool,
    ) -> Result<(), String> {
        let extension = format.extension();
        let with_extension;
        let path = match path.extension() {
            None => {
                with_extension = path.with_extension(extension);
                &with_extension
            }
            Some(ext) if ext.eq_ignore_ascii_case(extension) => path,
            Some(_) => return Err(format!("Use .{extension} / Usá .{extension}")),
        };
        let Some(s) = &self.sweep else {
            return Err("Run an AC sweep first / Primero calculá el barrido".into());
        };
        let appearance = &self.bode.figure.appearance;
        let render = |i, f: &mut dyn figure::Painter, b| self.bode_plot(i).draw_content(f, b, 22.);
        match format {
            figure::Export::Png => figure::png(path, s, appearance, english, render),
            figure::Export::Svg => {
                atomic_write(path, figure::svg(s, appearance, english, render).as_bytes())
            }
            figure::Export::Pdf => figure::pdf(path, s, appearance, english, render),
        }
    }
}

struct Plot {
    peak: bool,
    #[cfg(target_os = "macos")]
    id: window::Id,
    vertical: [f64; 2],
    sweep: Option<Arc<Sweep>>,
    index: usize,
    cursor: usize,
    range: [f64; 2],
    appearance: figure::Appearance,
    pan: bool,
    box_zoom: bool,
}

impl Plot {
    fn bounds(&self, b: Rectangle) -> Rectangle {
        self.appearance.bounds(self.index, b)
    }
    fn x_domain(&self, s: &Sweep) -> figure::Axis {
        self.appearance.x_domain(s)
    }
    fn coordinate(&self, s: &Sweep, x: f64, y: f64) -> Option<[f64; 2]> {
        let [lo, hi] = self.range;
        let [top, bottom] = self.vertical;
        let x = self.x_domain(s).at(lo + (hi - lo) * x);
        let y = self
            .appearance
            .y_domain(self.index, Some(s))
            .at(1. - top - (bottom - top) * y);
        (x.is_finite() && y.is_finite()).then_some([x, y])
    }

    fn draw_content(&self, f: &mut dyn figure::Painter, b: Rectangle, offset_y: f32) {
        let mut plot = self.bounds(b);
        plot.y += offset_y;
        let columns = figure::columns(self.index);
        let scale = figure::units(self.index);
        let [left, right] = self.range;
        let [top, bottom] = self.vertical;
        let w = plot.width;
        let h = plot.height;
        let x = |t: f32| plot.x + w * t;
        let y = |t: f32| plot.y + h * t;
        let label = |f: &mut dyn figure::Painter, x, y, content| {
            f.label(canvas::Text {
                position: Point::new(x, y),
                content,
                size: 11.into(),
                color: MUTED,
                ..Default::default()
            })
        };
        f.rectangle(Point::new(0., offset_y), b.size(), BODY);
        let axis = self.appearance.y_domain(self.index, self.sweep.as_deref());
        for (t, v, major) in axis.ticks(1. - bottom, 1. - top, h, 35.) {
            let yp = y(1. - t);
            let color = if major {
                EDGE
            } else {
                Color { a: 0.35, ..EDGE }
            };
            f.rectangle(Point::new(plot.x, yp - 0.5), iced::Size::new(w, 1.), color);
            if major {
                label(f, 4., yp - 6., format_tick(v));
            }
        }
        if !self.appearance.y_label(self.index).is_empty() {
            label(
                f,
                4.,
                offset_y + 1.,
                self.appearance.y_label(self.index).into(),
            );
        }
        let Some(s) = &self.sweep else {
            return;
        };
        let freq = self.x_domain(s);
        for (t, v, major) in freq.ticks(left, right, w, 95.) {
            let color = if major {
                EDGE
            } else {
                Color { a: 0.35, ..EDGE }
            };
            f.rectangle(
                Point::new(x(t) - 0.5, plot.y),
                iced::Size::new(1., h),
                color,
            );
            if major {
                label(
                    f,
                    (x(t) - 18.).min(plot.x + w - 40.),
                    plot.y + h + 5.,
                    si(v, "Hz"),
                );
            }
        }
        if !self.appearance.x_label().is_empty() {
            f.label(canvas::Text {
                position: Point::new(plot.x + w * 0.5, plot.y + h + 18.),
                horizontal_alignment: iced::alignment::Horizontal::Center,
                size: 11.into(),
                color: MUTED,
                content: self.appearance.x_label().into(),
                ..Default::default()
            });
        }
        let levels: &[f64] = match self.index {
            0 => &[(if self.peak {
                s.peak_band().0
            } else {
                s.points[0][1]
            }) - 3.],
            1 => &[-180., -90., 0., 90., 180.],
            _ => &[],
        };
        let fx = |v: f64| (freq.fraction(v) - left) / (right - left);
        let fy = |v: f64| (1. - axis.fraction(v * scale) - top) / (bottom - top);
        for &level in levels {
            let t = fy(level);
            if (0.0..=1.0).contains(&t) {
                for d in (0..w.ceil() as usize).step_by(10) {
                    f.rectangle(
                        Point::new(plot.x + d as f32, y(t as f32) - 0.5),
                        iced::Size::new((w - d as f32).min(6.), 1.),
                        MUTED,
                    );
                }
            }
        }
        // Clip each polyline segment to the visible chart, also when the
        // display scale differs from the actual acquisition grid.
        for (n, &col) in columns.iter().enumerate() {
            let path = Shape::new(|path| {
                let mut disconnected = true;
                for pair in s.points.windows(2) {
                    let a = [fx(pair[0][0]), fy(pair[0][col])];
                    let b = [fx(pair[1][0]), fy(pair[1][col])];
                    let Some([from, to]) = clip(a, b) else {
                        disconnected = true;
                        continue;
                    };
                    let pt = |t: f64| {
                        Point::new(
                            x(((1. - t) * a[0] + t * b[0]).clamp(0., 1.) as f32),
                            y(((1. - t) * a[1] + t * b[1]).clamp(0., 1.) as f32),
                        )
                    };
                    if disconnected || from > 0. {
                        path.move_to(pt(from));
                    }
                    path.line_to(pt(to));
                    disconnected = to < 1.;
                }
            });
            f.stroke_path(&path, self.appearance.styled_trace(self.index, n));
        }
        let cursor = fx(s.points[self.cursor][0]);
        if (0.0..=1.0).contains(&cursor) {
            f.rectangle(
                Point::new(x(cursor as f32) - 0.5, plot.y),
                iced::Size::new(1., h),
                WHITE,
            );
        }
    }
}

fn clip(a: [f64; 2], b: [f64; 2]) -> Option<[f64; 2]> {
    let (mut from, mut to) = (0_f64, 1_f64);
    for (a, b) in a.into_iter().zip(b) {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        if a == b {
            if !(0.0..=1.0).contains(&a) {
                return None;
            }
        } else {
            let d = b - a;
            let (lo, hi) = (-a / d, (1. - a) / d);
            from = from.max(lo.min(hi));
            to = to.min(lo.max(hi));
        }
    }
    (from < to).then_some([from, to])
}

#[derive(Default)]
struct Pointer {
    drag: Option<(mouse::Button, DragMode, Point)>,
    modifiers: keyboard::Modifiers,
    x: bool,
    y: bool,
    hover: bool,
}
impl Pointer {
    fn lock(&self) -> Lock {
        match (self.x, self.y) {
            (true, false) => Lock::X,
            (false, true) => Lock::Y,
            _ if self.modifiers.control() => Lock::Aspect,
            _ if self.modifiers.shift() => Lock::Diagonal,
            _ => Lock::Both,
        }
    }
}

impl canvas::Program<Msg> for Plot {
    type State = Pointer;
    fn update(
        &self,
        state: &mut Self::State,
        e: canvas::Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::{Captured, Ignored};
        use keyboard::{Event as KeyEvent, Key, key::Named};
        use mouse::{Button, Event as MouseEvent, ScrollDelta};
        let Some(s) = &self.sweep else {
            *state = Pointer::default();
            return (Ignored, None);
        };
        let send = |command| (Captured, Some(msg(Event::Bode(command))));
        if let canvas::Event::Keyboard(key) = e {
            match key {
                KeyEvent::ModifiersChanged(mods) => state.modifiers = mods,
                KeyEvent::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                } if state.drag.take().is_some() => {
                    return send(Navigation::CancelDrag);
                }
                KeyEvent::KeyPressed {
                    key: Key::Character(k),
                    ..
                } => match k.to_ascii_lowercase().as_str() {
                    "x" => state.x = true,
                    "y" => state.y = true,
                    _ => {}
                },
                KeyEvent::KeyReleased {
                    key: Key::Character(k),
                    ..
                } => match k.to_ascii_lowercase().as_str() {
                    "x" => state.x = false,
                    "y" => state.y = false,
                    _ => {}
                },
                _ => {}
            }
            return (Ignored, None);
        }
        let canvas::Event::Mouse(event) = e else {
            return (Ignored, None);
        };
        let plot = self.bounds(b);
        let fraction = |p: Point| {
            [
                f64::from((p.x - plot.x) / plot.width),
                f64::from((p.y - plot.y) / plot.height),
            ]
        };
        let local = |p: Point| Point::new(p.x - b.x, p.y - b.y);
        if let Some((button, mode, start)) = state.drag {
            let (end, finalize) = match event {
                MouseEvent::CursorMoved { position } => (local(position), false),
                MouseEvent::ButtonReleased(released) if released == button => {
                    state.drag = None;
                    let Some(end) = c.position().map(local) else {
                        return send(Navigation::CancelDrag);
                    };
                    (end, true)
                }
                MouseEvent::CursorLeft | MouseEvent::ButtonPressed(_) => {
                    *state = Pointer::default();
                    return send(Navigation::CancelDrag);
                }
                _ => return (Captured, None),
            };
            let lock = state.lock();
            let [a, b] = fraction(start);
            let [mut x, mut y] = fraction(end);
            if matches!(mode, DragMode::In | DragMode::Out) {
                x = x.clamp(0., 1.);
                y = y.clamp(0., 1.);
                if !finalize {
                    return (Captured, Some(Msg::Refresh));
                }
                if lock != Lock::Y && (x - a).abs() * f64::from(plot.width) < 5.
                    || lock != Lock::X && (y - b).abs() * f64::from(plot.height) < 5.
                {
                    return send(Navigation::CancelDrag);
                }
            }
            return send(Navigation::Drag(DragMotion {
                plot: self.index,
                x: [a, x],
                y: [b, y],
                aspect: f64::from(plot.width / plot.height),
                mode,
                lock,
                finalize,
            }));
        }
        let position = c.position_in(b);
        let hit = position.filter(|p| plot.contains(*p));
        if matches!(
            event,
            MouseEvent::CursorMoved { .. } | MouseEvent::CursorLeft
        ) {
            let point = hit.and_then(|p| {
                let [x, y] = fraction(p);
                self.coordinate(s, x, y)
            });
            if point.is_some() || state.hover {
                state.hover = point.is_some();
                return (
                    Ignored,
                    Some(msg(Event::Bode(Navigation::Hover(self.index, point)))),
                );
            }
            return (Ignored, None);
        }
        let Some(p) = position.filter(|p| {
            p.x <= plot.x + plot.width && (plot.y..=plot.y + plot.height).contains(&p.y)
        }) else {
            return (Ignored, None);
        };
        let [x, y] = fraction(p);
        match event {
            MouseEvent::ButtonPressed(button @ (Button::Left | Button::Right)) => {
                let mode = match (hit.is_some(), self.pan, self.box_zoom, button) {
                    (false, _, _, Button::Left) => DragMode::Axis,
                    (true, true, _, Button::Left) => DragMode::Pan,
                    (true, true, _, Button::Right) => DragMode::Scale,
                    (true, _, true, Button::Left) => DragMode::In,
                    (true, _, true, Button::Right) => DragMode::Out,
                    (true, false, false, Button::Left) => {
                        let value = self
                            .x_domain(s)
                            .at(self.range[0] + (self.range[1] - self.range[0]) * x);
                        let frequency = figure::frequency_domain(s).fraction(value);
                        return (Captured, Some(msg(Event::Cursor(frequency))));
                    }
                    _ => return (Ignored, None),
                };
                state.drag = Some((button, mode, p));
                send(Navigation::Hover(self.index, None))
            }
            MouseEvent::WheelScrolled { delta } => {
                if let ScrollDelta::Pixels { x: dx, y: dy } = delta {
                    #[cfg(target_os = "macos")]
                    let scale = crate::mac::power_scroll_scale().max(1.);
                    #[cfg(not(target_os = "macos"))]
                    let scale = 1.;
                    if dx == 0. && dy == 0. {
                        return (Ignored, None);
                    }
                    return send(Navigation::Drag(DragMotion {
                        plot: self.index,
                        x: [0., f64::from(dx / (plot.width * scale))],
                        y: [0., f64::from(dy / (plot.height * scale))],
                        aspect: f64::from(plot.width / plot.height),
                        mode: if hit.is_some() {
                            DragMode::Pan
                        } else {
                            DragMode::Axis
                        },
                        lock: state.lock(),
                        finalize: true,
                    }));
                }
                let ScrollDelta::Lines { y: lines, .. } = delta else {
                    unreachable!()
                };
                if lines == 0. {
                    return (Ignored, None);
                }
                let factor = 0.78_f64.powf(f64::from(lines).clamp(-4., 4.));
                if hit.is_none() {
                    send(Navigation::Vertical {
                        plot: self.index,
                        anchor: y,
                        factor,
                        offset: 0.,
                    })
                } else {
                    send(Navigation::Zoom { anchor: x, factor })
                }
            }
            _ => (Ignored, None),
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        // Tiny-Skia's final damage mask uses the untranslated geometry
        // bounds, even though Canvas translates its primitives. Plot contents
        // already clip against the chart, so let the mask cover its offset.
        #[cfg(nodalab_cpu)]
        let software = false;
        #[cfg(not(nodalab_cpu))]
        let software = matches!(r, Renderer::Secondary(_));
        let size = if software {
            iced::Size::new(b.width + b.x.max(0.), b.height + b.y.max(0.))
        } else {
            b.size()
        };
        let mut f = Frame::new(r, size);
        self.draw_content(&mut f, b, 0.);
        let plot = self.bounds(b);
        #[cfg(target_os = "macos")]
        crate::mac::bode_chart(
            self.id,
            self.index,
            Rectangle {
                x: b.x + plot.x,
                y: b.y + plot.y,
                ..plot
            },
            self.sweep.is_some() && _cursor.position().is_some(),
        );
        if let Some((_, mode @ (DragMode::In | DragMode::Out), p)) = state.drag
            && let Some(to) = _cursor.position()
        {
            let x = (to.x - b.x).clamp(plot.x, plot.x + plot.width);
            let y = (to.y - b.y).clamp(plot.y, plot.y + plot.height);
            let (x, w) = if state.lock() == Lock::Y {
                (plot.x, plot.width)
            } else {
                (x.min(p.x), (x - p.x).abs())
            };
            let (y, h) = if state.lock() == Lock::X {
                (plot.y, plot.height)
            } else {
                (y.min(p.y), (y - p.y).abs())
            };
            let area = Shape::rectangle(Point::new(x, y), iced::Size::new(w, h));
            let ink = if mode == DragMode::Out { YELLOW } else { CYAN };
            f.fill(&area, Color { a: 0.15, ..ink });
            f.stroke(&area, Stroke::default().with_color(ink));
        }
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_rectangle_uses_one_history_entry_for_both_axes() {
        let mut view = Viewport::default();
        view.apply(
            Navigation::Drag(DragMotion {
                plot: 1,
                x: [0.75, 0.25],
                y: [0.25, 0.75],
                aspect: 1.,
                mode: DragMode::In,
                lock: Lock::Both,
                finalize: true,
            }),
            401,
        );
        assert_eq!(view.range(), [0.25, 0.75]);
        assert_eq!(view.axes().y[1], [0.25, 0.75]);
        assert_eq!(view.axes().y[0], [0., 1.]);
        view.apply(Navigation::Back, 401);
        assert_eq!(view.axes(), Axes::default());
        view.apply(Navigation::Forward, 401);
        view.apply(
            Navigation::Drag(DragMotion {
                plot: 1,
                x: [0.5, 0.25],
                y: [0.25, 0.5],
                aspect: 1.,
                mode: DragMode::Pan,
                lock: Lock::Both,
                finalize: true,
            }),
            401,
        );
        assert_eq!(view.range(), [0.375, 0.875]);
        assert_eq!(view.axes().y[1], [0.125, 0.625]);
    }
    #[test]
    fn bode_zoom_pan_and_history_keep_a_shared_domain() {
        let mut v = Viewport::default();
        v.apply(
            Navigation::Zoom {
                anchor: 0.5,
                factor: 0.5,
            },
            101,
        );
        assert_eq!(v.range(), [0.25, 0.75]);
        v.apply(
            Navigation::Drag(DragMotion {
                plot: 0,
                x: [0.5, 0.],
                y: [0., 0.],
                aspect: 1.,
                mode: DragMode::Pan,
                lock: Lock::X,
                finalize: true,
            }),
            101,
        );
        assert_eq!(v.range(), [0.5, 1.]);
        v.apply(Navigation::Back, 101);
        assert_eq!(v.range(), [0.25, 0.75]);
        v.apply(Navigation::Forward, 101);
        assert_eq!(v.range(), [0.5, 1.]);
        assert!((v.fraction(0.6) - 0.2).abs() < 1e-12);
        v.apply(Navigation::Home, 101);
        assert_eq!(v.range(), [0., 1.]);
        v.apply(
            Navigation::Zoom {
                anchor: 1.,
                factor: 0.0001,
            },
            101,
        );
        assert_eq!(v.range(), [0.98, 1.]);
    }

    #[test]
    fn vertical_navigation_keeps_other_axes_and_restores_history() {
        let mut v = Viewport::default();
        v.apply(
            Navigation::Vertical {
                plot: 1,
                anchor: 0.5,
                factor: 0.5,
                offset: 0.,
            },
            101,
        );
        assert_eq!(v.axes().y[1], [0.25, 0.75]);
        assert_eq!(v.axes().y[0], [0., 1.]);
        v.apply(
            Navigation::Vertical {
                plot: 1,
                anchor: 0.,
                factor: 1.,
                offset: -0.5,
            },
            101,
        );
        assert_eq!(v.axes().y[1], [0., 0.5]);
        v.apply(Navigation::Home, 101);
        assert_eq!(v.axes(), Axes::default());
        v.apply(Navigation::Back, 101);
        assert_eq!(v.axes().y[1], [0., 0.5]);
    }
    #[test]
    fn bode_canvas_click_uses_nearest_hz_in_zoomed_log_range() {
        use canvas::Program as _;
        let mut a = App::new();
        a.load(serde_json::json!({"components":[
            {"type":"VAC","name":"V1","node1":"0","node2":"IN","value":1.,"frequency":60.,"x":0,"y":0},
            {"type":"R","name":"R1","node1":"IN","node2":"0","value":1000.,"x":240,"y":0}
        ],"wires":[]}), "Bode cursor fixture".into());
        let _ = a.update(Msg::Show(Kind::Bode));
        let d = a.dialog.as_mut().expect("Bode opened for the active sheet");
        let make_sweep = |frequencies: &[f64], log| Sweep {
            points: frequencies
                .iter()
                .map(|&hz| [hz, 0., 0., 0., 0., 0.])
                .collect(),
            transfer: vec![[1., 0.]; frequencies.len()],
            headers: String::new(),
            cutoff: None,
            slope: 0.,
            band: None,
            log,
        };
        // The closest physical sample is not always at the closest index.
        let irregular = make_sweep(&[1., 3., 11.], false);
        assert_eq!(irregular.nearest_frequency_sample(0.1), 0); // 2 Hz: choose lower on exact tie.
        assert_eq!(irregular.nearest_frequency_sample(0.55), 1); // 6.5 Hz, nearer 3 than 11.
        let sweep = Arc::new(make_sweep(&[1., 10., 100., 1000.], true));
        d.sweep = Some(sweep.clone());
        let plot = Plot {
            peak: false,
            #[cfg(target_os = "macos")]
            id: d.id,
            vertical: [0., 1.],
            sweep: Some(sweep.clone()),
            index: 1,
            cursor: 0,
            range: [1. / 3., 2. / 3.],
            appearance: figure::Appearance::default(),
            pan: false,
            box_zoom: false,
        };
        let bounds = Rectangle {
            x: 11.,
            y: 38.,
            width: 420.,
            height: 170.,
        };
        let rect = plot.bounds(bounds);
        let click = |hz: f64| {
            let cursor = mouse::Cursor::Available(Point::new(
                bounds.x + rect.x + (hz / 10.).log10() as f32 * rect.width,
                bounds.y + rect.y + rect.height * 0.5,
            ));
            let (status, message) = plot.update(
                &mut Pointer::default(),
                canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                bounds,
                cursor,
            );
            assert_eq!(status, canvas::event::Status::Captured);
            message.expect("actual graph click")
        };
        // Midpoint on the log axis is ~31.62; midpoint in Hz is 55.
        // On the zoomed 10..100 Hz plot a click at 45 Hz selects 10, not 100.
        for (hz, expected) in [(45., 10.), (65., 100.)] {
            let _ = a.update(click(hz));
            assert_eq!(sweep.points[a.dialog.as_ref().unwrap().cursor][0], expected);
        }
    }

    #[test]
    fn bode_chart_formatting_preserves_small_values() {
        assert_eq!(gain_ratio(0.), "0");
        assert_eq!(gain_ratio(std::f64::consts::FRAC_1_SQRT_2), "0.7071");
        assert_eq!(gain_ratio(2e-8), "2.000e-8");
        assert_eq!(format_tick(-0.), "0");
        assert_eq!(format_tick(0.1 + 0.2), "0.3");
        assert_ne!(format_tick(2e-8), format_tick(3e-8));
    }

    fn sample_dialog() -> App {
        let mut a = App::new();
        a.english = true;
        a.load(serde_json::json!({"components":[
            {"type":"VAC","name":"V1","value":1.,"frequency":60.,"node1":"0","node2":"IN","x":0,"y":0},
            {"type":"R","name":"R1","value":1000.,"node1":"IN","node2":"OUT","x":240,"y":0},
            {"type":"C","name":"C1","value":1e-6,"node1":"OUT","node2":"0","x":480,"y":0}
        ],"wires":[]}), "Bode controls fixture".into());
        let _ = a.update(Msg::Show(Kind::Bode));
        for (k, v) in [
            ("node", "OUT"),
            ("start", "10"),
            ("stop", "10000"),
            ("count", "101"),
        ] {
            let _ = a.update(msg(Event::Edit(k, v.into())));
        }
        let d = a.dialog.as_ref().unwrap();
        let s = d
            .request(&a)
            .unwrap()
            .solve(a.sheet().clone(), &AtomicBool::new(false))
            .unwrap();
        a.dialog.as_mut().unwrap().sweep = Some(Arc::new(s));
        a
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn app31_bode_arrows_step_hz_and_display_fields_without_overwriting_auto() {
        use crate::dialogs::numeric_keyboard_tests::press;
        use iced::keyboard::key::Named::{ArrowDown, ArrowUp};
        let mut a = sample_dialog();
        let d = a.dialog.as_mut().unwrap();
        d.fields.insert("start", "4.7 k".into());
        d.fields.insert("count", "10".into());
        let id = d.id;
        assert!(
            matches!(&press(a.window_view(id), "sweep-start", ArrowUp)[..],
            [Msg::Dialog(Event::Edit("start", value))] if value == "4.8 k")
        );
        assert!(press(a.window_view(id), "sweep-count", ArrowDown).is_empty());
        let change = |cmd| msg(Event::Bode(Navigation::Figure(cmd)));
        let _ = a.update(change(figure::Edit::Show));
        assert!(press(a.window_view(id), "bode-figure-x_from", ArrowUp).is_empty());
        let samples = a.dialog.as_ref().unwrap().sweep.clone().unwrap();
        let _ = a.update(change(figure::Edit::Value("x_from", "4.7k".into())));
        let messages = press(a.window_view(id), "bode-figure-x_from", ArrowUp);
        assert!(matches!(&messages[..],
            [Msg::Dialog(Event::Bode(Navigation::Figure(figure::Edit::Value("x_from", value))))] if value == "4.8k"));
        for m in messages {
            let _ = a.update(m);
        }
        assert!(Arc::ptr_eq(
            &samples,
            a.dialog.as_ref().unwrap().sweep.as_ref().unwrap()
        ));
    }

    #[test]
    fn bode_widget_navigation_matches_qt_gestures() {
        use canvas::Program as _;
        use mouse::{Button, Event};
        let mut app = sample_dialog();
        let mut pointer = Pointer::default();
        let bounds = Rectangle {
            x: 13.,
            y: 28.,
            width: 520.,
            height: 300.,
        };
        let rect = app.dialog.as_ref().unwrap().bode_plot(0).bounds(bounds);
        let point = |x: f32, y: f32| {
            Point::new(
                bounds.x + rect.x + x * rect.width,
                bounds.y + rect.y + y * rect.height,
            )
        };
        let edit = |app: &mut App, c| {
            let _ = app.update(msg(super::Event::Bode(c)));
        };
        let send = |app: &mut App, p: &mut Pointer, e, at| {
            let plot = app.dialog.as_ref().unwrap().bode_plot(0);
            let (_, m) = plot.update(p, e, bounds, mouse::Cursor::Available(at));
            if let Some(m) = m {
                let _ = app.update(m);
            }
        };
        let press = |app: &mut App, p: &mut Pointer, b, at| {
            send(app, p, canvas::Event::Mouse(Event::ButtonPressed(b)), at)
        };
        let release = |app: &mut App, p: &mut Pointer, b, at| {
            send(app, p, canvas::Event::Mouse(Event::ButtonReleased(b)), at)
        };
        let mov = |app: &mut App, p: &mut Pointer, at| {
            send(
                app,
                p,
                canvas::Event::Mouse(Event::CursorMoved { position: at }),
                at,
            )
        };
        let key = |app: &mut App, p: &mut Pointer, k: &str, on| {
            let base = keyboard::Key::Character(k.into());
            let physical_key = keyboard::key::Physical::Code(keyboard::key::Code::KeyX);
            let location = keyboard::Location::Standard;
            let modifiers = keyboard::Modifiers::empty();
            let e = if on {
                keyboard::Event::KeyPressed {
                    key: base.clone(),
                    modified_key: base,
                    physical_key,
                    location,
                    modifiers,
                    text: None,
                }
            } else {
                keyboard::Event::KeyReleased {
                    key: base,
                    location,
                    modifiers,
                }
            };
            send(app, p, canvas::Event::Keyboard(e), point(0.2, 0.5));
        };
        let view = |a: &App| a.dialog.as_ref().unwrap().bode.visible_axes();
        let history = |a: &App| a.dialog.as_ref().unwrap().bode.ranges.len();
        let close = |actual: [f64; 2], expected: [f64; 2]| {
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 2e-6),
                "{actual:?} not near {expected:?}"
            );
        };
        edit(&mut app, Navigation::BoxMode);
        press(&mut app, &mut pointer, Button::Left, point(0.2, 0.2));
        mov(&mut app, &mut pointer, point(0.8, 0.8));
        assert_eq!(
            view(&app),
            Axes::default(),
            "rectangle is a preview, not a pan"
        );
        release(&mut app, &mut pointer, Button::Left, point(0.8, 0.8));
        let zoom = view(&app);
        close(zoom.x, [0.2, 0.8]);
        close(zoom.y[0], [0.2, 0.8]);
        assert_eq!(zoom.y[1], [0., 1.]);
        key(&mut app, &mut pointer, "x", true);
        press(&mut app, &mut pointer, Button::Right, point(0.2, 0.5));
        release(&mut app, &mut pointer, Button::Right, point(0.8, 0.5));
        let unzoom = view(&app);
        close(unzoom.x, [0., 1.]);
        assert_eq!(unzoom.y, zoom.y);
        edit(&mut app, Navigation::Back);
        assert_eq!(view(&app), zoom);
        edit(&mut app, Navigation::Forward);
        assert_eq!(view(&app), unzoom);
        edit(&mut app, Navigation::Home);
        edit(&mut app, Navigation::PanMode(true));
        let entries = history(&app);
        press(&mut app, &mut pointer, Button::Left, point(0.4, 0.4));
        mov(&mut app, &mut pointer, point(0.5, 0.5));
        close(view(&app).x, [-0.1, 0.9]);
        assert_eq!(history(&app), entries);
        mov(&mut app, &mut pointer, point(0.6, 0.6));
        let live = view(&app).x;
        close(live, [-0.2, 0.8]);
        assert_eq!(view(&app).y, Axes::default().y);
        release(&mut app, &mut pointer, Button::Left, point(0.6, 0.6));
        assert_eq!(history(&app), entries + 1, "one history cell per drag");
        key(&mut app, &mut pointer, "x", false);
        edit(&mut app, Navigation::Home);
        send(
            &mut app,
            &mut pointer,
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::CTRL)),
            point(0.4, 0.4),
        );
        press(&mut app, &mut pointer, Button::Right, point(0.4, 0.4));
        mov(&mut app, &mut pointer, point(0.6, 0.2));
        let scaled = view(&app);
        let span = 10_f64.powf(-0.2);
        let expected = [0.4 * (1. - span), 0.4 * (1. - span) + span];
        close(scaled.x, expected);
        close(scaled.y[0], expected);
        release(&mut app, &mut pointer, Button::Right, point(0.6, 0.2));
        edit(&mut app, Navigation::Home);
        edit(&mut app, Navigation::PanMode(false));
        mov(&mut app, &mut pointer, point(0.65, 0.45));
        let (_, at) = app.dialog.as_ref().unwrap().bode.coordinates.unwrap();
        assert!((at[0] - 891.25094).abs() < 0.01 && at[1].is_finite());
        mov(&mut app, &mut pointer, Point::ORIGIN);
        assert!(app.dialog.as_ref().unwrap().bode.coordinates.is_none());
        crate::tests::fixture(
            "rust-bode-navigation.json",
            serde_json::json!({
                "area_left_in":{"x":zoom.x,"y":zoom.y[0]},
                "area_right_x_out":{"x":unzoom.x,"y":unzoom.y[0]},
                "live_left_x_pan":live,
                "right_pan_ctrl_zoom":{"x":scaled.x,"y":scaled.y[0]},
                "hover":at,
            })
            .to_string()
            .as_bytes(),
        );
    }

    #[test]
    fn bode_format_and_vector_export_keep_the_measured_sweep() {
        let mut app = sample_dialog();
        let before = app.dialog.as_ref().unwrap().sweep.as_ref().unwrap().clone();
        let document = app.doc.clone();
        let edit = |a: &mut App, e| {
            let _ = a.update(msg(Event::Bode(Navigation::Figure(e))));
        };
        edit(&mut app, figure::Edit::Show);
        for (k, v) in [
            ("x_scale", "linear"),
            ("x_from", "20"),
            ("x_to", "8k"),
            ("x_label", "Frequency window"),
            ("title", "Gain & <response>"),
            ("trace1", "H"),
            ("color1", "#63adf5"),
            ("width1", "2.5"),
            ("gap", "30"),
            ("y_from", "-60"),
            ("y_to", "12"),
            ("y_label", "Magnitude · dB"),
        ] {
            edit(&mut app, figure::Edit::Value(k, v.into()));
        }
        edit(&mut app, figure::Edit::Apply(true));
        let d = app.dialog.as_ref().unwrap();
        assert!(d.error.is_empty(), "{}", d.error);
        assert!(Arc::ptr_eq(d.sweep.as_ref().unwrap(), &before));
        let plot = d.bode_plot(0);
        assert_eq!(plot.coordinate(&before, 0., 1.), Some([20., -60.]));
        assert_eq!(plot.coordinate(&before, 1., 0.), Some([8000., 12.]));
        assert_ne!(
            before.points[50][0], 4010.,
            "render scale must not change samples"
        );
        assert_eq!(app.doc, document);
        let files = tempfile::tempdir().unwrap();
        let svg = files.path().join("custom.svg");
        d.export_figure(&svg, figure::Export::Svg, true).unwrap();
        let xml = std::fs::read_to_string(svg).unwrap();
        for item in [
            "Gain &amp; &lt;response&gt;",
            "Frequency window",
            "Magnitude · dB",
            "#63adf5",
            "translate(0 355.000)",
            "<path ",
        ] {
            assert!(xml.contains(item), "missing {item}");
        }
        assert!(!xml.contains("<image"));
        crate::tests::fixture("rust-bode-vector.svg", xml.as_bytes());
        {
            let pdf = files.path().join("custom.pdf");
            d.export_figure(&pdf, figure::Export::Pdf, true).unwrap();
            let bytes = std::fs::read(pdf).unwrap();
            assert!(bytes.starts_with(b"%PDF") && bytes.len() > 1800);
            assert!(!bytes.windows(14).any(|s| s == b"/Subtype/Image"));
            crate::tests::fixture("rust-bode-vector.pdf", &bytes);
        }
        // A display validation error cannot erase existing measurements or
        // overwrite a previously applied, useful chart.
        edit(&mut app, figure::Edit::Show);
        edit(&mut app, figure::Edit::Value("x_from", "10k".into()));
        edit(&mut app, figure::Edit::Apply(true));
        let d = app.dialog.as_ref().unwrap();
        assert!(!d.error.is_empty() && d.bode.figure.open());
        assert_eq!(
            d.bode_plot(0).coordinate(&before, 0., 1.),
            Some([20., -60.])
        );
        assert_eq!(before.csv(), d.sweep.as_ref().unwrap().csv());
    }

    #[test]
    fn bode_png_exports_plot_with_alpha_independent_of_app_theme() {
        let mut a = sample_dialog();
        let edit = |a: &mut App, e| {
            let _ = a.update(msg(Event::Bode(Navigation::Figure(e))));
        };
        edit(&mut a, figure::Edit::Show);
        for (key, value) in [
            ("title", "Ganancia medida"),
            ("x_label", "Frecuencia (Hz)"),
            ("color1", "#2177a2"),
        ] {
            edit(&mut a, figure::Edit::Value(key, value.into()));
        }
        edit(&mut a, figure::Edit::Apply(false));
        let files = tempfile::tempdir().unwrap();
        let mut outputs = vec![];
        let mut backgrounds = vec![];
        for theme in ["light", "dark"] {
            let _ = a.preference_event(crate::preferences::Event::Theme(theme.into()));
            backgrounds.push(a.appearance.scheme().color("bg"));
            let path = files.path().join(format!("bode-{theme}"));
            let d = a.dialog.as_ref().unwrap();
            assert!(d.error.is_empty(), "{}", d.error);
            d.export_figure(&path, figure::Export::Png, false).unwrap();
            let bytes = std::fs::read(path.with_extension("png")).unwrap();
            let decoded =
                image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
            assert_eq!(decoded.color(), image::ColorType::Rgba8);
            let pixels = decoded.to_rgba8();
            assert_eq!(pixels.dimensions(), (1640, 1360));
            for point in [(0, 0), (1639, 1359), (441, 160), (441, 875)] {
                assert_eq!(
                    pixels.get_pixel(point.0, point.1).0[3],
                    0,
                    "painted background at {point:?}"
                );
            }
            assert!(pixels.pixels().filter(|p| p.0[3] == 0).count() > 1_900_000);
            assert!(
                pixels
                    .pixels()
                    .filter(|p| p.0 == [33, 119, 162, 255])
                    .count()
                    > 100
            );
            let heading = pixels
                .enumerate_pixels()
                .filter(|(x, y, p)| (650..990).contains(x) && *y < 40 && p.0[3] > 0 && p.0[0] < 60)
                .count();
            assert!(heading > 100, "no text ink in chart heading");
            crate::tests::fixture(&format!("rust-bode-paper-{theme}.png"), &bytes);
            outputs.push(bytes);
        }
        assert_ne!(backgrounds[0], backgrounds[1]);
        assert_eq!(outputs[0], outputs[1]);
        assert!(
            a.dialog
                .as_ref()
                .unwrap()
                .export_figure(&files.path().join("bode.pdf"), figure::Export::Png, false)
                .is_err()
        );
    }

    #[test]
    fn bode_pdf_leaves_paper_transparent_with_selectable_noise_legend() {
        let mut a = sample_dialog();
        for (key, value) in [("noise", "1"), ("resistor", "R1")] {
            let _ = a.update(msg(Event::Edit(key, value.into())));
        }
        let solved = a
            .dialog
            .as_ref()
            .unwrap()
            .request(&a)
            .unwrap()
            .solve(a.sheet().clone(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(figure::count(&solved), 4);
        a.dialog.as_mut().unwrap().sweep = Some(Arc::new(solved));
        let edit = |a: &mut App, e| {
            let _ = a.update(msg(Event::Bode(Navigation::Figure(e))));
        };
        edit(&mut a, figure::Edit::Show);
        edit(
            &mut a,
            figure::Edit::Value("x_label", r"Medición (µV/√Hz) − Ω \ 1".into()),
        );
        edit(&mut a, figure::Edit::Apply(false));
        let d = a.dialog.as_ref().unwrap();
        let files = tempfile::tempdir().unwrap();
        let pdf = files.path().join("ruido.pdf");
        d.export_figure(&pdf, figure::Export::Pdf, false).unwrap();
        let bytes = std::fs::read(&pdf).unwrap();
        let raw = std::str::from_utf8(&bytes).unwrap();
        for item in [
            "0.0000 0.4196 0.4510 RG",
            "0.6000 0.2706 0.0000 RG",
            "[6.000 4.000 ] 0 d",
            "/ToUnicode",
            "<D6> <221A>",
            " Tj",
            " l\n",
            "\nxref\n",
        ] {
            assert!(raw.contains(item), "missing {item}");
        }
        assert!(!raw.contains("/Image"));
        // All painted rectangles are grid/guide strokes, not paper fills.
        for rect in raw.lines().filter(|l| l.ends_with(" re f")) {
            let dims: Vec<f32> = rect
                .split_whitespace()
                .take(4)
                .map(|s| s.parse().unwrap())
                .collect();
            assert!(dims[2] <= 1. || dims[3] <= 1., "background painted: {rect}");
        }
        crate::tests::fixture("rust-bode-noise-paper.pdf", &bytes);
        edit(&mut a, figure::Edit::Show);
        edit(&mut a, figure::Edit::Value("title", "漢字".into()));
        edit(&mut a, figure::Edit::Apply(false));
        let error = a
            .dialog
            .as_ref()
            .unwrap()
            .export_figure(&pdf, figure::Export::Pdf, false)
            .unwrap_err();
        assert!(error.contains("SVG"));
        assert_eq!(
            std::fs::read(pdf).unwrap(),
            bytes,
            "failed export damaged existing PDF"
        );
    }
}
// Keep very small nonzero gains and sub-nanovolt axis increments readable.
fn gain_ratio(value: f64) -> String {
    if value == 0. {
        return "0".into();
    }
    if !(1e-3..1e5).contains(&value) {
        return format!("{value:.3e}");
    }
    let decimals = (3 - value.log10().floor() as i32).max(0) as usize;
    format!("{value:.decimals$}")
}
fn format_tick(value: f64) -> String {
    if value.abs() > 0. && !(1e-4..1e6).contains(&value.abs()) {
        return format!("{value:.3e}");
    }
    let text = format!("{value:.8}");
    let clean = text.trim_end_matches('0').trim_end_matches('.');
    if clean == "-0" {
        "0".into()
    } else {
        clean.into()
    }
}
// Anchor ticks in data coordinates so panning never re-labels a grid line.
fn linear_ticks(lo: f64, hi: f64, pixels: f32, spacing: f32) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return vec![];
    }
    let target = (hi - lo) / f64::from((pixels / spacing).clamp(2., 20.));
    let base = 10f64.powf(target.log10().floor());
    let step = base
        * [1., 2., 5., 10.]
            .into_iter()
            .find(|n| base * n >= target)
            .unwrap_or(10.);
    let first = (lo / step).ceil();
    (0..=21)
        .map(|n| (first + f64::from(n)) * step)
        .take_while(|v| *v <= hi)
        .collect()
}
fn frequency_ticks(lo: f64, hi: f64, log: bool, w: f32) -> Vec<(f32, f64, bool)> {
    if hi <= lo || lo <= 0. || !hi.is_finite() {
        return vec![];
    }
    let decades = (hi / lo).log10();
    let at = |v: f64| {
        if log {
            ((v / lo).log10() / decades) as f32
        } else {
            ((v - lo) / (hi - lo)) as f32
        }
    };
    if !log || decades < 1. {
        return linear_ticks(lo, hi, w, 95.)
            .into_iter()
            .map(|v| (at(v), v, true))
            .collect();
    }
    let pixels = w as f64 / decades;
    let skip = (75. / pixels.max(1.)).ceil() as i32;
    let mut ticks = vec![];
    for exp in lo.log10().floor() as i32..=hi.log10().ceil() as i32 {
        let base = 10f64.powi(exp);
        for n in 1..=9 {
            let v = base * f64::from(n);
            if (lo..=hi).contains(&v) && (n == 1 || pixels > 48.) {
                ticks.push((
                    at(v),
                    v,
                    n == 1 && exp.rem_euclid(skip.max(1)) == 0
                        || pixels > 270. && matches!(n, 2 | 5),
                ));
            }
        }
    }
    ticks
}
#[test]
fn ticks_follow_decades_after_pan_and_zoom() {
    let ticks = frequency_ticks(2., 20000., true, 800.);
    let major: Vec<_> = ticks.iter().filter(|t| t.2).map(|t| t.1).collect();
    assert_eq!(major, vec![10., 100., 1000., 10000.]);
    for log in [true, false] {
        let ticks = frequency_ticks(920., 1100., log, 650.);
        assert!(ticks.len() >= 3);
        assert!(ticks.windows(2).all(|v| v[0].0 < v[1].0));
        assert!(ticks.iter().all(|v| (0.0..=1.0).contains(&v.0)));
    }
}
