//! MIT. Footprint model edits use the same undo journal as other board edits.
//! In a .kpcb the mesh is embedded; the display name is never a file path.
use super::pcb_properties::dialog_button;
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::{field_style, heading};
use iced::widget::{column, container, row, scrollable, text};
use std::{collections::HashMap, io::Read};

#[derive(Clone, Debug)]
pub enum Action {
    Selected,
    Edit(usize),
    Browse,
    Pose(usize, String),
    Remove,
    Apply,
    Cancel,
}
pub(super) struct Draft {
    index: usize,
    reference: String,
    package: String,
    model: Option<Value>,
    fields: [String; 6],
}
fn pose(model: Option<&Value>) -> [String; 6] {
    std::array::from_fn(|i| {
        model
            .and_then(|m| m[if i < 3 { "offset" } else { "rotation" }][i % 3].as_f64())
            .unwrap_or_default()
            .to_string()
    })
}
fn pose_values(fields: &[String; 6]) -> Result<[f64; 6], String> {
    let mut result = [0.; 6];
    for (i, s) in fields.iter().enumerate() {
        let limit = if i < 3 { 1000. } else { 360. };
        result[i] = s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && n.abs() <= limit)
            .ok_or_else(|| {
                format!(
                    "{} {}: −{limit} … {limit}",
                    if i < 3 { "mm" } else { "°" },
                    ["X", "Y", "Z"][i % 3]
                )
            })?;
    }
    Ok(result)
}
fn assign(board: &mut Value, index: usize, model: Option<&Value>) -> Result<(), String> {
    let footprint = board["footprints"]
        .get_mut(index)
        .and_then(Value::as_object_mut)
        .ok_or("Huella no disponible")?;
    if let Some(model) = model {
        footprint.insert("model_3d".into(), model.clone());
    } else {
        footprint.remove("model_3d");
    }
    Ok(())
}
fn known_alignment(package: &str, name: &str) -> Option<[f64; 3]> {
    // These are offsets of the actual parts in NODALAB's footprint catalog,
    // not guesses based on package shape or component family.
    let (required, offset) = match package {
        "C_Radial_D13_P5.0mm_Polarized" => ("C7-C8_2200uF_25V_D13_H25_P5.00.stp", [0.020, 0., 0.]),
        "RT1 2W06 WOG P5.08x5.08" => ("RT1_2W06_WOG_P5.08x5.08.stp", [0.001, -0.361, 0.]),
        "TRT-02 Screw Terminal 2P P5.08" => {
            ("T1_Bornera_2P_P5.08_TRT-02-referencia.stp", [0., 0.5, 0.])
        }
        "TRT-03 Screw Terminal 3P P5.08" => (
            "T1_Bornera_3P_P5.08_TRT-03-referencia.stp",
            [-0.04, 0.5, 0.],
        ),
        _ => return None,
    };
    // Normalized filenames of the same reference solids in the sorted library.
    let alias = match package {
        "RT1 2W06 WOG P5.08x5.08" => "RT1_2W06_WOG_Grid5.08x5.08_THT.stp",
        "TRT-02 Screw Terminal 2P P5.08" => "T1_TRT-02_2P_P5.08_Reference_THT.stp",
        "TRT-03 Screw Terminal 3P P5.08" => "T1_TRT-03_3P_P5.08_Reference_THT.stp",
        _ => required,
    };
    (required.eq_ignore_ascii_case(name) || alias.eq_ignore_ascii_case(name)).then_some(offset)
}
pub(crate) fn import_file(path: &Path) -> Result<Value, String> {
    const LIMIT: u64 = nodalab_engine::pcb_step_mesh::MAX_STEP_BYTES as u64;
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("step") || s.eq_ignore_ascii_case("stp"))
    {
        return Err("Selecciona un archivo .step o .stp".into());
    }
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("STEP: límite 32 MiB; se requiere un archivo normal".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > LIMIT {
        return Err("STEP: límite 32 MiB".into());
    }
    let parsed = nodalab_engine::pcb_step_mesh::parse_step(&data)?;
    if parsed.triangles.is_empty() || parsed.triangles.len() > 60_000 {
        return Err("STEP: se requieren de 1 a 60 000 triángulos por componente".into());
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut idx = HashMap::new();
    let mut vertices = Vec::<[f64; 3]>::new();
    let mut faces = Vec::<[usize; 3]>::new();
    let mut colors = Vec::<[u8; 3]>::new();
    for t in parsed.triangles {
        let [a, b, c] = t.vertices;
        let mut face = [0; 3];
        for (i, [x, y, z]) in [a, c, b].into_iter().enumerate() {
            // Reflect CAD Y to top-view PCB Y, and reverse winding.
            // Match the Qt importer: normalize millimetres at 1e-5 mm
            // before recentering. It also merges equivalent face endpoints.
            let v = [x, -y, z].map(|n| {
                let n = (n * 1e5).round_ties_even() / 1e5;
                if n == 0. { 0. } else { n }
            });
            if v.iter().any(|n| !n.is_finite() || n.abs() > 1e9) {
                return Err("Coordenada STEP inválida".into());
            }
            face[i] = *idx.entry(v.map(f64::to_bits)).or_insert_with(|| {
                for i in 0..2 {
                    lo[i] = lo[i].min(v[i]);
                    hi[i] = hi[i].max(v[i]);
                }
                let next = vertices.len();
                vertices.push(v);
                next
            });
        }
        faces.push(face);
        colors.push(
            t.color
                .map(|rgb| rgb.map(|c| (c.clamp(0., 1.) * 255.).round() as u8))
                .unwrap_or([153, 157, 163]),
        );
    }
    for v in &mut vertices {
        for i in 0..2 {
            v[i] -= (lo[i] + hi[i]) * 0.5;
        }
    }
    let name = path
        .file_name()
        .ok_or("Nombre STEP inválido")?
        .to_string_lossy();
    Ok(
        json!({"name":name,"vertices":vertices,"faces":faces,"colors":colors,"offset":[0.,0.,0.],"rotation":[0.,0.,0.]}),
    )
}
impl Workspace {
    pub(crate) fn breadboard_model(&self, title: &str, c: &Value) -> Option<&Value> {
        let source = string(&self.data, "source_circuit");
        if title.is_empty()
            || source.is_empty()
            || Path::new(source).file_name() != Path::new(title).file_name()
        {
            return None;
        }
        // Footprints can be replaced after generating a PCB. Use the fitted
        // model for that circuit, reference and type even if the package changed.
        let i = list(self.board(), "footprints").iter().position(|f| {
            string(f, "reference") == crate::name(c)
                && string(f, "component_type") == crate::kind(c)
        })?;
        let footprint = self.footprint_for_properties(i)?;
        if list(footprint, "pads")
            .iter()
            .any(|p| p["pad_type"] == "smd")
        {
            return None;
        }
        self.current_model(i)
    }

    pub(crate) fn selected_model_target(&mut self) -> Option<usize> {
        if self.footprint_selection().count() == 1 {
            return self.selection_3d;
        }
        self.inspector = Inspector::Board;
        self.mode = Mode::Inspect;
        self.status =
            "Selecciona una sola huella en el lienzo · Select one footprint on the canvas".into();
        None
    }

    pub(super) fn replay_board_edits(board: &mut Value, edits: &[Edit]) -> Result<(), String> {
        for edit in edits {
            if let Some(fp) = edit.json.get("output_connector") {
                board["footprints"]
                    .as_array_mut()
                    .ok_or("Invalid footprint list")?
                    .push(fp.clone());
            } else if let Some(batch) = edit.json.get("routing_batch") {
                board["tracks"] = batch["tracks"].clone();
                board["vias"] = batch["vias"].clone();
            } else if let Some(routes) = edit.json["routed_tracks"].as_array() {
                if board["tracks"].is_null() {
                    board["tracks"] = json!([]);
                }
                board["tracks"]
                    .as_array_mut()
                    .ok_or("Invalid track list")?
                    .extend(routes.iter().cloned())
            } else if let Some(zones) = edit.json.get("copper_zones") {
                board["zones"] = zones.clone();
            } else if let Some(rules) = edit.json.get("pcb_rules") {
                board["rules"] = rules.clone();
            } else if let Some(stack) = edit.json.get("physical_stack") {
                if let Some(settings) = edit.json.get("flex") {
                    if settings.is_null() {
                        let map = board.as_object_mut().ok_or("PCB")?;
                        map.remove("flex");
                        map.remove("before_flex");
                    } else {
                        if board["flex"].is_null() {
                            board["before_flex"] = board
                                .get("stackup")
                                .cloned()
                                .unwrap_or_else(|| stackup::defaults(2, &Value::Null));
                        }
                        board["flex"] = settings.clone();
                    }
                }
                stackup::apply(board, stack)?;
            } else if let Some(shift) = edit.json.get("board_translate") {
                board_move::apply(board, shift)?;
            } else if edit.json.get("footprint_replace_at").is_some()
                || edit.json.get("footprint_turns").is_some()
            {
                for change in replacement::changes(&edit.json) {
                    replacement::write_geometry(board, change)?;
                }
            } else if edit.json.get("silk_at").is_some() {
                pcb_text::write_edit(board, &edit.json)?;
            } else if edit.json.get("footprint_at").is_some()
                || edit.json.get("footprint_moves").is_some()
            {
                placement::write_move(board, &edit.json)?;
            } else if let Some(ix) = edit.json["model_at"].as_u64() {
                let m = &edit.json["model"];
                assign(board, ix as usize, (!m.is_null()).then_some(m))?;
            } else if edit.json.get("track_at").is_some() {
                tracks::write(board, &edit.json)?;
            } else if edit.json.get("via_at").is_some() {
                via::write_move(board, &edit.json)?;
            } else if let Some(change) = edit.json.get("board_outline") {
                board_outline::write(board, change)?;
            } else if let Some(change) = edit.json.get("layer_color") {
                pcb_colors::write_layer(board, change)?;
            } else {
                let key = if edit.json["technology"] == "mechanical"
                    && edit.json["drill_mm"].is_number()
                {
                    "vias"
                } else if edit.json["rectangles"].is_array() {
                    "silk_images"
                } else {
                    "tracks"
                };
                if board[key].is_null() {
                    board[key] = json!([]);
                }
                board[key]
                    .as_array_mut()
                    .ok_or("Invalid PCB list")?
                    .push(edit.json.clone());
            }
        }
        Ok(())
    }
    pub(crate) fn effective_board(&self) -> Result<Value, String> {
        let mut b = self.board().clone();
        Self::replay_board_edits(&mut b, self.pcb_edits())?;
        Ok(b)
    }
    pub(super) fn current_model(&self, index: usize) -> Option<&Value> {
        let m = self
            .pcb_edits()
            .iter()
            .rev()
            .find(|e| e.json["model_at"].as_u64() == Some(index as u64))
            .map(|e| &e.json["model"])
            .unwrap_or(&self.board()["footprints"][index]["model_3d"]);
        m.is_object().then_some(m)
    }
    pub(super) fn end_model_view(&mut self) {
        self.viewer_3d = None;
        self.draft_3d = None;
        self.status.clear();
        self.error = false;
    }
    fn new_editor(&mut self, index: usize) -> Result<(), String> {
        let fp = self
            .footprint_for_properties(index)
            .ok_or("Selecciona una huella")?;
        let viewer = viewer3d::Viewer::new(&self.effective_board()?, Some(index))?;
        let model = self.current_model(index).cloned();
        self.draft_3d = Some(Draft {
            index,
            reference: string(fp, "reference").into(),
            package: string(fp, "footprint_name").into(),
            fields: pose(model.as_ref()),
            model,
        });
        self.viewer_3d = Some(viewer);
        self.selection_group.clear();
        self.selection_3d = Some(index);
        self.status.clear();
        self.error = false;
        Ok(())
    }
    fn replace_draft(&mut self, model: Option<Value>) -> Result<(), String> {
        let i = self
            .draft_3d
            .as_ref()
            .ok_or("No hay modelo seleccionado")?
            .index;
        let mut b = self.effective_board()?;
        assign(&mut b, i, model.as_ref())?;
        self.viewer_3d
            .as_mut()
            .ok_or("Vista 3D no disponible")?
            .refresh(&b, Some(i))?;
        self.draft_3d.as_mut().unwrap().model = model;
        self.status.clear();
        self.error = false;
        Ok(())
    }
    // User-selected picker input. Never called when opening a board or based on a model name.
    fn choose_step(&mut self, path: &Path) -> Result<(), String> {
        let d = self.draft_3d.as_ref().ok_or("No hay huella seleccionada")?;
        let (model, fields) = load_draft_file(d, path)?;
        self.replace_draft(Some(model))?;
        self.draft_3d.as_mut().unwrap().fields = fields;
        Ok(())
    }
    pub(super) fn model_event(&mut self, action: Action) -> Result<(), String> {
        if self.draft_3d.is_none() {
            if self.viewer_3d.is_some() {
                return Ok(());
            }
            return match action {
                Action::Edit(index) => self.new_editor(index),
                Action::Selected if self.footprint_selection().count() > 1 => {
                    Err("Select a single footprint · Selecciona una sola huella".into())
                }
                Action::Selected => match self.selection_3d {
                    Some(i) => self.new_editor(i),
                    None => {
                        self.inspector = Inspector::Board;
                        self.mode = Mode::Inspect;
                        self.status =
                            "Select a footprint · Selecciona una huella en el lienzo".into();
                        Ok(())
                    }
                },
                _ => Ok(()),
            };
        }
        match action {
            Action::Browse => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("STEP", &["stp", "step", "STP", "STEP"])
                    .pick_file()
                {
                    self.choose_step(&p)?;
                }
            }
            Action::Pose(i, s) if i < 6 => {
                let d = self.draft_3d.as_mut().unwrap();
                if let Some(mut model) = d.model.clone() {
                    d.fields[i] = s;
                    let v = pose_values(&d.fields)?;
                    model["offset"] = json!(&v[..3]);
                    model["rotation"] = json!(&v[3..]);
                    self.replace_draft(Some(model))?;
                }
            }
            Action::Remove => {
                self.replace_draft(None)?;
            }
            Action::Cancel => self.end_model_view(),
            Action::Apply => {
                let d = self.draft_3d.as_ref().unwrap();
                if d.model.is_some() {
                    pose_values(&d.fields)?;
                }
                if d.model.as_ref() != self.current_model(d.index) {
                    let edit = Edit {
                        json: json!({"model_at":d.index,"model":d.model}),
                        shapes: vec![],
                    };
                    self.edits.push(edit);
                    self.redo.clear();
                }
                self.end_model_view();
            }
            _ => (),
        }
        Ok(())
    }
    pub(super) fn model_editor<'a>(
        &'a self,
        en: bool,
        d: &'a Draft,
        v: &'a viewer3d::Viewer,
    ) -> Element<'a, Msg> {
        editor_form(
            en,
            d,
            v,
            self.error.then_some(self.status.as_str()),
            None,
            false,
        )
    }
}

