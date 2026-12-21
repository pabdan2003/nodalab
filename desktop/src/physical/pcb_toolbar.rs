// SPDX-License-Identifier: MIT
//! Controls backed by the manual PCB router. Unsupported legacy actions do not
//! appear here until they have working native implementations.
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::{action, field_style, selector, theme_surface, themed_control};
use iced::{
    Alignment::Center,
    Point, Rectangle, Renderer,
    widget::{Row, button, canvas, container, pick_list, row, scrollable, text, tooltip},
};

type E = Event;
fn event(event: E) -> Msg {
    Msg::Physical(event)
}

#[derive(Clone, Copy)]
enum Symbol {
    Select,
    Rectangle,
    Polygon,
    Pin,
    Path,
    Route,
    Via,
    Fit,
    Box3d,
}

impl canvas::Program<Msg> for Symbol {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let lines: &[&[[f32; 2]]] = match self {
            Self::Select => &[&[[3., 10.], [3., 3.], [10., 3.]], &[[3., 3.], [13., 13.]]],
            Self::Rectangle => &[&[[2., 3.], [14., 3.], [14., 13.], [2., 13.], [2., 3.]]],
            Self::Polygon => &[&[
                [2., 12.],
                [3., 5.],
                [9., 2.],
                [14., 8.],
                [11., 14.],
                [2., 12.],
            ]],
            Self::Pin => &[&[[8., 14.], [8., 8.], [5., 5.], [8., 2.], [11., 5.], [8., 8.]]],
            Self::Path => &[&[[2., 13.], [7., 13.], [7., 3.], [14., 3.]]],
            Self::Route => &[
                &[[2., 13.], [5., 10.], [9., 10.], [14., 4.]],
                &[[1., 14.], [3., 14.]],
                &[[13., 3.], [15., 3.]],
            ],
            Self::Via => &[
                &[
                    [8., 1.5],
                    [13., 4.],
                    [15., 8.],
                    [13., 12.],
                    [8., 14.5],
                    [3., 12.],
                    [1., 8.],
                    [3., 4.],
                    [8., 1.5],
                ],
                &[[8., 6.], [10., 8.], [8., 10.], [6., 8.], [8., 6.]],
            ],
            Self::Fit => &[
                &[[2., 6.], [2., 2.], [6., 2.]],
                &[[10., 2.], [14., 2.], [14., 6.]],
                &[[14., 10.], [14., 14.], [10., 14.]],
                &[[6., 14.], [2., 14.], [2., 10.]],
            ],
            Self::Box3d => &[
                &[
                    [2., 5.],
                    [8., 2.],
                    [14., 5.],
                    [8., 8.],
                    [2., 5.],
                    [2., 11.],
                    [8., 14.],
                    [14., 11.],
                    [14., 5.],
                ],
                &[[8., 8.], [8., 14.]],
            ],
        };
        for line in lines {
            let p = canvas::Path::new(|p| {
                let [x, y] = line[0];
                p.move_to(Point::new(x, y));
                for &[x, y] in &line[1..] {
                    p.line_to(Point::new(x, y));
                }
            });
            f.stroke(
                &p,
                canvas::Stroke::default()
                    .with_color(theme_surface(theme, "text"))
                    .with_width(1.25)
                    .with_line_join(canvas::LineJoin::Round)
                    .with_line_cap(canvas::LineCap::Round),
            );
        }
        vec![f.into_geometry()]
    }
}
fn separator() -> Element<'static, Msg> {
    container(iced::widget::Space::new(1, 18))
        .style(|theme| container::Style::default().background(theme_surface(theme, "panel_brd")))
        .into()
}

pub(super) fn muted_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme_surface(theme, "text_dim")),
    }
}

