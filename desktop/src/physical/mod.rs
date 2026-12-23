//! Physical documents stay independent of the open schematic. Retain the
//! input bytes, cache display geometry, and journal only explicit additions.
mod board_move;
mod board_outline;
mod electrical;
mod exports;
mod fabrication;
mod flex;
pub use exports::Format as ExportFormat;
pub(crate) use exports::command_line;
pub use flex::Action as FlexAction;
pub(crate) mod eda;
mod layout;
mod mask_cells;
mod mask_editor;
mod mask_route;
mod mask_view;
mod verification;
pub(crate) use mask_editor::Action as MaskAction;
pub(crate) use verification::Action as VerifyAction;
mod pex;
pub(crate) use pex::{Action as PexAction, command_line as pex_cli};
mod models3d;
mod normstroke;
pub use models3d::Action as ModelAction;
pub(crate) use models3d::ModelEditor;
pub(crate) use viewer3d::{Action as View3dAction, Viewer as AssemblyViewer};
mod artwork;
mod pcb;
mod pcb_properties;
pub use artwork::Action as ArtworkAction;
pub use pcb_properties::Action as PropertiesAction;
mod pcb_text;
pub use pcb_text::Action as SilkAction;
mod pcb_colors;
mod pcb_toolbar;
mod placement;
mod replacement;
pub(crate) mod sidebar;
mod stackup;
pub use stackup::Action as StackAction;
mod board_tools;
mod drc;
mod routing;
mod rules;
pub use board_tools::{Action as BoardAction, Tool as BoardTool};
pub use rules::Action as RuleAction;
mod tracks;
mod via;
mod view;
mod viewer3d;
use super::*;
use iced::widget::canvas;
pub(crate) use models3d::import_file as import_step;
use nodalab_engine::desktop as engine;
use std::collections::{BTreeMap, HashSet};
pub(crate) use viewer3d::{Tri, cover, model_triangles};
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Inspect,
    Measure,
    Mask,
    Metal,
    Polygon,
    Path,
    Pin,
    Instance,
    Align,
    Mos(bool, i64, i64, i64),
    Track,
    Via(String),
    Silk,
    TextPlace,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Inspector {
    Nets,
    Layers,
    View,
    Checks,
    Board,
}
#[derive(Clone, Debug)]
pub enum Event {
    Inspect(Inspector),
    Net(String),
    Grid(f64),
    Isolate(bool),
    ShowValues,
    ShowNumbers,
    ShowBoard,
    Guides,
    Back,
    Export(ExportFormat, bool),
    Save(bool),
    Undo,
    Redo,
    Fit,
    Pan(Pt),
    Zoom(f64, Pt),
    Click(Pt),
    Mode(Mode),
    Esc,
    Hide(String),
    Layer(String),
    Width(String),
    Color(pcb_colors::Action),
    TrackLayer(String),
    TrackWidth(String),
    EditTrackWidth(String),
    FinishTrackWidth,
    MoveTrack(usize, Pt),
    Rotate(bool),
    SelectFootprints,
    SelectedProperties,
    MoveFootprint(usize, Pt),
    MoveBoardOutline(Pt),
    MoveWholeBoard(Pt),
    ResizeBoardOutline(board_outline::Handle, Pt),
    OutlineDimension(board_outline::Dimension, String),
    FinishOutlineDimension,
    MarqueeFootprints(Pt, Pt),
    BeginThroughVia,
    Via(via::Action),
    MoveThroughVia(usize, Pt),
    Cell(String),
    Check,
    Import,
    Invert,
    Artwork(ArtworkAction),
    Stack(StackAction),
    Rules(RuleAction),
    BoardTool(BoardAction),
    Text(SilkAction),
    Properties(PropertiesAction),
    Model(models3d::Action),
    Eda(eda::Action),
    MaskEdit(MaskAction),
    Verify(VerifyAction),
    RepairPmos,
    Pex(pex::Action),
    Preview3d,
    Close3d,
    View3d(viewer3d::Action),
}
pub struct Workspace {
    pub title: String,
    copy_path: Option<std::path::PathBuf>,
    source: Vec<u8>,
    data: Value,
    pub(super) mask: bool,
    nm: f64,
    root: String,
    base: Vec<Shape>,
    edits: Vec<Edit>,
    redo: Vec<Edit>,
    saved: Vec<Value>,
    generated_unsaved: bool,
    layers: BTreeMap<String, Color>,
    hidden: HashSet<String>,
    inspector: Inspector,
    highlight: String,
    grid: f64,
    show_numbers: bool,
    show_values: bool,
    show_board: bool,
    guides: bool,
    pours: Result<Vec<Shape>, String>,
    airwires: Option<Vec<[Pt; 2]>>,
    pub(super) viewport: Viewport,
    cache: canvas::Cache,
    cache_canvas_ink: std::cell::Cell<Option<view::CanvasInk>>,
    mode: Mode,
    anchor: Option<Pt>,
    layer: String,
    width: String,
    track_layer: String,
    track_width: String,
    trace: tracks::Tool,
    via: via::Tool,
    artwork: Option<artwork::Draft>,
    stack: Option<stackup::Dialog>,
    rules: Option<rules::Dialog>,
    shove: bool,
    board_tool: Option<board_tools::Dialog>,
    silk: Option<pcb::Ink>,
    outline_editor: board_outline::Editor,
    selection_3d: Option<usize>,
    selection_group: Vec<usize>,
    whole_selected: bool,
    rebased: Option<board_move::Rebased>,
    footprint_moves: BTreeMap<usize, Pt>,
    footprint_replacements: BTreeMap<usize, Value>,
    draft_3d: Option<models3d::Draft>,
    pcb_properties: pcb_properties::State,
    text_draft: Option<pcb_text::Draft>,
    silk_texts: Vec<pcb_text::InkText>,
    editor: mask_editor::Editor,
    checks: verification::Checks,
    eda: eda::Desk,
    pex: Option<pex::Preview>,
    viewer_3d: Option<viewer3d::Viewer>,
    color_draft: Option<pcb_colors::Draft>,
    invert: bool,
    status: String,
    error: bool,
    warning: bool,
}
struct Edit {
    json: Value,
    shapes: Vec<Shape>,
}
#[derive(Clone)]
struct Shape {
    layer: String,
    points: Vec<Pt>,
    color: Color,
    width: f64,
    filled: bool,
    label: String,
    net: String,
    bounds: [f64; 4],
    pad: bool,
    copper: u8,
    /// Exposed outer copper pigments, independent of the connectivity mask.
    copper_paint: Option<u8>,
    owner: usize,
    terminal: Option<char>,
    footprint_index: Option<usize>,
}
impl Shape {
    fn new(layer: &str, points: Vec<Pt>, color: Color, width: f64, filled: bool) -> Self {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for &(x, y) in &points {
            b[0] = b[0].min(x);
            b[1] = b[1].min(y);
            b[2] = b[2].max(x);
            b[3] = b[3].max(y);
        }
        Self {
            layer: layer.into(),
            points,
            color,
            width,
            filled,
            label: String::new(),
            net: String::new(),
            bounds: b,
            pad: false,
            copper: 0,
            copper_paint: None,
            owner: 0,
            terminal: None,
            footprint_index: None,
        }
    }
    fn contains(&self, p: Pt, margin: f64) -> bool {
        let [x, y, u, v] = self.bounds;
        if p.0 < x - margin || p.0 > u + margin || p.1 < y - margin || p.1 > v + margin {
            return false;
        }
        if self.filled {
            let mut inside = false;
            for (&a, &b) in self.points.iter().zip(self.points.iter().cycle().skip(1)) {
                if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                {
                    inside = !inside;
                }
            }
            if inside {
                return true;
            }
        }
        self.points
            .windows(2)
            .any(|l| distance(p, projection(p, [l[0], l[1]])) <= margin)
    }
}
fn points(c: &Value, key: &str) -> Result<Vec<Pt>, String> {
    list(c, key)
        .iter()
        .map(|p| {
            let x = p[0].as_f64().ok_or("Invalid coordinate")?;
            let y = p[1].as_f64().ok_or("Invalid coordinate")?;
            if x.abs() > 1e12 || y.abs() > 1e12 {
                return Err("Coordinate outside viewer range".into());
            }
            Ok((x, y))
        })
        .collect()
}
fn rect(x: f64, y: f64, u: f64, v: f64) -> Vec<Pt> {
    vec![(x, y), (u, y), (u, v), (x, v), (x, y)]
}
impl Workspace {
    pub fn open(path: &Path) -> Result<Self, String> {
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
            return Err("Physical document exceeds 64 MiB".into());
        }
        let source = std::fs::read(path).map_err(|e| e.to_string())?;
        let mask = !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("kpcb"));
        let title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        Self::from_bytes(title, source, mask)
    }
    fn from_bytes(title: String, source: Vec<u8>, mask: bool) -> Result<Self, String> {
        let data = if mask {
            engine::read_layout(&source)?
        } else {
            serde_json::from_slice(&source).map_err(|e| e.to_string())?
        };
        let root = data["top"][0].as_str().unwrap_or_default().to_string();
        let nm = num(&data, "dbu_m", 1e-9) * 1e9;
        if !(1e-6..=1e6).contains(&nm) {
            return Err("Unsupported database unit".into());
        }
        let mut w = Self {
            title,
            copy_path: None,
            source,
            data,
            mask,
            nm,
            root,
            base: vec![],
            edits: vec![],
            redo: vec![],
            saved: vec![],
            generated_unsaved: false,
            layers: BTreeMap::new(),
            hidden: HashSet::new(),
            inspector: if mask {
                Inspector::Layers
            } else {
                Inspector::Nets
            },
            highlight: String::new(),
            grid: if mask { 50. } else { 1. },
            show_numbers: true,
            show_values: true,
            show_board: true,
            guides: true,
            pours: Ok(vec![]),
            airwires: None,
            viewport: Viewport::fit(&Value::Null),
            cache: canvas::Cache::new(),
            cache_canvas_ink: std::cell::Cell::new(None),
            mode: Mode::Inspect,
            anchor: None,
            layer: if mask { "8/0" } else { "F.Cu" }.into(),
            width: if mask { "200" } else { "0.25" }.into(),
            track_layer: "F.Cu".into(),
            track_width: "0.25".into(),
            trace: tracks::Tool::default(),
            via: via::Tool::default(),
            artwork: None,
            stack: None,
            rules: None,
            shove: false,
            board_tool: None,
            silk: None,
            outline_editor: board_outline::Editor::default(),
            selection_3d: None,
            selection_group: vec![],
            whole_selected: false,
            rebased: None,
            footprint_moves: BTreeMap::new(),
            footprint_replacements: BTreeMap::new(),
            draft_3d: None,
            pcb_properties: pcb_properties::State::default(),
            text_draft: None,
            silk_texts: vec![],
            editor: Default::default(),
            checks: Default::default(),
            eda: Default::default(),
            pex: None,
            viewer_3d: None,
            color_draft: None,
            invert: false,
            status: String::new(),
            error: false,
            warning: false,
        };
        w.load_geometry()?;
        Ok(w)
    }
    fn load_geometry(&mut self) -> Result<(), String> {
        if !self.mask {
            self.refresh_vias();
            self.refresh_tracks()?;
        }
        let base = if self.mask {
            layout::expand(&self.data, &self.root)?
        } else {
            pcb::render(self.board())?
        };
        // Transforms and footprint offsets may take otherwise valid source
        // coordinates outside the drawable range. Keep the previous cell on failure.
        if base
            .iter()
            .chain(&self.via.shapes)
            .chain(&self.trace.shapes)
            .any(|shape| {
                !shape.width.is_finite()
                    || shape.width.abs() > 1e12
                    || shape
                        .points
                        .iter()
                        .any(|&(x, y)| !(x.abs() <= 1e12 && y.abs() <= 1e12))
            })
        {
            return Err("Coordenada fuera del intervalo de visualización".into());
        }
        if !self.mask {
            self.refresh_silk_texts()?;
        }
        self.base = base;
        self.update_guides();
        self.layers.clear();
        self.hidden.clear();
        for s in self
            .base
            .iter()
            .chain(&self.via.shapes)
            .chain(&self.trace.shapes)
        {
            self.layers.insert(s.layer.clone(), s.color);
        }
        if !self.mask {
            self.hidden = list(self.board(), "layers")
                .iter()
                .filter(|entry| entry["enabled"] == false)
                .filter_map(|entry| entry["name"].as_str().map(str::to_owned))
                .collect();
        }
        self.fit();
        if !self.mask {
            self.sync_outline_editor()?;
        }
        self.status = if self.mask {
            format!("{}  ·  {} shapes", self.root, self.base.len())
        } else {
            // The PCB inspector already shows this inventory in Board.
            String::new()
        };
        Ok(())
    }
    pub(crate) fn run_drc(&self) -> (String, bool) {
        let r = drc::check(self);
        (r.text, r.errors > 0)
    }
    fn board(&self) -> &Value {
        self.rebased
            .as_ref()
            .map_or_else(|| self.source_board(), |b| &b.board)
    }
    fn pcb_edits(&self) -> &[Edit] {
        &self.edits[self.rebased.as_ref().map_or(0, |b| b.after)..]
    }
    fn source_board(&self) -> &Value {
        if self.data["board"].is_object() {
            &self.data["board"]
        } else {
            &self.data
        }
    }
    fn shapes(&self) -> impl DoubleEndedIterator<Item = &Shape> {
        self.trace
            .shapes
            .iter()
            .chain(&self.base)
            .chain(self.pcb_edits().iter().flat_map(|e| e.shapes.iter()))
            .chain(self.via.shapes.iter())
    }
    fn fit(&mut self) {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for bb in self
            .shapes()
            .map(|s| s.bounds)
            .chain(self.silk_texts.iter().map(|t| t.bounds))
        {
            for i in 0..2 {
                b[i] = b[i].min(bb[i]);
                b[i + 2] = b[i + 2].max(bb[i + 2]);
            }
        }
        if !b[0].is_finite() {
            b = [-1000., -1000., 1000., 1000.];
        }
        self.viewport = Viewport {
            center: ((b[0] + b[2]) / 2., (b[1] + b[3]) / 2.),
            span: (
                ((b[2] - b[0]) * 1.15).max(1.),
                ((b[3] - b[1]) * 1.15).max(1.),
            ),
            zoom: if self.mask { 0.94 } else { 0.90 },
        };
    }
    pub fn new_pcb() -> Result<Self, String> {
        let db: Value =
            serde_json::from_str(include_str!("../packages.json")).map_err(|e| e.to_string())?;
        let source = serde_json::to_vec_pretty(
            &json!({"format":"nodalab-pcb","version":"1.0","board":db["board"]}),
        )
        .map_err(|e| e.to_string())?;
        Self::from_bytes("PCB.kpcb".into(), source, false)
    }
    pub fn new_mask() -> Result<Self, String> {
        Self::from_bytes("TOP.gds".into(), engine::new_layout()?, true)
    }
    pub(super) fn assembly_viewer(&self) -> Result<AssemblyViewer, String> {
        if self.mask {
            return Err("La vista de montaje 3D requiere una placa PCB".into());
        }
        AssemblyViewer::new(&self.effective_board()?, None)
    }
    pub(super) fn assembly_error(&mut self, error: String) {
        self.status = error;
        self.error = true;
        self.warning = false;
    }
    pub(super) fn viewing_3d(&self) -> bool {
        self.viewer_3d.is_some()
    }
    pub fn dirty(&self) -> bool {
        self.generated_unsaved
            || self.saved.len() != self.edits.len()
            || self
                .edits
                .iter()
                .zip(&self.saved)
                .any(|(e, v)| e.json != *v)
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        if self.edits.is_empty() {
            return Ok(self.source.clone());
        }
        if self.mask {
            engine::encode_layout(&self.source, &self.data)
        } else {
            let board = self.effective_board()?;
            let data = if self.data["board"].is_object() {
                let mut wrapped = self
                    .data
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(key, _)| key.as_str() != "board")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect::<serde_json::Map<_, _>>();
                wrapped.insert("board".into(), board);
                Value::Object(wrapped)
            } else {
                board
            };
            // Models are portable meshes and may dominate file size. Never
            // produce a copy larger than our own Open limit.
            let bytes = if self.edits.iter().any(|e| e.json.get("model_at").is_some()) {
                serde_json::to_vec(&data)
            } else {
                serde_json::to_vec_pretty(&data)
            }
            .map_err(|e| e.to_string())?;
            if bytes.len() > 64 * 1024 * 1024 {
                return Err(
                    "La copia supera 64 MiB; simplifica los modelos antes de guardarla".into(),
                );
            }
            Ok(bytes)
        }
    }
    fn save(&mut self, as_copy: bool) -> Result<(), String> {
        if !as_copy && let Some(path) = self.copy_path.clone() {
            return self.write_copy(path);
        }
        let ext = if self.mask { "gds" } else { "kpcb" };
        let stem = Path::new(&self.title)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        if let Some(mut path) = rfd::FileDialog::new()
            .add_filter("NODALAB", &[ext])
            .set_file_name(format!("{stem}-rust.{ext}"))
            .save_file()
        {
            if path.extension().is_none() {
                path.set_extension(ext);
                if path.exists() {
                    return Err("Choose a different file".into());
                }
            }
            self.write_copy(path)?;
        }
        Ok(())
    }
    fn write_copy(&mut self, path: std::path::PathBuf) -> Result<(), String> {
        atomic_write(&path, &self.bytes()?)?;
        self.generated_unsaved = false;
        self.saved = self.edits.iter().map(|e| e.json.clone()).collect();
        self.title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.status = format!("Guardado en {}", path.display());
        self.copy_path = Some(path);
        Ok(())
    }
    fn step(&self) -> f64 {
        if self.mask {
            (self.grid / self.nm).round().max(1.)
        } else {
            self.grid
        }
    }
    fn update_guides(&mut self) {
        if !self.mask {
            if fabrication::layers(self.board())
                .is_ok_and(|layers| !layers.contains(&self.track_layer.as_str()))
            {
                self.track_layer = "F.Cu".into();
            }
            self.pours = if list(self.board(), "zones").is_empty() {
                Ok(vec![])
            } else {
                self.effective_board().and_then(|b| fabrication::fills(&b))
            };
            self.airwires = electrical::airwires(self);
        }
    }
    fn snap(&self, p: Pt) -> Pt {
        let q = self.step();
        ((p.0 / q).round() * q, (p.1 / q).round() * q)
    }
    fn click(&mut self, p: Pt) -> Result<(), String> {
        if self.placing_silk_text() && !self.mask {
            return self.place_silk_text(p);
        }
        if self.mask && self.editor_click(p)? {
            return Ok(());
        }
        let snapped = self.snap(p);
        let scale = if self.mask { self.nm } else { 1. };
        let unit = if self.mask { "nm" } else { "mm" };
        let y = if self.mask { -p.1 } else { p.1 };
        if self.mode == Mode::Inspect {
            if !self.mask {
                // Focus from the Nets table belongs to that selection, not
                // to later clicks or drags on the board.
                self.highlight.clear();
                if self.inside_whole_board(p) {
                    return Ok(());
                }
                self.whole_selected = false;
                let target = self.pcb_pick(p);
                self.select_board_outline(matches!(target, Some(placement::Pick::Outline)))?;
                self.select_track(if let Some(placement::Pick::Track(i)) = target {
                    Some(i)
                } else {
                    None
                });
                self.select_footprint_at(if let Some(placement::Pick::Footprint(i)) = target {
                    Some(i)
                } else {
                    None
                });
                self.select_through_via(if let Some(placement::Pick::Via(i)) = target {
                    Some(i)
                } else {
                    None
                })?;
                if matches!(target, Some(placement::Pick::Outline)) {
                    self.text_draft = None;
                    self.status =
                        "Contorno seleccionado · Arrastra el borde o los tiradores".into();
                    return Ok(());
                }
                if let Some(placement::Pick::Silk(i)) = target {
                    self.text_event(SilkAction::Select(i))?;
                    return Ok(());
                }
                self.text_draft = None;
            }
            let hit = self
                .shapes()
                .rev()
                .find(|s| !self.hidden.contains(&s.layer) && s.contains(p, s.width * 0.5))
                .map(|s| {
                    format!(
                        "{}  {}  {}\n{:.3} × {:.3} {unit}",
                        s.layer,
                        s.net,
                        s.label,
                        (s.bounds[2] - s.bounds[0]) * scale,
                        (s.bounds[3] - s.bounds[1]) * scale
                    )
                })
                .unwrap_or_default();
            self.status = format!("X {:.3}   Y {:.3} {unit}\n{hit}", p.0 * scale, y * scale);
            return Ok(());
        }
        if self.mode == Mode::Measure {
            if let Some(a) = self.anchor.take() {
                self.status = format!(
                    "ΔX {:.3}  ΔY {:.3}  ·  {:.3} {unit}",
                    (snapped.0 - a.0) * scale,
                    (snapped.1 - a.1).abs() * scale,
                    distance(a, snapped) * scale
                );
            } else {
                self.anchor = Some(snapped);
                self.status = "Selecciona el segundo punto".into();
            }
            return Ok(());
        }
        let new_via = matches!(self.mode, Mode::Via(_));
        let edit = if let Mode::Via(net) = &self.mode {
            let via = self.through_via_edit(net, self.snap_via(p))?;
            self.mode = Mode::Inspect;
            Some(via)
        } else if self.mask {
            self.mask_edit(snapped)?
        } else {
            self.pcb_edit(p)?
        };
        if let Some(edit) = edit {
            if self.mask {
                return self.append_mask(edit.json.as_array().unwrap().clone());
            }
            if edit.json.get("routing_batch").is_some() {
                self.commit_board_settings(edit.json)?;
                self.status = "Push & shove · Pista añadida".into();
                return Ok(());
            }
            for s in &edit.shapes {
                self.layers.insert(s.layer.clone(), s.color);
                self.hidden.remove(&s.layer);
            }
            self.redo.clear();
            let new_trace = !self.mask && tracks::is_add(&edit.json);
            self.edits.push(edit);
            if new_trace {
                self.refresh_tracks()?;
                if let Some(s) = self.trace.shapes.last() {
                    self.layers.insert(s.layer.clone(), s.color);
                    self.hidden.remove(&s.layer);
                }
            }
            if new_via {
                self.refresh_vias();
                for s in &self.via.shapes {
                    self.layers.insert(s.layer.clone(), s.color);
                }
                self.select_through_via(self.vias_now().count().checked_sub(1))?;
            }
            self.update_guides();
            self.anchor = None;
            self.status = "Geometría añadida. Verifica el diseño antes de fabricar.".into();
        }
        Ok(())
    }
    pub fn event(&mut self, event: Event) {
        self.cache.clear();
        let check = matches!(event, Event::Check);
        let status = self.status.clone();
        let history = matches!(event, Event::Undo | Event::Redo);
        let rotating = matches!(event, Event::Rotate(_));
        if let Err(e) = self.handle(event) {
            self.status = e;
            self.error = true;
            self.warning = false;
        } else if !check && status != self.status {
            self.error = false;
            if !self.status.starts_with("BGA ·") && !rotating {
                self.warning = false;
            }
        }
        if history {
            self.refresh_footprint_properties();
        }
    }
    fn handle(&mut self, event: Event) -> Result<(), String> {
        if self.mask && self.checks.draft.is_some() && !matches!(event, Event::Verify(_)) {
            if matches!(event, Event::Esc) {
                self.checks.draft = None;
            }
            return Ok(());
        }
        if self.pex.is_some() && !matches!(event, Event::Pex(_)) {
            if matches!(event, Event::Esc) {
                self.pex = None;
            }
            return Ok(());
        }
        if self.mask && self.eda.visible && !matches!(event, Event::Eda(_)) {
            if matches!(event, Event::Esc) {
                self.eda.visible = false;
            }
            return Ok(());
        }
        // Model editing is transactional. Global shortcuts must not save or
        // undo unrelated work while a model or a read-only 3D view is open.
        if self.viewer_3d.is_some()
            && !matches!(
                event,
                Event::Esc | Event::Close3d | Event::View3d(_) | Event::Model(_)
            )
        {
            return Ok(());
        }
        if self.board_tool.is_some() {
            return match event {
                Event::Esc => {
                    self.board_tool = None;
                    Ok(())
                }
                Event::BoardTool(a) => self.tool_event(a),
                _ => Ok(()),
            };
        }
        if self.rules.is_some() {
            return match event {
                Event::Esc => {
                    self.rules = None;
                    Ok(())
                }
                Event::Rules(a) => self.rules_event(a),
                _ => Ok(()),
            };
        }
        if self.stack.is_some() {
            return match event {
                Event::Esc => {
                    self.stack = None;
                    Ok(())
                }
                Event::Stack(a) => self.stack_event(a),
                _ => Ok(()),
            };
        }
        if self.artwork.is_some() {
            return match event {
                Event::Esc => {
                    self.artwork = None;
                    Ok(())
                }
                Event::Artwork(a) => self.artwork_event(a),
                _ => Ok(()),
            };
        }
        if self.footprint_properties_open()
            && !matches!(
                event,
                Event::Properties(_) | Event::Esc | Event::Undo | Event::Redo
            )
            && self.viewer_3d.is_none()
        {
            return Ok(());
        }
        if !matches!(event, Event::OutlineDimension(..)) {
            self.finish_outline_dimension();
        }
        if !matches!(event, Event::EditTrackWidth(_) | Event::FinishTrackWidth) {
            self.finish_track_width();
        }
        if !matches!(event, Event::Color(_)) {
            self.seal_color_gesture();
        }
        match event {
            Event::Preview3d if !self.mask => {
                self.viewer_3d = Some(self.assembly_viewer()?);
                self.status.clear();
            }
            Event::Preview3d => (),
            Event::Rotate(clockwise) if self.mask => {
                self.editor_event(MaskAction::Turn(!clockwise))?
            }
            Event::Rotate(clockwise) => self.rotate_footprints(clockwise)?,
            Event::SelectFootprints if !self.mask && self.mode == Mode::Inspect => {
                self.select_all_footprints()?;
            }
            Event::SelectedProperties if !self.mask && self.selection_group.is_empty() => {
                if let Some(i) = self.selection_3d {
                    self.footprint_properties_event(PropertiesAction::Open(i))?;
                }
            }
            Event::SelectedProperties | Event::SelectFootprints => (),
            Event::MoveFootprint(i, p) if !self.mask => self.move_footprint(i, p)?,
            Event::MoveFootprint(_, _) => (),
            Event::MoveWholeBoard(p) => self.translate_board_layout(p)?,
            Event::MoveBoardOutline(p) if !self.mask => self.move_board_outline(p)?,
            Event::ResizeBoardOutline(h, d) if !self.mask => self.resize_board_outline(h, d)?,
            Event::OutlineDimension(d, v) if !self.mask => self.change_outline_dimension(d, v)?,
            Event::MoveBoardOutline(_)
            | Event::ResizeBoardOutline(..)
            | Event::OutlineDimension(..)
            | Event::FinishOutlineDimension => (),
            Event::MarqueeFootprints(a, b) => self.select_footprints_in(a, b)?,
            Event::Text(action) if !self.mask => {
                self.whole_selected = false;
                self.text_event(action)?;
            }
            Event::Text(_) => (),
            Event::Properties(action) if !self.mask => self.footprint_properties_event(action)?,
            Event::Properties(_) => (),
            Event::Model(action) if !self.mask => self.model_event(action)?,
            Event::Model(_) => (),
            Event::Close3d => self.end_model_view(),
            Event::View3d(action) => {
                if let Some(v) = &mut self.viewer_3d {
                    v.update(action);
                }
            }
            Event::Esc if self.viewer_3d.is_some() => self.end_model_view(),
            Event::Esc if self.footprint_properties_active() => self.dismiss_footprint_properties(),
            Event::Esc if self.color_draft.is_some() => {
                self.pcb_color_event(pcb_colors::Action::Close)?
            }
            Event::Zoom(f, p) => {
                let v = &mut self.viewport;
                let old = v.zoom;
                v.zoom = (old * f).clamp(0.05, 10000.);
                v.center = (
                    p.0 + (v.center.0 - p.0) * old / v.zoom,
                    p.1 + (v.center.1 - p.1) * old / v.zoom,
                );
            }
            Event::Pan((x, y)) => {
                self.viewport.center.0 += x;
                self.viewport.center.1 += y;
            }
            Event::Fit => self.fit(),
            Event::Eda(_) => (),
            Event::MaskEdit(a) if self.mask => self.editor_event(a)?,
            Event::Verify(a) if self.mask => self.verification_event(a)?,
            Event::MaskEdit(_) | Event::Verify(_) => (),
            Event::Undo if self.mask => self.mask_history(false)?,
            Event::Redo if self.mask => self.mask_history(true)?,
            Event::Undo => {
                self.anchor = None;
                self.reset_footprint_replacement_review();
                self.text_event(SilkAction::EditFinished)?;
                if let Some(e) = self.edits.pop() {
                    let rebuild = !self.mask
                        && (e.json.get("board_translate").is_some()
                            || self
                                .rebased
                                .as_ref()
                                .is_some_and(|b| b.after > self.edits.len()));
                    if rebuild {
                        if let Err(error) = self.rebuild_board_snapshot() {
                            self.edits.push(e);
                            return Err(error);
                        }
                        self.redo.push(e);
                        self.status = "Deshecho".into();
                        return Ok(());
                    }
                    let is_text = e.json.get("silk_at").is_some();
                    let footprints = placement::move_indices(&e.json).collect::<Vec<_>>();
                    let replacements = replacement::changes(&e.json)
                        .filter_map(|c| c["footprint_replace_at"].as_u64())
                        .collect::<Vec<_>>();
                    let is_color = e.json.get("layer_color").is_some();
                    let is_outline = e.json.get("board_outline").is_some();
                    let is_trace = tracks::is_add(&e.json) || e.json["track_at"].is_u64();
                    self.redo.push(e);
                    if is_color {
                        self.sync_pcb_color_inspector();
                    }
                    if is_outline {
                        self.refresh_board_outline()?;
                    }
                    if is_text {
                        self.text_draft = None;
                        self.refresh_silk_texts()?;
                    }
                    for i in footprints {
                        self.refresh_footprint_position(i)?;
                    }
                    for i in replacements {
                        self.refresh_footprint_replacement(i as usize)?;
                    }
                    self.refresh_vias();
                    if !self.mask && is_trace {
                        self.refresh_tracks()?;
                    }
                    self.update_guides();
                    self.status = "Deshecho".into();
                }
            }
            Event::Redo => {
                self.anchor = None;
                self.reset_footprint_replacement_review();
                self.text_event(SilkAction::EditFinished)?;
                if let Some(e) = self.redo.pop() {
                    if !self.mask
                        && (e.json.get("board_translate").is_some()
                            || e.json.get("physical_stack").is_some()
                            || e.json.get("output_connector").is_some()
                            || e.json.get("copper_zones").is_some()
                            || e.json.get("routing_batch").is_some()
                            || e.json.get("routed_tracks").is_some()
                            || e.json.get("pcb_rules").is_some())
                    {
                        self.edits.push(e);
                        if let Err(error) = self.rebuild_board_snapshot() {
                            if let Some(e) = self.edits.pop() {
                                self.redo.push(e);
                            }
                            return Err(error);
                        }
                        self.status = "Rehecho".into();
                        return Ok(());
                    }
                    let is_text = e.json.get("silk_at").is_some();
                    let footprints = placement::move_indices(&e.json).collect::<Vec<_>>();
                    let replacements = replacement::changes(&e.json)
                        .filter_map(|c| c["footprint_replace_at"].as_u64())
                        .collect::<Vec<_>>();
                    let is_color = e.json.get("layer_color").is_some();
                    let is_outline = e.json.get("board_outline").is_some();
                    let is_trace = tracks::is_add(&e.json) || e.json["track_at"].is_u64();
                    self.edits.push(e);
                    if is_color {
                        self.sync_pcb_color_inspector();
                    }
                    if is_outline {
                        self.refresh_board_outline()?;
                    }
                    if is_text {
                        self.text_draft = None;
                        self.refresh_silk_texts()?;
                    }
                    for i in footprints {
                        self.refresh_footprint_position(i)?;
                    }
                    for i in replacements {
                        self.refresh_footprint_replacement(i as usize)?;
                    }
                    self.refresh_vias();
                    if !self.mask && is_trace {
                        self.refresh_tracks()?;
                    }
                    self.update_guides();
                    self.status = "Rehecho".into();
                }
            }
            Event::Inspect(tab) => self.inspector = tab,
            Event::Guides => self.guides = !self.guides,
            Event::ShowNumbers => self.show_numbers = !self.show_numbers,
            Event::ShowValues => self.show_values = !self.show_values,
            Event::ShowBoard => self.show_board = !self.show_board,
            Event::Grid(v) => {
                if v.is_finite() && v > 0. {
                    self.grid = v;
                    if self.mask {
                        self.editor.grid_text = v.to_string();
                        self.status.clear();
                    }
                    self.anchor = None;
                }
            }
            Event::Net(net) => {
                if net == self.highlight {
                    self.highlight.clear();
                } else {
                    self.highlight = net;
                }
            }
            Event::Isolate(only) => {
                self.hidden.clear();
                if only && self.layers.contains_key(&self.layer) {
                    self.hidden
                        .extend(self.layers.keys().filter(|k| **k != self.layer).cloned());
                }
                self.retain_visible_selection();
            }
            Event::Hide(key) => {
                if !self.hidden.remove(&key) {
                    self.hidden.insert(key);
                    self.retain_visible_selection();
                }
            }
            Event::Layer(k) => {
                self.layer = k;
                if self.mode == Mode::Track {
                    self.track_layer.clone_from(&self.layer);
                }
                self.anchor = None;
            }
            Event::Width(t) => {
                self.width = t;
                if self.mode == Mode::Track {
                    self.track_width.clone_from(&self.width);
                }
            }
            Event::Color(a) if !self.mask => self.pcb_color_event(a)?,
            Event::Color(_) => (),
            Event::TrackLayer(layer)
                if !self.mask
                    && fabrication::layers(self.board())
                        .is_ok_and(|layers| layers.contains(&layer.as_str())) =>
            {
                self.track_layer = layer;
                if self.mode == Mode::Track {
                    self.layer.clone_from(&self.track_layer);
                    self.anchor = None;
                }
            }
            Event::TrackWidth(width) if !self.mask => {
                self.track_width = width;
                if self.mode == Mode::Track {
                    self.width.clone_from(&self.track_width);
                }
            }
            Event::EditTrackWidth(value) if !self.mask => self.edit_track_width(value, false),
            Event::FinishTrackWidth if !self.mask => {
                self.edit_track_width(self.typed_track_width(), true)
            }
            Event::MoveTrack(i, delta) if !self.mask => self.move_track(i, delta)?,
            Event::EditTrackWidth(_) | Event::FinishTrackWidth | Event::MoveTrack(..) => (),
            Event::BeginThroughVia if !self.mask => {
                self.whole_selected = false;
                self.begin_through_via()?;
            }
            Event::Via(a) if !self.mask => self.via_event(a)?,
            Event::MoveThroughVia(i, p) if !self.mask => self.move_through_via(i, p)?,
            Event::BeginThroughVia | Event::Via(_) | Event::MoveThroughVia(..) => (),
            Event::TrackLayer(_) | Event::TrackWidth(_) => (),
            Event::Click(p) => self.click(p)?,
            Event::Export(kind, en) if !self.mask => self.export_pcb(kind, en)?,
            Event::Export(..) => (),
            Event::Save(as_copy) => self.save(as_copy)?,
            Event::Esc => {
                if self.mask {
                    self.editor.clear();
                }
                self.whole_selected = false;
                self.text_draft = None;
                self.highlight.clear();
                self.select_track(None);
                self.select_board_outline(false)?;
                if !self.selection_group.is_empty() {
                    self.select_footprint_at(None);
                }
                self.mode = Mode::Inspect;
                self.anchor = None;
                self.status.clear();
            }
            Event::Mode(m) => {
                if self.mask {
                    self.editor.clear();
                }
                self.whole_selected = false;
                self.select_track(None);
                if self.mask || m == Mode::Silk {
                    self.inspector = Inspector::Layers;
                }
                self.anchor = None;
                if matches!(m, Mode::Metal | Mode::Pin | Mode::Path) && self.mode != m {
                    self.width = "200".into();
                    self.layer = "8/0".into();
                }
                if m == Mode::Track && self.mode != m {
                    self.width.clone_from(&self.track_width);
                    self.layer.clone_from(&self.track_layer);
                }
                if m == Mode::Align {
                    self.guides = true;
                }
                self.mode = m;
                self.status.clear();
            }
            Event::Rules(a) if !self.mask => self.rules_event(a)?,
            Event::Rules(_) => (),
            Event::BoardTool(a) if !self.mask => self.tool_event(a)?,
            Event::BoardTool(_) => (),
            Event::Stack(a) if !self.mask => self.stack_event(a)?,
            Event::Stack(_) => (),
            Event::Import if !self.mask => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG, JPEG, BMP", &["png", "jpg", "jpeg", "bmp"])
                    .pick_file()
                {
                    self.open_artwork(&path)?;
                }
            }
            Event::Import | Event::Artwork(_) => (),
            Event::Invert => self.invert = !self.invert,
            Event::Cell(root) if self.mask => self.switch_cell(root)?,
            Event::Cell(_) => (),
            Event::RepairPmos if self.mask => self.repair_implants()?,
            Event::RepairPmos => (),
            Event::Pex(a) => self.pex_event(a)?,
            Event::Check => {
                self.inspector = Inspector::Checks;
                self.error = false;
                (self.status, self.warning) = if self.mask {
                    let result = self.local_check()?;
                    self.error = self.checks.count(verification::Level::Error) > 0;
                    result
                } else {
                    let report = drc::check(self);
                    self.error = report.errors > 0;
                    (report.text, report.warnings > 0)
                };
            }
            Event::Back => (),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    const GDS: &str = "../examples/asic/mask-inverter/INV.gds";
    const PCB: &str = "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb";
    #[test]
    fn check_distinguishes_warnings_from_errors() {
        let mut w = Workspace::new_mask().unwrap();
        w.event(Event::Grid(5.));
        w.event(Event::Mode(Mode::Mask));
        w.event(Event::Layer("8/0".into()));
        w.event(Event::Click((0., 0.)));
        w.event(Event::Click((10., 1000.)));
        w.event(Event::Check);
        assert!(w.warning && !w.error, "{}", w.status);
        w.event(Event::Fit);
        assert!(w.warning);
        w.event(Event::Undo);
        w.event(Event::Check);
        assert!(!w.warning && !w.error);
        w.event(Event::Mode(Mode::Metal));
        w.event(Event::Width("invalid".into()));
        w.event(Event::Click((0., 0.)));
        w.event(Event::Click((1000., 0.)));
        assert!(w.error && !w.warning, "{}", w.status);
    }
    #[test]
    fn append_keeps_gds_and_reopens() {
        let mut w = Workspace::open(Path::new(GDS)).unwrap();
        assert_eq!(w.bytes().unwrap(), w.source);
        assert_eq!(w.root, "INV");
        assert_eq!(w.shapes().filter(|s| s.terminal.is_some()).count(), 8);
        w.event(Event::Guides);
        assert!(!w.dirty());
        assert!((w.nm - 1.).abs() < 1e-9);
        w.handle(Event::Mode(Mode::Mask)).unwrap();
        w.handle(Event::Layer("201/100".into())).unwrap();
        w.click((12000., 3000.)).unwrap();
        w.click((12200., 3200.)).unwrap();
        assert!(w.dirty());
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), w.source);
        w.event(Event::Redo);
        w.handle(Event::Mode(Mode::Mos(true, 1000, 130, 1)))
            .unwrap();
        w.click((16000., 0.)).unwrap();
        w.handle(Event::Mode(Mode::Metal)).unwrap();
        w.click((20000., 0.)).unwrap();
        w.click((20100., 1000.)).unwrap();
        let bytes = w.bytes().unwrap();
        let q = engine::read_layout(&bytes).unwrap();
        assert_eq!(w.data["top"], q["top"]);
        let original = engine::read_layout(&w.source).unwrap();
        let old = list(&original, "cells");
        let new = list(&q, "cells");
        for s in old {
            let t = new.iter().find(|t| name(t) == name(s)).unwrap();
            assert!(list(t, "shapes").starts_with(list(s, "shapes")));
        }
        assert!(
            layout::expand(&q, "INV")
                .unwrap()
                .iter()
                .any(|s| s.layer == "201/100")
        );
        assert!(w.local_check().is_ok());
        fixture("mask.gds", &bytes);
    }
    #[test]
    fn routed_board_and_silk_keep_original_data() {
        let mut w = Workspace::open(Path::new(PCB)).unwrap();
        assert_eq!(w.bytes().unwrap(), w.source);
        assert_eq!(w.airwires.as_ref().unwrap().len(), 3);
        w.handle(Event::Mode(Mode::Track)).unwrap();
        w.click((41.27, 10.)).unwrap();
        assert!(w.click((39., 27.)).is_err(), "mismatched net accepted");
        w.click((41., 27.)).unwrap();
        assert_eq!(w.airwires.as_ref().unwrap().len(), 2);
        w.event(Event::Undo);
        assert_eq!(w.airwires.as_ref().unwrap().len(), 3);
        w.event(Event::Redo);
        assert_eq!(w.airwires.as_ref().unwrap().len(), 2);
        let tmp = tempfile::NamedTempFile::new().unwrap();
        {
            let mut writer = png::Encoder::new(tmp.as_file(), 3, 2);
            writer.set_color(png::ColorType::Rgba);
            writer.set_depth(png::BitDepth::Eight);
            writer
                .write_header()
                .unwrap()
                .write_image_data(&[0, 0, 0, 255, 0, 0, 0, 0, 255, 255, 255, 255].repeat(2))
                .unwrap();
        }
        w.open_artwork(tmp.path()).unwrap();
        for a in [
            ArtworkAction::Width("3".into()),
            ArtworkAction::Pitch("1".into()),
            ArtworkAction::Back(true),
            ArtworkAction::Place,
        ] {
            w.handle(Event::Artwork(a)).unwrap();
        }
        w.click((26., 20.)).unwrap();
        let bytes = w.bytes().unwrap();
        let out: Value = serde_json::from_slice(&bytes).unwrap();
        let b = &out["board"];
        assert_eq!(b["footprints"], w.board()["footprints"]);
        assert_eq!(b["silk_images"][0]["rectangles"], json!([[0, 0, 1, 2]]));
        assert_eq!(b["tracks"][3]["net"], "0");
        assert_eq!(b["tracks"][3]["width_mm"], 0.25);
        pcb::render(b).unwrap();
        fixture("board.kpcb", &bytes);
    }
    #[test]
    fn hierarchy_grid_and_rotation() {
        let cells = json!({"cells":[{"name":"top","shapes":[{"ref":"child","cols":2,"rows":1,"xy":[[0,0],[400,0],[0,100]],"angle":90,"mirror":true,"scale":2}]},{"name":"child","shapes":[{"layer":[1,0],"xy":[[5,10],[5,30],[15,30],[5,10]]}]}]});
        let g = layout::expand(&cells, "top").unwrap();
        assert_eq!(g.len(), 2);
        assert!(distance(g[1].points[0], (220., -10.)) < 1e-8);
    }
}

