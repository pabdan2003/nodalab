// SPDX-License-Identifier: MIT
//! Replace only the physical package. Electrical terminal identity comes from
//! the existing NODALAB catalogue; it is not inferred from a pad's array order.
use super::*;
use std::{collections::BTreeSet, sync::OnceLock};

const GEOMETRY: [&str; 6] = [
    "footprint_name",
    "width_mm",
    "height_mm",
    "courtyard_margin_mm",
    "silkscreen",
    "pads",
];

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Impact {
    pub(super) moved_pads: usize,
    pub(super) routed_pads: usize,
    pub(super) has_step: bool,
}

/// Single footprint event. Value is PCB label metadata, never an edit to
/// the linked schematic or to its simulation model.
#[derive(Debug, Clone, Default)]
pub(super) struct PropertiesPatch {
    pub(super) package: Option<String>,
    pub(super) position: Option<Pt>,
    pub(super) angle: Option<f64>,
    pub(super) value: Option<String>,
    pub(super) side: Option<String>,
}

struct Lands<'a> {
    footprint: &'a Value,
    position: Pt,
    by_terminal: Vec<(&'a Value, usize)>,
}
struct PreparedProperties {
    metadata: Value,
    geometry: Option<Value>,
    footprint: Value,
    moved_to: Option<Pt>,
    impact: Impact,
}
fn within_qt(n: f64) -> bool {
    (-100000. ..=100000.).contains(&n)
}
fn valid_position(p: Pt) -> bool {
    within_qt(p.0) && within_qt(p.1)
}
fn valid_side(s: &str) -> bool {
    matches!(s, "F.Cu" | "B.Cu")
}
fn valid_value(s: &str) -> bool {
    s.encode_utf16().count() <= 32767 && !s.chars().any(char::is_control)
}
fn apply_metadata(fp: &mut Value, change: &Value) -> Result<(), String> {
    let values = change.as_object().ok_or("Propiedades de PCB inválidas.")?;
    for (key, val) in values {
        let valid = match key.as_str() {
            "angle" => val.as_f64().is_some_and(within_qt),
            "value" => val.as_str().is_some_and(valid_value),
            "side" => val.as_str().is_some_and(valid_side),
            _ => false,
        };
        if !valid {
            return Err("Propiedad de PCB inválida.".into());
        }
    }
    for (key, val) in values {
        fp[key] = val.clone();
    }
    Ok(())
}

fn catalogue() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../packages.json")).expect("built-in package library")
    })
}

fn template(name: &str) -> Option<&'static Value> {
    let [package] = list(&catalogue()["packages"], name) else {
        return None;
    };
    (string(package, "footprint_name") == name).then_some(package)
}

fn pad_number(pad: &Value) -> Option<usize> {
    pad["number"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| pad["number"].as_str()?.parse().ok())
        .filter(|&n| n > 0)
}

fn mapped<'a>(f: &'a Value, map: &Value) -> Option<Vec<(&'a Value, usize)>> {
    let pads = f["pads"].as_array()?;
    let map = map.as_array()?;
    if pads.is_empty() || pads.len() != map.len() {
        return None;
    }
    let mut seen = BTreeSet::new();
    pads.iter()
        .map(|pad| {
            let number = pad_number(pad)?;
            if !seen.insert(number) {
                return None;
            }
            let pin = usize::try_from(map.get(number - 1)?.as_u64()?).ok()?;
            Some((pad, pin))
        })
        .collect()
}

fn terminal_nets<'a>(m: &[(&'a Value, usize)]) -> Option<BTreeMap<usize, &'a str>> {
    let mut nets = BTreeMap::new();
    for &(pad, pin) in m {
        let net = pad["net"].as_str()?;
        let net = if net.trim().is_empty() { "?" } else { net };
        if pin == 0 {
            if net != "?" {
                return None;
            }
        } else if nets.insert(pin, net).is_some_and(|prev| prev != net) {
            return None;
        }
    }
    Some(nets)
}

fn terminal_pins(m: &[(&Value, usize)]) -> BTreeSet<usize> {
    m.iter()
        .map(|(_, pin)| *pin)
        .filter(|&pin| pin != 0)
        .collect()
}

fn replacement(current: &Value, name: &str) -> Result<Value, String> {
    let family = string(current, "component_type");
    let old = string(current, "footprint_name");
    let maps = &catalogue()["maps"][family];
    if template(old).is_none() {
        return Err("La huella actual no tiene un mapa de pines aprobado.".into());
    }
    let source = mapped(current, &maps[old])
        .ok_or("Los números de los pads no coinciden con la huella del catálogo.")?;
    let nets = terminal_nets(&source)
        .ok_or("La asignación de redes es ambigua: revisa los pads repetidos o sin conexión.")?;
    let pattern = template(name).ok_or("La huella no está disponible como un solo encapsulado.")?;
    let target =
        mapped(pattern, &maps[name]).ok_or("La huella no es compatible con este componente.")?;
    if terminal_pins(&source) != terminal_pins(&target) || nets.is_empty() {
        return Err("La huella seleccionada no cubre los mismos terminales eléctricos.".into());
    }
    let mut geometry = Value::Object(
        GEOMETRY
            .iter()
            .map(|&k| (k.to_owned(), pattern[k].clone()))
            .collect(),
    );
    geometry["pads"] = Value::Array(
        target
            .into_iter()
            .map(|(pad, pin)| {
                let mut pad = pad.clone();
                pad["net"] = json!(nets.get(&pin).copied().unwrap_or("?"));
                pad
            })
            .collect(),
    );
    Ok(geometry)
}

