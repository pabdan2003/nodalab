use super::*;
use iced::widget::column;
impl Dialog {
    pub(super) fn blocks_view<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let f = &self.fields;
        let mut controls = Column::new().spacing(6);
        let title = match self.kind {
            Kind::Library => {
                controls = controls.push(action(
                    t("Import .sub.json…", "Importar .sub.json…"),
                    msg(Event::ImportBlock),
                ));
                controls = controls.push(field(
                    t("Subcircuit", "Subcircuito"),
                    pick(f, "block", self.blocks.keys().cloned().collect()),
                ));
                if let Some(def) = self.blocks.get(&f["block"]) {
                    for p in list(def, "ports") {
                        controls = controls.push(field(name(p), text(string(p, "dir")).size(13)));
                    }
                }
                t("Place", "Colocar")
            }
            Kind::CreateBlock => {
                controls = controls
                    .push(field(
                        t("Subcircuit name", "Nombre del bloque"),
                        input(f, "block"),
                    ))
                    .push(
                        text(t(
                            "Connect ports or net labels to the pins you want to expose.",
                            "Conecta puertos o etiquetas a los pines que quieras exponer.",
                        ))
                        .size(12),
                    );
                t("Save", "Guardar")
            }
            Kind::Symbol(i) => {
                let c = &parts(a.sheet())[i];
                match kind(c) {
                    "PORT" => {
                        controls = controls
                            .push(field(
                                t("Pin name", "Nombre del pin"),
                                input(f, "port_name"),
                            ))
                            .push(field(
                                t("Direction", "Dirección"),
                                pick(
                                    f,
                                    "port_dir",
                                    ["in", "out", "bidir"].map(String::from).to_vec(),
                                ),
                            ))
                    }
                    "SUBCKT" => {
                        controls = controls
                            .push(field(t("IC text", "Texto del CI"), input(f, "ic_label")));
                        for (key, label) in [
                            ("ic_body_color", t("Body color", "Color del cuerpo")),
                            ("ic_text_color", t("Text color", "Color del texto")),
                        ] {
                            let color =
                                Color::parse(&f[key]).unwrap_or(if key == "ic_text_color" {
                                    rgb(0xffd43b)
                                } else {
                                    rgb(0x3776ab)
                                });
                            controls = controls.push(field(
                                label,
                                row![
                                    input(f, key),
                                    container(text(" ")).width(32).height(26).style(move |_| {
                                        container::Style::default().background(color)
                                    })
                                ]
                                .spacing(6),
                            ));
                        }
                        controls = controls
                            .push(
                                text(t(
                                    "#RRGGBB or blank for theme",
                                    "Color #RRGGBB o vacío para usar el tema",
                                ))
                                .size(11)
                                .color(MUTED),
                            )
                            .push(text(t("Pin layout", "Distribución de pines")).size(13));
                        for (j, p) in self.pins.iter().enumerate() {
                            controls = controls.push(field(
                                name(p),
                                pick_list(
                                    ["left", "right", "top", "bottom"],
                                    Some(string(p, "side")),
                                    move |v| msg(Event::Side(j, v.to_string())),
                                )
                                .style(ui::selector)
                                .padding(4)
                                .width(Fill)
                                .text_size(12),
                            ));
                        }
                    }
                    _ => {
                        controls = controls.push(field(
                            t("Net name", "Nombre de red"),
                            input(f, "sheet_label"),
                        ))
                    }
                }
                t("OK", "Aceptar")
            }
            _ => unreachable!(),
        };
        column![
            scrollable(controls.padding([0, 10])).height(Fill),
            row![
                choice(title, msg(Event::Accept), true).width(Fill),
                action(t("Cancel", "Cancelar"), msg(Event::Cancel)).width(Fill)
            ]
            .spacing(8)
        ]
        .spacing(8)
        .into()
    }
    pub(super) fn apply_block(&self, a: &mut App) -> Result<(), String> {
        match self.kind {
            Kind::Library => {
                let def = self
                    .blocks
                    .get(&self.fields["block"])
                    .ok_or("Selecciona un bloque")?;
                if !(1..=128).contains(&list(def, "ports").len()) {
                    return Err("Número de pines inválido".into());
                }
                a.block = def.clone();
                a.anchor = None;
                a.select(None);
                a.tool = Tool::Place("SUBCKT");
            }
            Kind::CreateBlock => {
                let key = self.fields["block"].trim();
                if self.blocks.contains_key(key) {
                    return Err("Ya existe un subcircuito con ese nombre".into());
                }
                let selected = a
                    .selections()
                    .iter()
                    .map(|sel| match sel {
                        Selection::Part(i) => *i,
                        Selection::Wire(j) => parts(a.sheet()).len() + j,
                    })
                    .collect::<Vec<_>>();
                let def = project::definition(a.sheet(), key, &selected)?;
                a.notice(project::save(&def)?.display().to_string());
            }
            Kind::Symbol(i) => {
                let mut c = parts(a.sheet())[i].clone();
                for (&key, s) in &self.fields {
                    let v = s.trim();
                    if key.ends_with("_color") && !v.is_empty() && Color::parse(v).is_none() {
                        return Err("Usa #RRGGBB".into());
                    }
                    if matches!(key, "port_name" | "sheet_label") && v.is_empty() {
                        return Err("Escribe un nombre".into());
                    }
                    c[key] = json!(v);
                }
                if kind(&c) == "SUBCKT" {
                    c["ic_pins"] = json!(self.pins);
                }
                if c != parts(a.sheet())[i] {
                    a.checkpoint();
                    replace_part(a.edit(), i, c);
                    a.refresh_simulation();
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
