// SPDX-License-Identifier: MIT
use super::{MaskAction as A, VerifyAction as V, verification::Level, *};
use crate::ui::{action, check_style, field_style, heading, theme_surface};
use iced::{
    Alignment::Center,
    widget::{
        Column, button, checkbox, column, container, row, scrollable, text, text_editor, text_input,
    },
};
fn edit(a: A) -> Msg {
    Msg::Physical(Event::MaskEdit(a))
}
fn verify(a: V) -> Msg {
    Msg::Physical(Event::Verify(a))
}
fn tr(en: bool) -> impl Fn(&'static str, &'static str) -> &'static str {
    move |a, b| if en { a } else { b }
}
impl Workspace {
    fn transforms(&self, en: bool) -> Element<'_, Msg> {
        let t = tr(en);
        let count = self.editor.selected.len();
        let is_ref = self.editor.selected.iter().any(|&i| {
            self.local(&self.root)
                .is_ok_and(|shapes| shapes[i].get("ref").is_some())
        });
        let mut row2 = row![
            action(t("Delete", "Borrar"), edit(A::Delete)),
            action(t("Duplicate", "Duplicar"), edit(A::Duplicate))
        ]
        .spacing(2);
        if is_ref && count == 1 {
            row2 = row2.push(action(t("Open cell", "Abrir celda"), edit(A::EnterCell)));
        } else if !is_ref {
            row2 = row2.push(action(t("Apply", "Aplicar"), edit(A::Apply)));
        }
        column![
            text(format!("{} · {count}", t("Selected", "Seleccionados"))).size(13),
            row![
                action("+90°", Msg::Rotate),
                action("−90°", Msg::RotateLeft),
                action(t("Flip X", "Reflejar X"), edit(A::Mirror(true))),
                action(t("Flip Y", "Reflejar Y"), edit(A::Mirror(false)))
            ]
            .spacing(2),
            row2,
            action(
                t("Cell from selection…", "Celda desde selección…"),
                Msg::Show(crate::dialogs::Kind::ExtractCell)
            )
        ]
        .spacing(4)
        .into()
    }
    pub(super) fn geometry_options(&self, en: bool) -> Element<'_, Msg> {
        let t = tr(en);
        match self.mode {
            Mode::Inspect if !self.editor.selected.is_empty() => self.transforms(en),
            Mode::Instance => text(format!(
                "{} · {}",
                self.editor.target,
                t("Click to place", "Pulsa para colocar")
            ))
            .size(13)
            .into(),
            Mode::Path | Mode::Polygon => row![
                action(t("Finish · Enter", "Terminar · Enter"), edit(A::Finish)),
                action(t("Last point", "Quitar punto"), edit(A::Delete))
            ]
            .spacing(4)
            .into(),
            Mode::Pin => row![
                text(t("Port", "Terminal")).size(13),
                text_input("IN", &self.editor.port)
                    .style(field_style)
                    .padding(5)
                    .size(13)
                    .on_input(|v| edit(A::Port(v)))
            ]
            .align_y(Center)
            .spacing(8)
            .into(),
            Mode::Align => text(t(
                "Pick the moving MOS terminal, then the fixed one.",
                "Elige el terminal MOS móvil y luego el fijo.",
            ))
            .size(13)
            .into(),
            _ => Column::new().into(),
        }
    }
    pub(super) fn verification_panel(&self, en: bool) -> Element<'_, Msg> {
        let t = tr(en);
        let c = &self.checks;
        let mut panel = column![
            heading(t("LOCAL CHECKS", "COMPROBACIONES LOCALES")),
            checkbox(t("Live widths and nets", "Anchos y redes en vivo"), c.live)
                .on_toggle(|_| verify(V::Live))
                .size(15)
                .text_size(13)
                .style(check_style),
            row![
                action(t("Check", "Comprobar"), Msg::Physical(Event::Check)),
                action(
                    t("Repair PMOS · pSD", "Reparar PMOS · pSD"),
                    Msg::Physical(Event::RepairPmos)
                )
            ]
            .spacing(4),
            heading(t("TRANSIENT", "TRANSITORIO")),
            action(
                t("Generic CMOS inverter", "Inversor CMOS genérico"),
                Msg::Physical(Event::Pex(PexAction::Load(true)))
            ),
            action(
                t("Open extracted netlist…", "Abrir netlist extraído…"),
                Msg::Physical(Event::Pex(PexAction::Load(false)))
            ),
            heading(t("EXTERNAL · SG13G2", "EXTERNO · SG13G2")),
            checkbox(
                t("Live core DRC · KLayout", "DRC básico en vivo · KLayout"),
                c.core
            )
            .on_toggle(|_| verify(V::Core))
            .size(15)
            .text_size(13)
            .style(check_style),
            action(
                if c.references.contains_key(&self.root) {
                    format!("CDL · {} · {}", self.root, t("Edit", "Editar"))
                } else {
                    t("LVS reference…", "Referencia LVS…").into()
                },
                verify(V::Reference)
            ),
        ]
        .spacing(5);
        if c.running.is_some() {
            panel = panel.push(text(t("Verifying…", "Verificando…")).size(14));
        } else {
            panel = panel.push(
                row![
                    action("DRC", verify(V::Run("drc"))),
                    action("LVS", verify(V::Run("lvs"))),
                    action("PEX", verify(V::Run("pex"))),
                    action(t("All", "Todo"), verify(V::Run("all")))
                ]
                .spacing(4),
            );
        }
        if c.extracted.is_some() {
            panel = panel.push(action(
                t("Simulate last extraction", "Simular última extracción"),
                verify(V::OpenPex),
            ));
        }
        panel = panel.push(
            row![
                action(t("Read report…", "Leer informe…"), verify(V::Import)),
                action(t("Save log…", "Guardar registro…"), verify(V::SaveLog))
            ]
            .spacing(5),
        );
        for (level, title) in [
            (Level::Error, t("Errors", "Errores")),
            (Level::Warning, t("Warnings", "Advertencias")),
        ] {
            let count = c.count(level);
            if count > 0 {
                panel = panel.push(action(
                    format!("{title} ({count}) · {}", t("Next", "Siguiente")),
                    verify(V::Next(level)),
                ));
            }
        }
        let mut rows = Column::new().spacing(4);
        let start = c.index.unwrap_or(0);
        for index in (start..c.entries.len()).chain(0..start).take(100) {
            let e = &c.entries[index];
            let label = match e.level {
                Level::Error => "ERROR",
                Level::Warning => t("WARNING", "AVISO"),
                Level::Ok => "OK",
                Level::Info => "INFO",
            };
            let level = e.level;
            let selected = c.index == Some(index);
            rows = rows.push(
                button(
                    column![
                        text(format!("{} · {label}", index + 1)).size(11),
                        text(&e.message).size(13)
                    ]
                    .spacing(3),
                )
                .padding(8)
                .width(Fill)
                .on_press(verify(V::Select(index)))
                .style(move |theme, status| {
                    let light = sidebar::is_light(theme_surface(theme, "comp_body"));
                    let (fg, bg) = match (level, light) {
                        (Level::Error, false) => (0xffd8da, 0x571f2a),
                        (Level::Error, true) => (0x801727, 0xffe6e8),
                        (Level::Warning, false) => (0xffe5a1, 0x503912),
                        (Level::Warning, true) => (0x694200, 0xfff1c9),
                        (Level::Ok, false) => (0xbcf5dc, 0x153f36),
                        (Level::Ok, true) => (0x12533d, 0xdef6eb),
                        (_, false) => (0xcee1ef, 0x263340),
                        (_, true) => (0x263340, 0xe4edf3),
                    };
                    button::Style {
                        background: Some(rgb(bg).into()),
                        text_color: rgb(fg),
                        border: iced::Border {
                            color: rgb(fg),
                            width: if selected || status == button::Status::Hovered {
                                1.
                            } else {
                                0.
                            },
                            radius: 4.into(),
                        },
                        ..Default::default()
                    }
                }),
            );
        }
        if c.entries.len() > 100 {
            panel = panel.push(
                text(t(
                    "Select an entry to bring it to the top.",
                    "Pulsa un mensaje para situarlo al inicio.",
                ))
                .size(12),
            );
        }
        scrollable(panel.push(rows).padding([3, 12]))
            .height(Fill)
            .into()
    }
    pub(super) fn reference_view<'a>(
        &'a self,
        en: bool,
        content: &'a text_editor::Content,
    ) -> Element<'a, Msg> {
        let t = tr(en);
        let mut bar = row![action(
            t("Open file…", "Abrir archivo…"),
            verify(V::External)
        )]
        .spacing(6);
        if self.template().is_ok() {
            bar = bar.push(action(
                t("CMOS template", "Plantilla CMOS"),
                verify(V::Template),
            ));
        }
        let body=column![text(format!("LVS · {}",self.root)).size(22),
        text(t("Define the intended circuit independently. Review the ports and sizes before comparing.","Define el circuito esperado por separado. Revisa los puertos y tamaños antes de comparar.")).size(14),
        bar,text_editor(content).font(iced::Font::MONOSPACE).on_action(|a|verify(V::Write(a))).height(260),
        text(if self.error{&self.status}else{""}).size(13).color(RED),
        row![action(t("Cancel","Cancelar"),verify(V::Cancel)),action(t("Use reference","Usar referencia"),verify(V::Accept))].spacing(10)
    ].spacing(12).max_width(720).padding(20);
        container(body).center(Fill).into()
    }
}
