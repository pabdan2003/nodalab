use super::*;
use serde_json::json;
fn fixture() -> Value {
    json!({"outline":[11.,21.,20.,20.],"stackup":[{"name":"F.Cu","thickness":0.1},{"name":"core","thickness":1.8},{"name":"B.Cu","thickness":0.1}],"footprints":[{"reference":"U1","x_mm":21.,"y_mm":31.,"side":"F.Cu","width_mm":6.,"height_mm":6.,"pads":[{"x_mm":0.,"y_mm":0.,"width_mm":3.,"height_mm":3.,"drill_mm":2.5,"shape":"circle"}],"model_3d":{"name":"mesh.step","vertices":[[-3.,-3.,1.],[3.,-3.,1.],[0.,3.,1.]],"faces":[[0,1,2]],"colors":[[240,30,22]]}}]})
}
fn colors(frame: &[u8]) -> (usize, usize) {
    (
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|v| v[0] > 150 && v[1] < 50)
            .count(),
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|v| v[0] > 160 && v[1] > 100 && v[2] < 150)
            .count(),
    )
}

#[test]
fn pcb3d_projects_each_silk_face_over_its_saved_mask_color() {
    let mut board = fixture();
    board["footprints"] = json!([]);
    board["layers"] = json!([
        {"name":"F.Mask", "color":"#000000"},
        {"name":"B.Mask", "color":"#402040"},
        {"name":"F.SilkS", "color":"#ff8030"},
        {"name":"B.SilkS", "color":"#a0ffc0"}
    ]);
    board["texts"] = json!([
        {"text":"TOP O", "x_mm":18., "y_mm":32., "size_mm":2., "layer":"F.SilkS", "angle":30.},
        {"text":"BACK", "x_mm":25., "y_mm":34., "size_mm":2., "layer":"B.SilkS", "angle":-22.}
    ]);
    let mut v = Viewer::new(&board, None).unwrap();
    assert_eq!(v.scene.text_omitted, 0);
    for layer in &v.scene.labels {
        assert!(!layer.outlines.is_empty(), "expected real glyph contours");
        assert!(layer.outlines.iter().any(|ring| ring.len() > 4));
    }
    let render_colors = |v: &Viewer| {
        let r = v.frame_rgba(360, 320);
        let count = |rgb: [u8; 3]| {
            r.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0..3] == rgb)
                .count()
        };
        [
            count([0, 0, 0]),
            count([64, 32, 64]),
            count([255, 128, 48]),
            count([160, 255, 192]),
        ]
    };
    for (view, expected) in [
        (Action::Front, [true, false, true, false]),
        (Action::Back, [false, true, false, true]),
    ] {
        v.update(view);
        let actual = render_colors(&v).map(|n| n > 25);
        assert_eq!(actual, expected);
    }
    assert_eq!(board["layers"][0]["color"], "#000000");
}

#[test]
fn pcb3d_uses_per_text_font_and_reports_fallback_without_changing_kpcb() {
    let capture = |label, bytes: &[u8]| {
        if let Some(path) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            ::image::save_buffer(
                std::path::PathBuf::from(path).join(format!("pcb-normstroke-{label}.png")),
                bytes,
                480,
                360,
                ::image::ColorType::Rgba8,
            )
            .unwrap();
        }
    };
    let mut board = fixture();
    board["footprints"] = json!([]);
    let mut label = json!({
        "text":"R100 Ø 10 µF ±2 Ω", "x_mm":13., "y_mm":31., "size_mm":1.6,
        "width_mm":0.15,"layer":"F.SilkS","angle":9.
    });
    board["texts"] = json!([label]);
    let legacy = Viewer::new(&board, None).unwrap().frame_rgba(480, 360);
    label["font_family"] = json!("NormStroke");
    board["texts"] = json!([label]);
    let norm = Viewer::new(&board, None).unwrap();
    let stroke = norm.frame_rgba(480, 360);
    capture("legacy", &legacy);
    capture("stroke", &stroke);
    assert_ne!(
        legacy, stroke,
        "the selected technical strokes reach the 3D canvas"
    );
    label["font_family"] = json!("NODALAB deliberately missing 394728");
    board["texts"] = json!([label]);
    let substitute = Viewer::new(&board, None).unwrap();
    assert_eq!(substitute.scene.missing_fonts, 1);
    assert_eq!(stroke, substitute.frame_rgba(480, 360));
    assert_eq!(
        board["texts"][0]["font_family"],
        "NODALAB deliberately missing 394728"
    );
    label["text"] = json!("R100 🪐");
    board["texts"] = json!([label]);
    let unsupported = Viewer::new(&board, None).unwrap();
    assert_eq!(
        (
            unsupported.scene.missing_fonts,
            unsupported.scene.replaced_glyphs
        ),
        (1, 1)
    );
    #[cfg(target_os = "macos")]
    if iced::widget::canvas::Text::installed_families().contains(&"Comic Sans MS".into()) {
        label["text"] = json!("R100 Ø 10 µF ±2 Ω");
        label["font_family"] = json!("Comic Sans MS");
        board["texts"] = json!([label]);
        let custom = Viewer::new(&board, None).unwrap();
        assert_eq!(custom.scene.missing_fonts, 0);
        let comic = custom.frame_rgba(480, 360);
        assert_ne!(comic, stroke);
        assert_ne!(comic, legacy);
        capture("comic", &comic);
    }
}

