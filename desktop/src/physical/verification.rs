// SPDX-License-Identifier: MIT
//! Local checks and optional verification of an immutable GDS snapshot.
//! Only the standard KLayout marker records are read. No XML external entities.
use super::*;
use iced::widget::text_editor;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};
static ID: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Ok,
    Info,
}
use Level::{Error, Info, Ok as Good, Warning};
#[derive(Debug, Clone)]
pub struct Finding {
    pub level: Level,
    pub message: String,
    pub bounds: Option<[f64; 4]>,
    cell: Option<String>,
}
pub(super) fn item(level: Level, message: impl Into<String>) -> Finding {
    Finding {
        level,
        message: message.into(),
        bounds: None,
        cell: None,
    }
}
#[derive(Debug, Clone)]
pub enum Action {
    Live,
    Core,
    Next(Level),
    Select(usize),
    Import,
    Run(&'static str),
    Done(u64, Result<Arc<Report>, String>),
    Reference,
    Template,
    External,
    Write(text_editor::Action),
    Accept,
    Cancel,
    OpenPex,
    SaveLog,
}
#[derive(Debug)]
pub struct Report {
    entries: Vec<Finding>,
    extracted: Option<String>,
}
#[derive(Default)]
pub(super) struct Checks {
    pub entries: Vec<Finding>,
    pub index: Option<usize>,
    pub live: bool,
    pub core: bool,
    pub queued: bool,
    ticket: Option<Arc<()>>,
    pub running: Option<u64>,
    pub draft: Option<text_editor::Content>,
    pub references: BTreeMap<String, String>,
    pub extracted: Option<String>,
}
impl Checks {
    pub fn bounds(&self) -> Option<[f64; 4]> {
        self.entries.get(self.index?)?.bounds
    }
    pub fn count(&self, level: Level) -> usize {
        self.entries.iter().filter(|e| e.level == level).count()
    }
}
fn severity(text: &str) -> Level {
    let s = text.to_lowercase();
    let words = s
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    let mut result = Info;
    for (i, &word) in words.iter().enumerate() {
        let prior = i.checked_sub(1).map(|n| words[n]).unwrap_or("");
        if matches!(prior, "0" | "no" | "without" | "sin")
            || matches!(words.get(i + 1), Some(&"0" | &"s"))
        {
            continue;
        }
        let count = prior.parse::<u64>().is_ok_and(|v| v > 0);
        match word {
            "error" | "fatal" => return Error,
            "errors" | "errores" | "violations" | "violation" if count => return Error,
            "warning" | "warn" | "advertencia" | "aviso" => result = Warning,
            "warnings" | "avisos" | "advertencias" if count => result = Warning,
            _ => (),
        }
    }
    result
}
pub(super) fn log_lines(text: &str, all: bool) -> Vec<Finding> {
    let mut out: Vec<Finding> = vec![];
    for line in text.lines().take(20000) {
        let level = severity(line);
        if level == Info
            && line.starts_with("        ")
            && !line.trim().is_empty()
            && let Some(last) = out.last_mut()
            && matches!(last.level, Error | Warning)
        {
            if last.message.len() < 2048 {
                last.message.push('\n');
                last.message.extend(line.trim().chars().take(400));
            }
        } else if all || level != Info {
            out.push(item(level, line.chars().take(500).collect::<String>()));
        }
        if out.len() == 500 {
            out.push(item(Info, "Vista limitada a 500 mensajes"));
            break;
        }
    }
    out
}
fn field<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let (_, t) = s.split_once(&format!("<{tag}>"))?;
    Some(t.split_once(&format!("</{tag}>"))?.0.trim())
}
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
pub(super) fn markers(text: &str, root: &str, nm: f64) -> Result<Vec<Finding>, String> {
    if !text.contains("<report-database>")
        || !text.contains("</report-database>")
        || text.contains("<!DOCTYPE")
    {
        return Err("Invalid marker database".into());
    }
    let (head, items) = if text.contains("<items/>") {
        (text, "")
    } else {
        (
            text.split_once("<items>").ok_or("No items")?.0,
            field(text, "items").ok_or("Incomplete marker database")?,
        )
    };
    let mut rules = BTreeMap::new();
    for row in head.split("<category>").skip(1).take(10000) {
        if let (Some(key), Some(desc)) = (field(row, "name"), field(row, "description")) {
            rules.insert(key, desc);
        }
    }
    let mut out = vec![];
    let count = items.matches("<item>").count();
    if count != items.matches("</item>").count() {
        return Err("Incomplete DRC report".into());
    }
    for raw in items.split("<item>").skip(1).take(500) {
        let row = raw.split_once("</item>").ok_or("Incomplete DRC item")?.0;
        let rule = field(row, "category")
            .ok_or("Missing DRC rule")?
            .trim_matches('\'');
        let cell = unescape(field(row, "cell").ok_or("Missing DRC cell")?);
        let mut message = format!(
            "{cell} · {rule} · {}",
            unescape(rules.get(rule).copied().unwrap_or(""))
        );
        let mut bounds: Option<[f64; 4]> = None;
        let (mut ratio, mut limit) = (None, None);
        for value in row.split("<value>").skip(1) {
            let val = value.split_once("</value>").ok_or("Invalid marker")?.0;
            if val.contains("ratio_percent") || val.contains("limit_percent") {
                let v = val.rsplit(':').next().unwrap().trim().trim_matches('\'');
                if val.contains("ratio_percent") {
                    ratio = Some(v);
                } else {
                    limit = Some(v);
                }
            }
            if !["box:", "polygon:", "edge:", "edge-pair:"]
                .iter()
                .any(|p| val.starts_with(p))
            {
                continue;
            }
            if message.len() < 500 {
                message.push_str(" · ");
                message.extend(val.chars().take(120));
            }
            for pair in val.split(|c: char| !c.is_ascii_digit() && !",.+-eE".contains(c)) {
                let Some((a, b)) = pair.split_once(',') else {
                    continue;
                };
                if let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>()) {
                    let (x, y) = (x * 1000. / nm, -y * 1000. / nm);
                    if x.abs() <= 1e12 && y.abs() <= 1e12 {
                        let r = bounds.get_or_insert([x, y, x, y]);
                        r[0] = r[0].min(x);
                        r[1] = r[1].min(y);
                        r[2] = r[2].max(x);
                        r[3] = r[3].max(y);
                    }
                }
            }
        }
        if let (Some(r), Some(l)) = (ratio, limit) {
            let desc = rules.get(rule).copied().unwrap_or("");
            let layer = desc
                .split_once("global ")
                .and_then(|(_, s)| s.split_whitespace().next())
                .unwrap_or("Density");
            let (amount, kind) = l.split_once(' ').unwrap_or((l, ""));
            message = format!("{cell} · {rule} · {layer}\n{r} % · {kind} {amount} %");
        }
        out.push(Finding {
            level: Error,
            message,
            bounds,
            cell: (cell != root).then_some(cell),
        });
    }
    if count > 500 {
        out.push(item(Info, format!("500 / {count}")));
    }
    if count == 0 {
        out.push(item(Good, "DRC · 0"));
    }
    Ok(out)
}
pub(super) fn read(path: &Path, max: u64) -> Result<String, String> {
    use std::io::Read;
    let f = fs::File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().is_ok_and(|m| m.is_file() && m.len() <= max) {
        return Err("File exceeds size limit".into());
    }
    let mut s = String::new();
    f.take(max + 1)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    if s.len() as u64 > max {
        return Err("File exceeds size limit".into());
    }
    Ok(s)
}
fn external(
    data: Vec<u8>,
    root: String,
    nm: f64,
    stage: &str,
    reference: Option<String>,
) -> Result<Report, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME")?
        .join(".nodalab");
    let eda = home.join("eda");
    let klayout = [
        home.join("bin/klayout"),
        eda.join("klayout-console/klayout"),
        PathBuf::from("/Applications/klayout.app/Contents/MacOS/klayout"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or("Se requiere KLayout local y el PDK SG13G2 para esta prueba externa")?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let folder = dir.path();
    let source = folder.join("cell.gds");
    fs::write(&source, data).map_err(|e| e.to_string())?;
    let schematic = folder.join("reference.cdl");
    if matches!(stage, "lvs" | "all") {
        fs::write(
            &schematic,
            reference.ok_or("Define primero la referencia LVS")?,
        )
        .map_err(|e| e.to_string())?;
    }
    let result = engine::verify_mask(
        &json!({"stage":if stage=="core"{"drc"}else{stage},"drc":if stage=="core"{"core"}else{"full"},"work":folder,"layout":source,"top":root,
    "schematic":schematic,"klayout":klayout,"kpex":eda.join("kpex/bin/kpex"),
    "pdk":eda.join("ihp-open-pdk/ihp-sg13g2"),"revision":"e73adb4045731ddec21634146d536380057f6a26"}),
    )?;
    let mut entries = vec![];
    let mut extracted = None;
    for deck in list(&result, "drc") {
        let count = deck["violations"].as_u64();
        entries.push(item(
            if count == Some(0) {
                Good
            } else if count.is_none() {
                Error
            } else {
                Info
            },
            format!(
                "{} · {}",
                string(deck, "deck"),
                count.map_or_else(|| string(deck, "error").into(), |v| v.to_string())
            ),
        ));
        if let Some(p) = deck["markers"].as_str()
            && count != Some(0)
        {
            entries.extend(markers(&read(Path::new(p), 64 << 20)?, &root, nm)?);
        }
        for k in ["stdout", "stderr"] {
            entries.extend(log_lines(string(&deck["report"], k), false));
        }
    }
    for (key, pass) in [("lvs", "match"), ("pex", "extracted")] {
        let check = &result[key];
        if check.is_null() {
            continue;
        }
        let ok = check["status"] == pass;
        entries.push(item(
            if ok { Good } else { Error },
            format!("{} · {}", key.to_uppercase(), string(check, "status")),
        ));
        if ok && key == "pex" {
            entries.push(item(
                Info,
                format!(
                    "{} R · {} C",
                    check["resistor_cards"], check["capacitor_cards"]
                ),
            ));
            extracted = Some(read(Path::new(string(check, "netlist")), 512 << 10)?);
        }
        for k in ["stdout", "stderr"] {
            entries.extend(log_lines(string(&check["report"], k), false));
        }
    }
    Ok(Report { entries, extracted })
}
impl Workspace {
    pub(super) fn invalidate_checks(&mut self) {
        self.checks.running = None;
        self.checks.index = None;
        self.checks.entries.clear();
        self.checks.extracted = None;
        self.checks.draft = None;
        self.checks.ticket = None;
        self.checks.queued = self.checks.core && !self.base.is_empty();
        if self.checks.live {
            match self.local_check() {
                Ok((status, _)) => self.status = status,
                Err(e) => self.checks.entries.push(item(Error, e)),
            }
        }
    }
    pub(super) fn local_check(&mut self) -> Result<(String, bool), String> {
        let mut entries = vec![];
        let mut total = 0;
        let mut limits = BTreeMap::new();
        for s in self.base.iter().filter(|s| s.label.is_empty()) {
            let Some(layer) = s
                .layer
                .strip_suffix("/0")
                .and_then(|x| x.parse::<i64>().ok())
            else {
                continue;
            };
            let [x, y, u, v] = s.bounds;
            let width = if s.filled {
                if s.points.len() != 5
                    || s.points
                        .windows(2)
                        .any(|p| p[0].0 != p[1].0 && p[0].1 != p[1].1)
                {
                    continue;
                }
                (u - x).min(v - y)
            } else {
                s.width
            };
            if let std::collections::btree_map::Entry::Vacant(e) = limits.entry(layer) {
                e.insert(engine::minimum_width(layer, 1)?);
            }
            let min = limits[&layer];
            if min <= 0 {
                continue;
            }
            total += 1;
            let actual = width * self.nm;
            if actual + 1e-6 < min as f64 {
                entries.push(Finding {
                    level: Warning,
                    cell: None,
                    message: format!(
                        "{} · {:.2} < {min} nm · ({:.1}, {:.1}) nm",
                        s.layer,
                        actual,
                        x * self.nm,
                        -v * self.nm
                    ),
                    bounds: Some(s.bounds),
                });
            }
        }
        for (cell, _, _) in self.legacy_implants() {
            entries.push(item(Warning, format!("{cell} · pSD 200 < 300 nm")));
        }
        if self
            .local(&self.root)?
            .iter()
            .any(|s| s.get("label").is_some() && s["layer"][1] == 25)
        {
            match mask_route::islands(&self.data, &self.root, 200) {
                Err(e) => entries.push(item(Error, e)),
                Ok(job) => {
                    for (net, pins) in job["nets"].as_object().unwrap() {
                        let x = pins[0][0].as_f64().unwrap();
                        let y = -pins[0][1].as_f64().unwrap();
                        entries.push(Finding {
                            level: Warning,
                            message: format!("{net} · {} islas", pins.as_array().unwrap().len()),
                            bounds: Some([x, y, x, y]),
                            cell: None,
                        });
                    }
                }
            }
        }
        let warning = !entries.is_empty();
        let status = format!(
            "SG13G2 · {total} trazos y rectángulos · {} hallazgos",
            entries.len()
        );
        if !warning {
            entries.push(item(
                if total > 0 { Good } else { Info },
                if total > 0 {
                    "Anchos verificados"
                } else {
                    "Sin anchos aplicables"
                },
            ));
        }
        self.checks.entries = entries;
        self.checks.index = None;
        self.checks.running = None;
        Ok((status, warning))
    }
    pub(crate) fn verify_task(&mut self, stage: &'static str) -> Task<Msg> {
        if self.checks.running.is_some() {
            return Task::none();
        }
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let bytes = self.bytes();
        let root = self.root.clone();
        let nm = self.nm;
        let reference = self.checks.references.get(&root).cloned();
        self.checks.index = None;
        self.checks.running = Some(id);
        self.checks.queued = false;
        let ticket = Arc::new(());
        let valid = Arc::downgrade(&ticket);
        self.checks.ticket = Some(ticket);
        self.checks.entries.clear();
        self.checks.extracted = None;
        self.status.clear();
        self.cache.clear();
        // A running external job must not occupy the Iced executor. Coalesce
        // rapid edits and skip superseded requests before spawning tools.
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        let spawn = std::thread::Builder::new()
            .name("NODALAB verification".into())
            .spawn(move || {
                static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
                if stage == "core" {
                    std::thread::sleep(std::time::Duration::from_millis(350));
                }
                let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                if valid.upgrade().is_none() {
                    return;
                }
                let result = bytes
                    .and_then(|b| external(b, root, nm, stage, reference))
                    .map(Arc::new);
                let _ = tx.send(result);
            });
        if let Err(e) = spawn {
            self.checks.running = None;
            self.checks.entries.push(item(Error, e.to_string()));
            return Task::none();
        }
        Task::perform(
            async move {
                rx.await
                    .unwrap_or_else(|_| Err("Verification cancelled".into()))
            },
            move |r| Msg::Physical(Event::Verify(Action::Done(id, r))),
        )
    }
    pub(crate) fn queued_checks(&mut self) -> Task<Msg> {
        if self.mask && self.checks.queued {
            self.verify_task("core")
        } else {
            Task::none()
        }
    }
    fn project_markers(&mut self) {
        for e in &mut self.checks.entries {
            if let (Some(cell), Some(b)) = (&e.cell, e.bounds) {
                e.bounds = layout::project_marker(&self.data, &self.root, cell, b);
            }
        }
    }
    pub(super) fn verification_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Core => {
                self.checks.core = !self.checks.core;
                self.invalidate_checks();
            }
            Action::Live => {
                self.checks.live = !self.checks.live;
                self.invalidate_checks();
            }
            Action::Next(level) => {
                let len = self.checks.entries.len();
                let start = self.checks.index.map_or(0, |i| i + 1);
                if let Some(i) = (start..start + len)
                    .map(|i| i % len)
                    .find(|&i| self.checks.entries[i].level == level)
                {
                    self.verification_event(Action::Select(i))?;
                }
            }
            Action::Select(i) => {
                if let Some(entry) = self.checks.entries.get(i) {
                    self.checks.index = Some(i);
                    if let Some([x, y, r, b]) = entry.bounds {
                        let d = ((r - x).max(b - y) * 2.).max(800. / self.nm);
                        self.viewport = Viewport {
                            center: ((x + r) / 2., (y + b) / 2.),
                            span: (d, d),
                            zoom: 1.,
                        };
                    }
                }
            }
            Action::Import => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("DRC / log", &["lyrdb", "xml", "log", "txt"])
                    .pick_file()
                {
                    let input = read(&path, 64 << 20)?;
                    self.checks.entries = if input.trim_start().starts_with('<') {
                        markers(&input, &self.root, self.nm)?
                    } else {
                        log_lines(&input, true)
                    };
                    self.project_markers();
                    self.checks.index = None;
                    self.checks.running = None;
                    self.checks.ticket = None;
                    self.checks.extracted = None;
                    self.status.clear();
                }
            }
            Action::SaveLog => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("verification.txt")
                    .save_file()
                {
                    let text = self
                        .checks
                        .entries
                        .iter()
                        .map(|e| format!("[{:?}] {}\n", e.level, e.message))
                        .collect::<String>();
                    atomic_write(&path, text.as_bytes())?;
                }
            }
            Action::Done(id, r) if self.checks.running == Some(id) => {
                self.checks.running = None;
                match r {
                    Ok(r) => {
                        self.checks.entries = r.entries.clone();
                        self.project_markers();
                        self.checks.extracted = r.extracted.clone();
                    }
                    Err(e) => self.checks.entries = vec![item(Error, e)],
                }
            }
            Action::Reference => {
                self.checks.draft = Some(text_editor::Content::with_text(
                    self.checks
                        .references
                        .get(&self.root)
                        .map_or("", String::as_str),
                ))
            }
            Action::Write(a) => {
                if let Some(d) = self.checks.draft.as_mut() {
                    d.perform(a)
                }
            }
            Action::Template => {
                self.checks.draft = Some(text_editor::Content::with_text(&self.template()?))
            }
            Action::External => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("SPICE / CDL", &["cdl", "spice", "cir", "sp"])
                    .pick_file()
                {
                    self.checks.draft =
                        Some(text_editor::Content::with_text(&read(&path, 512 << 10)?));
                }
            }
            Action::Accept => {
                if let Some(d) = &self.checks.draft {
                    let text = d.text();
                    if text.len() > 512 << 10 || text.trim().is_empty() {
                        return Err("CDL · 1–524288 bytes".into());
                    }
                    self.checks.references.insert(self.root.clone(), text);
                    self.invalidate_checks();
                    self.status.clear();
                }
            }
            Action::Cancel => self.checks.draft = None,
            Action::OpenPex => {
                if let Some(text) = self.checks.extracted.as_deref() {
                    self.pex = Some(pex::Preview::new(
                        engine::cmos::Model::parse(text)?,
                        format!("{} · PEX", self.root),
                    ));
                }
            }
            _ => (),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask38_reports_classify_navigate_measure_and_expire() {
        let log = log_lines(
            "0 errors\nno warning\nWarning: 2 instances\n        context\n1 violation\nerror: 0\nwithout errors",
            true,
        );
        assert_eq!(
            log.iter().map(|f| f.level).collect::<Vec<_>>(),
            [Info, Info, Warning, Error, Info, Info]
        );
        let mut w = Workspace::new_mask().unwrap();
        w.checks.entries=markers("<report-database><items><item><category>'M1.a'</category><cell>TOP</cell><values><value>edge: (1.5,-2;3,4)</value></values></item></items></report-database>","TOP",1.).unwrap();
        w.verification_event(Action::Next(Error)).unwrap();
        assert_eq!(w.viewport.center, (2250., -1000.));
        w.verification_event(Action::Live).unwrap();
        w.handle(Event::Mode(Mode::Mask)).unwrap();
        w.click((0., 0.)).unwrap();
        w.click((100., 500.)).unwrap();
        assert_eq!(w.checks.count(Warning), 1);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.checks.count(Warning), 0);
        w.verification_event(Action::Done(123, Err("stale".into())))
            .unwrap();
        assert_eq!(w.checks.count(Error), 0);
    }
    #[test]
    #[ignore = "Requires locally installed KLayout, KPEX and pinned PDK"]
    fn mask38_full_external_flow() {
        let mut w = Workspace::open(Path::new("../examples/asic/mask-inverter/INV.gds")).unwrap();
        let template = w.template().unwrap();
        let report = external(
            w.bytes().unwrap(),
            w.root.clone(),
            w.nm,
            "all",
            Some(template.clone()),
        )
        .unwrap();
        for item in &report.entries {
            println!("{:?} {}", item.level, item.message);
        }
        assert!(
            report
                .entries
                .iter()
                .any(|e| e.message.contains("LVS · match"))
        );
        assert!(
            report
                .entries
                .iter()
                .any(|e| e.message.contains("(min)") && e.bounds.is_some())
        );
        let m = engine::cmos::Model::parse(report.extracted.as_ref().unwrap()).unwrap();
        assert_eq!(m.counts(), [26, 67, 2]);
        let t = engine::cmos::simulate(&m, &Default::default()).unwrap();
        assert!(t.output[625].abs() < 0.01 && t.output[875] > 1.19);

        let original = w.bytes().unwrap();
        assert_eq!(
            report
                .entries
                .iter()
                .filter(|e| e.message.contains("pSD.i"))
                .count(),
            2
        );
        w.event(Event::RepairPmos);
        let fixed = w.bytes().unwrap();
        assert_ne!(fixed, original);
        let rerun = external(
            fixed.clone(),
            w.root.clone(),
            w.nm,
            "all",
            Some(template.clone()),
        )
        .unwrap();
        for e in &rerun.entries {
            println!("repaired {:?} {}", e.level, e.message);
        }
        assert!(!rerun.entries.iter().any(|e| e.message.contains("pSD.i")));
        assert!(rerun.entries.iter().any(|e| e.message == "LVS · match"));
        assert_eq!(rerun.entries.iter().filter(|e| e.level == Error).count(), 9);
        assert!(rerun.extracted.is_some());
        assert!(
            external(
                fixed.clone(),
                w.root.clone(),
                w.nm,
                "lvs",
                Some(template.replacen("w=1000n", "w=2000n", 1))
            )
            .unwrap()
            .entries
            .iter()
            .any(|e| e.message == "LVS · mismatch")
        );
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            fs::write(PathBuf::from(dir).join("INV-repaired.gds"), fixed).unwrap();
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires local KLayout and SG13G2 PDK"]
fn reusable_gate_checks() {
    let mut failed = vec![];
    for key in mask_cells::GATES {
        for suffix in ["", "_FILL"] {
            let cell = format!("{key}{suffix}");
            let mut w = Workspace::new_mask().unwrap();
            w.accept_mask_form(MaskAction::Place(format!("CMOS · {cell}")))
                .unwrap();
            w.click((0., 0.)).unwrap();
            w.switch_cell(cell.clone()).unwrap();
            let cdl = mask_cells::reference(&cell, key);
            assert_eq!(w.template().unwrap(), cdl);
            let bytes=engine::encode_layout(&[],&json!({"cells":[{"name":cell,"shapes":w.local(&cell).unwrap()}],"editor_date":w.data["editor_date"]})).unwrap();
            let reopened =
                Workspace::from_bytes(format!("{cell}.gds"), bytes.clone(), true).unwrap();
            assert_eq!(reopened.template().unwrap(), cdl);
            if !suffix.is_empty() {
                crate::tests::fixture(&format!("{cell}.gds"), &bytes);
                crate::tests::fixture(&format!("{cell}.cdl"), cdl.as_bytes());
            }
            for stage in ["lvs", "drc"] {
                let report =
                    external(bytes.clone(), cell.clone(), w.nm, stage, Some(cdl.clone())).unwrap();
                for item in report.entries.iter().take(30) {
                    println!("{cell} {:?} {}", item.level, item.message);
                }
                let required: &[&str] = if stage == "lvs" {
                    &["LVS · match"]
                } else {
                    &[
                        "drc/ihp-sg13g2.drc · 0",
                        "drc/rule_decks/sg13g2_maximal.drc · 0",
                        "drc/rule_decks/antenna.drc · 0",
                        "drc/rule_decks/density.drc · 0",
                    ]
                };
                for &message in required {
                    if suffix.is_empty() && message.contains("density") {
                        continue;
                    }
                    if !report
                        .entries
                        .iter()
                        .any(|e| e.level == Good && e.message == message)
                    {
                        failed.push((cell.clone(), message));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