#[cfg(test)]
mod creation {
    use super::*;
    #[test]
    fn pcb_from_light_divider() {
        let d = parse(EXAMPLES[0].2).unwrap();
        let w = Workspace::from_sheet(sheet(&d, 0), "light.csin").unwrap();
        let footprints = list(w.board(), "footprints");
        assert_eq!(footprints.len(), 2);
        assert_eq!(
            footprints[0]["pads"][1]["net"],
            footprints[1]["pads"][0]["net"]
        );
        assert_eq!(footprints[1]["pads"][1]["net"], "0");
        assert_ne!(footprints[0]["pads"][0]["net"], "0");
        crate::tests::fixture("generated.kpcb", &w.bytes().unwrap());
    }
    #[test]
    fn mos_window_coordinates_cancel_and_rotation_are_transactional() {
        use crate::{
            App,
            dialogs::{Event as Form, Kind},
        };
        let mut a = App::new();
        a.replace_physical(Workspace::new_mask().unwrap());
        let mut send = |msg| {
            let _ = a.update(msg);
        };
        send(Msg::Show(Kind::Mos));
        send(Msg::Dismiss);
        assert!(!a.physical.as_ref().unwrap().dirty());
        let _ = a.update(Msg::Show(Kind::Mos));
        assert!(a.dialog.as_ref().unwrap().is_mask());
        for (key, value) in [
            ("device", "PMOS LV"),
            ("width", "1,005"),
            ("length", "0.135"),
            ("fingers", "2"),
            ("x", "-1.005"),
            ("y", "3.105"),
        ] {
            let _ = a.update(Msg::Dialog(Form::Edit(key, value.into())));
        }
        let _ = a.update(Msg::Dialog(Form::Accept));
        assert!(a.dialog.is_none());
        let w = a.physical.as_ref().unwrap();
        let s = &w.local("TOP").unwrap()[0];
        assert_eq!(s["xy"], json!([[-1005, 3105]]));
        assert_eq!(s["ref"], "P_W1005_L135_F2");
        let zoom = w.viewport.zoom;
        let _ = a.update(Msg::SelectAll);
        let _ = a.update(Msg::Rotate);
        let w = a.physical.as_ref().unwrap();
        assert_eq!(w.viewport.zoom, zoom);
        assert_eq!(w.local("TOP").unwrap()[0]["angle"], 270.);
        let reopened = Workspace::from_bytes("test.gds".into(), w.bytes().unwrap(), true).unwrap();
        assert_eq!(num(&reopened.local("TOP").unwrap()[0], "angle", -1.), 270.);
        let _ = a.update(Msg::RotateLeft);
        let w = a.physical.as_ref().unwrap();
        assert_eq!(w.local("TOP").unwrap()[0]["angle"], 0.);
        assert_eq!(w.local("TOP").unwrap()[0]["xy"], json!([[-1005, 3105]]));
        assert_eq!(w.viewport.zoom, zoom);
        for _ in 0..3 {
            let _ = a.update(Msg::Undo);
        }
        assert!(!a.physical.as_ref().unwrap().dirty());
    }

