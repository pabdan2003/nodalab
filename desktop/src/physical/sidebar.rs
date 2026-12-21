// SPDX-License-Identifier: MIT
//! PCB-only inspector. The canvas/toolbar and mask tools retain their themes.
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::preferences::Scheme;
use iced::{
    Alignment::Center,
    Border,
    widget::{Column, Row, button, checkbox, column, container, pick_list, row, scrollable, text},
};

#[derive(Clone, Copy)]
struct Tones {
    base: Color,
    card: Color,
    stroke: Color,
    hover: Color,
    selected: Color,
    selected_border: Color,
    text: Color,
    muted: Color,
    red: Color,
    amber: Color,
}
const SIDEBAR_THEME: &str = "[internal PCB inspector]";

fn mix(background: Color, foreground: Color, strength: f32) -> Color {
    let lerp = |a, b| a + (b - a) * strength;
    Color::from_rgb(
        lerp(background.r, foreground.r),
        lerp(background.g, foreground.g),
        lerp(background.b, foreground.b),
    )
}

pub(crate) fn is_light(c: Color) -> bool {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b > 0.55
}

fn panel_theme(scheme: Option<&Scheme>) -> Theme {
    let base = scheme.map_or(PANEL, |s| s.color("panel"));
    let text = scheme.map_or(WHITE, |s| s.color("text"));
    Theme::custom(
        SIDEBAR_THEME.into(),
        iced::theme::Palette {
            background: base,
            text,
            primary: mix(base, text, 0.50),
            // The nested inspector does not use success colors. Carry the
            // theme's raised surface in this slot to reuse widget style hooks.
            success: scheme.map_or(BODY, |s| s.color("comp_body")),
            danger: if is_light(base) {
                rgb(0x98292d)
            } else {
                rgb(0xff9a9a)
            },
        },
    )
}

pub(crate) fn is_nested_theme(theme: &Theme) -> bool {
    // Other themes created by the application always have a NODALAB prefix.
    matches!(theme, Theme::Custom(c) if c.to_string() == SIDEBAR_THEME)
}

fn current(theme: &Theme) -> Tones {
    let p = theme.palette();
    Tones {
        base: p.background,
        card: p.success,
        stroke: mix(p.background, p.text, 0.28),
        hover: mix(p.background, p.text, 0.12),
        selected: mix(p.background, p.text, 0.20),
        selected_border: p.primary,
        text: p.text,
        muted: mix(p.background, p.text, 0.74),
        red: p.danger,
        amber: if is_light(p.background) {
            rgb(0x855411)
        } else {
            rgb(0xffc261)
        },
    }
}
fn border(color: Color, r: f32) -> Border {
    Border {
        color,
        width: 1.,
        radius: r.into(),
    }
}
pub(crate) fn button_style(theme: &Theme, s: button::Status, selected: bool) -> button::Style {
    let t = current(theme);
    button::Style {
        background: Some(
            match s {
                button::Status::Pressed => t.selected,
                button::Status::Hovered if !selected => t.hover,
                _ if selected => t.selected,
                _ => t.card,
            }
            .into(),
        ),
        text_color: if matches!(s, button::Status::Disabled) {
            t.muted
        } else {
            t.text
        },
        border: border(
            if selected {
                t.selected_border
            } else {
                t.stroke
            },
            5.,
        ),
        ..Default::default()
    }
}
pub(crate) fn field_style(
    theme: &Theme,
    s: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    use iced::widget::text_input::*;
    let t = current(theme);
    Style {
        background: t.card.into(),
        border: border(
            if matches!(s, Status::Focused) {
                t.selected_border
            } else {
                t.stroke
            },
            4.,
        ),
        icon: t.muted,
        placeholder: t.muted,
        value: t.text,
        selection: t.selected,
    }
}
fn check_style(theme: &Theme, s: checkbox::Status) -> checkbox::Style {
    let t = current(theme);
    let checked = matches!(
        s,
        checkbox::Status::Active { is_checked: true }
            | checkbox::Status::Hovered { is_checked: true }
    );
    checkbox::Style {
        background: (if checked {
            t.text
        } else if matches!(s, checkbox::Status::Hovered { .. }) {
            t.hover
        } else {
            t.card
        })
        .into(),
        border: border(if checked { t.text } else { t.selected_border }, 3.),
        icon_color: t.base,
        text_color: Some(if matches!(s, checkbox::Status::Disabled { .. }) {
            t.muted
        } else {
            t.text
        }),
    }
}
fn event(e: Event) -> Msg {
    Msg::Physical(e)
}
fn subhead<'a>(label: &'a str, t: Tones) -> iced::widget::Text<'a> {
    text(label).font(crate::ui::bold()).size(13).color(t.text)
}
fn quiet<'a>(label: impl Into<String>, t: Tones) -> iced::widget::Text<'a> {
    text(label.into()).size(12).color(t.muted)
}
fn card<'a>(body: impl Into<Element<'a, Msg>>, t: Tones) -> Element<'a, Msg> {
    container(body)
        .width(Fill)
        .padding([8, 9])
        .style(move |_| {
            container::Style::default()
                .background(t.card)
                .border(border(t.stroke, 6.))
        })
        .into()
}
fn control<'a>(
    body: impl Into<Element<'a, Msg>>,
    e: Event,
    selected: bool,
) -> button::Button<'a, Msg> {
    button(body)
        .on_press(event(e))
        .style(move |th, s| button_style(th, s, selected))
        .padding([5, 7])
}
fn inline_control<'a>(label: &'a str, e: Event, selected: bool) -> button::Button<'a, Msg> {
    control(text(label).size(12).width(Fill).center(), e, selected).width(Fill)
}
fn kv<'a>(key: &'a str, value: impl ToString, t: Tones) -> Element<'a, Msg> {
    row![
        text(key).size(12).color(t.muted).width(Fill),
        text(value.to_string()).size(12).color(t.text)
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}
fn scroll<'a>(body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    scrollable(body)
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(5).scroller_width(4),
        ))
        .into()
}
fn localized(en: bool) -> impl Fn(&'static str, &'static str) -> &'static str {
    move |a, b| if en { a } else { b }
}