fn tool(
    id: &'static str,
    label: &'static str,
    icon: Symbol,
    picked: bool,
    e: E,
) -> Element<'static, Msg> {
    let msg = event(e);
    let icon = canvas(icon).width(16).height(16);
    // Reuse the app's selection/hover treatment with an original vector icon.
    let button = button(row![icon, text(label).size(13)].spacing(5).align_y(Center))
        .padding([5, 7])
        .style(move |theme, status| themed_control(theme, status, picked))
        .on_press(msg);
    container(button).id(container::Id::new(id)).into()
}
impl Workspace {
    pub(super) fn physical_file_controls(en: bool) -> Row<'static, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        row![
            action(tr("Home", "Inicio"), Msg::Home),
            action(tr("Schematic", "Esquema"), event(E::Back)),
            action(tr("Open…", "Abrir…"), Msg::Open),
            action(tr("Save copy…", "Guardar copia…"), Msg::SaveAs),
            action(tr("Undo", "Deshacer"), event(E::Undo)),
            action(tr("Redo", "Rehacer"), event(E::Redo)),
        ]
        .align_y(Center)
        .spacing(4)
    }
    pub(super) fn physical_toolbar_scroll(bar: Row<'_, Msg>) -> Element<'_, Msg> {
        scrollable(bar)
            .width(Fill)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            ))
            .into()
    }
    pub(super) fn mask_toolbar(&self, en: bool) -> Element<'_, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let mode = |id, label, icon, m| tool(id, label, icon, self.mode == m, E::Mode(m));
        let mut bar = Row::new();
        if !cfg!(target_os = "macos") {
            bar = bar.push(Self::physical_file_controls(en)).push(separator());
        }
        let bar = bar
            .push(mode(
                "mask-select",
                tr("Select", "Seleccionar"),
                Symbol::Select,
                Mode::Inspect,
            ))
            .push(separator())
            .push(mode(
                "mask-rect",
                tr("Rectangle", "Rectángulo"),
                Symbol::Rectangle,
                Mode::Mask,
            ))
            .push(mode(
                "mask-polygon",
                tr("Polygon", "Polígono"),
                Symbol::Polygon,
                Mode::Polygon,
            ))
            .push(separator())
            .push(mode(
                "mask-path",
                tr("Path", "Trazo"),
                Symbol::Path,
                Mode::Path,
            ))
            .push(mode(
                "mask-auto",
                tr("Autoroute", "Autoruta"),
                Symbol::Route,
                Mode::Metal,
            ))
            .push(mode(
                "mask-pin",
                tr("Pin", "Terminal"),
                Symbol::Pin,
                Mode::Pin,
            ))
            .push(separator())
            .push(
                container(action("MOS…", Msg::Show(crate::dialogs::Kind::Mos)))
                    .id(container::Id::new("mask-mos")),
            )
            .push(action(
                tr("Dimensions…", "Dimensiones…"),
                Msg::Show(crate::dialogs::Kind::Dimensions),
            ))
            .push(action(
                tr("Instance…", "Instancia…"),
                Msg::Show(crate::dialogs::Kind::Instance),
            ))
            .push(separator())
            .push(crate::ui::choice(
                tr("Measure", "Medir"),
                event(E::Mode(Mode::Measure)),
                self.mode == Mode::Measure,
            ))
            .push(crate::ui::choice(
                tr("Align", "Alinear"),
                event(E::Mode(Mode::Align)),
                self.mode == Mode::Align,
            ))
            .push(tool(
                "mask-fit",
                tr("Fit", "Ajustar"),
                Symbol::Fit,
                false,
                E::Fit,
            ))
            .push(separator())
            .push(action(
                tr("Simulate PEX…", "Simular PEX…"),
                event(E::Pex(PexAction::Load(false))),
            ))
            .push(crate::ui::choice(
                if self.eda.running() {
                    tr("EDA · Running", "EDA · En curso")
                } else {
                    tr("EDA flow…", "Flujo EDA…")
                },
                event(E::Eda(eda::Action::Open)),
                self.eda.running(),
            ))
            .align_y(Center)
            .spacing(2)
            .height(crate::ui::TOOLBAR_HEIGHT)
            .padding([3, 4]);
        Self::physical_toolbar_scroll(bar)
    }

    pub(super) fn pcb_toolbar(&self, en: bool) -> Element<'_, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let l = container(
            pick_list(
                fabrication::layers(self.board()).unwrap_or_default(),
                Some(self.track_layer.as_str()),
                |l| event(E::TrackLayer(l.into())),
            )
            .text_size(13)
            .padding([4, 6])
            .style(selector)
            .width(84),
        )
        .id(container::Id::new("pcb-layer"));
        let width = container(
            row![
                number_input(
                    "0.25",
                    &self.track_width,
                    Step::TRACK_WIDTH.bounded(f64::MIN_POSITIVE, 10_000.),
                    |v| event(E::TrackWidth(v))
                )
                .style(field_style)
                .size(13)
                .padding([4, 6])
                .width(62),
                text("mm").size(12).style(muted_text)
            ]
            .align_y(Center)
            .spacing(4),
        )
        .id(container::Id::new("pcb-track-width"));
        let view = container(
            tooltip(
                tool(
                    "pcb-assembly-3d-button",
                    tr("3D View", "Vista 3D"),
                    Symbol::Box3d,
                    false,
                    E::Preview3d,
                ),
                text(tr(
                    "Preview the PCB assembly",
                    "Previsualizar el ensamble de PCB",
                ))
                .size(12),
                tooltip::Position::Bottom,
            )
            .style(|theme: &Theme| {
                container::Style::default()
                    .background(theme_surface(theme, "panel"))
                    .color(theme_surface(theme, "text"))
                    .border(iced::Border {
                        width: 1.,
                        radius: 4.0.into(),
                        color: theme_surface(theme, "panel_brd"),
                    })
            }),
        )
        .id(container::Id::new("pcb-assembly-3d"));
        let bar = row![
            tool(
                "pcb-select",
                tr("Select", "Seleccionar"),
                Symbol::Select,
                self.mode == Mode::Inspect,
                E::Mode(Mode::Inspect)
            ),
            tool(
                "pcb-route",
                tr("Route Track", "Trazar pista"),
                Symbol::Route,
                self.mode == Mode::Track,
                E::Mode(Mode::Track)
            ),
            tool(
                "pcb-through-via",
                tr("Through via", "Vía pasante"),
                Symbol::Via,
                matches!(self.mode, Mode::Via(_)),
                E::BeginThroughVia
            ),
            separator(),
            text(tr("Layer", "Capa")).size(12).style(muted_text),
            l,
            text(tr("Width", "Ancho")).size(12).style(muted_text),
            width,
            separator(),
            tool(
                "pcb-fit",
                tr("Fit board", "Ajustar placa"),
                Symbol::Fit,
                false,
                E::Fit
            ),
            view,
        ]
        .align_y(Center)
        .spacing(7)
        .height(crate::ui::TOOLBAR_HEIGHT)
        .padding([3, 4]);
        if cfg!(target_os = "macos") {
            Self::physical_toolbar_scroll(bar)
        } else {
            // These systems do not use the AppKit menu, so keep each existing
            // PCB operation available as a button without cluttering routing.
            let extra = Self::physical_file_controls(en)
                .push(action(
                    tr("Export BOM…", "Exportar lista de materiales…"),
                    event(E::Export(ExportFormat::Bom, en)),
                ))
                .push(action(
                    tr("Export STEP…", "Exportar STEP…"),
                    event(E::Export(ExportFormat::Step, en)),
                ))
                .push(action(
                    tr("Differential pair…", "Par diferencial…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Pair))),
                ))
                .push(action(
                    tr("Autoroute…", "Enrutado automático…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Auto))),
                ))
                .push(action("CNC…", event(E::Export(ExportFormat::Cnc, en))))
                .push(action("ODB++…", event(E::Export(ExportFormat::Odb, en))))
                .push(action(
                    tr("Tune trace length…", "Ajustar longitud de pista…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Tune))),
                ))
                .push(action(
                    tr("Add output connector…", "Añadir conector de salida…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Connector))),
                ))
                .push(action(
                    tr("Copper zones…", "Zonas de cobre…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Zone))),
                ))
                .push(action(
                    tr("Print copper…", "Imprimir cobre…"),
                    event(E::BoardTool(BoardAction::Open(BoardTool::Print))),
                ))
                .push(action(
                    "IPC-D-356A…",
                    event(E::Export(ExportFormat::Ipc, en)),
                ))
                .push(action("DXF…", event(E::Export(ExportFormat::Dxf, en))))
                .push(action(
                    "Gerber + Excellon…",
                    event(E::Export(ExportFormat::Gerber, en)),
                ))
                .push(action(
                    tr("Measure", "Medir"),
                    event(E::Mode(Mode::Measure)),
                ))
                .push(action(
                    tr("3D model…", "Modelo 3D…"),
                    event(E::Model(models3d::Action::Selected)),
                ))
                .push(action(
                    tr("Image to silk…", "Imagen a serigrafía…"),
                    event(E::Import),
                ));
            Self::physical_toolbar_scroll(
                row![bar, separator(), extra]
                    .align_y(Center)
                    .height(crate::ui::TOOLBAR_HEIGHT),
            )
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "chrome_tests.rs"]
mod chrome_tests;

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use iced::{Font, Size, keyboard, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use keyboard::key::{NativeCode, Physical};

    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0)) {
                assert!(self.1.replace(bounds).is_none());
            }
            children(self);
        }
    }
    fn test_board() -> Workspace {
        Workspace::open(Path::new(
            "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
        ))
        .unwrap()
    }
    fn toolbar_message(
        w: &Workspace,
        id: &'static str,
        test: impl FnOnce(Rectangle) -> (Point, Vec<iced::Event>),
    ) -> Msg {
        let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ));
        let mut ui = UserInterface::build(
            w.view(true),
            Size::new(1040., 680.),
            Cache::new(),
            &mut renderer,
        );
        let mut find = Find(id, None);
        ui.operate(&renderer, &mut find);
        let bounds = find
            .1
            .unwrap_or_else(|| panic!("missing toolbar control {id}"));
        let (pointer, events) = test(bounds);
        let mut messages = vec![];
        let _ = ui.update(
            &events,
            mouse::Cursor::Available(pointer),
            &mut renderer,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        let [m] = messages
            .try_into()
            .unwrap_or_else(|messages| panic!("{id}: {messages:?}"));
        m
    }
    fn click(bounds: Rectangle) -> (Point, Vec<iced::Event>) {
        (
            bounds.center(),
            vec![
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ],
        )
    }
    fn apply(w: &mut Workspace, m: Msg) {
        let Msg::Physical(e) = m else { panic!("{m:?}") };
        w.handle(e).unwrap();
    }
    #[test]
    fn pcb31_iced_steps_board_route_selected_tracks_vias_and_silk_without_pan() {
        let b = json!({"format":"nodalab-pcb","board":{
            "outline":[0.,0.,60.,40.],"footprints":[],
            "tracks":[{"layer":"F.Cu","width_mm":0.254,"points":[[8.,12.],[19.,12.]],"net":"N"}],
            "vias":[{"x_mm":28.,"y_mm":20.,"net":"N","layers":["F.Cu","B.Cu"],"technology":"mechanical","drill_mm":0.3,"diameter_mm":0.7}],
            "texts":[{"layer":"F.SilkS","text":"QA","x_mm":22.,"y_mm":30.,"size_mm":2.35,"angle":0.}]
        }});
        let mut w = Workspace::from_bytes(
            "pcb-arrows.kpcb".into(),
            serde_json::to_vec(&b).unwrap(),
            false,
        )
        .unwrap();
        let center = w.viewport.center;
        let arrow = |r: Rectangle| {
            let (at, mut es) = click(r);
            let key = keyboard::Key::Named(keyboard::key::Named::ArrowUp);
            es.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: None,
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
            (at, es)
        };
        let step = |w: &mut Workspace, id| {
            let m = toolbar_message(w, id, arrow);
            apply(w, m);
        };
        w.handle(E::Inspect(Inspector::Board)).unwrap();
        step(&mut w, "pcb-outline-width");
        assert_eq!(w.board_outline().unwrap(), [0., 0., 60.1, 40.]);
        w.track_width = "0.254".into();
        step(&mut w, "pcb-track-width");
        assert_eq!(w.track_width, "0.304");
        w.handle(E::Click((11., 12.))).unwrap();
        step(&mut w, "pcb-existing-track-width");
        let track = w.tracks_now().next().unwrap();
        assert_eq!(track["width_mm"], 0.304);
        assert_eq!(track["points"], b["board"]["tracks"][0]["points"]);
        w.handle(E::Click((28., 20.))).unwrap();
        step(&mut w, "pcb-via-diameter");
        step(&mut w, "pcb-via-drill");
        let v = w.vias_now().next().unwrap();
        assert_eq!(v["diameter_mm"], 0.71);
        assert_eq!(v["drill_mm"], 0.31);
        w.handle(E::Text(SilkAction::Select(0))).unwrap();
        step(&mut w, "pcb-silk-field-3");
        step(&mut w, "pcb-silk-field-4");
        let effective = w.effective_board().unwrap();
        assert_eq!(effective["texts"][0]["size_mm"], 2.45);
        assert_eq!(effective["texts"][0]["angle"], 1.);
        assert_eq!(w.viewport.center, center);
    }
    #[test]
    fn mask_toolbar_opens_a_single_mos_dialog() {
        let w = Workspace::new_mask().unwrap();
        assert!(matches!(
            toolbar_message(&w, "mask-mos", click),
            Msg::Show(crate::dialogs::Kind::Mos)
        ));
    }

    #[test]
    fn pcb_toolbar_real_layer_width_route_and_preview() {
        let mut w = test_board();
        assert!(!w.mask);
        let layer = toolbar_message(&w, "pcb-layer", |bounds| {
            (
                bounds.center(),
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
        apply(&mut w, layer);
        assert_eq!(w.track_layer, "B.Cu");
        let width = toolbar_message(&w, "pcb-track-width", |bounds| {
            let (mut pointer, mut events) = click(bounds);
            pointer.x = bounds.x + 52.;
            let key = keyboard::Key::Character("4".into());
            events.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: Some("4".into()),
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
            (pointer, events)
        });
        apply(&mut w, width);
        assert_eq!(w.track_width, "0.254");
        let route = toolbar_message(&w, "pcb-route", click);
        apply(&mut w, route);
        w.handle(E::Click((20.08, 10.))).unwrap();
        w.handle(E::Click((38.73, 10.))).unwrap();
        let effective = w.effective_board().unwrap();
        let last = list(&effective, "tracks").last().unwrap();
        assert_eq!(last["width_mm"], 0.254);
        assert_eq!(last["layer"], "B.Cu");
        let select = toolbar_message(&w, "pcb-select", click);
        apply(&mut w, select);
        let fit = toolbar_message(&w, "pcb-fit", click);
        apply(&mut w, fit);
        let preview = toolbar_message(&w, "pcb-assembly-3d", click);
        apply(&mut w, preview);
        assert!(w.viewing_3d());
    }
    #[test]
    fn pcb_silk_create_in_live_widgets_edit_drag_save_and_undo() {
        use super::super::SilkAction;
        let mut w = test_board();
        w.handle(E::Inspect(Inspector::Board)).unwrap();
        let mut a = App::new();
        a.replace_physical(test_board());
        assert!(
            a.menu_items("tools")
                .iter()
                .any(|(_, m)| matches!(m, Msg::Physical(E::Text(SilkAction::Add))))
        );
        let before = w.bytes().unwrap();
        let count = list(w.board(), "texts").len();
        let add = toolbar_message(&w, "pcb-silk-add", click);
        apply(&mut w, add);
        assert!(w.placing_silk_text());
        let target = (13., 20.);
        let click_board = toolbar_message(&w, "drawing", |rect| {
            let q = w.viewport.map(rect).pt(target);
            (
                Point::new(rect.x + q.x, rect.y + q.y),
                vec![
                    iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ],
            )
        });
        apply(&mut w, click_board);
        assert_eq!(
            w.bytes().unwrap(),
            before,
            "click marks a draft, not an empty object"
        );
        let msg = toolbar_message(&w, "pcb-silk-field-0", |r| {
            let (pos, mut es) = click(r);
            let key = keyboard::Key::Character("A".into());
            es.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: Some("A".into()),
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
            (pos, es)
        });
        apply(&mut w, msg);
        let added = w.effective_board().unwrap()["texts"][count].clone();
        assert_eq!(added["text"], "A");
        assert_eq!(added["font_family"], "NormStroke");
        assert_eq!(pcb::mm(&added), target);
        let count_after_create = w.edits.len();
        let backspace = toolbar_message(&w, "pcb-silk-field-0", |r| {
            let (mut pos, mut events) = click(r);
            pos.x = r.x + r.width - 7.;
            let key = keyboard::Key::Named(keyboard::key::Named::Backspace);
            events.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: None,
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
            (pos, events)
        });
        assert!(
            matches!(&backspace,Msg::Physical(E::Text(SilkAction::Field(0,s))) if s.is_empty())
        );
        apply(&mut w, backspace);
        assert_eq!(w.effective_board().unwrap()["texts"][count]["text"], "A");
        w.event(E::Text(SilkAction::Field(0, "AB".into())));
        assert_eq!(
            w.edits.len(),
            count_after_create,
            "typing coalesced without Apply"
        );
        w.event(E::Text(SilkAction::Field(0, String::new())));
        w.event(E::Text(SilkAction::Field(3, "-1".into())));
        assert_eq!(w.effective_board().unwrap()["texts"][count]["text"], "AB");
        assert_eq!(w.effective_board().unwrap()["texts"][count]["size_mm"], 2.);
        w.event(E::Text(SilkAction::EditFinished));
        w.handle(E::Text(SilkAction::Select(count))).unwrap();
        for (k, v) in [
            (0, "Ág1"),
            (1, "13.25"),
            (2, "20.75"),
            (3, "2.4"),
            (4, "90"),
        ] {
            w.handle(E::Text(SilkAction::Field(k, v.into()))).unwrap();
        }
        w.handle(E::Text(SilkAction::Layer("B.SilkS".into())))
            .unwrap();
        let edited = w.effective_board().unwrap()["texts"][count].clone();
        assert_eq!(edited["angle"], 90.);
        assert_eq!(edited["layer"], "B.SilkS");
        assert_eq!(edited["text"], "Ág1");
        assert_eq!(pcb::mm(&edited), (13.25, 20.75));
        w.handle(E::Text(SilkAction::Drag(count, (1., -1.))))
            .unwrap();
        let moved = w.effective_board().unwrap()["texts"][count].clone();
        assert_eq!(pcb::mm(&moved), w.snap((14.25, 19.75)));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("silk.kpcb");
        atomic_write(&file, &w.bytes().unwrap()).unwrap();
        let reopened = Workspace::open(&file).unwrap();
        assert_eq!(reopened.board()["texts"][count], moved);
        let editable_edits = w.edits.len();
        a.replace_physical(w);
        assert!(
            a.menu_items("edit")
                .iter()
                .any(|(_, m)| matches!(m, Msg::Delete))
        );
        let _ = a.update(Msg::Delete);
        let mut w = a.physical.take().unwrap();
        assert_eq!(w.silk_texts.len(), count);
        for _ in 0..=editable_edits {
            w.handle(E::Undo).unwrap();
        }
        assert_eq!(w.bytes().unwrap(), before);
        for _ in 0..editable_edits {
            w.handle(E::Redo).unwrap();
        }
        assert_eq!(w.effective_board().unwrap()["texts"][count], moved);
    }
    #[test]
    fn pcb_silk_font_picker_filters_and_saves_family_from_keyboard() {
        let mut w = test_board();
        w.handle(E::Text(SilkAction::Add)).unwrap();
        w.handle(E::Click((13., 20.))).unwrap();
        w.handle(E::Text(SilkAction::Field(0, "VCC: -12 V".into())))
            .unwrap();
        let installed = canvas::Text::installed_families();
        // Comic Sans MS is optional. Pick it if already available, otherwise
        // exercise the same system lookup path with a standard macOS family.
        let name = installed
            .iter()
            .find(|n| n.as_str() == "Comic Sans MS")
            .or_else(|| installed.iter().find(|n| n.as_str() == "Menlo"))
            .unwrap();
        let key_event = |key: keyboard::Key, text: Option<&str>| {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: text.map(Into::into),
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            })
        };
        let selected = toolbar_message(&w, "pcb-silk-font-family", |r| {
            let (pos, mut events) = click(r);
            for ch in name.chars() {
                let k = ch.to_string();
                events.push(key_event(
                    keyboard::Key::Character(k.as_str().into()),
                    Some(&k),
                ));
            }
            events.push(key_event(
                keyboard::Key::Named(keyboard::key::Named::Enter),
                None,
            ));
            (pos, events)
        });
        assert!(
            matches!(&selected,Msg::Physical(E::Text(SilkAction::FontFamily(Some(f)))) if f==name),
            "expected {name}, got {selected:?}"
        );
        apply(&mut w, selected);
        let b = w.effective_board().unwrap();
        let raw = list(&b, "texts").last().unwrap();
        assert_eq!(raw["font_family"], name.as_str());
        assert!(raw.get("font_file").is_none() && raw.get("font_data").is_none());
        eprintln!("Selected an existing system family via the actual widget: {name}");
        let r = Workspace::from_bytes("reopen.kpcb".into(), w.bytes().unwrap(), false).unwrap();
        assert_eq!(list(r.board(), "texts").last().unwrap(), raw);
        assert!(r.silk_font_notice(true).is_none());
    }
    #[test]
    fn pcb_silk_font_missing_warning_is_in_workspace_layout() {
        let source = test_board().bytes().unwrap();
        let mut data: Value = serde_json::from_slice(&source).unwrap();
        data["board"]["texts"] = json!([{"text":"VCC","font_family":"No Such PCB Font 527", "size_mm":2.,"x_mm":20.,"y_mm":10.}]);
        let w = Workspace::from_bytes(
            "missing.kpcb".into(),
            serde_json::to_vec(&data).unwrap(),
            false,
        )
        .unwrap();
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::MONOSPACE,
            iced_core::Pixels(14.),
        ));
        let mut ui =
            UserInterface::build(w.view(true), Size::new(1040., 680.), Cache::new(), &mut r);
        let mut find = Find("pcb-silk-font-warning", None);
        ui.operate(&r, &mut find);
        assert!(find.1.is_some());
        assert!(
            w.silk_font_notice(true)
                .unwrap()
                .contains("No Such PCB Font 527")
        );
        assert_eq!(w.bytes().unwrap(), serde_json::to_vec(&data).unwrap());
    }
    #[test]
    fn pcb_toolbar_dispatches_through_via() {
        let mut w = test_board();
        let msg = toolbar_message(&w, "pcb-through-via", click);
        apply(&mut w, msg);
        assert!(matches!(&w.mode, Mode::Via(n) if !n.is_empty()));
    }
    #[test]
    fn pcb_toolbar_edits_through_via_dimensions() {
        let d = json!({"format":"nodalab-pcb","version":"1.0","board":{"width_mm":40,"height_mm":30,"outline":[0,0,40,30],"footprints":[],"tracks":[
            {"net":"A","layer":"F.Cu","width_mm":0.25,"points":[[3,3],[15,3]]}],"vias":[]}});
        let mut w =
            Workspace::from_bytes("via.kpcb".into(), serde_json::to_vec(&d).unwrap(), false)
                .unwrap();
        let append = |bounds: Rectangle, digit: &str| {
            let (mut point, mut events) = click(bounds);
            point.x = bounds.x + bounds.width - 5.;
            let key = keyboard::Key::Character(digit.into());
            events.push(iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: Some(digit.into()),
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }));
            (point, events)
        };
        let msg = toolbar_message(&w, "pcb-through-via", click);
        apply(&mut w, msg);
        for (id, digit) in [("pcb-via-diameter", "5"), ("pcb-via-drill", "5")] {
            let msg = toolbar_message(&w, id, |b| append(b, digit));
            apply(&mut w, msg);
        }
        w.handle(E::Click((5., 3.))).unwrap();
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 0.75);
        assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.35);
        let msg = toolbar_message(&w, "pcb-via-diameter", |b| append(b, "5"));
        apply(&mut w, msg);
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 0.755);
        assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.35);
        let msg = toolbar_message(&w, "pcb-via-drill", |b| append(b, "5"));
        apply(&mut w, msg);
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 0.755);
        assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.355);
        w.handle(E::Undo).unwrap();
        assert_eq!(w.vias_now().next().unwrap()["drill_mm"], 0.35);
        assert_eq!(w.vias_now().next().unwrap()["diameter_mm"], 0.755);
    }
    #[test]
    fn pcb34_widget_and_menu_dispatch() {
        let mut w = test_board();
        w.handle(E::BoardTool(BoardAction::Open(BoardTool::Connector)))
            .unwrap();
        let before = list(w.board(), "footprints").len();
        let msg = toolbar_message(&w, "pcb-tool-apply", click);
        apply(&mut w, msg);
        assert_eq!(list(w.board(), "footprints").len(), before + 1);
        let mut a = App::new();
        a.replace_physical(w);
        for (group, tool) in [
            ("file", BoardTool::Print),
            ("tools", BoardTool::Zone),
            ("tools", BoardTool::Limits),
            ("tools", BoardTool::Span),
            ("tools", BoardTool::Bga),
            ("tools", BoardTool::Escape),
            ("tools", BoardTool::Shove),
            ("tools", BoardTool::Connector),
        ] {
            let i=a.menu_items(group).iter().position(|(_,m)|matches!(m,Msg::Physical(E::BoardTool(BoardAction::Open(t))) if *t==tool)).unwrap();
            let _ = a.update(Msg::Command(group, i));
            assert!(a.physical.as_ref().unwrap().board_tool.is_some());
            let _ = a.update(Msg::Physical(E::Esc));
        }
    }
    #[test]
    fn pcb33_real_tool_buttons_apply_to_board_and_dismiss() {
        let mut w = test_board();
        let press = |w: &mut Workspace, id| {
            let msg = toolbar_message(w, id, click);
            apply(w, msg);
        };
        w.handle(E::Stack(StackAction::Edit)).unwrap();
        w.handle(E::Stack(StackAction::Change(1, 2, "4.3".into())))
            .unwrap();
        press(&mut w, "pcb-stack-apply");
        assert!(w.stack.is_none());
        assert_eq!(w.board()["stackup"][1]["relative_permittivity"], 4.3);
        w.handle(E::Stack(StackAction::Estimate)).unwrap();
        press(&mut w, "pcb-impedance-calc");
        w.handle(E::Esc).unwrap();
        w.handle(E::Rules(RuleAction::Open)).unwrap();
        w.handle(E::Rules(RuleAction::Enable(true))).unwrap();
        w.handle(E::Rules(RuleAction::Field(0, "0.32".into())))
            .unwrap();
        press(&mut w, "pcb-rules-apply");
        assert!(w.rules.is_none());
        assert!(
            w.board()["rules"]["nets"]
                .as_object()
                .unwrap()
                .values()
                .any(|rule| rule["clearance_mm"] == 0.32)
        );
        crate::tests::fixture("rules33.kpcb", &w.bytes().unwrap());
        w.open_artwork(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/nodalab-pcb.png"))
            .unwrap();
        press(&mut w, "silk-center");
        assert!(w.artwork.is_none());
        assert_eq!(
            w.effective_board().unwrap()["silk_images"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn pcb_native_menu_dispatches_edit_and_3d_tools() {
        let mut a = App::new();
        a.replace_physical(test_board());
        let hit = pcb::mm(&a.physical.as_ref().unwrap().board()["footprints"][0]);
        let _ = a.update(Msg::Physical(E::Click(hit)));
        let edit = a
            .menu_items("edit")
            .iter()
            .position(|(_, m)| matches!(m, Msg::Physical(E::Model(models3d::Action::Selected))))
            .unwrap();
        assert!(
            !a.menu_items("tools")
                .iter()
                .any(|(_, m)| matches!(m, Msg::Physical(E::Model(_))))
        );
        let _ = a.update(Msg::Command("edit", edit));
        let model = a.pcb_model_window().unwrap();
        assert!(!a.physical.as_ref().unwrap().viewing_3d());
        let _ = a.update(Msg::WindowShortcut(model, Box::new(Msg::Dismiss)));
        let view = a
            .menu_items("tools")
            .iter()
            .position(|(_, m)| matches!(m, Msg::Physical(E::Preview3d)))
            .unwrap();
        let _ = a.update(Msg::Command("tools", view));
        let viewer = a.pcb3d_window().unwrap();
        assert!(!a.physical.as_ref().unwrap().viewing_3d());
        let _ = a.update(Msg::WindowClose(viewer));
        let drc = a
            .menu_items("tools")
            .iter()
            .position(|(_, m)| matches!(m, Msg::Physical(E::Check)))
            .unwrap();
        let _ = a.update(Msg::Command("tools", drc));
        assert_eq!(a.physical.as_ref().unwrap().inspector, Inspector::Checks);
    }
}

#[cfg(test)]
mod pcb34 {
    use super::*;
    use crate::tests::fixture;
    pub(super) fn board() -> Workspace {
        let mut b = Workspace::new_pcb().unwrap().effective_board().unwrap();
        b["outline"] = json!([-5, -10, 80, 50]);
        b["tracks"] = json!([{"net":"SIG","layer":"F.Cu","width_mm":0.4,"points":[[0,0],[50,0]]}]);
        b["vias"] = json!([{"net":"SIG","x_mm":50,"y_mm":0,"diameter_mm":0.8,"drill_mm":0.3,"technology":"mechanical","layers":["F.Cu","B.Cu"]}]);
        Workspace::from_bytes(
            "work.kpcb".into(),
            json!({"version":"1.0","format":"nodalab-pcb","board":b})
                .to_string()
                .into_bytes(),
            false,
        )
        .unwrap()
    }
    fn send(w: &mut Workspace, a: BoardAction) {
        w.handle(Event::BoardTool(a)).unwrap()
    }
    #[test]
    fn pcb34_connector_tune_pour_and_fabricate() {
        let mut w = board();
        w.select_track(Some(0));
        send(&mut w, BoardAction::Open(BoardTool::Tune));
        send(&mut w, BoardAction::Apply);
        assert!((w.track_length().unwrap() - 51.).abs() < 1e-6);
        w.handle(Event::Undo).unwrap();
        assert_eq!(
            w.effective_board().unwrap()["tracks"][0]["points"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        w.handle(Event::Redo).unwrap();
        send(&mut w, BoardAction::Open(BoardTool::Connector));
        send(&mut w, BoardAction::Field(2, "GND".into()));
        send(&mut w, BoardAction::Field(3, "SIG".into()));
        send(&mut w, BoardAction::Apply);
        assert_eq!(w.board()["footprints"][0]["reference"], "J1");
        w.handle(Event::Undo).unwrap();
        assert!(list(w.board(), "footprints").is_empty());
        w.handle(Event::Redo).unwrap();
        send(&mut w, BoardAction::Open(BoardTool::Zone));
        send(&mut w, BoardAction::Field(1, "GND".into()));
        send(&mut w, BoardAction::Apply);
        assert!(w.board_tool.is_none());
        let b = w.effective_board().unwrap();
        let copper = fabrication::fills(&b).unwrap();
        assert!(!copper.is_empty());
        assert!(copper.iter().all(|s| !s.contains((50., 0.), 0.)));
        assert!(copper.iter().any(|s| s.contains((20., 25.), 0.)));
        fixture("fab34.kpcb", &w.bytes().unwrap());
        for (name, kind) in [
            ("fab34.zip", ExportFormat::Gerber),
            ("fab34.tgz", ExportFormat::Odb),
            ("fab34-cnc.zip", ExportFormat::Cnc),
            ("fab34.dxf", ExportFormat::Dxf),
            ("fab34.ipc", ExportFormat::Ipc),
        ] {
            fixture(name, &fabrication::export(&b, kind).unwrap());
        }
        let pdf = fabrication::transfer(&b, "B.Cu", true, true).unwrap();
        assert!(String::from_utf8_lossy(&pdf).contains("-1 0 0 1 80.000000 0 cm"));
        fixture("fab34.pdf", &pdf);
        w.handle(Event::Undo).unwrap();
        assert!(list(w.board(), "zones").is_empty());
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.effective_board().unwrap(), b);
        send(&mut w, BoardAction::Open(BoardTool::Zone));
        send(&mut w, BoardAction::Choose("1 · F.Cu · GND".into()));
        send(&mut w, BoardAction::Delete);
        assert!(list(w.board(), "zones").is_empty());
    }
    #[test]
    fn pcb34_route_internal_layer_between_vias_and_plot() {
        let mut w = board();
        for action in [StackAction::Edit, StackAction::Count(4), StackAction::Apply] {
            w.handle(Event::Stack(action)).unwrap()
        }
        w.handle(Event::BeginThroughVia).unwrap();
        w.handle(Event::Click((10., 20.))).unwrap();
        w.handle(Event::TrackLayer("In1.Cu".into())).unwrap();
        w.handle(Event::Mode(Mode::Track)).unwrap();
        assert_eq!(w.layer, "In1.Cu");
        w.handle(Event::Click((50., 0.))).unwrap();
        w.handle(Event::Click((10., 20.))).unwrap();
        let b = w.effective_board().unwrap();
        assert_eq!(b["tracks"][1]["layer"], "In1.Cu");
        assert_eq!(
            b["vias"][1]["layers"],
            json!(["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"])
        );
        fixture("inner34.kpcb", &w.bytes().unwrap());
        fixture(
            "inner34.zip",
            &fabrication::export(&b, ExportFormat::Gerber).unwrap(),
        );
    }
    #[test]
    fn pcb34_pair_auto_and_zone_connectivity() {
        let mut w = board();
        for x in ["10", "60"] {
            send(&mut w, BoardAction::Open(BoardTool::Connector));
            send(&mut w, BoardAction::Choose("Pin header 1x2 P2.54".into()));
            send(&mut w, BoardAction::Field(0, x.into()));
            send(&mut w, BoardAction::Field(2, "D+".into()));
            send(&mut w, BoardAction::Field(3, "D-".into()));
            send(&mut w, BoardAction::Apply);
        }
        assert_eq!(w.airwires.as_ref().unwrap().len(), 2);
        let saved = w.bytes().unwrap();
        // Rotate the footprints to put the pair perpendicular to its direction.
        let mut data: Value = serde_json::from_slice(&saved).unwrap();
        for fp in data["board"]["footprints"].as_array_mut().unwrap() {
            fp["angle"] = json!(90.);
        }
        let mut w = Workspace::from_bytes("pair.kpcb".into(), data.to_string().into_bytes(), false)
            .unwrap();
        w.pair("F.Cu", ["D+", "D-"], 0.25, 2.29).unwrap();
        assert!(!w.board_check().1, "{}", w.board_check().0);
        assert!(w.airwires.as_ref().unwrap().is_empty());
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.airwires.as_ref().unwrap().len(), 2);
        w.autoroute().unwrap();
        assert!(w.airwires.as_ref().unwrap().is_empty());
        w.handle(Event::Undo).unwrap();
        send(&mut w, BoardAction::Open(BoardTool::Zone));
        send(&mut w, BoardAction::Field(1, "D+".into()));
        send(&mut w, BoardAction::Toggle(0, false));
        send(&mut w, BoardAction::Apply);
        assert_eq!(w.airwires.as_ref().unwrap().len(), 1);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.airwires.as_ref().unwrap().len(), 2);
    }
    #[test]
    fn pcb34_drc_and_clearance_cover_npth_and_wrong_layers() {
        let mut data = board().effective_board().unwrap();
        data["footprints"] = json!([{"reference":"H1","x_mm":20,"y_mm":0,"pads":[{"number":1,"pad_type":"npth","drill_mm":2.0}]}]);
        let mut w =
            Workspace::from_bytes("holes.kpcb".into(), data.to_string().into_bytes(), false)
                .unwrap();
        w.handle(Event::Check).unwrap();
        assert!(w.error && w.status.contains("H1.1"), "{}", w.status);
        let t = w.pick_track(0).unwrap();
        assert!(w.validate_track(t, t).is_err());
        data["footprints"][0]["pads"][0] =
            json!({"number":1,"pad_type":"smd","drill_mm":0.0,"layers":["B.Cu"],"net":"OTHER"});
        let w = Workspace::from_bytes("layers.kpcb".into(), data.to_string().into_bytes(), false)
            .unwrap();
        let t = w.pick_track(0).unwrap();
        assert!(w.validate_track(t, t).is_ok());
        assert!(!w.board_check().1);
    }
    #[test]
    fn pcb34_native_cli_never_overwrites_input_or_existing_output() {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("board.kpcb");
        let source = board().bytes().unwrap();
        std::fs::write(&input, &source).unwrap();
        let output = tmp.path().join("job.zip");
        let args = ["gerber".into(), input.clone(), output.clone()];
        command_line(&args).unwrap();
        assert!(std::fs::read(&output).unwrap().starts_with(b"PK"));
        assert!(command_line(&args).is_err());
        assert!(command_line(&["gerber".into(), input.clone(), input.clone()]).is_err());
        assert_eq!(std::fs::read(&input).unwrap(), source);
    }
    #[test]
    fn pcb34_reject_bad_copper_and_transactional_drafts() {
        let mut w = board();
        let mut b = w.effective_board().unwrap();
        b["tracks"][0]["points"][0] = json!([-5, 0]);
        assert!(fabrication::export(&b, ExportFormat::Gerber).is_err());
        b["tracks"] = json!([]);
        b["vias"][0]["layers"] = json!(["F.Cu", "In1.Cu"]);
        assert!(fabrication::export(&b, ExportFormat::Gerber).is_err());
        let original = w.bytes().unwrap();
        w.select_track(Some(0));
        assert!(w.tune_selected(48., 2.).is_err());
        send(&mut w, BoardAction::Open(BoardTool::Zone));
        send(&mut w, BoardAction::Field(2, "0,0;1,1".into()));
        send(&mut w, BoardAction::Apply);
        assert!(w.board_tool.is_some());
        w.handle(Event::Esc).unwrap();
        assert_eq!(w.bytes().unwrap(), original);
    }
}
