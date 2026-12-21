// SPDX-License-Identifier: MIT
//! Moving a footprint translates its own lands and drawing, not existing
//! copper traces. Preserve the board records and refresh the unrouted guides.
use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) enum Pick {
    Silk(usize),
    Via(usize),
    Track(usize),
    Footprint(usize),
    Outline,
    WholeBoard,
    ResizeOutline(board_outline::Handle),
}

pub(super) fn write_move(board: &mut Value, j: &Value) -> Result<(), String> {
    if let Some(moves) = j["footprint_moves"].as_array() {
        for one in moves {
            write_move(board, one)?;
        }
        return Ok(());
    }
    let index = j["footprint_at"]
        .as_u64()
        .ok_or("Invalid footprint index")? as usize;
    let [x, y]: [f64; 2] = serde_json::from_value(j["footprint_xy"].clone())
        .map_err(|_| "Invalid footprint placement")?;
    let f = board["footprints"]
        .get_mut(index)
        .ok_or("Unknown footprint")?;
    f["x_mm"] = json!(x);
    f["y_mm"] = json!(y);
    Ok(())
}

pub(super) fn move_indices(edit: &Value) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(edit)
        .chain(list(edit, "footprint_moves"))
        .filter_map(|change| change["footprint_at"].as_u64().map(|n| n as usize))
}
fn moved_position(edit: &Value, index: usize) -> Option<&Value> {
    std::iter::once(edit)
        .chain(list(edit, "footprint_moves"))
        .find(|change| change["footprint_at"].as_u64() == Some(index as u64))
        .map(|change| &change["footprint_xy"])
}
fn includes([l, t, r, b]: [f64; 4], p: Pt) -> bool {
    p.0 >= l && p.0 <= r && p.1 >= t && p.1 <= b
}
fn segment_crosses([l, t, r, b]: [f64; 4], a: Pt, c: Pt) -> bool {
    let (mut enter, mut exit): (f64, f64) = (0., 1.);
    for (start, delta, min, max) in [(a.0, c.0 - a.0, l, r), (a.1, c.1 - a.1, t, b)] {
        if delta == 0. {
            if start < min || start > max {
                return false;
            }
        } else {
            let (u, v) = ((min - start) / delta, (max - start) / delta);
            enter = enter.max(u.min(v));
            exit = exit.min(u.max(v));
            if enter > exit {
                return false;
            }
        }
    }
    true
}
fn polygon_has_point(poly: &[Pt], p: Pt) -> bool {
    let mut inside = false;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    inside
}
fn rect_hits_shape(rect: [f64; 4], points: &[Pt], filled: bool, width: f64) -> bool {
    if points.is_empty() {
        return false;
    }
    let [l, t, r, b] = rect;
    let w = width.max(0.) * 0.5;
    let expanded = [l - w, t - w, r + w, b + w];
    points.iter().any(|p| includes(expanded, *p))
        || points
            .windows(2)
            .any(|s| segment_crosses(expanded, s[0], s[1]))
        || filled && polygon_has_point(points, (l, t))
}
fn include_point(bounds: &mut [f64; 4], p: Pt) {
    bounds[0] = bounds[0].min(p.0);
    bounds[1] = bounds[1].min(p.1);
    bounds[2] = bounds[2].max(p.0);
    bounds[3] = bounds[3].max(p.1);
}
fn is_footprint_mark(s: &Shape) -> bool {
    s.footprint_index.is_some()
        && s.label.is_empty()
        && (s.layer == "Pads" || matches!(s.layer.as_str(), "F.SilkS" | "B.SilkS"))
}

