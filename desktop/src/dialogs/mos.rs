// SPDX-License-Identifier: MIT
use super::*;
use crate::number_input::{Step, input as numeric};

// Coordinates in the form are Cartesian micrometres. The GDSII origin
// bypasses the canvas snap and the screen-space Y inversion.
fn nm(raw: &str, low: i64, high: i64) -> Option<i64> {
    let n = raw.trim().replace(',', ".").parse::<f64>().ok()? * 1000.;
    let rounded = n.round() as i64;
    ((n - rounded as f64).abs() < 1e-6 && (low..=high).contains(&rounded) && rounded % 5 == 0)
        .then_some(rounded)
}

impl Kind {
    pub(crate) fn is_mask(self) -> bool {
        matches!(
            self,
            Kind::Mos
                | Kind::Instance
                | Kind::Dimensions
                | Kind::NewCell
                | Kind::ExtractCell
                | Kind::ImportCell
        )
    }
}

impl Dialog {
    pub(crate) fn is_mask(&self) -> bool {
        self.kind.is_mask()
    }

    pub(super) fn mask_form<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let mut form = Column::new().spacing(8);
        match self.kind {
            Kind::Dimensions => {
                let step = a.physical.as_ref().unwrap().mask_step_nm();
                let pitch = Step::localized((step * 1e6).round().max(1.) as i128, 6);
                for (label, key) in [
                    ("X", "x"),
                    ("Y", "y"),
                    (t("Width", "Ancho"), "width"),
                    (t("Height", "Alto"), "height"),
                ] {
                    form = form.push(field(
                        format!("{label} (nm)"),
                        number_field(&self.fields, key, pitch),
                    ));
                }
            }
            Kind::NewCell | Kind::ExtractCell => {
                form = form.push(field(t("Name", "Nombre"), input(&self.fields, "cell")))
            }
            Kind::Instance | Kind::ImportCell if !self.mask_cells.is_empty() => {
                form = form
                    .push(field(
                        t("Cell", "Celda"),
                        pick(&self.fields, "cell", self.mask_cells.clone()),
                    ))
                    .push(
                        text(if self.fields["cell"].ends_with("_FILL") {
                            t(
                                "Includes density fill for standalone DRC. Click to place.",
                                "Incluye relleno para DRC aislado. Pulsa para colocar.",
                            )
                        } else {
                            t(
                                "Click in the layout to place the instance.",
                                "Pulsa en el diseño para colocar la instancia.",
                            )
                        })
                        .size(13),
                    )
            }
            _ => return action(t("Close", "Cerrar"), msg(Event::Cancel)).into(),
        }
        form.push(
            row![
                horizontal_space(),
                action(t("Cancel", "Cancelar"), msg(Event::Cancel)),
                choice(t("OK", "Aceptar"), msg(Event::Accept), true)
            ]
            .spacing(8),
        )
        .into()
    }

    pub(super) fn apply_mask_form(&self, a: &mut App) -> Result<(), String> {
        use physical::MaskAction as Action;
        let action = match self.kind {
            Kind::ExtractCell => Action::Extract(self.fields["cell"].clone()),
            Kind::ImportCell => {
                return a.physical.as_mut().ok_or("GDSII")?.import_cell(
                    self.mask_library.as_deref().ok_or("GDSII")?,
                    &self.fields["cell"],
                );
            }
            Kind::NewCell => Action::New(self.fields["cell"].clone()),
            Kind::Dimensions => {
                Action::Rect(["x", "y", "width", "height"].map(|k| self.fields[k].clone()))
            }
            Kind::Instance if self.mask_cells.contains(&self.fields["cell"]) => {
                Action::Place(self.fields["cell"].clone())
            }
            _ => return Err("GDSII".into()),
        };
        a.physical.as_mut().ok_or("GDSII")?.accept_mask_form(action)
    }

    pub(super) fn init_mos(&mut self) {
        self.fields.extend(
            [
                ("device", "NMOS LV"),
                ("width", "1.000"),
                ("length", "0.130"),
                ("fingers", "1"),
                ("x", "0.000"),
                ("y", "0.000"),
            ]
            .map(|(k, v)| (k, v.to_owned())),
        );
    }

    pub(super) fn mos_view<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let dim = |key: &'static str, id: &'static str, low: i64, high: i64| {
            let step = Step::localized(5, 3).bounded(low as f64 / 1000., high as f64 / 1000.);
            row![
                numeric("", &self.fields[key], step, move |s| msg(Event::Edit(
                    key, s
                )))
                .id(text_input::Id::new(id))
                .style(field_style)
                .padding(6)
                .size(13)
                .steps_enabled(nm(&self.fields[key], low, high).is_some())
                .on_submit(msg(Event::Accept)),
                text("µm").size(13).width(24)
            ]
            .spacing(5)
            .align_y(Center)
        };
        iced::widget::column![
            field(
                t("Device", "Dispositivo"),
                pick(
                    &self.fields,
                    "device",
                    vec!["NMOS LV".into(), "PMOS LV".into()]
                )
            ),
            field(
                t("Width per finger", "Ancho por dedo"),
                dim("width", "silicon-width", 400, 100_000)
            ),
            field(
                t("Gate length", "Longitud de puerta"),
                dim("length", "silicon-length", 130, 10_000)
            ),
            field(
                t("Fingers", "Dedos"),
                numeric("", &self.fields["fingers"], Step::integer(1, 32), |s| msg(
                    Event::Edit("fingers", s)
                ))
                .id(text_input::Id::new("silicon-fingers"))
                .style(field_style)
                .padding(6)
                .size(13)
                .on_submit(msg(Event::Accept))
            ),
            field("X", dim("x", "mos-x", -2_000_000_000, 2_000_000_000)),
            field("Y", dim("y", "mos-y", -2_000_000_000, 2_000_000_000)),
            text(t(
                "Left bulk tie · alternating S/D · gate above",
                "Cuerpo a la izquierda · S/D alternos · puerta arriba"
            ))
            .size(12),
            row![
                action(
                    t("Place with cursor", "Colocar con cursor"),
                    msg(Event::PlaceMos)
                ),
                horizontal_space(),
                action(t("Cancel", "Cancelar"), msg(Event::Cancel)),
                choice(t("OK", "Aceptar"), msg(Event::Accept), true)
            ]
            .align_y(Center)
            .spacing(6)
        ]
        .spacing(6)
        .into()
    }

    pub(super) fn apply_mos(&self, a: &mut App, cursor: bool) -> Result<(), String> {
        let dim = |key: &str, low, high| {
            nm(&self.fields[key], low, high).ok_or_else(|| {
                format!(
                    "{} · {}–{} µm · {} 0.005 µm",
                    match key {
                        "width" => a.tr("Width", "Ancho"),
                        "length" => a.tr("Length", "Longitud"),
                        "x" => "X",
                        _ => "Y",
                    },
                    low as f64 / 1000.,
                    high as f64 / 1000.,
                    a.tr("step", "paso")
                )
            })
        };
        let pmos = self.fields["device"] == "PMOS LV";
        let width = dim("width", 400, 100_000)?;
        let length = dim("length", 130, 10_000)?;
        let fingers = self.fields["fingers"]
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=32).contains(n))
            .ok_or(a.tr("Fingers · 1–32", "Dedos · 1–32"))?;
        let origin = if cursor {
            None
        } else {
            Some([
                dim("x", -2_000_000_000, 2_000_000_000)?,
                dim("y", -2_000_000_000, 2_000_000_000)?,
            ])
        };
        a.physical
            .as_mut()
            .ok_or("GDSII")?
            .configure_mos(pmos, width, length, fingers, origin)
    }
}
