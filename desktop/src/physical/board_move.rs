// SPDX-License-Identifier: MIT
//! Uniform PCB translation. Geometry inside a footprint/STEP/image uses
//! local coordinates; only its world-space anchor moves.
use super::*;

// Point-in-time source for all workspace geometry. The journal remains
// authoritative for undo/redo; normal edits read just the suffix after this.
pub(super) struct Rebased {
    pub(super) after: usize,
    pub(super) board: Value,
}

const POSITION_KEYS: &[&str] = &["footprints", "vias", "texts", "silk_images"];
const PATH_KEYS: &[&str] = &["tracks", "zones"];
const BOARD_KEYS: &[&str] = &[
    "units",
    "warnings",
    "width_mm",
    "height_mm",
    "outline",
    "stackup",
    "flex",
    "before_flex",
    "layers",
    "rules",
    "footprints",
    "vias",
    "texts",
    "silk_images",
    "tracks",
    "zones",
];

fn non_empty_structured(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty()) || v.as_object().is_some_and(|o| !o.is_empty())
}

fn at(v: &Value, fallback: f64) -> Result<f64, String> {
    if v.is_null() {
        return Ok(fallback);
    }
    v.as_f64()
        .filter(|x| x.is_finite() && x.abs() <= 1e9)
        .ok_or_else(|| "Coordenada de placa inválida".into())
}
fn moved(v: f64, d: f64) -> Result<Value, String> {
    let u = v + d;
    if !u.is_finite() || u.abs() > 1e9 {
        return Err("Movimiento de placa fuera de rango".into());
    }
    Ok(json!(if u == 0. { 0. } else { u }))
}

pub(super) fn apply(b: &mut Value, delta: &Value) -> Result<(), String> {
    let (dx, dy): Pt =
        serde_json::from_value(delta.clone()).map_err(|_| "Desplazamiento de placa inválido")?;
    let root = b.as_object().ok_or("Placa inválida")?;
    if let Some((key, _)) = root
        .iter()
        .find(|(key, value)| !BOARD_KEYS.contains(&key.as_str()) && non_empty_structured(value))
    {
        return Err(format!(
            "No se movió la placa: contiene geometría no reconocida ({key})."
        ));
    }
    if !b["outline"].is_null() && !b["outline"].is_array() {
        return Err("No se movió la placa: el contorno no tiene un formato reconocido.".into());
    }
    let [x, y, w, h] = pcb::outline_rect(b)?;
    b["outline"] = json!([moved(x, dx)?, moved(y, dy)?, w, h]);
    for &kind in POSITION_KEYS {
        if b[kind].is_null() {
            continue;
        }
        let data = b[kind]
            .as_array_mut()
            .ok_or_else(|| format!("Registros inválidos: {kind}"))?;
        for record in data {
            if !record.is_object() {
                return Err(format!("Geometría inválida: {kind}"));
            }
            let (x, y) = (at(&record["x_mm"], 0.)?, at(&record["y_mm"], 0.)?);
            record["x_mm"] = moved(x, dx)?;
            record["y_mm"] = moved(y, dy)?;
        }
    }
    for &kind in PATH_KEYS {
        if b[kind].is_null() {
            continue;
        }
        let data = b[kind]
            .as_array_mut()
            .ok_or_else(|| format!("Registros inválidos: {kind}"))?;
        for record in data {
            let Some(points) = record["points"].as_array_mut() else {
                return Err(format!("Geometría inválida: {kind}"));
            };
            if points.len() < 2 {
                return Err(format!("Geometría incompleta: {kind}"));
            }
            for p in points {
                let xy = p
                    .as_array_mut()
                    .filter(|v| v.len() == 2)
                    .ok_or_else(|| format!("Punto no reconocido en {kind}"))?;
                if xy.iter().any(Value::is_null) {
                    return Err(format!("Punto no reconocido en {kind}"));
                }
                xy[0] = moved(at(&xy[0], 0.)?, dx)?;
                xy[1] = moved(at(&xy[1], 0.)?, dy)?;
            }
        }
    }
    Ok(())
}

struct Snapshot {
    board: Value,
    base: Vec<Shape>,
    via: via::Tool,
    trace: tracks::Tool,
    silk: Vec<pcb_text::InkText>,
}

