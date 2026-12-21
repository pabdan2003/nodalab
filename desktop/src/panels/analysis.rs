//! A scope analysis owns a snapshot. Moving a cursor or starting another run
//! cannot silently replace the samples behind a displayed table or CSV.
use super::*;
use crate::number_input::{Step, input as number_input};
use iced::widget::{checkbox, column, mouse_area, opaque, stack};
use nodalab_engine::desktop::{self as engine, Sample};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Fourier,
    Uart,
    Bus,
    Spi,
}
#[derive(Clone, Debug)]
pub enum Command {
    Open(Tool),
    Change(&'static str, String),
    Calculate,
    Acquire,
    Export,
    Close,
}
pub struct AnalysisPanel {
    tool: Tool,
    fields: BTreeMap<&'static str, String>,
    channels: [Vec<Sample>; 2],
    suggested: [Option<f64>; 2],
    nets: BTreeMap<String, (usize, usize)>,
    report: Option<Arc<Report>>,
    spi: Option<std::collections::VecDeque<[f64; 5]>>,
    acquiring: bool,
    source_doc: Option<Arc<Value>>,
    csv: String,
    summary: String,
    error: bool,
}
impl AnalysisPanel {
    pub fn new(p: &Panel, a: &App, tool: Tool) -> Self {
        let mut fields = BTreeMap::new();
        for (k, v) in [
            ("channel", "A"),
            ("order", "5"),
            ("baud", "9600"),
            ("bits", "8"),
            ("parity", "None"),
            ("stop", "1"),
            ("threshold", "1.65"),
            ("protocol", "I²C"),
            ("mode", "0"),
        ] {
            fields.insert(k, v.to_owned());
        }
        let report = p.display_report(a).cloned();
        let d = p
            .draft(a.sheet())
            .unwrap_or_else(|_| parts(a.sheet())[p.i].clone());
        let capture = p.capture(a, &d);
        let suggested = capture
            .channels
            .each_ref()
            .map(|ch| ch.frequency(capture.time_div));
        let channels = capture.channels.map(|ch| {
            ch.points
                .into_iter()
                .map(|(x, value)| Sample {
                    time: x * 10. * capture.time_div,
                    value,
                })
                .collect()
        });
        fields.insert("frequency", suggested[0].unwrap_or(1000.).to_string());
        let nets = if tool == Tool::Spi {
            sim::sweep::nodes(p.captured_sheet(a)).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        Self {
            tool,
            fields,
            channels,
            suggested,
            report,
            nets,
            spi: None,
            acquiring: false,
            source_doc: None,
            csv: String::new(),
            summary: String::new(),
            error: false,
        }
    }
    fn spi_pins(&self) -> Option<[(usize, usize); 4]> {
        let mut pins = [(0, 0); 4];
        for (j, key) in ["SCK", "MOSI", "MISO", "CS"].iter().enumerate() {
            let pin = *self.nets.get(self.field(key))?;
            if pins[..j].contains(&pin) {
                return None;
            }
            pins[j] = pin;
        }
        Some(pins)
    }
    pub(super) fn push_spi(&mut self, doc: &Arc<Value>, idx: usize, r: &Report, en: bool) {
        if !self.acquiring || !matches!(r.mode, Analysis::Transient(_)) || r.rows.len() < 2 {
            return;
        }
        if self
            .source_doc
            .as_ref()
            .is_none_or(|d| !Arc::ptr_eq(d, doc))
        {
            self.nets = sim::sweep::nodes(sheet(doc, idx)).unwrap_or_default();
            self.source_doc = Some(doc.clone());
        }
        let pins = self.spi_pins();
        let Some(data) = &mut self.spi else { return };
        let Some(pins) = pins.filter(|pins| {
            pins.iter().all(|&(i, j)| {
                r.rows[0]
                    .get(i)
                    .is_some_and(|p| p.measured(j) && j < p.volts.len())
            })
        }) else {
            self.summary = if en {
                "A selected net is missing."
            } else {
                "Falta una de las redes seleccionadas."
            }
            .into();
            self.error = true;
            return;
        };
        if data
            .back()
            .is_some_and(|row| r.time_at(r.rows.len() - 1) < row[0])
        {
            data.clear();
        }
        for (j, row) in r.rows.iter().enumerate() {
            let t = r.time_at(j);
            if data.back().is_some_and(|last| last[0] >= t) {
                continue;
            }
            let [clk, mosi, miso, cs] = pins.map(|(i, p)| row[i].volts[p]);
            if data.len() == 65536 {
                data.pop_front();
            }
            data.push_back([t, clk, mosi, miso, cs]);
        }
        self.error = false;
        self.summary = format!(
            "{} · {}",
            if en {
                "Synchronized samples"
            } else {
                "Muestras sincronizadas"
            },
            data.len()
        );
    }
    fn field(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or_default()
    }
    fn header(&self) -> &'static str {
        match self.tool {
            Tool::Fourier => "n,Hz,RMS (V),Phase (deg)",
            Tool::Uart => "Start (s),Hex,ASCII,Status",
            Tool::Bus => "Time (s),Event,Value,Status",
            Tool::Spi => "Time (s),Frame,Event,MOSI,MISO,Bits,Status",
        }
    }
    fn calculate(&self, en: bool) -> Result<(String, String), &'static str> {
        let t = |x, y| if en { x } else { y };
        let invalid = t(
            "Check the analysis parameters.",
            "Revisa los parámetros del análisis.",
        );
        let empty = t(
            "No data on the selected inputs. Check the source and acquire samples.",
            "Sin datos en las entradas elegidas. Revisa la fuente y adquiere muestras.",
        );
        let number = |k| parse_si(self.field(k)).ok_or(invalid);
        let count = |k| self.field(k).parse::<u8>().map_err(|_| invalid);
        let active = |k| self.field(k) == "1";
        let i = usize::from(self.field("channel") == "B");
        let samples = &self.channels[i];
        if self.tool != Tool::Spi && samples.len() < 2 {
            return Err(empty);
        }
        let mut csv = format!("{}\n", self.header());
        let bits = count("bits")?;
        let mode = count("mode")?;
        let threshold = number("threshold")?;
        match self.tool {
            Tool::Fourier => {
                let hz = number("frequency")?;
                let mut result = vec![engine::Harmonic::default(); count("order")? as usize];
                let (dc, thd) = engine::fourier(samples, hz, &mut result).map_err(|e| match e {
                    2 => t(
                        "Display at least one complete period.",
                        "Muestra al menos un periodo completo.",
                    ),
                    3 => t(
                        "Insufficient sampling. Reduce the harmonic count.",
                        "Muestreo insuficiente. Reduce el número de armónicos.",
                    ),
                    _ => invalid,
                })?;
                for (j, h) in result.iter().enumerate() {
                    csv.push_str(&format!(
                        "{},{:.7},{:.8},{:.5}\n",
                        j + 1,
                        hz * (j + 1) as f64,
                        h.rms,
                        h.phase_deg
                    ));
                }
                let thd = if thd.is_finite() {
                    format!("{:.4} %", 100. * thd)
                } else {
                    "—".into()
                };
                return Ok((format!("DC {}    THD {thd}", si(dc, "V")), csv));
            }
            Tool::Uart => {
                let parity = match self.field("parity") {
                    "Even" => 1,
                    "Odd" => 2,
                    _ => 0,
                };
                let frames = engine::decode_uart(
                    samples,
                    number("baud")?,
                    threshold,
                    bits,
                    parity,
                    count("stop")?,
                    active("invert"),
                )
                .map_err(|e| {
                    if e == -2 {
                        t(
                            "Insufficient samples per bit.",
                            "Muestras insuficientes por bit.",
                        )
                    } else {
                        invalid
                    }
                })?;
                for f in frames {
                    let status = match f.flags {
                        0 => "OK",
                        1 => "parity",
                        2 => "framing",
                        3 => "parity + framing",
                        _ => "incomplete",
                    };
                    let ascii = char::from_u32(f.value.into())
                        .filter(|c| c.is_ascii_graphic() && !matches!(*c, ',' | '"'))
                        .unwrap_or('.');
                    if f.flags == 4 {
                        csv.push_str(&format!("{:.10},,,{status}\n", f.start));
                    } else {
                        csv.push_str(&format!(
                            "{:.10},0x{:02X},{ascii},{status}\n",
                            f.start, f.value
                        ));
                    }
                }
            }
            Tool::Bus => {
                let data = &self.channels[1 - i];
                if data.len() < 2 {
                    return Err(empty);
                }
                let events = engine::decode_bus(
                    samples,
                    data,
                    threshold,
                    u8::from(self.field("protocol") == "SPI"),
                    mode,
                    bits,
                    active("lsb"),
                )
                .map_err(|_| invalid)?;
                let labels = [
                    "START",
                    "Repeated START",
                    "STOP",
                    "Write address",
                    "Read address",
                    "10-bit header",
                    "Data",
                    "Incomplete",
                    "Coincident edges",
                    "Missing STOP",
                    "SPI word",
                ];
                for e in events {
                    let status = match (e.kind, e.status) {
                        (3..=6, 1) => "ACK",
                        (3..=6, 2) => "NACK",
                        (10, 1..) => "ambiguous",
                        _ => "",
                    };
                    let value = match e.kind {
                        3..=6 | 10 => format!("0x{:X}", e.value),
                        7 => e.value.to_string(),
                        _ => String::new(),
                    };
                    csv.push_str(&format!(
                        "{:.10},{},{value},{status}\n",
                        e.time, labels[e.kind as usize]
                    ));
                }
            }
            Tool::Spi => {
                let traces = if let Some(data) = &self.spi {
                    if data.len() < 2 {
                        return Err(empty);
                    }
                    (1..=4)
                        .map(|col| {
                            data.iter()
                                .map(|row| Sample {
                                    time: row[0],
                                    value: row[col],
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                } else {
                    let r = self
                        .report
                        .as_ref()
                        .filter(|r| matches!(r.mode, Analysis::Transient(_)))
                        .ok_or(empty)?;
                    self.spi_pins()
                        .ok_or(t(
                            "Select four different nets.",
                            "Selecciona cuatro redes distintas.",
                        ))?
                        .into_iter()
                        .map(|(part, pin)| {
                            r.rows
                                .iter()
                                .enumerate()
                                .map(|(j, row)| {
                                    let value = row
                                        .get(part)
                                        .filter(|p| p.measured(pin))
                                        .and_then(|p| p.volts.get(pin))
                                        .copied()
                                        .ok_or(empty)?;
                                    Ok::<Sample, &str>(Sample {
                                        time: r.time_at(j),
                                        value,
                                    })
                                })
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .collect::<Result<Vec<_>, _>>()?
                };
                let slices = traces.iter().map(Vec::as_slice).collect::<Vec<_>>();
                let events = engine::decode_spi(
                    &slices,
                    threshold,
                    mode,
                    bits,
                    active("lsb"),
                    active("high"),
                )
                .map_err(|_| invalid)?;
                for e in events {
                    csv.push_str(&format!(
                        "{:.10},{},{},0x{:X},0x{:X},{},{}\n",
                        e.time,
                        e.frame,
                        e.kind,
                        e.mosi,
                        e.miso,
                        e.bits,
                        if e.ambiguous { "ambiguous" } else { "" }
                    ));
                }
            }
        }
        Ok((
            format!("{} {}", csv.lines().count() - 1, t("events", "eventos")),
            csv,
        ))
    }
    pub fn update(&mut self, cmd: Command, en: bool) {
        self.error = false;
        match cmd {
            Command::Acquire if self.tool == Tool::Spi => {
                if self.acquiring {
                    self.acquiring = false;
                    return;
                }
                if self.spi_pins().is_none() {
                    self.error = true;
                    self.summary = if en {
                        "Choose four different nets."
                    } else {
                        "Elige cuatro redes distintas."
                    }
                    .into();
                    return;
                }
                self.spi = Some(Default::default());
                self.csv.clear();
                self.acquiring = true;
                self.source_doc = None;
                self.summary = if en {
                    "Waiting for synchronized samples."
                } else {
                    "Esperando muestras sincronizadas."
                }
                .into();
            }
            Command::Change(k, v) => {
                if matches!(k, "SCK" | "MOSI" | "MISO" | "CS") && self.field(k) != v {
                    self.acquiring = false;
                    self.spi = None;
                    if self.source_doc.is_some() {
                        self.report = None;
                    }
                }
                self.csv.clear();
                self.summary.clear();
                if k == "channel" && self.tool == Tool::Fourier {
                    self.fields.insert(
                        "frequency",
                        self.suggested[usize::from(v == "B")]
                            .unwrap_or(1000.)
                            .to_string(),
                    );
                }
                self.fields.insert(k, v);
            }
            Command::Calculate => {
                self.acquiring = false;
                match self.calculate(en) {
                    Ok((summary, csv)) => {
                        self.summary = summary;
                        self.csv = csv;
                    }
                    Err(error) => {
                        self.csv.clear();
                        self.error = true;
                        self.summary = error.into();
                    }
                }
            }
            Command::Export if !self.csv.is_empty() => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name("capture.csv")
                    .save_file()
                    && let Err(e) = atomic_write(&path, self.csv.as_bytes())
                {
                    self.summary = e;
                    self.error = true;
                }
            }
            _ => (),
        }
    }
    pub fn view<'a>(
        &'a self,
        a: &'a App,
        id: window::Id,
        base: Element<'a, Msg>,
    ) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let msg = move |cmd| Msg::Panel(id, Event::Analysis(cmd));
        let pair = |label: &'static str, el: Element<'a, Msg>| {
            row![text(label).size(13).width(180), el].align_y(Center)
        };
        let input = |label, key: &'static str| {
            let positive = |step: Step| step.bounded(f64::MIN_POSITIVE, f64::MAX);
            let step = match key {
                "frequency" => positive(Step::engineering(1, 1)),
                "order" => Step::integer(1, 64),
                "threshold" => Step::engineering(1, 2),
                "baud" => positive(Step::physical(1, 0)),
                "bits" if self.tool == Tool::Uart => Step::integer(5, 9),
                "bits" => Step::integer(4, 32),
                "stop" => Step::integer(1, 2),
                _ => unreachable!("only numeric capture settings use this control"),
            };
            pair(
                label,
                container(
                    number_input("", self.field(key), step, move |v| {
                        msg(Command::Change(key, v))
                    })
                    .size(13)
                    .style(field_style)
                    .on_submit(msg(Command::Calculate)),
                )
                .id(container::Id::new(format!("analysis-{key}")))
                .into(),
            )
        };
        let pick = |label, key: &'static str, opts: Vec<String>| {
            pair(
                label,
                pick_list(opts, self.fields.get(key).cloned(), move |v| {
                    msg(Command::Change(key, v))
                })
                .text_size(13)
                .width(Fill)
                .into(),
            )
        };
        let check = |label: &'static str, key: &'static str| {
            checkbox(label, self.field(key) == "1")
                .size(15)
                .text_size(13)
                .on_toggle(move |v| msg(Command::Change(key, u8::from(v).to_string())))
        };
        let title = match self.tool {
            Tool::Fourier => t("Fourier analysis", "Análisis de Fourier"),
            Tool::Uart => "UART",
            Tool::Bus => "I²C / SPI",
            Tool::Spi => t("Four-signal SPI capture", "Captura SPI de cuatro señales"),
        };
        let mut form = column![text(title).font(crate::ui::bold()).size(16)].spacing(6);
        if self.tool == Tool::Bus {
            form = form.push(pick(
                t("Protocol", "Protocolo"),
                "protocol",
                vec!["I²C".into(), "SPI".into()],
            ));
        }
        if self.tool == Tool::Spi {
            for key in ["SCK", "MOSI", "MISO", "CS"] {
                form = form.push(pick(key, key, self.nets.keys().cloned().collect()));
            }
        } else {
            form = form.push(pick(
                if self.tool == Tool::Bus {
                    t("Clock", "Reloj")
                } else {
                    t("Channel", "Canal")
                },
                "channel",
                vec!["A".into(), "B".into()],
            ));
        }
        if self.tool == Tool::Fourier {
            form = form
                .push(input(
                    t("Fundamental (Hz)", "Fundamental (Hz)"),
                    "frequency",
                ))
                .push(input(t("Harmonics", "Armónicos"), "order"));
        } else {
            form = form.push(input(t("Threshold (V)", "Umbral (V)"), "threshold"));
            if self.tool == Tool::Uart {
                form = form
                    .push(input(t("Baud rate", "Baudios"), "baud"))
                    .push(input(t("Data bits", "Bits de datos"), "bits"))
                    .push(pick(
                        t("Parity", "Paridad"),
                        "parity",
                        vec!["None".into(), "Even".into(), "Odd".into()],
                    ))
                    .push(input(t("Stop bits", "Bits de parada"), "stop"))
                    .push(check(t("Inverted", "Invertido"), "invert"));
            } else if self.tool == Tool::Spi || self.field("protocol") == "SPI" {
                form = form
                    .push(pick(
                        t("SPI mode", "Modo SPI"),
                        "mode",
                        (0..4).map(|v| v.to_string()).collect(),
                    ))
                    .push(input(t("Bits per word", "Bits por palabra"), "bits"))
                    .push(check(t("LSB first", "LSB primero"), "lsb"));
                if self.tool == Tool::Spi {
                    form = form.push(check(t("Active-high CS", "CS activo en alto"), "high"));
                }
            }
        }
        let mut table = Column::new().spacing(4);
        for (n, line) in std::iter::once(self.header())
            .chain(self.csv.lines().skip(1).take(300))
            .enumerate()
        {
            let mut cells = Row::new().spacing(3);
            for cell in line.split(',') {
                cells = cells.push(
                    text(cell)
                        .size(11)
                        .font(if n == 0 {
                            crate::ui::bold()
                        } else {
                            iced::Font::MONOSPACE
                        })
                        .width(Fill),
                );
            }
            table = table.push(cells);
        }
        if self.csv.lines().count() > 301 {
            table = table.push(
                text(t(
                    "First 300 rows. Export for all events.",
                    "Primeras 300 filas. Exporta para ver todos los eventos.",
                ))
                .size(12),
            );
        }
        let footer = row![
            action(t("Export CSV…", "Exportar CSV…"), msg(Command::Export))
                .on_press_maybe((self.csv.lines().count() > 1).then_some(msg(Command::Export))),
            horizontal_space(),
            if self.tool == Tool::Spi {
                Element::from(action(
                    if self.acquiring {
                        t("Stop capture", "Detener captura")
                    } else {
                        t("Start capture", "Iniciar captura")
                    },
                    msg(Command::Acquire),
                ))
            } else {
                Element::from(iced::widget::Space::new(0, 0))
            },
            choice(
                if self.tool == Tool::Fourier {
                    t("Calculate", "Calcular")
                } else {
                    t("Decode", "Decodificar")
                },
                msg(Command::Calculate),
                true
            ),
            action(t("Close", "Cerrar"), msg(Command::Close))
        ]
        .spacing(6);
        let summary = if !self.summary.is_empty() {
            self.summary.as_str()
        } else if self.tool == Tool::Spi && self.report.is_none() {
            t(
                "Select four nets, start capture and run the simulation.",
                "Elige cuatro redes, inicia la captura y ejecuta la simulación.",
            )
        } else if self.report.is_none() && self.channels.iter().all(Vec::is_empty) {
            t(
                "Acquire samples and reopen the analysis.",
                "Adquiere muestras y vuelve a abrir el análisis.",
            )
        } else if self.tool == Tool::Spi {
            t(
                "Select four different nets from the last capture.",
                "Elige cuatro redes distintas de la última captura.",
            )
        } else if self.tool == Tool::Bus {
            t(
                "The other channel carries data.",
                "El otro canal lleva los datos.",
            )
        } else {
            ""
        };
        let content = column![
            form,
            text(summary)
                .size(13)
                .color(if self.error { RED } else { WHITE }),
            container(scrollable(table).height(Fill))
                .width(Fill)
                .padding(6)
                .style(|_| container::Style::default().background(INK)),
            footer
        ]
        .spacing(9);
        let dialog = container(content)
            .padding(14)
            .width(if self.tool == Tool::Spi { 690 } else { 570 })
            .height(if self.tool == Tool::Fourier { 385 } else { 470 })
            .style(|_| {
                container::Style::default()
                    .background(PANEL)
                    .border(iced::Border {
                        color: EDGE,
                        width: 1.,
                        radius: 8.into(),
                    })
            });
        let overlay = container(opaque(dialog))
            .center(Fill)
            .style(|_| container::Style::default().background(Color::from_rgba(0., 0., 0., 0.5)));
        stack![base, opaque(mouse_area(overlay))].into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn app31_uart_arrows_respect_word_size_and_si_baud_values() {
        use crate::dialogs::numeric_keyboard_tests::press;
        use iced::keyboard::key::Named::ArrowUp;
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../../examples/active-filters.csin")).unwrap(),
            "filters.csin".into(),
        );
        let _ = a.open_requested_panel("XSC1/uart");
        let id = a.panels[0].id;
        let _ = a.update(Msg::Panel(
            id,
            Event::Analysis(Command::Change("baud", "9.6k".into())),
        ));
        let up = press(a.window_view(id), "analysis-bits", ArrowUp);
        assert!(matches!(&up[..],
            [Msg::Panel(_, Event::Analysis(Command::Change("bits", value)))] if value=="9"));
        for m in up {
            let _ = a.update(m);
        }
        assert!(press(a.window_view(id), "analysis-bits", ArrowUp).is_empty());
        let baud = press(a.window_view(id), "analysis-baud", ArrowUp);
        assert!(matches!(&baud[..],
            [Msg::Panel(_, Event::Analysis(Command::Change("baud", value)))] if value=="9.601k"));
    }

