use super::*;
use iced::widget::{checkbox, column, pick_list};

pub(super) fn latest_time(report: &Report) -> Option<f64> {
    if matches!(report.mode, Analysis::Transient(_)) && report.rows.len() >= 2 {
        Some(report.time_at(report.rows.len() - 1))
    } else {
        None
    }
}

pub(super) fn affects_trigger(key: &str, d: &Value) -> bool {
    key.starts_with("osc_trig")
        || key == "osc_time_div"
        || if d["osc_trig_source"] == "B" {
            [
                "osc_enabled_b",
                "osc_coupling_b",
                "osc_invert_b",
                "osc_v_div_b",
            ]
            .contains(&key)
        } else {
            [
                "osc_enabled_a",
                "osc_coupling_a",
                "osc_invert_a",
                "osc_v_div_a",
            ]
            .contains(&key)
        }
}

fn cursor_measurement(
    positions: [f64; 2],
    time_div: f64,
    trace: &crate::acquisition::Trace,
) -> (f64, Option<f64>, Option<f64>) {
    let [left, right] = positions;
    let dt = (right - left).abs() * 10. * time_div;
    let inverse = (dt > 1e-15).then(|| 1. / dt);
    let dv = trace.at(right).zip(trace.at(left)).map(|(b, a)| b - a);
    (dt, inverse, dv)
}

fn presets(unit: &str) -> Vec<f64> {
    let mut values = vec![];
    let range = if unit == "s" { -6..0 } else { -3..2 };
    for n in range {
        for k in [1., 2., 5.] {
            values.push(k * 10f64.powi(n));
        }
    }
    values.push(if unit == "s" { 1. } else { 100. });
    values
}

#[test]
fn scope_scales_for_qt() {
    let scales = [presets("s"), presets("V")];
    for values in &scales {
        assert!(values.windows(2).all(|v| v[0] < v[1]));
    }
    crate::tests::fixture("scope-scales.json", json!(scales).to_string().as_bytes());
}

fn inactive<'a>(value: impl ToString) -> Element<'a, Msg> {
    container(text(value.to_string()).size(12).color(MUTED))
        .padding([4, 7])
        .into()
}

fn scale_control<'a>(
    id: window::Id,
    key: &'static str,
    value: f64,
    unit: &'static str,
) -> Element<'a, Msg> {
    let mut values = presets(unit);
    if values.iter().all(|v| (v - value).abs() > value * 1e-9) {
        values.push(value);
    }
    values.sort_by(f64::total_cmp);
    let labels = values.iter().map(|&v| si(v, unit)).collect::<Vec<_>>();
    pick_list(labels, Some(si(value, unit)), move |label| {
        let chosen = values
            .iter()
            .find(|&&v| si(v, unit) == label)
            .copied()
            .unwrap_or(value);
        Msg::Panel(id, Event::Scale(key, chosen))
    })
    .width(Fill)
    .text_size(12)
    .style(ui::selector)
    .padding([4, 7])
    .into()
}

fn field<'a>(label: &'static str, w: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    row![text(label).size(12).width(85), w.into()]
        .align_y(Center)
        .into()
}

fn toggle<'a>(
    label: &'static str,
    on: bool,
    enabled: bool,
    id: window::Id,
    key: &'static str,
) -> Element<'a, Msg> {
    checkbox(label, on)
        .style(ui::check_style)
        .size(14)
        .spacing(5)
        .text_size(12)
        .on_toggle_maybe(enabled.then_some(move |v| Msg::Panel(id, Event::Set(key, json!(v)))))
        .into()
}

