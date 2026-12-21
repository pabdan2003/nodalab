// SPDX-License-Identifier: MIT
//! Existing copper tracks are edited in place in the KPCB journal.
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::field_style;
use iced::widget::{column, container, text};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Tool {
    pub(super) shapes: Vec<Shape>,
    records: Vec<Value>,
    selected: Option<usize>,
    width: String,
    invalid: Option<String>,
    lost_contact: bool,
    last_width_edit: Option<Instant>,
}

pub(super) fn is_add(value: &Value) -> bool {
    value["points"].is_array()
}

pub(super) fn write(board: &mut Value, change: &Value) -> Result<(), String> {
    let i = change["track_at"]
        .as_u64()
        .ok_or("Índice de pista inválido")? as usize;
    *board["tracks"]
        .get_mut(i)
        .ok_or("No se encontró la pista")? = change["track"].clone();
    Ok(())
}

fn segment_distance([a, b]: [Pt; 2], [c, d]: [Pt; 2]) -> f64 {
    let cross = |a: Pt, b: Pt, c: Pt| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if cross(a, b, c) * cross(a, b, d) < 0. && cross(c, d, a) * cross(c, d, b) < 0. {
        0.
    } else {
        distance(a, projection(a, [c, d]))
            .min(distance(b, projection(b, [c, d])))
            .min(distance(c, projection(c, [a, b])))
            .min(distance(d, projection(d, [a, b])))
    }
}

pub(super) fn touches(track: &Shape, other: &Shape, clearance: f64) -> bool {
    let margin = (track.width + other.width) * 0.5 + clearance;
    if (0..2).any(|i| {
        track.bounds[i] > other.bounds[i + 2] + margin
            || other.bounds[i] > track.bounds[i + 2] + margin
    }) {
        return false;
    }
    track.points.windows(2).any(|p| {
        let l = [p[0], p[1]];
        (other.filled && (other.contains(l[0], 0.) || other.contains(l[1], 0.)))
            || other
                .points
                .windows(2)
                .any(|s| segment_distance(l, [s[0], s[1]]) <= margin)
    })
}

impl Tool {
    pub(super) fn from_board(b: &Value) -> Result<Self, String> {
        let records = list(b, "tracks").to_vec();
        let shapes = records
            .iter()
            .map(|raw| pcb::path(raw, false))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            shapes,
            records,
            ..Self::default()
        })
    }
}

impl Workspace {
    pub(super) fn tracks_now(&self) -> impl Iterator<Item = &Value> {
        self.trace.records.iter()
    }

    pub(super) fn refresh_tracks(&mut self) -> Result<(), String> {
        let mut records = list(self.board(), "tracks").to_vec();
        for edit in self.pcb_edits().iter().map(|e| &e.json) {
            if let Some(index) = edit["track_at"].as_u64() {
                *records
                    .get_mut(index as usize)
                    .ok_or("No se encontró la pista")? = edit["track"].clone();
            } else if is_add(edit) {
                records.push(edit.clone());
            }
        }
        self.trace.shapes = records
            .iter()
            .map(|v| pcb::path(v, false))
            .collect::<Result<_, _>>()?;
        self.trace.records = records;
        if let Some(i) = self.trace.selected {
            let inspector = self.inspector;
            self.select_track(Some(i));
            self.inspector = inspector;
        }
        Ok(())
    }