#[test]
fn pcb3d_silk_is_clipped_by_board_and_occluded_by_component_geometry() {
    let mut board = fixture();
    board["layers"] = json!([{"name":"F.SilkS", "color":"#ff8030"}]);
    let model = board["footprints"][0]["model_3d"].take();
    board["texts"] = json!([
        {"text":"OUTSIDE","x_mm":32.,"y_mm":32.,"size_mm":2.,"layer":"F.SilkS","angle":0.},
        {"text":"O","x_mm":20.,"y_mm":32.,"size_mm":3.,"layer":"F.SilkS","angle":0.}
    ]);
    let mut viewer = Viewer::new(&board, None).unwrap();
    viewer.cam = Camera {
        yaw: 0.,
        pitch: 0.,
        ..Camera::default()
    };
    let silk_pixels = |v: &Viewer| {
        v.frame_rgba(320, 320)
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 240 && (115..=135).contains(&p[1]) && (40..=80).contains(&p[2]))
            .count()
    };
    let exposed = silk_pixels(&viewer);
    assert!(exposed > 30, "{exposed} exposed label pixels");
    board["footprints"][0]["model_3d"] = model;
    board["footprints"][0]["model_3d"]["vertices"] =
        json!([[-4., -3., 1.], [4., -3., 1.], [4., 3., 1.], [-4., 3., 1.]]);
    board["footprints"][0]["model_3d"]["faces"] = json!([[0, 1, 2], [0, 2, 3]]);
    board["footprints"][0]["model_3d"]["colors"] = json!([[40, 50, 100], [40, 50, 100]]);
    viewer.refresh(&board, None).unwrap();
    assert_eq!(silk_pixels(&viewer), 0);
}