impl Panel {
    // Match the original scope's one-shot Auto scale action. Base both
    // axes on enabled channels with measured data, never the generator.
    pub(super) fn fit_capture(&mut self, d: &Value, capture: &Capture) {
        let source = usize::from(d["osc_trig_source"] == "B");
        for (i, volts, pos, coupling) in [
            (0, "osc_v_div_a", "osc_pos_a", "osc_coupling_a"),
            (1, "osc_v_div_b", "osc_pos_b", "osc_coupling_b"),
        ] {
            let trace = &capture.channels[i];
            if trace.points.len() < 2 {
                continue;
            }
            let Some((lo, hi)) = trace.range() else {
                continue;
            };
            let center = (lo + hi) * 0.5;
            let offset = if d[coupling] == "AC" {
                0.
            } else {
                center.abs() / 3.5
            };
            let required = ((hi - lo) / 6.4).max(offset);
            let scale = presets("V")
                .into_iter()
                .find(|v| *v >= required)
                .unwrap_or(100.);
            self.auto_scale = false;
            self.inputs.insert(volts, scale.to_string());
            self.inputs
                .insert(pos, format!("{:.2}", (-center / scale).clamp(-4., 4.)));
        }
        if let Some(hz) = [source, 1 - source]
            .into_iter()
            .find_map(|i| capture.channels[i].frequency(capture.time_div))
        {
            let target = 0.2 / hz;
            if let Some(time) = presets("s")
                .into_iter()
                .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
            {
                self.inputs.insert("osc_time_div", time.to_string());
            }
        }
    }