    pub(super) fn hit_track(&self, p: Pt) -> Option<usize> {
        self.trace
            .shapes
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, s)| s.width > 0. && !self.hidden.contains(&s.layer))
            .find(|(_, s)| {
                let margin = (s.width / 2.).max(0.12);
                s.contains(p, margin)
            })
            .map(|(i, _)| i)
    }

    pub(super) fn pick_track(&self, i: usize) -> Option<&Shape> {
        self.trace
            .shapes
            .get(i)
            .filter(|s| !self.hidden.contains(&s.layer))
    }

    pub(super) fn selected_track_shape(&self) -> Option<&Shape> {
        self.trace.selected.and_then(|i| self.pick_track(i))
    }

    pub(super) fn select_track(&mut self, i: Option<usize>) {
        self.trace.selected = i.filter(|&i| self.pick_track(i).is_some());
        self.trace.width = self
            .trace
            .selected
            .map(|i| self.trace.shapes[i].width.to_string())
            .unwrap_or_default();
        self.trace.invalid = None;
        self.trace.lost_contact = false;
        self.finish_track_width();
        if self.trace.selected.is_some() {
            self.inspector = Inspector::Board;
        }
    }

    pub(super) fn finish_track_width(&mut self) {
        self.trace.last_width_edit = None;
    }

    pub(super) fn edit_track_width(&mut self, width: String, finish: bool) {
        let Some(i) = self.trace.selected else { return };
        if self.mode != Mode::Inspect || self.pick_track(i).is_none() {
            return;
        }
        self.trace.width = width;
        if !finish && self.trace.width.trim_end().ends_with('.') {
            self.trace.invalid = None;
            return;
        }
        let result = self
            .trace
            .width
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .ok_or("Ingresa un ancho válido en mm.".to_owned())
            .and_then(|v| {
                let mut record = self.trace.records[i].clone();
                record["width_mm"] = json!(v);
                self.change_track(i, record, true)?;
                Ok(v)
            });
        match result {
            Ok(v) => {
                self.trace.invalid = None;
                if finish {
                    self.trace.width = v.to_string();
                }
            }
            Err(error) => self.trace.invalid = Some(error),
        }
        if finish {
            self.finish_track_width();
        }
    }

    pub(super) fn typed_track_width(&self) -> String {
        self.trace.width.clone()
    }

    pub(super) fn move_track(&mut self, index: usize, delta: Pt) -> Result<(), String> {
        if self.mode != Mode::Inspect || self.trace.selected != Some(index) {
            return Ok(());
        }
        let delta = self.snap_placement(delta);
        if delta == (0., 0.) {
            return Ok(());
        }
        let Some(track) = self.pick_track(index) else {
            return Ok(());
        };
        let mut record = self.trace.records[index].clone();
        record["points"] = json!(
            track
                .points
                .iter()
                .map(|p| (p.0 + delta.0, p.1 + delta.1))
                .collect::<Vec<_>>()
        );
        self.change_track(index, record, false)
    }

    fn change_track(
        &mut self,
        index: usize,
        record: Value,
        width_edit: bool,
    ) -> Result<(), String> {
        let before = &self.trace.shapes[index];
        let after = pcb::path(&record, false)?;
        if before.points == after.points && before.width == after.width {
            return Ok(());
        }
        let lost_contact = self.validate_track(before, &after)?;
        let now = Instant::now();
        let merge = width_edit
            && self
                .trace
                .last_width_edit
                .is_some_and(|then| now.duration_since(then) < Duration::from_millis(850))
            && self.edits.last().is_some_and(|e| {
                e.json["track_at"].as_u64() == Some(index as u64)
                    && self.saved.get(self.edits.len() - 1) != Some(&e.json)
            });
        let edit = Edit {
            json: json!({"track_at":index, "track":record}),
            shapes: vec![],
        };
        self.trace.records[index] = edit.json["track"].clone();
        self.trace.shapes[index] = after;
        self.trace.last_width_edit = width_edit.then_some(now);
        // Keep the warning through subsequent keystrokes in the same edit.
        self.trace.lost_contact = lost_contact || (merge && self.trace.lost_contact);
        self.redo.clear();
        if merge {
            *self
                .edits
                .last_mut()
                .expect("there is a previous width edit") = edit;
        } else {
            self.edits.push(edit);
        }
        self.update_guides();
        self.status = if self.trace.lost_contact {
            "La pista perdió una conexión. Revisa las guías de la red o usa Deshacer."
        } else if width_edit {
            "Ancho de pista actualizado."
        } else {
            "Pista movida; el resto del cobre no cambió."
        }
        .into();
        Ok(())
    }

    pub(super) fn validate_track(&self, before: &Shape, after: &Shape) -> Result<bool, String> {
        let b = self.board();
        let layer = after.copper;
        if layer == 0 && !fabrication::layers(b)?.contains(&after.layer.as_str()) {
            return Err("Capa no definida en el apilado".into());
        }
        let min = via::rule(b, &after.net, "min_track_width_mm", 0.2)?;
        if !after.width.is_finite()
            || after.width < min
            || !after.points.windows(2).any(|l| distance(l[0], l[1]) > 1e-9)
        {
            return Err(format!(
                "La pista necesita vértices distintos y un ancho de al menos {min} mm."
            ));
        }
        let [x, y, u, v] = self.board_outline()?;
        let edge = num(&b["rules"], "edge_clearance_mm", 0.25);
        let margin = edge + after.width / 2.;
        if !edge.is_finite()
            || edge < 0.
            || after.points.iter().any(|&(a, c)| {
                !(a >= x + margin && a <= u - margin && c >= y + margin && c <= v - margin)
            })
        {
            return Err("Pista fuera de Edge.Cuts o demasiado cerca del borde.".into());
        }
        for zone in list(b, "zones")
            .iter()
            .filter(|z| z["keepout"] == true && z["layer"] == after.layer)
        {
            let mut poly = points(zone, "points")?;
            if poly.len() < 3 {
                return Err("Zona de exclusión inválida.".into());
            }
            poly.push(poly[0]);
            if touches(after, &Shape::new("", poly, WHITE, 0., true), 0.) {
                return Err("La pista intersecta una zona de exclusión.".into());
            }
        }
        let mut lost_contact = false;
        let gap = via::rule(b, &after.net, "clearance_mm", 0.2)?;
        let names = fabrication::layers(b)?;
        let index = names
            .iter()
            .position(|&l| l == after.layer)
            .ok_or("Capa fuera del apilado")?;
        let lands = electrical::lands(self, &names)?;
        let tracks = self
            .trace
            .shapes
            .iter()
            .filter(|s| !std::ptr::eq(*s, before) && s.layer == after.layer);
        for other in tracks.chain(
            lands
                .iter()
                .filter(|obj| obj.span & (1 << index) != 0)
                .map(|obj| &obj.shape),
        ) {
            if after.net == other.net && !matches!(after.net.as_str(), "" | "?") {
                lost_contact |= touches(before, other, 0.) && !touches(after, other, 0.);
            } else {
                let margin = gap.max(via::rule(b, &other.net, "clearance_mm", 0.2)?);
                if touches(after, other, (margin - 1e-9).max(0.)) {
                    return Err(format!("Separación insuficiente a la red {}.", other.net));
                }
            }
        }
        Ok(lost_contact)
    }

    pub(super) fn track_panel(&self, en: bool) -> Option<Element<'_, Msg>> {
        if self.mode != Mode::Inspect || self.inspector != Inspector::Board {
            return None;
        }
        let track = self.selected_track_shape()?;
        let error = self.trace.invalid.as_deref();
        let min = via::rule(self.board(), &track.net, "min_track_width_mm", 0.2).ok();
        let step = Step::TRACK_WIDTH.bounded(min.unwrap_or(0.2), 10_000.);

        let caption = |a, b| if en { a } else { b };
        let mut pane = column![
            text(caption("Copper track", "Pista de cobre")).size(13),
            text(format!("{} · {}", track.net, track.layer)).size(12),
            text(caption("Width (mm)", "Ancho (mm)")).size(12),
            container(
                number_input("0.25", &self.trace.width, step, |s| Msg::Physical(
                    Event::EditTrackWidth(s)
                ))
                .steps_enabled(error.is_none() && min.is_some())
                .on_submit(Msg::Physical(Event::FinishTrackWidth))
                .style(move |theme, state| {
                    let mut style = field_style(theme, state);
                    if error.is_some() {
                        style.border.color = RED;
                    }
                    style
                })
                .size(13)
            )
            .id(container::Id::new("pcb-existing-track-width"))
        ]
        .spacing(4);
        if let Some(error) = error {
            pane = pane.push(text(error).size(11).color(RED));
        }
        if self.trace.lost_contact {
            pane = pane.push(
                text(caption(
                    "A connection was lost. Check the net guides or Undo.",
                    "Se perdió una conexión. Revisá las guías de la red o usá Deshacer.",
                ))
                .size(11)
                .color(rgb(0xd08a25)),
            );
        }
        Some(pane.into())
    }
}

