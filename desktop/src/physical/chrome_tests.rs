//! Render the selected app theme without creating an OS window or saving the board.
use super::*;
use iced::{Font, Pixels, Size, mouse};
use iced_core::widget::{Id, Operation};
use iced_runtime::user_interface::{Cache, UserInterface};

const WIDTH: u32 = 1160;
const HEIGHT: u32 = 700;

#[derive(Default)]
struct Layout {
    toolbar: Option<Rectangle>,
    status: Option<Rectangle>,
    canvas: Option<Rectangle>,
    selection: Option<Rectangle>,
}
impl Operation for Layout {
    fn container(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation),
    ) {
        for (name, target) in [
            ("physical-toolbar", &mut self.toolbar),
            ("physical-status", &mut self.status),
            ("drawing", &mut self.canvas),
            ("pcb-select", &mut self.selection),
        ] {
            if id == Some(&Id::new(name)) {
                assert!(target.replace(bounds).is_none());
            }
        }
        if id == Some(&Id::new("mask-select")) {
            self.selection = Some(bounds);
        }
        children(self);
    }
}

fn render(a: &App, id: window::Id, r: &mut Renderer) -> (Layout, Vec<u8>) {
    render_with_pointer(a, id, r, None)
}

fn render_with_pointer(
    a: &App,
    id: window::Id,
    r: &mut Renderer,
    world: Option<Pt>,
) -> (Layout, Vec<u8>) {
    let size = Size::new(WIDTH as f32, HEIGHT as f32);
    let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), r);
    let mut layout = Layout::default();
    ui.operate(r, &mut layout);
    let theme = a.window_theme(id);
    let cursor = world.map_or(mouse::Cursor::Unavailable, |p| {
        let b = layout.canvas.unwrap();
        let local = a.physical.as_ref().unwrap().viewport.map(b).pt(p);
        mouse::Cursor::Available(Point::new(b.x + local.x, b.y + local.y))
    });
    ui.draw(
        r,
        &theme,
        &iced_core::renderer::Style {
            text_color: theme.palette().text,
        },
        cursor,
    );
    let Renderer::Secondary(r) = r else {
        unreachable!()
    };
    let mut pixmap = tiny_skia::Pixmap::new(WIDTH, HEIGHT).unwrap();
    let mut mask = tiny_skia::Mask::new(WIDTH, HEIGHT).unwrap();
    r.draw::<&str>(
        &mut pixmap.as_mut(),
        &mut mask,
        &iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(WIDTH, HEIGHT), 1.),
        &[Rectangle::with_size(size)],
        theme.palette().background,
        &[],
    );
    let mut pixels = pixmap.data().to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    (layout, pixels)
}

fn pixel(buf: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * WIDTH as usize + x) * 4;
    buf[i..i + 4].try_into().unwrap()
}

fn canvas_pixels(buf: &[u8], rect: Rectangle) -> Vec<u8> {
    // Exclude the single outer antialiased edge.
    let l = rect.x.ceil() as usize + 1;
    let r = (rect.x + rect.width).floor() as usize - 1;
    let t = rect.y.ceil() as usize + 1;
    let b = (rect.y + rect.height).floor() as usize - 1;
    (t..b)
        .flat_map(|y| {
            let row = y * WIDTH as usize;
            &buf[(row + l) * 4..(row + r) * 4]
        })
        .copied()
        .collect()
}

fn imported_canvas_theme() -> preferences::Preferences {
    let temp = tempfile::tempdir().unwrap();
    let themes = temp.path().join("themes");
    std::fs::create_dir(&themes).unwrap();
    let mut bundled: Value = serde_json::from_str(include_str!("../themes.json")).unwrap();
    let theme = &mut bundled["forest"];
    theme["name"] = json!("Silicon QA custom");
    theme["colors"]["bg"] = json!("#193650");
    theme["colors"]["grid_line"] = json!("#DFAD7B");
    theme["colors"]["comp_sel"] = json!("#DB48C9");
    std::fs::write(
        themes.join("silicon-qa.json"),
        serde_json::to_vec(theme).unwrap(),
    )
    .unwrap();
    preferences::Preferences::from_test_folder(temp.path())
}

