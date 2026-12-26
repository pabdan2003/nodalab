//! Verify both the solved values and the actual pixels of a Bode dialog.
use super::*;
use iced::futures;
use iced_core::{Font, Pixels, Size};
use iced_runtime::{UserInterface, user_interface::Cache};

use std::path::PathBuf;

use iced_wgpu::wgpu as gpu;
struct Metal {
    device: gpu::Device,
    queue: gpu::Queue,
    engine: iced_wgpu::Engine,
}
thread_local! { static METAL:std::cell::RefCell<Option<Metal>>=const{std::cell::RefCell::new(None)}; }
const TEXTURE_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;
impl Metal {
    fn init() -> Self {
        let instance = gpu::Instance::new(gpu::InstanceDescriptor {
            backends: gpu::Backends::METAL,
            ..Default::default()
        });
        let adapter = futures::executor::block_on(
            instance.request_adapter(&gpu::RequestAdapterOptions::default()),
        )
        .unwrap();
        println!("No-window adapter: {:?}", adapter.get_info());
        assert_eq!(adapter.get_info().backend, gpu::Backend::Metal);
        let (device, queue) = futures::executor::block_on(adapter.request_device(
            &gpu::DeviceDescriptor {
                label: None,
                required_features: gpu::Features::empty(),
                required_limits: gpu::Limits::default(),
            },
            None,
        ))
        .unwrap();
        let engine = iced_wgpu::Engine::new(
            &adapter,
            &device,
            &queue,
            TEXTURE_FORMAT,
            Some(iced_wgpu::graphics::Antialiasing::MSAAx4),
        );
        Self {
            device,
            queue,
            engine,
        }
    }
    fn png(&mut self, path: PathBuf, r: &mut iced_wgpu::Renderer, size: Size, bg: Color) {
        let w = size.width as u32;
        let h = size.height as u32;
        let vp = iced_wgpu::graphics::Viewport::with_physical_size(Size::new(w, h), 1.);
        let extent = gpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: TEXTURE_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        r.present::<&str>(
            &mut self.engine,
            &self.device,
            &self.queue,
            &mut encoder,
            Some(bg),
            TEXTURE_FORMAT,
            &view,
            &vp,
            &[],
        );
        let stride =
            (w * 4).div_ceil(gpu::COPY_BYTES_PER_ROW_ALIGNMENT) * gpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&gpu::BufferDescriptor {
            label: None,
            size: u64::from(stride * h),
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            gpu::ImageCopyBuffer {
                buffer: &buffer,
                layout: gpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            extent,
        );
        let index = self.engine.submit(&self.queue, encoder);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(gpu::MapMode::Read, move |result| {
            tx.send(result).unwrap();
        });
        self.device
            .poll(gpu::Maintain::WaitForSubmissionIndex(index));
        rx.recv().unwrap().unwrap();
        let bounds = slice.get_mapped_range();
        let rgba = bounds
            .chunks_exact(stride as usize)
            .flat_map(|row| row[..(w * 4) as usize].iter().copied())
            .collect::<Vec<_>>();
        image::save_buffer(path, &rgba, w, h, image::ColorType::Rgba8).unwrap();
    }
}

fn renderer(metal: bool) -> Renderer {
    let font = Font::with_name("Helvetica Neue");
    if metal {
        return METAL.with_borrow_mut(|slot| {
            let m = slot.get_or_insert_with(Metal::init);
            Renderer::Primary(iced_wgpu::Renderer::new(
                &m.device,
                &m.engine,
                font,
                Pixels(14.),
            ))
        });
    }
    Renderer::Secondary(iced_tiny_skia::Renderer::new(font, Pixels(14.)))
}

fn save_png(path: PathBuf, r: &mut Renderer, size: Size, bg: Color) {
    if let Renderer::Primary(r) = r {
        METAL.with_borrow_mut(|m| m.as_mut().unwrap().png(path, r, size, bg));
        return;
    }
    let Renderer::Secondary(r) = r else {
        unreachable!()
    };
    let w = size.width as u32;
    let h = size.height as u32;
    let mut pixels = tiny_skia::Pixmap::new(w, h).unwrap();
    let mut mask = tiny_skia::Mask::new(w, h).unwrap();
    let vp = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(w, h), 1.);
    r.draw::<&str>(
        &mut pixels.as_mut(),
        &mut mask,
        &vp,
        &[Rectangle::with_size(size)],
        bg,
        &[],
    );
    // Iced Tiny-Skia draws to the BGRA CPU display buffer. Decode to RGBA
    // just like its compositor does for screenshots.
    let mut rgba = pixels.data().to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image::save_buffer(path, &rgba, w, h, image::ColorType::Rgba8).unwrap();
}