#[test]
fn true_face_and_substrate_are_depth_tested_not_sorted_boxes() {
    let b = fixture();
    let mut v = Viewer::new(&b, None).unwrap();
    v.cam = Camera {
        yaw: 0.,
        pitch: 0.,
        ..Camera::default()
    };
    let top = v.frame_rgba(301, 301);
    let (top_red, _) = colors(&top);
    assert!(top_red > 500);
    // Back view must show the pin-hole aperture, but not the rest of the face.
    v.cam.pitch = 180.;
    let back = v.frame_rgba(301, 301);
    let (back_red, _) = colors(&back);
    assert!(
        back_red > 30 && back_red < top_red / 2,
        "{top_red} {back_red}"
    );
    assert!(colors(&back).1 > 0);
    let mut hidden = b;
    hidden["footprints"][0]["pads"] = json!([]);
    v.refresh(&hidden, None).unwrap();
    let no_hole = v.frame_rgba(301, 301);
    assert_eq!(colors(&no_hole).0, 0);
}
#[test]
fn missing_or_invalid_models_are_reported_without_ghost_solids() {
    let mut b = fixture();
    let f = b["footprints"][0].clone();
    b["footprints"] = json!([f, f]);
    b["footprints"][0]["model_3d"] = Value::Null;
    b["footprints"][1]["model_3d"]["faces"] = json!([[0, 1, 99]]);
    let v = Viewer::new(&b, None).unwrap();
    assert_eq!(
        (v.scene.fitted, v.scene.missing, v.scene.skipped),
        (0, 1, 1)
    );
    assert!(v.scene.reports[0].contains("U1"));
    assert_eq!(colors(&v.frame_rgba(128, 128)).0, 0);
}
#[test]
fn coupon_and_board_keep_stackup_rotation_offset_and_side() {
    let mut b = fixture();
    let f = &mut b["footprints"][0];
    f["side"] = json!("B.Cu");
    f["angle"] = json!(90);
    f["model_3d"]["rotation"] = json!([90, 0, 90]);
    f["model_3d"]["offset"] = json!([2, 3, 4]);
    let v = Viewer::new(&b, Some(0)).unwrap();
    assert_eq!(v.cam.pitch, 163.);
    assert_eq!(v.scene.half, 1.);
    let t = v
        .scene
        .tris
        .iter()
        .find(|t| t.c[0] > 150 && t.c[1] < 50)
        .unwrap();
    let p = t.p[0];
    // (-3,-3,1) Rx(+90) = (-3,-1,-3); Rz(+90)=(1,-3,-3);
    // offset -> (3,0,1); B mirror X, fp +90, then board surface Z=-1.
    for (v, w) in p.into_iter().zip([21., 28., -2.]) {
        assert!((v - w).abs() < 1e-9, "{p:?}");
    }
    assert!(v.scene.rect[0] > 11. && v.scene.rect[2] < 31.);
}
#[test]
fn camera_focus_and_refresh_do_not_mutate_board() {
    let b = fixture();
    let mut v = Viewer::new(&b, None).unwrap();
    v.cam.pan = [20., -3.]; // prior cursor-anchored zoom offset
    v.update(Action::Zoom(1.5, [50., 10.]));
    assert_eq!(v.cam.pan, [5., -9.5]);
    v.update(Action::Orbit(30., 400.));
    assert_eq!(v.cam.pitch, 179.);
    v.refresh(&b, None).unwrap();
    assert_eq!(v.cam.zoom, 1.5);
    v.update(Action::Fit);
    assert_eq!(v.cam.pan, [0., 0.]);
    assert_eq!(v.cam.zoom, 1.);
}
#[test]
fn smd_local_layer_mirrors_to_back_and_blind_via_does_not_drill_through() {
    let mut b = fixture();
    b["footprints"][0]["side"] = json!("B.Cu");
    b["footprints"][0]["model_3d"] = Value::Null;
    b["footprints"][0]["pads"] = json!([{"x_mm":0.,"y_mm":0.,"width_mm":4.,"height_mm":2.,"shape":"rect","layers":["F.Cu"]}]);
    b["stackup"] = json!([{"name":"F.Cu","thickness":0.1},{"name":"Core1","thickness":0.8},{"name":"In1.Cu","thickness":0.1},{"name":"Core2","thickness":0.9},{"name":"B.Cu","thickness":0.1}]);
    b["vias"] =
        json!([{"x_mm":14.,"y_mm":25.,"diameter_mm":3.,"drill_mm":2.,"layers":["F.Cu","In1.Cu"]}]);
    let mut v = Viewer::new(&b, None).unwrap();
    assert_eq!(v.scene.holes.len(), 1);
    let h = &v.scene.holes[0];
    assert_eq!(h.ends, 1);
    assert!((h.z[0] - 0.05).abs() < 1e-8);
    v.cam = Camera {
        yaw: 0.,
        pitch: 0.,
        ..Camera::default()
    };
    let top = v.frame_rgba(301, 301);
    v.cam.pitch = 180.;
    let bottom = v.frame_rgba(301, 301);
    let center = 4 * (150 * 301 + 150);
    assert_ne!(&top[center..center + 3], &[204, 172, 106]);
    assert_eq!(&bottom[center..center + 3], &[204, 172, 106]);
}

