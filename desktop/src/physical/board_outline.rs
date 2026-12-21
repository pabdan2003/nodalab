// SPDX-License-Identifier: MIT
//! Edit the rectangular KPCB substrate without transforming mounted objects.
use super::*;

pub(super) const MIN_SIZE: f64 = 2.4; // The Qt editor's draggable resize minimum.
pub(super) const MAX_SIZE: f64 = 10_000.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    Width,
    Height,
}
impl Dimension {
    fn axis(self) -> usize {
        usize::from(self == Self::Height)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}
const HANDLES: [Handle; 8] = [
    Handle::Nw,
    Handle::N,
    Handle::Ne,
    Handle::E,
    Handle::Se,
    Handle::S,
    Handle::Sw,
    Handle::W,
];

impl Handle {
    fn anchor(self, [x, y, r, b]: [f64; 4]) -> Pt {
        let mx = (x + r) * 0.5;
        let my = (y + b) * 0.5;
        match self {
            Self::Nw => (x, y),
            Self::N => (mx, y),
            Self::Ne => (r, y),
            Self::E => (r, my),
            Self::Se => (r, b),
            Self::S => (mx, b),
            Self::Sw => (x, b),
            Self::W => (x, my),
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    pub(super) selected: bool,
    values: [String; 2],
    invalid: [bool; 2],
    typing: Option<(Dimension, usize, [f64; 4])>,
}

fn bounds([x, y, w, h]: [f64; 4]) -> [f64; 4] {
    [x, y, x + w, y + h]
}

fn valid([x, y, w, h]: [f64; 4]) -> bool {
    x.is_finite()
        && y.is_finite()
        && x.abs() <= 1e9
        && y.abs() <= 1e9
        && w > 0.
        && h > 0.
        && w <= MAX_SIZE
        && h <= MAX_SIZE
}

fn resized([x, y, w, h]: [f64; 4], handle: Handle, (dx, dy): Pt) -> [f64; 4] {
    let (mut l, mut t, mut width, mut height) = (x, y, w, h);
    if matches!(handle, Handle::Nw | Handle::W | Handle::Sw) {
        width = (w - dx).clamp(MIN_SIZE, MAX_SIZE);
        l = x + (w - width);
    } else if matches!(handle, Handle::Ne | Handle::E | Handle::Se) {
        width = (w + dx).clamp(MIN_SIZE, MAX_SIZE);
    }
    if matches!(handle, Handle::Nw | Handle::N | Handle::Ne) {
        height = (h - dy).clamp(MIN_SIZE, MAX_SIZE);
        t = y + (h - height);
    } else if matches!(handle, Handle::Sw | Handle::S | Handle::Se) {
        height = (h + dy).clamp(MIN_SIZE, MAX_SIZE);
    }
    [l, t, width, height]
}

pub(super) fn write(board: &mut Value, value: &Value) -> Result<(), String> {
    let rect: [f64; 4] =
        serde_json::from_value(value.clone()).map_err(|_| "Invalid board outline")?;
    if !valid(rect) {
        return Err("Invalid board outline".into());
    }
    let old = pcb::outline_rect(board)?;
    board["outline"] = value.clone();
    if rect[2..] != old[2..] {
        board["width_mm"] = json!(rect[2]);
        board["height_mm"] = json!(rect[3]);
    }
    Ok(())
}

impl Workspace {
    fn outline_rect_now(&self) -> Result<[f64; 4], String> {
        if let Some(v) = self
            .pcb_edits()
            .iter()
            .rev()
            .find_map(|e| e.json.get("board_outline"))
        {
            serde_json::from_value(v.clone()).map_err(|_| "Invalid board outline".into())
        } else {
            pcb::outline_rect(self.board())
        }
    }
    pub(super) fn board_outline(&self) -> Result<[f64; 4], String> {
        self.outline_rect_now().map(bounds)
    }
    pub(super) fn sync_outline_editor(&mut self) -> Result<(), String> {
        let [_, _, w, h] = self.outline_rect_now()?;
        self.outline_editor.values = [w.to_string(), h.to_string()];
        self.outline_editor.invalid = [false; 2];
        self.outline_editor.typing = None;
        Ok(())
    }
    pub(super) fn finish_outline_dimension(&mut self) {
        self.outline_editor.typing = None;
    }
    pub(super) fn outline_dimension(&self, d: Dimension) -> Option<(&str, bool)> {
        (!self.mask).then(|| {
            let i = d.axis();
            (
                self.outline_editor.values[i].as_str(),
                self.outline_editor.invalid[i],
            )
        })
    }
    pub(super) fn select_board_outline(&mut self, on: bool) -> Result<(), String> {
        self.outline_editor.selected = on && !self.mask;
        if self.outline_editor.selected {
            self.sync_outline_editor()?;
            self.inspector = Inspector::Board;
        }
        Ok(())
    }
    pub(super) fn hit_board_edge(&self, p: Pt) -> bool {
        if self.mask || self.hidden.contains("Edge.Cuts") {
            return false;
        }
        if let Ok([x, y, r, b]) = self.board_outline() {
            let reach = 0.7_f64.min((r - x).min(b - y) * 0.2);
            let outer =
                p.0 >= x - reach && p.0 <= r + reach && p.1 >= y - reach && p.1 <= b + reach;
            let inner = p.0 > x + reach && p.0 < r - reach && p.1 > y + reach && p.1 < b - reach;
            outer && !inner
        } else {
            false
        }
    }
    pub(super) fn resize_handles(&self) -> Option<[(Handle, Pt); 8]> {
        if self.mask || !self.outline_editor.selected || self.hidden.contains("Edge.Cuts") {
            return None;
        }
        let r = self.board_outline().ok()?;
        Some(HANDLES.map(|h| (h, h.anchor(r))))
    }
    pub(super) fn hit_outline_handle(&self, p: Pt, reach: f64) -> Option<Handle> {
        self.resize_handles()?
            .into_iter()
            .map(|(handle, at)| (handle, distance(p, at)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(h, _)| h)
    }
    pub(super) fn outline_anchor(&self, handle: Handle) -> Option<Pt> {
        self.board_outline().ok().map(|r| handle.anchor(r))
    }
    pub(super) fn preview_outline_move(&self, dest: Pt) -> Option<[f64; 4]> {
        let [_, _, w, h] = self.outline_rect_now().ok()?;
        let (x, y) = self.snap_placement(dest);
        let r = [x, y, w, h];
        valid(r).then(|| bounds(r))
    }
    fn outline_resize_candidate(&self, handle: Handle, delta: Pt) -> Option<[f64; 4]> {
        if !delta.0.is_finite() || !delta.1.is_finite() {
            return None;
        }
        let old = self.outline_rect_now().ok()?;
        let d = self.snap_placement(delta);
        if d == (0., 0.) {
            return Some(old);
        }
        let r = resized(old, handle, d);
        valid(r).then_some(r)
    }
    pub(super) fn preview_outline_resize(&self, handle: Handle, delta: Pt) -> Option<[f64; 4]> {
        self.outline_resize_candidate(handle, delta).map(bounds)
    }
    fn update_outline_shape(&mut self, rect: [f64; 4]) -> Result<(), String> {
        let [x, y, u, v] = bounds(rect);
        let shape = self
            .base
            .first_mut()
            .filter(|s| s.layer == "Edge.Cuts")
            .ok_or("Missing board contour")?;
        shape.points = vec![(x, y), (u, y), (u, v), (x, v), (x, y)];
        shape.bounds = [x, y, u, v];
        Ok(())
    }
    pub(super) fn refresh_board_outline(&mut self) -> Result<(), String> {
        let r = self.outline_rect_now()?;
        self.update_outline_shape(r)?;
        self.sync_outline_editor()
    }
    fn commit_outline(&mut self, next: [f64; 4], field: Option<Dimension>) -> Result<(), String> {
        let old = self.outline_rect_now()?;
        if old == next {
            return Ok(());
        }
        if !valid(next) {
            return Err("Invalid board outline · Contorno inválido".into());
        }
        self.update_outline_shape(next)?;
        let edit = Edit {
            json: json!({"board_outline":next}),
            shapes: vec![],
        };
        let typing = self
            .outline_editor
            .typing
            .filter(|(d, i, _)| Some(*d) == field && self.edits.len() == *i + 1);
        self.outline_editor.typing = match typing {
            Some((_, _, before)) if before == next => {
                self.edits.pop();
                None
            }
            Some((d, i, before)) => {
                self.edits[i] = edit;
                Some((d, i, before))
            }
            None => {
                let index = self.edits.len();
                self.edits.push(edit);
                field.map(|d| (d, index, old))
            }
        };
        self.redo.clear();
        self.update_guides();
        self.status = "Contorno actualizado. Las huellas, pistas y vías no se movieron.".into();
        Ok(())
    }
    pub(super) fn move_board_outline(&mut self, dest: Pt) -> Result<(), String> {
        if self.mode != Mode::Inspect || !self.outline_editor.selected {
            return Ok(());
        }
        let [_, _, w, h] = self.outline_rect_now()?;
        let (x, y) = self.snap_placement(dest);
        self.commit_outline([x, y, w, h], None)?;
        self.sync_outline_editor()
    }
    pub(super) fn resize_board_outline(&mut self, handle: Handle, delta: Pt) -> Result<(), String> {
        if self.mode != Mode::Inspect || !self.outline_editor.selected {
            return Ok(());
        }
        let next = self
            .outline_resize_candidate(handle, delta)
            .ok_or("Invalid board dimensions")?;
        self.commit_outline(next, None)?;
        self.sync_outline_editor()
    }
    pub(super) fn change_outline_dimension(
        &mut self,
        d: Dimension,
        value: String,
    ) -> Result<(), String> {
        let n = d.axis();
        self.outline_editor.values[n] = value.chars().take(32).collect();
        let size = self.outline_editor.values[n]
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|s| (MIN_SIZE..=MAX_SIZE).contains(s));
        self.outline_editor.invalid[n] = size.is_none();
        let Some(size) = size else {
            return Ok(());
        };
        let mut rect = self.outline_rect_now()?;
        rect[n + 2] = size;
        self.commit_outline(rect, Some(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Value {
        json!({"format":"nodalab-pcb","future_project":{"record":123},"board":{
            "units":"mm","outline":[4.25,-2.5,36.5,24.75],"width_mm":36.5,"height_mm":24.75,
            "stackup":[{"name":"F.Cu","material":"Copper","thickness":0.035},
                       {"name":"Dielectric1","material":"FR-4","thickness":1.53},
                       {"name":"B.Cu","material":"Copper","thickness":0.035}],
            "future_board":{"shape_notes":["unchanged"]},
            "footprints":[{"reference":"U1","x_mm":14,"y_mm":10,"width_mm":2,"height_mm":2,
               "pads":[{"number":1,"x_mm":0,"y_mm":0,"width_mm":1,"height_mm":1,
                        "layers":["F.Cu","B.Cu"],"drill_mm":0.65,"net":"N"}]}],
            "tracks":[{"layer":"F.Cu","net":"N","width_mm":0.3,"points":[[14,10],[23,11]]}],
            "vias":[{"x_mm":23,"y_mm":11,"net":"N","drill_mm":0.35,"diameter_mm":0.7}],
            "texts":[{"text":"LABEL","layer":"F.SilkS","x_mm":18,"y_mm":15,"size_mm":1.2,"angle":10}],
            "layers":[{"name":"F.Mask","layer_type":"mask","enabled":true,"color":"#000000"}]
        }})
    }
    fn ws() -> Workspace {
        Workspace::from_bytes(
            "substrate.kpcb".into(),
            serde_json::to_vec(&board()).unwrap(),
            false,
        )
        .unwrap()
    }
    #[test]
    fn pcb29_outline_move_keeps_nonzero_origin_attributes_and_3d_fitting_coherent() {
        let mut w = ws();
        let original = w.bytes().unwrap();
        assert!(!w.hit_board_edge((24., 12.)));
        assert!(w.hit_board_edge((4.25, 5.)));
        w.event(Event::Hide("Edge.Cuts".into()));
        assert!(!w.hit_board_edge((4.25, 5.)));
        w.event(Event::Hide("Edge.Cuts".into()));
        w.event(Event::Click((4.25, 5.)));
        assert_eq!(w.inspector, Inspector::Board);
        let camera = w.viewport.center;
        let before = w.assembly_viewer().unwrap().frame_rgba(220, 180);
        w.event(Event::MoveBoardOutline((10., 3.)));
        assert_eq!(w.board_outline().unwrap(), [10., 3., 46.5, 27.75]);
        assert_eq!(w.viewport.center, camera);
        assert_eq!(w.base[0].bounds, [10., 3., 46.5, 27.75]);
        assert!(w.assembly_viewer().unwrap().frame_rgba(220, 180) != before);
        let bytes = w.bytes().unwrap();
        let mut expected = board();
        expected["board"]["outline"] = json!([10., 3., 36.5, 24.75]);
        let loaded: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(loaded, expected);
        let opened = Workspace::from_bytes("reopened.kpcb".into(), bytes.clone(), false).unwrap();
        assert_eq!(opened.board_outline().unwrap(), w.board_outline().unwrap());
        assert_eq!(
            opened.assembly_viewer().unwrap().frame_rgba(220, 180),
            w.assembly_viewer().unwrap().frame_rgba(220, 180)
        );
        w.event(Event::Fit);
        assert_ne!(w.viewport.center, camera);
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        assert_eq!(w.base[0].bounds, [4.25, -2.5, 40.75, 22.25]);
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), bytes);
    }
    #[test]
    fn pcb29_outline_dimensions_work_without_selection_no_flip_and_one_undo_per_edit() {
        let mut w = ws();
        let before = w.bytes().unwrap();
        assert!(w.resize_handles().is_none());
        assert_eq!(w.outline_dimension(Dimension::Width), Some(("36.5", false)));
        for value in ["4", "42", "42.125"] {
            w.event(Event::OutlineDimension(Dimension::Width, value.into()));
        }
        assert_eq!(w.edits.len(), 1);
        assert_eq!(w.board_outline().unwrap(), [4.25, -2.5, 46.375, 22.25]);
        w.event(Event::FinishOutlineDimension);
        for bad in ["", "NaN", "Inf", "-5", "2.39", "10001"] {
            w.event(Event::OutlineDimension(Dimension::Height, bad.into()));
            assert_eq!(w.outline_dimension(Dimension::Height), Some((bad, true)));
            assert_eq!(w.board_outline().unwrap(), [4.25, -2.5, 46.375, 22.25]);
        }
        w.event(Event::OutlineDimension(Dimension::Height, "30.123".into()));
        assert_eq!(w.edits.len(), 2);
        assert_eq!(w.outline_rect_now().unwrap(), [4.25, -2.5, 42.125, 30.123]);
        let resized = w.effective_board().unwrap();
        assert_eq!(resized["width_mm"], 42.125);
        assert_eq!(resized["height_mm"], 30.123);
        for key in [
            "stackup",
            "footprints",
            "tracks",
            "vias",
            "texts",
            "layers",
            "future_board",
        ] {
            assert_eq!(resized[key], board()["board"][key]);
        }
        w.event(Event::Undo);
        assert_eq!(
            w.outline_dimension(Dimension::Height),
            Some(("24.75", false))
        );
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), before);
        assert_eq!(w.outline_dimension(Dimension::Width), Some(("36.5", false)));
        w.event(Event::Click((4.25, 6.)));
        assert_eq!(w.hit_outline_handle((4.25, -2.5), 0.2), Some(Handle::Nw));
        w.event(Event::ResizeBoardOutline(Handle::Nw, (100., 100.)));
        let [x, y, width, height] = w.outline_rect_now().unwrap();
        assert_eq!((width, height), (2.4, 2.4));
        assert!(((x + width) - 40.75).abs() < 1e-8 && ((y + height) - 22.25).abs() < 1e-8);
    }
}
