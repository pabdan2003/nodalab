// SPDX-License-Identifier: MIT
use super::*;
use crate::ui::{action, choice, heading, theme_surface};
use iced::{
    Alignment::Center,
    widget::{column, container, horizontal_space, row, scrollable, text},
};
impl Desk {
    pub fn view(&self, en: bool) -> Element<'_, Msg> {
        let t = |a: &'static str, b: &'static str| if en { a } else { b };
        let idle = !self.running();
        let tool = |name: &'static str, a: Action| {
            action(name, msg(a.clone()))
                .on_press_maybe(idle.then(|| msg(a)))
                .width(Fill)
        };
        let mut side = column![
            heading(t("EXCHANGE", "INTERCAMBIO")),
            tool(t("Current hierarchy", "Jerarquía actual"), Action::Current),
            tool(
                t("Inspect GDSII…", "Inspeccionar GDSII…"),
                Action::Inspect(None)
            ),
            action(t("Open VCD…", "Abrir VCD…"), msg(Action::Vcd(None))).width(Fill),
            action(
                t("RTL schematic…", "Esquemático RTL…"),
                Msg::Show(dialogs::Kind::Rtl)
            )
            .width(Fill),
            heading(t("PROJECTS · JSON", "PROYECTOS · JSON"))
        ]
        .spacing(5);
        for kind in Kind::ALL {
            side = side.push(tool(kind.label(en), Action::Load(kind)));
        }
        if !self.jobs.is_empty() {
            side = side.push(heading(t("RECENT JOBS", "TRABAJOS RECIENTES")));
        }
        for (i, j) in self.jobs.iter().enumerate() {
            let label = j.kind.map_or("GDSII", |k| k.label(en));
            let status = match &j.output {
                None => "…",
                Some(o) if o.passed => "OK",
                Some(_) => "!",
            };
            side = side.push(
                choice(
                    format!("{}   {label}   {status}", j.id),
                    msg(Action::Select(i)),
                    self.project.is_none() && i == self.index,
                )
                .width(Fill),
            );
        }
        let mut body = column![].spacing(10);
        let problem = |s: String| {
            text(s).size(14).style(|theme| {
                let light = sidebar::is_light(theme_surface(theme, "panel"));
                text::Style {
                    color: Some(rgb(if light { 0x98292d } else { 0xff9a9a })),
                }
            })
        };
        if !self.error.is_empty() {
            body = body.push(problem(self.error.clone()));
        }
        if let Some(p) = &self.project {
            body=body.push(text(p.kind.label(en)).size(20)).push(text(p.path.display().to_string()).size(13))
            .push(text(if p.kind==Kind::Power {t("Local analysis. Each run creates a new output folder.","Análisis local. Cada ejecución crea una carpeta nueva.")}else{t("Only run trusted projects. External tools can execute project scripts.","Ejecuta solo proyectos de confianza. Las herramientas externas pueden ejecutar scripts del proyecto.")}).size(14))
            .push(scrollable(text(serde_json::to_string_pretty(&p.config).unwrap_or_default()).font(iced::Font::MONOSPACE).size(13)).height(Fill))
            .push(row![choice(t("Choose output and run…","Elegir destino y ejecutar…"),msg(Action::Execute),true),action(t("Cancel","Cancelar"),msg(Action::Select(self.index)))].spacing(6));
        } else if let Ok(job) = self.selected() {
            let title = job
                .kind
                .map_or(t("GDSII hierarchy", "Jerarquía GDSII"), |k| k.label(en));
            let mut head = row![text(title).size(19), horizontal_space()]
                .align_y(Center)
                .spacing(5);
            if job.folder.is_some() {
                head = head.push(action(
                    t("Output folder", "Carpeta de salida"),
                    msg(Action::Folder),
                ));
            }
            if job.output.is_some() {
                head = head.push(action(
                    t("Save log…", "Guardar registro…"),
                    msg(Action::Export),
                ));
            }
            body = body.push(head).push(text(&job.name).size(13));
            if let Some(out) = &job.output {
                let status = if out.passed && job.kind.is_none() {
                    t("Hierarchy resolved", "Jerarquía resuelta")
                } else if out.passed {
                    t("Checks passed", "Comprobaciones superadas")
                } else {
                    t("Review findings", "Revisar incidencias")
                };
                let status = format!("{status}  ·  {:.2} s", job.elapsed.unwrap_or_default());
                body = body.push(if out.passed {
                    text(status).size(14)
                } else {
                    problem(status)
                });
                if out.pex.is_some() {
                    body = body.push(action(
                        t("Simulate PEX…", "Simular PEX…"),
                        msg(Action::Preview),
                    ));
                }
                if let Some(path) = &out.gds {
                    body = body.push(tool(
                        t("Inspect routed GDSII", "Inspeccionar GDSII enrutado"),
                        Action::Inspect(Some(path.clone())),
                    ));
                }
                if !out.traces.is_empty() {
                    let mut traces = column![].spacing(3);
                    for path in &out.traces {
                        let file = path
                            .strip_prefix(job.folder.as_deref().unwrap_or(Path::new("")))
                            .unwrap_or(path);
                        traces = traces.push(action(
                            format!("VCD   {}", file.display()),
                            msg(Action::Vcd(Some(path.clone()))),
                        ));
                    }
                    body = body
                        .push(scrollable(traces).height((out.traces.len() as f32 * 32.).min(94.)));
                }
                let filter = |l: &&verification::Finding| {
                    !self.findings || matches!(l.level, Level::Warning | Level::Error)
                };
                let count = out.lines.iter().filter(filter).count();
                let last = count.saturating_sub(1) / PAGE;
                let page = self.page.min(last);
                let mut controls = row![
                    choice(
                        t("Findings only", "Solo incidencias"),
                        msg(Action::Filter),
                        self.findings
                    ),
                    text(format!("{count} {}", t("entries", "entradas"))).size(13),
                    horizontal_space()
                ]
                .align_y(Center)
                .spacing(5);
                if last > 0 {
                    if page > 0 {
                        controls = controls.push(action(
                            t("Previous", "Anterior"),
                            msg(Action::Page(page - 1)),
                        ));
                    }
                    controls = controls.push(text(format!("{} / {}", page + 1, last + 1)).size(13));
                    if page < last {
                        controls = controls
                            .push(action(t("Next", "Siguiente"), msg(Action::Page(page + 1))));
                    }
                }
                body = body.push(controls);
                let mut rows = column![].spacing(3);
                if page == 0 && !self.findings && !job.steps.is_empty() {
                    rows = rows.push(text(job.steps.join("\n")).size(12));
                }
                for l in out.lines.iter().filter(filter).skip(page * PAGE).take(PAGE) {
                    let level = l.level;
                    let prefix = match level {
                        Level::Error => "ERROR   ",
                        Level::Warning => t("WARN    ", "AVISO   "),
                        Level::Ok => "OK      ",
                        Level::Info => "        ",
                    };
                    rows = rows.push(
                        text(format!("{prefix}{}", l.message))
                            .font(iced::Font::MONOSPACE)
                            .size(13)
                            .style(move |theme| {
                                let light = sidebar::is_light(theme_surface(theme, "panel"));
                                text::Style {
                                    color: Some(match level {
                                        Level::Error => {
                                            rgb(if light { 0x98292d } else { 0xff9a9a })
                                        }
                                        Level::Warning => {
                                            rgb(if light { 0x855411 } else { 0xffc261 })
                                        }
                                        Level::Ok => rgb(if light { 0x00603c } else { 0x80dfb5 }),
                                        _ => theme_surface(theme, "text"),
                                    }),
                                }
                            }),
                    );
                }
                body = body.push(
                    scrollable(rows)
                        .id(scrollable::Id::new("eda-report"))
                        .height(Fill),
                );
            } else {
                body = body.push(text(t("Running…", "En ejecución…"))).push(
                    scrollable(
                        text(job.steps.join("\n"))
                            .font(iced::Font::MONOSPACE)
                            .size(13),
                    )
                    .anchor_bottom()
                    .height(Fill),
                );
            }
        } else {
            body=body.push(text(t("Inspect a design or load a project","Inspecciona un diseño o carga un proyecto")).size(20))
          .push(text(t("GDSII and VCD inspection leaves the active layout unchanged. RTL opens the schematic in stepping mode.","GDSII y VCD se inspeccionan sin modificar el diseño abierto. RTL abre el esquemático en modo paso a paso.")).size(14))
          .push(text(t("Select a project type and review the JSON before running. Results stay in a separate folder per job.","Elige un tipo de proyecto y revisa el JSON antes de ejecutarlo. Cada trabajo conserva sus resultados en una carpeta independiente.")).size(14));
        }
        column![
            row![
                text(t("EDA flow", "Flujo EDA")).size(20),
                horizontal_space(),
                action(t("Back to layout", "Volver al diseño"), msg(Action::Close))
            ]
            .align_y(Center),
            row![
                scrollable(side.padding(5)).width(232).height(Fill),
                container(body)
                    .width(Fill)
                    .height(Fill)
                    .padding(14)
                    .style(|theme| container::Style::default()
                        .background(theme_surface(theme, "panel"))
                        .color(theme_surface(theme, "text")))
            ]
            .spacing(12)
            .height(Fill)
        ]
        .spacing(14)
        .padding(16)
        .into()
    }
}