#[test]
#[ignore = "Optional external PCB fixtures and Qt reference extrema; never package third-party models."]
fn real_board_preview_oracle() {
    use std::{env, fs, path::PathBuf};
    let dir = PathBuf::from(env::var_os("NODALAB_PCB3D_ORACLE").unwrap());
    let evidence = PathBuf::from(env::var_os("NODALAB_PCB3D_EVIDENCE").unwrap());
    assert!(evidence.is_dir());
    let oracle: Value =
        serde_json::from_slice(&fs::read(dir.join("world-reference.json")).unwrap()).unwrap();
    for (filename, refs) in oracle.as_object().unwrap() {
        let doc: Value = serde_json::from_slice(&fs::read(dir.join(filename)).unwrap()).unwrap();
        let b = &doc["board"];
        for (i, f) in b["footprints"].as_array().unwrap().iter().enumerate() {
            let Some(q) = f["reference"].as_str().and_then(|r| refs.get(r)) else {
                continue;
            };
            let mut v = Viewer::new(b, Some(i)).unwrap();
            let start = v.scene.tris.len();
            v.scene.mesh(f, &f["model_3d"]).unwrap();
            let model = &v.scene.tris[start..];
            assert_eq!(model.len(), q["faces"].as_u64().unwrap() as usize);
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for t in model {
                for p in t.p {
                    for j in 0..3 {
                        lo[j] = lo[j].min(p[j]);
                        hi[j] = hi[j].max(p[j]);
                    }
                }
            }
            for i in 0..3 {
                assert!((lo[i] - q["min_pos_mm"][i].as_f64().unwrap()).abs() < 1e-7);
                assert!((hi[i] - q["max_pos_mm"][i].as_f64().unwrap()).abs() < 1e-7);
            }
        }
        let mut v = Viewer::new(b, None).unwrap();
        assert_eq!(v.scene.skipped, 0);
        assert!(v.scene.fitted >= 2);
        for (name, action) in [
            ("iso", Action::Fit),
            ("front", Action::Front),
            ("back", Action::Back),
        ] {
            v.update(action);
            let frame = v.frame_rgba(960, 720);
            assert!(
                frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0] != 24 || p[1] != 27)
                    .count()
                    > 4000
            );
            let path = evidence.join(format!("{filename}-{name}.png"));
            ::image::save_buffer_with_format(
                &path,
                &frame,
                960,
                720,
                ::image::ColorType::Rgba8,
                ::image::ImageFormat::Png,
            )
            .unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
fn render_viewer(viewer: &Viewer, theme: &Theme, output: &std::path::Path, id: Option<window::Id>) {
    use iced::{Font, Pixels, Size};
    use iced_runtime::{UserInterface, user_interface::Cache};
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let size = Size::new(910., 660.);
    let content = match id {
        Some(id) => viewer.view_for_window(true, id),
        None => viewer.view(true),
    };
    let mut ui = UserInterface::build(content, size, Cache::new(), &mut renderer);
    ui.draw(
        &mut renderer,
        theme,
        &iced_core::renderer::Style {
            text_color: theme.palette().text,
        },
        mouse::Cursor::Unavailable,
    );
    let Renderer::Secondary(mut renderer) = renderer else {
        unreachable!()
    };
    let mut pixmap = tiny_skia::Pixmap::new(910, 660).unwrap();
    let mut mask = tiny_skia::Mask::new(910, 660).unwrap();
    let vp = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(910, 660), 1.);
    renderer.draw::<&str>(
        &mut pixmap.as_mut(),
        &mut mask,
        &vp,
        &[Rectangle::with_size(size)],
        theme.palette().background,
        &[],
    );
    let mut out = pixmap.data().to_vec();
    for pixel in out.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    ::image::save_buffer(output, &out, 910, 660, ::image::ColorType::Rgba8).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Optional offscreen full viewer controls with a temporary external KPCB fixture."]
fn golden_pcb_viewer_widgets_offscreen() {
    use std::{env, fs, path::PathBuf};
    let fixture = PathBuf::from(env::var_os("NODALAB_PCB3D_ORACLE").unwrap());
    let output = PathBuf::from(env::var_os("NODALAB_PCB3D_EVIDENCE").unwrap());
    let phase = env::var("NODALAB_PCB3D_PHASE").unwrap_or_else(|_| "rust".into());
    let doc: Value =
        serde_json::from_slice(&fs::read(fixture.join("reference-front-back.kpcb")).unwrap())
            .unwrap();
    if let Some(reference) = env::var_os("NODALAB_PCB3D_SILK_ORACLE") {
        let oracle: [[f64; 4]; 2] = serde_json::from_slice(&fs::read(reference).unwrap()).unwrap();
        let viewer = Viewer::new(&doc["board"], None).unwrap();
        for (side, expected) in oracle.into_iter().enumerate() {
            let mut actual = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for &(x, y) in viewer.scene.labels[side].outlines.iter().flatten() {
                actual = [
                    actual[0].min(x),
                    actual[1].min(y),
                    actual[2].max(x),
                    actual[3].max(y),
                ];
            }
            eprintln!("Menlo silk {side}: Rust {actual:?}, Qt {expected:?}");
            // Same macOS face, baselines, nominal height, side and rotation;
            // Qt and Iced may hint/flatten the face differently.
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(a, q)| (a - q).abs() <= 0.18)
            );
        }
    }
    for (name, bg, text) in [("dark", 0x101010, 0xf5f5f5), ("light", 0xffffff, 0x101010)] {
        let theme = Theme::custom(
            format!("PCB reference {name}"),
            iced::theme::Palette {
                background: crate::rgb(if phase.ends_with("before") {
                    0x1d1d1d
                } else {
                    bg
                }),
                text: crate::rgb(if phase.ends_with("before") {
                    0xf5f5f5
                } else {
                    text
                }),
                primary: crate::BLUE,
                success: crate::MINT,
                danger: crate::RED,
            },
        );
        let mut viewer = Viewer::new(&doc["board"], None).unwrap();
        for (side, action) in [
            ("iso", Action::Fit),
            ("front", Action::Front),
            ("back", Action::Back),
        ] {
            viewer.update(action);
            render_viewer(
                &viewer,
                &theme,
                &output.join(format!("{phase}-{name}-{side}.png")),
                None,
            );
        }
    }
}

