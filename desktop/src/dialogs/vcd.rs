//! Read-only inspection of digital VCD traces, with no external simulator.
use super::*;
use iced::widget::column;
use nodalab_engine::desktop::{MAX_VCD_BYTES, Vcd, inspect_vcd};
use std::{fmt, fs::File, io::Read};

const PAGE_SIZE: usize = 100;
const TABLE_ID: &str = "vcd-transitions";

pub(super) fn scroll_to_start() -> Task<Msg> {
    scrollable::snap_to(
        scrollable::Id::new(TABLE_ID),
        scrollable::RelativeOffset::START,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SignalChoice {
    index: usize,
    name: String,
}

impl fmt::Display for SignalChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Debug)]
pub(crate) struct Trace {
    filename: String,
    data: Vcd,
    choices: Vec<SignalChoice>,
}

impl Trace {
    pub(super) fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(MAX_VCD_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let data = inspect_vcd(&bytes)?;
        let choices = data
            .signals
            .iter()
            .enumerate()
            .map(|(index, signal)| {
                let aliases = signal.names.join(" / ");
                let mut chars = aliases.chars();
                let mut name: String = chars.by_ref().take(120).collect();
                if chars.next().is_some() {
                    name.push('…');
                }
                SignalChoice { index, name }
            })
            .collect();
        Ok(Self {
            filename: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            data,
            choices,
        })
    }
}

#[derive(Default)]
pub(super) struct State {
    trace: Option<Arc<Trace>>,
    signal: usize,
    page: usize,
}

impl State {
    pub(super) fn set(&mut self, trace: Arc<Trace>) {
        *self = Self {
            trace: Some(trace),
            ..Self::default()
        };
    }

    pub(super) fn select(&mut self, index: usize) {
        if self
            .trace
            .as_ref()
            .is_some_and(|trace| index < trace.data.signals.len())
        {
            self.signal = index;
            self.page = 0;
        }
    }

    fn page_count(&self) -> usize {
        self.trace.as_ref().map_or(1, |trace| {
            trace.data.signals[self.signal]
                .transitions
                .len()
                .div_ceil(PAGE_SIZE)
                .max(1)
        })
    }

    pub(super) fn page(&mut self, next: bool) {
        self.page = if next {
            (self.page + 1).min(self.page_count() - 1)
        } else {
            self.page.saturating_sub(1)
        };
    }

    fn lines(&self) -> impl Iterator<Item = (u64, f64, &str)> {
        self.trace.iter().flat_map(|trace| {
            trace.data.signals[self.signal]
                .transitions
                .iter()
                .skip(self.page * PAGE_SIZE)
                .take(PAGE_SIZE)
                .map(|(tick, value)| {
                    (
                        *tick,
                        *tick as f64 * trace.data.seconds_per_tick,
                        value.as_str(),
                    )
                })
        })
    }