    #[test]
    fn fourier_uses_device_samples_even_with_the_schematic_stopped() {
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../../examples/active-filters.csin")).unwrap(),
            "filters.csin".into(),
        );
        let _ = a.open_requested_panel("XSC1/hardware");
        let id = a.panels[0].id;
        let _ = a.panel_event(id, Event::Hardware(hardware::Command::Connect));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while a.panels[0].device.as_ref().unwrap().screen.empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
            a.hardware_ready(id);
        }
        let _ = a.panel_event(id, Event::Analysis(Command::Open(Tool::Fourier)));
        let _ = a.panel_event(id, Event::Analysis(Command::Calculate));
        let f = a.panels[0].analysis.as_ref().unwrap();
        assert!(f.report.is_none() && !f.error, "{}", f.summary);
        assert!((f.suggested[0].unwrap() - 1000.).abs() < 1e-6);
        assert_eq!(f.csv.lines().count(), 6);
        assert!(a.live.is_none() && a.report.is_none());
    }
    #[test]
    fn visible_fourier_capture_is_frozen_until_closed() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../../examples/active-filters.csin")).unwrap(),
            "filters.csin".into(),
        );
        let i = parts(app.sheet())
            .iter()
            .position(|c| name(c) == "XSC1")
            .unwrap();
        app.accept(Ok(Arc::new(
            sim::run(app.sheet(), sim::automatic(app.sheet())).unwrap(),
        )));
        let _ = app.update(Msg::Activate(i));
        let id = app.panels[0].id;
        let send = |a: &mut App, cmd| {
            let _ = a.update(Msg::Panel(id, Event::Analysis(cmd)));
        };
        send(&mut app, Command::Open(Tool::Fourier));
        app.invalidate();
        send(&mut app, Command::Calculate);
        let f = app.panels[0].analysis.as_ref().unwrap();
        assert!(!f.error, "{}", f.summary);
        assert_eq!(f.csv.lines().count(), 6);
        let fundamental = f
            .csv
            .lines()
            .nth(1)
            .unwrap()
            .split(',')
            .nth(2)
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!((fundamental - 7.06).abs() < 0.025);
        send(&mut app, Command::Change("channel", "B".into()));
        send(&mut app, Command::Calculate);
        let f = app.panels[0].analysis.as_ref().unwrap();
        assert!(f.error && f.csv.is_empty());
        let _ = app.update(Msg::WindowClose(id));
        assert!(app.panels[0].analysis.is_none());
        let _ = app.update(Msg::Panel(id, Event::Scale("osc_time_div", 0.0002)));
        let _ = app.update(Msg::WindowClose(id));
        assert!(app.panels.is_empty());
        assert_eq!(parts(app.sheet())[i]["osc_time_div"], 0.0002);
    }
}