#[test]
fn pcb3d_canvas_keys_drag_and_wheel_match_qt_without_stealing_pose_input() {
    use canvas::{
        Program,
        event::Status::{Captured, Ignored},
    };
    use iced::keyboard::{
        self, Key, Modifiers,
        key::{Named, NativeCode, Physical},
    };
    let b = Rectangle {
        x: 50.,
        y: 40.,
        width: 640.,
        height: 480.,
    };
    let at = |x, y| mouse::Cursor::Available(Point::new(x, y));
    let mouse = canvas::Event::Mouse;
    let key = |k: Key, mods| {
        canvas::Event::Keyboard(keyboard::Event::KeyPressed {
            key: k.clone(),
            modified_key: k,
            modifiers: mods,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            text: None,
        })
    };
    let mut full = Viewer::new(&fixture(), None).unwrap();
    let mut drag = Drag::default();
    let fire = |view: &mut Viewer, d: &mut Drag, event, cursor| {
        let (status, msg) = Draw(view, Target::Inline).update(d, event, b, cursor);
        if let Some(Msg::Physical(Event::View3d(a))) = msg {
            view.update(a);
        }
        status
    };
    let wheel = |y| {
        mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0., y },
        })
    };
    assert_eq!(
        fire(&mut full, &mut drag, wheel(1.), at(190., 140.)),
        Captured
    );
    assert!((full.cam.zoom - 1.15).abs() < 1e-12);
    assert!(((-180. - full.cam.pan[0]) / full.cam.zoom + 180.).abs() < 1e-10);
    assert_eq!(
        fire(&mut full, &mut drag, wheel(200.), at(190., 140.)),
        Captured
    );
    assert_eq!(full.cam.zoom, 8.);
    assert_eq!(
        fire(&mut full, &mut drag, wheel(-200.), at(190., 140.)),
        Captured
    );
    assert_eq!(full.cam.zoom, 0.35);
    assert_eq!(
        fire(
            &mut full,
            &mut drag,
            key(Key::Character("0".into()), Modifiers::empty()),
            at(190., 140.)
        ),
        Captured
    );
    assert_eq!((full.cam.zoom, full.cam.pan), (1., [0.; 2]));
    let right = || key(Key::Named(Named::ArrowRight), Modifiers::empty());
    assert_eq!(
        fire(&mut full, &mut drag, right(), at(190., 140.)),
        Captured
    );
    assert_eq!(full.cam.yaw, 342.);
    assert_eq!(
        fire(
            &mut full,
            &mut drag,
            key(Key::Character("=".into()), Modifiers::COMMAND),
            at(190., 140.)
        ),
        Ignored
    );
    let mut coupon = Viewer::new(&fixture(), Some(0)).unwrap();
    let mut drag = Drag::default();
    assert_eq!(
        fire(&mut coupon, &mut drag, right(), at(190., 140.)),
        Ignored
    );
    let down = || mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let up = || mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    assert_eq!(
        fire(&mut coupon, &mut drag, down(), at(190., 140.)),
        Captured
    );
    let moved = mouse(mouse::Event::CursorMoved {
        position: Point::new(208., 152.),
    });
    assert_eq!(
        fire(&mut coupon, &mut drag, moved, at(208., 152.)),
        Captured
    );
    assert_eq!(fire(&mut coupon, &mut drag, up(), at(208., 152.)), Captured);
    assert!((coupon.cam.yaw - 344.9).abs() < 1e-10 && (coupon.cam.pitch - 45.6).abs() < 1e-10);
    assert_eq!(fire(&mut coupon, &mut drag, right(), at(1., 1.)), Captured); // focus, not hover
    assert_eq!(fire(&mut coupon, &mut drag, down(), at(1., 1.)), Ignored);
    assert_eq!(
        fire(&mut coupon, &mut drag, right(), at(208., 152.)),
        Ignored
    );
}