fn paint(a: &App, id: window::Id, r: &mut Renderer, size: Size, file: &std::path::Path) {
    let theme = a.window_theme(id);
    let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), r);
    ui.draw(
        r,
        &theme,
        &iced_core::renderer::Style {
            text_color: theme.palette().text,
        },
        mouse::Cursor::Available(Point::new(400., 125.)),
    );
    save_png(file.to_owned(), r, size, theme.palette().background);
}
fn edit(a: &mut App, key: &'static str, s: &str) {
    let _ = a.update(Msg::Dialog(Event::Edit(key, s.into())));
}

#[test]
fn bode_curves_cpu() {
    check_bode(false)
}
#[test]
#[ignore = "Requires a macOS Metal GPU"]
fn bode_curves_metal() {
    check_bode(true)
}

fn check_bode(metal: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let o = tmp.path();
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task};

    let mut a = App::new();
    a.english = false;
    let fixture = json!({"components":[
       {"type":"VAC","name":"V1","value":1.,"frequency":60.,"node1":"0","node2":"IN","x":-320,"y":0},
       {"type":"R","name":"R1","value":1000.,"node1":"IN","node2":"OUT","x":0,"y":0},
       {"type":"C","name":"C1","value":159.15494309189532e-9,"node1":"OUT","node2":"0","x":320,"y":0}
    ],"wires":[]});
    a.load(fixture, "isolated Bode test".into());
    let old = a.doc.clone();
    let _ = a.update(Msg::Show(Kind::Bode));
    let id = a.dialog.as_ref().unwrap().id;
    let bound = Size::new(1040., 740.);
    let mut r = renderer(metal);
    let mut sweeps = vec![];
    for (file, out, reference) in [("normal", "OUT", "0"), ("inverted", "0", "OUT")] {
        edit(&mut a, "source", "V1");
        edit(&mut a, "node", out);
        edit(&mut a, "ref", reference);
        edit(&mut a, "start", "10");
        edit(&mut a, "stop", "100000");
        edit(&mut a, "count", "101");
        let mut run =
            task::into_stream(a.update(Msg::Dialog(Event::Accept))).expect("Bode real action");
        let msg = futures::executor::block_on(run.next()).unwrap();
        let Action::Output(done @ Msg::Dialog(Event::Done(..))) = msg else {
            panic!("expected actual sweep result")
        };
        let _ = a.update(done);
        let sweep = a
            .dialog
            .as_ref()
            .unwrap()
            .sweep
            .as_ref()
            .expect("Bode ran successfully")
            .clone();
        assert_eq!(sweep.points.len(), 101);
        let mid = sweep.points[50];
        assert!((mid[0] - 1000.).abs() < 1e-6);
        assert!((mid[1] + 3.01029995664).abs() < 1e-5);
        assert!((sweep.cutoff.unwrap() - 1000.).abs() < 30.);
        paint(
            &a,
            id,
            &mut r,
            bound,
            &o.join(format!("bode-rc-{file}.png")),
        );
        let path = o.join(format!("bode-rc-{file}.png"));
        let image = image::open(&path).unwrap().to_rgb8();
        if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
            let backend = if metal { "metal" } else { "cpu" };
            std::fs::copy(
                path,
                PathBuf::from(dir).join(format!("bode-{backend}-{file}.png")),
            )
            .unwrap();
        }
        // Find both chart bodies in the right-hand gutter, where no curve
        // or text appears. Toolbar wrapping and label rows move these bands.
        let [r, g, b] = [BODY.r, BODY.g, BODY.b].map(|v| (255. * v).round() as u8);
        let mut runs = Vec::new();
        let mut from = None;
        let x = image.width() - 17;
        for y in 0..=image.height() {
            if y < image.height() && image.get_pixel(x, y).0 == [r, g, b] {
                from.get_or_insert(y);
            } else if let Some(start) = from.take()
                && y - start > 100
            {
                runs.push((start, y));
            }
        }
        assert_eq!(runs.len(), 2, "actual chart regions: {runs:?}");
        // Require a bright curve along each independent graph, excluding
        // tick labels and gaps. Also demand a sloped center, not just the
        // fixed crosshair or an apparently complete horizontal guide.
        for (top, bottom) in runs {
            let start = top + 12;
            let stop = bottom - 32;
            let bright = |x, y| image.get_pixel(x, y)[0] > 175;
            let count = (450..1000)
                .filter(|&x| (start..stop).any(|y| bright(x, y)))
                .count();
            assert!(
                count > 490,
                "Missing trace: only {count} columns in {file} at y={top}…{bottom}"
            );
            let ys = |x| (start..stop).filter(|&y| bright(x, y)).collect::<Vec<_>>();
            let (center, last) = (ys(720), ys(900));
            assert!(
                center
                    .iter()
                    .any(|a| last.iter().any(|b| a.abs_diff(*b) > 8)),
                "Expected RC slope near the middle of the {file} chart at y={top}"
            );
        }
        sweeps.push(sweep);
    }
    for (x, y) in sweeps[0].points.iter().zip(&sweeps[1].points) {
        assert!((x[1] - y[1]).abs() < 1e-8);
        let diff = (x[2] - y[2]).abs().rem_euclid(360.);
        assert!((diff - 180.).abs() < 1e-8);
    }
    assert_eq!(a.doc, old);
    assert!(
        a.report.is_none(),
        "Bode must not overwrite the live report"
    );
}

