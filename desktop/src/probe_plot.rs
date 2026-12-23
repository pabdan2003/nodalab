// SPDX-License-Identifier: MIT
//! Time-domain comparison of schematic probes. Samples come from the same
//! solver report and the same branch-current calculation as the canvas.
use super::*;
use iced::{
    Alignment::Center,
    Length, Point, Rectangle, Renderer, Size, mouse,
    widget::{canvas, checkbox, column, container, horizontal_space, row, scrollable, text},
};
use probes::{Contacts, Marker, Quantity, Target};
use std::cell::RefCell;
use ui::{action, choice};

#[derive(Clone, Debug)]
pub enum Action {
    Toggle,
    Run,
    Expand,
    Hold,
    Hide(Target, Quantity),
    All(bool),
    Cursor(usize),
    Zoom(i8),
    Export,
}
fn msg(a: Action) -> Msg {
    Msg::ProbePlot(a)
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub expanded: bool,
    hidden: Vec<(Target, Quantity)>,
    held: Option<(Arc<Report>, usize)>,
    window: Option<(usize, usize)>,
    cache: RefCell<Cache>,
}
#[derive(Default)]
struct Cache {
    contacts: Vec<(Target, Contacts)>,
    capture: Option<Arc<Capture>>,
}
struct Capture {
    report: Arc<Report>,
    traces: Vec<Trace>,
}
struct Trace {
    marker: Marker,
    values: Vec<Option<f64>>,
    logic: bool,
}
impl Trace {
    fn unit(&self) -> &'static str {
        if self.logic {
            "bit"
        } else if self.marker.quantity == Quantity::Voltage {
            "V"
        } else {
            "A"
        }
    }
    fn axis(&self) -> usize {
        usize::from(self.marker.quantity == Quantity::Current)
    }
}
pub(super) fn title(s: &Value, m: Marker, en: bool) -> String {
    let id = m.quantity.symbol();
    match m.target.owner {
        Selection::Part(i) => format!(
            "{id} · {}({})",
            name(&parts(s)[i]),
            m.target.at as usize + 1
        ),
        Selection::Wire(i) => format!(
            "{id} · {} {} · {:.1}%",
            if en { "Wire" } else { "Cable" },
            i + 1,
            m.target.at * 100.
        ),
    }
}
impl State {
    pub fn clear_capture(&mut self) {
        self.held = None;
        self.window = None;
        *self.cache.get_mut() = Cache::default();
    }
    pub fn held_row(&self) -> Option<&[Reading]> {
        let (capture, i) = self.held.as_ref()?;
        capture.rows.get(*i).map(AsRef::as_ref)
    }
    fn visible(&self, m: Marker) -> bool {
        !self.hidden.contains(&(m.target, m.quantity))
    }
    fn capture(&self, app: &App) -> Option<Arc<Capture>> {
        let report = self.held.as_ref().map(|p| &p.0).or(app.report.as_ref())?;
        if !matches!(report.mode, Analysis::Transient(_)) || report.rows.len() < 2 {
            return None;
        }
        let s = app.sheet();
        let markers = probes::markers(s).collect::<Vec<_>>();
        let mut cache = self.cache.borrow_mut();
        if let Some(c) = &cache.capture
            && Arc::ptr_eq(&c.report, report)
            && c.traces
                .iter()
                .map(|t| t.marker)
                .eq(markers.iter().copied())
        {
            return Some(c.clone());
        }
        let mut traces = vec![];
        for (i, m) in markers.into_iter().enumerate() {
            if cache
                .contacts
                .get(i)
                .is_none_or(|(target, _)| *target != m.target)
            {
                cache.contacts.truncate(i);
                cache
                    .contacts
                    .push((m.target, Contacts::trace(s, m.target)));
            }
            let contacts = &cache.contacts[i].1;
            let values = report
                .rows
                .iter()
                .map(|row| contacts.read_row(s, row, m).filter(|v| v.is_finite()))
                .collect();
            traces.push(Trace {
                marker: m,
                values,
                logic: contacts.logic(app, m),
            });
        }
        let data = Arc::new(Capture {
            report: report.clone(),
            traces,
        });
        cache.capture = Some(data.clone());
        Some(data)
    }
    fn range(&self, last: usize) -> (usize, usize) {
        self.window
            .filter(|&(a, b)| a < b && b <= last)
            .unwrap_or((0, last))
    }
    fn sample(&self, app: &App) -> usize {
        self.held.as_ref().map_or(app.sample, |p| p.1)
    }
    fn csv(&self, app: &App, c: &Capture) -> Option<String> {
        use std::fmt::Write;
        let traces = c
            .traces
            .iter()
            .filter(|t| self.visible(t.marker))
            .collect::<Vec<_>>();
        if traces.is_empty() {
            return None;
        }
        let mut out = "time_s".to_string();
        for t in &traces {
            let label = title(app.sheet(), t.marker, true).replace('"', "\"\"");
            write!(out, ",\"{label} [{}]\"", t.unit()).unwrap();
        }
        out.push('\n');
        for i in 0..c.report.rows.len() {
            write!(out, "{}", c.report.time_at(i)).unwrap();
            for t in &traces {
                out.push(',');
                if let Some(v) = t.values[i] {
                    write!(out, "{v}").unwrap();
                }
            }
            out.push('\n');
        }
        Some(out)
    }
}
impl App {
    pub fn plot_event(&mut self, a: Action) -> Task<Msg> {
        use Action::*;
        match a {
            Toggle => {
                if self.probe_plot.open {
                    self.probe_plot.open = false;
                    self.probe_plot.clear_capture();
                    return Task::none();
                }
                self.probe_plot.open = true;
                self.tool = Tool::Select;
                self.anchor = None;
                if !self.busy
                    && probes::markers(self.sheet()).next().is_some()
                    && self.probe_plot.capture(self).is_none()
                {
                    return self.plot_event(Run);
                }
            }
            Run => {
                if probes::markers(self.sheet()).next().is_none() {
                    return Task::none();
                }
                let Some(t) = parse_si(&self.time).filter(|t| *t > 0.) else {
                    self.fail(self.tr("Invalid duration", "Duración inválida"));
                    return Task::none();
                };
                return self.update(Msg::Run(Analysis::Transient(t)));
            }
            Expand => self.probe_plot.expanded ^= true,
            Hide(t, q) => {
                let h = &mut self.probe_plot.hidden;
                if let Some(i) = h.iter().position(|k| *k == (t, q)) {
                    h.remove(i);
                } else {
                    h.push((t, q));
                }
            }
            All(show) => {
                self.probe_plot.hidden = if show {
                    vec![]
                } else {
                    probes::markers(self.sheet())
                        .map(|m| (m.target, m.quantity))
                        .collect()
                }
            }
            Hold | Cursor(_) | Zoom(_) => {
                if matches!(a, Hold) && self.probe_plot.held.take().is_some() {
                    self.probe_plot.window = None;
                    return Task::none();
                }
                let Some(c) = self.probe_plot.capture(self) else {
                    return Task::none();
                };
                let last = c.report.rows.len() - 1;
                let i = self.probe_plot.sample(self).min(last);
                if self.live.is_some() && self.probe_plot.held.is_none() {
                    self.probe_plot.held = Some((c.report.clone(), i));
                }
                match a {
                    Cursor(j) => {
                        if let Some(h) = &mut self.probe_plot.held {
                            h.1 = j.min(last);
                        } else {
                            self.sample = j.min(last);
                        }
                    }
                    Zoom(dir) => {
                        let (a, b) = self.probe_plot.range(last);
                        let width = match dir {
                            1 => ((b - a) / 2).max(2).min(last),
                            -1 => ((b - a) * 2).min(last),
                            _ => last,
                        };
                        let start = i.saturating_sub(width / 2).min(last - width);
                        self.probe_plot.window = Some((start, start + width));
                    }
                    _ => (),
                }
            }
            Export => {
                if let Some(c) = self.probe_plot.capture(self)
                    && let Some(csv) = self.probe_plot.csv(self, &c)
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .set_file_name("probes.csv")
                        .save_file()
                {
                    match atomic_write(&path, csv.as_bytes()) {
                        Ok(()) => self.notice(self.tr("Probes exported", "Sondas exportadas")),
                        Err(e) => self.fail(e),
                    }
                }
            }
        }
        Task::none()
    }