#[cfg(target_os = "macos")]
#[test]
fn pcb3d_widget_layout_and_clicks_match_qt_without_mutating_the_board() {
    use crate::physical::Workspace;
    use iced::{Font, Pixels, Size};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::{UserInterface, user_interface::Cache};
    use std::collections::HashMap;
    struct Rects(HashMap<Id, Rectangle>);
    impl Operation for Rects {
        fn container(
            &mut self,
            id: Option<&Id>,
            b: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if let Some(id) = id {
                self.0.insert(id.clone(), b);
            }
            children(self);
        }
    }

    let mut w = Workspace::from_bytes(
        "board.kpcb".into(),
        serde_json::to_vec(&fixture()).unwrap(),
        false,
    )
    .unwrap();
    w.event(Event::Preview3d);
    let before = w.bytes().unwrap();
    let mut renderer = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        Pixels(14.),
    ));
    let size = Size::new(910., 660.);
    for (control, pitch) in [
        ("back", 163.),
        ("front", 17.),
        ("reset", 39.),
        ("close", 0.),
    ] {
        let mut ui = UserInterface::build(w.view(true), size, Cache::new(), &mut renderer);
        let mut widgets = Rects(HashMap::new());
        ui.operate(&renderer, &mut widgets);
        let lookup = |key: &str| widgets.0[&Id::new(key.to_owned())];
        let (front, back, reset, dimensions, viewport, info, close) = (
            lookup("pcb-3d-front"),
            lookup("pcb-3d-back"),
            lookup("pcb-3d-reset"),
            lookup("pcb-3d-dimensions"),
            lookup("pcb-3d-viewport"),
            lookup("pcb-3d-instructions"),
            lookup("pcb-3d-close"),
        );
        assert_eq!(
            viewport,
            Rectangle::new(Point::new(11., 44.), Size::new(888., 551.))
        );
        assert_eq!(front.height, 27.);
        assert!(
            front.x < back.x && back.x < reset.x && reset.x < dimensions.x && dimensions.x > 750.
        );
        assert!(info.y > viewport.y + viewport.height && close.y > info.y && close.x > 825.);
        let events = [
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let mut msgs = Vec::new();
        let _ = ui.update(
            &events,
            mouse::Cursor::Available(lookup(&format!("pcb-3d-{control}")).center()),
            &mut renderer,
            &mut iced_core::clipboard::Null,
            &mut msgs,
        );
        assert_eq!(msgs.len(), 1);
        let Msg::Physical(e) = msgs.pop().unwrap() else {
            panic!("3D button event")
        };
        drop(ui);
        w.event(e);
        if control == "close" {
            assert!(w.viewer_3d.is_none());
        } else {
            assert_eq!(w.viewer_3d.as_ref().unwrap().cam.pitch, pitch);
        }
        assert_eq!(w.bytes().unwrap(), before);
        assert!(!w.dirty());
    }

    // The actual child window content has the same sized viewport and sends
    // only child-scoped messages. The inline editor's event path above stays local.
    let viewer = w.assembly_viewer().unwrap();
    let id = window::Id::unique();
    let mut child = UserInterface::build(
        viewer.view_for_window(true, id),
        size,
        Cache::new(),
        &mut renderer,
    );
    let mut widgets = Rects(HashMap::new());
    child.operate(&renderer, &mut widgets);
    let lookup = |key: &'static str| widgets.0[&Id::new(key)];
    let viewport = lookup("pcb-3d-viewport");
    assert_eq!(
        viewport,
        Rectangle::new(Point::new(11., 44.), Size::new(888., 551.))
    );
    assert!(lookup("pcb-3d-close").x > lookup("pcb-3d-refresh").x);
    let click = [
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let wheel = [iced::Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0., y: 1. },
    })];
    for (widget, events) in [
        ("pcb-3d-front", click.as_slice()),
        ("pcb-3d-back", click.as_slice()),
        ("pcb-3d-reset", click.as_slice()),
        ("pcb-3d-refresh", click.as_slice()),
        ("pcb-3d-close", click.as_slice()),
        ("pcb-3d-viewport", wheel.as_slice()),
    ] {
        let mut messages = Vec::new();
        let _ = child.update(
            events,
            mouse::Cursor::Available(lookup(widget).center()),
            &mut renderer,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        assert_eq!(messages.len(), 1, "{widget}");
        assert!(
            match (widget, messages.pop().unwrap()) {
                ("pcb-3d-front", Msg::Pcb3d(w, Action::Front))
                | ("pcb-3d-back", Msg::Pcb3d(w, Action::Back))
                | ("pcb-3d-reset", Msg::Pcb3d(w, Action::Fit))
                | ("pcb-3d-refresh", Msg::Pcb3dRefresh(w))
                | ("pcb-3d-close", Msg::WindowClose(w)) => w == id,
                ("pcb-3d-viewport", Msg::Pcb3d(w, Action::Zoom(factor, center))) => {
                    w == id && (factor - 1.15).abs() < 1e-10 && center == [0., 0.]
                }
                _ => false,
            },
            "{widget}"
        );
    }
    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let dir = std::path::PathBuf::from(dir);
        for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
            render_viewer(
                &viewer,
                &theme,
                &dir.join(format!("pcb3d-window-{name}.png")),
                Some(id),
            );
        }
    }
}