#[test]
fn touch_schematic_expands_canvas_and_restores_inspector_offscreen() {
    use iced_core::widget::{Id, Operation};

    struct FindDrawing(Option<Rectangle>);
    impl Operation for FindDrawing {
        fn container(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new("drawing")) {
                self.0 = Some(bounds);
            }
            children(self);
        }
    }

    let mut a = App::new();
    let fixture =
        document::parse(include_bytes!("../../../examples/sheets-net-labels.csin")).unwrap();
    a.load(fixture, "sheets-net-labels.csin".into());
    let id = window::Id::unique();
    a.main_window = Some(id);
    let size = Size::new(1100., 700.);
    let mut renderer = renderer(false);
    let mut bounds = |a: &App| {
        let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), &mut renderer);
        let mut drawing = FindDrawing(None);
        ui.operate(&renderer, &mut drawing);
        drawing.0.expect("schematic canvas")
    };
    let normal = bounds(&a);
    a.set_touch_mode(true, None);
    a.touch_inspector = false;
    let expanded = bounds(&a);
    assert_eq!(expanded.width, normal.width + 279.);
    assert!(expanded.y < normal.y, "desktop toolbar remains visible");
    let _ = a.update(Msg::TouchInspector);
    assert_eq!(bounds(&a).width, normal.width);
    let _ = a.update(Msg::TouchInspector);
    assert_eq!(bounds(&a).width, expanded.width);

    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let path = PathBuf::from(dir);
        paint(
            &a,
            id,
            &mut renderer,
            size,
            &path.join("schematic-touch.png"),
        );
        a.set_touch_mode(false, None);
        paint(
            &a,
            id,
            &mut renderer,
            size,
            &path.join("schematic-desktop.png"),
        );
    }
}