/// Transactional native-window editor. Its board is a single-footprint
/// coupon, not another editor for (or mutable copy of) the PCB document.
pub(crate) struct ModelEditor {
    draft: Draft,
    source: Value,
    original: Option<Value>,
    viewer: viewer3d::Viewer,
    error: Option<String>,
}

impl ModelEditor {
    pub(crate) fn open(w: &Workspace, index: usize) -> Result<Self, String> {
        let b = w.effective_board()?;
        let mut f = b["footprints"]
            .get(index)
            .cloned()
            .ok_or("Selecciona una huella")?;
        let model = f
            .as_object_mut()
            .ok_or("Huella inválida")?
            .remove("model_3d")
            .filter(Value::is_object);
        let mut original = json!({"footprints":[f],"units":"mm",
            "outline":b["outline"],"width_mm":b["width_mm"],"height_mm":b["height_mm"],
            "stackup":b["stackup"],"layers":b["layers"]});
        let draft = Draft {
            index,
            reference: string(&original["footprints"][0], "reference").into(),
            package: string(&original["footprints"][0], "footprint_name").into(),
            fields: pose(model.as_ref()),
            model: model.clone(),
        };
        assign(&mut original, 0, model.as_ref())?;
        let viewer = viewer3d::Viewer::new(&original, Some(0))?;
        assign(&mut original, 0, None)?;
        Ok(Self {
            draft,
            source: original,
            original: model,
            viewer,
            error: None,
        })
    }
    pub(crate) fn index(&self) -> usize {
        self.draft.index
    }
    pub(crate) fn reference(&self) -> &str {
        &self.draft.reference
    }
    pub(crate) fn changed(&self) -> bool {
        self.draft.model != self.original
    }
    pub(crate) fn fail(&mut self, error: String) {
        self.error = Some(error);
    }
    pub(crate) fn camera(&mut self, action: viewer3d::Action) {
        self.viewer.update(action);
    }
    pub(crate) fn view(&self, en: bool, id: window::Id, picking: bool) -> Element<'_, Msg> {
        editor_form(
            en,
            &self.draft,
            &self.viewer,
            self.error.as_deref(),
            Some(id),
            picking,
        )
    }
    pub(crate) fn commit(&self, w: &mut Workspace) -> Result<(), String> {
        if self.draft.model.is_some() {
            pose_values(&self.draft.fields)?;
        }
        let i = self.draft.index;
        let f = w
            .footprint_for_properties(i)
            .ok_or("Ya no está disponible esta huella.")?;
        let before = &self.source["footprints"][0];
        // XY moves do not change local model alignment. Package, rotation,
        // side and another attachment edit all invalidate a stale preview.
        if ["reference", "footprint_name", "side", "angle", "pads"]
            .into_iter()
            .any(|k| f[k] != before[k])
            || w.current_model(i) != self.original.as_ref()
        {
            return Err(
                "La huella o su modelo cambió en la placa. Cerrá y volvé a abrir la alineación."
                    .into(),
            );
        }
        if self.changed() {
            w.edits.push(Edit {
                json: json!({"model_at":i,"model":self.draft.model}),
                shapes: vec![],
            });
            w.redo.clear();
            w.status = "Modelo 3D actualizado · 3D model updated".into();
            w.error = false;
        }
        Ok(())
    }
    fn publish(&mut self, model: Option<Value>) -> Result<(), String> {
        let mut b = self.source.clone();
        assign(&mut b, 0, model.as_ref())?;
        self.viewer.refresh(&b, Some(0))?;
        self.draft.model = model;
        self.error = None;
        Ok(())
    }
    pub(crate) fn choose_step(&mut self, path: &Path) {
        let result = (|| {
            let (model, fields) = load_draft_file(&self.draft, path)?;
            self.publish(Some(model))?;
            self.draft.fields = fields;
            Ok(())
        })();
        if let Err(error) = result {
            self.fail(error);
        }
    }
    pub(crate) fn update(&mut self, action: Action) {
        let result = (|| match action {
            Action::Pose(i, s) if i < 6 => {
                self.draft.fields[i] = s;
                let values = pose_values(&self.draft.fields)?;
                if let Some(mut model) = self.draft.model.clone() {
                    set_pose(&mut model, &values);
                    self.publish(Some(model))?;
                } else {
                    self.error = None;
                }
                Ok(())
            }
            Action::Remove => self.publish(None),
            _ => Ok(()),
        })();
        if let Err(error) = result {
            self.fail(error);
        }
    }
}

