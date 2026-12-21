//! One solver per running sheet. The UI requests the next block only when
//! it accepts the preceding one. A slow renderer cannot queue old captures.
use super::*;
use iced::futures::channel::mpsc;
use std::{
    sync::mpsc as queue,
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_millis(50);
struct Request {
    revision: u64,
    doc: Arc<Value>,
    contacts: keypad::Contacts,
    idx: usize,
    mode: Analysis,
}

pub struct Live {
    request: queue::Sender<Request>,
    mode: Analysis,
}

enum Solver {
    Analog(sim::Analog),
    Digital(logic::Digital),
}
impl Solver {
    fn new(s: &Value, mode: Analysis, previous: Option<&mut Self>) -> Result<Self, String> {
        if logic::standalone(parts(s)) {
            let mut d = logic::Digital::new(parts(s), nets(s)?.1, mode)?;
            if let Some(Self::Digital(old)) = previous {
                d.resume(old);
            }
            return Ok(Self::Digital(d));
        }
        let prior = match previous {
            Some(Self::Analog(state)) => Some(&*state),
            _ => None,
        };
        sim::Analog::new(s, mode, prior).map(Self::Analog)
    }
    fn advance(&mut self, s: &Value) -> Result<Report, String> {
        match self {
            Self::Analog(a) => a.advance(s),
            Self::Digital(d) => d.advance(),
        }
    }
}
impl Live {
    fn spawn(mode: Analysis) -> std::io::Result<(Self, mpsc::UnboundedReceiver<Msg>)> {
        let (request, input) = queue::channel::<Request>();
        let (out, results) = mpsc::unbounded();
        std::thread::Builder::new()
            .name("nodalab-transient".into())
            .spawn(move || {
                let mut engine = None;
                let mut last = None;
                let mut prepared = Value::Null;
                let mut next = Instant::now();
                while let Ok(mut req) = input.recv() {
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                    // A slider can issue many revisions during a solve. Only run
                    // the latest settings, never process a backlog of old edits.
                    loop {
                        match input.try_recv() {
                            Ok(newer) => req = newer,
                            Err(queue::TryRecvError::Disconnected) => return,
                            Err(queue::TryRecvError::Empty) => break,
                        }
                    }
                    if out.is_closed() {
                        break;
                    }
                    next = Instant::now() + PERIOD;

                    let result = (|| {
                        if last != Some(req.revision) {
                            prepared = keypad::connect(
                                project::prepare(&req.doc, req.idx)?,
                                &req.contacts,
                            )?
                            .into_owned();
                            engine = Some(Solver::new(&prepared, req.mode, engine.as_mut())?);
                            last = Some(req.revision);
                        }
                        engine.as_mut().unwrap().advance(&prepared).map(Arc::new)
                    })();
                    if out
                        .unbounded_send(Msg::Result(req.revision, result))
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok((Self { request, mode }, results))
    }
}

impl App {
    pub fn live_request(&self) -> bool {
        self.live.as_ref().is_some_and(|session| {
            session
                .request
                .send(Request {
                    revision: self.revision,
                    doc: self.simulation_doc(),
                    contacts: self.keypad.contacts(),
                    idx: self.idx,
                    mode: session.mode,
                })
                .is_ok()
        })
    }

    pub fn start_live(&mut self, mode: Analysis) -> Task<Msg> {
        if let Some(session) = &mut self.live {
            session.mode = mode;
            if self.live_request() {
                return Task::none();
            }
        }
        match Live::spawn(mode) {
            Ok((session, results)) => {
                self.live = Some(session);
                self.live_request();
                Task::run(results, |msg| msg)
            }
            Err(e) => {
                self.accept(Err(e.to_string()));
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{acquisition::Capture, panels::Event};
    use iced::futures::{StreamExt, executor::block_on};

    #[test]
    fn live_worker_responds_to_generator_edits_and_rejects_late_results() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../examples/active-filters.csin")).unwrap(),
            "filters.csin".into(),
        );
        for name_wanted in ["FGEN1", "XSC1"] {
            let i = parts(app.sheet())
                .iter()
                .position(|c| name(c) == name_wanted)
                .unwrap();
            let _ = app.update(Msg::Activate(i));
        }
        let generator = app.panels[0].id;
        let scope = app.panels[1].id;
        let (session, mut stream) = Live::spawn(sim::automatic(app.sheet())).unwrap();
        app.live = Some(session);
        let _ = app.update(Msg::Toggle);
        let receive = |a: &mut App, stream: &mut mpsc::UnboundedReceiver<Msg>| {
            let _ = a.update(block_on(stream.next()).expect("worker still running"));
            assert!(!a.error, "{}", a.notice);
        };
        receive(&mut app, &mut stream);
        let first = app.report.clone().unwrap();
        let _ = app.update(Msg::Panel(scope, Event::Hold));
        receive(&mut app, &mut stream);
        let second = app.report.clone().unwrap();
        assert!(second.start > first.start);
        assert_eq!(second.rows.len(), first.rows.len());
        assert_eq!(
            app.panels[1].display_report(&app).unwrap().start,
            first.start
        );
        let _ = app.update(Msg::Panel(scope, Event::Hold));
        assert_eq!(
            app.panels[1].display_report(&app).unwrap().start,
            second.start
        );
        let _ = app.update(Msg::Panel(
            generator,
            Event::Edit("frequency", "10k".into()),
        ));
        std::thread::sleep(Duration::from_millis(260));
        receive(&mut app, &mut stream);
        assert!(app.busy);
        receive(&mut app, &mut stream);
        let changed = app.report.as_ref().unwrap();
        let i = app.panels[1].i;
        let trace = Capture::scope(&parts(app.sheet())[i], Some(changed), i, app.sheet(), true);
        assert!((trace.channels[0].frequency(trace.time_div).unwrap() - 10000.).abs() < 5.);
        assert!(changed.start > second.start);
        let _ = app.update(Msg::Panel(
            scope,
            Event::Set("osc_trig_mode", json!("single")),
        ));
        receive(&mut app, &mut stream);
        let latched = app.panels[1].display_report(&app).unwrap().start;
        receive(&mut app, &mut stream);
        assert!(app.report.as_ref().unwrap().start > latched);
        assert_eq!(app.panels[1].display_report(&app).unwrap().start, latched);
        let _ = app.update(Msg::Panel(scope, Event::Arm));
        for _ in 0..5 {
            receive(&mut app, &mut stream);
        }
        assert!(app.panels[1].display_report(&app).unwrap().start > latched);
        let late = block_on(stream.next()).unwrap();
        let _ = app.update(Msg::Toggle);
        let _ = app.update(late);
        assert!(app.live.is_none() && app.paused && app.report.is_none());
        assert!(block_on(stream.next()).is_none());
    }
}