// Drive the real main window and hit the same tab buttons as a user, without
// creating any OS windows or automatically answering a discard prompt.
#[test]
fn workspace_tabs_click_through_main_window() {
    use crate::workspaces::Kind::{Pcb, Schematic, Silicon};
    use iced_core::widget::{Id, Operation};

    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            b: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0)) {
                assert!(self.1.replace(b).is_none(), "duplicate tab {}", self.0);
            }
            children(self);
        }
    }

    let mut a = App::new();
    let id = window::Id::unique();
    a.main_window = Some(id);
    a.english = false;
    let size = Size::new(1024., 700.);
    let mut renderer = renderer(false);
    let inspect = |a: &App, r: &mut Renderer, target, click| {
        let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), r);
        let mut find = Find(target, None);
        ui.operate(r, &mut find);
        let mut msgs = Vec::new();
        if click {
            let rect = find.1.unwrap_or_else(|| panic!("missing {target}"));
            assert!(rect.width > 12. && rect.height > 12.);
            let at = mouse::Cursor::Available(rect.center());
            let events = [
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ];
            let _ = ui.update(&events, at, r, &mut iced_core::clipboard::Null, &mut msgs);
            assert_eq!(msgs.len(), 1, "{target}: {msgs:?}");
        }
        (find.1, msgs.pop())
    };
    let click = |a: &mut App, r: &mut Renderer, target| {
        let (_, msg) = inspect(a, r, target, true);
        let _ = a.update(msg.unwrap());
    };
    let bounds = |a: &App, r: &mut Renderer, target| inspect(a, r, target, false).0;
    assert!(
        bounds(&a, &mut renderer, "workspace-schematic").is_none(),
        "Home is not an editor"
    );
    a.load(
        document::parse(include_bytes!("../../../examples/sheets-net-labels.csin")).unwrap(),
        "tab test".into(),
    );
    let active = a.doc.clone();
    assert!(bounds(&a, &mut renderer, "shelf-panel").is_some());
    click(&mut a, &mut renderer, "shelf-fold");
    assert!(bounds(&a, &mut renderer, "shelf-panel").is_none());
    click(&mut a, &mut renderer, "shelf-find");
    assert!(bounds(&a, &mut renderer, "shelf-panel").is_some());
    for (tab, expected) in [("shelf-instruments", "FGEN"), ("shelf-reference", "GND")] {
        click(&mut a, &mut renderer, tab);
        click(&mut a, &mut renderer, "shelf-first");
        assert_eq!(kind(&a.shelf.template), expected);
        let _ = a.update(Msg::Dismiss);
    }
    click(&mut a, &mut renderer, "shelf-probes");
    click(&mut a, &mut renderer, "shelf-sheet");
    click(&mut a, &mut renderer, "shelf-first");
    assert!(a.tool == Tool::Repeat);
    let _ = a.update(Msg::Dismiss);
    let run = bounds(&a, &mut renderer, "schematic-simulate").unwrap();
    assert!(run.x > size.width - 160.);
    click(&mut a, &mut renderer, "schematic-3d");
    assert!(a.bench.is_some());
    assert_eq!(
        bounds(&a, &mut renderer, "schematic-simulate").unwrap(),
        run
    );
    click(&mut a, &mut renderer, "schematic-2d");
    assert!(a.bench.is_none());
    assert!(Arc::ptr_eq(&active, &a.doc));
    a.idx = 1;
    let doc = a.doc.clone();
    let sheets = a.sheet_count();
    assert!(sheets >= 2);
    assert!(bounds(&a, &mut renderer, "workspace-pcb").is_none());
    let _ = a.update(Msg::Pcb); // Cmd+Shift+P / the native menu
    assert_eq!(a.active_workspace(), Some(Pcb));
    let _ = a.update(Msg::NewMask);
    assert_eq!(a.active_workspace(), Some(Silicon));
    let _ = a.update(Msg::NewMask);
    assert_eq!(a.workspace_tabs(), &[Schematic, Pcb, Silicon]);
    use iced_core::text::{self, Paragraph};
    type Glyphs = <Renderer as text::Renderer>::Paragraph;
    let natural_width = |label: &str| {
        Glyphs::with_text(text::Text {
            content: label,
            bounds: Size::new(1024., 100.),
            size: Pixels(13.),
            line_height: text::LineHeight::default(),
            font: crate::ui::bold(),
            horizontal_alignment: iced::alignment::Horizontal::Left,
            vertical_alignment: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        })
        .min_width()
    };
    for theme in ["dark", "light"] {
        let _ = a.preference_event(preferences::Event::Theme(theme.into()));
        for english in [false, true] {
            a.english = english;
            let mut previous_positions = None;
            for (target, kind) in [
                ("workspace-schematic", Schematic),
                ("workspace-pcb", Pcb),
                ("workspace-silicon", Silicon),
            ] {
                click(&mut a, &mut renderer, target);
                assert_eq!(a.active_workspace(), Some(kind));
                assert_eq!((a.sheet_count(), a.idx), (sheets, 1));
                assert_eq!(a.doc, doc);
                let positions = ["workspace-schematic", "workspace-pcb", "workspace-silicon"]
                    .map(|key| bounds(&a, &mut renderer, key).unwrap());
                if let Some(previous) = previous_positions.replace(positions) {
                    assert_eq!(positions, previous, "the tabs must stay in place");
                }
                assert!(
                    positions
                        .windows(2)
                        .all(|s| s[0].x + s[0].width < s[1].x && s[0].y == s[1].y)
                );
                let labels = [
                    a.tr("Schematic", "Esquemático"),
                    "PCB",
                    a.tr("Microelectronics", "Microelectrónica"),
                ];
                for (position, label) in positions.into_iter().zip(labels) {
                    assert!(
                        position.width + 0.01 >= natural_width(label) + 18.,
                        "tab must fit all of {label} plus both 9px pads: {position:?}",
                    );
                }
                let drawing = bounds(&a, &mut renderer, "drawing").unwrap();
                assert!(drawing.y > positions[0].y + positions[0].height);
                if let Some(w) = &a.physical {
                    let toolbar = bounds(&a, &mut renderer, "physical-toolbar").unwrap();
                    assert_eq!(drawing.y, toolbar.y + toolbar.height, "no pseudo-tab row");
                    assert!(a.title(id).contains(&w.title));
                }
                if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
                    let language = if english { "en" } else { "es" };
                    let filename = if theme == "dark" && !english {
                        format!("tabs-{target}.png")
                    } else {
                        format!("tabs-{target}-{language}-{theme}.png")
                    };
                    paint(
                        &a,
                        id,
                        &mut renderer,
                        size,
                        &PathBuf::from(dir).join(filename),
                    );
                }
            }
        }
    }
    // Close an unmodified, inactive workspace. Do not touch the active one.
    click(&mut a, &mut renderer, "close-pcb");
    assert_eq!(a.active_workspace(), Some(Silicon));
    assert!(bounds(&a, &mut renderer, "workspace-pcb").is_none());
    click(&mut a, &mut renderer, "workspace-schematic");
    let _ = a.update(Msg::BuildPcb);
    assert!(a.pcb_setup.is_some());
    click(&mut a, &mut renderer, "workspace-silicon");
    click(&mut a, &mut renderer, "workspace-pcb");
    assert!(
        a.pcb_setup.is_some(),
        "PCB tab must return to footprint assignment"
    );
    assert_eq!(a.doc, doc);
}