    pub(super) fn view<'a>(&'a self, app: &App, id: window::Id, loading: bool) -> Element<'a, Msg> {
        let t = |en, es| app.tr(en, es);
        let close = action(t("Close", "Cerrar"), msg(Event::Cancel));
        let Some(trace) = &self.trace else {
            return column![
                text(if loading {
                    t("Reading trace…", "Leyendo traza…")
                } else {
                    t("Could not open the trace.", "No se pudo abrir la traza.")
                }),
                horizontal_space().height(Fill),
                row![horizontal_space(), close],
            ]
            .spacing(8)
            .into();
        };
        let data = &trace.data;
        let signal = &data.signals[self.signal];
        let selector = pick_list(
            &trace.choices[..],
            trace.choices.get(self.signal),
            move |choice| msg(Event::VcdSignal(id, choice.index)),
        )
        .style(ui::selector)
        .width(Fill);
        let summary = if app.english {
            format!(
                "{} bits · {} transitions · {:e} s/tick",
                signal.width,
                signal.transitions.len(),
                data.seconds_per_tick
            )
        } else {
            format!(
                "{} bits · {} transiciones · {:e} s por paso",
                signal.width,
                signal.transitions.len(),
                data.seconds_per_tick
            )
        };
        let mut rows = format!(
            "{:>16}  {:>20}  {}",
            "t (s)",
            t("Tick", "Paso"),
            t("Value", "Valor")
        );
        use std::fmt::Write as _;
        for (tick, seconds, value) in self.lines() {
            let _ = write!(rows, "\n{seconds:>16.11e}  {tick:>20}  {value}");
        }
        if signal.transitions.is_empty() {
            rows.push_str(t("\nNo transitions", "\nSin transiciones"));
        }
        let table = scrollable(
            text(rows)
                .font(iced::Font::MONOSPACE)
                .size(13)
                .wrapping(text::Wrapping::None),
        )
        .id(scrollable::Id::new(TABLE_ID))
        .direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default(),
            horizontal: scrollable::Scrollbar::default(),
        })
        .height(Fill)
        .width(Fill);
        let nav = |label, next, enabled: bool| {
            let event = msg(Event::VcdPage(id, next));
            action(label, event.clone()).on_press_maybe(enabled.then_some(event))
        };
        column![
            text(&trace.filename).font(bold()).size(14),
            selector,
            text(summary).size(13),
            table,
            row![
                nav(t("Previous", "Anterior"), false, self.page > 0),
                text(format!("{}/{}", self.page + 1, self.page_count())).size(13),
                nav(
                    t("Next", "Siguiente"),
                    true,
                    self.page + 1 < self.page_count()
                ),
                horizontal_space(),
                close,
            ]
            .spacing(7)
            .align_y(Center),
        ]
        .spacing(8)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn local_vcd_preserves_aliases_and_unknown_states_and_pages() {
        let mut trace = tempfile::Builder::new().suffix(".vcd").tempfile().unwrap();
        write!(
            trace,
            r#"
$timescale 10 ns $end
$scope module top $end
$var wire 4 ! bus [3:0] $end
$var wire 4 ! alias [3:0] $end
$var wire 1 % valid $end
$upscope $end
$enddefinitions $end
$dumpvars bX ! 0% $end
#5 b1 ! b01xZ !
#10 bZ !
"#
        )
        .unwrap();
        for tick in 11..=112 {
            writeln!(trace, "#{tick} b0 !").unwrap();
        }
        let opened = Trace::load(trace.path()).unwrap();
        assert_eq!(opened.data.end_tick, 112);
        assert_eq!(opened.data.seconds_per_tick, 1e-8);
        assert_eq!(opened.choices[0].name, "top.bus [3:0] / top.alias [3:0]");
        assert_eq!(opened.data.signals[0].width, 4);
        let mut state = State::default();
        state.set(Arc::new(opened));
        let first = state.lines().take(4).collect::<Vec<_>>();
        assert_eq!(
            first.iter().map(|r| (r.0, r.2)).collect::<Vec<_>>(),
            [(0, "XXXX"), (5, "0001"), (5, "01XZ"), (10, "ZZZZ")]
        );
        assert_eq!(first[1].1, 5e-8);
        assert_eq!(state.lines().count(), PAGE_SIZE);
        state.page(true);
        assert_eq!(state.lines().count(), 6);
        state.page(true);
        assert_eq!(state.page, 1);
        state.select(1);
        assert_eq!(state.page, 0);
        assert_eq!(state.lines().collect::<Vec<_>>(), [(0, 0., "0")]);
        state.select(99);
        assert_eq!(state.signal, 1);
    }

    #[test]
    fn invalid_or_oversized_vcd_is_rejected() {
        let mut trace = tempfile::Builder::new().suffix(".vcd").tempfile().unwrap();
        trace.write_all(b"$scope module invalid $end").unwrap();
        assert!(
            Trace::load(trace.path())
                .unwrap_err()
                .contains("declarations")
        );
        trace.as_file().set_len(MAX_VCD_BYTES as u64 + 1).unwrap();
        assert_eq!(Trace::load(trace.path()).unwrap_err(), "VCD exceeds 64 MiB");
    }
}
