//! Workspace launcher, with the same three diagrams as the original start page.
use super::*;
use crate::ui::{action, fp_names};
use iced::{
    Alignment::Center,
    Border, Font, Point, Rectangle, Renderer, Size, mouse,
    widget::{
        Column, Row, button,
        canvas::{self, Frame, Path as DrawPath, Stroke},
        column, container, horizontal_space, image, pick_list, row, scrollable, text,
    },
};
const LINKED_PCB_ID: &str = "home-linked-pcb";
const LINKED_RTL_ID: &str = "home-linked-rtl";

fn assignable_footprints(component: &Value) -> &'static [String] {
    let k = kind(component);
    if matches!(k, "V" | "VAC" | "I" | "GND" | "OSC" | "FGEN" | "MULTIMETER") {
        &[]
    } else {
        fp_names(k)
    }
}

pub(super) fn has_assignable_footprints(sheet: &Value) -> bool {
    parts(sheet)
        .iter()
        .any(|c| !assignable_footprints(c).is_empty())
}

fn storage() -> Option<PathBuf> {
    preferences::folder().map(|d| d.join("recent-desktop.json"))
}
pub fn recent() -> Vec<PathBuf> {
    storage()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
        .unwrap_or_else(qt_recent)
        .into_iter()
        .filter(|p| p.is_file())
        .take(10)
        .collect()
}
fn qt_recent() -> Vec<PathBuf> {
    if std::env::var_os("NODALAB_PROFILE_DIR").is_some() {
        return vec![];
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::home_dir() {
        let path = home.join("Library/Preferences/com.nodalab.NODALAB.plist");
        if let Ok(result) = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "recentDesigns", "json", "-o", "-"])
            .arg(path)
            .output()
            && result.status.success()
        {
            return serde_json::from_slice(&result.stdout).unwrap_or_default();
        }
    }
    Vec::new()
}
fn logo() -> image::Handle {
    static LOGO: std::sync::OnceLock<image::Handle> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        let mut decoder =
            png::Decoder::new(&include_bytes!("../../nodalab/assets/nodalab.png")[..])
                .read_info()
                .unwrap();
        let mut pixels = vec![0; decoder.output_buffer_size()];
        let info = decoder.next_frame(&mut pixels).unwrap();
        image::Handle::from_rgba(info.width, info.height, pixels)
    })
    .clone()
}
fn bold() -> Font {
    Font {
        weight: iced::font::Weight::Bold,
        ..Font::with_name("Helvetica Neue")
    }
}
struct Diagram<'a>(usize, &'a preferences::Scheme);
impl canvas::Program<Msg> for Diagram<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        for x in (6..bounds.width as usize).step_by(12) {
            for y in (4..92).step_by(12) {
                f.fill_rectangle(
                    Point::new(x as f32, y as f32),
                    Size::new(1.5, 1.5),
                    self.1.color("panel_brd"),
                );
            }
        }
        f.translate(iced::Vector::new(bounds.width / 2. - 84., 4.));
        let point = Point::new;
        let line = |f: &mut Frame, p: &[(f32, f32)], accent: bool| {
            let path = DrawPath::new(|b| {
                b.move_to(point(p[0].0, p[0].1));
                for &(x, y) in &p[1..] {
                    b.line_to(point(x, y));
                }
            });
            f.stroke(
                &path,
                Stroke::default()
                    .with_width(if accent { 2.8 } else { 2. })
                    .with_color(self.1.color(if accent { "comp_sel" } else { "component" })),
            );
        };
        let rect = |f: &mut Frame, x, y, w, h, a| {
            line(
                f,
                &[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)],
                a,
            )
        };
        match self.0 {
            0 => {
                line(
                    &mut f,
                    &[
                        (10., 32.),
                        (58., 32.),
                        (58., 16.),
                        (114., 44.),
                        (58., 72.),
                        (58., 32.),
                    ],
                    false,
                );
                for &(a, b) in &[(10., 58.), (66., 74.)] {
                    line(&mut f, &[(a, 56.), (b, 56.)], false);
                }
                line(&mut f, &[(70., 52.), (70., 60.)], false);
                line(&mut f, &[(66., 33.), (74., 33.)], false);
                line(&mut f, &[(26., 32.), (26., 8.), (60., 8.)], false);
                line(
                    &mut f,
                    &[(98., 8.), (132., 8.), (132., 44.), (114., 44.), (158., 44.)],
                    false,
                );
                line(
                    &mut f,
                    &[
                        (60., 8.),
                        (65., 2.),
                        (72., 14.),
                        (79., 2.),
                        (86., 14.),
                        (93., 2.),
                        (98., 8.),
                    ],
                    true,
                );
                for (x, y) in [(10., 32.), (10., 56.), (26., 32.), (132., 44.), (158., 44.)] {
                    f.fill(&DrawPath::circle(point(x, y), 3.), self.1.color("comp_sel"));
                }
            }
            1 => {
                rect(&mut f, 16., 6., 136., 72., false);
                rect(&mut f, 69., 24., 30., 36., false);
                for (y, dy) in [(30., -10.), (42., 0.), (54., 10.)] {
                    for (x, d) in [(60., -1.), (108., 1.)] {
                        line(&mut f, &[(x - 8. * d, y), (x, y)], false);
                        line(
                            &mut f,
                            &[(x, y), (x + 10. * d, y), (x + 20. * d, y + dy)],
                            true,
                        );
                        f.stroke(
                            &DrawPath::circle(point(x + 24. * d, y + dy), 4.),
                            Stroke::default()
                                .with_width(2.)
                                .with_color(self.1.color("comp_sel")),
                        );
                    }
                }
            }
            _ => {
                rect(&mut f, 47., 6., 74., 74., false);
                for i in 0..5 {
                    let x = 55. + i as f32 * 12.;
                    for y in [10., 72.] {
                        rect(&mut f, x, y, 4., 4., false);
                        rect(&mut f, y + 41., x - 41., 4., 4., false);
                    }
                }
                for (x, y, w, h) in [
                    (61., 20., 21., 28.),
                    (87., 20., 20., 12.),
                    (87., 37., 20., 11.),
                    (61., 53., 46., 13.),
                ] {
                    rect(&mut f, x, y, w, h, true);
                }
            }
        }
        vec![f.into_geometry()]
    }
}
fn home_tile(scheme: &preferences::Scheme, status: button::Status) -> button::Style {
    let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(
            scheme
                .color(if over { "comp_body" } else { "panel" })
                .into(),
        ),
        text_color: scheme.color("text"),
        border: Border {
            width: 1.,
            color: scheme.color(if over { "comp_sel" } else { "panel_brd" }),
            radius: 7.into(),
        },
        ..Default::default()
    }
}
fn tile(_: &Theme, s: button::Status) -> button::Style {
    let over = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if over { BODY } else { PANEL }.into()),
        text_color: WHITE,
        border: Border {
            width: 1.,
            color: if over { BLUE } else { EDGE },
            radius: 9.into(),
        },
        ..Default::default()
    }
}
impl App {
    pub fn remember(&mut self, path: &Path) {
        let Ok(path) = path.canonicalize() else {
            return;
        };
        if self.capture.is_some() {
            return;
        }
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(10);
        if !cfg!(test)
            && let Some(file) = storage()
            && let Ok(data) = serde_json::to_vec(&self.recent)
        {
            let _ = std::fs::create_dir_all(file.parent().unwrap());
            let _ = atomic_write(&file, &data);
        }
    }
    pub(super) fn close_preferences(&mut self) -> Task<Msg> {
        self.preferences = false;
        self.focused = self.main_window;
        self.settings_window
            .take()
            .map_or_else(Task::none, panels::dismiss)
    }
    pub fn preferences_view(&self) -> Element<'_, Msg> {
        use preferences::Event;
        let t = |en, es| self.tr(en, es);
        let languages = ["English", "Español"];
        let language = languages[usize::from(!self.english)];
        let current = self.appearance.scheme();
        let group = |title, children| {
            container(column![text(title).size(14).font(bold()), children].spacing(7))
                .width(Fill)
                .padding(9)
                .style(move |_| {
                    container::Style::default().border(Border {
                        width: 1.,
                        color: current.color("panel_brd"),
                        radius: 6.into(),
                    })
                })
        };
        let local = preferences::folder()
            .map(|p| p.join("libraries").display().to_string())
            .unwrap_or_default();
        let inventory = &self.appearance.packages;
        let libraries = if inventory.labels.is_empty() {
            t(
                "No external libraries installed.",
                "No hay bibliotecas externas instaladas.",
            )
            .into()
        } else {
            inventory.labels.join("\n")
        };
        let pico = inventory.pico(preferences::python().is_ok());
        let body = column![
            group(
                t("Appearance", "Apariencia"),
                column![
                    row![
                        text(t("Theme:", "Tema:")).width(64),
                        pick_list(
                            self.appearance.options(),
                            Some(current.clone()),
                            preferences::Preferences::select
                        )
                        .text_size(13)
                        .width(255)
                        .style(ui::selector)
                    ]
                    .align_y(Center),
                    text(&current.description)
                        .size(12)
                        .color(current.color("text_dim")),
                    text(if current.is_external() {
                        t("Source · external", "Origen · externo")
                    } else {
                        t("Source · built-in", "Origen · integrado")
                    })
                    .size(12)
                    .color(current.color("text_dim")),
                    row![
                        action(
                            t("Open themes folder", "Abrir carpeta de temas"),
                            Msg::Preference(Event::OpenFolder("themes"))
                        ),
                        action(
                            t("Reload list", "Recargar lista"),
                            Msg::Preference(Event::Reload)
                        ),
                        action(
                            t("Export current theme…", "Exportar tema actual…"),
                            Msg::Preference(Event::Export)
                        ),
                    ]
                    .spacing(6),
                    text(t(
                        "Add .json files to the themes folder and reload the list.",
                        "Añade archivos .json a la carpeta de temas y recarga la lista."
                    ))
                    .size(11)
                    .color(current.color("text_dim")),
                ]
                .spacing(7)
            ),
            group(
                t("External libraries", "Bibliotecas externas"),
                column![
                    text(local).size(12),
                    text(libraries).size(12),
                    text(inventory.problems.join("\n")).size(12).color(RED).height(
                        if inventory.problems.is_empty() { iced::Length::Fixed(0.) } else { iced::Length::Shrink }
                    ),
                    text(pico.text(self)).size(12).color(current.color("text_dim")),
                    text(t(
                        "AVR needs a separate nodalab-avr-sim helper. Set its path in Serial monitor.",
                        "AVR necesita nodalab-avr-sim por separado. Selecciónalo en el monitor serie."
                    )).size(12).color(current.color("text_dim")),
                    row![
                        action(
                            t("Open libraries folder", "Abrir carpeta de bibliotecas"),
                            Msg::Preference(Event::OpenFolder("libraries"))
                        ),
                        action(
                            if self.appearance.installing {
                                t("Installing…", "Instalando…")
                            } else {
                                t("Install board package…", "Instalar paquete de placas…")
                            },
                            Msg::Preference(Event::Install)
                        )
                        .on_press_maybe(
                            (!self.appearance.installing)
                                .then_some(Msg::Preference(Event::Install))
                        ),
                        action(
                            t("Reload list", "Recargar lista"),
                            Msg::Preference(Event::Reload)
                        ),
                    ]
                    .spacing(6),
                    action(
                        t("Install component library…", "Instalar biblioteca de componentes…"),
                        Msg::Preference(Event::InstallComponents)
                    )
                    .on_press_maybe((!self.appearance.installing).then_some(Msg::Preference(Event::InstallComponents))),
                    text(t(
                        "Component libraries use local .nodalab-library.json files and never run code. Use trusted local .whl packages only for supported board backends.",
                        "Las bibliotecas de componentes usan archivos .nodalab-library.json locales y no ejecutan código. Usa solo archivos .whl locales de confianza para las placas compatibles."
                    ))
                    .size(11)
                    .color(current.color("text_dim")),
                ]
                .spacing(7)
            ),
            group(
                t("Language", "Idioma"),
                column![
                    row![
                        text(t("Interface language", "Idioma de la interfaz")).width(155),
                        pick_list(languages, Some(language), move |new| if new == language {
                            Msg::Refresh
                        } else {
                            Msg::Language
                        })
                        .text_size(13)
                        .width(125)
                        .style(ui::selector)
                    ]
                    .align_y(Center)
                ]
            ),
            text(self.appearance.status.as_deref().unwrap_or_default())
                .size(12)
                .color(if self.appearance.status_ok { MINT } else { RED }),
        ]
        .spacing(10);
        container(
            column![
                scrollable(body).height(Fill),
                row![
                    horizontal_space(),
                    action(t("Close", "Cerrar"), Msg::Dismiss)
                ]
            ]
            .spacing(6),
        )
        .padding(12)
        .width(Fill)
        .height(Fill)
        .style(move |_| {
            container::Style::default()
                .background(current.color("bg"))
                .color(current.color("text"))
        })
        .into()
    }
    pub fn home_view(&self) -> Element<'_, Msg> {
        let tr = |a, b| self.tr(a, b);
        let scheme = self.appearance.scheme();
        let tile = move |_: &Theme, status| home_tile(scheme, status);
        let mut head = row![
            image(logo()).width(72).height(72),
            text("NODALAB").font(bold()).size(28),
            horizontal_space()
        ]
        .spacing(10)
        .align_y(Center);
        if self.started {
            head = head.push(
                action(tr("Resume project", "Reanudar proyecto"), Msg::Resume)
                    .padding(10)
                    .style(tile),
            );
        }
        head = head
            .push(
                action(tr("Open project…", "Abrir proyecto…"), Msg::Open)
                    .padding(10)
                    .style(tile),
            )
            .push(
                action(tr("Settings", "Ajustes"), Msg::Preferences)
                    .padding(10)
                    .style(tile),
            );
        let mut cards = Row::new().spacing(14);
        for (i, (title, hint, msg)) in [
            (
                tr("Schematic", "Esquemático"),
                tr(
                    "Draw circuits and simulate signals.",
                    "Dibuja circuitos y simula señales.",
                ),
                Msg::Schematic,
            ),
            (
                "PCB",
                tr(
                    "Lay out a board, route tracks and add silkscreen.",
                    "Diseña una placa, traza pistas y añade serigrafía.",
                ),
                Msg::Pcb,
            ),
            (
                tr("Microelectronics", "Microelectrónica"),
                tr(
                    "Inspect GDSII layers and design integrated circuits.",
                    "Inspecciona capas GDSII y diseña circuitos integrados.",
                ),
                Msg::NewMask,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            cards = cards.push(
                button(
                    column![
                        canvas::Canvas::new(Diagram(i, scheme))
                            .width(Fill)
                            .height(96),
                        text(format!("{title}  →"))
                            .shaping(text::Shaping::Advanced)
                            .font(bold())
                            .size(18),
                        text(hint).size(14).color(scheme.color("text_dim"))
                    ]
                    .spacing(9),
                )
                .height(210)
                .width(Fill)
                .padding(16)
                .style(tile)
                .on_press(msg),
            );
        }
        let mut left = column![
            text(tr("Linked workflows", "Flujos vinculados"))
                .size(16)
                .font(bold()),
            container(
                button(
                    text(tr("Schematic  →  PCB", "Esquemático  →  PCB"))
                        .size(13)
                        .shaping(text::Shaping::Advanced)
                )
                .on_press(Msg::LinkedPcb)
                .width(Fill)
                .padding(10)
                .style(tile)
            )
            .id(container::Id::new(LINKED_PCB_ID)),
            container(
                button(
                    text(tr(
                        "Schematic  +  RTL co-simulation",
                        "Esquemático  +  cosimulación RTL"
                    ))
                    .size(13)
                )
                .on_press(Msg::Show(dialogs::Kind::Rtl))
                .width(Fill)
                .padding(10)
                .style(tile)
            )
            .id(container::Id::new(LINKED_RTL_ID))
        ]
        .spacing(9)
        .width(Fill);
        let mut projects = column![
            text(tr("Recent projects", "Proyectos recientes"))
                .size(16)
                .font(bold())
        ]
        .spacing(9)
        .width(Fill);
        if self.recent.is_empty() {
            projects = projects.push(
                text(tr(
                    "Opened and saved projects will appear here.",
                    "Aquí aparecerán los proyectos abiertos y guardados.",
                ))
                .size(14)
                .color(scheme.color("text_dim")),
            );
        }
        for path in self.recent.iter().take(4) {
            projects = projects.push(
                action(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    Msg::File(path.clone()),
                )
                .width(Fill)
                .padding(9)
                .style(tile),
            );
        }
        if self.error {
            left = left.push(text(&self.notice).color(RED).size(13));
        }
        let body = column![
            head,
            text(tr("Choose a workspace", "Elige un espacio de trabajo"))
                .font(bold())
                .size(23),
            cards,
            row![left, projects].spacing(24)
        ]
        .spacing(19)
        .padding(24)
        .max_width(1060);
        container(scrollable(container(body).center_x(Fill)))
            .center(Fill)
            .style(move |_| {
                container::Style::default()
                    .background(scheme.color("bg"))
                    .color(scheme.color("text"))
            })
            .into()
    }
    pub fn footprint_view<'a>(&'a self, s: &'a Value) -> Element<'a, Msg> {
        let tr = |a, b| self.tr(a, b);
        let mut rows = Column::new().spacing(10);
        let mut count = 0;
        for (i, c) in parts(s).iter().enumerate() {
            let choices = assignable_footprints(c);
            if choices.is_empty() {
                continue;
            }
            count += 1;
            let selected = c["footprint_name"]
                .as_str()
                .filter(|v| !v.is_empty())
                .unwrap_or(&choices[0])
                .to_owned();
            rows = rows.push(
                row![
                    text(name(c)).width(100),
                    text(kind(c)).width(130),
                    pick_list(choices, Some(selected), move |v| Msg::Footprint(i, v)).width(Fill)
                ]
                .align_y(Center),
            );
        }
        if count == 0 {
            rows = rows.push(text(tr(
                "Add physical components to the schematic first.",
                "Añade componentes físicos al esquema primero.",
            )));
        }
        let mut body = column![
            text(tr("PCB  /  Assign footprints", "PCB  /  Asignar huellas"))
                .size(23)
                .font(bold()),
            text(&self.workspaces.setup_title).color(MUTED),
            scrollable(rows).height(Fill)
        ]
        .spacing(20)
        .max_width(780)
        .padding(36);
        if self.error {
            body = body.push(text(&self.notice).color(RED));
        }
        body = body.push(row![
            action(tr("Back to schematic", "Volver al esquema"), Msg::Dismiss),
            horizontal_space(),
            action(tr("Generate PCB", "Generar PCB"), Msg::Generate)
                .style(tile)
                .padding(10)
        ]);
        container(body).center(Fill).into()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod workflow_tests {
    use super::*;
    use crate::workspaces::Kind::{Pcb, Schematic, Silicon};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::{UserInterface, user_interface::Cache};

    fn click(a: &mut App, target: &'static str) {
        assert!(a.home);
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
        let font = Font::with_name("Helvetica Neue");
        let mut r =
            Renderer::Secondary(iced_tiny_skia::Renderer::new(font, iced_core::Pixels(14.)));
        let mut ui =
            UserInterface::build(a.home_view(), Size::new(1200., 760.), Cache::new(), &mut r);
        let mut find = Find(target, None);
        ui.operate(&r, &mut find);
        let bounds = find.1.expect("actual visible workflow card");
        let events = [
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let mut messages = Vec::new();
        let _ = ui.update(
            &events,
            mouse::Cursor::Available(bounds.center()),
            &mut r,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        let [message] = messages.try_into().expect("one Home action");
        drop(ui);
        let _ = a.update(message);
    }

    #[test]
    fn home_pcb_click_opens_both_editors_without_auto_generation() {
        let mut a = App::new();
        click(&mut a, LINKED_PCB_ID);
        assert_eq!(a.workspace_tabs(), &[Schematic, Pcb]);
        assert_eq!(a.active_workspace(), Some(Pcb));
        assert!(a.pcb_setup.is_none());
        let board = a.physical.as_ref().unwrap();
        assert_eq!(board.title, "PCB.kpcb");
        assert!(!board.dirty());
        assert!(!a.dirty());
        assert!(a.live.is_none() && a.report.is_none() && !a.busy);
        let _ = a.update(Msg::Schematic);
        assert!(parts(a.sheet()).is_empty());
    }

    #[test]
    fn home_pcb_click_reuses_edited_board_and_open_footprints() {
        let mut a = App::new();
        a.load(parse(EXAMPLES[0].2).unwrap(), "divider.csin".into());
        let _ = a.update(Msg::Place("R", (300., 20.)));
        let circuit = a.doc.clone();
        let _ = a.update(Msg::Home);
        click(&mut a, LINKED_PCB_ID);
        assert_eq!(a.workspace_tabs(), &[Schematic, Pcb]);
        assert!(
            a.physical.is_none() && a.pcb_setup.is_some(),
            "wait for Generate"
        );
        let _ = a.update(Msg::Footprint(0, "test draft".into()));
        let _ = a.update(Msg::Home);
        click(&mut a, LINKED_PCB_ID);
        let setup = a.pcb_setup.as_ref().unwrap();
        assert_eq!(setup["components"][0]["footprint_name"], "test draft");
        // Restore the original footprint and opt in to generation.
        let existing = string(&parts(a.sheet())[0], "footprint_name").to_owned();
        let _ = a.update(Msg::Footprint(0, existing));
        let _ = a.update(Msg::Generate);
        let _ = a.update(Msg::Physical(physical::Event::Pan((8., 3.))));
        let board = a.physical.as_ref().expect("explicit generation");
        let camera = board.viewport.center;
        assert!(board.dirty());
        let _ = a.update(Msg::Home);
        a.workspaces.confirm_in_tests = Some(false);
        click(&mut a, LINKED_PCB_ID);
        let board = a
            .physical
            .as_ref()
            .expect("board preserved without discard");
        assert!(board.dirty() && a.pcb_setup.is_none());
        assert_eq!(board.title, "divider.kpcb");
        assert_eq!(board.viewport.center, camera);
        assert!(Arc::ptr_eq(&a.doc, &circuit));
        assert!(a.dirty());
    }

    #[test]
    fn home_rtl_click_opens_real_dialog_and_resumes_dirty_schematic() {
        let mut a = App::new();
        a.load(parse(EXAMPLES[0].2).unwrap(), "divider.csin".into());
        let _ = a.update(Msg::AddSheet);
        let _ = a.update(Msg::Place("LOGIC_STATE", (40., 20.)));
        let _ = a.update(Msg::Pan((60., 3.)));
        let old = (a.doc.clone(), a.idx, a.viewport.center, a.undo.len());
        let _ = a.update(Msg::Pcb);
        let _ = a.update(Msg::NewMask);
        let _ = a.update(Msg::Home);
        a.workspaces.confirm_in_tests = Some(false);
        click(&mut a, LINKED_RTL_ID);
        assert_eq!(a.workspace_tabs(), &[Schematic, Pcb, Silicon]);
        assert_eq!(a.active_workspace(), Some(Schematic));
        let d = a.dialog.as_ref().expect("RTL immediately on first click");
        assert!(d.is_rtl() && !d.busy());
        assert!(a.paused && !a.busy && a.live.is_none() && a.report.is_none());
        assert!(Arc::ptr_eq(&a.doc, &old.0));
        assert_eq!(
            (a.idx, a.viewport.center, a.undo.len()),
            (old.1, old.2, old.3)
        );
        let _ = a.update(Msg::Dismiss);
        assert!(a.dialog.is_none());
        assert_eq!(a.active_workspace(), Some(Schematic));
        let _ = a.update(Msg::Pcb);
        assert_eq!(a.active_workspace(), Some(Pcb));
    }
}