fn length(path: &[Pt]) -> f64 {
    path.windows(2).map(|p| distance(p[0], p[1])).sum()
}
impl Workspace {
    pub(super) fn track_length(&self) -> Result<f64, String> {
        self.selected_track_shape()
            .map(|s| length(&s.points))
            .ok_or_else(|| "Select one trace / Selecciona una pista".into())
    }
    pub(super) fn tune_selected(&mut self, target: f64, amplitude: f64) -> Result<(), String> {
        let extra = target - self.track_length()?;
        if !target.is_finite()
            || extra <= 1e-6
            || !amplitude.is_finite()
            || !(0.001..=500.).contains(&amplitude)
        {
            return Err("Increase target length and check excursion / Aumenta la longitud y comprueba la amplitud".into());
        }
        let index = self.trace.selected.ok_or("Select a trace")?;
        let before = &self.trace.shapes[index];
        let gap = via::rule(self.board(), &before.net, "clearance_mm", 0.2)?;
        let spacing = (before.width + gap) * std::f64::consts::SQRT_2;
        let line = &before.points;
        let mut segments: Vec<_> = line.windows(2).enumerate().collect();
        segments.sort_by(|(_, a), (_, b)| distance(b[0], b[1]).total_cmp(&distance(a[0], a[1])));
        for (i, seg) in segments {
            if distance(seg[0], seg[1]) < 1e-9 {
                continue;
            }
            let request = json!({"start":seg[0],"end":seg[1],"extra":extra,"spacing":spacing,"amplitude":amplitude});
            let raw = engine::pcb_tune(request.to_string().as_bytes()).ok_or("Invalid segment")?;
            for candidate in
                serde_json::from_str::<Vec<Vec<Pt>>>(&raw).map_err(|e| e.to_string())?
            {
                let mut path = line[..i].to_vec();
                path.extend(&candidate);
                path.extend_from_slice(&line[i + 2..]);
                if (length(&path) - target).abs() > 1e-6 {
                    continue;
                }
                // Avoid folding a meander back across a previously routed segment.
                if candidate.windows(2).enumerate().any(|(k, p)| {
                    line.windows(2).enumerate().any(|(j, q)| {
                        if i == j
                            || (j + 1 == i && k == 0)
                            || (i + 1 == j && k + 2 == candidate.len())
                        {
                            return false;
                        }
                        segment_distance([p[0], p[1]], [q[0], q[1]]) < before.width + gap - 1e-9
                    })
                }) {
                    continue;
                }
                let mut record = self.trace.records[index].clone();
                record["points"] = json!(path);
                let after = pcb::path(&record, false)?;
                if matches!(self.validate_track(before, &after), Ok(false)) {
                    self.change_track(index, record, false)?;
                    self.status = format!("{} · {target:.6} mm", self.trace.shapes[index].net);
                    return Ok(());
                }
            }
        }
        Err("No room for this target / No hay espacio para alcanzar la longitud sin perder conexiones o infringir separaciones".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcb31_clearance_uses_effective_outline_per_net_and_same_layer() {
        let fixture = json!({"format":"nodalab-pcb","board":{
            "outline":[3,4,36,25],"footprints":[],"vias":[],
            "rules":{"min_track_width_mm":0.25,"edge_clearance_mm":0.5,
                "nets":{"A":{"min_track_width_mm":0.3,"clearance_mm":0.3}}},
            "tracks":[
                {"net":"A","width_mm":0.4,"layer":"F.Cu","points":[[6.125,10],[14,10],[18,13]],
                 "private_metadata":{"keep": true}},
                {"net":"B","width_mm":0.2,"layer":"F.Cu","points":[[6,14],[14,14]]},
                {"net":"ALT","width_mm":0.2,"layer":"B.Cu","points":[[6,11],[14,11]]}
            ],
            "zones":[{"layer":"F.Cu","keepout":true,"net":"","points":[[7,18],[12,18],[12,22],[7,22]]}]
        }});
        let bytes = serde_json::to_vec(&fixture).unwrap();
        let mut w = Workspace::from_bytes("old-board.kpcb".into(), bytes.clone(), false).unwrap();
        assert!(matches!(
            w.pcb_pick((10., 10.19)),
            Some(placement::Pick::Track(0))
        ));
        assert!(w.hit_track((10., 10.31)).is_none());
        w.event(Event::Click((10., 10.)));
        assert_eq!(w.selected_track_shape().unwrap().width, 0.4);
        w.event(Event::EditTrackWidth("0.29".into()));
        assert!(w.trace.invalid.as_deref().unwrap().contains("0.3"));
        assert_eq!(w.bytes().unwrap(), bytes);
        w.event(Event::MoveTrack(0, (-4., 0.)));
        assert!(w.error && w.status.contains("Edge.Cuts"));
        w.event(Event::MoveTrack(0, (0., 4.)));
        assert!(w.error && w.status.contains("red B"));
        w.event(Event::MoveTrack(0, (0., 9.)));
        assert!(w.error && w.status.contains("exclusión"));
        assert_eq!(w.bytes().unwrap(), bytes);
        // Coincident copper on the other side is not a short.
        w.event(Event::MoveTrack(0, (0., 1.)));
        assert!(!w.error, "{}", w.status);
        let updated = w.effective_board().unwrap();
        assert_eq!(
            updated["tracks"][0]["points"],
            json!([[6.125, 11.], [14., 11.], [18., 14.]])
        );
        assert_eq!(updated["tracks"][0]["layer"], "F.Cu");
        assert_eq!(updated["tracks"][0]["net"], "A");
        assert_eq!(
            updated["tracks"][0]["private_metadata"],
            fixture["board"]["tracks"][0]["private_metadata"]
        );
        assert_eq!(updated["tracks"][1], fixture["board"]["tracks"][1]);
        assert_eq!(updated["tracks"][2], fixture["board"]["tracks"][2]);
        assert_eq!(updated["zones"], fixture["board"]["zones"]);
        assert_eq!(w.edits.len(), 1);
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), bytes);
    }
}