    pub(super) fn scope_view<'a>(&'a self, a: &'a App, d: &Value) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let id = self.id;
        let report = self.display_report(a);
        let capture = self.capture(a, d);
        let time = capture.time_div;
        let hw = self.device.as_deref();
        let hold = hw.map_or(self.scope_paused, |dev| dev.screen.paused);
        let status = if let Some(dev) = hw {
            if hold {
                t("Paused", "En pausa")
            } else if dev.screen.empty() {
                t("Waiting", "En espera")
            } else if capture.triggered && d["osc_trig_mode"] == "single" {
                t("Captured", "Capturado")
            } else if capture.triggered {
                t("Triggered", "Disparo detectado")
            } else if d["osc_trig_mode"] == "normal" || d["osc_trig_mode"] == "single" {
                t("Waiting", "En espera")
            } else if time >= 0.1 {
                "Roll"
            } else {
                "Auto"
            }
        } else if hold {
            t("Paused", "En pausa")
        } else if self.cleared {
            t("Cleared", "Borrado")
        } else if self.latched.is_some() && d["osc_trig_mode"] == "single" {
            t("Captured", "Capturado")
        } else if a.busy {
            t("Acquiring…", "Calculando…")
        } else if report.is_none() {
            t("Stopped", "Detenido")
        } else if capture.incomplete {
            t("Acquire again", "Volver a simular")
        } else if capture.triggered {
            t("Triggered", "Disparo detectado")
        } else if matches!(string(d, "osc_trig_mode"), "single" | "normal") {
            t("Waiting", "En espera")
        } else if time >= 0.1 {
            "Roll"
        } else {
            "Auto"
        };
        let mut right = Column::new().spacing(6).width(Fill);
        let mut measures = Column::new().spacing(4);
        let tab = |label, msg, on| choice(label, msg, on).padding([3, 7]);
        let set = move |k, v| Msg::Panel(id, Event::Set(k, v));
        let scale_button = tab(
            t("Auto scale", "Autoescala"),
            Msg::Panel(id, Event::AutoScale),
            false,
        );
        right = right.push(group(
            t("Time base", "Base de tiempo"),
            column![
                field(
                    t("Time/div", "Tiempo/div"),
                    scale_control(id, "osc_time_div", time, "s")
                ),
                scale_button.width(Fill)
            ]
            .spacing(4),
        ));
        let mut scales = [1.; 2];
        for (i, ch, enabled, scale, invert, pos, coupling, color) in [
            (
                0,
                "A",
                "osc_enabled_a",
                "osc_v_div_a",
                "osc_invert_a",
                "osc_pos_a",
                "osc_coupling_a",
                YELLOW,
            ),
            (
                1,
                "B",
                "osc_enabled_b",
                "osc_v_div_b",
                "osc_invert_b",
                "osc_pos_b",
                "osc_coupling_b",
                CYAN,
            ),
        ] {
            let trace = &capture.channels[i];
            let on = d[enabled] != false;
            let v_div = if trace.scale > 0. {
                trace.scale
            } else {
                num(d, scale, 1.)
            };
            scales[i] = v_div;
            let ac = d[coupling] == "AC";
            let title = if i == 0 {
                t("Channel A (yellow)", "Canal A (amarillo)")
            } else {
                t("Channel B (cyan)", "Canal B (cian)")
            };
            right = right.push(group(
                title,
                column![
                    field(
                        "V/div",
                        if on {
                            scale_control(id, scale, v_div, "V")
                        } else {
                            inactive(si(v_div, "V"))
                        }
                    ),
                    if on {
                        self.input(pos, t("Position", "Posición"), num(d, pos, 0.))
                    } else {
                        field(t("Position", "Posición"), inactive(num(d, pos, 0.)))
                    },
                    row![
                        toggle(t("On", "Activo"), on, true, id, enabled),
                        toggle(t("Invert", "Invertir"), d[invert] == true, on, id, invert),
                        horizontal_space(),
                        if !on {
                            inactive(if ac { "AC" } else { "DC" })
                        } else {
                            Element::from(
                                pick_list(
                                    ["DC", "AC"],
                                    Some(if ac { "AC" } else { "DC" }),
                                    move |v| set(coupling, json!(v)),
                                )
                                .text_size(12)
                                .style(ui::selector)
                                .padding([4, 7]),
                            )
                        }
                    ]
                    .spacing(7)
                    .align_y(Center)
                ]
                .spacing(4),
            ));
            let info = if !on {
                format!("{ch}   OFF")
            } else if let Some((lo, hi)) = trace.range() {
                let hz = trace.frequency(time);
                let (mean, rms) = trace.statistics().unwrap_or_default();
                let number = |v: f64, u: &str| si(v, u).replace(' ', "");
                format!(
                    "{ch}   f={}   T={}   Vpp={}   max={}   min={}   {}={}   RMS={}",
                    hz.map_or_else(|| "—".into(), |f| number(f, "Hz")),
                    hz.map_or_else(|| "—".into(), |f| number(1. / f, "s")),
                    number(hi - lo, "V"),
                    number(hi, "V"),
                    number(lo, "V"),
                    t("avg", "med"),
                    number(mean, "V"),
                    number(rms, "V")
                )
            } else {
                format!("{ch}   {}", t("NO DATA", "SIN DATOS"))
            };
            measures = measures.push(text(info).size(11).font(iced::Font::MONOSPACE).color(color));
        }
        let mode = match string(d, "osc_trig_mode") {
            "single" => t("Single", "Único"),
            "normal" => "Normal",
            _ => "Auto",
        };
        let falling = t("Falling", "Bajada");
        let rising = t("Rising", "Subida");
        let single = t("Single", "Único");
        let source = if d["osc_trig_source"] == "B" {
            "B"
        } else {
            "A"
        };
        let arm = action(t("Arm", "Armar"), Msg::Panel(id, Event::Arm))
            .padding([3, 7])
            .width(Fill)
            .on_press_maybe((mode == single).then_some(Msg::Panel(id, Event::Arm)));
        right = right.push(group(
            t("Trigger", "Disparo"),
            column![
                field(
                    t("Mode", "Modo"),
                    pick_list(["Auto", "Normal", single], Some(mode), move |v| set(
                        "osc_trig_mode",
                        json!(if v == single {
                            "single"
                        } else if v == "Normal" {
                            "normal"
                        } else {
                            "auto"
                        })
                    ))
                    .text_size(12)
                    .style(ui::selector)
                    .padding([4, 7])
                    .width(Fill)
                ),
                if mode == "Auto" && time >= 0.1 {
                    column![
                        field(t("Source", "Fuente"), inactive(source)),
                        field(
                            t("Edge", "Flanco"),
                            inactive(if d["osc_trig_edge"] == "falling" {
                                falling
                            } else {
                                rising
                            })
                        ),
                        field(
                            t("Level (V)", "Nivel (V)"),
                            inactive(num(d, "osc_trig_level", 0.))
                        ),
                        field(
                            "Horizontal (div)",
                            inactive(num(d, "osc_trig_position", 2.))
                        )
                    ]
                    .spacing(4)
                } else {
                    column![
                        field(
                            t("Source", "Fuente"),
                            pick_list(["A", "B"], Some(source), move |v| set(
                                "osc_trig_source",
                                json!(v)
                            ))
                            .text_size(12)
                            .style(ui::selector)
                            .padding([4, 7])
                            .width(Fill)
                        ),
                        field(
                            t("Edge", "Flanco"),
                            pick_list(
                                [rising, falling],
                                Some(if d["osc_trig_edge"] == "falling" {
                                    falling
                                } else {
                                    rising
                                }),
                                move |v| set(
                                    "osc_trig_edge",
                                    json!(if v == falling { "falling" } else { "rising" })
                                )
                            )
                            .text_size(12)
                            .style(ui::selector)
                            .padding([4, 7])
                            .width(Fill)
                        ),
                        self.input(
                            "osc_trig_level",
                            t("Level (V)", "Nivel (V)"),
                            num(d, "osc_trig_level", 0.)
                        ),
                        self.input(
                            "osc_trig_position",
                            t("Horizontal (div)", "Horizontal (div)"),
                            num(d, "osc_trig_position", 2.)
                        ),
                    ]
                    .spacing(4)
                },
                arm
            ]
            .spacing(4),
        ));

