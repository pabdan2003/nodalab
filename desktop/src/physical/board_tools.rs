// SPDX-License-Identifier: MIT
//! PCB-only commands. Drafts never modify the board until a successful Apply.
use super::*;
use crate::ui::field_style;
use iced::{
    Alignment::Center,
    widget::{checkbox, column, container, horizontal_space, pick_list, row, text, text_input},
};
use pcb_properties::dialog_button;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Limits,
    Bga,
    Escape,
    Span,
    Shove,
    Pair,
    Auto,
    Zone,
    Connector,
    Tune,
    Print,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open(Tool),
    Browse,
    Field(usize, String),
    Toggle(usize, bool),
    Choose(String),
    Apply,
    Delete,
    Print,
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::BoardTool(a))
}
pub(super) struct Dialog {
    tool: Tool,
    fields: [String; 8],
    flags: [bool; 3],
    choices: Vec<String>,
    choice: usize,
    layers: Vec<String>,
    nets: Vec<String>,
    packages: Value,
    error: Option<String>,
}

fn decimal(s: &str) -> Result<f64, String> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.abs() <= 100000.)
        .ok_or_else(|| "Invalid dimension / Dimensión inválida".into())
}
fn polygon(s: &str) -> Result<Vec<Pt>, String> {
    let mut pts = vec![];
    for pair in s.split(';') {
        let (a, b) = pair.trim().split_once(',').ok_or("x,y; x,y; …")?;
        pts.push((decimal(a)?, decimal(b)?));
    }
    if pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 || pts.len() > 16384 {
        return Err("3–16384 vertices / vértices".into());
    }
    Ok(pts)
}
impl Dialog {
    fn new(w: &Workspace, tool: Tool) -> Result<Self, String> {
        let b = w.board();
        let [l, t, r, bottom] = w.board_outline()?;
        let layers = fabrication::layers(b)?
            .into_iter()
            .map(String::from)
            .collect();
        let nets = w.via_nets();
        let mut d = Self {
            tool,
            fields: Default::default(),
            flags: [false; 3],
            choices: vec![],
            choice: 0,
            layers,
            nets,
            packages: Value::Null,
            error: None,
        };
        match tool {
            Tool::Limits => {
                for (i, (k, default)) in rules::LIMITS.into_iter().enumerate() {
                    d.fields[i] = num(&b["rules"], k, default).to_string()
                }
                d.fields[3] = num(&b["rules"], "edge_clearance_mm", 0.25).to_string()
            }
            Tool::Bga | Tool::Span => {
                d.fields[0] = ((l + r) / 2.).to_string();
                d.fields[1] = ((t + bottom) / 2.).to_string();
                if tool == Tool::Bga {
                    d.fields[2] = (1..)
                        .map(|i| format!("U{i}"))
                        .find(|id| !list(b, "footprints").iter().any(|f| f["reference"] == *id))
                        .unwrap();
                    d.fields[3] = "0.32".into();
                } else {
                    d.fields[2] = d.nets.first().cloned().unwrap_or_default();
                    d.fields[3] = d.layers[0].clone();
                    d.fields[4] = d.layers[1].clone();
                    d.flags[0] = d.layers.len() > 2;
                    d.fields[5] = if d.flags[0] { "0.15" } else { "0.30" }.into();
                    d.fields[6] = if d.flags[0] { "0.30" } else { "0.70" }.into();
                }
            }
            Tool::Escape => {
                d.fields[0] = d.layers[1].clone();
                d.fields[1] = w.track_width.clone();
                d.flags[0] = d.layers.len() > 2;
                if let Some(i) = w.footprint_selection().next() {
                    let f = &b["footprints"][i];
                    d.fields[2] = string(f, "reference").into();
                    if f["side"] == "B.Cu" {
                        d.fields[0] = d.layers[d.layers.len() - 2].clone()
                    }
                }
            }
            Tool::Shove => d.flags[0] = w.shove,
            Tool::Auto => {
                d.fields[0] = w
                    .airwires
                    .as_ref()
                    .map(|v| v.len().to_string())
                    .unwrap_or_else(|| "—".into());
            }
            Tool::Pair => {
                d.fields[0] = w.track_layer.clone();
                d.fields[1] = d.nets.first().cloned().unwrap_or_default();
                d.fields[2] = d.nets.get(1).cloned().unwrap_or_default();
                d.fields[3] = w.track_width.clone();
                d.fields[4] = "0.25".into();
            }
            Tool::Print => {
                d.fields[0] = w.track_layer.clone();
            }
            Tool::Connector => {
                d.packages = serde_json::from_str(include_str!("connectors.json"))
                    .map_err(|e| e.to_string())?;
                d.choices = d.packages.as_object().unwrap().keys().cloned().collect();
                d.fields[0] = ((l + r) / 2.).to_string();
                d.fields[1] = ((t + bottom) / 2.).to_string()
            }
            Tool::Tune => {
                let length = w.track_length()?;
                d.fields[0] = (length + 1.).to_string();
                d.fields[1] = "2".into();
                d.fields[2] = format!("{length:.6} mm")
            }
            Tool::Zone => {
                d.choices.push("+".into());
                d.choices
                    .extend(list(b, "zones").iter().enumerate().map(|(i, z)| {
                        format!("{} · {} · {}", i + 1, string(z, "layer"), string(z, "net"))
                    }));
                d.zone(w, 0)?
            }
        }
        Ok(d)
    }
    fn zone(&mut self, w: &Workspace, i: usize) -> Result<(), String> {
        let [l, t, r, b] = w.board_outline()?;
        let z = i
            .checked_sub(1)
            .and_then(|i| list(w.board(), "zones").get(i));
        let outline = if let Some(z) = z {
            points(z, "points")?
        } else {
            vec![(l, t), (r, t), (r, b), (l, b)]
        };
        self.choice = i;
        let z = z.unwrap_or(&Value::Null);
        self.fields[0] = z["layer"].as_str().unwrap_or(&w.track_layer).into();
        self.fields[1] = z["net"]
            .as_str()
            .or_else(|| {
                self.nets
                    .iter()
                    .find(|n| **n == w.highlight || *n == "GND")
                    .or(self.nets.first())
                    .map(String::as_str)
            })
            .unwrap_or("")
            .into();
        self.fields[2] = outline
            .iter()
            .map(|(x, y)| format!("{x},{y}"))
            .collect::<Vec<_>>()
            .join("; ");
        self.fields[3] = num(z, "gap", 0.25).to_string();
        self.fields[4] = num(z, "spoke_width", 0.35).to_string();
        self.fields[5] = num(z, "priority", 0.).to_string();
        self.flags = [
            z["thermal"] != false,
            z["remove_islands"] == true,
            z["keepout"] == true,
        ];
        Ok(())
    }
    fn apply(&self, w: &mut Workspace, action: &Action) -> Result<(), String> {
        let fields = &self.fields;
        let number = |i: usize| decimal(&fields[i]);
        match self.tool {
            Tool::Limits => {
                let mut next = w.board()["rules"].clone();
                if next.is_null() {
                    next = json!({})
                }
                if !next.is_object() {
                    return Err("Reglas de placa inválidas".into());
                }
                for (i, (k, _)) in rules::LIMITS.into_iter().enumerate() {
                    let n = number(i)?;
                    if n <= 0. {
                        return Err("Los mínimos deben ser positivos".into());
                    }
                    next[k] = json!(n);
                }
                let edge = number(3)?;
                if edge < 0. {
                    return Err("Margen de borde negativo".into());
                }
                next["edge_clearance_mm"] = json!(edge);
                if next != w.board()["rules"] {
                    w.commit_board_settings(json!({"pcb_rules":next}))?
                }
                Ok(())
            }
            Tool::Bga => {
                let file = std::path::Path::new(fields[4].trim());
                if !file.is_file()
                    || file.metadata().map_err(|e| e.to_string())?.len() > 1024 * 1024
                {
                    return Err("CSV · selecciona un archivo de hasta 1 MB".into());
                }
                let csv = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
                w.import_bga(
                    &csv,
                    &fields[2],
                    number(3)?,
                    (number(0)?, number(1)?),
                    self.flags[0],
                )
            }
            Tool::Escape => w.escape(
                &fields[0],
                number(1)?,
                self.flags[0],
                self.flags[1],
                self.flags[2],
            ),
            Tool::Span => w.insert_span(
                routing::ViaSpec {
                    from: &fields[3],
                    to: &fields[4],
                    laser: self.flags[0],
                    filled: self.flags[1],
                    in_pad: self.flags[2],
                    drill: number(5)?,
                    land: number(6)?,
                },
                &fields[2],
                (number(0)?, number(1)?),
            ),
            Tool::Shove => {
                w.shove = self.flags[0];
                w.status = if w.shove {
                    "Push & shove · ON"
                } else {
                    "Push & shove · OFF"
                }
                .into();
                Ok(())
            }
            Tool::Auto => {
                if self.flags[0] {
                    w.auto_multilayer()
                } else {
                    w.autoroute()
                }
            }
            Tool::Pair => w.pair(
                &fields[0],
                [fields[1].trim(), fields[2].trim()],
                number(3)?,
                number(4)?,
            ),
            Tool::Tune => w.tune_selected(number(0)?, number(1)?),
            Tool::Print => {
                let bytes = fabrication::transfer(
                    &w.effective_board()?,
                    &fields[0],
                    self.flags[0],
                    self.flags[1],
                )?;
                #[cfg(target_os = "macos")]
                if matches!(action, Action::Print) {
                    return crate::print_doc::print_copper(&bytes);
                }
                if let Some(mut path) = rfd::FileDialog::new()
                    .set_file_name("pcb-copper.pdf")
                    .add_filter("PDF", &["pdf"])
                    .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension("pdf");
                        if path.exists() {
                            return Err("File exists / Ya existe el archivo".into());
                        }
                    }
                    if !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
                    {
                        return Err("PDF only / Solo PDF".into());
                    }
                    atomic_write(&path, &bytes)?;
                    w.status = format!("PDF · {}", path.display());
                }
                Ok(())
            }
            Tool::Connector => {
                let name = &self.choices[self.choice];
                let mut fp = self.packages[name].clone();
                fp.as_object_mut().unwrap().remove("name");
                let refs = list(w.board(), "footprints")
                    .iter()
                    .map(|f| string(f, "reference"))
                    .collect::<HashSet<_>>();
                let reference = (1..)
                    .map(|i| format!("J{i}"))
                    .find(|s| !refs.contains(s.as_str()))
                    .unwrap();
                let (x, y) = w.snap_placement((number(0)?, number(1)?));
                let [l, t, r, b] = w.board_outline()?;
                let (dx, dy) = (
                    num(&fp, "width_mm", 0.) / 2.,
                    num(&fp, "height_mm", 0.) / 2.,
                );
                if x - dx < l || x + dx > r || y - dy < t || y + dy > b {
                    return Err("Connector outside PCB / Conector fuera de la placa".into());
                }
                for (i, pad) in fp["pads"].as_array_mut().unwrap().iter_mut().enumerate() {
                    pad["number"] = json!(i + 1);
                    pad["net"] = json!(fields[2 + i].trim());
                    pad["label"] = json!("");
                }
                fp.as_object_mut().unwrap().extend(json!({"reference":reference,"component_type":"PCB_CONNECTOR","footprint_name":name,"value":"","x_mm":x,"y_mm":y,"angle":0,"side":"F.Cu"}).as_object().unwrap().clone());
                let index = list(w.board(), "footprints").len();
                w.commit_board_settings(json!({"output_connector":fp}))?;
                w.select_footprint_at(Some(index));
                w.status = reference;
                Ok(())
            }
            Tool::Zone => {
                let mut board = w.effective_board()?;
                let mut zones = list(&board, "zones").to_vec();
                if matches!(action, Action::Delete) {
                    zones.remove(
                        self.choice
                            .checked_sub(1)
                            .ok_or("Select a zone / Selecciona una zona")?,
                    );
                } else {
                    let net = fields[1].trim();
                    if !self.flags[2] && matches!(net, "" | "?") {
                        return Err("Select a net / Selecciona una red".into());
                    }
                    let priority = fields[5]
                        .parse::<i32>()
                        .map_err(|_| "Invalid priority / Prioridad inválida")?;
                    let mut z = self
                        .choice
                        .checked_sub(1)
                        .map(|i| zones[i].clone())
                        .unwrap_or(json!({}));
                    let values = json!({"layer":fields[0],"net":net,"points":polygon(&fields[2])?,"gap":number(3)?,"spoke_width":number(4)?,"priority":priority,"thermal":self.flags[0],"remove_islands":self.flags[1],"keepout":self.flags[2]});
                    z.as_object_mut()
                        .ok_or("Invalid zone")?
                        .extend(values.as_object().unwrap().clone());
                    if self.choice == 0 {
                        zones.push(z)
                    } else {
                        zones[self.choice - 1] = z
                    }
                }
                board["zones"] = json!(zones);
                fabrication::fills(&board)?;
                w.commit_board_settings(json!({"copper_zones":zones}))?;
                w.status = format!("Z · {}", zones.len());
                Ok(())
            }
        }
    }
    pub(super) fn view<'a>(&'a self, base: Element<'a, Msg>, en: bool) -> Element<'a, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let title = match self.tool {
            Tool::Limits => tr("Board design rules", "Reglas de placa"),
            Tool::Bga => tr("Import BGA", "Importar BGA"),
            Tool::Escape => tr("BGA escape", "Escape BGA"),
            Tool::Span => tr(
                "Blind, buried and laser vias",
                "Vías ciegas, enterradas y láser",
            ),
            Tool::Shove => tr("Interactive routing", "Enrutado interactivo"),
            Tool::Pair => tr("Differential pair", "Par diferencial"),
            Tool::Auto => tr("Autoroute", "Enrutado automático"),
            Tool::Zone => tr("Copper zones", "Zonas de cobre"),
            Tool::Tune => tr("Tune trace length", "Ajustar longitud de pista"),
            Tool::Connector => tr("Add output connector", "Añadir conector de salida"),
            Tool::Print => tr("Print copper", "Imprimir cobre"),
        };
        let mut items = column![text(title).size(17)].spacing(12);
        let input = |i: usize| {
            text_input("", &self.fields[i])
                .size(13)
                .style(field_style)
                .on_input(move |s| event(Action::Field(i, s)))
        };
        let field = |label: &'static str, i: usize| {
            row![text(label).width(185).size(13), input(i)].align_y(Center)
        };
        let toggle = |label: &'static str, i: usize| {
            checkbox(label, self.flags[i])
                .text_size(13)
                .on_toggle(move |b| event(Action::Toggle(i, b)))
        };
        let net = |label: String, i: usize| {
            row![
                text(label).width(115).size(13),
                input(i),
                pick_list(self.nets.as_slice(), None::<String>, move |s| event(
                    Action::Field(i, s)
                ))
                .placeholder(tr("Nets", "Redes"))
                .text_size(13)
            ]
            .spacing(6)
            .align_y(Center)
        };
        if !self.choices.is_empty() {
            items = items.push(
                row![
                    text(if self.tool == Tool::Zone {
                        tr("Zone (+ to add)", "Zona (+ para crear)")
                    } else {
                        tr("Footprint", "Huella")
                    })
                    .size(13)
                    .width(145),
                    pick_list(
                        self.choices.as_slice(),
                        Some(self.choices[self.choice].clone()),
                        |s| event(Action::Choose(s))
                    )
                    .text_size(13)
                    .width(Fill)
                ]
                .align_y(Center),
            )
        }
        if matches!(self.tool, Tool::Print | Tool::Zone | Tool::Pair) {
            items = items.push(
                row![
                    text(tr("Copper layer", "Capa de cobre"))
                        .width(185)
                        .size(13),
                    pick_list(self.layers.as_slice(), Some(self.fields[0].clone()), |s| {
                        event(Action::Field(0, s))
                    })
                    .text_size(13)
                    .width(Fill)
                ]
                .align_y(Center),
            )
        }
        let layer = |label: &'static str, i: usize| {
            row![
                text(label).size(13).width(185),
                pick_list(
                    self.layers.as_slice(),
                    Some(self.fields[i].clone()),
                    move |s| event(Action::Field(i, s))
                )
                .text_size(13)
                .width(Fill)
            ]
            .align_y(Center)
        };
        match self.tool {
            Tool::Limits => {
                items=items.push(field(tr("Clearance (mm)","Separación (mm)"),0))
                    .push(field(tr("Min. trace width (mm)","Ancho mínimo (mm)"),1))
                    .push(field(tr("Mechanical drill (mm)","Taladro mecánico (mm)"),2))
                    .push(field(tr("Edge clearance (mm)","Margen de borde (mm)"),3))
                    .push(text(tr("Use the limits of your fabrication process. Stricter net rules still apply.","Usa los límites del proceso de fabricación. Se mantienen las reglas más estrictas por red.")).size(13));
            }
            Tool::Shove => {
                items=items
.push(toggle(tr("Push traces and vias","Empujar pistas y vías"),0))
.push(text(tr("Route between two terminals. Locked objects, pads and laser vias stay fixed.","Traza entre dos terminales. Las pistas bloqueadas, los pads y las vías láser permanecen fijos.")).size(13));
            }
            Tool::Bga => {
                items = items
                    .push(text("CSV · ball,x_mm,y_mm,net").size(13))
                    .push(
                        row![
                            input(4),
                            dialog_button(
                                tr("Browse…", "Buscar…"),
                                Some(event(Action::Browse)),
                                false
                            )
                        ]
                        .spacing(6),
                    )
                    .push(field(tr("Reference", "Referencia"), 2))
                    .push(field(tr("Pad diameter (mm)", "Diámetro de pad (mm)"), 3))
                    .push(field("X (mm)", 0))
                    .push(field("Y (mm)", 1))
                    .push(toggle(tr("Back side", "Cara posterior"), 0));
            }
            Tool::Span => {
                items = items
                    .push(net(tr("Net", "Red").into(), 2))
                    .push(layer(tr("From", "Desde"), 3))
                    .push(layer(tr("To", "Hasta"), 4))
                    .push(field("X (mm)", 0))
                    .push(field("Y (mm)", 1))
                    .push(field(tr("Drill (mm)", "Taladro (mm)"), 5))
                    .push(field(tr("Land (mm)", "Diámetro (mm)"), 6))
                    .push(toggle(tr("Laser", "Láser"), 0))
                    .push(toggle(
                        tr("Copper-filled stack", "Pila rellena de cobre"),
                        1,
                    ))
                    .push(toggle("Via-in-pad", 2));
            }
            Tool::Escape => {
                items = items
                    .push(
                        text(if self.fields[2].is_empty() {
                            tr("Select a BGA first", "Selecciona un BGA primero")
                        } else {
                            &self.fields[2]
                        })
                        .size(13),
                    )
                    .push(layer(tr("Destination", "Destino"), 0))
                    .push(field(tr("Width (mm)", "Ancho (mm)"), 1))
                    .push(toggle(tr("Laser", "Láser"), 0))
                    .push(toggle(
                        tr(
                            "Via-in-pad · copper filled",
                            "Via-in-pad · relleno de cobre",
                        ),
                        1,
                    ))
                    .push(toggle(
                        tr("Allow partial escape", "Permitir escape parcial"),
                        2,
                    ));
            }
            Tool::Auto => {
                items=items.push(text(format!("{} · {}",tr("Pending connections","Conexiones pendientes"),self.fields[0])).size(13)).push(text(tr("Try the active layer first, then other common layers. Existing copper stays in place. ","Se probará primero la capa activa y después las demás capas comunes. Se conservan las pistas existentes.")).size(13)).push(toggle(tr("Allow through vias","Permitir vías pasantes"),0));
            }
            Tool::Pair => {
                items = items
                    .push(net("+".into(), 1))
                    .push(net("−".into(), 2))
                    .push(field(tr("Width (mm)", "Ancho (mm)"), 3))
                    .push(field(tr("Gap (mm)", "Separación (mm)"), 4));
            }
            Tool::Print => {
                items = items
                    .push(toggle(
                        tr("Mirror horizontally", "Reflejar horizontalmente"),
                        0,
                    ))
                    .push(toggle(
                        tr("Include board outline", "Incluir contorno de placa"),
                        1,
                    ))
                    .push(
                        text(tr(
                            "Print at 100% for 1:1 scale.",
                            "Imprime al 100 % para mantener la escala 1:1.",
                        ))
                        .size(13),
                    )
            }
            Tool::Tune => {
                items = items
                    .push(row![
                        text(tr("Current length", "Longitud actual"))
                            .width(185)
                            .size(13),
                        text(&self.fields[2]).size(13)
                    ])
                    .push(field(tr("Target length (mm)", "Longitud objetivo (mm)"), 0))
                    .push(field(
                        tr("Maximum excursion (mm)", "Amplitud máxima (mm)"),
                        1,
                    ))
            }
            Tool::Connector => {
                items = items.push(field("X (mm)", 0)).push(field("Y (mm)", 1));
                for i in 0..list(&self.packages[&self.choices[self.choice]], "pads").len() {
                    items = items.push(net(
                        format!("{} {}", tr("Net on pin", "Red en pin"), i + 1),
                        i + 2,
                    ))
                }
            }
            Tool::Zone => {
                items = items
                    .push(net(tr("Net", "Red").into(), 1))
                    .push(
                        text(tr(
                            "Vertices in mm  ·  x,y; x,y; …",
                            "Vértices en mm  ·  x,y; x,y; …",
                        ))
                        .size(13),
                    )
                    .push(input(2))
                    .push(field(tr("Clearance (mm)", "Separación (mm)"), 3))
                    .push(field(tr("Spoke width (mm)", "Ancho del puente (mm)"), 4))
                    .push(field(tr("Priority", "Prioridad"), 5))
                    .push(toggle(tr("Thermal relief", "Alivio térmico"), 0))
                    .push(toggle(tr("Remove islands", "Eliminar islas"), 1))
                    .push(toggle(tr("Keepout", "Zona de exclusión"), 2))
            }
        }
        if let Some(e) = &self.error {
            items = items.push(text(e).size(13).color(RED))
        }
        let mut actions = row![].spacing(7);
        if self.tool == Tool::Zone && self.choice > 0 {
            actions = actions.push(dialog_button(
                tr("Delete", "Eliminar"),
                Some(event(Action::Delete)),
                false,
            ))
        }
        if cfg!(target_os = "macos") && self.tool == Tool::Print {
            actions = actions.push(dialog_button(
                tr("Print…", "Imprimir…"),
                Some(event(Action::Print)),
                false,
            ))
        }
        actions = actions
            .push(horizontal_space())
            .push(dialog_button(
                tr("Cancel", "Cancelar"),
                Some(Msg::Physical(Event::Esc)),
                false,
            ))
            .push(
                container(dialog_button(
                    if self.tool == Tool::Print {
                        "PDF…"
                    } else {
                        tr("OK", "Aceptar")
                    },
                    Some(event(Action::Apply)),
                    true,
                ))
                .id(container::Id::new("pcb-tool-apply")),
            );
        items = items.push(actions);
        pcb_properties::modal(
            base,
            items.into(),
            490,
            match self.tool {
                Tool::Limits => 380,
                Tool::Span => 606,
                Tool::Escape | Tool::Bga => 470,
                Tool::Auto => 340,
                Tool::Zone => 545,
                Tool::Connector | Tool::Pair => 410,
                _ => 286,
            },
        )
    }
}
impl Workspace {
    pub(super) fn tool_event(&mut self, a: Action) -> Result<(), String> {
        if let Action::Open(t) = a {
            self.board_tool = Some(Dialog::new(self, t)?);
            self.dismiss_footprint_properties();
            return Ok(());
        }
        let Some(mut d) = self.board_tool.take() else {
            return Ok(());
        };
        d.error = None;
        match a {
            Action::Field(i, s) if i < 8 => d.fields[i] = s,
            Action::Browse if d.tool == Tool::Bga => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .pick_file()
                {
                    d.fields[4] = path.display().to_string()
                }
            }
            Action::Toggle(i, v) if i < 3 => {
                d.flags[i] = v;
                if d.tool == Tool::Span {
                    if i == 0 {
                        d.fields[5] = if v { "0.15" } else { "0.30" }.into();
                        d.fields[6] = if v { "0.30" } else { "0.70" }.into();
                    }
                    if i > 0 && v && !d.flags[0] {
                        d.flags[0] = true;
                        d.fields[5] = "0.15".into();
                        d.fields[6] = "0.30".into()
                    }
                    if i == 2 && v {
                        d.flags[1] = true
                    }
                    if !d.flags[0] {
                        d.flags[1] = false
                    }
                    if !d.flags[1] {
                        d.flags[2] = false
                    }
                }
                if d.tool == Tool::Escape {
                    if i == 1 && v {
                        d.flags[0] = true
                    }
                    if !d.flags[0] {
                        d.flags[1] = false
                    }
                }
            }
            Action::Choose(s) => {
                if let Some(i) = d.choices.iter().position(|k| k == &s) {
                    if d.tool == Tool::Zone {
                        d.zone(self, i)?
                    } else {
                        d.choice = i
                    }
                }
            }
            Action::Apply | Action::Print | Action::Delete => match d.apply(self, &a) {
                Ok(()) => return Ok(()),
                Err(e) => d.error = Some(e),
            },
            _ => (),
        }
        self.board_tool = Some(d);
        Ok(())
    }
}