#[test]
fn spi_stream_keeps_four_synchronized_nets_across_overlapping_frames() {
    let mut a = App::new();
    let names = ["clock", "out", "in", "select"];
    let mut parts = names
        .iter()
        .enumerate()
        .map(|(i, n)| json!({"name":format!("V{i}"),"type":"V","node1":"0","node2":n,"x":200*i}))
        .collect::<Vec<_>>();
    parts.push(json!({"type":"OSC","name":"XSC1","x":900}));
    a.load(json!({"components":parts,"wires":[]}), "spi.csin".into());
    let _ = a.open_requested_panel("XSC1/spi");
    let f = a.panels[0].analysis.as_mut().unwrap();
    f.update(Command::Acquire, true);
    assert!(f.error && !f.acquiring);
    for (key, net) in ["SCK", "MOSI", "MISO", "CS"].into_iter().zip(names) {
        f.update(Command::Change(key, net.into()), true);
    }
    f.update(Command::Change("bits", "4".into()), true);
    f.update(Command::Acquire, true);
    assert!(f.acquiring && a.live.is_none() && a.report.is_none());
    let report = |start, end| Report {
        nets: vec![],
        mode: Analysis::Transient((end - start) as f64),
        start: start as f64,
        rows: (start..=end)
            .map(|t| {
                [
                    if matches!(t, 3 | 5 | 7 | 9) { 3.3 } else { 0. },
                    3.3,
                    0.,
                    if t > 1 && t < 11 { 0. } else { 3.3 },
                ]
                .map(|v| Reading {
                    volts: vec![0., v],
                    ..Reading::default()
                })
                .to_vec()
                .into()
            })
            .collect(),
    };
    a.push_spi(&report(0, 7));
    a.push_spi(&report(6, 12));
    let f = a.panels[0].analysis.as_mut().unwrap();
    assert_eq!(f.spi.as_ref().unwrap().len(), 13);
    f.update(Command::Calculate, true);
    assert!(
        !f.acquiring && f.csv.contains("word,0xF,0x0,4"),
        "{} {}",
        f.summary,
        f.csv
    );
    let csv = f.csv.clone();
    a.push_spi(&report(13, 20));
    assert_eq!(a.panels[0].analysis.as_ref().unwrap().csv, csv);
    crate::tests::fixture("spi.csv", csv.as_bytes());
}