impl Snapshot {
    fn prepare(board: Value) -> Result<Self, String> {
        let base = pcb::render(&board)?;
        let via = via::Tool::from_board(&board);
        let trace = tracks::Tool::from_board(&board)?;
        let silk = list(&board, "texts")
            .iter()
            .cloned()
            .map(pcb_text::InkText::from)
            .collect::<Result<_, _>>()?;
        if base
            .iter()
            .chain(&via.shapes)
            .chain(&trace.shapes)
            .any(|shape| {
                !shape.width.is_finite()
                    || shape.width.abs() > 1e12
                    || shape
                        .points
                        .iter()
                        .any(|p| !(p.0.abs() <= 1e12 && p.1.abs() <= 1e12))
            })
        {
            return Err("Movimiento de placa fuera del intervalo de visualización".into());
        }
        Ok(Self {
            board,
            base,
            via,
            trace,
            silk,
        })
    }
}

impl Workspace {
    pub(super) fn inside_whole_board(&self, p: Pt) -> bool {
        self.whole_selected
            && !self.hidden.contains("Edge.Cuts")
            && self
                .board_outline()
                .is_ok_and(|[l, t, r, b]| p.0 >= l && p.0 <= r && p.1 >= t && p.1 <= b)
    }
    pub(super) fn rebuild_board_snapshot(&mut self) -> Result<(), String> {
        let mut after = self.source_board().clone();
        Self::replay_board_edits(&mut after, &self.edits)?;
        let snapshot = Snapshot::prepare(after)?;
        self.install_rebased(snapshot)
    }
    fn install_rebased(&mut self, snapshot: Snapshot) -> Result<(), String> {
        let Snapshot {
            board,
            base,
            via,
            trace,
            silk,
        } = snapshot;
        self.rebased = (!self.edits.is_empty()).then_some(Rebased {
            after: self.edits.len(),
            board,
        });
        self.base = base;
        self.footprint_moves.clear();
        self.footprint_replacements.clear();
        self.via = via;
        self.trace = trace;
        self.silk_texts = silk;
        self.text_draft = None;
        self.sync_outline_editor()?;
        self.sync_pcb_color_inspector();
        self.update_guides();
        self.cache.clear();
        Ok(())
    }
    pub(super) fn translate_board_layout(&mut self, dest: Pt) -> Result<(), String> {
        if self.mask
            || self.mode != Mode::Inspect
            || !self.whole_selected
            || self.hidden.contains("Edge.Cuts")
        {
            return Ok(());
        }
        let [x, y, ..] = self.board_outline()?;
        let shifted = self.snap_placement(dest);
        let delta = (shifted.0 - x, shifted.1 - y);
        if delta == (0., 0.) {
            return Ok(());
        }
        let change = json!(delta);
        let mut after = self.effective_board()?;
        apply(&mut after, &change)?;
        let snapshot = Snapshot::prepare(after)?;
        self.edits.push(Edit {
            json: json!({"board_translate":change}),
            shapes: vec![],
        });
        self.redo.clear();
        self.install_rebased(snapshot)?;
        self.status = "Placa completa movida · Whole PCB moved".into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original() -> Value {
        json!({"format":"nodalab-pcb","outside_board":{"notes":"preserve"},"board":{
        "units":"mm","width_mm":40,"height_mm":30,"outline":[1,-3,40,30],
        "rules":{"edge_clearance_mm":0.25}, "stackup":[{"name":"F.Cu","material":"Copper","thickness":0.035},
                         {"name":"Dielectric1","material":"FR-4","thickness":1.53,"relative_permittivity":4.2},
                         {"name":"B.Cu","material":"Copper","thickness":0.035}],
        "layers":[{"name":"F.SilkS","layer_type":"silk","enabled":true,"color":"#B4A080"}],
        "footprints":[{"reference":"R1","value":"330 Ω","x_mm":10,"y_mm":11,"width_mm":4,"height_mm":1,
            "angle":90,"side":"B.Cu","silkscreen":[{"kind":"line","points":[[0,0],[2,0]]}],
            "pads":[{"number":1,"x_mm":0,"y_mm":0,"width_mm":1,"height_mm":1,"net":"N","layers":["F.Cu","B.Cu"],"drill_mm":0.4}],
            "model_3d":{"name":"R.stp","vertices":[[-2,0,0],[2,0,0],[0,1,2]],"faces":[[0,1,2]],
                "colors":[[120,30,8]],"offset":[0.1,0.2,0.3],"rotation":[5,10,15]}}],
            "tracks":[{"layer":"B.Cu","net":"N","width_mm":0.3,"points":[[10,11],[17,11],[20,15]]}],
            "vias":[{"x_mm":20,"y_mm":15,"net":"N","drill_mm":0.35,"diameter_mm":0.7}],
            "texts":[{"text":"R1 330 Ω","font_family":"NormStroke","layer":"B.SilkS","x_mm":18,"y_mm":9,
                "size_mm":1.2,"width_mm":0.15,"angle":28}],
            "silk_images":[{"layer":"F.SilkS","x_mm":23,"y_mm":14,"width_mm":2,"angle":90,
                "rows":2,"columns":2,"rectangles":[[0,0,2,1]]}],
            "zones":[{"name":"fill","layer":"B.Cu","net":"N","points":[[5,2],[16,2],[16,8]],"keepout":false},
                {"name":"keepout","layer":"F.Cu","points":[[21,3],[33,3],[33,7]],"keepout":true}]
        }})
    }
    fn workspace(board: &Value) -> Workspace {
        Workspace::from_bytes(
            "test.kpcb".into(),
            serde_json::to_vec(board).unwrap(),
            false,
        )
        .unwrap()
    }
    fn pos(raw: &Value) -> Pt {
        serde_json::from_value(raw.clone()).unwrap()
    }
    fn translated(from: &Value, to: &Value) {
        let shift = |(x, y): Pt| (x + 4., y + 7.);
        assert_eq!(
            serde_json::from_value::<[f64; 4]>(to["outline"].clone()).unwrap(),
            [7., 5., 40., 30.]
        );
        for key in POSITION_KEYS {
            let a = list(from, key);
            let b = list(to, key);
            assert_eq!(a.len(), b.len());
            for (left, right) in a.iter().zip(b) {
                assert_eq!(pcb::mm(right), shift(pcb::mm(left)), "{key}");
                let mut right = right.clone();
                right["x_mm"] = left["x_mm"].clone();
                right["y_mm"] = left["y_mm"].clone();
                assert_eq!(left, &right);
            }
        }
        for key in PATH_KEYS {
            let a = list(from, key);
            let b = list(to, key);
            assert_eq!(a.len(), b.len());
            for (left, right) in a.iter().zip(b) {
                assert_eq!(
                    list(left, "points")
                        .iter()
                        .map(|p| shift(pos(p)))
                        .collect::<Vec<_>>(),
                    list(right, "points").iter().map(pos).collect::<Vec<_>>()
                );
                let mut right = right.clone();
                right["points"] = left["points"].clone();
                assert_eq!(left, &right);
            }
        }
        for key in ["rules", "layers", "stackup", "width_mm", "height_mm"] {
            assert_eq!(from[key], to[key]);
        }
    }

    #[test]
    fn pcb_board_move_preserves_geometry_and_history_across_rebase_and_reopen() {
        let raw = original();
        let mut w = workspace(&raw);
        let original = w.bytes().unwrap();
        let camera = (w.viewport.center, w.viewport.span, w.viewport.zoom);
        let mut states = vec![w.effective_board().unwrap()];
        w.event(Event::Click((1., 10.)));
        w.event(Event::MoveBoardOutline((3., -2.)));
        assert_eq!(w.board_outline().unwrap(), [3., -2., 43., 28.]);
        states.push(w.effective_board().unwrap());
        w.event(Event::Click((10., 11.)));
        w.event(Event::MoveFootprint(0, (12., 11.)));
        assert_eq!(w.footprint_center(0), Some((12., 11.)));
        states.push(w.effective_board().unwrap());
        w.event(Event::Click((15., 11.)));
        w.event(Event::MoveTrack(0, (1., 0.)));
        assert!(!w.error, "{}", w.status);
        states.push(w.effective_board().unwrap());
        // Add a standalone two-layer via via the real tool so the translation
        // must fold journal additions as well as original geometry.
        w.event(Event::BeginThroughVia);
        assert!(!w.error, "{}", w.status);
        w.event(Event::Via(via::Action::Net("N".into())));
        w.event(Event::Click((29., 21.)));
        assert!(!w.error, "{}", w.status);
        assert_eq!(w.vias_now().count(), 2);
        states.push(w.effective_board().unwrap());
        let before = states.last().unwrap();
        let guides = w.airwires.clone();
        let text_bounds = w.silk_texts[0].bounds;
        let before_3d = w.assembly_viewer().unwrap().frame_rgba(220, 180);
        let board_colors = w
            .pcb_palette()
            .iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect::<BTreeMap<_, _>>();
        let old_n = w.edits.len();
        w.event(Event::MarqueeFootprints((1., -4.), (45., 30.)));
        assert!(w.whole_selected);
        assert_eq!(w.edits.len(), old_n);
        w.event(Event::MoveWholeBoard((7., 5.)));
        assert!(!w.error, "{}", w.status);
        assert_eq!(w.edits.len(), old_n + 1);
        assert_eq!(
            w.edits.last().unwrap().json["board_translate"],
            json!([4., 7.])
        );
        assert_eq!(
            (w.viewport.center, w.viewport.span, w.viewport.zoom),
            camera
        );
        let after = w.effective_board().unwrap();
        translated(before, &after);
        let after_3d = w.assembly_viewer().unwrap().frame_rgba(220, 180);
        assert_eq!(
            before_3d, after_3d,
            "uniform translation must preserve the rendered relative 3D assembly"
        );
        assert_eq!(w.footprint_center(0), Some((16., 18.)));
        assert_eq!(w.through_via_center(0), Some((24., 22.)));
        assert_eq!(w.through_via_center(1), Some((33., 28.)));
        assert_eq!(w.base[0].bounds, [7., 5., 47., 35.]);
        assert_eq!(w.tracks_now().next(), Some(&after["tracks"][0]));
        assert_eq!(
            w.pcb_palette()
                .iter()
                .map(|(k, v)| (k.to_string(), *v))
                .collect::<BTreeMap<_, _>>(),
            board_colors
        );
        for (i, &coord) in w.silk_texts[0].bounds.iter().enumerate() {
            assert!((coord - text_bounds[i] - [4., 7.][i % 2]).abs() < 1e-8);
        }
        assert_eq!(
            w.airwires,
            guides.map(|old| old
                .into_iter()
                .map(|line| line.map(|(x, y)| (x + 4., y + 7.)))
                .collect())
        );
        states.push(after);
        // Independent move after the rebase reads the new center and journal
        // suffix, while retaining the original footprint's pad/mesh pose.
        w.event(Event::Esc);
        w.event(Event::Click((16., 18.)));
        w.event(Event::MoveFootprint(0, (17., 19.)));
        assert_eq!(w.footprint_center(0), Some((17., 19.)));
        states.push(w.effective_board().unwrap());
        let saved = w.bytes().unwrap();
        let saved_json: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved_json["outside_board"], raw["outside_board"]);
        let reopened = Workspace::from_bytes("reopen.kpcb".into(), saved.clone(), false).unwrap();
        assert_eq!(reopened.effective_board().unwrap(), *states.last().unwrap());
        assert_eq!(reopened.airwires, w.airwires);
        assert_eq!(
            reopened.assembly_viewer().unwrap().frame_rgba(220, 180),
            w.assembly_viewer().unwrap().frame_rgba(220, 180)
        );
        assert_eq!(w.edits.len() + 1, states.len());
        for expected in states[..states.len() - 1].iter().rev() {
            w.event(Event::Undo);
            assert!(!w.error, "{}", w.status);
            assert_eq!(w.effective_board().unwrap(), *expected);
            assert_eq!(w.board_outline().unwrap(), pcb::outline(expected).unwrap());
            assert_eq!(
                w.footprint_center(0),
                Some(pcb::mm(&expected["footprints"][0]))
            );
            assert_eq!(w.tracks_now().next(), Some(&expected["tracks"][0]));
        }
        assert_eq!(w.bytes().unwrap(), original);
        assert!(!w.dirty());
        for expected in &states[1..] {
            w.event(Event::Redo);
            assert!(!w.error, "{}", w.status);
            assert_eq!(w.effective_board().unwrap(), *expected);
        }
        assert_eq!(w.bytes().unwrap(), saved);
        assert_eq!(w.source, original);
    }