        right = right.push(
            row![
                tab(
                    if hold {
                        t("Resume", "Reanudar")
                    } else {
                        t("Pause", "Pausa")
                    },
                    Msg::Panel(id, Event::Hold),
                    hold
                )
                .width(Fill),
                action(t("Clear", "Borrar"), Msg::Panel(id, Event::Clear))
                    .padding([3, 6])
                    .width(Fill),
                action(
                    if hw.is_some() {
                        t("Disconnect HW", "Desconectar")
                    } else {
                        "Hardware…"
                    },
                    Msg::Panel(id, Event::Hardware(hardware::Command::Toggle))
                )
                .padding([3, 5])
            ]
            .spacing(4),
        );
        let (label, color) = hw.map_or_else(
            || (t("HW disconnected", "HW desconectado").into(), MUTED),
            |dev| dev.status(a),
        );
        right = right.push(text(label).size(12).color(color));
        if hw.is_some_and(hardware::Device::failed) {
            right = right.push(action(
                t("Reconnect…", "Reconectar…"),
                Msg::Panel(id, Event::Hardware(hardware::Command::Retry)),
            ));
        }
        let error = if !self.error.is_empty() {
            &self.error
        } else if hw.is_none() && a.error {
            &a.notice
        } else {
            ""
        };
        if !error.is_empty() {
            right = right.push(text(error.to_owned()).size(12).color(RED));
        }
        let mut cursors = row![
            checkbox(t("Cursors", "Cursores"), self.cursors)
                .style(ui::check_style)
                .size(14)
                .text_size(12)
                .spacing(6)
                .on_toggle(move |_| Msg::Panel(id, Event::Cursors)),
            pick_list(
                ["A", "B"],
                Some(if self.cursor_b { "B" } else { "A" }),
                move |v| Msg::Panel(id, Event::CursorChannel(v == "B"))
            )
            .style(ui::selector)
            .padding([3, 6])
            .text_size(12)
        ]
        .align_y(Center)
        .spacing(12);
        if self.cursors {
            let channel = &capture.channels[usize::from(self.cursor_b)];
            let (dt, inverse, delta) = cursor_measurement(self.positions, time, channel);
            let dv = delta.map_or_else(|| "—".into(), |v| si(v, "V"));
            let hz = inverse.map_or_else(|| "—".into(), |f| si(f, "Hz"));
            cursors = cursors.push(
                text(format!("Δt = {}    1/Δt = {hz}    ΔV = {dv}", si(dt, "s")))
                    .size(12)
                    .font(iced::Font::MONOSPACE),
            );
        }
        let clock = if let Some(dev) = hw {
            let label = if dev.mock { t("Mock", "Prueba") } else { "HW" };
            format!("    {label} · t={}", si(dev.screen.end, "s"))
        } else if a.live.is_some()
            && let Some(r) = report
        {
            let live = if hold || (self.latched.is_some() && mode == single) {
                ""
            } else {
                t("Live · ", "En vivo · ")
            };
            format!("    {live}t={}", si(r.time_at(r.rows.len() - 1), "s"))
        } else {
            String::new()
        };
        let legend = format!(
            "T={}/div     A={}/div     B={}/div     {status}{clock}",
            si(time, "s").replace(' ', ""),
            si(scales[0], "V").replace(' ', ""),
            si(scales[1], "V").replace(' ', "")
        );
        let screen = Screen {
            capture,
            generator: false,
            legend,
            cursors: self.cursors.then_some((id, self.positions)),
            trigger: (time < 0.1 || mode != "Auto").then_some((
                num(d, "osc_trig_position", 2.) / 10.,
                num(d, "osc_trig_level", 0.),
                usize::from(source == "B"),
            )),
        };
        use analysis::{Command, Tool};
        let mut commands = Row::new().spacing(5);
        for (name, tool) in [
            ("Fourier…", Tool::Fourier),
            (t("Decode UART…", "Decodificar UART…"), Tool::Uart),
            (t("Decode I²C / SPI…", "Decodificar I²C / SPI…"), Tool::Bus),
            (t("SPI · 4 signals…", "SPI · 4 señales…"), Tool::Spi),
        ] {
            if hw.is_some() && tool == Tool::Spi {
                continue;
            }
            commands = commands.push(
                choice(
                    name,
                    Msg::Panel(id, Event::Analysis(Command::Open(tool))),
                    true,
                )
                .padding([4, 6])
                .width(Fill),
            );
        }
        let left = column![
            canvas::Canvas::new(screen).width(Fill).height(Fill),
            group(
                t("Measurements", "Mediciones"),
                measures.push(commands).push(cursors)
            )
        ]
        .width(Fill)
        .height(Fill)
        .spacing(7);
        let base = row![
            left,
            scrollable(right.padding([0, 3]))
                .width(if a.english { 232 } else { 251 })
                .height(Fill)
        ]
        .height(Fill)
        .padding(10)
        .spacing(6)
        .into();
        if let Some(form) = &self.analysis {
            form.view(a, id, base)
        } else {
            base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::Trace;

    #[test]
    fn scope_cursor_time_is_unsigned_but_voltage_is_signed() {
        let trace = Trace {
            points: vec![(0.2, 0.), (0.8, 2.)],
            ..Default::default()
        };
        let (dt, hz, volts) = cursor_measurement([0.8, 0.2], 0.001, &trace);
        assert!((dt - 0.006).abs() < 1e-12);
        assert!((hz.unwrap() - 1000. / 6.).abs() < 1e-12);
        assert_eq!(volts, Some(-2.));
        assert_eq!(cursor_measurement([0.1, 0.8], 0.001, &trace).2, None);
    }

    #[test]
    fn scope_clear_keeps_instrument_paused() {
        let mut app = App::new();
        let doc = parse(include_bytes!("../../../examples/active-filters.csin")).unwrap();
        app.load(doc, "filters.csin".into());
        let _ = app.open_requested_panel("XSC1");
        let id = app.panels[0].id;
        let _ = app.panel_event(id, Event::Hold);
        let _ = app.panel_event(id, Event::Clear);
        app.report = Some(Arc::new(
            sim::run(app.sheet(), sim::automatic(app.sheet())).unwrap(),
        ));
        app.on_live_capture();
        assert!(app.panels[0].scope_paused);
        assert!(app.panels[0].display_report(&app).is_none());
        let _ = app.panel_event(id, Event::Hold);
        app.on_live_capture();
        assert!(app.panels[0].display_report(&app).is_some());
    }
}
