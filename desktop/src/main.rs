mod acquisition;
mod board;
mod boards;
mod breadboard;
mod catalog;
mod dialogs;
mod document;
mod home;
mod inspector;
mod keypad;
mod live;
mod logic;
mod logo;
#[cfg(target_os = "macos")]
mod mac;
mod number_input;
mod panels;
mod pcb3d_window;
mod pcb_model_window;
mod physical;
mod plugin_library;
mod preferences;
#[cfg(target_os = "macos")]
mod print_doc;
mod probe_plot;
mod probes;
mod project;
mod selection;
mod sensors;
mod sim;
mod spice_exchange;
mod tabs;
#[cfg(test)]
mod tests;
#[cfg(target_os = "macos")]
mod torii;
mod touch;
mod ui;
mod workspaces;

use board::Viewport;
use document::*;
use iced::{Color, Element, Length::Fill, Subscription, Task, Theme, keyboard, window};
use serde_json::{Value, json};
use sim::{Analysis, Reading, Report};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
};
const fn rgb(n: u32) -> Color {
    Color::from_rgb(
        ((n >> 16) & 255) as f32 / 255.,
        ((n >> 8) & 255) as f32 / 255.,
        (n & 255) as f32 / 255.,
    )
}
const INK: Color = rgb(0x101010);
const PANEL: Color = rgb(0x1d1d1d);
const WHITE: Color = rgb(0xf5f5f5);
const MUTED: Color = rgb(0xa0a0a0);
const MINT: Color = rgb(0xbdbdbd);
const BLUE: Color = rgb(0x1976d2);
const PART: Color = rgb(0xd6d6d6);
const WIRE: Color = rgb(0xbdbdbd);
const BODY: Color = rgb(0x222222);
const EDGE: Color = rgb(0x353535);
const RED: Color = rgb(0xff8989);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Pan,
    Wire,
    Probe(probes::Quantity),
    Place(&'static str),
    Repeat,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Selection {
    Part(usize),
    Wire(usize),
}
#[derive(Debug, Clone)]
enum Msg {
    Show(dialogs::Kind),
    Dialog(dialogs::Event),
    PickerKey(window::Id, dialogs::picker::Key),
    Ready(window::Id),
    WindowClose(window::Id),
    WindowShortcut(window::Id, Box<Msg>),
    WindowFile(window::Id, PathBuf),
    WindowTabRelease(window::Id),
    Pcb3dReady(window::Id),
    Pcb3d(window::Id, physical::View3dAction),
    Pcb3dRefresh(window::Id),
    PcbModelReady(window::Id),
    PcbModel(window::Id, physical::ModelAction),
    PcbModelCamera(window::Id, physical::View3dAction),
    PcbModelPicked(window::Id, u64, Option<PathBuf>),
    Focus(window::Id),
    #[cfg(target_os = "macos")]
    Command(&'static str, usize),
    #[cfg(target_os = "macos")]
    ScrollPad(Pt, Option<iced::Rectangle>),
    #[cfg(target_os = "macos")]
    Magnify(f64, iced::Point, Option<iced::Rectangle>),
    Home,
    TouchMode,
    TouchInspector,
    Resume,
    WorkspaceSelect(workspaces::Kind),
    WorkspaceClose(workspaces::Kind),
    Schematic,
    Pcb,
    Footprint(usize, String),
    Generate,
    SaveAs,
    Copy,
    Cut,
    Paste,
    Clear,
    Clock,
    RotateLeft,
    FlipX,
    FlipY,
    Activate(usize),
    Context(usize, f32, f32),
    Properties,
    Panel(window::Id, panels::Event),
    LinkedPcb,
    BuildPcb,
    NewMask,
    Physical(physical::Event),
    Menu(&'static str, f32, f32),
    Dismiss,
    Advanced,
    Preferences,
    Preference(preferences::Event),
    Settings,
    Toggle,
    Language,
    Scale(String),
    ApplyScale,
    Refresh,
    New,
    Open,
    Save,
    Close,
    File(PathBuf),
    Example(&'static str),
    Undo,
    Redo,
    Tab(tabs::Action),
    #[cfg(target_os = "macos")]
    Torii(bool),
    #[cfg(target_os = "macos")]
    ToriiRequest(torii::Call),
    AddSheet,
    Tool(Tool),
    Select(Option<Selection>),
    Place(&'static str, Pt),
    Move(usize, Pt),
    MoveWire(usize, Pt),
    Vertex(usize, Pt),
    Rotate,
    Connect(Pt, bool),
    Delete,
    Duplicate,
    Zoom(f64, Option<Pt>),
    Pan(Pt),
    SelectAll,
    Group(Vec<Selection>),
    Arrange(&'static str),
    Hotkey(String),
    KeyDown(window::Id, String, String),
    KeyUp(window::Id, String),
    ReleaseKeys(window::Id),
    KeypadClick(usize, usize),
    KeypadEnd(String, usize, u64),
    Fit,
    FitContents,
    SnapGrid,
    ToggleView(&'static str),
    Inspector(inspector::Event),
    Set(&'static str, Value),
    Slide(&'static str, f64),
    Release,
    Probe(String),
    TestPoint(probes::Edit),
    ProbePlot(probe_plot::Action),
    Breadboard(breadboard::Action),
    Filter(String),
    Shelf(ui::shelf::Action),
    Run(Analysis),
    Result(u64, Result<Arc<Report>, String>),
    Sample(usize),
    Time(String),
    Frequency(String),
    SweepStart(String),
    SweepEnd(String),
    Phase(bool),
    ChannelB(bool),
    Export,
    SpiceExchange(bool),
    #[cfg(target_os = "macos")]
    SchematicPrint(bool),
    Frame,
    Shot(window::Screenshot),
}
type Snapshot = (Arc<Value>, usize);
struct App {
    #[cfg(target_os = "macos")]
    torii: Option<torii::Bridge>,
    dialog: Option<dialogs::Dialog>,
    tabs: tabs::Tabs,
    initial_panel: Option<String>,
    main_window: Option<window::Id>,
    focused: Option<window::Id>,
    panels: Vec<panels::Panel>,
    home: bool,
    started: bool,
    rtl_route: bool,
    pcb_setup: Option<Value>,
    recent: Vec<PathBuf>,
    group: Vec<Selection>,
    clipboard: Option<Value>,
    copy_path: Option<PathBuf>,
    physical: Option<physical::Workspace>,
    pcb3d: Option<pcb3d_window::Detached>,
    pcb_model: Option<pcb_model_window::Detached>,
    workspaces: workspaces::State,
    menu: Option<(&'static str, f32, f32)>,
    advanced: bool,
    touch_mode: bool,
    touch_inspector: bool,
    inspector: inspector::State,
    preferences: bool,
    settings_window: Option<window::Id>,
    appearance: preferences::Preferences,
    settings: bool,
    english: bool,
    scale_field: String,
    doc: Arc<Value>,
    saved: Arc<Value>,
    title: String,
    idx: usize,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    sliding: bool,
    tool: Tool,
    block: Value,
    manual: Option<Box<logic::Digital>>,
    avr_levels: Vec<(usize, bool)>,
    header_levels: Option<dialogs::HeaderLevels>,
    keypad: keypad::State,
    table: dialogs::analyzer::Table,
    anchor: Option<Pt>,
    selected: Option<Selection>,
    viewport: Viewport,
    report: Option<Arc<Report>>,
    probe_plot: probe_plot::State,
    bench: Option<breadboard::Bench>,
    live: Option<live::Live>,
    sample: usize,
    revision: u64,
    busy: bool,
    paused: bool,
    // None follows the timebase and sources of the current schematic.
    requested: Option<Analysis>,
    refresh_analysis: bool,
    filter: String,
    shelf: ui::shelf::State,
    frequency: String,
    sweep_start: String,
    sweep_end: String,
    phase: bool,
    channel_b: bool,
    time: String,
    notice: String,
    error: bool,
    capture: Option<PathBuf>,
    frames: usize,
}
const EXAMPLES: &[(&str, &str, &[u8])] = &[
    (
        "light-divider",
        "Divisor de luz",
        include_bytes!("../../examples/light-divider.csin"),
    ),
    (
        "light-cycle",
        "Ciclo de luz",
        include_bytes!("../../examples/light-cycle.csin"),
    ),
    (
        "thermal-ptc",
        "Autocalentamiento",
        include_bytes!("../../examples/thermal-ptc.csin"),
    ),
    (
        "led-dc",
        "LED en continua",
        include_bytes!("../../examples/led-dc.csin"),
    ),
    (
        "bjt-fixed-bias",
        "Polarización NPN",
        include_bytes!("../../examples/bjt-fixed-bias.csin"),
    ),
    (
        "logic-gates",
        "Puertas lógicas",
        include_bytes!("../../examples/logic-gates.csin"),
    ),
    (
        "mux-clock",
        "Multiplexor",
        include_bytes!("../../examples/mux-clock.csin"),
    ),
    (
        "binary-counter",
        "Contador binario",
        include_bytes!("../../examples/binary-counter.csin"),
    ),
    (
        "active-filters",
        "Filtros activos",
        include_bytes!("../../examples/active-filters.csin"),
    ),
    (
        "power-factor",
        "Factor de potencia",
        include_bytes!("../../examples/power-factor.csin"),
    ),
    (
        "subcircuit",
        "Subcircuito",
        include_bytes!("../../examples/subcircuit.csin"),
    ),
    (
        "sheets-net-labels",
        "Etiquetas entre hojas",
        include_bytes!("../../examples/sheets-net-labels.csin"),
    ),
    (
        "555-astable",
        "555 astable",
        include_bytes!("../../examples/555-astable.csin"),
    ),
    (
        "led-dimmer",
        "Regulador LED",
        include_bytes!("../../examples/led-dimmer.csin"),
    ),
    (
        "multimeter-dc",
        "Multímetro CC",
        include_bytes!("../../examples/multimeter-dc.csin"),
    ),
    (
        "transformer",
        "Transformador",
        include_bytes!("../../examples/transformer.csin"),
    ),
];

fn set_property(c: &mut Value, key: &str, v: Value) {
    if let Some(k) = key.strip_prefix("drive.") {
        if !c["sensor_drive"].is_object() {
            c["sensor_drive"] = json!({});
        }
        if k == "mode" {
            c["sensor_drive"]["manual"] = json!(false);
        }
        c["sensor_drive"][k] = v;
        return;
    }
    if key == "light_full_scale" && kind(c) == "LDR" {
        let full = sensors::range(c).unwrap().1;
        c["value"] = json!(value(c) / full * v.as_f64().unwrap_or(full));
    }
    if matches!(key, "value" | "light_full_scale")
        && sensors::is_generic(kind(c))
        && matches!(
            string(&c["sensor_drive"], "mode"),
            "ramp" | "cycle" | "step"
        )
    {
        c["sensor_drive"]["manual"] = json!(true);
    }
    c[key] = v;
}
impl App {
    fn new() -> Self {
        let doc = Arc::new(empty());
        let english = preferences::folder()
            .and_then(|dir| {
                std::fs::read(dir.join("language-desktop.json"))
                    .or_else(|_| std::fs::read(dir.join("config.json")))
                    .ok()
            })
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_none_or(|cfg| cfg["language"] != "es");
        Self {
            #[cfg(target_os = "macos")]
            torii: None,
            dialog: None,
            tabs: Default::default(),
            initial_panel: None,
            main_window: None,
            focused: None,
            panels: vec![],
            home: true,
            started: false,
            rtl_route: false,
            pcb_setup: None,
            recent: home::recent(),
            group: vec![],
            clipboard: None,
            copy_path: None,
            physical: None,
            pcb3d: None,
            pcb_model: None,
            workspaces: Default::default(),
            menu: None,
            advanced: false,
            touch_mode: touch::load(preferences::folder().as_deref()),
            touch_inspector: false,
            inspector: Default::default(),
            preferences: false,
            settings_window: None,
            appearance: preferences::Preferences::new(),
            settings: false,
            english,
            scale_field: "100".into(),
            saved: doc.clone(),
            viewport: Viewport::fit(sheet(&doc, 0)),
            doc,
            title: "Untitled.csin".into(),
            idx: 0,
            undo: VecDeque::new(),
            redo: vec![],
            sliding: false,
            tool: Tool::Select,
            block: Value::Null,
            manual: None,
            avr_levels: vec![],
            header_levels: None,
            keypad: Default::default(),
            table: Default::default(),
            anchor: None,
            selected: None,
            report: None,
            probe_plot: Default::default(),
            bench: None,
            live: None,
            sample: 0,
            revision: 0,
            busy: false,
            paused: true,
            requested: Some(Analysis::Dc),
            refresh_analysis: false,
            filter: String::new(),
            shelf: Default::default(),
            frequency: "60".into(),
            sweep_start: "10".into(),
            sweep_end: "100k".into(),
            phase: false,
            channel_b: false,
            time: "2".into(),
            notice: String::new(),
            error: false,
            capture: None,
            frames: 0,
        }
    }
    fn sheet(&self) -> &Value {
        sheet(&self.doc, self.idx)
    }
    fn placement(&self, k: &str, p: Pt) -> Value {
        if boards::TYPES.contains(&k) {
            boards::make(self.sheet(), k, p)
        } else if k == "SUBCKT" {
            project::instance(self.sheet(), &self.block, p)
        } else {
            catalog::create(self.sheet(), k, p)
        }
    }
    fn edit(&mut self) -> &mut Value {
        sheet_mut(Arc::make_mut(&mut self.doc), self.idx)
    }
    fn selected(&self) -> Option<usize> {
        if let Some(Selection::Part(i)) = self.selected {
            Some(i)
        } else {
            None
        }
    }
    fn meter_display(&self, i: usize, precise: bool) -> Option<String> {
        let c = parts(self.sheet()).get(i)?;
        let r = self.report.as_deref()?;
        let unit = match string(c, "meter_quantity") {
            "OHM" => "Ω",
            "A" => "A",
            _ => "V",
        };
        if unit == "Ω" && !r.rows.first()?.get(i)?.has_difference() {
            return Some("OL".into());
        }
        r.meter_value(c, i, self.sample)
            .filter(|x| x.is_finite())
            .map(|x| {
                let x = if x.abs() < 1e-12 { 0. } else { x };
                if precise {
                    panels::meter_text(x, unit)
                } else {
                    si(x, unit)
                }
            })
    }
    fn reading(&self, i: usize) -> Option<&Reading> {
        self.report.as_ref()?.rows.get(self.sample)?.get(i)
    }
    fn dirty(&self) -> bool {
        !Arc::ptr_eq(&self.doc, &self.saved)
    }
    fn window_theme(&self, id: window::Id) -> Theme {
        if Some(id) == self.settings_window
            || Some(id) == self.main_window
            || self.pcb3d_window() == Some(id)
            || self.pcb_model_window() == Some(id)
            || self
                .dialog
                .as_ref()
                .is_some_and(|d| d.id == id && d.is_mask())
        {
            return self.appearance.scheme().theme(true);
        }
        // Separate instrument windows retain their original appearance.
        preferences::ui_theme(
            "NODALAB".into(),
            iced::theme::Palette {
                background: INK,
                text: WHITE,
                primary: BLUE,
                success: MINT,
                danger: RED,
            },
            [rgb(0x161616), BODY, EDGE, MUTED],
        )
    }
    fn title(&self, id: window::Id) -> String {
        if let Some(title) = self.pcb_model_title(id) {
            return title;
        }
        if let Some(title) = self.pcb3d_title(id) {
            return title;
        }
        if Some(id) == self.settings_window {
            return self.tr("Settings", "Ajustes").into();
        }
        if self.hardware_owner(id).is_some() {
            return self
                .tr("Hardware — Oscilloscope", "Hardware — Osciloscopio")
                .into();
        }
        if let Some(d) = self.dialog.as_ref().filter(|d| d.id == id) {
            return d.title(self);
        }
        if let Some(p) = self.panels.iter().find(|p| p.id == id) {
            return p.title(self);
        }
        if self.home {
            return "NODALAB".into();
        }
        if self.pcb_setup.is_some() {
            return "PCB   ·   NODALAB".into();
        }
        if let Some(w) = &self.physical {
            return format!(
                "{}{}   ·   NODALAB",
                if w.dirty() { "* " } else { "" },
                w.title
            );
        }
        format!(
            "{}{}   ·   NODALAB",
            if self.dirty() { "* " } else { "" },
            self.title
        )
    }
    fn notice(&mut self, msg: impl Into<String>) {
        self.notice = msg.into();
        self.error = false;
    }
    fn fail(&mut self, msg: impl Into<String>) {
        self.notice = msg.into();
        self.error = true;
    }
    fn invalidate(&mut self) {
        self.keypad.clear();
        self.manual = None;
        self.live = None;
        self.reset_acquisition();
        self.reset_results();
    }
    fn reset_results(&mut self) {
        self.probe_plot.clear_capture();
        self.revision += 1;
        self.busy = false;
        self.refresh_analysis = false;
        self.report = None;
        self.sample = 0;
    }
    fn save_history(&mut self) {
        self.undo.push_back((self.doc.clone(), self.idx));
        self.redo.clear();
        if self.undo.len() > 64 {
            self.undo.pop_front();
        }
        self.sliding = false;
    }
    fn checkpoint(&mut self) {
        self.save_history();
        self.reset_results();
    }
    fn select(&mut self, sel: Option<Selection>) {
        if self.selected != sel {
            self.advanced = false;
        }
        self.group.clear();
        self.inspector.change_selection();
        self.selected = sel;
        self.sliding = false;
        self.scale_field = self
            .selected()
            .map(|i| {
                sensors::range(&parts(self.sheet())[i])
                    .map_or(100., |r| r.1)
                    .to_string()
            })
            .unwrap_or_default();
    }
    fn operating_point(&mut self) -> Result<Arc<Report>, String> {
        let doc = self.simulation_doc();
        let s = keypad::connect(project::prepare(&doc, self.idx)?, &self.keypad.contacts())?;
        let prev = self.manual.take();
        if logic::standalone(parts(&s)) {
            let mut d = logic::Digital::new(parts(&s), nets(&s)?.1, Analysis::Dc)?;
            if let Some(mut old) = prev {
                d.resume(&mut old);
            }
            let report = d.advance()?;
            self.manual = Some(Box::new(d));
            return Ok(Arc::new(report));
        }
        sim::run(&s, Analysis::Dc).map(Arc::new)
    }
    fn refresh_simulation(&mut self) {
        self.reset_results();
        if self.paused {
            self.manual = None;
            self.live = None;
            self.reset_acquisition();
            self.notice(self.tr("Simulation stopped", "Simulación detenida"));
            return;
        }
        if parts(self.sheet()).is_empty() {
            self.live = None;
            self.notice("Elige un componente para empezar");
            return;
        }
        if self
            .requested
            .unwrap_or_else(|| project::automatic(&self.doc, self.idx))
            != Analysis::Dc
        {
            self.refresh_analysis = true;
            return;
        }
        self.live = None;
        let result = self.operating_point();
        self.accept(result);
    }
    fn launch(&mut self, requested: Option<Analysis>) -> Task<Msg> {
        self.requested = requested;
        let mode = requested.unwrap_or_else(|| project::automatic(&self.doc, self.idx));
        self.reset_results();
        self.paused = false;
        self.busy = true;
        self.notice(self.tr("Running…", "Calculando…"));
        self.manual = None;
        if mode == Analysis::Dc
            && parts(self.sheet()).iter().any(|c| {
                logic::digital(kind(c))
                    || matches!(kind(c), "SUBCKT" | "NET_LABEL_IN" | "NET_LABEL_OUT")
            })
        {
            self.live = None;
            let result = self.operating_point();
            self.accept(result);
            if let Some(target) = self.initial_panel.take() {
                return self.open_requested_panel(&target);
            }
            return Task::none();
        }
        if requested.is_none() && matches!(mode, Analysis::Transient(_)) {
            return self.start_live(mode);
        }
        self.live = None;
        let doc = self.simulation_doc();
        let i = self.idx;
        let rev = self.revision;
        let contacts = self.keypad.contacts();
        Task::perform(
            async move {
                let s = keypad::connect(project::prepare(&doc, i)?, &contacts)?;
                sim::run(&s, mode).map(Arc::new)
            },
            move |r| Msg::Result(rev, r),
        )
    }
    fn accept(&mut self, result: Result<Arc<Report>, String>) {
        self.busy = false;
        match result {
            Ok(r) => {
                self.sample = r.rows.len() - 1;
                self.notice(match r.mode {
                    Analysis::Dc if r.rows[0][0].logic => {
                        self.tr("Logic levels", "Niveles lógicos").into()
                    }
                    Analysis::Dc => self
                        .tr("DC operating point", "Punto de operación CC")
                        .to_owned(),
                    Analysis::Ac(f) => {
                        format!("{}  ·  {}  ·  RMS", self.tr("AC", "CA"), si(f, "Hz"))
                    }
                    Analysis::Sweep(a, b) => format!(
                        "{} · {} – {} · {} {}",
                        self.tr("AC sweep", "Barrido CA"),
                        si(a, "Hz"),
                        si(b, "Hz"),
                        r.rows.len(),
                        self.tr("samples", "muestras")
                    ),
                    Analysis::Transient(_) if self.live.is_some() => format!(
                        "{}  ·  t = {}  ·  {} {}",
                        self.tr("Live", "En vivo"),
                        si(r.time_at(self.sample), "s"),
                        r.rows.len(),
                        self.tr("samples", "muestras")
                    ),
                    Analysis::Transient(d) => format!(
                        "{}  ·  {}  ·  {} {}",
                        self.tr("Transient", "Transitorio"),
                        si(d, "s"),
                        r.rows.len(),
                        self.tr("samples", "muestras")
                    ),
                });
                self.report = Some(r);
            }
            Err(e) => {
                self.paused = true;
                self.live = None;
                self.report = None;
                self.fail(e);
            }
        }
    }
    fn reset(&mut self) {
        self.shelf.reset_sheet();
        self.bench = None;
        self.probe_plot = Default::default();
        self.keypad.clear();
        self.settings = false;
        self.advanced = false;
        self.select(None);
        self.tool = Tool::Select;
        self.anchor = None;
        self.viewport = Viewport::initial(self.sheet());
        self.frequency = parts(self.sheet())
            .iter()
            .find(|c| matches!(kind(c), "VAC" | "FGEN"))
            .map(|c| num(c, "frequency", 60.).to_string())
            .unwrap_or("60".into());
        self.time = if parts(self.sheet())
            .iter()
            .any(|c| sensors::range(c).is_some() || kind(c) == "CLK")
        {
            "2"
        } else {
            "20m"
        }
        .into();
        self.refresh_simulation();
    }
    fn append_sheet(&mut self, s: Value) {
        self.remember_sheet_view();
        self.checkpoint();
        if !self.doc["sheets"].is_array() {
            let mut root = empty();
            root["sheets"][0] = self.doc.as_ref().clone();
            self.doc = Arc::new(root);
        }
        self.idx = list(&self.doc, "sheets").len();
        Arc::make_mut(&mut self.doc)["sheets"]
            .as_array_mut()
            .unwrap()
            .push(s);
        self.paused = true;
        self.reset();
    }
    fn load(&mut self, doc: Value, title: String) {
        self.select_workspace(workspaces::Kind::Schematic);
        self.reset_schematic(doc, title);
    }
    fn reset_schematic(&mut self, doc: Value, title: String) {
        self.rtl_route = false;
        self.copy_path = None;
        self.paused = true;
        self.doc = Arc::new(doc);
        self.table = Default::default();
        self.tabs = Default::default();
        self.saved = self.doc.clone();
        self.idx = 0;
        self.title = title;
        self.undo.clear();
        self.redo.clear();
        self.reset();
    }
    fn save(&mut self, as_copy: bool) {
        if !as_copy && let Some(path) = self.copy_path.clone() {
            match serde_json::to_vec_pretty(self.doc.as_ref())
                .map_err(|e| e.to_string())
                .and_then(|bytes| atomic_write(&path, &bytes))
            {
                Ok(()) => {
                    self.saved = self.doc.clone();
                    self.notice(format!("Guardado en {}", path.display()));
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        let stem = Path::new(&self.title)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        if let Some(mut path) = rfd::FileDialog::new()
            .add_filter("Esquema NODALAB", &["csin"])
            .set_file_name(format!("{stem}-rust.csin"))
            .save_file()
        {
            if path.extension().is_none() {
                path.set_extension("csin");
                if path.exists() {
                    self.fail("La copia ya existe. Elige otro nombre");
                    return;
                }
            }
            match serde_json::to_vec_pretty(self.doc.as_ref())
                .map_err(|e| e.to_string())
                .and_then(|b| atomic_write(&path, &b))
            {
                Ok(()) => {
                    self.title = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.copy_path = Some(path.clone());
                    self.remember(&path);
                    self.saved = self.doc.clone();
                    self.notice(format!("Guardado en {}", path.display()));
                }
                Err(e) => self.fail(e),
            }
        }
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        if let Msg::Physical(physical::Event::Eda(ref a)) = msg
            && a.background()
        {
            if let Some(w) = self.physical_editor_mut(workspaces::Kind::Silicon)
                && let Msg::Physical(physical::Event::Eda(event)) = msg
            {
                return w.eda_event(event);
            }
            return Task::none();
        }
        // Deliver asynchronous verification to the original workspace even when hidden.
        if let Msg::Physical(physical::Event::Verify(physical::VerifyAction::Done(..))) = &msg {
            if let Some(w) = self.physical_editor_mut(workspaces::Kind::Silicon)
                && let Msg::Physical(e) = msg
            {
                w.event(e);
            }
            return Task::none();
        }
        let original = self.saved.clone();
        #[cfg(target_os = "macos")]
        let previous_menu = self.menu_state();
        let prev = (
            self.home,
            self.physical.as_ref().map(|w| w.mask),
            self.pcb_setup.is_some(),
        );
        let watch = self.bench.is_some() && !matches!(msg, Msg::Breadboard(_));
        let previous = watch.then(|| self.doc.clone());
        if matches!(msg, Msg::Tool(_) | Msg::Dismiss | Msg::Show(_))
            && let Some(b) = self.bench.as_mut()
        {
            b.cancel()
        }
        let task = self.dispatch(msg);
        if let Some(old) = previous
            && !Arc::ptr_eq(&old, &self.doc)
            && let Some(mut b) = self.bench.take()
        {
            match b.refresh(self.sheet()) {
                Ok(()) => {
                    b.models_from(self);
                    self.bench = Some(b)
                }
                Err(e) => self.fail(e),
            }
        }

        let closed_pcb3d = self.close_replaced_pcb_view();
        let closed_model = self.close_replaced_model();
        let board_firmware = self.service_board_firmware();
        self.sync_gpio();
        // A newly asserted output can brown out its own rail. Consume that
        // post-load result now rather than waiting for another UART event.
        let board_after_drive = self.service_board_firmware();
        if self.live.is_some() && (self.home || self.physical.is_some() || self.pcb_setup.is_some())
        {
            self.invalidate();
            self.paused = true;
            self.notice(self.tr("Simulation stopped", "Simulación detenida"));
        }
        let now = (
            self.home,
            self.physical.as_ref().map(|w| w.mask),
            self.pcb_setup.is_some(),
        );
        #[cfg(target_os = "macos")]
        mac::update_navigation(self);
        #[cfg(target_os = "macos")]
        if self.main_window.is_some() && (prev != now || previous_menu != self.menu_state()) {
            if prev != now {
                mac::canvas(None);
            }
            mac::install(self);
        }
        let mut tasks = vec![
            task,
            board_firmware,
            board_after_drive,
            closed_pcb3d,
            closed_model,
        ];
        if let Some(w) = self.physical.as_mut()
            && w.mask
        {
            tasks.push(w.queued_checks());
        }
        if self.refresh_analysis {
            tasks.push(self.launch(self.requested));
        }
        self.panels.retain(|panel| {
            let keep = prev == now
                && (Arc::ptr_eq(&self.saved, &original) || self.copy_path.is_some())
                && panel.sheet == self.idx
                && parts(sheet(&self.doc, self.idx))
                    .get(panel.i)
                    .is_some_and(|c| name(c) == panel.name && kind(c) == panel.kind);
            if !keep {
                tasks.push(panels::dismiss(panel.id));
            }
            keep
        });
        Task::batch(tasks)
    }
    fn tracks_window(&self, id: window::Id) -> bool {
        Some(id) == self.main_window
            || Some(id) == self.settings_window
            || self.pcb3d_window() == Some(id)
            || self.pcb_model_window() == Some(id)
            || self.dialog.as_ref().is_some_and(|d| d.id == id)
            || self.panels.iter().any(|p| p.id == id)
            || self.hardware_owner(id).is_some()
    }
    fn dispatch(&mut self, msg: Msg) -> Task<Msg> {
        let msg = match msg {
            Msg::WindowClose(id) if self.pcb_model_window() == Some(id) => {
                return self.close_pcb_model_window(id);
            }
            Msg::WindowShortcut(id, key) if self.pcb_model_window() == Some(id) => {
                return if matches!(*key, Msg::Dismiss | Msg::WindowClose(_)) {
                    self.close_pcb_model_window(id)
                } else {
                    Task::none()
                };
            }
            Msg::PcbModelReady(id) => return self.pcb_model_ready(id),
            Msg::PcbModel(id, action) => return self.pcb_model_event(id, action),
            Msg::PcbModelCamera(id, action) => {
                self.pcb_model_camera_event(id, action);
                return Task::none();
            }
            Msg::PcbModelPicked(id, ticket, path) => {
                self.pcb_model_picked(id, ticket, path);
                return Task::none();
            }
            Msg::WindowClose(id) if self.pcb3d_window() == Some(id) => {
                return self.close_pcb3d_window(id);
            }
            Msg::WindowClose(id) | Msg::Focus(id) if !self.tracks_window(id) => {
                return Task::none();
            }
            Msg::WindowShortcut(id, key) if self.pcb3d_window() == Some(id) => {
                return if matches!(*key, Msg::Dismiss | Msg::WindowClose(_)) {
                    self.close_pcb3d_window(id)
                } else {
                    Task::none()
                };
            }
            Msg::WindowShortcut(id, key) => {
                return if self.tracks_window(id) {
                    self.dispatch(*key)
                } else {
                    Task::none()
                };
            }
            Msg::WindowFile(id, _) | Msg::WindowTabRelease(id) | Msg::PickerKey(id, _)
                if self.pcb3d_window() == Some(id) =>
            {
                return Task::none();
            }
            Msg::WindowFile(id, file) => {
                return if Some(id) == self.main_window {
                    self.dispatch(Msg::File(file))
                } else {
                    Task::none()
                };
            }
            Msg::WindowTabRelease(id) => {
                return if Some(id) == self.main_window {
                    self.dispatch(Msg::Tab(tabs::Action::Release))
                } else {
                    Task::none()
                };
            }
            Msg::Pcb3dReady(id) => return self.pcb3d_ready(id),
            Msg::Pcb3d(id, action) => {
                self.pcb3d_camera_event(id, action);
                return Task::none();
            }
            Msg::Pcb3dRefresh(id) => {
                self.refresh_pcb3d_window(id);
                return Task::none();
            }

            Msg::Preference(event @ preferences::Event::Installed(_)) => {
                return self.preference_event(event);
            }
            Msg::KeyDown(id, key, identity) => {
                if Some(id) == self.main_window
                    && !self.home
                    && !self.preferences
                    && self.physical.is_none()
                    && self.pcb_setup.is_none()
                    && self.dialog.is_none()
                    && !self.panels.iter().any(|p| !panels::instrument(&p.kind))
                {
                    self.menu = None;
                    return self.handle_key(&key, Some(identity));
                }
                if Some(id) != self.main_window
                    && !self
                        .panels
                        .iter()
                        .any(|p| p.id == id && p.capture_key.is_some())
                {
                    return Task::none();
                }
                Msg::Hotkey(key)
            }
            Msg::KeyUp(id, identity) => {
                if Some(id) == self.main_window && self.keypad.release(&identity) {
                    self.keypad_changed();
                }
                return Task::none();
            }
            Msg::ReleaseKeys(id) => {
                if Some(id) == self.main_window && self.keypad.clear() {
                    self.keypad_changed();
                }
                return Task::none();
            }
            Msg::KeypadEnd(name, key, token) => {
                if self.keypad.finish_pulse(name, key, token) {
                    self.keypad_changed();
                }
                return Task::none();
            }
            other => other,
        };
        if let Msg::PickerKey(window, key) = msg {
            if self
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.id == window && dialog.is_picker())
            {
                return self.picker_event(key);
            }
            if key == dialogs::picker::Key::Accept
                && self.dialog.is_none()
                && Some(window) == self.main_window
            {
                return self.dispatch(Msg::Properties);
            }
            return Task::none();
        }
        if let Msg::Preference(event @ preferences::Event::Installed(_)) = msg {
            return self.preference_event(event);
        }
        // Acquisition continues behind property sheets and analysis snapshots.
        if let Msg::Panel(id, panels::Event::HardwareReady) = msg {
            self.hardware_ready(id);
            return Task::none();
        }
        if let Some((owner, child)) = self.hardware_dialog() {
            match msg {
                Msg::Dismiss => return self.cancel_hardware(owner),
                Msg::WindowClose(w) if w == child || w == owner || Some(w) == self.main_window => {
                    return self.cancel_hardware(owner);
                }
                Msg::Panel(target, panels::Event::Hardware(cmd)) if target == owner => {
                    return self.panel_event(owner, panels::Event::Hardware(cmd));
                }
                Msg::Frame
                | Msg::Focus(_)
                | Msg::Shot(_)
                | Msg::Refresh
                | Msg::Result(..)
                | Msg::Dialog(_) => {}
                _ => return Task::none(),
            }
        }
        if let Some(d) = &self.dialog {
            let id = d.id;
            match msg {
                Msg::Dialog(event) => return self.dialog_event(event),
                Msg::Dismiss => return self.dialog_event(dialogs::Event::Cancel),
                Msg::WindowClose(w) if w == id => return self.dialog_event(dialogs::Event::Cancel),
                Msg::WindowClose(w) if Some(w) != self.main_window => return self.close_panel(w),
                Msg::Activate(i)
                    if d.is_rtl()
                        && parts(self.sheet()).get(i).is_some_and(|c| {
                            matches!(kind(c), "LOGIC_STATE" | "SPST" | "SPDT" | "SPDT3" | "DPDT")
                        }) => {}
                #[cfg(target_os = "macos")]
                Msg::ScrollPad(..) | Msg::Magnify(..) if d.is_rtl() => {}
                // The console is a separate instrument. Keep the schematic
                // controls live but do not let an open session change projects.
                Msg::Toggle | Msg::Panel(..) if d.is_serial() => {}
                #[cfg(target_os = "macos")]
                Msg::Magnify(..) | Msg::ScrollPad(..) if d.is_serial() => {}
                Msg::Activate(i)
                    if d.is_serial()
                        && parts(self.sheet()).get(i).is_some_and(|c| {
                            matches!(
                                kind(c),
                                "LOGIC_STATE"
                                    | "SPST"
                                    | "SPDT"
                                    | "SPDT3"
                                    | "DPDT"
                                    | "CLK"
                                    | "OSC"
                                    | "FGEN"
                                    | "MULTIMETER"
                            )
                        })
                        && !self.avr_levels.iter().any(|(index, _)| *index == i) => {}
                Msg::Frame if d.busy() => return Task::none(),
                Msg::Frame | Msg::Focus(_) | Msg::Shot(_) | Msg::Refresh | Msg::Result(..) => (),
                _ => return Task::none(),
            }
        }
        if let Some(panel) = self.panels.iter().find(|p| !panels::instrument(&p.kind)) {
            let id = panel.id;
            if let Some(key) = panel.capture_key {
                let v = match &msg {
                    Msg::Hotkey(s) if s == "SPACE" => Some("Space".to_owned()),
                    Msg::Hotkey(s) if s.chars().count() == 1 => Some(s.clone()),
                    Msg::Delete => Some(String::new()),
                    Msg::Dismiss => {
                        self.panels
                            .iter_mut()
                            .find(|p| p.id == id)
                            .unwrap()
                            .capture_key = None;
                        return Task::none();
                    }
                    _ => None,
                };
                if let Some(v) = v {
                    return self.panel_event(id, panels::Event::Set(key, json!(v)));
                }
            }
            match &msg {
                Msg::Panel(target, _) if *target == id => (),
                Msg::Dismiss => return self.update(Msg::WindowClose(id)),
                Msg::WindowClose(target) if Some(*target) != self.main_window => (),
                Msg::Focus(_) | Msg::Frame | Msg::Shot(_) | Msg::Refresh | Msg::Result(..) => (),
                _ => return window::gain_focus(id),
            }
        }
        if let Msg::Preference(event) = msg {
            return if self.preferences {
                self.preference_event(event)
            } else {
                Task::none()
            };
        }
        if self.preferences {
            match msg {
                Msg::Preferences | Msg::Dismiss => return self.close_preferences(),
                Msg::WindowClose(id)
                    if self.main_window == Some(id) || self.settings_window == Some(id) =>
                {
                    return self.close_preferences();
                }
                Msg::Language
                | Msg::Focus(_)
                | Msg::Refresh
                | Msg::Frame
                | Msg::Shot(_)
                | Msg::Panel(..)
                | Msg::Result(..)
                | Msg::WindowClose(_)
                | Msg::Close => (),
                #[cfg(target_os = "macos")]
                Msg::Command(..) => (),
                _ => return Task::none(),
            }
        }
        // A navigation change dismisses detached instruments. Commit valid
        // input drafts first, or keep the editor open on the invalid control.
        if self.active_workspace() == Some(workspaces::Kind::Schematic)
            && !self.panels.is_empty()
            && matches!(
                msg,
                Msg::Home
                    | Msg::Pcb
                    | Msg::NewMask
                    | Msg::LinkedPcb
                    | Msg::BuildPcb
                    | Msg::New
                    | Msg::File(_)
                    | Msg::Example(_)
                    | Msg::Close
                    | Msg::WorkspaceClose(workspaces::Kind::Schematic)
                    | Msg::WorkspaceSelect(workspaces::Kind::Pcb | workspaces::Kind::Silicon)
            )
            && let Err(id) = self.sync_instruments()
        {
            return window::gain_focus(id);
        }
        if !self.home && self.physical.as_ref().is_some_and(|w| !w.mask) {
            use physical::{Event as E, ModelAction as M, PropertiesAction as P};
            let target = match &msg {
                Msg::Physical(E::Model(M::Selected)) => Some(None),
                Msg::Hotkey(key) if key == "M" => Some(None),
                Msg::Physical(E::Model(M::Edit(i)) | E::Properties(P::ContextModel(i))) => {
                    Some(Some(*i))
                }
                Msg::Physical(E::Properties(P::EditModel)) => self
                    .physical
                    .as_ref()
                    .and_then(physical::Workspace::component_model_target)
                    .map(Some),
                _ => None,
            };
            if let Some(index) = target {
                return self.open_pcb_model_window(index);
            }
        }
        match msg {
            Msg::Physical(physical::Event::Preview3d) if !self.home => {
                return self.open_pcb3d_window();
            }
            Msg::Preferences => {
                self.preferences = true;
                self.appearance.packages = preferences::installed_packages();
                self.menu = None;
                let (id, task) = panels::form_window(560., 520.);
                self.settings_window = Some(id);
                return task;
            }
            Msg::Ready(id) => {
                self.main_window = Some(id);
                let mut tasks = vec![Task::none()];
                #[cfg(target_os = "macos")]
                {
                    mac::install(self);
                    tasks.push(mac::attach(id));
                }
                if self.requested.is_none() && !self.paused {
                    tasks.push(self.launch(None));
                }
                if !self.busy
                    && let Some(target) = self.initial_panel.take()
                {
                    tasks.push(self.open_requested_panel(&target));
                }
                return Task::batch(tasks);
            }
            Msg::WindowClose(id) => {
                if Some(id) == self.main_window {
                    return self.update(Msg::Close);
                }
                return self.close_panel(id);
            }
            Msg::Focus(id) => {
                self.focused = Some(id);
                return Task::none();
            }
            Msg::Panel(id, event) => return self.panel_event(id, event),
            #[cfg(target_os = "macos")]
            Msg::Command(group, index) => {
                if let Some((_, action)) = self.menu_items(group).into_iter().nth(index) {
                    return self.update(action);
                }
                return Task::none();
            }
            #[cfg(target_os = "macos")]
            Msg::ScrollPad((x, y), bounds) => {
                if self.home || self.menu.is_some() || self.pcb_setup.is_some() {
                    return Task::none();
                }
                if let Some(b) = bounds {
                    if self.physical.as_ref().is_some_and(|w| w.viewing_3d()) {
                        // Ignore stale 2D navigation queued before the 3D view opened.
                        return Task::none();
                    }
                    let v = self.physical.as_ref().map_or(self.viewport, |w| w.viewport);
                    if self.physical.is_none() && self.bench.is_some() {
                        return self
                            .update(Msg::Breadboard(breadboard::Action::Pan(x as f32, y as f32)));
                    }
                    let scale = v.map(b).scale;
                    let pan = (-x / scale, -y / scale);
                    return self.update(if self.physical.is_some() {
                        Msg::Physical(physical::Event::Pan(pan))
                    } else {
                        Msg::Pan(pan)
                    });
                }
                return Task::none();
            }
            #[cfg(target_os = "macos")]
            Msg::Magnify(delta, p, bounds) => {
                if self.home || self.menu.is_some() || self.pcb_setup.is_some() {
                    return Task::none();
                }
                if let Some(b) = bounds.filter(|b| b.contains(p)) {
                    if self.physical.as_ref().is_some_and(|w| w.viewing_3d()) {
                        return Task::none();
                    }
                    let v = self.physical.as_ref().map_or(self.viewport, |w| w.viewport);
                    if self.physical.is_none() && self.bench.is_some() {
                        return self.update(Msg::Breadboard(breadboard::Action::Zoom(
                            delta.clamp(-1., 1.).exp() as f32,
                            p - b.center(),
                        )));
                    }
                    let pivot = v.map(b).world(iced::Point::new(p.x - b.x, p.y - b.y));
                    return self.update(Msg::Zoom(delta.clamp(-1., 1.).exp(), Some(pivot)));
                }
                return Task::none();
            }
            Msg::Show(dialogs::Kind::Rtl)
                if self.home || self.physical.as_ref().is_some_and(|w| w.mask) =>
            {
                self.select_workspace(workspaces::Kind::Schematic);
                // Enter stepping mode without launching an analysis or replacing
                // the schematic. Discard any still-running analysis callbacks.
                if self.live.is_some() || self.busy {
                    self.invalidate();
                }
                self.paused = true;
                self.rtl_route = true;
                return self.open_dialog(dialogs::Kind::Rtl);
            }
            Msg::Home => {
                self.settings = false;
                self.home = true;
                self.menu = None;
                return Task::none();
            }
            Msg::Resume => {
                self.select_workspace(self.current_workspace());
                return Task::none();
            }
            Msg::Schematic
            | Msg::Physical(physical::Event::Back)
            | Msg::Pcb
            | Msg::NewMask
            | Msg::WorkspaceSelect(_) => {
                use workspaces::Kind::*;
                let target = match msg {
                    Msg::WorkspaceSelect(kind) => kind,
                    Msg::Pcb => Pcb,
                    Msg::NewMask => Silicon,
                    _ => Schematic,
                };
                self.select_workspace(target);
                return Task::none();
            }
            Msg::WorkspaceClose(kind) => {
                if self.workspace_tabs().contains(&kind)
                    && self.confirm_workspace_loss(&[kind], true)
                {
                    self.close_workspace(kind);
                }
                return Task::none();
            }
            Msg::LinkedPcb => {
                self.open_linked_pcb();
                return Task::none();
            }
            Msg::BuildPcb => {
                self.begin_pcb_setup();
                return Task::none();
            }
            Msg::Footprint(i, ref fp) => {
                if let Some(c) = self
                    .pcb_setup
                    .as_mut()
                    .and_then(|s| s["components"].get_mut(i))
                    && c["footprint_name"] != *fp
                {
                    c["footprint_name"] = json!(fp);
                    self.workspaces.setup_changed = true;
                }
                return Task::none();
            }
            Msg::Generate => {
                if let Some(s) = &self.pcb_setup {
                    match physical::Workspace::from_sheet(s, &self.workspaces.setup_title) {
                        Ok(w) => {
                            if self.confirm_workspace_loss(&[workspaces::Kind::Pcb], false) {
                                self.replace_physical(w);
                            }
                        }
                        Err(e) => self.fail(e),
                    }
                }
                return Task::none();
            }
            Msg::Dismiss if self.pcb_setup.is_some() && !self.home => {
                self.cancel_pcb_setup();
                return Task::none();
            }
            Msg::Dismiss if self.panels.iter().any(|p| Some(p.id) == self.focused) => {
                return self.update(Msg::WindowClose(self.focused.unwrap()));
            }
            _ => (),
        }
        if self.panels.iter().any(|p| Some(p.id) == self.focused)
            && matches!(
                msg,
                Msg::Delete
                    | Msg::SelectAll
                    | Msg::Arrange(_)
                    | Msg::Hotkey(_)
                    | Msg::Rotate
                    | Msg::RotateLeft
                    | Msg::FlipX
                    | Msg::FlipY
                    | Msg::Copy
                    | Msg::Cut
                    | Msg::Paste
                    | Msg::Duplicate
                    | Msg::Clear
                    | Msg::Tool(_)
                    | Msg::Properties
            )
        {
            return Task::none();
        }
        if (self.home || self.pcb_setup.is_some())
            && !matches!(
                msg,
                Msg::Open
                    | Msg::File(_)
                    | Msg::New
                    | Msg::Example(_)
                    | Msg::Close
                    | Msg::Language
                    | Msg::Settings
                    | Msg::Frame
                    | Msg::Shot(_)
                    | Msg::Result(..)
                    | Msg::Menu(..)
                    | Msg::Dismiss
            )
        {
            return Task::none();
        }

        if let Some(w) = &mut self.physical {
            use physical::{Event as E, MaskAction as A};
            let e = match msg {
                Msg::Physical(E::Eda(physical::eda::Action::Vcd(path))) if w.mask => {
                    return self.open_dialog_path(dialogs::Kind::Vcd, path);
                }
                Msg::Physical(E::Eda(a)) if w.mask => return w.eda_event(a),
                Msg::Physical(E::Verify(physical::VerifyAction::Run(stage))) if w.mask => {
                    return w.verify_task(stage);
                }
                Msg::Show(kind) if kind.is_mask() && w.mask_editor_available() => {
                    return self.open_dialog(kind);
                }
                Msg::New => {
                    let mask = w.mask;
                    let workspace = if mask {
                        workspaces::Kind::Silicon
                    } else {
                        workspaces::Kind::Pcb
                    };
                    if self.confirm_workspace_loss(&[workspace], false) {
                        match if mask {
                            physical::Workspace::new_mask()
                        } else {
                            physical::Workspace::new_pcb()
                        } {
                            Ok(blank) => self.replace_physical(blank),
                            Err(e) => self.fail(e),
                        }
                    }
                    return Task::none();
                }
                Msg::SelectAll if !w.mask => Some(E::SelectFootprints),
                Msg::Properties if !w.mask => Some(E::SelectedProperties),
                Msg::SelectAll if w.mask => Some(E::MaskEdit(A::SelectAll)),
                Msg::Delete if w.mask => Some(E::MaskEdit(A::Delete)),
                Msg::Duplicate if w.mask => Some(E::MaskEdit(A::Duplicate)),
                Msg::FlipX if w.mask => Some(E::MaskEdit(A::Mirror(true))),
                Msg::FlipY if w.mask => Some(E::MaskEdit(A::Mirror(false))),
                Msg::Hotkey(ref k) if k == "R" => Some(E::Rotate(true)),
                Msg::Hotkey(ref k) if w.mask && k == "X" => Some(E::MaskEdit(A::Mirror(true))),
                Msg::Hotkey(ref k) if w.mask && k == "Y" => Some(E::MaskEdit(A::Mirror(false))),
                Msg::Hotkey(ref k) if w.mask && k == "A" => Some(E::Mode(physical::Mode::Align)),
                Msg::Hotkey(ref k) if w.mask && k == "L" => Some(E::Guides),
                Msg::Hotkey(ref k) if !w.mask && k == "M" => {
                    Some(physical::Event::Model(physical::ModelAction::Selected))
                }
                Msg::Hotkey(ref k) if k == "F" => Some(physical::Event::Fit),
                Msg::Hotkey(ref k) if matches!(k.as_str(), "+" | "=" | "-") => Some(
                    physical::Event::Zoom(if k == "-" { 1. / 1.2 } else { 1.2 }, w.viewport.center),
                ),
                Msg::Dismiss => Some(physical::Event::Esc),
                Msg::Save | Msg::SaveAs => Some(E::Save(matches!(msg, Msg::SaveAs))),
                Msg::Zoom(f, p) => Some(physical::Event::Zoom(f, p.unwrap_or(w.viewport.center))),
                Msg::Rotate => Some(E::Rotate(true)),
                Msg::RotateLeft => Some(E::Rotate(false)),
                Msg::Undo => Some(physical::Event::Undo),
                Msg::Redo => Some(physical::Event::Redo),
                Msg::Delete if !w.mask => Some(physical::Event::Text(physical::SilkAction::Delete)),
                Msg::Fit => Some(physical::Event::Fit),
                Msg::Physical(ref e) => Some(e.clone()),
                Msg::File(_)
                | Msg::Example(_)
                | Msg::Language
                | Msg::Open
                | Msg::Close
                | Msg::Result(..)
                | Msg::Frame
                | Msg::Shot(_) => None,
                _ => return Task::none(),
            };
            if let Some(event) = e {
                if matches!(event, physical::Event::Pex(physical::PexAction::Run)) {
                    return w.run_pex();
                }
                let start = matches!(event, physical::Event::Click(_)) && w.placing_silk_text();
                w.event(event);
                return if start && !w.placing_silk_text() {
                    iced::widget::text_input::focus(physical::Workspace::silk_input_id())
                } else {
                    Task::none()
                };
            }
        }
        if !matches!(
            msg,
            Msg::Refresh
                | Msg::Menu(..)
                | Msg::Filter(_)
                | Msg::Result(..)
                | Msg::Frame
                | Msg::Shot(_)
        ) {
            self.menu = None;
        }
        match msg {
            Msg::Zoom(f, _) if self.bench.is_some() => {
                self.bread_event(breadboard::Action::Camera(0., 0., f as f32))
            }
            Msg::Fit | Msg::FitContents if self.bench.is_some() => {
                self.bread_event(breadboard::Action::Fit)
            }
            Msg::Breadboard(a) => self.bread_event(a),
            Msg::Show(kind) => return self.open_dialog(kind),
            Msg::Dialog(_) | Msg::PickerKey(..) => return Task::none(),
            Msg::Menu(key, x, y) => {
                self.filter.clear();
                self.menu = if self.menu.is_some_and(|m| m.0 == key) {
                    None
                } else {
                    Some((key, x, y))
                };
            }
            Msg::Dismiss => {
                self.menu = None;
                self.settings = false;
                self.advanced = false;
                self.tool = Tool::Select;
                self.anchor = None;
            }
            Msg::TouchMode => {
                self.set_touch_mode(!self.touch_mode, preferences::folder().as_deref());
            }
            Msg::TouchInspector if self.touch_mode => {
                self.touch_inspector = !self.touch_inspector;
                self.advanced = false;
                self.settings = false;
            }
            Msg::TouchInspector => (),
            Msg::Advanced => {
                self.advanced = !self.advanced;
                self.settings = false;
            }

            Msg::Settings => {
                self.settings = !self.settings;
                self.advanced = false;
            }
            Msg::Toggle => {
                if self.busy || self.report.is_some() {
                    self.invalidate();
                    self.paused = true;
                    self.notice(self.tr("Simulation stopped", "Simulación detenida"));
                } else {
                    return self.simulate();
                }
            }
            Msg::Language => {
                self.english = !self.english;
                if self.preferences
                    && !cfg!(test)
                    && self.capture.is_none()
                    && let Some(dir) = preferences::folder()
                {
                    let cfg = json!({"language": if self.english {"en"} else {"es"}});
                    if let Err(err) = std::fs::create_dir_all(&dir)
                        .map_err(|e| e.to_string())
                        .and_then(|_| {
                            atomic_write(
                                &dir.join("language-desktop.json"),
                                cfg.to_string().as_bytes(),
                            )
                        })
                    {
                        self.fail(err);
                    }
                }
                if let Some(report) = self.report.clone() {
                    let sample = self.sample;
                    self.accept(Ok(report));
                    self.sample = sample;
                }
            }
            Msg::Scale(s) => self.scale_field = s,
            Msg::ApplyScale => {
                if let Some(n) = parse_si(&self.scale_field).filter(|x| (0.01..=1e6).contains(x)) {
                    return self.update(Msg::Set("light_full_scale", json!(n)));
                } else {
                    self.fail("La escala de iluminación debe ser de 0.01 a 1000000 lx");
                }
            }
            Msg::Context(i, x, y) => {
                if parts(self.sheet()).get(i).is_none() {
                    return Task::none();
                }
                self.target_context(i);
                self.tool = Tool::Select;
                self.anchor = None;
                self.focused = self.main_window;
                #[cfg(target_os = "macos")]
                if self.main_window.is_some() {
                    mac::context(self);
                    return Task::none();
                }
                self.menu = Some(("context", x, y));
            }
            Msg::Activate(i) => {
                if let Some(c) = parts(self.sheet()).get(i) {
                    let k = kind(c).to_owned();
                    let v = value(c);
                    self.select(Some(Selection::Part(i)));
                    if matches!(
                        k.as_str(),
                        "LOGIC_STATE" | "CLK" | "SPST" | "SPDT" | "SPDT3" | "DPDT"
                    ) {
                        self.checkpoint();
                        let c = &mut self.edit()["components"][i];
                        if k == "CLK" {
                            c["clk_running"] = json!(false);
                        }
                        c["value"] = json!(if k == "SPDT3" {
                            if v < 0. {
                                0.
                            } else if v == 0. {
                                1.
                            } else {
                                -1.
                            }
                        } else if v == 0. {
                            1.
                        } else {
                            0.
                        });
                        self.refresh_simulation();
                    } else {
                        return self.open_panel(i);
                    }
                }
            }
            Msg::Properties => {
                if let Some(i) = self.selected() {
                    return self.open_panel(i);
                }
            }
            Msg::Clock => {
                let ids = parts(self.sheet())
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| kind(c) == "CLK")
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>();
                if !ids.is_empty() {
                    self.checkpoint();
                    for i in ids {
                        let c = &mut self.edit()["components"][i];
                        c["clk_running"] = json!(c["clk_running"] != true);
                    }
                    self.refresh_simulation();
                }
            }
            Msg::Clear => {
                self.checkpoint();
                self.edit()["components"] = json!([]);
                self.edit()["wires"] = json!([]);
                self.reset();
            }
            Msg::Copy | Msg::Cut => {
                if self.selected.is_some() {
                    self.clipboard = self.copied_items();
                    if matches!(msg, Msg::Cut) {
                        return self.update(Msg::Delete);
                    }
                }
            }
            Msg::Physical(_) | Msg::Refresh => (),
            Msg::Close => {
                if self.confirm_workspace_loss(self.workspace_tabs(), true) {
                    return iced::exit();
                }
            }
            Msg::New => {
                if self.confirm_workspace_loss(&[workspaces::Kind::Schematic], true) {
                    self.load(empty(), self.tr("Untitled.csin", "Sin título.csin").into());
                }
            }
            Msg::Example(key) => {
                if self.confirm_workspace_loss(&[workspaces::Kind::Schematic], true)
                    && let Some(e) = EXAMPLES.iter().find(|x| x.0 == key)
                {
                    self.load(parse(e.2).unwrap(), format!("{key}.csin"));
                }
            }
            Msg::Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("NODALAB", &["csin", "kpcb", "gds", "gdsii", "strm"])
                    .pick_file()
                {
                    return self.update(Msg::File(path));
                }
            }
            Msg::File(path)
                if path.extension().is_some_and(|ext| {
                    ["kpcb", "gds", "gdsii", "strm"]
                        .iter()
                        .any(|k| ext.eq_ignore_ascii_case(k))
                }) =>
            {
                match physical::Workspace::open(&path) {
                    Ok(w) => {
                        let target = workspaces::Kind::physical(w.mask);
                        if self.confirm_workspace_loss(&[target], true) {
                            self.remember(&path);
                            self.replace_physical(w);
                        }
                    }
                    Err(e) => {
                        if self.physical.is_some() {
                            rfd::MessageDialog::new()
                                .set_title("NODALAB")
                                .set_description(&e)
                                .show();
                        } else {
                            self.fail(e);
                        }
                    }
                }
            }
            Msg::File(path) => match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| parse(&b))
            {
                Ok(d) => {
                    if self.confirm_workspace_loss(&[workspaces::Kind::Schematic], true) {
                        self.remember(&path);
                        let last = list(&d, "sheets").len().saturating_sub(1);
                        self.load(
                            d,
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        );
                        self.select_sheet(last);
                    }
                }
                Err(e) => self.fail(e),
            },
            Msg::Save | Msg::SaveAs => {
                match self.sync_instruments() {
                    Err(id) => return window::gain_focus(id),
                    Ok(true) => self.refresh_simulation(),
                    Ok(false) => (),
                }
                self.save(matches!(msg, Msg::SaveAs));
            }
            Msg::Undo | Msg::Redo => {
                let prev = if matches!(msg, Msg::Undo) {
                    self.undo.pop_back()
                } else {
                    self.redo.pop()
                };
                if let Some((doc, idx)) = prev {
                    let curr = (self.doc.clone(), self.idx);
                    if matches!(msg, Msg::Undo) {
                        self.redo.push(curr);
                    } else {
                        self.undo.push_back(curr);
                    }
                    let viewport = self.viewport;
                    let count_changed =
                        list(&self.doc, "sheets").len() != list(&doc, "sheets").len();
                    let same = self.idx == idx && !count_changed;
                    let closing = count_changed
                        .then(|| Task::batch(self.panels.drain(..).map(|p| panels::dismiss(p.id))));
                    if !same {
                        self.tabs = Default::default();
                    }
                    self.doc = doc;
                    self.idx = idx;
                    let mounting = self.bench.is_some();
                    self.reset();
                    if mounting && same {
                        self.bread_event(breadboard::Action::Open);
                    }
                    if same {
                        self.viewport = viewport;
                    }
                    if let Some(task) = closing {
                        return task;
                    }
                }
            }
            Msg::Tab(event) => return self.tab_event(event),
            #[cfg(target_os = "macos")]
            Msg::Torii(enable) => return self.torii_toggle(enable),
            #[cfg(target_os = "macos")]
            Msg::ToriiRequest(call) => self.torii_request(call),
            Msg::AddSheet => {
                if let Err(id) = self.sync_instruments() {
                    return window::gain_focus(id);
                }
                let label = self.next_sheet_name();
                self.append_sheet(json!({"name":label,"components":[],"wires":[]}));
            }
            Msg::Tool(t) => {
                let navigating = t == Tool::Pan || (self.tool == Tool::Pan && t == Tool::Select);
                self.tool = t;
                self.anchor = None;
                if !navigating {
                    self.select(None);
                }
                if t == Tool::Wire {
                    self.notice(self.tr(
                        "Wire: click both ends. Hold Shift for a right angle.",
                        "Cable: haz clic en ambos extremos. Mantén Mayús para trazar un ángulo recto.",
                    ));
                }
            }
            Msg::SelectAll => self.select_everything(),
            Msg::Group(items) => self.mark(items),
            Msg::Arrange(edge) => self.arrange(edge),
            Msg::Hotkey(key) => return self.hotkey(&key),
            Msg::KeypadClick(part, key) => return self.keypad_pulse(part, key),
            Msg::KeyDown(..) | Msg::KeyUp(..) | Msg::ReleaseKeys(..) | Msg::KeypadEnd(..) => (),
            Msg::Select(sel) => self.select(sel),
            Msg::Place("TL082", p) => return self.open_dialog(dialogs::Kind::Unit(p)),
            Msg::Place(k, p) => self.insert_part(self.placement(k, p)),
            Msg::Connect(p, orthogonal) => {
                if let Some(a) = self.anchor.take() {
                    if !near(a, p) {
                        self.checkpoint();
                        self.edit()["wires"].as_array_mut().unwrap().extend(
                            board::wire_route(a, p, orthogonal)
                                .into_iter()
                                .flatten()
                                .map(|[a, b]| line(a, b)),
                        );
                        self.refresh_simulation();
                    }
                } else {
                    self.anchor = Some(p)
                }
            }
            Msg::Vertex(i, p) => self.toggle_vertex(i, p),
            Msg::MoveWire(i, delta) => {
                if self.marked(Selection::Wire(i))
                    && i < wires(self.sheet()).len()
                    && delta != (0., 0.)
                {
                    self.translate_selection(delta);
                }
            }
            Msg::Move(i, p) => {
                if i < parts(self.sheet()).len() && pos(&parts(self.sheet())[i]) != p {
                    if !self.marked(Selection::Part(i)) {
                        self.select(Some(Selection::Part(i)));
                    }
                    self.translate(i, p);
                }
            }
            Msg::Rotate | Msg::RotateLeft | Msg::FlipX | Msg::FlipY => {
                self.orient_selection(&msg);
            }
            Msg::Delete if !self.group.is_empty() => self.remove_group(),
            Msg::Delete => {
                if let Some(sel) = self.selected {
                    self.checkpoint();
                    let (k, i) = match sel {
                        Selection::Part(i) => ("components", i),
                        Selection::Wire(i) => ("wires", i),
                    };
                    self.edit()[k].as_array_mut().unwrap().remove(i);
                    self.select(None);
                    self.refresh_simulation();
                }
            }
            Msg::Duplicate | Msg::Paste => {
                let item = if matches!(msg, Msg::Paste) {
                    self.clipboard.clone()
                } else {
                    self.copied_items()
                };
                if let Some(mut c) = item {
                    if c["components"].is_array() {
                        self.paste_group(&c);
                        return Task::none();
                    }
                    if c.get("x1").is_some() {
                        let [a, b] = wire(&c);
                        self.checkpoint();
                        let lines = self.edit()["wires"].as_array_mut().unwrap();
                        let i = lines.len();
                        let mut duplicate = line((a.0 + 60., a.1 + 60.), (b.0 + 60., b.1 + 60.));
                        if let Some(points) = c.get("test_points") {
                            duplicate["test_points"] = points.clone();
                        }
                        lines.push(duplicate);
                        self.select(Some(Selection::Wire(i)));
                        self.refresh_simulation();
                        return Task::none();
                    }
                    let (x, y) = pos(&c);
                    let n = (1..)
                        .map(|j| format!("{}_{}", name(&c), j))
                        .find(|n| !parts(self.sheet()).iter().any(|c| name(c) == n))
                        .unwrap();
                    c["name"] = json!(n);
                    let offset = (1..)
                        .map(|i| 60. * i as f64)
                        .find(|d| {
                            !parts(self.sheet())
                                .iter()
                                .any(|other| near(pos(other), (x + d, y + d)))
                        })
                        .unwrap();
                    c["x"] = json!(x + offset);
                    c["y"] = json!(y + offset);
                    for j in 1..=8 {
                        let key = format!("node{j}");
                        if c.get(&key).is_some() {
                            c[key] = json!("");
                        }
                    }
                    let i = parts(self.sheet()).len();
                    self.checkpoint();
                    self.edit()["components"].as_array_mut().unwrap().push(c);
                    self.select(Some(Selection::Part(i)));
                    self.refresh_simulation();
                }
            }
            Msg::Zoom(f, p) => {
                let v = &mut self.viewport;
                let old = v.zoom;
                v.zoom = (old * f).clamp(0.1, 48.);
                if let Some((x, y)) = p {
                    v.center = (
                        x + (v.center.0 - x) * old / v.zoom,
                        y + (v.center.1 - y) * old / v.zoom,
                    );
                }
            }
            Msg::Pan((x, y)) => {
                self.viewport.center.0 += x;
                self.viewport.center.1 += y;
            }
            Msg::SnapGrid => {
                let enable = self.sheet()["snap_enabled"] == false;
                self.save_history();
                self.edit()["snap_enabled"] = json!(enable);
            }
            Msg::ToggleView(key) => {
                self.save_history();
                let show = self.sheet()[key] != true;
                self.edit()[key] = json!(show);
                if show {
                    self.edit()["paper_visible"] = json!(true);
                    self.viewport = Viewport::fit_paper(self.sheet());
                }
            }
            Msg::Fit => self.viewport = Viewport::initial(self.sheet()),
            Msg::FitContents => self.viewport = Viewport::fit(self.sheet()),
            Msg::Inspector(event) => {
                if self.inspector_event(event) {
                    // Iced focuses this (nonexistent) id by unfocusing the current
                    // input. Schematic undo therefore works immediately after Enter.
                    return iced::widget::text_input::focus("inspector-commit-focus-sink");
                }
            }
            Msg::Filter(s) => self.filter = s,
            Msg::Shelf(a) => return self.shelf_event(a),
            Msg::Time(s) => self.time = s,
            Msg::Frequency(s) => self.frequency = s,
            Msg::SweepStart(s) => self.sweep_start = s,
            Msg::SweepEnd(s) => self.sweep_end = s,
            Msg::Phase(b) => self.phase = b,
            Msg::ChannelB(b) => self.channel_b = b,
            Msg::Slide(key, v) => {
                if let Some(i) = self.selected() {
                    if !self.sliding {
                        self.checkpoint();
                        self.sliding = true;
                    }
                    let c = &mut self.edit()["components"][i];
                    set_property(c, key, json!(v));
                    if key == "value" {
                        self.inspector.clear(inspector::Field::Value);
                    }
                    self.refresh_simulation();
                }
            }
            Msg::Release => self.sliding = false,
            Msg::Set(k, v) => {
                if let Some(i) = self.selected() {
                    if k == "value"
                        && let Some((lo, hi)) = sensors::range(&parts(self.sheet())[i])
                        && v.as_f64().is_none_or(|x| x < lo || x > hi)
                    {
                        self.fail(format!(
                            "{}  {lo} – {hi}",
                            self.tr("Input range", "Rango de entrada")
                        ));
                        return Task::none();
                    }
                    self.checkpoint();
                    set_property(&mut self.edit()["components"][i], k, v);
                    self.select(Some(Selection::Part(i)));
                    self.refresh_simulation();
                }
            }
            Msg::ProbePlot(action) => return self.plot_event(action),
            Msg::TestPoint(edit) => self.edit_probe(edit),
            Msg::Probe(key) => {
                if let Some(i) = self.selected() {
                    let mut probes = list(&parts(self.sheet())[i], "probes").to_vec();
                    if probes.contains(&json!(key)) {
                        probes.retain(|v| v != &key);
                    } else {
                        probes.push(json!(key));
                    }
                    // Probe placement is undoable without interrupting an acquisition.
                    self.save_history();
                    self.edit()["components"][i]["probes"] = json!(probes);
                }
            }
            Msg::Run(mode) => {
                if let Err(id) = self.sync_instruments() {
                    return window::gain_focus(id);
                }
                self.reset_acquisition();
                return self.launch(Some(mode));
            }
            Msg::Result(rev, r) => {
                if self.revision == rev {
                    if let Ok(data) = &r {
                        self.push_spi(data);
                    }
                    self.accept(r);
                    if self.live.is_some() {
                        self.on_live_capture();
                        if self.live.is_some() && !self.refresh_analysis && !self.live_request() {
                            self.accept(Err(self
                                .tr(
                                    "Simulation worker stopped",
                                    "Se detuvo el motor de simulación",
                                )
                                .into()));
                        }
                    }
                    if let Some(target) = self.initial_panel.take() {
                        return self.open_requested_panel(&target);
                    }
                }
            }
            Msg::Sample(i) => {
                if self.report.as_ref().is_some_and(|r| i < r.rows.len()) {
                    self.sample = i
                }
            }
            #[cfg(target_os = "macos")]
            Msg::SchematicPrint(export) => self.schematic_print(export),
            Msg::SpiceExchange(importing) => {
                if let Err(error) = self.spice_exchange(importing) {
                    self.fail(error);
                }
            }
            Msg::Export => {
                if let Some(report) = &self.report
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .set_file_name("mediciones.csv")
                        .save_file()
                {
                    match atomic_write(&path, report.csv(self.sheet()).as_bytes()) {
                        Ok(()) => self.notice("Mediciones exportadas"),
                        Err(e) => self.fail(e),
                    }
                }
            }
            Msg::Frame => {
                // A live screenshot must include at least one continuation.
                if self.busy
                    || self.live.is_some() && self.report.as_ref().is_none_or(|r| r.start == 0.)
                {
                    return Task::none();
                }
                self.frames += 1;
                if self.frames == 8 {
                    return window::get_latest()
                        .and_then(window::screenshot)
                        .map(Msg::Shot);
                }
            }
            Msg::Home
            | Msg::Resume
            | Msg::WorkspaceSelect(_)
            | Msg::WorkspaceClose(_)
            | Msg::Preferences
            | Msg::Preference(..)
            | Msg::Ready(_)
            | Msg::Focus(_)
            | Msg::WindowClose(_)
            | Msg::WindowShortcut(..)
            | Msg::WindowFile(..)
            | Msg::WindowTabRelease(_)
            | Msg::Pcb3dReady(_)
            | Msg::Pcb3d(..)
            | Msg::Pcb3dRefresh(_)
            | Msg::PcbModelReady(_)
            | Msg::PcbModel(..)
            | Msg::PcbModelCamera(..)
            | Msg::PcbModelPicked(..)
            | Msg::Panel(..)
            | Msg::Schematic
            | Msg::Pcb
            | Msg::LinkedPcb
            | Msg::BuildPcb
            | Msg::Footprint(..)
            | Msg::Generate
            | Msg::NewMask => unreachable!(),
            #[cfg(target_os = "macos")]
            Msg::ScrollPad(..) | Msg::Command(..) | Msg::Magnify(..) => unreachable!(),
            Msg::Shot(s) => {
                if let Some(path) = self.capture.take() {
                    let mut png = png::Encoder::new(
                        std::fs::File::create(path).expect("PNG"),
                        s.size.width,
                        s.size.height,
                    );
                    png.set_color(png::ColorType::Rgba);
                    png.set_depth(png::BitDepth::Eight);
                    png.write_header()
                        .unwrap()
                        .write_image_data(&s.bytes)
                        .unwrap();
                    return iced::exit();
                }
            }
        }
        Task::none()
    }
    fn editor_shortcut(
        event: iced::Event,
        status: iced::event::Status,
        id: window::Id,
    ) -> Option<Msg> {
        use keyboard::{Key, key::Named};
        let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key, modifiers: m, ..
        }) = event
        else {
            return None;
        };
        if status != iced::event::Status::Ignored {
            return None;
        }
        let shortcut = match key {
            Key::Named(Named::Enter) => Some(Msg::Physical(physical::Event::MaskEdit(
                physical::MaskAction::Finish,
            ))),
            Key::Named(Named::Escape) => Some(Msg::Dismiss),
            Key::Named(Named::Delete | Named::Backspace) => Some(Msg::Delete),
            Key::Character(c) if m.command() => match c.to_lowercase().as_str() {
                "h" if m.shift() => Some(Msg::Home),
                "e" if m.shift() => Some(Msg::Schematic),
                "p" if m.shift() => Some(Msg::Pcb),
                #[cfg(target_os = "macos")]
                "p" => Some(Msg::SchematicPrint(false)),
                "i" if m.shift() => Some(Msg::NewMask),
                "s" if m.shift() => Some(Msg::SaveAs),
                "n" => Some(Msg::New),
                "i" => Some(Msg::Properties),
                "l" => Some(Msg::Clear),
                "f" => Some(Msg::Shelf(ui::shelf::Action::Focus)),
                "r" => Some(Msg::Toggle),
                "a" => Some(Msg::SelectAll),
                "c" => Some(Msg::Copy),
                "x" => Some(Msg::Cut),
                "v" => Some(Msg::Paste),
                "k" => Some(Msg::Clock),
                "t" => Some(Msg::AddSheet),
                "0" => Some(Msg::Fit),
                "," => Some(Msg::Preferences),
                "+" | "=" => Some(Msg::Rotate),
                "-" | "_" => Some(Msg::RotateLeft),
                "o" => Some(Msg::Open),
                #[cfg(not(target_os = "macos"))]
                "w" => Some(Msg::WindowClose(id)),
                "s" => Some(Msg::Save),
                "d" => Some(Msg::Duplicate),
                "e" => Some(Msg::SpiceExchange(false)),
                "z" if m.shift() => Some(Msg::Redo),
                "z" => Some(Msg::Undo),
                "y" => Some(Msg::Redo),
                _ => None,
            },
            _ => None,
        };
        shortcut.map(|action| Msg::WindowShortcut(id, Box::new(action)))
    }
    fn subscription(&self) -> Subscription<Msg> {
        let mut subscriptions = vec![
            window::close_requests().map(Msg::WindowClose),
            #[cfg(target_os = "macos")]
            Subscription::run(mac::events),
            iced::event::listen_with(Self::editor_shortcut),
            iced::event::listen_with(|e, status, id| {
                use keyboard::Event::{KeyPressed, KeyReleased};
                match &e {
                    iced::Event::Keyboard(KeyPressed {
                        key,
                        modified_key,
                        text,
                        location,
                        modifiers,
                        ..
                    }) if status == iced::event::Status::Ignored
                        && !modifiers.command()
                        && !modifiers.control()
                        && !modifiers.alt()
                        && !modifiers.logo() =>
                    {
                        if let Some(identity) = keypad::identity(key, *location) {
                            let typed = text
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_uppercase)
                                .or_else(|| keypad::key_name(modified_key))
                                .or_else(|| keypad::key_name(key))?;
                            return Some(Msg::KeyDown(id, typed, identity));
                        }
                    }
                    iced::Event::Keyboard(KeyReleased { key, location, .. }) => {
                        return keypad::identity(key, *location)
                            .map(|identity| Msg::KeyUp(id, identity));
                    }
                    iced::Event::Window(window::Event::Unfocused) => {
                        return Some(Msg::ReleaseKeys(id));
                    }
                    _ => (),
                }
                if status == iced::event::Status::Ignored
                    && matches!(
                        &e,
                        iced::Event::Keyboard(keyboard::Event::KeyPressed {
                            key: keyboard::Key::Named(keyboard::key::Named::Enter),
                            ..
                        })
                    )
                {
                    return Some(Msg::PickerKey(id, dialogs::picker::Key::Accept));
                }

                if matches!(e, iced::Event::Window(window::Event::Focused)) {
                    return Some(Msg::Focus(id));
                }
                if let iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) = e
                {
                    return Some(Msg::WindowTabRelease(id));
                }
                if let iced::Event::Window(window::Event::FileDropped(p)) = e {
                    Some(Msg::WindowFile(id, p))
                } else {
                    None
                }
            }),
        ];
        if self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.is_picker())
        {
            subscriptions.push(iced::event::listen_with(|event, status, id| {
                dialogs::picker::message(&event, status, id).filter(|message| {
                    !matches!(message, Msg::PickerKey(_, dialogs::picker::Key::Accept))
                })
            }));
        }
        if self.capture.is_some() {
            subscriptions.push(window::frames().map(|_| Msg::Frame));
        }
        Subscription::batch(subscriptions)
    }
}
fn main() -> iced::Result {
    let mut cli = std::env::args_os().skip(1);
    match cli.next().as_deref().and_then(|v| v.to_str()) {
        Some("--check-mos") => {
            if let Err(e) = nodalab_engine::desktop::cmos::check_inverter() {
                eprintln!("{e}");
                std::process::exit(1)
            }
            println!("NODALAB CMOS · NMOS + PMOS · TT SS FF SF FS TT_STAT · OK");
            return Ok(());
        }
        Some("--pex") => {
            if let Err(e) = physical::pex_cli(&cli.map(PathBuf::from).collect::<Vec<_>>()) {
                eprintln!("{e}");
                std::process::exit(1)
            }
            return Ok(());
        }
        _ => (),
    }
    #[cfg(nodalab_cpu)]
    std::hint::black_box(b"NODALAB-CPU-MACOS-V1");
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--pcb-drc")
    {
        let files: Vec<_> = std::env::args_os().skip(2).map(PathBuf::from).collect();
        let [file] = files.as_slice() else {
            eprintln!("Usage: --pcb-drc input.kpcb");
            std::process::exit(1)
        };
        if !file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kpcb"))
        {
            eprintln!("Expected a .kpcb");
            std::process::exit(1)
        }
        match physical::Workspace::open(file) {
            Ok(w) => {
                let (report, errors) = w.run_drc();
                println!("{report}");
                if errors {
                    std::process::exit(2)
                }
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
        return Ok(());
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--pcb-export")
    {
        let args = std::env::args_os()
            .skip(2)
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        if let Err(e) = physical::command_line(&args) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--schematic-pdf")
    {
        let paths: Vec<_> = std::env::args_os().skip(2).map(PathBuf::from).collect();
        let result = if let [input, output] = paths.as_slice() {
            print_doc::command_line(input, output)
        } else {
            Err("Usage: nodalab-desktop --schematic-pdf input.csin output.pdf".into())
        };
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let mut app = App::new();
    // Screenshot runs shouldn't alter the user's recent documents.
    let mut args = std::env::args_os().skip(1);
    app.capture = std::env::args_os()
        .skip_while(|s| s != "--screenshot")
        .nth(1)
        .map(PathBuf::from);
    while let Some(p) = args.next() {
        if p == "--screenshot" {
            app.capture = args.next().map(PathBuf::from);
        } else if p == "--panel" {
            app.initial_panel = args.next().map(|s| s.to_string_lossy().into_owned());
        } else if p == "--es" {
            if app.english {
                let _ = app.update(Msg::Language);
            }
        } else if p == "--sweep" {
            app.requested = Some(Analysis::Sweep(10., 100000.));
            app.accept(project::run(&app.doc, app.idx, app.requested.unwrap()).map(Arc::new));
        } else if p == "--simulate" {
            app.requested = None;
            app.paused = false;
        } else if p == "--transient" {
            app.requested = Some(Analysis::Transient(parse_si(&app.time).unwrap()));
            app.accept(
                project::run(
                    &app.doc,
                    app.idx,
                    Analysis::Transient(parse_si(&app.time).unwrap()),
                )
                .map(Arc::new),
            );
        } else if Path::new(&p).is_file() {
            let _ = app.update(Msg::File(p.into()));
        }
    }
    #[cfg(target_os = "macos")]
    mac::register_documents();
    iced::daemon(App::title, App::update, App::window_view)
        .theme(App::window_theme)
        .default_font(iced::Font::with_name("Helvetica Neue"))
        .subscription(App::subscription)
        .antialiasing(true)
        .run_with(move || {
            let (id, task) = window::open(window::Settings {
                size: iced::Size::new(1260., 790.),
                min_size: Some(iced::Size::new(940., 590.)),
                exit_on_close_request: false,
                ..Default::default()
            });
            app.main_window = Some(id);
            (app, task.map(Msg::Ready))
        })
}