#[test]
fn assembly_and_isolated_copper_honor_clipping_layers_and_drill_spans() {
    let mut b = json!({
        "outline":[0,0,20,20],
        "stackup":[
            {"name":"F.Cu","thickness":0.035,"material":"Cu"},
            {"name":"Dielectric1","thickness":0.5,"material":"FR4"},
            {"name":"In1.Cu","thickness":0.018,"material":"Cu"},
            {"name":"Dielectric2","thickness":0.5,"material":"FR4"},
            {"name":"B.Cu","thickness":0.035,"material":"Cu"}
        ],
        "zones":[
            {"layer":"F.Cu","net":"A","points":[[1,1],[19,1],[19,19],[1,19]]},
            {"layer":"F.Cu","net":"?","keepout":true,"points":[[7,7],[13,7],[13,13],[7,13]]},
            {"layer":"In1.Cu","net":"B","points":[[1,1],[19,1],[19,5],[5,5],[5,19],[1,19]]},
            {"layer":"B.Cu","net":"C","points":[[7,7],[13,7],[13,13],[7,13]]}],
        "tracks":[{"layer":"In1.Cu","net":"D","width_mm":0.3,"points":[[14,14],[17,17]]}],
        "vias":[{"net":"D","x_mm":17,"y_mm":17,"layers":["F.Cu","In1.Cu"],"diameter_mm":0.8,"drill_mm":0.4}]
    });
    let mut v = Viewer::new(&b, None).unwrap();
    assert_eq!(v.scene.copper_error, None);
    assert_eq!(v.scene.copper.len(), 3);
    let center = |v: &Viewer| {
        let pixels = v.frame_rgba(301, 301);
        let idx = 4 * (301 * 150 + 150);
        <[u8; 3]>::try_from(&pixels[idx..idx + 3]).unwrap()
    };
    v.cam.yaw = 0.;
    v.cam.pitch = 0.;
    let front = v.frame_rgba(301, 301);
    assert_eq!(center(&v), [101, 154, 120]);
    assert!(
        front
            .as_chunks::<4>()
            .0
            .iter()
            .any(|c| c[..3] == [121, 185, 144])
    );
    v.cam.pitch = 180.;
    assert_eq!(center(&v), [142, 166, 208]);
    v.update(Action::Layer(Some(1)));
    assert_eq!(center(&v), [42, 52, 60]);
    assert_eq!(v.displayed().holes.len(), 1);
    assert_eq!(v.displayed().half, 0.009);
    assert!(
        v.frame_rgba(301, 301)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|c| c[..3] == [204, 172, 106])
    );
    b["zones"][2]["points"] = json!([[1, 1], [19, 1], [19, 19], [1, 19]]);
    v.refresh(&b, None).unwrap();
    assert_eq!(center(&v), [204, 172, 106]);
    v.update(Action::Layer(Some(2)));
    assert!(v.displayed().holes.is_empty());
    v.update(Action::Layer(None));
    assert_eq!(center(&v), [142, 166, 208]);
}

