// SPDX-License-Identifier: MIT
//! The placed component's reference/value, replaceable copper package, and
//! independent STEP asset are distinct settings, even when shown together.
use super::replacement::PropertiesPatch;
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::{action, field_style, selector, theme_surface};
use iced::{
    Alignment::Center,
    Border,
    widget::{
        Space, button, column, container, horizontal_space, mouse_area, opaque, pick_list, row,
        scrollable, stack, text, text_input,
    },
};

pub(super) const CONTEXT_WIDTH: f32 = 184.;
pub(super) const CONTEXT_HEIGHT: f32 = 69.;

#[derive(Clone, Debug)]
pub enum Action {
    Context(usize, [f32; 2]),
    Open(usize),
    ContextModel(usize),
    Choose(String),
    Field(usize, String),
    Side(String),
    Apply,
    Confirm,
    KeepCurrent,
    EditModel,
    Dismiss,
}
#[derive(Default)]
pub(super) struct State {
    menu: Option<(usize, [f32; 2])>,
    dialog: Option<Dialog>,
}
#[derive(Clone, PartialEq)]
struct Fields {
    package: String,
    numbers: [String; 3],
    value: String,
    side: String,
}
struct Dialog {
    index: usize,
    original: Fields,
    input: Fields,
    pending: Option<usize>,
    error: Option<String>,
}

impl Fields {
    fn new(w: &Workspace, index: usize) -> Option<Self> {
        let f = w.footprint_for_properties(index)?;
        let (x, y) = w.footprint_center(index)?;
        Some(Self {
            package: string(f, "footprint_name").into(),
            numbers: [
                x.to_string(),
                y.to_string(),
                num(f, "angle", 0.).to_string(),
            ],
            value: string(f, "value").into(),
            side: if f["side"] == "B.Cu" { "B.Cu" } else { "F.Cu" }.into(),
        })
    }
}
impl Dialog {
    fn patch(&self) -> Result<PropertiesPatch, String> {
        let number = |i: usize| {
            self.input.numbers[i]
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && v.abs() <= 100_000.)
                .ok_or_else(|| {
                    format!(
                        "{}: −100 000 … 100 000",
                        ["X (mm)", "Y (mm)", "Ángulo (°)"][i]
                    )
                })
        };
        let old = &self.original;
        let input = &self.input;
        Ok(PropertiesPatch {
            position: if old.numbers[..2] != input.numbers[..2] {
                Some((number(0)?, number(1)?))
            } else {
                None
            },
            angle: if old.numbers[2] != input.numbers[2] {
                Some(number(2)?)
            } else {
                None
            },
            value: (input.value != old.value).then(|| input.value.clone()),
            side: (input.side != old.side).then(|| input.side.clone()),
            package: (input.package != old.package).then(|| input.package.clone()),
        })
    }
}

#[derive(Clone, Eq, PartialEq)]
struct Package {
    name: String,
    technology: Option<&'static str>,
}
impl std::fmt::Display for Package {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(mount) = self.technology {
            write!(f, "{} · {mount}", self.name)
        } else {
            write!(f, "{}", self.name)
        }
    }
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::Properties(a))
}
pub(super) fn dialog_button(
    label: &'static str,
    msg: Option<Msg>,
    primary: bool,
) -> iced::widget::Button<'static, Msg> {
    button(text(label).size(13))
        .padding([5, 11])
        .on_press_maybe(msg)
        .style(move |theme: &Theme, status| {
            let palette = theme.extended_palette();
            let pair = match (primary, status) {
                (_, button::Status::Disabled) => palette.background.base,
                (true, button::Status::Hovered | button::Status::Pressed) => palette.primary.strong,
                (true, _) => palette.primary.base,
                (false, button::Status::Hovered | button::Status::Pressed) => {
                    palette.background.strong
                }
                (false, _) => palette.background.weak,
            };
            button::Style {
                background: Some(pair.color.into()),
                text_color: if status == button::Status::Disabled {
                    theme_surface(theme, "text_dim")
                } else {
                    pair.text
                },
                border: Border {
                    color: theme_surface(theme, "panel_brd"),
                    width: 1.,
                    radius: 5.into(),
                },
                ..Default::default()
            }
        })
}