fn apply_geometry(fp: &mut Value, geometry: &Value) -> Result<(), String> {
    if !fp.is_object()
        || geometry["footprint_name"]
            .as_str()
            .is_none_or(str::is_empty)
        || geometry["pads"].as_array().is_none_or(Vec::is_empty)
        || !geometry["silkscreen"].is_array()
        || ["width_mm", "height_mm"].iter().any(|&k| {
            geometry[k]
                .as_f64()
                .is_none_or(|n| !(n > 0. && n <= 10000.))
        })
    {
        return Err("Geometría de huella inválida.".into());
    }
    for key in GEOMETRY {
        fp[key] = geometry[key].clone();
    }
    Ok(())
}

// A rotation is a single undo step even for a marquee selection. Reuse
// the Properties replay path, including board snapshots and STEP placement.
pub(super) fn changes(entry: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(entry)
        .chain(list(entry, "footprint_turns"))
        .filter(|c| c["footprint_replace_at"].is_u64())
}

pub(super) fn write_geometry(board: &mut Value, journal: &Value) -> Result<(), String> {
    let index = journal["footprint_replace_at"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("Índice de huella inválido.")?;
    let target = board["footprints"]
        .get_mut(index)
        .ok_or("No se encontró la huella.")?;
    if let Some(geometry) = journal.get("geometry") {
        apply_geometry(target, geometry)?;
    }
    if let Some(properties) = journal.get("properties") {
        apply_metadata(target, properties)?;
    }
    if journal.get("footprint_xy").is_some() {
        let next: Pt = serde_json::from_value(journal["footprint_xy"].clone())
            .map_err(|_| "Coordenadas inválidas.")?;
        if !valid_position(next) {
            return Err("Coordenadas fuera del rango de Propiedades.".into());
        }
        target["x_mm"] = json!(next.0);
        target["y_mm"] = json!(next.1);
    }
    Ok(())
}

fn light_footprint(original: &Value) -> Value {
    let keys = [
        "reference",
        "component_type",
        "value",
        "x_mm",
        "y_mm",
        "angle",
        "side",
    ];
    Value::Object(
        keys.into_iter()
            .chain(GEOMETRY)
            .filter_map(|key| Some((key.to_owned(), original.get(key)?.clone())))
            .collect(),
    )
}

fn same_center(a: Pt, b: Pt) -> bool {
    distance(a, b) < 1e-7
}

fn contact(pad: &Shape, route: &Shape) -> bool {
    let margin = (pad.width + route.width) * 0.5;
    if pad.copper & route.copper == 0
        || (0..2).any(|d| {
            pad.bounds[d] > route.bounds[d + 2] + margin
                || route.bounds[d] > pad.bounds[d + 2] + margin
        })
    {
        return false;
    }
    if route.points.iter().any(|&p| pad.contains(p, margin))
        || pad.points.iter().any(|&p| route.contains(p, margin))
    {
        return true;
    }
    let cross = |p: Pt, q: Pt, r: Pt| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    pad.points.windows(2).any(|a| {
        route.points.windows(2).any(|b| {
            cross(a[0], a[1], b[0]) * cross(a[0], a[1], b[1]) < 0.
                && cross(b[0], b[1], a[0]) * cross(b[0], b[1], a[1]) < 0.
        })
    })
}

fn land(fp: &Value, pad: &Value) -> Shape {
    let mut s = Shape::new("Pads", pcb::pad_outline(fp, pad), Color::BLACK, 0., true);
    s.copper = pcb::pad_paint_layers(fp, pad).unwrap_or(0);
    s
}

impl Workspace {
    pub(super) fn live_footprints(&self) -> impl DoubleEndedIterator<Item = (usize, &Value)> {
        list(self.board(), "footprints")
            .iter()
            .enumerate()
            .map(|(i, original)| (i, self.footprint_replacements.get(&i).unwrap_or(original)))
    }

    pub(super) fn footprint_for_properties(&self, index: usize) -> Option<&Value> {
        let original = self.board()["footprints"].get(index)?;
        Some(self.footprint_replacements.get(&index).unwrap_or(original))
    }

    pub(super) fn footprint_mount(&self, index: usize, name: &str) -> Option<&'static str> {
        self.footprint_for_properties(index)?;
        let pads = template(name)?["pads"].as_array()?;
        let tht = pads.iter().any(|p| p["pad_type"] == "tht");
        let smd = pads.iter().any(|p| p["pad_type"] == "smd");
        match (tht, smd) {
            (true, false) => Some("THT"),
            (false, true) => Some("SMD"),
            (true, true) => Some("THT/SMD"),
            _ => None,
        }
    }

    pub(super) fn compatible_footprints(&self, index: usize) -> Vec<String> {
        let Some(current) = self.footprint_for_properties(index) else {
            return vec![];
        };
        crate::ui::fp_names(string(current, "component_type"))
            .iter()
            .filter(|name| replacement(current, name).is_ok())
            .cloned()
            .collect()
    }

    fn impact_lands(&self, index: usize, from: Lands<'_>, to: Lands<'_>) -> Impact {
        let mut impact = Impact {
            has_step: self.current_model(index).is_some(),
            ..Impact::default()
        };
        let posed = |land: &Lands<'_>| {
            let mut f = light_footprint(land.footprint);
            f["x_mm"] = json!(land.position.0);
            f["y_mm"] = json!(land.position.1);
            f
        };
        let old = posed(&from);
        let new = posed(&to);
        let new_lands = to
            .by_terminal
            .into_iter()
            .filter(|(_, pin)| *pin != 0)
            .map(|(p, pin)| (pin, pcb::place(&new, pcb::mm(p)), land(&new, p)))
            .collect::<Vec<_>>();
        for (p, pin) in from.by_terminal.into_iter().filter(|(_, pin)| *pin != 0) {
            let old_land = land(&old, p);
            let old_center = pcb::place(&old, pcb::mm(p));
            let moved = !new_lands
                .iter()
                .any(|(n, q, _)| *n == pin && same_center(old_center, *q));
            impact.moved_pads += usize::from(moved);
            let net = string(p, "net");
            if matches!(net, "" | "?") {
                continue;
            }
            let live_route = self
                .shapes()
                .filter(|r| r.footprint_index.is_none() && r.copper != 0 && r.net == net);
            let outer_impacted = live_route.filter(|r| contact(&old_land, r)).any(|r| {
                moved
                    || !new_lands
                        .iter()
                        .any(|(n, _, land)| *n == pin && contact(land, r))
            });
            // The existing editor does not calculate internal-layer/zone
            // contacts. Ask for review if such copper is on the affected
            // terminal's net rather than asserting they remained connected.
            let unknown_contact = list(self.board(), "tracks")
                .iter()
                .any(|r| r["net"] == net && !matches!(string(r, "layer"), "F.Cu" | "B.Cu"))
                || list(self.board(), "zones")
                    .iter()
                    .any(|r| r["net"] == net && r["keepout"] != true);
            impact.routed_pads += usize::from(outer_impacted || unknown_contact);
        }
        impact
    }

    fn prepare_properties(
        &self,
        index: usize,
        patch: &PropertiesPatch,
    ) -> Result<PreparedProperties, String> {
        if self.mask || self.mode != Mode::Inspect {
            return Err("Selecciona una huella de PCB.".into());
        }
        let old = self
            .footprint_for_properties(index)
            .ok_or("No se encontró la huella.")?;
        let position = self
            .footprint_center(index)
            .ok_or("No se encontró la huella.")?;
        let destination = patch.position.unwrap_or(position);
        if patch.position.is_some() && !valid_position(destination) {
            return Err("Las coordenadas deben estar entre −100000 y 100000 mm.".into());
        }
        let mut metadata = json!({});
        if let Some(angle) = patch.angle {
            if !within_qt(angle) {
                return Err("El ángulo debe estar entre −100000 y 100000°.".into());
            }
            if num(old, "angle", 0.) != angle {
                metadata["angle"] = json!(angle);
            }
        }
        if let Some(side) = patch.side.as_deref() {
            if !valid_side(side) {
                return Err("Selecciona la cara frontal o posterior.".into());
            }
            let previous = if old["side"] == "B.Cu" {
                "B.Cu"
            } else {
                "F.Cu"
            };
            if previous != side {
                metadata["side"] = json!(side);
            }
        }
        if let Some(value) = patch.value.as_deref() {
            if !valid_value(value) {
                return Err("Usá un valor de una sola línea, sin caracteres de control.".into());
            }
            if string(old, "value") != value {
                metadata["value"] = json!(value);
            }
        }
        let moved_to = (position != destination).then_some(destination);
        let mut footprint = light_footprint(old);
        apply_metadata(&mut footprint, &metadata)?;
        let geometry = patch
            .package
            .as_deref()
            .filter(|&n| n != string(old, "footprint_name"))
            .map(|n| replacement(old, n))
            .transpose()?;
        if let Some(g) = &geometry {
            apply_geometry(&mut footprint, g)?;
        }
        let pose_changed =
            moved_to.is_some() || metadata.get("angle").is_some() || metadata.get("side").is_some();
        let impact = if pose_changed || geometry.is_some() {
            // For a known package swap use the same logical terminal map as
            // #30. For pose-only changes the original array is unchanged, so
            // custom loaded footprints don't need a catalogue map.
            let (old_lands, new_lands) = if geometry.is_some() {
                let maps = &catalogue()["maps"][string(old, "component_type")];
                (
                    mapped(old, &maps[string(old, "footprint_name")])
                        .ok_or("Mapa de pines inválido.")?,
                    mapped(&footprint, &maps[string(&footprint, "footprint_name")])
                        .ok_or("Mapa de pines inválido.")?,
                )
            } else {
                fn ordered(fp: &Value) -> Vec<(&Value, usize)> {
                    list(fp, "pads")
                        .iter()
                        .enumerate()
                        .map(|(i, p)| (p, i + 1))
                        .collect()
                }
                (ordered(old), ordered(&footprint))
            };
            self.impact_lands(
                index,
                Lands {
                    footprint: old,
                    position,
                    by_terminal: old_lands,
                },
                Lands {
                    footprint: &footprint,
                    position: destination,
                    by_terminal: new_lands,
                },
            )
        } else {
            Impact::default()
        };
        Ok(PreparedProperties {
            metadata,
            geometry,
            footprint,
            moved_to,
            impact,
        })
    }

    pub(super) fn rotate_footprints(&mut self, clockwise: bool) -> Result<(), String> {
        if self.mode != Mode::Inspect || self.whole_selected {
            return Ok(());
        }
        let mut batch = Vec::new();
        let mut prepared = Vec::new();
        let mut routed = 0;
        for index in self.footprint_selection() {
            let fp = self
                .footprint_for_properties(index)
                .ok_or("Unknown footprint")?;
            let angle =
                (num(fp, "angle", 0.) + if clockwise { 90. } else { -90. }).rem_euclid(360.);
            let change = self.prepare_properties(
                index,
                &PropertiesPatch {
                    angle: Some(angle),
                    ..Default::default()
                },
            )?;
            let shapes = self.paint_replacement(index, &change.footprint)?;
            routed += change.impact.routed_pads;
            batch.push(json!({"footprint_replace_at":index, "properties":change.metadata}));
            prepared.push((index, change.footprint, shapes));
        }
        if batch.is_empty() {
            return Ok(());
        }
        self.reset_footprint_replacement_review();
        self.edits.push(Edit {
            json: json!({"footprint_turns": batch}),
            shapes: vec![],
        });
        self.redo.clear();
        for (index, fp, shapes) in prepared {
            self.publish_replacement(index, Some(fp), shapes);
        }
        self.anchor = None;
        self.update_guides();
        self.status = if routed > 0 {
            format!("Revisa {routed} pads conectados tras el giro. Las pistas permanecen fijas.")
        } else {
            String::new()
        };
        self.warning = routed > 0;
        Ok(())
    }

    pub(super) fn footprint_properties_impact(
        &self,
        index: usize,
        patch: &PropertiesPatch,
    ) -> Result<Impact, String> {
        Ok(self.prepare_properties(index, patch)?.impact)
    }

    pub(super) fn edit_footprint_properties(
        &mut self,
        index: usize,
        patch: &PropertiesPatch,
        reviewed: bool,
    ) -> Result<Impact, String> {
        let PreparedProperties {
            metadata,
            geometry,
            footprint,
            moved_to,
            impact,
        } = self.prepare_properties(index, patch)?;
        if impact.routed_pads > 0 && !reviewed {
            return Err("Revisá los contactos de las pistas antes de cambiar la huella.".into());
        }
        if geometry.is_none()
            && moved_to.is_none()
            && metadata.as_object().is_some_and(|m| m.is_empty())
        {
            return Ok(impact);
        }
        let at = moved_to.unwrap_or(
            self.footprint_center(index)
                .ok_or("No se encontró la huella.")?,
        );
        let shapes = Self::paint_replacement_at(index, &footprint, at)?;
        let verify_step = geometry.is_some() && impact.has_step;
        let mut entry = json!({"footprint_replace_at":index,"properties":metadata});
        if let Some(g) = geometry {
            entry["geometry"] = g;
        }
        if let Some(p) = moved_to {
            // Placement history recognizes the same exact coordinate record
            // for dragging and for Properties. No grid snap for entry fields.
            entry["footprint_at"] = json!(index);
            entry["footprint_xy"] = json!(p);
            if p == pcb::mm(&self.board()["footprints"][index]) {
                self.footprint_moves.remove(&index);
            } else {
                self.footprint_moves.insert(index, p);
            }
        }
        self.redo.clear();
        self.edits.push(Edit {
            json: entry,
            shapes: vec![],
        });
        self.publish_replacement(index, Some(footprint), shapes);
        self.anchor = None;
        self.update_guides();
        self.status = if impact.routed_pads > 0 {
            format!(
                "Propiedades actualizadas. {} pad(s) conectados requieren revisión; las pistas no se movieron.",
                impact.routed_pads
            )
        } else if impact.moved_pads > 0 {
            format!(
                "{} pad(s) cambiaron de lugar; las pistas no se movieron.",
                impact.moved_pads
            )
        } else {
            "Propiedades de PCB actualizadas.".into()
        };
        if verify_step {
            self.status
                .push_str(" Verifica el encaje del STEP conservado.");
        }
        Ok(impact)
    }

    #[cfg(test)]
    pub(super) fn footprint_replacement_impact(
        &self,
        index: usize,
        name: &str,
    ) -> Result<Impact, String> {
        self.footprint_properties_impact(
            index,
            &PropertiesPatch {
                package: Some(name.to_owned()),
                ..Default::default()
            },
        )
    }

    #[cfg(test)]
    pub(super) fn replace_footprint(&mut self, index: usize, name: &str) -> Result<(), String> {
        self.edit_footprint_properties(
            index,
            &PropertiesPatch {
                package: Some(name.to_owned()),
                ..Default::default()
            },
            true,
        )
        .map(|_| ())
    }

    pub(super) fn refresh_footprint_replacement(&mut self, index: usize) -> Result<(), String> {
        let src = self.board()["footprints"]
            .get(index)
            .ok_or("No se encontró la huella.")?;
        let mut next = light_footprint(src);
        let mut changed = false;
        for edit in self
            .pcb_edits()
            .iter()
            .flat_map(|e| changes(&e.json))
            .filter(|e| e["footprint_replace_at"].as_u64() == Some(index as u64))
        {
            if let Some(geometry) = edit.get("geometry") {
                apply_geometry(&mut next, geometry)?;
            }
            if let Some(properties) = edit.get("properties") {
                apply_metadata(&mut next, properties)?;
            }
            changed = true;
        }
        let shapes = self.paint_replacement(index, &next)?;
        self.publish_replacement(index, changed.then_some(next), shapes);
        Ok(())
    }

    fn paint_replacement(
        &self,
        index: usize,
        fp: &Value,
    ) -> Result<(Vec<Shape>, Vec<Shape>), String> {
        let point = self
            .footprint_center(index)
            .ok_or("No se encontró la huella.")?;
        Self::paint_replacement_at(index, fp, point)
    }
    fn paint_replacement_at(
        index: usize,
        fp: &Value,
        (x, y): Pt,
    ) -> Result<(Vec<Shape>, Vec<Shape>), String> {
        let mut rendered = light_footprint(fp);
        rendered["x_mm"] = json!(x);
        rendered["y_mm"] = json!(y);
        let mut marks = Vec::new();
        let mut holes = Vec::new();
        pcb::append_footprint(&mut marks, &mut holes, &rendered, index)?;
        if marks.iter().chain(&holes).any(|s| {
            !s.width.is_finite()
                || s.points
                    .iter()
                    .any(|p| p.0.abs() > 1e12 || p.1.abs() > 1e12)
        }) {
            return Err("Coordenadas de nueva huella fuera de rango.".into());
        }
        Ok((marks, holes))
    }

    fn publish_replacement(
        &mut self,
        index: usize,
        fp: Option<Value>,
        (marks, holes): (Vec<Shape>, Vec<Shape>),
    ) {
        if let Some(fp) = fp {
            self.footprint_replacements.insert(index, fp);
        } else {
            self.footprint_replacements.remove(&index);
        }
        let mut at = self
            .base
            .iter()
            .position(|s| s.footprint_index == Some(index) && s.layer != "Drill");
        self.base.retain(|s| s.footprint_index != Some(index));
        if at.is_none() {
            at = self.base.iter().position(|s| s.layer == "Drill");
        }
        let i = at.unwrap_or(self.base.len()).min(self.base.len());
        self.base.splice(i..i, marks);
        self.base.extend(holes);
        self.cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn footprint(family: &str, name: &str, nets: &[&str]) -> Value {
        let mut f = template(name).unwrap().clone();
        f["reference"] = json!("P1");
        f["component_type"] = json!(family);
        f["value"] = json!("fixture");
        f["x_mm"] = json!(20.);
        f["y_mm"] = json!(20.);
        for (i, pad) in f["pads"].as_array_mut().unwrap().iter_mut().enumerate() {
            pad["net"] = json!(nets[i]);
        }
        f
    }
    fn fixture(f: Value, tracks: Value) -> Value {
        json!({"format":"nodalab-pcb","version":"1.0","source_circuit":"fixture.csin",
            "board":{"width_mm":50.,"height_mm":50.,"outline":[0.,0.,50.,50.],"footprints":[f],
                "tracks":tracks,"vias":[],"silk_images":[],"texts":[],"unknown_board":"untouched"}})
    }
    fn workspace(d: &Value) -> Workspace {
        Workspace::from_bytes(
            "footprints.kpcb".into(),
            serde_json::to_vec(d).unwrap(),
            false,
        )
        .unwrap()
    }
    #[test]
    fn footprint_replacement_preserves_named_nets_pose_tracks_and_step() {
        let mut f = footprint("R", "R_Axial_P10.16mm", &["SIG", "0"]);
        f["angle"] = json!(90.);
        f["side"] = json!("B.Cu");
        f["unknown_footprint"] = json!({"keep":"verbatim"});
        f["model_3d"] = json!({"name":"Resistor.step","vertices":[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],"faces":[[0,1,2]],
            "colors":[[220,100,30]],"offset":[1.2,-0.4,0.6],"rotation":[0.,0.,45.]});
        let anchor = pcb::place(&f, pcb::mm(&f["pads"][0]));
        f["pads"].as_array_mut().unwrap().reverse(); // Physical labels, not JSON order, are authoritative.
        let tracks =
            json!([{"net":"SIG","width_mm":0.25,"layer":"F.Cu","points":[anchor,(30.,anchor.1)]}]);
        let original = fixture(f.clone(), tracks.clone());
        let mut w = workspace(&original);
        assert!(w.compatible_footprints(0).iter().any(|n| n == "R_0805"));
        assert_eq!(w.footprint_mount(0, "R_Axial_P10.16mm"), Some("THT"));
        assert_eq!(w.footprint_mount(0, "R_0805"), Some("SMD"));
        let p = w.footprint_replacement_impact(0, "R_0805").unwrap();
        assert_eq!(p.moved_pads, 2);
        assert_eq!(p.routed_pads, 1);
        assert!(p.has_step);
        let before = w.bytes().unwrap();
        assert!(!w.dirty());
        w.replace_footprint(0, "R_0805").unwrap();
        let live = w.footprint_for_properties(0).unwrap();
        assert_eq!(live["footprint_name"], "R_0805");
        let pcb = w.effective_board().unwrap();
        assert_eq!(pcb["tracks"], tracks);
        for key in [
            "reference",
            "component_type",
            "value",
            "x_mm",
            "y_mm",
            "angle",
            "side",
            "model_3d",
            "unknown_footprint",
        ] {
            assert_eq!(pcb["footprints"][0][key], f[key], "{key}");
        }
        assert_eq!(live["pads"][0]["net"], "SIG");
        assert_eq!(live["pads"][1]["net"], "0");
        let new_pad = pcb::place(live, pcb::mm(&live["pads"][0]));
        assert_eq!(
            w.shapes()
                .filter(|s| s.layer == "Drill" && s.footprint_index == Some(0))
                .count(),
            0
        );
        w.handle(Event::Mode(Mode::Track)).unwrap();
        w.handle(Event::TrackLayer("F.Cu".into())).unwrap();
        assert!(w.handle(Event::Click(new_pad)).is_err());
        w.handle(Event::TrackLayer("B.Cu".into())).unwrap();
        w.handle(Event::Click(new_pad)).unwrap();
        assert_eq!(w.anchor, Some(new_pad));
        w.handle(Event::Esc).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("changed.kpcb");
        atomic_write(&out, &w.bytes().unwrap()).unwrap();
        let loaded = Workspace::open(&out).unwrap();
        assert_eq!(loaded.effective_board().unwrap(), pcb);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), before);
        assert_eq!(
            w.shapes()
                .filter(|s| s.layer == "Drill" && s.footprint_index == Some(0))
                .count(),
            2
        );
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.effective_board().unwrap(), pcb);
        assert!(w.current_model(0).is_some());
    }

    #[test]
    fn footprint_replacement_logical_mapping_supports_unequal_physical_pad_counts() {
        let f = footprint("TMP36", "TO-92 Inline P1.27mm", &["GND", "VCC", "VOUT"]);
        let mut w = workspace(&fixture(f, json!([])));
        w.replace_footprint(0, "SOT-23-5").unwrap();
        let now = w.footprint_for_properties(0).unwrap();
        assert_eq!(
            list(now, "pads")
                .iter()
                .map(|p| string(p, "net"))
                .collect::<Vec<_>>(),
            ["VCC", "GND", "?", "GND", "VOUT"]
        );
        w.replace_footprint(0, "SOIC-8 1.27mm").unwrap();
        let now = w.footprint_for_properties(0).unwrap();
        assert_eq!(
            list(now, "pads")
                .iter()
                .map(|p| string(p, "net"))
                .collect::<Vec<_>>(),
            ["VCC", "?", "?", "VOUT", "GND", "?", "?", "GND"]
        );
        w.select_footprint_at(Some(0));
        w.move_footprint(0, (25., 30.)).unwrap();
        assert_eq!(w.footprint_center(0), Some((25., 30.)));
        w.handle(Event::Undo).unwrap();
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.footprint_center(0), Some((20., 20.)));
        assert_eq!(
            w.footprint_for_properties(0).unwrap()["footprint_name"],
            "SOT-23-5"
        );
    }

    #[test]
    fn footprint_replacement_rejects_unknown_or_mismatched_terminal_identity() {
        let f = footprint("POT", "Potentiometer THT P5.08mm", &["1", "2", "3"]);
        let mut w = workspace(&fixture(f, json!([])));
        assert!(
            !w.compatible_footprints(0)
                .iter()
                .any(|n| n == "NODALAB_Pot_2terminal_P5.08")
        );
        assert!(
            w.replace_footprint(0, "NODALAB_Pot_2terminal_P5.08")
                .is_err()
        );
        assert!(w.replace_footprint(0, "R_0805").is_err());
        assert!(!w.dirty());
        let mut f = footprint(
            "TMP36",
            "SOT-23-5",
            &["VCC", "GND", "?", "vout_wrong", "VOUT"],
        );
        let mut w = workspace(&fixture(f.clone(), json!([])));
        assert!(w.replace_footprint(0, "SOIC-8 1.27mm").is_err());
        assert!(!w.dirty());
        f["pads"][3]["net"] = json!("GND");
        f["pads"][2]["net"] = json!("DO_NOT_DROP");
        let mut w = workspace(&fixture(f, json!([])));
        assert!(w.replace_footprint(0, "SOIC-8 1.27mm").is_err());
        assert!(!w.dirty());
    }

    #[test]
    fn footprint_properties_atomic_replaces_package_and_pose_after_routed_review() {
        let mut f = footprint("R", "R_0805", &["SIG", "0"]);
        f["angle"] = json!(17.5);
        f["unknown_user_metadata"] = json!({"keep":true});
        let steppose = json!({"name":"local.step","vertices":[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],"faces":[[0,1,2]],"colors":[[219,64,41]],"offset":[1.,2.,3.],"rotation":[90.,30.,0.]});
        f["model_3d"] = steppose.clone();
        let pad = pcb::place(&f, pcb::mm(&f["pads"][0]));
        let routed = json!([{"layer":"F.Cu","net":"SIG","width_mm":0.25,"points":[pad,(15.,20.)]}]);
        let original = fixture(f.clone(), routed.clone());
        let mut w = workspace(&original);
        let patch = PropertiesPatch {
            package: Some("R_0603".into()),
            position: Some((24.125, 19.875)),
            angle: Some(90.25),
            value: Some("3.3k · PCB".into()),
            side: Some("B.Cu".into()),
        };
        let impact = w.footprint_properties_impact(0, &patch).unwrap();
        assert_eq!(impact.moved_pads, 2);
        assert_eq!(impact.routed_pads, 1);
        assert!(impact.has_step);
        let original_bytes = w.bytes().unwrap();
        assert!(w.edit_footprint_properties(0, &patch, false).is_err());
        assert_eq!(w.bytes().unwrap(), original_bytes);
        w.edit_footprint_properties(0, &patch, true).unwrap();
        let board = w.effective_board().unwrap();
        let updated = &board["footprints"][0];
        assert_eq!(w.edits.len(), 1);
        assert_eq!(w.footprint_center(0), Some((24.125, 19.875)));
        assert_eq!(pcb::mm(updated), (24.125, 19.875));
        assert_eq!(updated["angle"], 90.25);
        assert_eq!(updated["side"], "B.Cu");
        assert_eq!(updated["value"], "3.3k · PCB");
        assert_eq!(updated["footprint_name"], "R_0603");
        assert_eq!(updated["reference"], f["reference"]);
        assert_eq!(updated["pads"][0]["net"], "SIG");
        assert_eq!(updated["pads"][1]["net"], "0");
        assert_eq!(updated["model_3d"], steppose);
        assert_eq!(updated["unknown_user_metadata"], f["unknown_user_metadata"]);
        assert_eq!(board["tracks"], routed);
        let new_pad = pcb::place(updated, pcb::mm(&updated["pads"][0]));
        assert_eq!(w.hit_footprint(new_pad), Some(0));
        assert!(
            w.shapes()
                .any(|s| s.pad && s.net == "SIG" && s.copper == 2 && s.contains(new_pad, 0.))
        );
        assert!(viewer3d::Viewer::new(&board, Some(0)).is_ok());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("edited.kpcb");
        atomic_write(&file, &w.bytes().unwrap()).unwrap();
        assert_eq!(
            Workspace::open(&file).unwrap().effective_board().unwrap(),
            board
        );
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), original_bytes);
        assert_eq!(w.footprint_center(0), Some((20., 20.)));
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.effective_board().unwrap(), board);
    }

    #[test]
    fn footprint_properties_accept_custom_and_keep_precise_edits_with_drag_history() {
        let mut f = footprint("R", "R_0805", &["SIG", "GND"]);
        f["footprint_name"] = json!("custom-legacy-no-map");
        let mut w = workspace(&fixture(f, json!([])));
        let pose = PropertiesPatch {
            position: Some((23.125, 27.875)),
            angle: Some(-45.625),
            side: Some("B.Cu".into()),
            ..Default::default()
        };
        w.edit_footprint_properties(0, &pose, false).unwrap();
        let before_drag = w.effective_board().unwrap()["footprints"][0].clone();
        assert_eq!(
            w.footprint_for_properties(0).unwrap()["footprint_name"],
            "custom-legacy-no-map"
        );
        assert_eq!(w.footprint_center(0), Some((23.125, 27.875)));
        w.select_footprint_at(Some(0));
        w.move_footprint(0, (27., 29.)).unwrap();
        assert_eq!(w.footprint_center(0), Some((27., 29.)));
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.effective_board().unwrap()["footprints"][0], before_drag);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.footprint_center(0), Some((20., 20.)));
        assert_eq!(w.footprint_for_properties(0).unwrap()["side"], "F.Cu");
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.effective_board().unwrap()["footprints"][0], before_drag);
    }

    #[test]
    fn footprint_properties_invalid_or_no_op_never_mutates_board() {
        let mut w = workspace(&fixture(footprint("R", "R_0805", &["A", "B"]), json!([])));
        let before = w.bytes().unwrap();
        for patch in [
            PropertiesPatch {
                position: Some((100001., 0.)),
                value: Some("not written".into()),
                ..Default::default()
            },
            PropertiesPatch {
                angle: Some(f64::NAN),
                ..Default::default()
            },
            PropertiesPatch {
                side: Some("B.Mask".into()),
                ..Default::default()
            },
            PropertiesPatch {
                value: Some("null\0text".into()),
                ..Default::default()
            },
            PropertiesPatch {
                package: Some("BAD".into()),
                ..Default::default()
            },
        ] {
            assert!(w.edit_footprint_properties(0, &patch, true).is_err());
            assert_eq!(w.bytes().unwrap(), before);
            assert!(!w.dirty());
        }
        let unchanged = PropertiesPatch {
            position: Some((20., 20.)),
            angle: Some(0.),
            value: Some("fixture".into()),
            side: Some("F.Cu".into()),
            package: Some("R_0805".into()),
        };
        w.edit_footprint_properties(0, &unchanged, false).unwrap();
        assert!(!w.dirty());
        let label = PropertiesPatch {
            value: Some(String::new()),
            ..Default::default()
        };
        w.edit_footprint_properties(0, &label, false).unwrap();
        assert_eq!(w.footprint_for_properties(0).unwrap()["value"], "");
        assert_eq!(w.footprint_center(0), Some((20., 20.)));
        assert_eq!(
            w.effective_board().unwrap()["footprints"][0]["pads"][0]["net"],
            "A"
        );
    }

    #[test]
    fn footprint_properties_qt_reference_optional() {
        let Some(python) = std::env::var_os("NODALAB_QA_FOOTPRINT_PYTHON") else {
            return;
        };
        let original = fixture(
            footprint("R", "R_Axial_P10.16mm", &["SIG", "GND"]),
            json!([]),
        );
        let patch = PropertiesPatch {
            package: Some("R_0805".into()),
            position: Some((25.3125, 18.875)),
            angle: Some(-43.8125),
            value: Some("3.3 kΩ".into()),
            side: Some("B.Cu".into()),
        };
        let mut w = workspace(&original);
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("initial.kpcb");
        let changed = dir.path().join("changed.kpcb");
        std::fs::write(&old, serde_json::to_vec(&original).unwrap()).unwrap();
        w.edit_footprint_properties(0, &patch, false).unwrap();
        std::fs::write(&changed, w.bytes().unwrap()).unwrap();
        let script = r#"import json,sys
from PyQt6.QtWidgets import QApplication
from nodalab.pcb import PcbBoard
from nodalab.ui.pcb_editor import PcbEditorWidget
app=QApplication([])
raw=lambda p:json.load(open(p))["board"]
board=PcbBoard.from_dict(raw(sys.argv[1]))
editor=PcbEditorWidget(board=board)
f=board.footprints[0]
assert not editor.property_names(f).__contains__("reference")
assert editor.apply_properties(f,dict(footprint_name="R_0805",x_mm=25.3125,y_mm=18.875,angle=-43.8125,value="3.3 kΩ",side="B.Cu"))
qt=board.to_dict()["footprints"][0]; rust=raw(sys.argv[2])["footprints"][0]
for key in ("reference","component_type","footprint_name","x_mm","y_mm","angle","value","side","pads","silkscreen"):
    assert qt[key]==rust[key],(key,qt[key],rust[key])
print("Qt Properties matches atomic footprint, exact coordinate/angle, PCB value, side, pads and nets.")
"#;
        let run = std::process::Command::new(python)
            .args(["-c", script])
            .arg(old)
            .arg(changed)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("XDG_CONFIG_HOME", dir.path())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        println!("{}", String::from_utf8_lossy(&run.stdout));
    }

    #[test]
    fn footprint_replacement_qt_reference_optional() {
        let Some(python) = std::env::var_os("NODALAB_QA_FOOTPRINT_PYTHON") else {
            return;
        };
        let mut f = footprint("R", "R_Axial_P10.16mm", &["SIG", "0"]);
        f["side"] = json!("B.Cu");
        f["angle"] = json!(90.);
        f["pads"].as_array_mut().unwrap().reverse();
        let original = fixture(f, json!([]));
        let mut w = workspace(&original);
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source.kpcb");
        let dest = dir.path().join("changed.kpcb");
        std::fs::write(&src, serde_json::to_vec(&original).unwrap()).unwrap();
        w.replace_footprint(0, "R_0805").unwrap();
        std::fs::write(&dest, w.bytes().unwrap()).unwrap();
        let script = r#"import json,sys
from PyQt6.QtWidgets import QApplication
from nodalab.pcb import PcbBoard
from nodalab.ui.pcb_editor import PcbEditorWidget
app=QApplication([])
raw=lambda name: json.load(open(name))['board']
board=PcbBoard.from_dict(raw(sys.argv[1]))
editor=PcbEditorWidget(board=board)
assert editor.apply_properties(board.footprints[0], {'footprint_name':'R_0805'})
qt=board.to_dict()['footprints'][0]
rust=raw(sys.argv[2])['footprints'][0]
for key in ('reference','component_type','value','x_mm','y_mm','angle','width_mm','height_mm','side','pads','silkscreen'):
    assert qt[key]==rust[key], (key,qt[key],rust[key])
print('Legacy Qt agrees on THT→0805 named nets, reversed source order, mirrored/rotated geometry and kept placement')"#;
        let out = std::process::Command::new(python)
            .args(["-c", script])
            .arg(src)
            .arg(dest)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("XDG_CONFIG_HOME", dir.path())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        println!("{}", String::from_utf8_lossy(&out.stdout));
    }
}