impl Workspace {
    pub(super) fn pcb_pick(&self, p: Pt) -> Option<Pick> {
        if self.mask {
            return None;
        }
        if self.inside_whole_board(p) {
            return Some(Pick::WholeBoard);
        }
        self.hit_text(p)
            .map(Pick::Silk)
            .or_else(|| self.hit_through_via(p).map(Pick::Via))
            .or_else(|| self.hit_footprint(p).map(Pick::Footprint))
            .or_else(|| self.hit_track(p).map(Pick::Track))
            .or_else(|| self.hit_board_edge(p).then_some(Pick::Outline))
    }
    pub(super) fn footprint_selection(&self) -> impl Iterator<Item = usize> + '_ {
        self.selection_group.iter().copied().chain(
            self.selection_3d
                .filter(|_| self.selection_group.is_empty()),
        )
    }
    pub(super) fn select_footprint_at(&mut self, target: Option<usize>) {
        if target.is_none_or(|i| !self.selection_group.contains(&i)) {
            self.selection_group.clear();
        }
        self.selection_3d = target;
    }
    fn nominal_body(&self, index: usize, f: &Value) -> Option<[Pt; 5]> {
        let silk = if f["side"] == "B.Cu" {
            "B.SilkS"
        } else {
            "F.SilkS"
        };
        let (x, y) = (num(f, "width_mm", 0.) * 0.5, num(f, "height_mm", 0.) * 0.5);
        if self.hidden.contains(silk) || x <= 0. || y <= 0. {
            return None;
        }
        Some(
            [(-x, -y), (x, -y), (x, y), (-x, y), (-x, -y)]
                .map(|p| self.place_footprint(index, f, p)),
        )
    }
    fn visible_footprint_marks(&self) -> impl DoubleEndedIterator<Item = &Shape> {
        let copper = u8::from(!self.hidden.contains("F.Cu"))
            | (u8::from(!self.hidden.contains("B.Cu")) << 1);
        self.base.iter().filter(move |s| {
            is_footprint_mark(s)
                && !self.hidden.contains(&s.layer)
                && s.copper_paint.is_none_or(|bits| bits & copper != 0)
        })
    }
    pub(super) fn hit_footprint(&self, p: Pt) -> Option<usize> {
        // A real drawn mark wins over another footprint's nominal body;
        // prioritize pad outlines in overlapping copper.
        for pads in [true, false] {
            if let Some(s) = self
                .visible_footprint_marks()
                .rev()
                .filter(|s| (s.layer == "Pads") == pads)
                .find(|shape| {
                    shape.contains(
                        p,
                        if pads {
                            0.12
                        } else {
                            shape.width.max(0.) * 0.5 + 0.35
                        },
                    )
                })
            {
                return s.footprint_index;
            }
        }
        self.live_footprints().rev().find_map(|(i, f)| {
            let body = self.nominal_body(i, f)?;
            polygon_has_point(&body, p).then_some(i)
        })
    }
    pub(super) fn select_footprints_in(&mut self, a: Pt, b: Pt) -> Result<(), String> {
        if self.mask || self.mode != Mode::Inspect || self.placing_silk_text() {
            return Ok(());
        }
        if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
            return Err("Invalid PCB selection".into());
        }
        let area = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        self.whole_selected = !self.hidden.contains("Edge.Cuts")
            && self.board_outline().is_ok_and(|[l, t, r, b]| {
                area[0] <= l && area[1] <= t && area[2] >= r && area[3] >= b
            });
        if self.whole_selected {
            self.selection_group.clear();
            self.selection_3d = None;
            self.select_track(None);
            self.select_board_outline(false)?;
            self.select_through_via(None)?;
            self.text_draft = None;
            self.highlight.clear();
            self.status = "Placa completa seleccionada · Arrastra para mover toda la placa".into();
            return Ok(());
        }
        let mut hits = self
            .visible_footprint_marks()
            .filter(|s| rect_hits_shape(area, &s.points, s.filled, s.width))
            .filter_map(|s| s.footprint_index)
            .collect::<std::collections::BTreeSet<_>>();
        for (i, f) in self.live_footprints() {
            if self
                .nominal_body(i, f)
                .is_some_and(|body| rect_hits_shape(area, &body, true, 0.))
            {
                hits.insert(i);
            }
        }
        self.select_footprint_set(hits)
    }

    pub(super) fn select_all_footprints(&mut self) -> Result<(), String> {
        if self.mode != Mode::Inspect || self.placing_silk_text() {
            return Ok(());
        }
        let hits = self.live_footprints().map(|(i, _)| i).collect();
        self.whole_selected = false;
        self.select_footprint_set(hits)
    }

    fn select_footprint_set(
        &mut self,
        hits: std::collections::BTreeSet<usize>,
    ) -> Result<(), String> {
        let count = hits.len();
        self.selection_3d = hits.first().copied();
        self.selection_group = if count > 1 {
            hits.into_iter().collect()
        } else {
            vec![]
        };
        self.highlight.clear();
        self.select_track(None);
        self.select_board_outline(false)?;
        self.select_through_via(None)?;
        self.text_draft = None;
        self.status = if count > 1 {
            format!("Selected: {count} footprints · {count} huellas seleccionadas")
        } else {
            String::new()
        };
        Ok(())
    }
    pub(super) fn selected_footprint_outlines(&self) -> Vec<(usize, [f64; 4])> {
        let empty = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut bounds = self
            .footprint_selection()
            .map(|i| {
                let mut r = empty;
                if let Some(f) = self.footprint_for_properties(i)
                    && let Some(body) = self.nominal_body(i, f)
                {
                    for p in body {
                        include_point(&mut r, p);
                    }
                }
                (i, r)
            })
            .collect::<BTreeMap<_, _>>();
        for s in self.visible_footprint_marks() {
            if let Some(i) = s.footprint_index
                && let Some(b) = bounds.get_mut(&i)
                && !s.points.is_empty()
            {
                let [l, t, r, bottom] = s.bounds;
                let w = s.width.max(0.) * 0.5;
                include_point(b, (l - w, t - w));
                include_point(b, (r + w, bottom + w));
            }
        }
        bounds
            .into_iter()
            .filter(|(_, b)| b[0].is_finite())
            .collect()
    }
    pub(super) fn footprint_center(&self, index: usize) -> Option<Pt> {
        let f = self.board()["footprints"].get(index)?;
        Some(
            self.footprint_moves
                .get(&index)
                .copied()
                .unwrap_or_else(|| pcb::mm(f)),
        )
    }
    pub(super) fn footprint_delta(&self, index: usize, f: &Value) -> Pt {
        let source = pcb::mm(f);
        let now = self.footprint_moves.get(&index).copied().unwrap_or(source);
        (now.0 - source.0, now.1 - source.1)
    }
    pub(super) fn place_footprint(&self, index: usize, f: &Value, local: Pt) -> Pt {
        let p = pcb::place(f, local);
        let (x, y) = self.footprint_delta(index, f);
        (p.0 + x, p.1 + y)
    }
    pub(super) fn snap_placement(&self, p: Pt) -> Pt {
        let q = self.step();
        (
            (p.0 / q).round_ties_even() * q,
            (p.1 / q).round_ties_even() * q,
        )
    }
    fn set_footprint_position(&mut self, index: usize, next: Pt) -> Result<(), String> {
        let source = pcb::mm(
            self.board()["footprints"]
                .get(index)
                .ok_or("Unknown footprint")?,
        );
        let cur = self.footprint_moves.get(&index).copied().unwrap_or(source);
        let (dx, dy) = (next.0 - cur.0, next.1 - cur.1);
        for s in self
            .base
            .iter_mut()
            .filter(|s| s.footprint_index == Some(index))
        {
            for (x, y) in &mut s.points {
                *x += dx;
                *y += dy;
            }
            s.bounds[0] += dx;
            s.bounds[1] += dy;
            s.bounds[2] += dx;
            s.bounds[3] += dy;
        }
        if next == source {
            self.footprint_moves.remove(&index);
        } else {
            self.footprint_moves.insert(index, next);
        }
        Ok(())
    }
    pub(super) fn refresh_footprint_position(&mut self, index: usize) -> Result<(), String> {
        let next = self
            .pcb_edits()
            .iter()
            .rev()
            .find_map(|e| moved_position(&e.json, index))
            .map(|v| {
                serde_json::from_value::<Pt>(v.clone()).map_err(|_| "Invalid footprint placement")
            })
            .transpose()?
            .unwrap_or_else(|| pcb::mm(&self.board()["footprints"][index]));
        self.set_footprint_position(index, next)
    }
    pub(super) fn move_footprint(&mut self, index: usize, dest: Pt) -> Result<(), String> {
        if self.mode != Mode::Inspect || !self.footprint_selection().any(|i| i == index) {
            return Ok(());
        }
        let next = self.snap_placement(dest);
        let cur = self.footprint_center(index).ok_or("Unknown footprint")?;
        let delta = (next.0 - cur.0, next.1 - cur.1);
        if delta == (0., 0.) {
            return Ok(());
        }
        let moved = self
            .footprint_selection()
            .map(|i| {
                let center = self.footprint_center(i).ok_or("Unknown footprint")?;
                let dest = (center.0 + delta.0, center.1 + delta.1);
                if ![dest.0, dest.1]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 1e9)
                {
                    return Err("Coordenada de huella inválida");
                }
                Ok((i, dest))
            })
            .collect::<Result<Vec<_>, _>>()?;
        for &(i, point) in &moved {
            self.set_footprint_position(i, point)?;
        }
        let entry = |(i, point)| json!({"footprint_at":i,"footprint_xy":point});
        let change = if moved.len() == 1 {
            entry(moved[0])
        } else {
            json!({"footprint_moves":moved.iter().copied().map(entry).collect::<Vec<_>>()})
        };
        let count = moved.len();
        self.edits.push(Edit {
            json: change,
            shapes: vec![],
        });
        self.redo.clear();
        self.update_guides();
        self.status = if count == 1 {
            "Huella movida. Las pistas no se movieron; revisa las conexiones.".into()
        } else {
            format!("{count} huellas movidas. Las pistas no se movieron; revisa las conexiones.")
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcb() -> Value {
        json!({"format":"nodalab-pcb","board":{
            "outline":[0,0,50,35], "layers":[],
            "footprints":[
                {"reference":"U1","x_mm":12.25,"y_mm":12.5,"width_mm":4,"height_mm":2,"side":"B.Cu","angle":90,
                 "silkscreen":[{"kind":"polyline","points":[[5,-2],[5,2]],"width_mm":0.22}],
                 "pads":[{"number":1,"x_mm":-1,"y_mm":0,"net":"N","shape":"circle","width_mm":0.65,"height_mm":0.65,"layers":["B.Cu"]}],"future_key":"preserved"},
                {"reference":"U2","x_mm":28.5,"y_mm":12.25,"width_mm":0,"height_mm":0,"side":"F.Cu","angle":0,
                 "silkscreen":[{"kind":"circle","points":[[-2,-2],[2,2]],"width_mm":0.2}],"pads":[]},
                {"reference":"U3","x_mm":42,"y_mm":12,"width_mm":2,"height_mm":2,"side":"F.Cu","angle":30,"pads":[]}
            ],
            "tracks":[{"net":"N","layer":"B.Cu","width_mm":0.25,"points":[[12.25,13.5],[19,13.5]]}],
            "vias":[{"x_mm":19,"y_mm":13.5,"diameter_mm":0.6,"drill_mm":0.3,"net":"N","layers":["F.Cu","B.Cu"]}]
        }})
    }
    fn workspace(b: &Value) -> Workspace {
        Workspace::from_bytes(
            "placement-fixture.kpcb".into(),
            serde_json::to_vec(b).unwrap(),
            false,
        )
        .unwrap()
    }

    #[test]
    fn command_rotation_pcb_roundtrip_undo_and_stationary_copper() {
        use crate::App;
        let mut app = App::new();
        let original = pcb();
        app.replace_physical(workspace(&original));
        let command = |app: &mut App, m| {
            let _ = app.update(m);
        };
        command(&mut app, Msg::SelectAll);
        let w = app.physical.as_ref().unwrap();
        let zoom = w.viewport.zoom;
        assert_eq!(w.footprint_selection().count(), 3);
        command(&mut app, Msg::Rotate);
        let w = app.physical.as_ref().unwrap();
        assert_eq!(w.viewport.zoom, zoom);
        assert_eq!(w.edits.len(), 1, "{}", w.status);
        let bytes = w.bytes().unwrap();
        let reloaded = Workspace::from_bytes("a.kpcb".into(), bytes, false).unwrap();
        for (i, expected) in [180., 90., 120.].into_iter().enumerate() {
            let fp = &reloaded.board()["footprints"][i];
            assert_eq!(num(fp, "angle", -1.), expected);
            assert_eq!(
                super::super::pcb::mm(fp),
                super::super::pcb::mm(&original["board"]["footprints"][i])
            );
            assert_eq!(w.footprint_for_properties(i).unwrap()["angle"], expected);
        }
        assert_eq!(reloaded.board()["tracks"], original["board"]["tracks"]);
        assert_eq!(reloaded.board()["footprints"][0]["future_key"], "preserved");
        command(&mut app, Msg::Undo);
        let w = app.physical.as_ref().unwrap();
        assert!(!w.dirty());
        assert_eq!(w.footprint_for_properties(0).unwrap()["angle"], 90);
        command(&mut app, Msg::Redo);
        command(&mut app, Msg::RotateLeft);
        let w = app.physical.as_ref().unwrap();
        assert_eq!(w.footprint_for_properties(2).unwrap()["angle"], 30.);
        assert_eq!(w.viewport.zoom, zoom);
        command(&mut app, Msg::Physical(Event::Click((42., 12.))));
        command(&mut app, Msg::Hotkey("R".into()));
        let w = app.physical.as_ref().unwrap();
        assert_eq!(w.footprint_for_properties(2).unwrap()["angle"], 120.);
    }

    #[test]
    fn pcb_placement_hit_visible_rotated_back_silk_and_outline_only_not_nominal_capture() {
        let b = pcb();
        let mut w = workspace(&b);
        // A B-side mirrored/right-angle transform moves this silk 5 mm
        // outside the nominal body, not to the opposite side.
        assert_eq!(w.hit_footprint((12.25, 7.5)), Some(0));
        assert_eq!(w.hit_footprint((12.25, 17.5)), None);
        assert_eq!(w.hit_footprint((30.5, 12.25)), Some(1));
        assert_eq!(w.hit_footprint((28.5, 12.25)), None);
        // Opaque nominal body still works when there is no pad/line there.
        assert_eq!(w.hit_footprint((42., 12.)), Some(2));
        w.event(Event::Click((12.25, 7.5)));
        assert_eq!(w.selected_footprint_outlines()[0].0, 0);
        assert!(w.selected_footprint_outlines()[0].1[1] < 7.5);
        w.event(Event::Hide("B.SilkS".into()));
        assert_eq!(w.hit_footprint((12.25, 7.5)), None);
        assert_eq!(w.hit_footprint((12.25, 13.5)), Some(0));
        // Local B.Cu is rendered on F.Cu after mirroring this footprint.
        // The pad is no longer clickable or selectable by box when hidden.
        w.event(Event::Hide("F.Cu".into()));
        assert_eq!(w.hit_footprint((12.25, 13.5)), None);
        w.event(Event::MarqueeFootprints((12., 13.25), (12.5, 13.75)));
        assert!(w.footprint_selection().next().is_none());
        w.event(Event::Hide("F.Cu".into()));
        assert_eq!(w.hit_footprint((12.25, 13.5)), Some(0));

        let mut contested = b;
        contested["board"]["footprints"][2]["x_mm"] = json!(12.);
        contested["board"]["footprints"][2]["y_mm"] = json!(8.);
        contested["board"]["footprints"][2]["angle"] = json!(0.);
        let w = workspace(&contested);
        // The later, nominal rectangle overlapping U1's line must not steal
        // the click; generic rectangular intersection comes last.
        assert_eq!(w.hit_footprint((12.25, 7.5)), Some(0));
        contested["board"]["texts"] = json!([{"text":"WW","x_mm":11.,"y_mm":8.25,"angle":0.,"size_mm":2.,"width_mm":0.2,"layer":"F.SilkS","font_family":"NormStroke"}]);
        let w = workspace(&contested);
        let overlap = (0..41)
            .map(|i| (10.25 + f64::from(i) / 10., 7.5))
            .find(|p| w.hit_footprint(*p) == Some(0) && w.hit_text(*p) == Some(0))
            .expect("fixture text over footprint outline");
        assert!(matches!(w.pcb_pick(overlap), Some(Pick::Silk(0))));
    }

    #[test]
    fn pcb_placement_marquee_group_moves_same_delta_as_one_undo_and_preserves_copper() {
        let b = pcb();
        let mut w = workspace(&b);
        // Cross-mark selection starts/ends away from the component reference
        // points and touches the rotated outline and the outline-only part.
        let a = (12.1, 7.2);
        let c = (26.7, 13.5);
        w.event(Event::MarqueeFootprints(c, a));
        assert_eq!(w.footprint_selection().collect::<Vec<_>>(), [0, 1]);
        assert_eq!(w.selected_footprint_outlines().len(), 2);
        assert!(!w.dirty());
        w.event(Event::Click((30.5, 12.25)));
        assert_eq!(w.footprint_selection().collect::<Vec<_>>(), [0, 1]);
        w.event(Event::MoveFootprint(1, (32.0, 15.0)));
        let board = w.effective_board().unwrap();
        assert_eq!(pcb::mm(&board["footprints"][1]), (32., 15.));
        assert_eq!(pcb::mm(&board["footprints"][0]), (15.75, 15.25));
        assert_eq!(pcb::mm(&board["footprints"][2]), (42., 12.));
        assert_eq!(board["tracks"], b["board"]["tracks"]);
        assert_eq!(board["vias"], b["board"]["vias"]);
        assert_eq!(board["footprints"][0]["future_key"], "preserved");
        assert_eq!(w.edits.len(), 1);
        let moved = w.bytes().unwrap();
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), w.source);
        assert_eq!(w.hit_footprint((12.25, 7.5)), Some(0));
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), moved);
        let w2 = Workspace::from_bytes("reopened.kpcb".into(), moved, false).unwrap();
        assert_eq!(w2.hit_footprint((15.75, 10.25)), Some(0));
        assert_eq!(w2.footprint_center(1), Some((32., 15.)));
        w.event(Event::Click((38., 25.)));
        assert!(w.footprint_selection().next().is_none());
    }
}
