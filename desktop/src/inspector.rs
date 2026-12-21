//! Inline drafts are tied to one selected part on one schematic sheet.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Field {
    Name,
    Value,
    Rotation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    sheet: usize,
    index: usize,
    selection: u64,
}

#[derive(Clone, Debug)]
pub(super) enum Event {
    Edit(Target, Field, String),
    Apply(Target, Field),
    Discard(Target, Field),
}

#[derive(Default)]
pub(super) struct State {
    selection: u64,
    drafts: BTreeMap<Field, String>,
    error: Option<(Field, &'static str)>,
}

impl State {
    pub(super) fn change_selection(&mut self) {
        self.selection = self.selection.wrapping_add(1);
        self.drafts.clear();
        self.error = None;
    }

    pub(super) fn draft(&self, field: Field) -> Option<&str> {
        self.drafts.get(&field).map(String::as_str)
    }

    pub(super) fn error(&self) -> Option<(Field, &'static str)> {
        self.error
    }

    pub(super) fn clear(&mut self, field: Field) {
        self.drafts.remove(&field);
        self.clear_error(field);
    }

    fn clear_error(&mut self, field: Field) {
        if self.error.is_some_and(|(errored, _)| errored == field) {
            self.error = None;
        }
    }
}

impl Field {
    pub(super) fn supports(self, part: &Value) -> bool {
        self != Self::Value
            || sensors::range(part).is_some()
            || (catalog::model(kind(part))["diode"].is_null()
                && catalog::model(kind(part))["FIXED_REGULATORS"].is_null()
                && matches!(
                    catalog::symbol(kind(part)),
                    "R" | "V"
                        | "I"
                        | "VAC"
                        | "C"
                        | "L"
                        | "POT"
                        | "LAMP"
                        | "BJT_NPN"
                        | "BJT_PNP"
                        | "NMOS"
                        | "PMOS"
                        | "OPAMP"
                        | "TL082"
                ))
    }

    pub(super) fn display(self, part: &Value) -> String {
        match self {
            Self::Name => name(part).to_owned(),
            Self::Value => value(part).to_string(),
            Self::Rotation => num(part, "angle", 0.).to_string(),
        }
    }
}

impl App {
    pub(super) fn inspector_target(&self) -> Option<Target> {
        if self.home
            || self.settings
            || self.physical.is_some()
            || self.pcb_setup.is_some()
            || !self.group.is_empty()
        {
            return None;
        }
        let index = self.selected()?;
        parts(self.sheet()).get(index)?;
        Some(Target {
            sheet: self.idx,
            index,
            selection: self.inspector.selection,
        })
    }

    pub(super) fn inspector_event(&mut self, event: Event) -> bool {
        let (target, field) = match &event {
            Event::Edit(target, field, _)
            | Event::Apply(target, field)
            | Event::Discard(target, field) => (*target, *field),
        };
        if self.dialog.is_some() || self.preferences || self.inspector_target() != Some(target) {
            return false;
        }
        let part = &parts(self.sheet())[target.index];
        if !field.supports(part) {
            return false;
        }
        match event {
            Event::Edit(_, _, text) => {
                let committed = field.display(part);
                self.inspector.clear_error(field);
                if text == committed {
                    self.inspector.drafts.remove(&field);
                } else {
                    self.inspector.drafts.insert(field, text);
                }
            }
            Event::Discard(..) => self.inspector.clear(field),
            Event::Apply(..) => {
                let Some(input) = self.inspector.draft(field) else {
                    return true;
                };
                match self.inspector_change(target.index, field, input) {
                    Ok(Some(next)) => {
                        let old = name(part).to_owned();
                        let new = name(&next).to_owned();
                        self.save_history();
                        if old != new {
                            rename_wire_endpoints(self.edit(), &old, &new);
                            for panel in &mut self.panels {
                                if panel.sheet == target.sheet
                                    && panel.i == target.index
                                    && panel.name == old
                                {
                                    panel.name = new.clone();
                                }
                            }
                        }
                        if field == Field::Rotation {
                            replace_part(self.edit(), target.index, next);
                        } else {
                            self.edit()["components"][target.index] = next;
                        }
                        self.inspector.clear(field);
                        self.refresh_simulation();
                        return true;
                    }
                    Ok(None) => {
                        self.inspector.clear(field);
                        return true;
                    }
                    Err(error) => self.inspector.error = Some((field, error)),
                }
            }
        }
        false
    }