#[test]
#[ignore = "Requires a macOS Metal GPU and the PCB reference board"]
fn pcb_assembly_and_copper_metal() {
    use crate::physical::{AssemblyViewer, View3dAction};
    let dir = PathBuf::from(std::env::var_os("NODALAB_PCB3D_ORACLE").unwrap());
    let out = PathBuf::from(std::env::var_os("NODALAB_PCB3D_EVIDENCE").unwrap());
    let mut doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("reference-front-back.kpcb")).unwrap())
            .unwrap();
    let b = &mut doc["board"];
    for layer in b["layers"].as_array_mut().unwrap() {
        if layer["name"] == "F.Mask" {
            layer["color"] = serde_json::json!("#659a78");
        }
    }
    b["zones"] = serde_json::json!([
        {"layer":"F.Cu","net":"GND","points":[[1,1],[55,1],[55,37],[1,37]]},
        {"layer":"F.Cu","keepout":true,"net":"?","points":[[3,3],[9,3],[9,7],[3,7]]}
    ]);
    let mut v = AssemblyViewer::new(b, None).unwrap();
    let size = Size::new(1080., 760.);
    let theme = iced::Theme::Dark;
    let mut r = renderer(true);
    for (name, action) in [
        ("assembly", View3dAction::Fit),
        ("copper", View3dAction::Layer(Some(0))),
    ] {
        v.update(action);
        let mut ui = UserInterface::build(v.view(false), size, Cache::new(), &mut r);
        ui.draw(
            &mut r,
            &theme,
            &iced_core::renderer::Style {
                text_color: theme.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
        let path = out.join(format!("pcb-{name}-metal.png"));
        save_png(path.clone(), &mut r, size, theme.palette().background);
        let img = image::open(path).unwrap().to_rgb8();
        let color = if name == "copper" {
            [204, 172, 106]
        } else {
            [121, 185, 144]
        };
        assert!(
            img.pixels()
                .filter(|p| p.0.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 4))
                .count()
                > 20000,
            "{name}"
        );
    }
}

#[test]
#[ignore = "Requires a macOS Metal GPU"]
fn cmos_preview_metal() {
    use crate::physical::{Event, PexAction, Workspace};
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task};
    let mut w = Workspace::new_mask().unwrap();
    w.event(Event::Pex(PexAction::Load(true)));
    let mut run = task::into_stream(w.run_pex()).unwrap();
    let Some(Action::Output(Msg::Physical(e))) = futures::executor::block_on(run.next()) else {
        panic!("No PEX result")
    };
    w.event(e);
    let size = Size::new(1000., 650.);
    let theme = iced::Theme::Dark;
    let mut r = renderer(true);
    let mut ui = UserInterface::build(w.view(false), size, Cache::new(), &mut r);
    ui.draw(
        &mut r,
        &theme,
        &iced_core::renderer::Style {
            text_color: theme.palette().text,
        },
        mouse::Cursor::Unavailable,
    );
    let out = std::env::var_os("NODALAB_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = out.join("cmos-metal.png");
    save_png(path.clone(), &mut r, size, theme.palette().background);
    let img = image::open(path).unwrap().to_rgb8();
    for color in [[84, 181, 255], [255, 172, 85]] {
        assert!(
            img.enumerate_pixels()
                .filter(|(x, y, p)| *x > 350
                    && *y > 180
                    && p.0.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 15))
                .count()
                > 500
        );
    }
}