fn set_pose(model: &mut Value, values: &[f64; 6]) {
    model["offset"] = json!(&values[..3]);
    model["rotation"] = json!(&values[3..]);
}

fn load_draft_file(d: &Draft, path: &Path) -> Result<(Value, [String; 6]), String> {
    let mut model = import_file(path)?;
    let mut fields = d.fields.clone();
    if let Some(p) = known_alignment(&d.package, string(&model, "name")) {
        fields = std::array::from_fn(|i| if i < 3 { p[i].to_string() } else { "0".into() });
    }
    set_pose(&mut model, &pose_values(&fields)?);
    Ok((model, fields))
}

fn editor_form<'a>(
    en: bool,
    d: &'a Draft,
    viewer: &'a viewer3d::Viewer,
    error: Option<&'a str>,
    id: Option<window::Id>,
    picking: bool,
) -> Element<'a, Msg> {
    let tr = |a: &'static str, b: &'static str| if en { a } else { b };
    let msg = move |a: Action| match id {
        Some(id) => Msg::PcbModel(id, a),
        None => Msg::Physical(Event::Model(a)),
    };
    let control = |widget: &'static str, label: &'static str, action_value: Action| {
        let primary = matches!(action_value, Action::Apply);
        container(dialog_button(label, Some(msg(action_value)), primary))
            .id(container::Id::new(widget))
    };
    let name = d
        .model
        .as_ref()
        .map(|m| string(m, "name"))
        .unwrap_or_default();
    let mut fields = column![
        heading(tr("STEP model", "Modelo STEP")),
        text(format!("{}  ·  {}", d.reference, d.package)).size(15),
        row![
            container(
                text(if name.is_empty() {
                    tr("No model", "Sin modelo")
                } else {
                    name
                })
                .size(13)
            )
            .width(Fill)
            .padding([5, 8])
            .style(|t| container::Style::default()
                .background(crate::ui::theme_surface(t, "panel_brd"))),
            container(dialog_button(
                if picking {
                    tr("Choosing…", "Eligiendo…")
                } else {
                    tr("Choose STEP…", "Elegir STEP…")
                },
                (!picking).then(|| msg(Action::Browse)),
                false,
            ))
            .id(container::Id::new("pcb-model-browse")),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center),
    ]
    .spacing(8);
    let mut pose = column![
        row![
            iced::widget::Space::with_width(105),
            container(text("X").size(12)).width(Fill),
            container(text("Y").size(12)).width(Fill),
            container(text("Z").size(12)).width(Fill),
        ]
        .spacing(5)
    ]
    .spacing(5);
    const ID: [&str; 6] = [
        "pcb-model-offset-x",
        "pcb-model-offset-y",
        "pcb-model-offset-z",
        "pcb-model-angle-x",
        "pcb-model-angle-y",
        "pcb-model-angle-z",
    ];
    for (j, label) in [
        tr("Offset (mm)", "Desplazamiento (mm)"),
        tr("Rotation (°)", "Rotación (°)"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = row![container(text(label).size(12)).width(105)]
            .spacing(5)
            .align_y(iced::Alignment::Center);
        for (i, widget) in ID.iter().enumerate().skip(j * 3).take(3) {
            let step = if j == 0 {
                Step::MM.bounded(-1000., 1000.)
            } else {
                Step::DEG.bounded(-360., 360.)
            };
            r = r.push(
                container(
                    number_input("0", &d.fields[i], step, move |s| msg(Action::Pose(i, s)))
                        .style(field_style)
                        .padding(4)
                        .size(13),
                )
                .id(container::Id::new(*widget))
                .width(Fill),
            );
        }
        pose = pose.push(r);
    }
    fields = fields.push(pose);
    if let Some(error) = error.filter(|s| !s.is_empty()) {
        fields = fields.push(text(error).size(13).color(RED));
    }
    let preview = id.map_or_else(|| viewer.view(en), |id| viewer.view_for_model(en, id));
    let body = row![
        container(scrollable(fields)).width(340).height(Fill),
        preview,
    ]
    .spacing(12)
    .height(Fill);
    let mut footer = row![].spacing(7).align_y(iced::Alignment::Center);
    if d.model.is_some() {
        footer = footer.push(control(
            "pcb-model-remove",
            tr("Remove model", "Quitar modelo"),
            Action::Remove,
        ));
    }
    footer = footer
        .push(iced::widget::horizontal_space())
        .push(control(
            "pcb-model-cancel",
            tr("Cancel", "Cancelar"),
            Action::Cancel,
        ))
        .push(control("pcb-model-ok", tr("OK", "Aceptar"), Action::Apply));
    column![body, footer]
        .height(Fill)
        .padding(12)
        .spacing(10)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    const PCB: &str = "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb";
    fn w() -> Workspace {
        Workspace::open(Path::new(PCB)).unwrap()
    }
    fn m(a: Action) -> Event {
        Event::Model(a)
    }
    fn mesh() -> Value {
        json!({"name":"resistor.stp","vertices":[[-5.08,0.,0.],[5.08,0.,0.],[0.,1.,2.]],"faces":[[0,1,2]],"colors":[[120,30,8]],"offset":[0.,0.,0.],"rotation":[0.,0.,0.]})
    }
    #[test]
    fn breadboard_reads_only_matching_circuit_and_live_step() {
        let mut w = w();
        w.data["source_circuit"] = json!("led.csin");
        let f = &w.board()["footprints"][0];
        let c = json!({"name":f["reference"],"type":f["component_type"],"footprint_name":"old footprint"});
        w.handle(m(Action::Edit(0))).unwrap();
        w.replace_draft(Some(mesh())).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        assert!(w.breadboard_model("other.csin", &c).is_none());
        assert_eq!(
            w.breadboard_model("led.csin", &c).unwrap()["name"],
            "resistor.stp"
        );
        w.replace_footprint(0, "R_0805").unwrap();
        assert!(w.breadboard_model("led.csin", &c).is_none());
        w.handle(Event::Undo).unwrap();
        assert!(w.breadboard_model("led.csin", &c).is_some());
        w.handle(Event::Undo).unwrap();
        assert!(w.breadboard_model("led.csin", &c).is_none());
    }
    #[test]
    fn pcb3d_footprint_replacement_keeps_model_and_uses_live_package_in_editor() {
        let mut w = w();
        w.handle(m(Action::Edit(0))).unwrap();
        w.replace_draft(Some(mesh())).unwrap();
        w.handle(m(Action::Pose(0, "1.25".into()))).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        let previous = w.current_model(0).unwrap().clone();

        w.replace_footprint(0, "R_0805").unwrap();
        let b = w.effective_board().unwrap();
        assert_eq!(b["footprints"][0]["footprint_name"], "R_0805");
        assert_eq!(b["footprints"][0]["model_3d"], previous);
        w.handle(m(Action::Edit(0))).unwrap();
        let d = w.draft_3d.as_ref().unwrap();
        assert_eq!(d.package, "R_0805");
        assert_eq!(d.reference, "R1");
        assert_eq!(d.model.as_ref(), Some(&previous));
        w.handle(m(Action::Cancel)).unwrap();

        let bytes = w.bytes().unwrap();
        let reopened =
            Workspace::from_bytes("footprint-only.kpcb".into(), bytes.clone(), false).unwrap();
        assert_eq!(
            reopened.board()["footprints"][0]["footprint_name"],
            "R_0805"
        );
        assert_eq!(reopened.current_model(0), Some(&previous));
        w.handle(Event::Undo).unwrap();
        let b = w.effective_board().unwrap();
        assert_eq!(b["footprints"][0]["footprint_name"], "R_Axial_P10.16mm");
        assert_eq!(b["footprints"][0]["model_3d"], previous);
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.bytes().unwrap(), bytes);
    }
    #[test]
    fn pcb3d_select_axial_edit_cancel_undo_redo_save_and_reopen() {
        let mut w = w();
        let original = w.source.clone();
        let fp = &w.board()["footprints"][0];
        assert_eq!(fp["footprint_name"], "R_Axial_P10.16mm");
        let center = pcb::mm(fp);
        w.handle(Event::Click(center)).unwrap();
        w.handle(m(Action::Selected)).unwrap();
        assert_eq!(w.draft_3d.as_ref().unwrap().index, 0);
        w.replace_draft(Some(mesh())).unwrap();
        w.handle(m(Action::Pose(0, "1.25".into()))).unwrap();
        w.handle(m(Action::Pose(4, "90".into()))).unwrap();
        assert_eq!(w.bytes().unwrap(), original);
        w.handle(m(Action::Cancel)).unwrap();
        assert!(!w.dirty());
        w.handle(m(Action::Edit(0))).unwrap();
        w.replace_draft(Some(mesh())).unwrap();
        w.handle(m(Action::Pose(0, "1.25".into()))).unwrap();
        w.handle(m(Action::Pose(4, "90".into()))).unwrap();
        w.handle(m(Action::Pose(5, "-".into()))).unwrap_err();
        w.handle(m(Action::Apply)).unwrap_err();
        assert!(w.draft_3d.is_some());
        w.handle(m(Action::Pose(5, "-18".into()))).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        let bytes = w.bytes().unwrap();
        assert!(w.dirty());
        let mut check: Value = serde_json::from_slice(&bytes).unwrap();
        let model = check["board"]["footprints"][0]
            .as_object_mut()
            .unwrap()
            .remove("model_3d")
            .unwrap();
        assert_eq!(check, w.data);
        assert_eq!(model["offset"], json!([1.25, 0., 0.]));
        assert_eq!(model["rotation"], json!([0., 90., -18.]));
        assert_eq!(model["faces"], mesh()["faces"]);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), original);
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.bytes().unwrap(), bytes);
        // No original STEP or helper exists. The real file-open entry point
        // must restore the model from the saved project alone.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("resistor.kpcb");
        atomic_write(&path, &bytes).unwrap();
        let mut w = Workspace::open(&path).unwrap();
        w.handle(Event::Preview3d).unwrap();
        w.handle(Event::Close3d).unwrap();
        w.handle(m(Action::Edit(0))).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        assert!(!w.dirty());
        w.handle(m(Action::Edit(0))).unwrap();
        w.handle(m(Action::Remove)).unwrap();
        w.handle(m(Action::Cancel)).unwrap();
        assert_eq!(w.bytes().unwrap(), bytes);
        w.handle(m(Action::Edit(0))).unwrap();
        w.handle(m(Action::Remove)).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        assert!(
            w.effective_board().unwrap()["footprints"][0]
                .get("model_3d")
                .is_none()
        );
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), bytes);
    }
    #[test]
    fn pcb3d_import_explicit_step_in_mm_remove_source_reopen_mesh() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("sideways.STEP");
        let step="ISO-10303-21;HEADER;FILE_DESCRIPTION(('NODALAB test'),'2;1');ENDSEC;DATA;
        #1=SHAPE_REPRESENTATION('',(#2),#30);#2=FACETED_BREP('',#3);
        #3=CLOSED_SHELL('',(#4));#4=FACE('',(#5));#5=FACE_OUTER_BOUND('',#6,.T.);
        #6=POLY_LOOP('',(#7,#8,#9));#7=CARTESIAN_POINT('',(0.,0.,0.));
        #8=CARTESIAN_POINT('',(10.,0.,0.));#9=CARTESIAN_POINT('',(0.,2.,3.));
        #30=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#31)) REPRESENTATION_CONTEXT('',''));
        #31=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));ENDSEC;END-ISO-10303-21;";
        std::fs::write(&src, step).unwrap();
        let mut w = w();
        w.handle(m(Action::Edit(0))).unwrap();
        w.choose_step(&src).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        let pcb = dir.path().join("embedded.kpcb");
        atomic_write(&pcb, &w.bytes().unwrap()).unwrap();
        std::fs::remove_file(src).unwrap(); // disposable test fixture only
        let mut w = Workspace::open(&pcb).unwrap();
        w.handle(m(Action::Edit(0))).unwrap();
        let model = w.current_model(0).unwrap();
        assert_eq!(model["name"], "sideways.STEP");
        assert_eq!(model["colors"], json!([[153, 157, 163]]));
        let mut pts = list(model, "vertices").to_vec();
        pts.sort_by_key(|p| p.to_string());
        let mut expected = vec![
            json!([-5., 1., 0.]),
            json!([5., 1., 0.]),
            json!([-5., -1., 3.]),
        ];
        expected.sort_by_key(|p| p.to_string());
        assert_eq!(pts, expected);
        assert_eq!(model["faces"].as_array().unwrap().len(), 1);
        w.handle(Event::Esc).unwrap();
        w.handle(Event::Preview3d).unwrap();
    }
    #[test]
    fn pcb3d_rejected_file_preserves_old_model_and_app_can_cancel() {
        let mut w = w();
        w.handle(m(Action::Edit(0))).unwrap();
        w.replace_draft(Some(mesh())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("damaged.stp");
        std::fs::write(&bad, b"Not a STEP model").unwrap();
        assert!(w.choose_step(&bad).is_err());
        assert_eq!(w.draft_3d.as_ref().unwrap().model, Some(mesh()));
        assert!(w.choose_step(&dir.path().join("data.kpcb")).is_err());
        w.handle(Event::Esc).unwrap();
        assert!(!w.dirty());
    }
    #[test]
    fn pcb3d_app_routes_toolbar_menu_m_escape_and_undo_without_touching_2d_camera() {
        let mut fixture = w();
        fixture.handle(m(Action::Edit(0))).unwrap();
        fixture.replace_draft(Some(mesh())).unwrap();
        fixture.handle(m(Action::Apply)).unwrap();
        let fixture =
            Workspace::from_bytes("model-test.kpcb".into(), fixture.bytes().unwrap(), false)
                .unwrap();
        let mut app = App::new();
        app.replace_physical(fixture);
        let center = pcb::mm(&app.physical.as_ref().unwrap().board()["footprints"][0]);
        let viewport = app.physical.as_ref().unwrap().viewport;
        let _ = app.update(Msg::Physical(Event::Click(center)));
        let _ = app.update(Msg::Hotkey("M".into()));
        let model = app.pcb_model_window().unwrap();
        assert!(!app.physical.as_ref().unwrap().viewing_3d());
        let _ = app.update(Msg::PcbModel(model, Action::Pose(0, "0.25".into())));
        let _ = app.update(Msg::PcbModel(model, Action::Apply));
        assert!(app.pcb_model_window().is_none());
        let preview = app
            .menu_items("tools")
            .into_iter()
            .find(|(_, m)| matches!(m, Msg::Physical(Event::Preview3d)))
            .unwrap()
            .1;
        let _ = app.update(preview);
        let id = app.pcb3d_window().unwrap();
        assert!(app.physical.as_ref().unwrap().viewer_3d.is_none());
        let _ = app.update(Msg::Pcb3d(id, View3dAction::Orbit(8., 3.)));
        let _ = app.update(Msg::WindowShortcut(id, Box::new(Msg::Dismiss)));
        assert!(app.pcb3d_window().is_none());
        let w = app.physical.as_ref().unwrap();
        assert!(w.viewer_3d.is_none());
        assert_eq!(w.viewport.zoom, viewport.zoom);
        assert_eq!(w.viewport.center, viewport.center);
        let _ = app.update(Msg::Undo);
        assert!(!app.physical.as_ref().unwrap().dirty());
    }
    #[test]
    fn pcb3d_catalog_alignment_only_for_exact_package_and_model() {
        assert_eq!(
            known_alignment("RT1 2W06 WOG P5.08x5.08", "rt1_2w06_wog_p5.08x5.08.STP"),
            Some([0.001, -0.361, 0.])
        );
        assert_eq!(
            known_alignment("R_Axial_P10.16mm", "rt1_2w06_wog_p5.08x5.08.STP"),
            None
        );
        assert_eq!(
            known_alignment("RT1 2W06 WOG P5.08x5.08", "unrelated.step"),
            None
        );
    }
    // Explicit local input keeps the user's components out of portable test fixtures.
    #[test]
    fn pcb3d_real_axial_step_import_to_portable_board() {
        let Some(path) = std::env::var_os("NODALAB_QA_AXIAL_STEP") else {
            return;
        };
        let path = Path::new(&path);
        let mut w = w();
        w.handle(m(Action::Edit(0))).unwrap();
        w.choose_step(path).unwrap();
        w.handle(m(Action::Apply)).unwrap();
        let board = w.effective_board().unwrap();
        let model = &board["footprints"][0]["model_3d"];
        let verts = list(model, "vertices");
        assert!(verts.len() > 30);
        assert_eq!(list(model, "faces").len(), list(model, "colors").len());
        let colors = list(model, "colors")
            .iter()
            .map(|rgb| std::array::from_fn::<_, 3, _>(|i| rgb[i].as_u64().unwrap()))
            .collect::<HashSet<_>>();
        assert!(colors.len() >= 5, "keep the striped model's face colors");
        let below = verts
            .iter()
            .filter(|p| p[2].as_f64().unwrap() < -0.1)
            .collect::<Vec<_>>();
        assert!(!below.is_empty(), "Pins must enter the PCB");
        // The legs (not the body edges) must land in the two pads at ±5.08 mm.
        for x in [-5.08, 5.08] {
            assert!(
                below
                    .iter()
                    .any(|p| (p[0].as_f64().unwrap() - x).abs() < 0.4
                        && p[1].as_f64().unwrap().abs() < 0.4)
            );
        }
        let out = w.bytes().unwrap();
        assert!(!String::from_utf8_lossy(&out).contains("/Downloads/"));
        let reopened = Workspace::from_bytes("r.kpcb".into(), out.clone(), false).unwrap();
        assert_eq!(reopened.current_model(0), Some(model));
        crate::tests::fixture("model-3d-axial.kpcb", &out);
    }
}