impl Workspace {
    pub(super) fn pcb_side(&self, en: bool, appearance: Option<&Scheme>) -> Element<'_, Msg> {
        let tr = localized(en);
        let theme = panel_theme(appearance);
        let t = current(&theme);
        use Inspector::*;
        let mut navigation = Row::new().width(Fill).spacing(4);
        for (tab, id, label) in [
            (Nets, "pcb-inspector-nets", tr("Nets", "Redes")),
            (Layers, "pcb-inspector-layers", tr("Layers", "Capas")),
            (View, "pcb-inspector-view", tr("View", "Vista")),
            (Checks, "pcb-inspector-drc", "DRC"),
            (Board, "pcb-inspector-board", tr("Board", "Placa")),
        ] {
            navigation = navigation.push(
                container(
                    inline_control(label, Event::Inspect(tab), self.inspector == tab).height(29),
                )
                .id(container::Id::new(id))
                .width(Fill),
            );
        }

        let mut body = Column::new().spacing(10).width(Fill);
        if let Some(note) = self.silk_font_notice(en) {
            body = body.push(
                container(text(note).size(12).color(t.amber))
                    .id(container::Id::new("pcb-silk-font-warning")),
            );
        }
        if self.inspector == Board {
            body = body.push(card(self.silk_panel(en), t));
        }
        if let Some(track) = self.track_panel(en) {
            body = body.push(card(track, t));
        }
        if let Some(via) = self.through_via_panel(en) {
            body = body.push(card(via, t));
        }
        match self.inspector {
            Nets => body = body.push(self.pcb_nets_section(en, t)),
            Layers => body = body.push(self.pcb_layers_section(en, t)),
            View => body = body.push(self.pcb_view_section(en, t)),
            Checks => {
                body = body
                    .push(subhead(tr("Design rules", "Reglas de diseño"), t))
                    .push(card(
                        column![
                            quiet(
                                tr(
                                    "Copper, holes, layers, keepouts, edges and connectivity.",
                                    "Cobre, taladros, capas, exclusiones, bordes y conectividad."
                                ),
                                t
                            ),
                            inline_control(tr("Run DRC", "Ejecutar DRC"), Event::Check, false)
                        ]
                        .spacing(8),
                        t,
                    ));
            }
            Board => body = body.push(self.pcb_board_section(en, t)),
        }
        let pane = column![
            container(navigation).padding([9, 9]).width(Fill),
            container(iced::widget::Space::new(Fill, 1))
                .style(move |_| container::Style::default().background(t.stroke)),
            container(scroll(body.padding([9, 10])))
                .width(Fill)
                .height(Fill)
        ]
        .width(Fill)
        .height(Fill);
        let pane = if self.status.is_empty() {
            pane
        } else {
            let color = if self.error {
                t.red
            } else if self.warning {
                t.amber
            } else {
                t.muted
            };
            let report: Element<'_, Msg> =
                if self.inspector == Checks && self.status.starts_with("DRC ·") {
                    self.status
                        .lines()
                        .fold(Column::new().spacing(5), |col, line| {
                            let ink = if line.starts_with("ERROR") {
                                t.red
                            } else if line.starts_with("AVISO") {
                                t.amber
                            } else {
                                color
                            };
                            col.push(text(line).size(12).color(ink))
                        })
                        .into()
                } else {
                    text(&self.status).size(12).color(color).into()
                };
            // Wrap status in its own short scroll area so long diagnostic text
            // never pushes the pane controls or the canvas out of bounds.
            pane.push(
                container(scrollable(report).height(iced::Length::Shrink))
                    .padding([7, 10])
                    .max_height(if self.inspector == Checks { 320 } else { 130 }),
            )
        };
        let shell = row![
            container(iced::widget::Space::new(1, Fill))
                .style(move |_| container::Style::default().background(t.stroke)),
            container(pane).width(Fill).height(Fill)
        ]
        .width(284)
        .height(Fill);
        iced::widget::themer(
            theme,
            container(shell).id(container::Id::new("pcb-inspector")),
        )
        .text_color(|th| th.palette().text)
        .background(|th| th.palette().background.into())
        .into()
    }

    fn pcb_view_section(&self, en: bool, t: Tones) -> Element<'_, Msg> {
        let tr = localized(en);
        let mut visibility = Column::new().spacing(8).width(Fill);
        for (label, value, ev, id) in [
            (
                tr("Board fill", "Fondo de placa"),
                self.show_board,
                Event::ShowBoard,
                "pcb-display-board",
            ),
            (
                tr("Pad numbers", "Números de pads"),
                self.show_numbers,
                Event::ShowNumbers,
                "pcb-display-pads",
            ),
            (
                tr("Component values", "Valores de componentes"),
                self.show_values,
                Event::ShowValues,
                "pcb-display-values",
            ),
            (
                tr("Unrouted guides", "Guías de conexiones pendientes"),
                self.guides,
                Event::Guides,
                "pcb-display-guides",
            ),
        ] {
            visibility = visibility.push(
                container(
                    checkbox(label, value)
                        .style(check_style)
                        .size(15)
                        .text_size(13)
                        .on_toggle(move |_| event(ev.clone())),
                )
                .id(container::Id::new(id)),
            );
        }
        let mut grid = Row::new().width(Fill).spacing(4);
        for (v, id) in [
            (0.05, "pcb-grid-005"),
            (0.1, "pcb-grid-01"),
            (0.5, "pcb-grid-05"),
            (1., "pcb-grid-1"),
        ] {
            grid = grid.push(
                container(
                    control(
                        text(v.to_string()).size(12).width(Fill).center(),
                        Event::Grid(v),
                        self.grid == v,
                    )
                    .width(Fill),
                )
                .width(Fill)
                .id(container::Id::new(id)),
            );
        }
        column![
            subhead(tr("Visibility", "Visibilidad"), t),
            card(visibility, t),
            subhead(tr("Grid", "Rejilla"), t),
            card(
                column![kv(tr("Step (mm)", "Paso (mm)"), self.grid, t), grid].spacing(7),
                t
            )
        ]
        .spacing(7)
        .into()
    }

    fn pcb_outline_size(&self, en: bool, t: Tones) -> Option<Element<'_, Msg>> {
        use board_outline::Dimension::{Height, Width};
        let tr = localized(en);
        let width = self.outline_dimension(Width)?;
        let height = self.outline_dimension(Height)?;
        let input = |dimension, id, label, (value, invalid): (&str, bool)| {
            column![
                quiet(label, t),
                container(
                    number_input(
                        "mm",
                        value,
                        Step::MM.bounded(board_outline::MIN_SIZE, board_outline::MAX_SIZE),
                        move |v| event(Event::OutlineDimension(dimension, v))
                    )
                    .steps_enabled(!invalid)
                    .size(13)
                    .padding([5, 6])
                    .style(move |theme, state| {
                        let mut style = field_style(theme, state);
                        if invalid {
                            style.border.color = t.red;
                        }
                        style
                    })
                    .on_submit(event(Event::FinishOutlineDimension))
                )
                .id(container::Id::new(id))
            ]
            .spacing(3)
            .width(Fill)
        };
        let mut dim = column![
            quiet(tr("Dimensions", "Dimensiones"), t),
            row![
                input(
                    Width,
                    "pcb-outline-width",
                    tr("Width (mm)", "Ancho (mm)"),
                    width
                ),
                input(
                    Height,
                    "pcb-outline-height",
                    tr("Height (mm)", "Alto (mm)"),
                    height
                )
            ]
            .align_y(Center)
            .spacing(8)
        ]
        .spacing(7);
        if width.1 || height.1 {
            dim = dim.push(
                container(
                    text(tr(
                        "Enter a valid size in mm.",
                        "Ingresá una dimensión válida en mm.",
                    ))
                    .size(12)
                    .color(t.red),
                )
                .id(container::Id::new("pcb-outline-invalid")),
            );
        }
        Some(dim.into())
    }

    fn pcb_board_section(&self, en: bool, t: Tones) -> Element<'_, Msg> {
        let tr = localized(en);
        let b = self.board();
        let footprints = list(b, "footprints");

        let tracks = self.tracks_now().count();
        let mut metrics = Column::new().spacing(5);
        if let Some(inputs) = self.pcb_outline_size(en, t) {
            metrics = metrics.push(inputs);
        } else {
            let size = self.board_outline().map_or_else(
                |_| "–".into(),
                |[x, y, u, v]| format!("{:.2} × {:.2} mm", u - x, v - y),
            );
            metrics = metrics.push(kv(tr("Dimensions", "Dimensiones"), size, t));
        }
        let metrics = metrics.extend([
            container(kv(tr("Footprints", "Huellas"), footprints.len(), t))
                .id(container::Id::new("pcb-board-footprints-count"))
                .into(),
            kv(tr("Tracks", "Pistas"), tracks, t),
            kv(tr("Vias", "Vías"), self.vias_now().count(), t),
            kv(tr("Nets", "Redes"), self.board_nets().len(), t),
        ]);
        column![subhead(tr("Layout", "Diseño"), t), card(metrics, t)]
            .spacing(6)
            .into()
    }

    fn pcb_nets_section(&self, en: bool, t: Tones) -> Element<'_, Msg> {
        let tr = localized(en);
        let mut nets = column![
            subhead(tr("Connections", "Conexiones"), t),
            card(
                kv(
                    tr("Unrouted", "Sin rutear"),
                    self.airwires
                        .as_ref()
                        .map_or_else(|| "–".into(), |v| v.len().to_string()),
                    t
                ),
                t
            )
        ]
        .spacing(6);
        for (net, pads) in self.board_nets() {
            let id = container::Id::new(format!("pcb-net-{net}"));
            let active = self.highlight == net;
            let name = text(net.clone()).size(13).font(crate::ui::bold());
            let detail = quiet(pads.join(" · "), t);
            nets = nets.push(
                container(
                    control(
                        column![name, detail].spacing(3).width(Fill),
                        Event::Net(net),
                        active,
                    )
                    .width(Fill),
                )
                .id(id),
            );
        }
        nets.into()
    }

    fn pcb_layers_section(&self, en: bool, t: Tones) -> Element<'_, Msg> {
        let tr = localized(en);
        let mut out = column![subhead(tr("Visible layers", "Capas visibles"), t)].spacing(5);
        if self.mode == Mode::Silk {
            out = out.push(card(
                column![
                    pick_list(
                        ["F.SilkS", "B.SilkS"],
                        Some(self.layer.as_str()),
                        |s| event(Event::Layer(s.to_owned()))
                    )
                    .width(Fill)
                    .text_size(13),
                    row![
                        quiet(tr("Width (mm)", "Ancho (mm)"), t),
                        number_input(
                            "10",
                            &self.width,
                            Step::MM.bounded(f64::MIN_POSITIVE, 10_000.),
                            |s| event(Event::Width(s))
                        )
                        .style(field_style),
                        inline_control(tr("Invert", "Invertir"), Event::Invert, self.invert)
                    ]
                    .align_y(Center)
                    .spacing(6)
                ]
                .spacing(5),
                t,
            ));
        }
        if let Some(editor) = self.pcb_color_editor(en) {
            out = out.push(card(editor, t));
        }
        for layer in self.pcb_layer_names() {
            let hidden = self.hidden.contains(layer);
            let visibility = match layer {
                "Drill" => Some(("pcb-layer-holes", tr("Holes", "Agujeros"))),
                "Holes" => Some(("pcb-layer-holes-legacy", tr("Holes", "Agujeros"))),
                "Pads" => Some(("pcb-layer-pads", "Pads")),
                _ => None,
            };
            if let Some((id, label)) = visibility {
                let key = layer.to_owned();
                out = out.push(card(
                    container(
                        checkbox(label, !hidden)
                            .style(check_style)
                            .size(15)
                            .text_size(13)
                            .on_toggle(move |_| event(Event::Hide(key.clone()))),
                    )
                    .id(container::Id::new(id)),
                    t,
                ));
                continue;
            }
            let color = self
                .pcb_layer_color(layer)
                .or_else(|| self.layers.get(layer).copied())
                .unwrap_or(t.muted);
            let edit = self.pcb_color_editable(layer);
            let swatch = || {
                container(iced::widget::Space::new(14, 14)).style(move |_| {
                    container::Style::default()
                        .background(color)
                        .border(border(t.selected_border, 3.))
                })
            };
            let eye = iced::widget::Space::new(7, 7);
            let eye = container(eye).style(move |_| {
                container::Style::default()
                    .background(if hidden { t.card } else { t.muted })
                    .border(border(t.muted, 4.))
            });
            let mut label = row![
                eye,
                text(layer)
                    .size(13)
                    .color(if hidden { t.muted } else { t.text })
                    .width(Fill)
            ]
            .align_y(Center)
            .spacing(8);
            if !edit {
                label = label.push(swatch());
            }
            let toggle = control(label, Event::Hide(layer.to_owned()), false).width(Fill);
            let mut line = row![toggle].align_y(Center).spacing(5).width(Fill);
            if edit {
                line = line.push(
                    container(control(
                        swatch(),
                        Event::Color(pcb_colors::Action::Pick(layer.to_owned())),
                        false,
                    ))
                    .id(container::Id::new(format!("pcb-color-{layer}"))),
                );
            }
            out = out.push(line);
        }
        out.push(
            row![
                inline_control(
                    tr("Show all", "Mostrar todas"),
                    Event::Isolate(false),
                    false
                ),
                inline_control(tr("Isolate", "Aislar"), Event::Isolate(true), false)
            ]
            .spacing(5),
        )
        .push(inline_control(
            tr("Run DRC", "Ejecutar DRC"),
            Event::Check,
            false,
        ))
        .into()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use iced::{Point, Rectangle, Renderer, Size};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};

    struct Find<'a>(&'a str, Option<Rectangle>);
    impl Operation for Find<'_> {
        fn container(
            &mut self,
            id: Option<&Id>,
            b: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0.to_owned())) {
                assert!(self.1.replace(b).is_none());
            }
            children(self);
        }
    }
    fn locate(
        ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
        r: &Renderer,
        id: &str,
    ) -> Rectangle {
        let mut item = Find(id, None);
        ui.operate(r, &mut item);
        item.1.unwrap_or_else(|| panic!("missing {id}"))
    }
    fn fixture() -> Workspace {
        Workspace::open(Path::new(
            "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
        ))
        .unwrap()
    }
    fn renderer() -> Renderer {
        Renderer::Secondary(iced_tiny_skia::Renderer::new(
            iced::Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ))
    }
    fn click(w: &mut Workspace, schem: &Scheme, en: bool, r: &mut Renderer, id: &str) {
        let mut ui = UserInterface::build(
            w.view_with_pcb_side(en, Some(schem)),
            Size::new(840., 540.),
            Cache::new(),
            r,
        );
        let b = locate(&mut ui, r, id);
        assert!(
            b.width > 10. && b.height > 10. && b.center().y < 540.0,
            "{id}: {b:?}"
        );
        // The checkbox's container spans available width in some layouts,
        // but the painted checkbox and label both begin at its left edge.
        let p = Point::new(b.x + 6., b.center().y);
        let ev = [
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ];
        let mut messages = vec![];
        let _ = ui.update(
            &ev,
            iced::mouse::Cursor::Available(p),
            r,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        let [Msg::Physical(e)]: [Msg; 1] = messages
            .try_into()
            .unwrap_or_else(|s| panic!("{id}: {s:?}"))
        else {
            panic!("{id} did not emit a physical event");
        };
        drop(ui);
        w.event(e);
        assert!(!w.error, "{id}: {}", w.status);
    }
    fn scheme<'a>(a: &'a App, name: &str) -> &'a Scheme {
        a.appearance
            .options()
            .iter()
            .find(|s| s.to_string() == name)
            .unwrap()
    }
    const SZ: Size = Size::new(1024., 680.);
    fn draw(
        w: &Workspace,
        appearance: &Scheme,
        en: bool,
        r: &mut Renderer,
        stem: &str,
    ) -> (tiny_skia::Pixmap, Rectangle) {
        let mut ui = UserInterface::build(
            w.view_with_pcb_side(en, Some(appearance)),
            SZ,
            Cache::new(),
            r,
        );
        let selected_panel = w.inspector;
        let canvas = locate(&mut ui, r, "drawing");
        let pane = locate(&mut ui, r, "pcb-inspector");
        let view = locate(&mut ui, r, "pcb-inspector-view");
        let board = locate(&mut ui, r, "pcb-inspector-board");
        assert!(
            (pane.x - canvas.width - canvas.x).abs() < 1.,
            "panel does not align with canvas"
        );
        assert!(board.x + board.width <= pane.x + pane.width);
        assert!((view.width - board.width).abs() <= 1.);
        ui.draw(
            r,
            &Theme::Dark,
            &iced_core::renderer::Style { text_color: WHITE },
            iced::mouse::Cursor::Unavailable,
        );
        let Renderer::Secondary(r) = r else {
            unreachable!()
        };
        let (w, h) = (SZ.width as u32, SZ.height as u32);
        let mut p = tiny_skia::Pixmap::new(w, h).unwrap();
        let mut m = tiny_skia::Mask::new(w, h).unwrap();
        let viewport = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(w, h), 1.);
        r.draw::<&str>(
            &mut p.as_mut(),
            &mut m,
            &viewport,
            &[Rectangle::with_size(SZ)],
            PANEL,
            &[],
        );
        let point = |(x, y)| p.pixel(x as u32, y as u32).unwrap();
        let color = |c: Color| {
            [
                (c.b * 255.).round() as u8,
                (c.g * 255.).round() as u8,
                (c.r * 255.).round() as u8,
            ]
        };
        let rgb = |p: tiny_skia::PremultipliedColorU8| [p.red(), p.green(), p.blue()];
        let colors = current(&panel_theme(Some(appearance)));
        assert_eq!(rgb(point((pane.x + 3., pane.y + 3.))), color(colors.base));
        if matches!(selected_panel, Inspector::View | Inspector::Board) {
            let v = rgb(point((view.x + 8., view.y + 6.)));
            let b = rgb(point((board.x + 8., board.y + 6.)));
            let (active, inactive) = if selected_panel == Inspector::Board {
                (b, v)
            } else {
                (v, b)
            };
            assert_eq!(active, color(colors.selected));
            assert_eq!(inactive, color(colors.card));
            let sum = |a: [u8; 3], b: [u8; 3]| -> u16 {
                a.into_iter()
                    .zip(b)
                    .map(|(x, y)| u16::from(x.abs_diff(y)))
                    .sum()
            };
            assert!(sum(active, inactive) >= 55);
        }
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            let mut data = p.data().to_vec();
            for pixel in data.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            image::save_buffer(
                Path::new(&dir).join(if stem.starts_with("holes") {
                    format!("pcb27-{stem}.png")
                } else if stem.starts_with("pcb31") || stem.starts_with("pcb32") {
                    format!("{stem}.png")
                } else if stem.starts_with("pads") || stem.starts_with("outline") {
                    format!("pcb29-{stem}.png")
                } else {
                    format!("pcb25-sidebar-{stem}.png")
                }),
                &data,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        (p, canvas)
    }

    #[test]
    fn pcb25_sidebar_switches_tabs_and_preserves_view_controls() {
        let a = App::new();
        let light = scheme(&a, "Light");
        let mut r = renderer();
        let mut w = fixture();
        let original = w.bytes().unwrap();
        click(&mut w, light, false, &mut r, "pcb-inspector-view");
        assert_eq!(w.inspector, Inspector::View);
        let old = [w.show_board, w.show_numbers, w.show_values, w.guides];
        for id in [
            "pcb-display-board",
            "pcb-display-pads",
            "pcb-display-values",
            "pcb-display-guides",
        ] {
            click(&mut w, light, false, &mut r, id);
        }
        assert_eq!(
            [w.show_board, w.show_numbers, w.show_values, w.guides],
            old.map(|x| !x)
        );
        click(&mut w, light, false, &mut r, "pcb-grid-005");
        assert_eq!(w.grid, 0.05);
        click(&mut w, light, false, &mut r, "pcb-inspector-layers");
        assert_eq!(w.inspector, Inspector::Layers);
        click(&mut w, light, false, &mut r, "pcb-inspector-drc");
        assert_eq!(w.inspector, Inspector::Checks);
        click(&mut w, light, false, &mut r, "pcb-inspector-board");
        assert_eq!(w.inspector, Inspector::Board);
        click(&mut w, light, false, &mut r, "pcb-silk-add");
        assert!(w.placing_silk_text());
        w.handle(Event::Click((15., 15.))).unwrap();
        assert!(w.text_draft.is_some());
        w.handle(Event::Esc).unwrap();
        assert!(w.text_draft.is_none());
        click(&mut w, light, false, &mut r, "pcb-inspector-nets");
        assert_eq!(w.inspector, Inspector::Nets);
        assert!(!w.dirty());
        assert_eq!(w.bytes().unwrap(), original);
    }

    #[test]
    fn pcb32_board_summary_keeps_dimensions_and_count_without_per_footprint_buttons() {
        let a = App::new();
        let appearance = scheme(&a, "Dark (Default)");
        let mut r = renderer();
        let mut w = fixture();
        let saved = w.bytes().unwrap();
        let count = list(w.board(), "footprints").len();
        assert!(count > 1, "test board must contain a list of footprints");
        click(&mut w, appearance, false, &mut r, "pcb-inspector-board");
        for (en, stem) in [
            (false, "pcb32-board-summary-es"),
            (true, "pcb32-board-summary-en"),
        ] {
            let mut ui = UserInterface::build(
                w.view_with_pcb_side(en, Some(appearance)),
                SZ,
                Cache::new(),
                &mut r,
            );
            for id in [
                "pcb-outline-width",
                "pcb-outline-height",
                "pcb-board-footprints-count",
                "pcb-silk-add",
            ] {
                assert!(locate(&mut ui, &r, id).center().y < SZ.height);
            }
            for index in 0..count {
                let id = format!("pcb-footprint-{index}");
                let mut obsolete = Find(&id, None);
                ui.operate(&r, &mut obsolete);
                assert!(obsolete.1.is_none());
            }
            drop(ui);
            draw(&w, appearance, en, &mut r, stem);
        }
        assert!(!w.dirty());
        assert_eq!(w.bytes().unwrap(), saved);
    }

    #[test]
    fn pcb25_sidebar_real_pixels_follow_theme_and_leave_board_unchanged() {
        let a = App::new();
        let dark = scheme(&a, "Dark (Default)");
        let light = scheme(&a, "Light");
        let mut r = renderer();
        let mut w = fixture();
        w.handle(Event::Inspect(Inspector::View)).unwrap();
        let (d, area) = draw(&w, dark, true, &mut r, "dark-view-en");
        let (l, same_area) = draw(&w, light, false, &mut r, "light-view-es");
        assert_eq!(area, same_area);
        let [x, y, u, v] = w.board_outline().unwrap();
        let map = w.viewport.map(area);
        let a = map.pt((x, y));
        let b = map.pt((u, v));
        for y in (area.y + a.y) as u32 + 3..(area.y + b.y) as u32 - 3 {
            for x in (area.x + a.x) as u32 + 3..(area.x + b.x) as u32 - 3 {
                assert_eq!(d.pixel(x, y), l.pixel(x, y));
            }
        }
        w.handle(Event::Inspect(Inspector::Board)).unwrap();
        draw(&w, dark, false, &mut r, "dark-board-es");
        draw(&w, light, true, &mut r, "light-board-en");
    }
    #[test]
    fn pcb27_holes_is_visibility_only_and_does_not_dirty_the_board() {
        let a = App::new();
        let t = scheme(&a, "Dark (Default)");
        let mut r = renderer();
        let mut w = fixture();
        let original = w.bytes().unwrap();
        click(&mut w, t, true, &mut r, "pcb-inspector-layers");
        let has_toggle = {
            let mut ui = UserInterface::build(
                w.view_with_pcb_side(true, Some(t)),
                SZ,
                Cache::new(),
                &mut r,
            );
            let mut chooser = Find("pcb-color-Drill", None);
            ui.operate(&r, &mut chooser);
            assert!(chooser.1.is_none());
            let mut toggle = Find("pcb-layer-holes", None);
            ui.operate(&r, &mut toggle);
            toggle.1.is_some()
        };
        assert!(has_toggle);
        assert!(!w.pcb_color_editable("Drill"));
        w.handle(Event::ShowNumbers).unwrap();
        let [x, y, u, v] = w
            .shapes()
            .find(|s| s.layer == "Drill" && s.footprint_index.is_some())
            .unwrap()
            .bounds;
        let (on, canvas) = draw(&w, t, true, &mut r, "holes-on");
        let point = w.viewport.map(canvas).pt(((x + u) * 0.5, (y + v) * 0.5));
        let point = (
            (point.x + canvas.x).round() as u32,
            (point.y + canvas.y).round() as u32,
        );
        click(&mut w, t, true, &mut r, "pcb-layer-holes");
        assert!(w.hidden.contains("Drill"));
        assert!(w.color_draft.is_none());
        let (off, after) = draw(&w, t, true, &mut r, "holes-off");
        assert_eq!(after, canvas);
        let rgb = |p: &tiny_skia::Pixmap| {
            let pix = p.pixel(point.0, point.1).unwrap();
            [pix.blue(), pix.green(), pix.red()]
        };
        let visible = rgb(&on);
        let hidden = rgb(&off);
        assert_ne!(visible, hidden);
        eprintln!("PCB27 through-hole sample RGB, shown {visible:?}, hidden {hidden:?}");
        click(&mut w, t, true, &mut r, "pcb-layer-holes");
        assert!(!w.hidden.contains("Drill"));
        assert!(!w.dirty());
        assert_eq!(w.bytes().unwrap(), original);
    }

    #[test]
    fn pcb29_pads_only_toggle_visibility_and_keep_copper_colors() {
        let a = App::new();
        let appearance = scheme(&a, "Dark (Default)");
        let mut r = renderer();
        let fp = |reference: &str, x, side: &str| {
            json!({
                "reference":reference,"x_mm":x,"y_mm":12.,"side":side,
                "pads":[{"number":1,"x_mm":0.,"y_mm":0.,"pad_type":"smd","layers":["F.Cu"],"shape":"rect","width_mm":2.,"height_mm":2.}]
            })
        };
        let b = json!({"format":"nodalab-pcb","version":"1.0","board":{
            "outline":[0.,0.,40.,26.],
            "footprints":[fp("A1",10.,"F.Cu"),fp("A2",30.,"B.Cu")],
            "vias":[{"x_mm":20.,"y_mm":12.,"diameter_mm":1.8,"drill_mm":0.5,"layers":["F.Cu","B.Cu"],"technology":"mechanical"}],
            "layers":[
                {"name":"F.Cu","layer_type":"copper","color":"#13864F","enabled":true},
                {"name":"B.Cu","layer_type":"copper","color":"#4C78C9","enabled":true},
                {"name":"Pads","layer_type":"legacy","color":"#FF2222","enabled":true}
            ]
        }});
        let original = serde_json::to_vec(&b).unwrap();
        let mut w =
            Workspace::from_bytes("synthetic-legacy-pads.kpcb".into(), original.clone(), false)
                .unwrap();
        click(&mut w, appearance, false, &mut r, "pcb-inspector-layers");
        {
            let mut u = UserInterface::build(
                w.view_with_pcb_side(false, Some(appearance)),
                SZ,
                Cache::new(),
                &mut r,
            );
            assert!(locate(&mut u, &r, "pcb-layer-pads").height > 10.);
            let mut chooser = Find("pcb-color-Pads", None);
            u.operate(&r, &mut chooser);
            assert!(
                chooser.1.is_none(),
                "a legacy Pads record must never expose a chooser"
            );
        }
        assert!(!w.pcb_color_editable("Pads"));
        w.event(Event::Color(pcb_colors::Action::Pick("Pads".into())));
        assert!(w.color_draft.is_none());
        w.event(Event::ShowNumbers);
        let (on, canvas) = draw(&w, appearance, false, &mut r, "pads-on");
        let sample = |img: &tiny_skia::Pixmap, p: Pt| {
            let p = w.viewport.map(canvas).pt(p);
            let c = img
                .pixel(
                    (canvas.x + p.x).round() as u32,
                    (canvas.y + p.y).round() as u32,
                )
                .unwrap();
            [c.blue(), c.green(), c.red()]
        };
        let report = |img: &tiny_skia::Pixmap| {
            [(10., 12.), (30., 12.), (20.56, 12.), (20., 12.)].map(|p| sample(img, p))
        };
        let shows = report(&on);
        assert_eq!(
            shows,
            [[19, 134, 79], [76, 120, 201], [19, 134, 79], [11, 13, 16]]
        );
        // The borrow for the first framebuffer ends before the checkbox click.
        click(&mut w, appearance, false, &mut r, "pcb-layer-pads");
        assert!(w.hidden.contains("Pads"));
        assert!(!w.hidden.contains("Drill"));
        let (off, area) = draw(&w, appearance, false, &mut r, "pads-off");
        assert_eq!(area, canvas);
        let map = w.viewport.map(canvas);
        let rgb = |p: Pt| {
            let p = map.pt(p);
            let c = off
                .pixel(
                    (canvas.x + p.x).round() as u32,
                    (canvas.y + p.y).round() as u32,
                )
                .unwrap();
            [c.blue(), c.green(), c.red()]
        };
        let hidden = [(10., 12.), (30., 12.), (20.56, 12.), (20., 12.)].map(rgb);
        assert_eq!(hidden[0], hidden[1]);
        assert_eq!(hidden[0], hidden[2]);
        assert_ne!(hidden[0], shows[0]);
        assert_eq!(hidden[3], shows[3]);
        eprintln!("PCB29: pads (F, B), via ring and hole RGB: {shows:?} -> {hidden:?}");
        click(&mut w, appearance, false, &mut r, "pcb-layer-pads");
        assert!(!w.hidden.contains("Pads"));
        assert!(!w.dirty());
        assert_eq!(w.bytes().unwrap(), original);
    }

    fn type_dimension(w: &mut Workspace, t: &Scheme, r: &mut Renderer, id: &str, new: &str) {
        use iced::keyboard::{self, Key};
        use keyboard::key::{NativeCode, Physical};
        let mut ui =
            UserInterface::build(w.view_with_pcb_side(false, Some(t)), SZ, Cache::new(), r);
        let b = locate(&mut ui, r, id);
        let cursor = iced::mouse::Cursor::Available(b.center());
        let key = |s: &str, value: Option<&str>, modifiers| {
            let key = Key::Character(s.to_owned().into());
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: value.map(|v| v.to_owned().into()),
                modifiers,
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            })
        };
        let mut events = vec![
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::COMMAND,
            )),
            key("a", None, keyboard::Modifiers::COMMAND),
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::empty(),
            )),
        ];
        for char in new.chars() {
            let c = char.to_string();
            events.push(key(&c, Some(&c), keyboard::Modifiers::empty()));
        }
        if new.is_empty() {
            let key = Key::Named(keyboard::key::Named::Backspace);
            events.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: None,
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
        }
        let mut messages = vec![];
        let _ = ui.update(
            &events,
            cursor,
            r,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        drop(ui);
        assert_eq!(
            messages.len(),
            new.chars().count().max(1),
            "{id}: {messages:?}"
        );
        for m in messages {
            let Msg::Physical(e @ (Event::OutlineDimension(..) | Event::EditTrackWidth(_))) = m
            else {
                panic!("dimension action not delivered: {m:?}")
            };
            w.event(e);
        }
    }

    #[test]
    fn pcb31_iced_track_width_edits_only_existing_trace_live_and_undoes_as_one() {
        let a = App::new();
        let t = scheme(&a, "Light");
        let mut r = renderer();
        let data = json!({"format":"nodalab-pcb","board":{
            "outline":[0,0,48,38],"footprints":[],
            "rules":{"min_track_width_mm":0.2},
            "layers":[{"name":"F.Cu","color":"#e14c52","enabled":true}],
            "tracks":[{"width_mm":0.3,"net":"X","layer":"F.Cu","points":[[10,10],[18,10],[22,14]]}]
        }});
        let original = serde_json::to_vec(&data).unwrap();
        let mut w =
            Workspace::from_bytes("trace-width.kpcb".into(), original.clone(), false).unwrap();
        w.event(Event::Click((14., 10.)));
        assert_eq!(w.inspector, Inspector::Board);
        let id = "pcb-existing-track-width";
        type_dimension(&mut w, t, &mut r, id, ".65");
        let effective = w.effective_board().unwrap();
        assert_eq!(effective["tracks"][0]["width_mm"], 0.65);
        assert_eq!(
            effective["tracks"][0]["points"],
            data["board"]["tracks"][0]["points"]
        );
        assert_eq!(effective["layers"], data["board"]["layers"]);
        assert_eq!(w.track_width, "0.25", "route defaults changed");
        assert_eq!(w.edits.len(), 1, "typing is one undo action");
        let bytes = w.bytes().unwrap();
        type_dimension(&mut w, t, &mut r, id, "0");
        assert_eq!(w.bytes().unwrap(), bytes, "invalid width changed copper");
        let (pixmap, canvas) = draw(&w, t, false, &mut r, "pcb31-track-inspector-board");
        let point = w.viewport.map(canvas).pt((14., 10.24));
        let rgb = pixmap
            .pixel(
                (canvas.x + point.x).round() as u32,
                (canvas.y + point.y).round() as u32,
            )
            .unwrap();
        assert_eq!(
            [rgb.blue(), rgb.green(), rgb.red()],
            [0xe1, 0x4c, 0x52],
            "selected copper keeps its layer color at the wider new width"
        );
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        assert_eq!(w.selected_track_shape().unwrap().width, 0.3);
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), bytes);
    }

    #[test]
    fn pcb29_outline_size_edits_live_from_board_fields_and_refuses_invalid_size() {
        use board_outline::Dimension::{Height, Width};
        let a = App::new();
        let t = scheme(&a, "Light");
        let mut r = renderer();
        let mut data: Value = serde_json::from_slice(&fixture().bytes().unwrap()).unwrap();
        assert!(data["board"]["outline"].is_array());
        data["board"]["outline"] = json!([2.5, 1.25, 56., 38.]);
        let original = serde_json::to_vec(&data).unwrap();
        let mut w =
            Workspace::from_bytes("outline-fields.kpcb".into(), original.clone(), false).unwrap();
        let copper = w.effective_board().unwrap()["tracks"].clone();
        let [left, top, right, bottom] = w.board_outline().unwrap();
        // Direct size controls are available without selecting a canvas object.
        click(&mut w, t, false, &mut r, "pcb-inspector-board");
        assert_eq!(w.inspector, Inspector::Board);
        assert!(w.outline_dimension(Width).is_some());
        type_dimension(&mut w, t, &mut r, "pcb-outline-width", "61.75");
        let bounds = w.board_outline().unwrap();
        assert_eq!(
            bounds,
            [left, top, left + 61.75, bottom],
            "valid text applies before Enter"
        );
        assert_eq!(w.effective_board().unwrap()["tracks"], copper);
        let draw_after = w.bytes().unwrap();
        for invalid in ["0", "-1", ".", ""] {
            type_dimension(&mut w, t, &mut r, "pcb-outline-width", invalid);
            assert_eq!(w.outline_dimension(Width), Some((invalid, true)));
            assert_eq!(w.bytes().unwrap(), draw_after);
        }
        let _ = draw(&w, t, false, &mut r, "outline-board-invalid");
        type_dimension(&mut w, t, &mut r, "pcb-outline-width", "61.75");
        w.event(Event::FinishOutlineDimension);
        type_dimension(&mut w, t, &mut r, "pcb-outline-height", "40.5");
        assert_eq!(w.outline_dimension(Height), Some(("40.5", false)));
        assert_eq!(
            w.board_outline().unwrap(),
            [left, top, left + 61.75, top + 40.5]
        );
        assert_eq!(w.effective_board().unwrap()["tracks"], copper);
        let _ = draw(&w, t, false, &mut r, "outline-board-valid");
        w.event(Event::Undo);
        assert_eq!(
            w.board_outline().unwrap(),
            [left, top, left + 61.75, bottom]
        );
        w.event(Event::Undo);
        assert_eq!(w.board_outline().unwrap(), [left, top, right, bottom]);
        for (field, expected) in [(Width, right - left), (Height, bottom - top)] {
            let (value, invalid) = w.outline_dimension(field).unwrap();
            assert!(!invalid);
            assert_eq!(value.parse::<f64>().unwrap(), expected);
        }
        assert_eq!(w.bytes().unwrap(), original);
    }
}