pub(super) fn panel_style(t: &Theme) -> container::Style {
    container::Style::default()
        .background(theme_surface(t, "panel"))
        .color(theme_surface(t, "text"))
        .border(Border {
            width: 1.,
            color: theme_surface(t, "panel_brd"),
            radius: 6.into(),
        })
}
impl Workspace {
    pub(super) fn footprint_properties_open(&self) -> bool {
        self.pcb_properties.dialog.is_some()
    }
    pub(crate) fn dismiss_footprint_properties(&mut self) {
        self.pcb_properties = State::default();
    }
    pub(super) fn reset_footprint_replacement_review(&mut self) {
        if let Some(d) = &mut self.pcb_properties.dialog {
            d.pending = None;
            d.error = None;
        }
    }
    pub(super) fn refresh_footprint_properties(&mut self) {
        if let Some(index) = self.component_model_target() {
            self.pcb_properties.dialog = Fields::new(self, index).map(|input| Dialog {
                index,
                original: input.clone(),
                input,
                pending: None,
                error: None,
            });
        }
    }
    pub(crate) fn footprint_properties_active(&self) -> bool {
        self.board_tool.is_some()
            || self.rules.is_some()
            || self.stack.is_some()
            || self.artwork.is_some()
            || self.pcb_properties.menu.is_some()
            || self.pcb_properties.dialog.is_some()
    }
    pub(crate) fn component_model_target(&self) -> Option<usize> {
        self.pcb_properties.dialog.as_ref().map(|d| d.index)
    }
    pub(crate) fn ready_for_model_window(&mut self) -> bool {
        if self.board_tool.is_some()
            || self.rules.is_some()
            || self.stack.is_some()
            || self.artwork.is_some()
        {
            return false;
        }
        self.pcb_properties.menu = None;
        if let Some(d) = &mut self.pcb_properties.dialog
            && d.input != d.original
        {
            d.error = Some(
                "Aceptá o cancelá los cambios de propiedades antes de abrir el modelo STEP.".into(),
            );
            false
        } else {
            true
        }
    }
    fn select_context_component(&mut self, index: usize) -> Result<(), String> {
        self.whole_selected = false;
        self.selection_group.clear();
        self.selection_3d = Some(index);
        self.text_draft = None;
        self.select_through_via(None)?;
        self.select_track(None);
        self.select_board_outline(false)?;
        self.highlight.clear();
        self.mode = Mode::Inspect;
        self.anchor = None;
        Ok(())
    }
    fn apply_component_properties(&mut self, reviewed: bool) -> Result<(), String> {
        let Some(d) = self.pcb_properties.dialog.as_ref() else {
            return Ok(());
        };
        if reviewed && d.pending.is_none() {
            return Ok(());
        }
        let index = d.index;
        let pending = d.pending;
        let patch = d.patch();
        let result = (|| {
            let patch = patch?;
            let impact = self.footprint_properties_impact(index, &patch)?;
            if impact.routed_pads > 0 && (!reviewed || pending != Some(impact.routed_pads)) {
                return Ok(Some(impact.routed_pads));
            }
            self.edit_footprint_properties(index, &patch, reviewed)?;
            Ok(None)
        })();
        match result {
            Ok(Some(count)) => {
                let d = self.pcb_properties.dialog.as_mut().unwrap();
                d.pending = Some(count);
                d.error = None;
            }
            Ok(None) => self.dismiss_footprint_properties(),
            Err(error) => {
                let d = self.pcb_properties.dialog.as_mut().unwrap();
                d.pending = None;
                d.error = Some(error);
            }
        }
        Ok(())
    }
    pub(super) fn footprint_properties_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Context(i, p)
                if self.mode == Mode::Inspect && self.footprint_for_properties(i).is_some() =>
            {
                self.select_context_component(i)?;
                self.pcb_properties.menu = Some((i, p));
            }
            Action::Open(index) if self.footprint_for_properties(index).is_some() => {
                let input = Fields::new(self, index).ok_or("No se encontró la huella")?;
                self.select_context_component(index)?;
                self.pcb_properties.menu = None;
                self.pcb_properties.dialog = Some(Dialog {
                    index,
                    original: input.clone(),
                    input,
                    pending: None,
                    error: None,
                });
            }
            Action::Choose(package) => {
                if let Some(d) = &mut self.pcb_properties.dialog {
                    d.input.package = package;
                    d.pending = None;
                    d.error = None;
                }
            }
            Action::Field(i, value) => {
                if let Some(d) = &mut self.pcb_properties.dialog {
                    if let Some(field) = d.input.numbers.get_mut(i) {
                        *field = value;
                    } else if i == 3 {
                        d.input.value = value;
                    }
                    d.pending = None;
                    d.error = None;
                }
            }
            Action::Side(side) => {
                if let Some(d) = &mut self.pcb_properties.dialog {
                    d.input.side = side;
                    d.pending = None;
                    d.error = None;
                }
            }
            Action::Apply => self.apply_component_properties(false)?,
            Action::Confirm => self.apply_component_properties(true)?,
            Action::KeepCurrent => self.refresh_footprint_properties(),
            Action::EditModel => {
                if let Some(i) = self.component_model_target() {
                    self.model_event(models3d::Action::Edit(i))?;
                }
            }
            Action::ContextModel(i) if self.footprint_for_properties(i).is_some() => {
                self.pcb_properties.menu = None;
                self.model_event(models3d::Action::Edit(i))?;
            }
            Action::Dismiss => self.dismiss_footprint_properties(),
            _ => (),
        }
        Ok(())
    }
    pub(super) fn wrap_pcb_context<'a>(
        &'a self,
        base: Element<'a, Msg>,
        en: bool,
    ) -> Element<'a, Msg> {
        let Some((i, [x, y])) = self.pcb_properties.menu else {
            return base;
        };
        let item = container(
            column![
                container(
                    action(
                        if en {
                            "Properties…"
                        } else {
                            "Propiedades…"
                        },
                        event(Action::Open(i))
                    )
                    .width(Fill)
                )
                .id(container::Id::new("pcb-context-properties")),
                container(
                    action(
                        if en {
                            "3D model…   M"
                        } else {
                            "Modelo 3D…   M"
                        },
                        event(Action::ContextModel(i))
                    )
                    .width(Fill)
                )
                .id(container::Id::new("pcb-context-model")),
            ]
            .spacing(2),
        )
        .width(CONTEXT_WIDTH)
        .padding(3)
        .style(panel_style);
        stack![
            base,
            opaque(
                mouse_area(Space::new(Fill, Fill))
                    .on_press(event(Action::Dismiss))
                    .on_right_press(event(Action::Dismiss))
            ),
            column![
                Space::with_height(y),
                row![Space::with_width(x), opaque(item)]
            ]
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
    pub(super) fn wrap_pcb_properties<'a>(
        &'a self,
        base: Element<'a, Msg>,
        en: bool,
    ) -> Element<'a, Msg> {
        let Some(dialog) = &self.pcb_properties.dialog else {
            return base;
        };
        let i = dialog.index;
        let Some(fp) = self.footprint_for_properties(i) else {
            return base;
        };
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let current = self.current_model(i);
        let package = |name: String| Package {
            technology: self.footprint_mount(i, &name),
            name,
        };
        let current_package = string(fp, "footprint_name");
        let mut compatible = self.compatible_footprints(i);
        if !compatible.iter().any(|n| n == current_package) && !current_package.is_empty() {
            compatible.insert(0, current_package.to_owned());
        }
        let opts = compatible.into_iter().map(package).collect::<Vec<_>>();
        let selected = opts
            .iter()
            .find(|p| p.name == dialog.input.package)
            .cloned();
        fn field<'a>(label: &'static str, input: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
            row![
                container(text(label).size(13)).width(112),
                container(input).width(Fill)
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        }
        let mut fields = column![
            text(tr("PCB properties · mm", "Propiedades de PCB · mm")).size(19),
            field(
                tr("Footprint", "Huella"),
                text(format!("{} · {}", string(fp, "reference"), current_package)).size(14)
            ),
        ]
        .spacing(8);
        if !opts.is_empty() {
            fields = fields.push(field(
                tr("Footprint name", "Nombre de huella"),
                container(
                    pick_list(opts, selected, |p: Package| event(Action::Choose(p.name)))
                        .width(Fill)
                        .style(selector),
                )
                .id(container::Id::new("pcb-properties-footprint")),
            ));
        } else {
            fields = fields.push(field(
                tr("Footprint name", "Nombre de huella"),
                text(current_package).size(13),
            ));
        }
        const IDS: [&str; 3] = [
            "pcb-properties-x",
            "pcb-properties-y",
            "pcb-properties-angle",
        ];
        for (i, id) in IDS.iter().enumerate() {
            let label = ["X (mm)", "Y (mm)", tr("Angle (°)", "Ángulo (°)")][i];
            let step = if i == 2 { Step::DEG } else { Step::MM };
            fields = fields.push(field(
                label,
                container(
                    number_input(
                        "0",
                        &dialog.input.numbers[i],
                        step.bounded(-100_000., 100_000.),
                        move |s| event(Action::Field(i, s)),
                    )
                    .size(14)
                    .padding(4)
                    .style(field_style),
                )
                .id(container::Id::new(*id)),
            ));
        }
        fields = fields.push(field(
            tr("Value", "Valor"),
            container(
                text_input("", &dialog.input.value)
                    .on_input(|s| event(Action::Field(3, s)))
                    .size(14)
                    .padding(4)
                    .style(field_style),
            )
            .id(container::Id::new("pcb-properties-value")),
        ));
        fields = fields.push(field(
            tr("Side", "Cara"),
            container(
                pick_list(
                    ["F.Cu", "B.Cu"],
                    Some(if dialog.input.side == "B.Cu" {
                        "B.Cu"
                    } else {
                        "F.Cu"
                    }),
                    |s| event(Action::Side(s.into())),
                )
                .width(Fill)
                .style(selector),
            )
            .id(container::Id::new("pcb-properties-side")),
        ));
        if let Some(routed) = dialog.pending {
            let warning = if en {
                format!(
                    "This affects {routed} routed pad contact(s). Tracks stay where they are; review the connections."
                )
            } else {
                format!(
                    "El cambio afecta {routed} contacto(s) ya ruteado(s). Las pistas no se mueven; revisá las conexiones."
                )
            };
            fields = fields.push(
                container(
                    column![
                        text(warning).size(13),
                        row![
                            container(action(
                                tr("Confirm changes", "Confirmar cambios"),
                                event(Action::Confirm)
                            ))
                            .id(container::Id::new("pcb-properties-confirm")),
                            action(
                                tr("Keep current", "Mantener actual"),
                                event(Action::KeepCurrent)
                            ),
                        ]
                        .spacing(7),
                    ]
                    .spacing(6),
                )
                .id(container::Id::new("pcb-properties-impact")),
            );
        }
        if let Some(error) = dialog.error.as_deref() {
            fields = fields.push(text(error).size(13).color(RED));
        }
        if current.is_some()
            && (dialog.input.package != dialog.original.package
                || dialog.input.numbers[2] != dialog.original.numbers[2]
                || dialog.input.side != dialog.original.side)
        {
            fields=fields.push(text(tr("The STEP is retained. Verify alignment after changing the footprint or its orientation.",
                "Se conserva el STEP. Verificá la alineación después de cambiar la huella o su orientación.")).size(12));
        }
        let model_name = current
            .and_then(|m| m["name"].as_str())
            .unwrap_or(tr("No STEP assigned", "Sin STEP asignado"));
        fields = fields
            .push(field(
                tr("3D model", "Modelo 3D"),
                text(model_name).size(13),
            ))
            .push(
                row![
                    container(dialog_button(
                        tr("Choose or align STEP…", "Elegir o ajustar STEP…"),
                        Some(event(Action::EditModel)),
                        false,
                    ))
                    .id(container::Id::new("pcb-properties-model")),
                    horizontal_space(),
                    container(dialog_button(
                        tr("Cancel", "Cancelar"),
                        Some(event(Action::Dismiss)),
                        false
                    ))
                    .id(container::Id::new("pcb-properties-close")),
                    container(dialog_button(
                        tr("OK", "Aceptar"),
                        Some(event(Action::Apply)),
                        true
                    ))
                    .id(container::Id::new("pcb-properties-apply")),
                ]
                .spacing(6)
                .align_y(Center),
            );
        modal(base, fields.into(), 560, 495)
    }
}
pub(super) fn modal<'a>(
    base: Element<'a, Msg>,
    fields: Element<'a, Msg>,
    width: u16,
    height: u16,
) -> Element<'a, Msg> {
    let modal = opaque(
        container(scrollable(fields))
            .width(Fill)
            .max_width(width)
            .max_height(height)
            .padding(18)
            .style(panel_style)
            .id(container::Id::new("pcb-component-properties")),
    );
    stack![
        base,
        opaque(container(Space::new(Fill, Fill)).style(|_| {
            container::Style::default().background(Color {
                a: 0.43,
                ..Color::BLACK
            })
        })),
        container(modal)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(12)
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use iced::{Font, Point, Rectangle, Renderer, Size, keyboard, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            rect: Rectangle,
            kids: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0)) {
                self.1 = Some(rect);
            }
            kids(self);
        }
    }
    fn widget(
        w: &Workspace,
        id: &'static str,
        events: impl FnOnce(Rectangle) -> (Point, Vec<iced::Event>),
    ) -> Msg {
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::MONOSPACE,
            iced_core::Pixels(14.),
        ));
        let mut ui =
            UserInterface::build(w.view(true), Size::new(1040., 720.), Cache::new(), &mut r);
        let mut find = Find(id, None);
        ui.operate(&r, &mut find);
        let (p, events) = events(find.1.unwrap_or_else(|| panic!("missing {id}")));
        let mut messages = vec![];
        let _ = ui.update(
            &events,
            mouse::Cursor::Available(p),
            &mut r,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        assert_eq!(messages.len(), 1, "{id}: {messages:?}");
        messages.remove(0)
    }
    fn click(r: Rectangle) -> (Point, Vec<iced::Event>) {
        (
            r.center(),
            vec![
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ],
        )
    }
    fn send(w: &mut Workspace, action: Msg) {
        let Msg::Physical(e) = action else {
            panic!("{action:?}")
        };
        w.handle(e).unwrap();
    }
    #[test]
    fn pcb_properties_context_widget_routes_replacement_review_undo_and_step() {
        let mut source: Value = serde_json::from_str(include_str!(
            "../../../artifacts/pcb-iteration-4/pcb-acceptance.kpcb"
        ))
        .unwrap();
        let board = &mut source["board"];
        board["footprints"][0]["value"] = json!("330Ω");
        board["footprints"][0]["model_3d"] = json!({"name":"existing.stp","vertices":[[-1.,-1.,1.],[1.,-1.,1.],[0.,1.,1.]],"faces":[[0,1,2]],"colors":[[20,70,130]]});
        let mut w = Workspace::from_bytes(
            "properties-review.kpcb".into(),
            serde_json::to_vec(&source).unwrap(),
            false,
        )
        .unwrap();
        let original = w.effective_board().unwrap();
        let old = original["footprints"][0].clone();
        w.select_board_outline(true).unwrap();
        assert!(w.outline_editor.selected);
        send(&mut w, event(Action::Context(0, [150., 150.])));
        let open = widget(&w, "pcb-context-properties", click);
        assert!(matches!(
            open,
            Msg::Physical(Event::Properties(Action::Open(0)))
        ));
        send(&mut w, open);
        assert!(w.footprint_properties_open());
        assert!(!w.outline_editor.selected);
        assert!(!w.dirty());
        let pick = widget(&w, "pcb-properties-footprint", |r| {
            (
                r.center(),
                vec![
                    iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
                        keyboard::Modifiers::COMMAND,
                    )),
                    iced::Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Lines { x: 0., y: -1. },
                    }),
                ],
            )
        });
        let Msg::Physical(Event::Properties(Action::Choose(alternative))) = &pick else {
            panic!("{pick:?}")
        };
        assert_ne!(alternative, old["footprint_name"].as_str().unwrap());
        assert_eq!(w.footprint_mount(0, alternative), Some("SMD"));
        let impact = w.footprint_replacement_impact(0, alternative).unwrap();
        assert!(impact.routed_pads > 0);
        send(&mut w, pick);
        assert_eq!(
            w.effective_board().unwrap(),
            original,
            "routed footprint changes must not apply without informed action"
        );
        let apply = widget(&w, "pcb-properties-apply", click);
        send(&mut w, apply);
        assert_eq!(w.effective_board().unwrap(), original);
        let confirm = widget(&w, "pcb-properties-confirm", click);
        assert!(matches!(
            &confirm,
            Msg::Physical(Event::Properties(Action::Confirm))
        ));
        send(&mut w, confirm);
        let changed = w.effective_board().unwrap();
        let part = &changed["footprints"][0];
        for k in [
            "reference",
            "value",
            "model_3d",
            "component_type",
            "side",
            "x_mm",
            "y_mm",
            "angle",
        ] {
            assert_eq!(part[k], old[k], "{k}");
        }
        assert_ne!(part["footprint_name"], old["footprint_name"]);
        assert_ne!(part["pads"], old["pads"]);
        assert_eq!(changed["tracks"], original["tracks"]);
        assert!(!w.footprint_properties_open());
        send(&mut w, event(Action::Open(0)));
        let model = widget(&w, "pcb-properties-model", click);
        send(&mut w, model);
        assert!(w.viewing_3d() && w.draft_3d.is_some());
        w.handle(Event::Model(models3d::Action::Cancel)).unwrap();
        assert!(w.footprint_properties_open() && !w.viewing_3d());
        assert_eq!(
            w.effective_board().unwrap(),
            changed,
            "opening STEP does not modify the chosen footprint"
        );
        let close = widget(&w, "pcb-properties-close", click);
        send(&mut w, close);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.effective_board().unwrap(), original);
        assert!(!w.dirty());
    }
}
