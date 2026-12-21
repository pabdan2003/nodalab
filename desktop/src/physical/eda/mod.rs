// SPDX-License-Identifier: MIT
//! EDA project files are data until the user runs the reviewed configuration.
use super::*;
use std::{
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
use verification::{Level, item};
mod project;
mod report;
mod view;
pub use project::Kind;
use project::Project;
use report::Output;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Close,
    Current,
    Inspect(Option<PathBuf>),
    Vcd(Option<PathBuf>),
    Load(Kind),
    Execute,
    Folder,
    Export,
    Preview,
    Select(usize),
    Page(usize),
    Filter,
    Started(u64, String),
    Done(u64, Result<Arc<Output>, String>),
}
impl Action {
    pub fn background(&self) -> bool {
        matches!(self, Self::Started(..) | Self::Done(..))
    }
}
struct Job {
    id: u64,
    kind: Option<Kind>,
    name: String,
    folder: Option<PathBuf>,
    start: Instant,
    elapsed: Option<f64>,
    steps: Vec<String>,
    output: Option<Arc<Output>>,
}
#[derive(Default)]
pub(super) struct Desk {
    pub visible: bool,
    jobs: Vec<Job>,
    index: usize,
    project: Option<Project>,
    error: String,
    page: usize,
    findings: bool,
}
const PAGE: usize = 80;
impl Desk {
    pub fn running(&self) -> bool {
        self.jobs.iter().any(|j| j.output.is_none())
    }
    fn select(&mut self, index: usize) {
        self.project = None;
        self.index = index;
        self.page = 0;
        self.findings = false;
    }
    fn push(&mut self, kind: Option<Kind>, name: String, folder: Option<PathBuf>) -> u64 {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.jobs.insert(
            0,
            Job {
                id,
                kind,
                name,
                folder,
                start: Instant::now(),
                elapsed: None,
                steps: vec![],
                output: None,
            },
        );
        self.jobs.truncate(12);
        self.select(0);
        id
    }
    fn launch(&mut self, directory: &Path) -> Result<Task<Msg>, String> {
        if self.running() {
            return Err("EDA job already running".into());
        }
        let p = self.project.as_ref().ok_or("Project")?;
        let (folder, code, text) = p.prepare(directory)?;
        let kind = p.kind;
        let id = self.push(Some(kind), p.path.display().to_string(), Some(folder));
        Ok(self.worker(id, move |tx| {
            let value = engine::run_desktop_job(code, &text, move |exe| {
                let _ = tx.unbounded_send(Action::Started(id, exe.to_owned()));
            })?;
            Ok(Output::report(kind, &value))
        }))
    }
    fn worker(
        &mut self,
        id: u64,
        job: impl FnOnce(
            iced::futures::channel::mpsc::UnboundedSender<Action>,
        ) -> Result<Output, String>
        + Send
        + 'static,
    ) -> Task<Msg> {
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        let start = std::thread::Builder::new()
            .name("NODALAB EDA".into())
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(tx.clone())))
                        .unwrap_or_else(|_| Err("EDA worker stopped".into()));
                let _ = tx.unbounded_send(Action::Done(id, result.map(Arc::new)));
            });
        if let Err(e) = start {
            self.finish(id, Err(e.to_string()));
            return Task::none();
        }
        Task::run(rx, msg)
    }
    fn finish(&mut self, id: u64, result: Result<Arc<Output>, String>) {
        if let Some(job) = self
            .jobs
            .iter_mut()
            .find(|j| j.id == id && j.output.is_none())
        {
            job.elapsed = Some(job.start.elapsed().as_secs_f64());
            job.output = Some(result.unwrap_or_else(|e| {
                Arc::new(Output {
                    lines: vec![item(Level::Error, e)],
                    ..Default::default()
                })
            }));
        }
    }
    fn inspect(&mut self, name: String, source: Result<Vec<u8>, PathBuf>) -> Task<Msg> {
        let id = self.push(None, name, None);
        self.worker(id, move |_| {
            let bytes = match source {
                Ok(b) => b,
                Err(path) => {
                    let mut bytes = vec![];
                    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
                    f.take((64 << 20) + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    bytes
                }
            };
            Output::hierarchy(&bytes)
        })
    }
    fn selected(&self) -> Result<&Job, String> {
        self.jobs.get(self.index).ok_or_else(|| "Job".into())
    }
}
fn msg(action: Action) -> Msg {
    Msg::Physical(Event::Eda(action))
}
impl Workspace {
    pub(crate) fn eda_event(&mut self, action: Action) -> Task<Msg> {
        let reset = matches!(
            &action,
            Action::Select(_) | Action::Page(_) | Action::Filter
        );
        if !action.background() {
            self.eda.error.clear();
        }
        let task = self.eda_handle(action).unwrap_or_else(|e| {
            self.eda.error = e;
            Task::none()
        });
        if reset {
            use iced::widget::scrollable;
            task.chain(scrollable::snap_to(
                scrollable::Id::new("eda-report"),
                scrollable::RelativeOffset::START,
            ))
        } else {
            task
        }
    }
    fn eda_handle(&mut self, a: Action) -> Result<Task<Msg>, String> {
        if self.eda.running()
            && matches!(
                a,
                Action::Inspect(_) | Action::Current | Action::Load(_) | Action::Execute
            )
        {
            return Ok(Task::none());
        }
        match a {
            Action::Open => self.eda.visible = true,
            Action::Close => self.eda.visible = false,
            Action::Current => {
                let bytes = self.bytes()?;
                return Ok(self.eda.inspect(self.title.clone(), Ok(bytes)));
            }
            Action::Inspect(path) => {
                if let Some(path) = path.or_else(|| {
                    rfd::FileDialog::new()
                        .add_filter("GDSII", &["gds", "gds2", "gdsii"])
                        .pick_file()
                }) {
                    return Ok(self.eda.inspect(path.display().to_string(), Err(path)));
                }
            }
            Action::Load(kind) => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("EDA", &["json"])
                    .pick_file()
                {
                    self.eda.project = None;
                    self.eda.project = Some(Project::load(kind, &path)?);
                }
            }
            Action::Execute => {
                let p = self.eda.project.as_ref().ok_or("Project")?;
                if let Some(dir) = rfd::FileDialog::new()
                    .set_directory(p.path.parent().unwrap())
                    .pick_folder()
                {
                    return self.eda.launch(&dir);
                }
            }
            Action::Folder => {
                let path = self.eda.selected()?.folder.as_deref().ok_or("No folder")?;
                if !path.is_dir() {
                    return Err(path.display().to_string());
                }
                crate::preferences::open_folder(path)?;
            }
            Action::Export => {
                let job = self.eda.selected()?;
                if let Some(data) = &job.output
                    && let Some(path) = rfd::FileDialog::new().set_file_name("EDA.log").save_file()
                {
                    let mut lines = vec![job.name.clone()];
                    lines.extend(job.steps.iter().cloned());
                    lines.extend(
                        data.lines
                            .iter()
                            .map(|l| format!("[{:?}] {}", l.level, l.message)),
                    );
                    atomic_write(&path, lines.join("\n").as_bytes())?;
                }
            }
            Action::Preview => {
                let path = self
                    .eda
                    .selected()?
                    .output
                    .as_ref()
                    .and_then(|o| o.pex.as_deref())
                    .ok_or("No PEX")?;
                self.pex = Some(pex::Preview::new(
                    pex::read(path)?,
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            Action::Page(page) => self.eda.page = page,
            Action::Filter => {
                self.eda.page = 0;
                self.eda.findings = !self.eda.findings;
            }
            Action::Select(i) => self.eda.select(i),
            Action::Started(id, exe) => {
                if let Some(j) = self
                    .eda
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id && j.output.is_none())
                {
                    j.steps.push(format!(
                        "{:.2} s   {}",
                        j.start.elapsed().as_secs_f64(),
                        exe
                    ));
                }
            }
            Action::Done(id, r) => self.eda.finish(id, r),
            Action::Vcd(_) => (),
        }
        Ok(Task::none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::{self, StreamExt};
    use iced_runtime::{Action as Runtime, task};
    fn consume(w: &mut Workspace, task: Task<Msg>) {
        let mut stream = task::into_stream(task).unwrap();
        while let Some(event) = futures::executor::block_on(stream.next()) {
            if let Runtime::Output(Msg::Physical(Event::Eda(a))) = event {
                let _ = w.eda_event(a);
            }
        }
        assert!(!w.eda.running());
    }
    #[test]
    fn eda39_offline_reports_and_jobs_preserve_active_design() {
        let mut w = Workspace::open(Path::new("../examples/asic/mask-inverter/INV.gds")).unwrap();
        let initial = w.bytes().unwrap();
        let _ = w.eda_event(Action::Open);
        let task = w.eda_event(Action::Current);
        consume(&mut w, task);
        let output = w.eda.jobs[0].output.as_ref().unwrap();
        assert!(output.passed && output.lines.iter().any(|l| l.message.contains("INV")));
        let dir = tempfile::tempdir().unwrap();
        for file in ["power-grid.json", "power-reliability.json"] {
            let p = Project::load(Kind::Power, &Path::new("../examples/asic").join(file)).unwrap();
            w.eda.project = Some(p);
            let task = w.eda.launch(dir.path()).unwrap();
            let _ = w.eda_event(Action::Close);
            assert!(w.eda.running());
            consume(&mut w, task);
            let job = &w.eda.jobs[0];
            let o = job.output.as_ref().unwrap();
            assert!(
                job.folder
                    .as_ref()
                    .unwrap()
                    .join("power-grid.json")
                    .is_file()
            );
            if file == "power-grid.json" {
                assert!(o.passed && o.lines.iter().any(|l| l.message.contains("20.0000 mV")));
            } else {
                assert!(!o.passed);
            }
        }
        assert_ne!(w.eda.jobs[0].folder, w.eda.jobs[1].folder);
        assert_eq!(initial, w.bytes().unwrap());
        let job = w.eda.jobs[0].id;
        w.eda.finish(job, Err("stale".into()));
        assert_ne!(
            w.eda.jobs[0].output.as_ref().unwrap().lines[0].message,
            "stale"
        );
        assert!(!Output::report(Kind::Bench,&json!({"compile":{"status":0,"timed_out":false},"runs":[{"report":{"status":0,"timed_out":true}}]})).passed);
    }
    #[test]
    fn eda39_review_is_not_execution() {
        let temp = tempfile::tempdir().unwrap();
        let f = temp.path().join("config.json");
        let config = json!({"work":"/", "sources":["design.sv"],"liberty":"example.lib","yosys":"config.json"});
        std::fs::write(&f, config.to_string()).unwrap();
        let p = Project::load(Kind::Synth, &f).unwrap();
        assert!(p.config.get("work").is_none());
        assert!(Path::new(string(&p.config, "liberty")).is_absolute());
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
        std::fs::write(&f, vec![0u8; (1 << 20) + 1]).unwrap();
        assert!(Project::load(Kind::Power, &f).is_err());
    }
    #[test]
    #[ignore = "local EDA integration with user-installed tools"]
    fn eda39_external_projects() {
        let base = PathBuf::from(
            std::env::var_os("NODALAB_EDA_FIXTURES").expect("Set NODALAB_EDA_FIXTURES"),
        );
        let out = PathBuf::from(std::env::var_os("NODALAB_EDA_RUNS").unwrap());
        let mut w = Workspace::new_mask().unwrap();
        let mut errors = vec![];
        for (kind, path) in [
            (
                Kind::Bench,
                PathBuf::from("../examples/rtl-cosimulation/testbench.json"),
            ),
            (
                Kind::Bench,
                PathBuf::from("../examples/rtl-cosimulation/coverage.json"),
            ),
            (Kind::Synth, base.join("ihp-register-synthesis.json")),
            (Kind::Asic, base.join("ihp-inverter-asic.json")),
            (Kind::Physical, base.join("ihp-register-physical.json")),
        ] {
            w.eda.project = Some(Project::load(kind, &path).unwrap());
            let task = w.eda.launch(&out).unwrap();
            consume(&mut w, task);
            let j = &w.eda.jobs[0];
            let o = j.output.as_ref().unwrap();
            println!("{kind:?} {} · {:?} · {:?}", o.passed, j.folder, j.steps);
            if kind == Kind::Asic && o.pex.is_some() {
                assert!(!o.passed && o.lines.iter().any(|l| l.message.contains("LVS · match")));
                assert!(
                    o.lines
                        .iter()
                        .any(|l| l.message.contains("density.drc") && l.message.contains('9'))
                );
                let _ = w.eda_event(Action::Preview);
                assert!(w.pex.is_some(), "{}", w.eda.error);
                w.pex = None;
                continue;
            }
            if !o.passed || j.steps.is_empty() {
                errors.push(kind);
                for l in o.lines.iter().rev().take(12) {
                    println!("{}", l.message);
                }
                continue;
            }
            if kind == Kind::Bench && path.ends_with("coverage.json") {
                assert!(j.folder.as_ref().unwrap().join("coverage.info").is_file());
                assert!(o.lines.iter().any(|l| l.message.contains("Seed 13")));
            } else if kind == Kind::Bench {
                let data = std::fs::read(&o.traces[0]).unwrap();
                assert!(!engine::inspect_vcd(&data).unwrap().signals.is_empty());
            }
            if kind == Kind::Physical {
                let gds = std::fs::read(o.gds.as_ref().unwrap()).unwrap();
                assert!(Output::hierarchy(&gds).unwrap().passed);
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }
}