#[test]
fn solder_pad_is_visible_over_a_track_endpoint() {
    let b = json!({"outline":[0,0,10,10],"footprints":[{"reference":"R1","side":"F.Cu","x_mm":5,"y_mm":5,
        "pads":[{"pad_type":"smd","layers":["F.Cu"],"width_mm":2,"height_mm":2,"shape":"rect"}]}],
        "tracks":[{"layer":"F.Cu","points":[[2,5],[5,5]],"width_mm":0.4}]});
    let mut v = Viewer::new(&b, None).unwrap();
    v.cam.yaw = 0.;
    v.cam.pitch = 0.;
    let image = v.frame_rgba(201, 201);
    let i = (100 * 201 + 100) * 4;
    assert_eq!(&image[i..i + 3], &[204, 172, 106]);
}

#[test]
fn flex_board_curves_and_returns_to_the_flat_design() {
    let mut b: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../examples/FPC-4.kpcb"
    ))
    .unwrap()["board"]
        .take();
    let mut v = Viewer::new(&b, None).unwrap();
    let mesh = v.scene.folded.as_ref().unwrap();
    assert!(mesh.tris.len() > v.scene.tris.len());
    assert!(mesh.bounds[1][0] < 27. && mesh.bounds[1][2] > 25.);
    let bent = v.frame_rgba(640, 480);
    #[cfg(target_os = "macos")]
    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        render_viewer(
            &v,
            &Theme::Dark,
            &std::path::PathBuf::from(dir).join("fpc-bent.png"),
            Some(window::Id::unique()),
        );
    }
    v.update(Action::ToggleFold);
    let flat = v.frame_rgba(640, 480);
    assert_ne!(bent, flat);
    v.update(Action::ToggleFold);
    assert_eq!(v.frame_rgba(640, 480), bent);
    b["flex"]["zones"][1]["side"] = json!("Bottom");
    v.refresh(&b, None).unwrap();
    assert!(v.scene.folded.as_ref().unwrap().bounds[0][2] < -25.);
    b["flex"]["zones"][1]["angle_deg"] = json!("0");
    v.refresh(&b, None).unwrap();
    assert!(v.scene.folded.is_none());
    assert_eq!(v.frame_rgba(640, 480), flat);
    b["flex"]["zones"][1]
        .as_object_mut()
        .unwrap()
        .remove("angle_deg");
    assert!(Viewer::new(&b, None).unwrap().scene.folded.is_none());
}
#[test]
fn flex_board_keeps_step_solids_rigid() {
    let mut b = fixture();
    b["flex"] = json!({"finished_mm":"2","zones":[{"kind":"Bend","side":"Top","x_mm":"0","y_mm":"4","w_mm":"20","h_mm":"5","size_mm":"2","angle_deg":"90"}]});
    let v = Viewer::new(&b, None).unwrap();
    let m = v.scene.folded.as_ref().unwrap();
    let [a, b, c] = m
        .tris
        .iter()
        .find(|t| t.c[0] > 150 && t.c[1] < 50)
        .unwrap()
        .p;
    let dist = |p: [f64; 3], q: [f64; 3]| (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]);
    assert!((dist(a, b) - 6.).abs() < 1e-9);
    assert!((dist(a, c) - 3_f64.hypot(6.)).abs() < 1e-9);
    assert!(m.apertures.len() >= 48);
}