#[test]
#[ignore = "Requires macOS Metal and the external SG13G2 DRC tools"]
fn mask38_diagnostics_metal() {
    use crate::physical::{Event, VerifyAction, Workspace};
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task};
    let out = PathBuf::from(std::env::var_os("NODALAB_TEST_OUTPUT").unwrap());
    let mut w = Workspace::open(std::path::Path::new(
        "../examples/asic/mask-inverter/INV.gds",
    ))
    .unwrap();
    w.event(Event::Check);
    let mut r = renderer(true);
    let mut run = task::into_stream(w.verify_task("drc")).unwrap();
    let Some(Action::Output(Msg::Physical(e))) = futures::executor::block_on(run.next()) else {
        panic!()
    };
    w.event(e);
    w.event(Event::Verify(VerifyAction::Select(2)));
    for file in ["drc", "density", "reference", "geometry", "cells"] {
        match file {
            "density" => w.event(Event::Verify(VerifyAction::Select(5))),
            "cells" => w.event(Event::MaskEdit(crate::physical::MaskAction::SelectAll)),
            "reference" => {
                w.event(Event::Verify(VerifyAction::Reference));
                w.event(Event::Verify(VerifyAction::Template));
            }
            "geometry" => {
                w.event(Event::Verify(VerifyAction::Cancel));
                w.event(Event::Mode(crate::physical::Mode::Inspect));
                w.event(Event::Fit);
            }
            _ => (),
        }
        let size = Size::new(1160., 780.);
        let theme = if file == "density" {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        };
        let mut ui = UserInterface::build(w.view(false), size, Cache::new(), &mut r);
        ui.draw(
            &mut r,
            &theme,
            &iced_core::renderer::Style {
                text_color: theme.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
        let path = out.join(format!("mask-{file}-metal.png"));
        save_png(path.clone(), &mut r, size, theme.palette().background);
        if file == "drc" {
            let img = image::open(path).unwrap().to_rgb8();
            assert!(
                img.pixels()
                    .filter(|p| p.0.iter().zip([87, 31, 42]).all(|(a, b)| a.abs_diff(b) < 5))
                    .count()
                    > 2000
            );
        }
    }
}

#[test]
#[ignore = "Requires macOS Metal"]
fn mask39_exchange_and_rtl_metal() {
    use crate::physical::{Event as E, MaskAction, Workspace, eda};
    use iced::futures::StreamExt;
    use iced_runtime::{Action, task};
    let out = PathBuf::from(std::env::var_os("NODALAB_TEST_OUTPUT").unwrap());
    let mut a = App::new();
    a.english = false;
    let root = PathBuf::from("../examples/rtl-cosimulation");
    let doc = crate::document::parse(&std::fs::read(root.join("register.csin")).unwrap()).unwrap();
    a.load(doc, "register.csin".into());
    let mut w = Workspace::open(std::path::Path::new(
        "../examples/asic/mask-inverter/INV.gds",
    ))
    .unwrap();
    w.event(E::Fit);
    w.event(E::MaskEdit(MaskAction::SelectAll));
    let mut r = renderer(true);
    for name in ["selection", "hierarchy"] {
        if name == "hierarchy" {
            let _ = w.eda_event(eda::Action::Open);
            let mut run = task::into_stream(w.eda_event(eda::Action::Current)).unwrap();
            while let Some(Action::Output(Msg::Physical(E::Eda(e)))) =
                futures::executor::block_on(run.next())
            {
                let _ = w.eda_event(e);
            }
        }
        let size = Size::new(1100., 720.);
        let theme = a.window_theme(a.main_window.unwrap_or_else(window::Id::unique));
        let mut ui = UserInterface::build(
            w.view_with_pcb_side(false, Some(a.appearance.scheme())),
            size,
            Cache::new(),
            &mut r,
        );
        ui.draw(
            &mut r,
            &theme,
            &iced_core::renderer::Style {
                text_color: theme.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
        save_png(
            out.join(format!("mask-{name}-metal.png")),
            &mut r,
            size,
            theme.palette().background,
        );
    }
    a.replace_physical(w);
    let _ = a.update(Msg::Show(Kind::Rtl));
    assert!(a.physical.is_none());
    let d = a.dialog.as_mut().unwrap();
    let id = d.id;
    d.load_rtl(&root.join("schematic-rtl.json"), false).unwrap();
    for bit in [0, 1, 1, 0, 1] {
        let mut sheet = sheet(&a.doc, 0).clone();
        sheet["components"][0]["value"] = json!(bit);
        d.rtl.as_mut().unwrap().step(&sheet).unwrap();
    }
    paint(
        &a,
        id,
        &mut r,
        Size::new(660., 470.),
        &out.join("mask-rtl-metal.png"),
    );
}

#[test]
#[ignore = "Requires Metal and a screenshot directory"]
fn mask40_window_and_toolbar() {
    let out = PathBuf::from(std::env::var_os("NODALAB_TEST_OUTPUT").unwrap());
    let mut a = App::new();
    a.replace_physical(
        crate::physical::Workspace::open(std::path::Path::new(
            "../examples/asic/mask-inverter/INV.gds",
        ))
        .unwrap(),
    );
    let main = window::Id::unique();
    a.main_window = Some(main);
    let mut r = renderer(true);
    for (en, lang) in [(true, "en"), (false, "es")] {
        a.english = en;
        for (name, size) in [
            ("mask", Size::new(1253., 805.)),
            ("mos", Size::new(384., 316.)),
        ] {
            let id = if name == "mask" {
                main
            } else {
                let _ = a.update(Msg::Show(Kind::Mos));
                a.dialog.as_ref().unwrap().id
            };
            let theme = a.window_theme(id);
            let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), &mut r);
            ui.draw(
                &mut r,
                &theme,
                &iced_core::renderer::Style {
                    text_color: theme.palette().text,
                },
                mouse::Cursor::Unavailable,
            );
            save_png(
                out.join(format!("{name}40-{lang}.png")),
                &mut r,
                size,
                theme.palette().background,
            );
        }
        let _ = a.update(Msg::Dismiss);
    }
}

#[test]
fn probe_plot_render() {
    let mut a = crate::probe_plot::example();
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("NODALAB_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().to_owned());
    let id = window::Id::unique();
    a.main_window = Some(id);
    let mut r = renderer(false);
    for (w, h, expanded, file) in [
        (1220, 800, false, "probe-plot.png"),
        (960, 675, false, "probe-compact.png"),
        (1120, 740, true, "probe-expanded.png"),
    ] {
        a.probe_plot.expanded = expanded;
        let path = dir.join(file);
        paint(&a, id, &mut r, Size::new(w as f32, h as f32), &path);
        let img = image::open(path).unwrap().into_rgb8();
        for (i, m) in crate::probes::markers(a.sheet()).enumerate() {
            let color = crate::probe_plot::trace_color(i, m.quantity).into_rgba8();
            let count = img
                .enumerate_pixels()
                .filter(|(x, y, p)| {
                    *x > 370
                        && *y > if expanded { 120 } else { h / 2 + 60 }
                        && p.0.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 20)
                })
                .count();
            assert!(count > 150, "{file} trace {i}: {count} pixels");
        }
    }
}

#[test]
fn breadboard_render() {
    let mut a = crate::breadboard::example();
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("NODALAB_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().to_owned());
    let id = window::Id::unique();
    a.main_window = Some(id);
    let mut r = renderer(false);
    let path = dir.join("breadboard.png");
    paint(&a, id, &mut r, Size::new(1140., 720.), &path);
    let img = image::open(path).unwrap().into_rgb8();
    assert!(img.pixels().filter(|p| p.0 == [235, 236, 230]).count() > 30000);
    let mut rc = crate::probe_plot::example();
    rc.main_window = Some(id);
    let _ = rc.update(Msg::Breadboard(crate::breadboard::Action::Open));
    assert!(rc.bench.is_some() && rc.probe_plot.open && rc.report.is_some());
    paint(
        &rc,
        id,
        &mut r,
        Size::new(1360., 920.),
        &dir.join("breadboard-plot.png"),
    );
    let _ = a.update(Msg::Shelf(crate::ui::shelf::Action::Query(
        "capacitor".into(),
    )));
    paint(
        &a,
        id,
        &mut r,
        Size::new(1140., 720.),
        &dir.join("shelf-search.png"),
    );
    // Check both capacitor plates within the preview, excluding text and pins.
    let preview = image::open(dir.join("shelf-search.png")).unwrap().to_rgb8();
    let background = preview.get_pixel(80, 150);
    for xs in [126..136, 142..152] {
        let columns = xs.map(|x| {
            (149..172)
                .filter(|&y| preview.get_pixel(x, y) != background)
                .count()
        });
        assert!(columns.max().unwrap() >= 18, "missing capacitor plate");
    }
}

#[test]
fn breadboard_multiple_banks_render() {
    use crate::breadboard::Action;
    let mut a = crate::breadboard::example();
    let id = window::Id::unique();
    a.main_window = Some(id);
    let _ = a.preference_event(preferences::Event::Theme("dark".into()));
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("NODALAB_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().into());
    let mut r = renderer(false);
    let size = Size::new(1640., 860.);
    let _ = a.update(Msg::Breadboard(Action::Resize(1, 30)));
    let _ = a.update(Msg::Tool(Tool::Place("C")));
    for h in [34 * 14 + 4, 26 * 14, 34 * 14 + 3, 27 * 14 + 1, 36 * 14 + 3] {
        let _ = a.update(Msg::Breadboard(Action::Hit(h)));
    }
    assert_eq!(a.sheet()["breadboard"]["sizes"], json!([30, 30]));
    assert_eq!(
        a.sheet()["breadboard"]["jumpers"].as_array().unwrap().len(),
        5
    );
    let path = dir.join("breadboard-multi.png");
    paint(&a, id, &mut r, size, &path);
    let img = image::open(path).unwrap().to_rgb8();
    for range in [520..750, 1120..1360] {
        assert!(
            range
                .flat_map(|x| (250..610).map(move |y| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y).0 == [235, 236, 230])
                .count()
                > 12000
        );
    }
}

#[test]
fn breadboard_theme_and_step_pixels() {
    let mut a = App::new();
    a.load(
        document::parse(include_bytes!("../../../examples/555-astable.csin")).unwrap(),
        "555-astable.csin".into(),
    );
    let id = window::Id::unique();
    a.main_window = Some(id);
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("NODALAB_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().into());
    let _ = a.preference_event(preferences::Event::Theme("light".into()));
    let mut r = renderer(false);
    let size = Size::new(1259., 817.);
    let _ = a.update(Msg::Shelf(crate::ui::shelf::Action::Page(
        crate::ui::shelf::Page::Catalog,
    )));
    paint(&a, id, &mut r, size, &dir.join("555-catalog.png"));
    let _ = a.update(Msg::Breadboard(crate::breadboard::Action::Open));
    let _ = a.update(Msg::Shelf(crate::ui::shelf::Action::Page(
        crate::ui::shelf::Page::Instruments,
    )));
    let file = dir.join("555-light.png");
    paint(&a, id, &mut r, size, &file);
    let img = image::open(file).unwrap().to_rgba8();
    assert_eq!(
        img.get_pixel(275, 150).0,
        a.appearance.scheme().color("bg").into_rgba8()
    );
    let i = parts(a.sheet())
        .iter()
        .position(|c| kind(c) == "R")
        .unwrap();
    a.edit()["components"][i]["model_3d"] = json!({"name":"triangle.step","vertices":[[-4.,-2.,1.],[4.,-2.,1.],[0.,2.,1.]],"faces":[[0,1,2]],"colors":[[243,0,231]]});
    a.reload_bread_models();
    let file = dir.join("step-pixels.png");
    paint(&a, id, &mut r, size, &file);
    let img = image::open(file).unwrap().to_rgb8();
    assert!(
        img.pixels()
            .filter(|p| p[0] > 190 && p[1] < 5 && p[2] > 175)
            .count()
            > 100
    );
}

#[test]
fn breadboard_linked_step_project() {
    let Some(path) = std::env::var_os("NODALAB_QA_BREADBOARD_PCB").map(PathBuf::from) else {
        return;
    };
    let source = PathBuf::from(std::env::var_os("NODALAB_QA_BREADBOARD_SOURCE").unwrap());
    let mut a = App::new();
    a.load(
        document::parse(&std::fs::read(&source).unwrap()).unwrap(),
        source.file_name().unwrap().to_string_lossy().into_owned(),
    );
    let id = window::Id::unique();
    a.main_window = Some(id);
    let _ = a.update(Msg::Breadboard(crate::breadboard::Action::Open));
    assert!(a.bench.is_some(), "{}", a.notice);
    a.replace_physical(crate::physical::Workspace::open(&path).unwrap());
    a.select_workspace(crate::workspaces::Kind::Schematic);
    let bench = a.bench.as_ref().unwrap();
    let count = bench.step_count();
    assert!(count > 0);
    println!("{count} STEP");
    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        paint(
            &a,
            id,
            &mut renderer(false),
            Size::new(1520., 860.),
            &PathBuf::from(dir).join("linked-steps.png"),
        );
    }
}