    #[test]
    fn pcb_board_move_rejects_unrecognized_geometry_without_changing_any_record() {
        let mut original = original();
        original["board"]["future_geometry"] = json!([{"point":[2,3]}]);
        let mut w = workspace(&original);
        let pristine = w.bytes().unwrap();
        w.event(Event::MarqueeFootprints((1., -4.), (45., 30.)));
        w.event(Event::MoveWholeBoard((7., 5.)));
        assert!(w.error);
        assert!(w.status.contains("future_geometry"));
        assert_eq!(w.bytes().unwrap(), pristine);
        assert!(w.edits.is_empty());
        assert!(w.redo.is_empty());
        assert!(!w.dirty());
        assert_eq!(w.board_outline().unwrap(), [1., -3., 41., 27.]);
        // Rendering older or future outlines may fall back to dimensions;
        // a destructive edit must not overwrite the unrecognized input.
        original["board"]
            .as_object_mut()
            .unwrap()
            .remove("future_geometry");
        original["board"]["outline"] = json!({"polygon":[[3,-2],[43,-2],[30,28]]});
        let mut w = workspace(&original);
        let pristine = w.bytes().unwrap();
        w.event(Event::MarqueeFootprints((-2., -2.), (42., 32.)));
        w.event(Event::MoveWholeBoard((7., 5.)));
        assert!(w.error && w.status.contains("contorno"));
        assert_eq!(w.bytes().unwrap(), pristine);
        assert!(w.edits.is_empty());
    }
}