    pub fn probe_plot_view(&self) -> Element<'_, Msg> {
        use Action::*;
        let tr = |a, b| self.tr(a, b);
        let state = &self.probe_plot;
        let data = state.capture(self);
        let sample = state.sample(self);
        let mut controls = row![
            text(tr("Probes", "Sondas")).font(ui::bold()).size(14),
            text(tr("Duration (s)", "Duración (s)")).size(12),
            number_input::input(
                "20m",
                &self.time,
                number_input::Step::precision().bounded(f64::MIN_POSITIVE, f64::MAX),
                Msg::Time
            )
            .style(ui::field_style)
            .size(13)
            .width(88),
            action(tr("Run transient", "Transitorio"), msg(Run))
        ]
        .align_y(Center)
        .spacing(6);
        if let Some(c) = &data {
            if self.live.is_some() {
                controls = controls.push(choice(
                    if state.held.is_some() {
                        tr("Resume", "Reanudar")
                    } else {
                        tr("Freeze", "Congelar")
                    },
                    msg(Hold),
                    state.held.is_some(),
                ));
            }
            controls = controls
                .push(action("−", msg(Zoom(-1))))
                .push(action("+", msg(Zoom(1))))
                .push(action(tr("Fit", "Ajustar"), msg(Zoom(0))))
                .push(action("CSV", msg(Export)))
                .push(text(format!("t = {}", si(c.report.time_at(sample), "s"))).size(13));
        }
        controls = controls
            .push(horizontal_space())
            .push(action(
                if state.expanded {
                    tr("Dock", "Acoplar")
                } else {
                    tr("Expand", "Ampliar")
                },
                msg(Expand),
            ))
            .push(action("×", msg(Toggle)));
        let legend_button = |label, show| {
            action(label, msg(All(show))).style(|theme, status| {
                let mut s = ui::themed_control(theme, status, false);
                if s.background.is_none() {
                    s.text_color = rgb(0xe7eef7);
                }
                s
            })
        };
        let mut legend = column![
            row![
                legend_button(tr("All", "Todas"), true),
                legend_button(tr("None", "Ninguna"), false)
            ]
            .spacing(6)
        ]
        .spacing(7);
        let mut n = 0;
        for (i, m) in probes::markers(self.sheet()).enumerate() {
            n += 1;
            let trace = data.as_ref().and_then(|c| c.traces.get(i));
            let value = trace
                .map(|t| {
                    t.values[sample]
                        .map(|v| si(v, t.unit()))
                        .unwrap_or_else(|| tr("N/A", "N/D").into())
                })
                .unwrap_or_else(|| "—".into());
            let color = trace_color(i, m.quantity);
            legend = legend.push(
                row![
                    text("●").size(12).color(color),
                    checkbox(title(self.sheet(), m, self.english), state.visible(m))
                        .size(15)
                        .text_size(12)
                        .style(|theme, status| {
                            let mut s = ui::check_style(theme, status);
                            s.text_color = Some(rgb(0xe7eef7));
                            s
                        })
                        .on_toggle(move |_| msg(Hide(m.target, m.quantity))),
                    horizontal_space(),
                    text(value).size(12).color(color)
                ]
                .align_y(Center)
                .spacing(4),
            );
        }
        let content: Element<'_, Msg> = if n == 0 {
            text(tr(
                "Place a V or I probe on a pin or wire, then run a transient analysis.",
                "Coloca una sonda V o I en un pin o cable y pulsa Transitorio.",
            ))
            .size(14)
            .into()
        } else if let Some(c) = data {
            let visible = c
                .traces
                .iter()
                .enumerate()
                .filter_map(|(i, t)| state.visible(t.marker).then_some(i))
                .collect::<Vec<_>>();
            if visible.is_empty() {
                text(tr("Select a probe", "Selecciona una sonda")).into()
            } else if visible
                .iter()
                .all(|&i| c.traces[i].values.iter().all(Option::is_none))
            {
                text(tr(
                    "No measurements available for this selection.",
                    "No hay mediciones disponibles para esta selección.",
                ))
                .into()
            } else {
                let range = state.range(c.report.rows.len() - 1);
                canvas(Plot {
                    data: c,
                    visible,
                    sample,
                    range,
                })
                .width(Fill)
                .height(Fill)
                .into()
            }
        } else {
            text(if self.error {
                self.notice.as_str()
            } else if self.busy {
                tr("Calculating…", "Calculando…")
            } else {
                tr(
                    "Run a transient analysis to see time traces.",
                    "Pulsa Transitorio para graficar las sondas en el tiempo.",
                )
            })
            .size(14)
            .into()
        };
        let body = row![
            container(scrollable(legend.padding([4, 10])))
                .style(|_| container::Style::default()
                    .background(rgb(0x101824))
                    .color(rgb(0xe7eef7)))
                .width(272)
                .height(Fill),
            container(content).center(Fill)
        ]
        .spacing(8)
        .height(Fill);
        container(column![controls, body].spacing(6))
            .width(Fill)
            .height(if state.expanded {
                Fill
            } else {
                Length::FillPortion(1)
            })
            .padding(8)
            .style(|theme| {
                container::Style::default().background(ui::theme_surface(theme, "comp_body"))
            })
            .into()
    }
}
pub fn trace_color(i: usize, q: Quantity) -> Color {
    let palette = match q {
        Quantity::Voltage => [0x38d6ff, 0x7ce7a4, 0xb9a0ff, 0x68aaff, 0xc3ed61],
        Quantity::Current => [0xffb659, 0xff8290, 0xffdb66, 0xf58dd6, 0xff9966],
    };
    rgb(palette[i % palette.len()])
}