#[test]
fn pcb_copper_flat_traces_render_full_width_caps_and_highlight_on_tiny_skia() {
    let mut workspace = Workspace::from_bytes(
        "flat-traces.kpcb".into(),
        serde_json::to_vec(&json!({"board":{
            "outline":[0,0,40,28],"footprints":[],
            "tracks":[
                {"net":"H","layer":"F.Cu","width_mm":1.,"points":[[5,6],[9,6],[15,6],[20,6]]},
                {"net":"V","layer":"B.Cu","width_mm":1.,"points":[[31,8],[31,21]]}
            ]
        }}))
        .unwrap(),
        false,
    )
    .unwrap();
    workspace.guides = false;
    let raw = workspace.bytes().unwrap();
    let mut a = App::new();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.replace_physical(workspace);
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let render_points = |app: &App, renderer: &mut Renderer, points: &[Pt], name: &str| {
        let (layout, pix) = render(app, id, renderer);
        let b = layout.canvas.unwrap();
        let screen = app.physical.as_ref().unwrap().viewport.map(b);
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            image::save_buffer(
                PathBuf::from(dir).join(name),
                &pix,
                WIDTH,
                HEIGHT,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        points
            .iter()
            .map(|&p| {
                let q = screen.pt(p);
                pixel(
                    &pix,
                    (q.x + b.x).round() as usize,
                    (q.y + b.y).round() as usize,
                )
            })
            .collect::<Vec<_>>()
    };
    let w = a.physical.as_ref().unwrap();
    let f = w.pcb_layer_color("F.Cu").unwrap().into_rgba8();
    let back = w.pcb_layer_color("B.Cu").unwrap().into_rgba8();
    let mask = w.pcb_mask_color().into_rgba8();
    let points = [
        (12., 6.),
        (12., 6.29),
        (12., 6.72),
        (20.22, 6.),
        (20.47, 6.47),
        (31., 15.),
        (31.29, 15.),
        (31.72, 15.),
        (31., 21.22),
        (31.47, 21.47),
    ];
    assert_eq!(
        render_points(&a, &mut renderer, &points, "pcb-flat-orthogonal-traces.png"),
        [f, f, mask, f, mask, back, back, mask, back, mask]
    );
    let _ = a.update(Msg::Physical(E::Net("H".into())));
    let probe = render_points(
        &a,
        &mut renderer,
        &[(12., 6.), (12., 6.59), (31., 15.)],
        "pcb-flat-trace-highlight.png",
    );
    assert_eq!(probe[0], f);
    assert!(
        probe[1][1] > 160 && probe[1][2] > 100,
        "mint border: {probe:?}"
    );
    assert_ne!(probe[2], back, "other net remains dimmed");
    assert_eq!(a.physical.as_ref().unwrap().bytes().unwrap(), raw);
    assert!(!a.physical.as_ref().unwrap().dirty());

    let legacy = Path::new("../artifacts/pcb-iteration-4/pcb-acceptance.kpcb");
    let mut board = Workspace::open(legacy).unwrap();
    board.guides = false;
    let raw = board.bytes().unwrap();
    a.replace_physical(board);
    let legacy_probe = render_points(
        &a,
        &mut renderer,
        &[(28., 10.), (6., 17.), (28., 10.6)],
        "pcb-flat-legacy-led-trace.png",
    );
    let w = a.physical.as_ref().unwrap();
    let f = w.pcb_layer_color("F.Cu").unwrap().into_rgba8();
    assert_eq!(
        legacy_probe,
        [f, f, w.pcb_mask_color().into_rgba8()],
        "untouched legacy horizontal LED segment"
    );
    assert_eq!(w.bytes().unwrap(), raw);
    assert!(!w.dirty());
}

#[test]
fn pcb_copper_color_live_tracks_pads_and_vias_follow_visible_outer_layer() {
    use crate::physical::pcb_colors::Action as ColorAction;
    let board = json!({
        "board": {
            "outline":[0,0,40,28],
            "layers":[
                {"name":"F.Cu","color":"#a32445"},{"name":"B.Cu","color":"#2566ba"},
                {"name":"F.Mask","color":"#345132"},{"name":"B.Mask","color":"#523552"}
            ],
            "tracks":[
                {"net":"A","layer":"F.Cu","width_mm":1.,"points":[[3,3],[14,5]]},
                {"net":"B","layer":"B.Cu","width_mm":1.,"points":[[23,3],[36,5]]}
            ],
            "footprints":[
                {"reference":"F1","x_mm":7.,"y_mm":8.,"side":"F.Cu","pads":[
                    {"number":1,"net":"A","pad_type":"smd","layers":["F.Cu"],"width_mm":4.,"height_mm":3.,"shape":"rect"}
                ]},
                {"reference":"B1","x_mm":27.,"y_mm":8.,"side":"B.Cu","pads":[
                    {"number":1,"net":"B","pad_type":"smd","layers":["F.Cu"],"width_mm":4.,"height_mm":3.,"shape":"rect"}
                ]},
                {"reference":"P1","x_mm":15.,"y_mm":16.,"side":"F.Cu","pads":[
                    {"number":1,"net":"A","pad_type":"tht","layers":["F.Cu","B.Cu"],"width_mm":3.4,"height_mm":3.4,"drill_mm":1.3,"shape":"circle"}
                ]},
                {"reference":"MECH","x_mm":7.,"y_mm":22.,"side":"F.Cu","pads":[
                    {"number":1,"pad_type":"npth","width_mm":3.4,"height_mm":3.4,"drill_mm":1.3,"shape":"circle"}
                ]}
            ],
            "vias":[
                {"x_mm":25.,"y_mm":16.,"net":"A","layers":["F.Cu","B.Cu"],"diameter_mm":2.6,"drill_mm":0.9},
                {"x_mm":33.,"y_mm":16.,"net":"B","layers":["In1.Cu","B.Cu"],"diameter_mm":2.6,"drill_mm":0.9}
            ]
        }
    });
    let raw = serde_json::to_vec(&board).unwrap();
    let mut w = Workspace::from_bytes("pad-via-colors.kpcb".into(), raw.clone(), false).unwrap();
    w.show_numbers = false;
    let mut app = App::new();
    let id = window::Id::unique();
    app.main_window = Some(id);
    app.replace_physical(w);
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let apply = |a: &mut App, ev| {
        let _ = a.update(Msg::Physical(ev));
    };
    let mut probes = |a: &App, png: Option<&str>| {
        let (layout, bytes) = render(a, id, &mut renderer);
        let b = layout.canvas.unwrap();
        let m = a.physical.as_ref().unwrap().viewport.map(b);
        if let (Some(output), Some(name)) = (std::env::var_os("NODALAB_TEST_OUTPUT"), png) {
            ::image::save_buffer(
                PathBuf::from(output).join(name),
                &bytes,
                WIDTH,
                HEIGHT,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let sample = |p| {
            let q = m.pt(p);
            pixel(
                &bytes,
                (q.x + b.x).round() as usize,
                (q.y + b.y).round() as usize,
            )
        };
        // Two SMDs, plated through pad, through via, blind via, drill centers,
        // two ordinary tracks, non-plated mechanical ring, blank board mask.
        [
            (8., 8.),
            (28., 8.),
            (16.1, 16.),
            (25.9, 16.),
            (33.9, 16.),
            (15., 16.),
            (25., 16.),
            (33., 16.),
            (8.5, 4.),
            (29.5, 4.),
            (8., 22.),
            (22., 23.),
        ]
        .map(sample)
    };
    let front = [0xa3, 0x24, 0x45, 255];
    let back = [0x25, 0x66, 0xba, 255];
    let hole = [0x0b, 0x0d, 0x10, 255];
    let first = probes(&app, Some("pcb-pad-colors-original.png"));
    assert_eq!(first[..5], [front, back, front, front, back]);
    assert_eq!(first[5..10], [hole, hole, hole, front, back]);

    apply(&mut app, E::Color(ColorAction::Pick("F.Cu".into())));
    apply(&mut app, E::Color(ColorAction::Input("#f5df24".into())));
    let live = probes(&app, Some("pcb-pad-colors-live-front.png"));
    let yellow = [0xf5, 0xdf, 0x24, 255];
    for i in [0, 2, 3, 8] {
        assert_eq!(live[i], yellow, "front copper probe {i}");
    }
    for i in [1, 4, 5, 6, 7, 9, 10, 11] {
        assert_eq!(live[i], first[i], "independent probe {i}");
    }

    apply(&mut app, E::TrackLayer("B.Cu".into()));
    let selected_back = probes(&app, None);
    assert_eq!(selected_back[..5], [yellow, back, back, back, back]);
    apply(&mut app, E::Color(ColorAction::Pick("B.Cu".into())));
    apply(&mut app, E::Color(ColorAction::Input("#34e0fb".into())));
    let aqua = [0x34, 0xe0, 0xfb, 255];
    let live_back = probes(&app, Some("pcb-pad-colors-live-back.png"));
    assert_eq!(live_back[..5], [yellow, aqua, aqua, aqua, aqua]);
    assert_eq!(
        live_back[5..11],
        [hole, hole, hole, yellow, aqua, first[10]]
    );
    apply(&mut app, E::Hide("B.Cu".into()));
    let visible_front = probes(&app, Some("pcb-pad-colors-back-hidden.png"));
    assert_eq!(
        [visible_front[0], visible_front[2], visible_front[3]],
        [yellow; 3]
    );
    assert_eq!(
        [visible_front[1], visible_front[4], visible_front[9]],
        [visible_front[11]; 3]
    );
    assert_eq!(visible_front[5..8], [hole; 3]);
    apply(&mut app, E::Hide("B.Cu".into()));
    apply(&mut app, E::Undo);
    assert_eq!(probes(&app, None), selected_back);
    apply(&mut app, E::Undo);
    apply(&mut app, E::TrackLayer("F.Cu".into()));
    assert_eq!(probes(&app, None), first);
    let w = app.physical.as_ref().unwrap();
    assert_eq!(w.bytes().unwrap(), raw);
    assert!(!w.dirty());
}

#[test]
fn pcb_silicon_chrome_follows_live_scheme_without_recoloring_document_geometry() {
    let mut a = App::new();
    a.appearance = imported_canvas_theme();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.english = true;
    let board = Workspace::open(Path::new(
        "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
    ))
    .unwrap();
    let mut silicon = Workspace::new_mask().unwrap();
    silicon.handle(E::Mode(Mode::Mask)).unwrap();
    silicon.handle(E::Click((20., 20.))).unwrap();
    silicon.handle(E::Click((800., 1000.))).unwrap();
    silicon.handle(E::Mode(Mode::Inspect)).unwrap();
    for (label, workspace) in [("pcb", board), ("silicon", silicon)] {
        a.replace_physical(workspace);
        let source = a.physical.as_ref().unwrap().bytes().unwrap();
        let initial_dirty = a.physical.as_ref().unwrap().dirty();
        let original_layers = a.physical.as_ref().unwrap().layers.clone();
        let original_viewport = a.physical.as_ref().unwrap().viewport;
        let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            Pixels(14.),
        ));
        let mut previous = None;
        let mut silicon_dark = None;
        for (theme_id, slug) in [
            ("dark", "dark"),
            ("light", "light"),
            ("scarlet_web", "scarlet_web"),
            ("silicon-qa", "custom"),
            ("dark", "dark-again"),
        ] {
            let park = label == "silicon" && theme_id == "light";
            if park {
                let _ = a.update(Msg::Schematic);
                assert!(a.physical.is_none());
            }
            let _ = a.preference_event(preferences::Event::Theme(theme_id.into()));
            if park {
                let _ = a.update(Msg::WorkspaceSelect(workspaces::Kind::Silicon));
                assert!(a.physical.as_ref().unwrap().mask);
            }
            let selected = a.appearance.scheme();
            if theme_id == "silicon-qa" {
                assert!(selected.is_external());
                assert_eq!(selected.color("bg").into_rgba8(), [25, 54, 80, 255]);
            }
            let (layout, rgba) = render(&a, id, &mut renderer);
            let toolbar = layout.toolbar.unwrap();
            assert_eq!(toolbar.height, f32::from(crate::ui::TOOLBAR_HEIGHT));
            let footer = layout.status.unwrap();
            assert_eq!(
                pixel(&rgba, WIDTH as usize - 5, toolbar.center_y() as usize),
                selected.color("toolbar").into_rgba8(),
                "{label} {theme_id} toolbar"
            );
            assert_eq!(
                pixel(&rgba, WIDTH as usize - 2, footer.center_y() as usize),
                selected.color("panel").into_rgba8(),
                "{label} {theme_id} status"
            );
            if let Some(btn) = layout.selection {
                let accent = selected.color("comp_sel").into_rgba8();
                let contains_accent = (btn.y.ceil() as usize..(btn.y + btn.height).ceil() as usize)
                    .flat_map(|y| {
                        (btn.x.ceil() as usize..(btn.x + btn.width).ceil() as usize)
                            .map(move |x| (x, y))
                    })
                    .any(|(x, y)| pixel(&rgba, x, y) == accent);
                assert!(contains_accent, "{label} {theme_id} selection border");
            }
            let drawing = layout.canvas.unwrap();
            let workspace = a.physical.as_ref().unwrap();
            let m = workspace.viewport.map(drawing);
            if workspace.mask {
                let bg = selected.color("bg").into_rgba8();
                let grid = selected.color("grid_line").into_rgba8();
                let distance = |a: &[u8], b: [u8; 4]| -> u16 {
                    a[..3]
                        .iter()
                        .zip(b)
                        .map(|(&x, y)| u16::from(x.abs_diff(y)))
                        .sum()
                };
                let paint = canvas_pixels(&rgba, drawing);
                if theme_id == "dark" {
                    if let Some(old) = &silicon_dark {
                        assert_eq!(
                            old, &paint,
                            "reselecting dark restores exact Silicon pixels"
                        );
                    } else {
                        silicon_dark = Some(paint.clone());
                    }
                }
                assert!(
                    paint
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|&&p| p == bg)
                        .count()
                        > 2_000,
                    "{theme_id}: empty Silicon canvas uses selected background"
                );
                let grid_tolerance = (distance(&bg, grid) * 2 / 3).min(50);
                assert!(
                    paint
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|&p| distance(p, grid) < grid_tolerance)
                        .count()
                        > 20,
                    "{theme_id}: Silicon grid uses selected theme"
                );

                // GDS layers are translucent presentation geometry. Their
                // pigment stays unchanged and composites against the new bg.
                let s = workspace
                    .shapes()
                    .find(|s| s.filled && s.label.is_empty())
                    .unwrap();
                let a = m.pt((s.bounds[0], s.bounds[1]));
                let b = m.pt((s.bounds[2], s.bounds[3]));
                let inside = Rectangle::new(
                    Point::new(drawing.x + a.x + 6., drawing.y + a.y + 6.),
                    Size::new(b.x - a.x - 12., b.y - a.y - 12.),
                );
                let pigment = s.color.into_rgba8();
                let blended = std::array::from_fn(|i| {
                    (f32::from(bg[i]) * 0.945 + f32::from(pigment[i]) * 0.055).round() as u8
                });
                let layer = canvas_pixels(&rgba, inside);
                let matches = layer
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| distance(p.as_slice(), blended) <= 6)
                    .count();
                assert!(
                    matches > layer.len() / 8,
                    "{theme_id}: same GDS pigment over selected background; {matches} pixels"
                );
            } else {
                // Canvas chrome now follows the theme. Only the saved board
                // material, well inside its Edge.Cuts outline, is invariant.
                let [x, y, u, v] = workspace.board_outline().unwrap();
                let a = m.pt((x, y));
                let b = m.pt((u, v));
                let region = Rectangle {
                    x: drawing.x + a.x + 3.,
                    y: drawing.y + a.y + 3.,
                    width: b.x - a.x - 6.,
                    height: b.y - a.y - 6.,
                };
                let material = canvas_pixels(&rgba, region);
                if let Some((bounds, before)) = previous.replace((drawing, material.clone())) {
                    assert_eq!(bounds, drawing);
                    assert!(
                        before == material,
                        "PCB material pixels changed with chrome"
                    );
                }
            }
            let w = a.physical.as_ref().unwrap();
            assert_eq!(w.bytes().unwrap(), source);
            assert_eq!(w.dirty(), initial_dirty);
            assert_eq!(w.layers, original_layers);
            assert_eq!(w.viewport.center, original_viewport.center);
            assert_eq!(w.viewport.zoom, original_viewport.zoom);
            if let Some(path) = std::env::var_os("NODALAB_TEST_OUTPUT") {
                ::image::save_buffer(
                    PathBuf::from(path).join(format!("physical-chrome-{label}-{slug}.png")),
                    &rgba,
                    WIDTH,
                    HEIGHT,
                    ::image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn silicon31_mask_preview_uses_accent_without_editing_gds() {
    let mut a = App::new();
    a.appearance = imported_canvas_theme();
    let id = window::Id::unique();
    a.main_window = Some(id);
    let mut w = Workspace::new_mask().unwrap();
    let original = w.bytes().unwrap();
    let start = (-540., -350.);
    let target = (470., 290.);
    w.handle(E::Mode(Mode::Mask)).unwrap();
    w.handle(E::Click(start)).unwrap();
    assert!(w.anchor.is_some());
    a.replace_physical(w);
    let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    for (theme_id, slug) in [
        ("light", "light"),
        ("silicon-qa", "custom"),
        ("dark", "dark"),
    ] {
        let _ = a.preference_event(preferences::Event::Theme(theme_id.into()));
        let accent = a.appearance.scheme().color("comp_sel").into_rgba8();
        let (_, empty) = render(&a, id, &mut r);
        let (layout, preview) = render_with_pointer(&a, id, &mut r, Some(target));
        let b = layout.canvas.unwrap();
        let pixels = canvas_pixels(&preview, b);
        let before = canvas_pixels(&empty, b);
        let hits = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(before.as_chunks::<4>().0)
            .filter(|(p, old)| {
                p != old
                    && p[..3]
                        .iter()
                        .zip(accent)
                        .map(|(&a, b)| u16::from(a.abs_diff(b)))
                        .sum::<u16>()
                        < 24
            })
            .count();
        assert!(hits > 30, "{theme_id}: interactive mask accent {hits}");
        let w = a.physical.as_ref().unwrap();
        assert_eq!(w.bytes().unwrap(), original);
        assert!(!w.dirty());
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            ::image::save_buffer(
                PathBuf::from(dir).join(format!("silicon31-preview-{slug}.png")),
                &preview,
                WIDTH,
                HEIGHT,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}

#[test]
fn silicon31_numeric_arrows_follow_mask_engine_units_and_focus() {
    use iced::keyboard::{
        self, Key,
        key::{Named, NativeCode, Physical},
    };
    use iced_core::widget::operation::focusable;

    let mut a = App::new();
    let window = window::Id::unique();
    a.main_window = Some(window);
    let w = Workspace::new_mask().unwrap();
    let source = w.bytes().unwrap();
    a.replace_physical(w);
    let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let mut steer = |a: &mut App, target: &'static str, arrow: Named| {
        let message = {
            let mut ui = UserInterface::build(
                a.window_view(a.dialog.as_ref().map_or(window, |d| d.id)),
                Size::new(WIDTH as f32, HEIGHT as f32),
                Cache::new(),
                &mut r,
            );
            ui.operate(&r, &mut focusable::focus(Id::new(target)));
            let mut messages = Vec::new();
            let _ = ui.update(
                &[iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(arrow),
                    modified_key: Key::Named(arrow),
                    physical_key: Physical::Unidentified(NativeCode::Unidentified),
                    location: keyboard::Location::Standard,
                    modifiers: keyboard::Modifiers::empty(),
                    text: None,
                })],
                mouse::Cursor::Unavailable,
                &mut r,
                &mut iced_core::clipboard::Null,
                &mut messages,
            );
            assert!(messages.len() <= 1);
            messages.pop()
        };
        let sent = message.is_some();
        if let Some(message) = message {
            assert!(matches!(
                message,
                Msg::Physical(E::Width(_)) | Msg::Dialog(crate::dialogs::Event::Edit(..))
            ));
            let _ = a.update(message);
        }
        sent
    };
    let set = |a: &mut App, e| {
        let _ = a.update(Msg::Physical(e));
    };
    let _ = a.update(Msg::Show(crate::dialogs::Kind::Mos));
    assert!(a.dialog.as_ref().unwrap().is_mask());
    assert!(!steer(&mut a, "not-a-field", Named::ArrowUp));
    assert!(steer(&mut a, "silicon-width", Named::ArrowUp));
    assert!(!steer(&mut a, "silicon-length", Named::ArrowDown));
    assert!(steer(&mut a, "silicon-length", Named::ArrowUp));
    assert!(!steer(&mut a, "silicon-fingers", Named::ArrowDown));
    assert!(steer(&mut a, "silicon-fingers", Named::ArrowUp));
    let _ = a.update(Msg::Dialog(crate::dialogs::Event::PlaceMos));
    let w = a.physical.as_ref().unwrap();
    assert_eq!(w.mode, Mode::Mos(false, 1005, 135, 2));
    assert_eq!(w.width, "200", "MOS leaves routing width unchanged");
    assert!(engine::transistor(false, 1005, 135, 2, [0, 0]).is_ok());
    let _ = a.update(Msg::Show(crate::dialogs::Kind::Mos));
    let _ = a.update(Msg::Dialog(crate::dialogs::Event::Edit(
        "width",
        "1.001".into(),
    )));
    assert!(!steer(&mut a, "silicon-width", Named::ArrowUp));
    let _ = a.update(Msg::Dialog(crate::dialogs::Event::Accept));
    assert!(a.dialog.is_some());
    let _ = a.update(Msg::Dismiss);
    set(&mut a, E::Mode(Mode::Metal));
    assert!(steer(&mut a, "silicon-width", Named::ArrowUp));
    assert_eq!(a.physical.as_ref().unwrap().width, "210");
    set(&mut a, E::Width("160".into()));
    assert!(!steer(&mut a, "silicon-width", Named::ArrowDown));
    set(&mut a, E::Layer("10/0".into()));
    set(&mut a, E::Width("200".into()));
    assert!(!steer(&mut a, "silicon-width", Named::ArrowDown));
    assert!(steer(&mut a, "silicon-width", Named::ArrowUp));
    let w = a.physical.as_ref().unwrap();
    assert_eq!(w.width, "210");
    assert_eq!(w.bytes().unwrap(), source);
    assert!(!w.dirty());
}

#[test]
fn pcb33_artwork_preview_uses_rendered_ink() {
    let mut a = App::new();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.replace_physical(Workspace::new_pcb().unwrap());
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let w = a.physical.as_mut().unwrap();
    w.open_artwork(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/nodalab-pcb.png"))
        .unwrap();
    for (name, back) in [("silk-front", false), ("silk-back", true)] {
        a.physical
            .as_mut()
            .unwrap()
            .event(Event::Artwork(ArtworkAction::Back(back)));
        let (_, pix) = render(&a, id, &mut renderer);
        let whites = pix
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[..3] == [255, 255, 255])
            .count();
        assert!(whites > 1200, "{whites}");
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            ::image::save_buffer(
                PathBuf::from(dir).join(format!("{name}.png")),
                &pix,
                WIDTH,
                HEIGHT,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}

#[test]
fn pcb34_fabrication_tools_render_in_both_languages() {
    let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") else {
        return;
    };
    let mut a = App::new();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.replace_physical(super::pcb34::board());
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let mut shot = |app: &mut App, name: &str| {
        for en in [true, false] {
            app.english = en;
            let (_, pix) = render(app, id, &mut renderer);
            let lang = if en { "en" } else { "es" };
            ::image::save_buffer(
                PathBuf::from(&dir).join(format!("pcb34-{name}-{lang}.png")),
                &pix,
                WIDTH,
                HEIGHT,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
    };
    for (tool, name) in [
        (BoardTool::Limits, "limits"),
        (BoardTool::Bga, "bga"),
        (BoardTool::Escape, "escape"),
        (BoardTool::Span, "span"),
        (BoardTool::Shove, "shove"),
        (BoardTool::Zone, "zones"),
        (BoardTool::Connector, "connector"),
        (BoardTool::Tune, "tune"),
        (BoardTool::Print, "print"),
        (BoardTool::Pair, "pair"),
        (BoardTool::Auto, "auto"),
    ] {
        let w = a.physical.as_mut().unwrap();
        w.select_track(Some(0));
        w.handle(Event::BoardTool(BoardAction::Open(tool))).unwrap();
        assert!(w.board_tool.is_some());
        shot(&mut a, name);
        a.physical.as_mut().unwrap().handle(Event::Esc).unwrap();
    }
}

#[test]
fn pcb33_stack_and_impedance_render_in_both_languages() {
    let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") else {
        return;
    };
    let mut a = App::new();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.replace_physical(Workspace::new_pcb().unwrap());
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let mut shot = |app: &mut App, name: &str| {
        for en in [true, false] {
            app.english = en;
            let (_, pix) = render(app, id, &mut renderer);
            let lang = if en { "en" } else { "es" };
            ::image::save_buffer(
                PathBuf::from(&dir).join(format!("pcb33-{name}-{lang}.png")),
                &pix,
                WIDTH,
                HEIGHT,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
    };
    let go = |a: &mut App, action| {
        a.physical
            .as_mut()
            .unwrap()
            .handle(Event::Stack(action))
            .unwrap()
    };
    go(&mut a, StackAction::Edit);
    go(&mut a, StackAction::Count(4));
    for i in [1, 3, 5] {
        go(&mut a, StackAction::Change(i, 2, "4.2".into()));
    }
    shot(&mut a, "stack");
    go(&mut a, StackAction::Apply);
    go(&mut a, StackAction::Estimate);
    go(&mut a, StackAction::Trace("In1.Cu".into()));
    go(&mut a, StackAction::Width("0.18".into()));
    go(&mut a, StackAction::Gap("0.25".into()));
    go(&mut a, StackAction::Calculate);
    shot(&mut a, "impedance");
    a.replace_physical(Workspace::open(Path::new("../examples/FPC-4.kpcb")).unwrap());
    shot(&mut a, "flex-board");
    go(&mut a, StackAction::Edit);
    shot(&mut a, "flex");
    a.replace_physical(
        Workspace::open(Path::new(
            "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
        ))
        .unwrap(),
    );
    a.physical
        .as_mut()
        .unwrap()
        .handle(Event::Rules(RuleAction::Open))
        .unwrap();
    a.physical
        .as_mut()
        .unwrap()
        .handle(Event::Rules(RuleAction::Enable(true)))
        .unwrap();
    shot(&mut a, "rules");
}