    fn inspector_change(
        &self,
        index: usize,
        field: Field,
        input: &str,
    ) -> Result<Option<Value>, &'static str> {
        let current = &parts(self.sheet())[index];
        let mut next = current.clone();
        match field {
            Field::Name => {
                let reference = validate_reference(self.sheet(), index, input).map_err(
                    |error| match error {
                        ReferenceError::Empty => {
                            self.tr("Enter a reference.", "Escribí una referencia.")
                        }
                        ReferenceError::Duplicate => self.tr(
                            "Another component on this sheet has that reference.",
                            "Otro componente en esta hoja ya tiene esa referencia.",
                        ),
                        ReferenceError::Control => self.tr(
                            "Use printable characters only.",
                            "Usá únicamente caracteres visibles.",
                        ),
                    },
                )?;
                if reference == name(current) {
                    return Ok(None);
                }
                next["name"] = json!(reference);
            }
            Field::Value => {
                let n = parse_si(input).ok_or_else(|| {
                    self.tr(
                        "Enter a number, e.g. 4.7k or 100n.",
                        "Escribí un número, por ejemplo 4.7k o 100n.",
                    )
                })?;
                if n == value(current) {
                    return Ok(None);
                }
                if !panels::valid_value(current, n) {
                    return Err(if sensors::range(current).is_some() {
                        self.tr(
                            "The value is outside this sensor's range.",
                            "El valor está fuera del rango del sensor.",
                        )
                    } else {
                        self.tr("The value must be positive.", "El valor debe ser positivo.")
                    });
                }
                set_property(&mut next, "value", json!(n));
            }
            Field::Rotation => {
                let n = input
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        self.tr("Enter an angle in degrees.", "Escribí un ángulo en grados.")
                    })?
                    .rem_euclid(360.);
                if n == num(current, "angle", 0.).rem_euclid(360.) {
                    return Ok(None);
                }
                next["angle"] = json!(n);
            }
        }
        Ok(Some(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> App {
        let mut a = App::new();
        a.load(empty(), "inspector-test.csin".into());
        let r1 = catalog::create(a.sheet(), "R", (100., 100.));
        a.edit()["components"] = json!([r1]);
        let r2 = catalog::create(a.sheet(), "R", (350., 120.));
        a.edit()["components"].as_array_mut().unwrap().push(r2);
        let p1 = pins(&parts(a.sheet())[0])[0];
        let p2 = pins(&parts(a.sheet())[1])[0];
        let mut legacy = line(p1, p2);
        legacy["start"] = json!(name(&parts(a.sheet())[0]));
        legacy["end"] = json!(name(&parts(a.sheet())[1]));
        a.edit()["wires"] = json!([legacy]);
        a.saved = a.doc.clone();
        let _ = a.update(Msg::Select(Some(Selection::Part(0))));
        a
    }

    fn inline(a: &mut App, event: Event) {
        let _ = a.update(Msg::Inspector(event));
    }

    fn edit(a: &mut App, target: Target, field: Field, text: &str) {
        inline(a, Event::Edit(target, field, text.into()));
        inline(a, Event::Apply(target, field));
    }

    #[test]
    fn inspector_rename_keeps_links_and_pins_and_can_undo_redo_and_reopen() {
        let mut a = example();
        let target = a.inspector_target().unwrap();
        let original = a.doc.clone();
        let old = name(&parts(a.sheet())[0]).to_owned();
        let old_pins = pins(&parts(a.sheet())[0]);
        let old_wire = wire(&wires(a.sheet())[0]);
        let other = name(&parts(a.sheet())[1]).to_owned();

        inline(
            &mut a,
            Event::Edit(target, Field::Name, "  R_INPUT  ".into()),
        );
        assert_eq!(name(&parts(a.sheet())[0]), old);
        assert!(!a.dirty());
        inline(&mut a, Event::Apply(target, Field::Name));
        assert_eq!(name(&parts(a.sheet())[0]), "R_INPUT");
        assert_eq!(name(&parts(a.sheet())[1]), other);
        assert_eq!(pins(&parts(a.sheet())[0]), old_pins);
        assert_eq!(wire(&wires(a.sheet())[0]), old_wire);
        assert_eq!(wires(a.sheet())[0]["start"], "R_INPUT");
        assert_eq!(wires(a.sheet())[0]["end"], other);
        assert_eq!(a.undo.len(), 1);
        assert_eq!(a.inspector.draft(Field::Name), None);

        let renamed = a.doc.clone();
        let _ = a.update(Msg::Undo);
        assert_eq!(a.doc, original);
        let _ = a.update(Msg::Redo);
        assert_eq!(a.doc, renamed);
        let file_bytes = serde_json::to_vec(a.doc.as_ref()).unwrap();
        let reopened = parse(&file_bytes).unwrap();
        assert_eq!(name(&parts(sheet(&reopened, 0))[0]), "R_INPUT");
        assert_eq!(wires(sheet(&reopened, 0))[0]["start"], "R_INPUT");
    }

    #[test]
    fn inspector_rejects_duplicate_empty_unsupported_and_stale_edits() {
        let mut a = example();
        let target = a.inspector_target().unwrap();
        let other = name(&parts(a.sheet())[1]).to_owned();
        let original = a.doc.clone();
        for invalid in [
            " ",
            &other,
            "line
break",
        ] {
            edit(&mut a, target, Field::Name, invalid);
            assert_eq!(a.doc, original);
            assert_eq!(
                a.inspector.error().map(|(field, _)| field),
                Some(Field::Name)
            );
        }
        inline(&mut a, Event::Discard(target, Field::Name));
        assert_eq!(a.inspector.error(), None);
        assert_eq!(a.inspector.draft(Field::Name), None);
        let _ = a.update(Msg::Group(vec![Selection::Part(0), Selection::Part(1)]));
        assert!(a.inspector_target().is_none());
        edit(&mut a, target, Field::Name, "WRONG_PART");
        let _ = a.update(Msg::Select(None));
        assert!(a.inspector_target().is_none());
        edit(&mut a, target, Field::Name, "NOTHING_SELECTED");
        let _ = a.update(Msg::Select(Some(Selection::Part(0))));
        assert_ne!(a.inspector_target(), Some(target));
        edit(&mut a, target, Field::Name, "STALE");
        assert_eq!(a.doc, original);
        assert!(a.undo.is_empty());

        let gnd = catalog::create(a.sheet(), "GND", (300., 360.));
        a.edit()["components"]
            .as_array_mut()
            .unwrap()
            .push(gnd.clone());
        let _ = a.update(Msg::Select(Some(Selection::Part(2))));
        let target = a.inspector_target().unwrap();
        edit(&mut a, target, Field::Value, "25");
        assert_eq!(parts(a.sheet())[2], gnd);
        assert_eq!(a.inspector.draft(Field::Value), None);
    }

    #[test]
    fn inspector_does_not_write_behind_a_modal_or_after_switching_sheets() {
        let mut a = example();
        let target = a.inspector_target().unwrap();
        let old = name(&parts(a.sheet())[0]).to_owned();
        let _ = a.update(Msg::Show(dialogs::Kind::Bands));
        // Keep the underlying inspector visible, but commands from it cannot
        // mutate the document while the modal is active.
        assert_eq!(a.inspector_target(), Some(target));
        edit(&mut a, target, Field::Name, "BLOCKED");
        assert_eq!(name(&parts(a.sheet())[0]), old);
        let _ = a.update(Msg::Dismiss);
        let _ = a.update(Msg::AddSheet);
        let part = catalog::create(a.sheet(), "R", (100., 100.));
        a.edit()["components"] = json!([part.clone()]);
        let _ = a.update(Msg::Select(Some(Selection::Part(0))));
        assert_ne!(a.inspector_target(), Some(target));
        edit(&mut a, target, Field::Name, "WRONG_SHEET");
        assert_eq!(parts(a.sheet())[0], part);
        assert_eq!(name(&parts(sheet(&a.doc, target.sheet))[0]), old);
    }

    #[test]
    fn inspector_value_and_rotation_validate_preserve_sparse_defaults_and_keep_wiring() {
        let mut a = example();
        a.edit()["components"][0]
            .as_object_mut()
            .unwrap()
            .remove("angle");
        a.saved = a.doc.clone();
        let target = a.inspector_target().unwrap();
        let first = parts(a.sheet())[0].clone();
        edit(&mut a, target, Field::Rotation, "360");
        assert!(parts(a.sheet())[0].get("angle").is_none());
        assert!(a.undo.is_empty());
        edit(&mut a, target, Field::Value, "-55");
        assert_eq!(parts(a.sheet())[0], first);
        assert!(a.inspector.error().is_some());
        edit(&mut a, target, Field::Value, "4.7k");
        assert_eq!(value(&parts(a.sheet())[0]), 4700.);
        assert_eq!(a.inspector.error(), None);

        let before = pins(&parts(a.sheet())[0])[0];
        edit(&mut a, target, Field::Rotation, "-270");
        let after = pins(&parts(a.sheet())[0])[0];
        assert_ne!(before, after);
        assert_eq!(parts(a.sheet())[0]["angle"], 90.);
        assert!(near(wire(&wires(a.sheet())[0])[0], after));
        assert_eq!(a.undo.len(), 2);
    }
}