struct Plot {
    data: Arc<Capture>,
    visible: Vec<usize>,
    sample: usize,
    range: (usize, usize),
}

const PAD: f32 = 84.;
impl Plot {
    fn index(&self, x: f32, width: f32) -> usize {
        let (a, b) = self.range;
        a + (((x - PAD) / (width - 2. * PAD).max(1.)).clamp(0., 1.) * (b - a) as f32).round()
            as usize
    }
    fn limits(&self, axis: usize) -> Option<(f64, f64)> {
        let (a, b) = self.range;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &i in &self.visible {
            let t = &self.data.traces[i];
            if t.axis() != axis {
                continue;
            }
            for &v in t.values[a..=b].iter().flatten() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        if lo > hi {
            return None;
        }
        if lo < 0. && hi > 0. {
            let peak = hi.max(-lo);
            let quantum = 0.5 * 10f64.powf(peak.log10().floor());
            let bound = (peak * if axis == 0 { 1.08 } else { 1.25 } / quantum).ceil() * quantum;
            if bound.is_finite() && bound > 0. {
                return Some((-bound, bound));
            }
        }
        let span = hi - lo;
        let margin = if span < hi.abs().max(1e-12) * 1e-9 {
            hi.abs().max(1e-6) * 0.1
        } else {
            span * if axis == 0 { 0.08 } else { 0.18 }
        };
        Some((lo - margin, hi + margin))
    }
}
impl canvas::Program<Msg> for Plot {
    type State = bool;
    fn update(
        &self,
        dragging: &mut bool,
        event: canvas::Event,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::Event::*;
        if let canvas::Event::Mouse(e) = event {
            match e {
                ButtonReleased(mouse::Button::Left) | CursorLeft => *dragging = false,
                ButtonPressed(mouse::Button::Left) if cursor.is_over(b) => *dragging = true,
                CursorMoved { .. } if *dragging => (),
                _ => return (Ignored, None),
            }
            if *dragging && let Some(p) = cursor.position_in(b) {
                return (
                    Captured,
                    Some(msg(Action::Cursor(self.index(p.x, b.width)))),
                );
            }
        }
        (Ignored, None)
    }
    fn mouse_interaction(&self, _: &bool, b: Rectangle, c: mouse::Cursor) -> mouse::Interaction {
        if c.is_over(b) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &bool,
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use iced::alignment::{Horizontal, Vertical};
        let mut f = canvas::Frame::new(r, b.size());
        f.translate(iced::Vector::new(b.x.round() - b.x, b.y.round() - b.y));

        f.fill_rectangle(Point::ORIGIN, b.size(), rgb(0x101824));
        if b.width < 2. * PAD + 36. || b.height < 85. {
            return vec![f.into_geometry()];
        }
        let (start, end) = self.range;
        // Keep translated bounds exactly representable for Tiny-Skia clipping.
        let pixel = |z: f32| (z * 16.).round() / 16.;
        let w = b.width.floor() - 2. * PAD;
        let h = b.height.floor() - 53.;
        let top = 22.;
        let x = |i: usize| pixel(PAD + w * (i - start) as f32 / (end - start) as f32);
        let label = |f: &mut canvas::Frame, s: String, px, py, color, align| {
            f.fill_text(canvas::Text {
                content: s,
                position: Point::new(px, py),
                color,
                size: 11.into(),
                horizontal_alignment: align,
                vertical_alignment: Vertical::Center,
                ..Default::default()
            })
        };
        let grid = rgb(0x293849);
        let scales = [self.limits(0), self.limits(1)];
        let ny = if h > 120. { 4 } else { 2 };
        for j in 0..=ny {
            let py = top + h * j as f32 / ny as f32;
            f.fill_rectangle(Point::new(PAD, py), Size::new(w, 1.), grid);
            for (axis, range) in scales.iter().enumerate() {
                let Some((lo, hi)) = range else { continue };
                let v = hi - (hi - lo) * j as f64 / ny as f64;
                let (px, unit, color, align) = if axis == 0 {
                    (
                        PAD - 9.,
                        if self
                            .visible
                            .iter()
                            .map(|&i| &self.data.traces[i])
                            .filter(|t| t.axis() == 0)
                            .all(|t| t.logic)
                        {
                            "bit"
                        } else {
                            "V"
                        },
                        rgb(0x8cdfff),
                        Horizontal::Right,
                    )
                } else {
                    (PAD + w + 9., "A", rgb(0xffbf79), Horizontal::Left)
                };
                label(&mut f, si(v, unit), px, py, color, align);
            }
        }
        let nx: usize = if w >= 840. {
            8
        } else if w >= 420. {
            4
        } else if w >= 200. {
            2
        } else {
            1
        };
        let nx = nx.min(end - start);
        for j in 0..=nx {
            let i = start + j * (end - start) / nx;
            f.fill_rectangle(Point::new(x(i), top), Size::new(1., h), grid);
            label(
                &mut f,
                si(self.data.report.time_at(i), "s"),
                x(i),
                top + h + 17.,
                rgb(0xbdccdb),
                Horizontal::Center,
            );
        }
        for &i in &self.visible {
            let t = &self.data.traces[i];
            let Some((lo, hi)) = scales[t.axis()] else {
                continue;
            };
            let y = |v: f64| pixel(top + h * ((hi - v) / (hi - lo)) as f32);
            let color = trace_color(i, t.marker.quantity);
            let path = canvas::Path::new(|p| {
                let mut prev = None;
                for k in start..=end {
                    if let Some(v) = t.values[k] {
                        let point = Point::new(x(k), y(v));
                        if let Some(last) = prev {
                            if t.logic {
                                p.line_to(Point::new(x(k), last));
                            }
                            p.line_to(point);
                        } else {
                            p.move_to(point);
                        }
                        prev = Some(point.y);
                    } else {
                        prev = None;
                    }
                }
            });
            // Axis-aligned paths have zero-height bounds on the CPU backend.
            let visible = &t.values[start..=end];
            if let Some(v) = visible[0]
                && visible.iter().all(|u| u.is_some_and(|u| y(u) == y(v)))
            {
                f.fill_rectangle(Point::new(PAD, y(v) - 1.), Size::new(w, 2.), color);
            } else {
                f.stroke(
                    &path,
                    canvas::Stroke::default().with_color(color).with_width(1.8),
                );
            }
            if (start..=end).contains(&self.sample)
                && let Some(v) = t.values[self.sample]
            {
                f.fill(
                    &canvas::Path::circle(Point::new(x(self.sample), y(v)), 4.),
                    color,
                );
            }
        }
        if (start..=end).contains(&self.sample) {
            f.fill_rectangle(
                Point::new(x(self.sample), top),
                Size::new(1., h),
                rgb(0xe7eef7),
            );
        }
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
pub(crate) fn example() -> App {
    let mut a = App::new();
    a.load(
        parse(include_bytes!("../../examples/probe-rc.csin")).unwrap(),
        "probe-rc.csin".into(),
    );
    a.english = false;
    let capture = sim::run(a.sheet(), Analysis::Transient(0.020)).unwrap();
    a.accept(Ok(Arc::new(capture)));
    let _ = a.update(msg(Action::Toggle));
    let _ = a.update(msg(Action::Cursor(20)));
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_plot_opens_on_demand_and_ignores_dc_and_sweeps() {
        let mut a = example();
        let _ = a.update(msg(Action::Toggle));
        a.reset_results();
        a.time = "5m".into();
        let _task = a.update(msg(Action::Toggle));
        assert!(a.busy && a.probe_plot.open);
        assert_eq!(a.requested, Some(Analysis::Transient(0.005)));
        a.accept(Ok(Arc::new(sim::run(a.sheet(), Analysis::Dc).unwrap())));
        assert!(a.probe_plot.capture(&a).is_none());
        a.accept(Ok(Arc::new(
            sim::run(a.sheet(), Analysis::Sweep(10., 100.)).unwrap(),
        )));
        assert!(a.probe_plot.capture(&a).is_none());
        let _ = a.plot_event(Action::All(false));
        assert!(probes::markers(a.sheet()).all(|m| !a.probe_plot.visible(m)));
    }

    #[test]
    fn probe_plot_live_hold_uses_absolute_sample_times() {
        let mut app = example();
        let task = app.start_live(Analysis::Transient(0.02));
        assert!(app.live.is_some());
        let _ = app.plot_event(Action::Cursor(10));
        let old = app.probe_plot.capture(&app).unwrap();
        let mut next = (*old.report).clone();
        next.start = 0.02;
        app.accept(Ok(Arc::new(next)));
        assert!(Arc::ptr_eq(&old, &app.probe_plot.capture(&app).unwrap()));
        assert_eq!(app.probe_plot.sample(&app), 10);
        assert!(app.probe_plot.held_row().is_some());
        let _ = app.plot_event(Action::Hold);
        let now = app.probe_plot.capture(&app).unwrap();
        assert_eq!(now.report.time_at(0), 0.02);
        assert!(
            app.probe_plot
                .csv(&app, &now)
                .unwrap()
                .lines()
                .nth(1)
                .unwrap()
                .starts_with("0.02,")
        );
        drop(task);
    }

    #[test]
    fn probe_plot_tracks_rc_pin_voltages_and_wire_current() {
        let mut app = example();
        assert!(app.probe_plot.open);
        let c = app.probe_plot.capture(&app).unwrap();
        assert_eq!(c.traces.len(), 3);
        assert_eq!(app.sample, 20);
        let [input, output, current] = [0, 1, 2].map(|i| &c.traces[i]);
        for (j, row) in c.report.rows.iter().enumerate() {
            let v = input.values[j].unwrap() - output.values[j].unwrap();
            let amps = current.values[j].unwrap();
            assert!((v / 1000. - amps).abs() < 1e-10);
            assert_eq!(row[1].current, Some(amps));
        }
        assert!(current.values.iter().flatten().any(|&x| x < 0.));
        assert!(current.values.iter().flatten().any(|&x| x > 0.));
        let m = output.marker;
        let _ = app.update(msg(Action::Hide(m.target, m.quantity)));
        let csv = app.probe_plot.csv(&app, &c).unwrap();
        assert!(!csv.contains("C1"));
        assert!(csv.contains("Wire 2") && csv.contains("[A]"));
        assert_eq!(csv.lines().count(), c.report.rows.len() + 1);
        let _ = app.update(msg(Action::Zoom(1)));
        let last = c.report.rows.len() - 1;
        let range = app.probe_plot.range(last);
        let plot = Plot {
            data: c.clone(),
            visible: vec![0, 2],
            range,
            sample: 20,
        };
        assert_eq!(plot.index(PAD, 700.), range.0);
        assert_eq!(plot.index(700. - PAD, 700.), range.1);
        assert!(range.1 < last && plot.limits(0) != plot.limits(1));
        app.reset_results();
        assert!(app.probe_plot.capture(&app).is_none());
    }
}