    #[test]
    fn mask_dialogs_new_cell_dimensions_and_instance() {
        use crate::{
            App,
            dialogs::{Event as Form, Kind},
        };
        let mut a = App::new();
        a.replace_physical(Workspace::new_mask().unwrap());
        let mut form = |dialog, fields: &[(&'static str, &str)]| {
            let _ = a.update(Msg::Show(dialog));
            assert!(a.dialog.is_some());
            for &(key, value) in fields {
                let _ = a.update(Msg::Dialog(Form::Edit(key, value.into())));
            }
            let _ = a.update(Msg::Dialog(Form::Accept));
            assert!(a.dialog.is_none());
        };
        form(Kind::NewCell, &[("cell", "UNIT")]);
        form(
            Kind::Dimensions,
            &[
                ("x", "-340"),
                ("y", "110"),
                ("width", "150"),
                ("height", "300"),
            ],
        );
        let w = a.physical.as_ref().unwrap();
        assert_eq!(w.local("UNIT").unwrap()[0]["xy"][2], json!([-190, 410]));
        let _ = a.update(Msg::Physical(Event::Cell("TOP".into())));
        let _ = a.update(Msg::Show(Kind::Instance));
        let _ = a.update(Msg::Dialog(Form::Accept));
        let _ = a.update(Msg::Physical(Event::Click((150., -200.))));
        let w = a.physical.as_ref().unwrap();
        assert_eq!(w.local("TOP").unwrap()[0]["ref"], "UNIT");
        assert_eq!(w.mode, Mode::Inspect);
    }

    #[test]
    fn new_mask_roundtrip() {
        let mut w = Workspace::new_mask().unwrap();
        assert_eq!(w.root, "TOP");
        w.handle(Event::Mode(Mode::Mos(false, 1000, 130, 1)))
            .unwrap();
        w.click((0., 0.)).unwrap();
        let layout = engine::read_layout(&w.bytes().unwrap()).unwrap();
        let child = list(&layout, "cells")
            .iter()
            .find(|c| name(c) == "N_W1000_L130_F1")
            .unwrap();
        assert!(list(child, "shapes").len() > 10);
        assert_eq!(w.local("TOP").unwrap()[0]["ref"], name(child));
    }
}
