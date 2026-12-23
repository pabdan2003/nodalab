// SPDX-License-Identifier: MIT
//! PCB color overrides use the portable Qt KPCB layer schema, not app preferences.
mod wheel;
use super::sidebar::field_style;
use super::*;
use iced::widget::{button, column, container, row, slider, text, text_input};
use wheel::Hsv;

const DEFAULT_LAYERS: [(&str, &str, [u8; 3]); 7] = [
    ("F.Cu", "copper", [237, 105, 99]),
    ("B.Cu", "copper", [99, 159, 245]),
    ("F.SilkS", "silkscreen", [233, 238, 230]),
    ("B.SilkS", "silkscreen", [173, 189, 211]),
    ("F.Mask", "mask", [101, 154, 120]),
    ("B.Mask", "mask", [118, 138, 173]),
    ("Edge.Cuts", "edge", [231, 205, 130]),
];
const MASK_HIDDEN: Color = rgb(0x33332e);

#[derive(Clone, Debug)]
pub enum Action {
    Pick(String),
    Input(String),
    Wheel(f32, f32, bool),
    Brightness(u8),
    Release,
    Close,
}
pub(super) struct Draft {
    layer: String,
    input: String,
    hsv: Hsv,
    wheel: wheel::Preview,
    gesture: Option<Gesture>,
}
#[derive(Clone, Copy, PartialEq)]
enum GestureKind {
    Wheel,
    Brightness,
}
#[derive(Clone, Copy)]
struct Gesture {
    kind: GestureKind,
    index: usize,
    before: Option<[u8; 3]>,
}

pub(super) fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}
fn format_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn color([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb8(r, g, b)
}
fn default_rgb(layer: &str) -> Option<[u8; 3]> {
    DEFAULT_LAYERS
        .iter()
        .find(|(name, ..)| *name == layer)
        .map(|(_, _, c)| *c)
}
fn kind(layer: &str) -> Option<&'static str> {
    DEFAULT_LAYERS
        .iter()
        .find(|(name, ..)| *name == layer)
        .map(|(_, kind, _)| *kind)
}
fn record<'a>(board: &'a Value, layer: &str) -> Option<&'a Value> {
    list(board, "layers")
        .iter()
        .find(|rec| rec["name"] == layer)
}
fn coverlay(b: &Value) -> Option<[u8; 3]> {
    Some(match string(&b["flex"], "coverlay") {
        "Yellow" => [221, 157, 42],
        "White" => [231, 228, 210],
        "Black" => [40, 42, 48],
        "Transparent" => [168, 177, 180],
        "None" => [173, 121, 57],
        _ => return None,
    })
}
pub(super) fn layer_color(board: &Value, layer: &str) -> Option<[u8; 3]> {
    if layer.ends_with(".Mask")
        && let Some(c) = coverlay(board)
    {
        return Some(c);
    }
    record(board, layer)
        .and_then(|entry| parse_hex(string(entry, "color")))
        .or_else(|| default_rgb(layer))
}
pub(super) fn write_layer(board: &mut Value, change: &Value) -> Result<(), String> {
    let layer = string(change, "name");
    let value = string(change, "color");
    if board["layers"].is_null() {
        board["layers"] = json!([]);
    }
    let layers = board["layers"].as_array_mut().ok_or("Invalid PCB layers")?;
    if let Some(entry) = layers.iter_mut().find(|v| v["name"] == layer) {
        entry["color"] = json!(value);
    } else if let Some(kind) = kind(layer) {
        layers.push(json!({"name":layer,"layer_type":kind,"enabled":true,"color":value}));
    } else {
        return Err("Unknown PCB layer".into());
    }
    Ok(())
}

impl Workspace {
    fn raw_pcb_layer_color(&self, layer: &str) -> &str {
        self.pcb_edits()
            .iter()
            .rev()
            .find_map(|e| {
                let change = &e.json["layer_color"];
                (change["name"] == layer).then(|| string(change, "color"))
            })
            .or_else(|| record(self.board(), layer).map(|v| string(v, "color")))
            .unwrap_or_default()
    }
    pub(super) fn pcb_layer_color(&self, layer: &str) -> Option<Color> {
        parse_hex(self.raw_pcb_layer_color(layer))
            .or_else(|| default_rgb(layer))
            .map(color)
    }
    pub(super) fn pcb_mask_layer(&self) -> &'static str {
        let active = if self.mode == Mode::Silk {
            &self.layer
        } else {
            &self.track_layer
        };
        if active.starts_with("B.") {
            "B.Mask"
        } else {
            "F.Mask"
        }
    }
    pub(super) fn pcb_mask_color(&self) -> Color {
        let layer = self.pcb_mask_layer();
        if self.hidden.contains(layer) {
            return MASK_HIDDEN;
        }
        let base = coverlay(self.board())
            .or_else(|| parse_hex(self.raw_pcb_layer_color(layer)))
            .or_else(|| default_rgb(layer))
            .unwrap_or_default();
        // QColor::darker(185): darken HSV value, preserving the mask hue.
        color(base.map(|v| (f32::from(v) / 1.85).round() as u8))
    }
    pub(super) fn pcb_palette(&self) -> BTreeMap<&str, Color> {
        // Compute once per frame, not once for every track or glyph.
        let mut colors = DEFAULT_LAYERS
            .into_iter()
            .map(|(k, _, c)| (k, color(c)))
            .collect::<BTreeMap<_, _>>();
        for entry in list(self.board(), "layers") {
            let layer = string(entry, "name");
            if let Some(c) = layer_color(self.board(), layer) {
                colors.insert(layer, color(c));
            }
        }
        for edit in self.pcb_edits() {
            let Some(layer) = edit.json["layer_color"]["name"].as_str() else {
                continue;
            };
            if let Some(c) =
                parse_hex(string(&edit.json["layer_color"], "color")).or_else(|| default_rgb(layer))
            {
                colors.insert(layer, color(c));
            } else {
                colors.remove(layer);
            }
        }
        colors
    }
    pub(super) fn pcb_layer_names(&self) -> Vec<&str> {
        let mut layers = Vec::new();
        for layer in list(self.board(), "layers")
            .iter()
            .map(|entry| string(entry, "name"))
            .chain(DEFAULT_LAYERS.iter().map(|(name, ..)| *name))
            .chain(self.layers.keys().map(String::as_str))
        {
            if !layer.is_empty() && !layers.contains(&layer) {
                layers.push(layer);
            }
        }
        layers
    }
    pub(super) fn pcb_color_editable(&self, layer: &str) -> bool {
        !matches!(layer, "Drill" | "Holes" | "Pads")
            && (kind(layer).is_some() || record(self.board(), layer).is_some())
    }
    pub(super) fn seal_color_gesture(&mut self) {
        if let Some(d) = &mut self.color_draft {
            d.gesture = None;
        }
    }
    pub(super) fn sync_pcb_color_inspector(&mut self) {
        self.seal_color_gesture();
        let Some(d) = &self.color_draft else {
            return;
        };
        let rgb = parse_hex(self.raw_pcb_layer_color(&d.layer))
            .or_else(|| default_rgb(&d.layer))
            .unwrap_or([255; 3]);
        let hsv = Hsv::from_rgb(rgb, d.hsv.hue);
        let d = self.color_draft.as_mut().unwrap();
        d.input = format_hex(rgb);
        d.hsv = hsv;
        d.wheel.update(hsv);
    }
    fn apply_live_color(&mut self, rgb: [u8; 3], kind: Option<GestureKind>) -> Result<(), String> {
        let Some(d) = &self.color_draft else {
            return Ok(());
        };
        let layer = d.layer.clone();
        let previous = parse_hex(self.raw_pcb_layer_color(&layer)).or_else(|| default_rgb(&layer));
        if previous == Some(rgb) {
            return Ok(());
        }
        // The slider's release and the wheel's pointer events delimit
        // live drags. Keyboard/scroll nudges share one adjustment until the
        // next explicit operation, without a timer splitting a dragged edit.
        let g = d.gesture.filter(|g| {
            Some(g.kind) == kind
                && self.edits.len() == g.index + 1
                && self.edits[g.index].json["layer_color"]["name"] == layer
        });
        let change = json!({"name":layer,"color":format_hex(rgb)});
        let mut layers = json!({"layers":self.board()["layers"]});
        write_layer(&mut layers, &change)?;
        let value = json!({"layer_color":change});
        let gesture = match g {
            Some(g) if g.before == Some(rgb) => {
                self.edits.pop();
                None
            }
            Some(g) => {
                self.edits[g.index].json = value;
                Some(g)
            }
            None => {
                let index = self.edits.len();
                self.edits.push(Edit {
                    json: value,
                    shapes: vec![],
                });
                kind.map(|kind| Gesture {
                    kind,
                    index,
                    before: previous,
                })
            }
        };
        self.color_draft.as_mut().unwrap().gesture = gesture;
        self.redo.clear();
        Ok(())
    }
    pub(super) fn pcb_color_event(&mut self, a: Action) -> Result<(), String> {
        match a {
            Action::Pick(layer) if self.pcb_color_editable(&layer) => {
                if self.color_draft.as_ref().is_some_and(|d| d.layer == layer) {
                    self.color_draft = None;
                } else {
                    let rgb = parse_hex(self.raw_pcb_layer_color(&layer))
                        .or_else(|| default_rgb(&layer))
                        .unwrap_or([255; 3]);
                    let hsv = Hsv::from_rgb(rgb, 0.);
                    self.color_draft = Some(Draft {
                        layer,
                        input: format_hex(rgb),
                        hsv,
                        wheel: wheel::Preview::new(hsv),
                        gesture: None,
                    });
                }
                self.error = false;
                self.status.clear();
            }
            Action::Input(s) => {
                self.seal_color_gesture();
                let Some(d) = &mut self.color_draft else {
                    return Ok(());
                };
                d.input = s.chars().take(32).collect();
                if let Some(rgb) = parse_hex(&d.input) {
                    d.hsv = Hsv::from_rgb(rgb, d.hsv.hue);
                    d.wheel.update(d.hsv);
                    self.apply_live_color(rgb, None)?;
                    self.status.clear();
                    self.error = false;
                }
            }
            Action::Wheel(h, s, start) if h.is_finite() && s.is_finite() => {
                if start {
                    self.seal_color_gesture();
                }
                let Some(d) = &mut self.color_draft else {
                    return Ok(());
                };
                if s > f32::EPSILON {
                    d.hsv.hue = h.rem_euclid(1.);
                }
                d.hsv.saturation = s.clamp(0., 1.);
                d.wheel.update(d.hsv);
                // The disk gives an immediately visible hue from black.
                if d.hsv.value == 0. {
                    d.hsv.value = 1.;
                }
                let rgb = d.hsv.rgb();
                d.input = format_hex(rgb);
                self.apply_live_color(rgb, Some(GestureKind::Wheel))?;
                self.status.clear();
                self.error = false;
            }
            Action::Brightness(v) => {
                let Some(d) = &mut self.color_draft else {
                    return Ok(());
                };
                d.hsv.value = f32::from(v) / 255.;
                let rgb = d.hsv.rgb();
                d.input = format_hex(rgb);
                self.apply_live_color(rgb, Some(GestureKind::Brightness))?;
                self.status.clear();
                self.error = false;
            }
            Action::Release => self.seal_color_gesture(),
            Action::Close => {
                self.color_draft = None;
                self.status.clear();
                self.error = false;
            }
            _ => (),
        }
        Ok(())
    }
    pub(super) fn swatch(color: Color) -> iced::widget::Container<'static, Msg> {
        container(iced::widget::Space::new(19, 15)).style(move |_| {
            container::Style::default()
                .background(color)
                .border(iced::Border {
                    width: 1.,
                    radius: 2.0.into(),
                    color: MUTED,
                })
        })
    }
    pub(super) fn pcb_color_editor(&self, en: bool) -> Option<Element<'_, Msg>> {
        let d = self.color_draft.as_ref()?;
        let tr = |en_text, es_text| if en { en_text } else { es_text };
        let ev = |action| Msg::Physical(Event::Color(action));
        let brightness = (d.hsv.value * 255.).round() as u8;
        Some(
            column![
                row![
                    text(format!(
                        "{} · {}",
                        tr("Layer color", "Color de capa"),
                        d.layer
                    ))
                    .size(13),
                    iced::widget::horizontal_space(),
                    container(
                        button(text("×").size(16))
                            .padding([0, 7])
                            .style(button::text)
                            .on_press(ev(Action::Close))
                    )
                    .id(container::Id::new("pcb-color-close")),
                ]
                .align_y(iced::Alignment::Center),
                row![
                    container(
                        text_input("#RRGGBB", &d.input)
                            .style(field_style)
                            .size(13)
                            .padding([4, 5])
                            .on_input(|s| Msg::Physical(Event::Color(Action::Input(s))))
                    )
                    .id(container::Id::new("pcb-color-hex")),
                    Self::swatch(color(d.hsv.rgb())),
                ]
                .align_y(iced::Alignment::Center)
                .spacing(5),
                container(wheel::view(&d.wheel)).center_x(Fill),
                row![
                    text(tr("Brightness", "Brillo")).size(12),
                    iced::widget::horizontal_space(),
                    text(format!("{}%", (u16::from(brightness) * 100 + 127) / 255)).size(12)
                ],
                container(
                    slider(0..=255, brightness, |v| Msg::Physical(Event::Color(
                        Action::Brightness(v)
                    )))
                    .width(Fill)
                    .height(16)
                    .on_release(ev(Action::Release))
                )
                .id(container::Id::new("pcb-color-brightness")),
            ]
            .spacing(5)
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy() -> Workspace {
        if let Some(path) = std::env::var_os("NODALAB_QA_QT_BLACK_KPCB") {
            return Workspace::open(Path::new(&path)).unwrap();
        }
        let mut data: Value = serde_json::from_slice(include_bytes!(
            "../../../artifacts/pcb-iteration-4/pcb-acceptance.kpcb"
        ))
        .unwrap();
        data["board"]["layers"][4]["color"] = json!("#000000");
        data["board"]["layers"][4]["extension_layer"] = json!("preserve");
        data["board"]["layers"][5]["color"] = json!("#345e97");
        data["board"]["extension_board"] = json!(true);
        data["extension_top"] = json!([1,{"foreign":"value"}]);
        Workspace::from_bytes(
            "legacy-black.kpcb".into(),
            serde_json::to_vec(&data).unwrap(),
            false,
        )
        .unwrap()
    }
    fn edit(w: &mut Workspace, a: Action) -> Result<(), String> {
        w.handle(Event::Color(a))
    }
    #[test]
    fn pcb_color_legacy_is_per_side_and_changes_are_undoable_portable() {
        let mut w = legacy();
        assert_eq!(w.pcb_mask_color(), rgb(0));
        assert_eq!(w.pcb_layer_color("F.Mask"), Some(rgb(0)));
        assert!(w.pcb_layer_names().contains(&"F.Mask"));
        assert!(w.pcb_layer_names().contains(&"B.Mask"));
        w.handle(Event::TrackLayer("B.Cu".into())).unwrap();
        assert_eq!(w.pcb_mask_color(), rgb(0x1c3352));
        w.handle(Event::Hide("B.Mask".into())).unwrap();
        assert_eq!(w.pcb_mask_color(), MASK_HIDDEN);
        w.handle(Event::Hide("B.Mask".into())).unwrap();
        w.handle(Event::TrackLayer("F.Cu".into())).unwrap();
        let before = w.bytes().unwrap();
        edit(&mut w, Action::Pick("F.Mask".into())).unwrap();
        edit(&mut w, Action::Input("not a hex color".into())).unwrap();
        assert!(!w.dirty());
        let previous = w.bytes().unwrap();
        edit(&mut w, Action::Input("#BF7123".into())).unwrap();
        assert_ne!(w.bytes().unwrap(), previous);
        // Escape closes a live inspector, not a transaction.
        w.event(Event::Esc);
        assert!(w.color_draft.is_none());
        assert!(w.dirty());
        assert_eq!(w.pcb_mask_color(), rgb(0x673d13));
        assert_eq!(w.pcb_palette()["F.Mask"], rgb(0xbf7123));
        let changed = w.bytes().unwrap();
        let effective = w.effective_board().unwrap();
        assert_eq!(layer_color(&effective, "F.Mask"), Some([191, 113, 35]));
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), before);
        assert_eq!(w.pcb_mask_color(), rgb(0));
        w.handle(Event::Redo).unwrap();
        assert_eq!(w.bytes().unwrap(), changed);
        let d = tempfile::tempdir().unwrap();
        let kpcb = d.path().join("saved.kpcb");
        atomic_write(&kpcb, &changed).unwrap();
        let mut reopened = Workspace::open(&kpcb).unwrap();
        assert_eq!(reopened.pcb_mask_color(), rgb(0x673d13));
        assert!(!reopened.dirty());
        let mut expected = w.data.clone();
        expected["board"]["layers"][4]["color"] = json!("#bf7123");
        assert_eq!(reopened.data, expected);
        edit(&mut reopened, Action::Pick("F.Mask".into())).unwrap();
        edit(&mut reopened, Action::Input("#659a78".into())).unwrap();
        assert_eq!(reopened.pcb_mask_color(), rgb(0x375341));
        edit(&mut reopened, Action::Close).unwrap();
        assert_eq!(reopened.pcb_mask_color(), rgb(0x375341));
    }
    #[test]
    fn pcb_color_live_brightness_group_does_not_cross_undo_or_release() {
        let mut w = legacy();
        let original = w.bytes().unwrap();
        edit(&mut w, Action::Pick("F.Mask".into())).unwrap();
        for v in [25, 125, 220] {
            edit(&mut w, Action::Brightness(v)).unwrap();
            assert_eq!(w.pcb_layer_color("F.Mask"), Some(color([v; 3])));
            assert_eq!(w.edits.len(), 1);
        }
        edit(&mut w, Action::Brightness(0)).unwrap();
        assert_eq!(w.bytes().unwrap(), original);
        assert!(w.edits.is_empty());
        edit(&mut w, Action::Release).unwrap();
        edit(&mut w, Action::Brightness(55)).unwrap();
        edit(&mut w, Action::Release).unwrap();
        edit(&mut w, Action::Brightness(99)).unwrap();
        assert_eq!(w.edits.len(), 2);
        w.event(Event::Undo);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#373737");
        w.event(Event::Undo);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#000000");
        assert_eq!(w.bytes().unwrap(), original);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn pcb_color_live_real_swatch_wheel_slider_hex_and_undo() {
        use iced::{Font, Point, Rectangle, Renderer, Size, mouse};
        use iced_core::widget::{Id, Operation};
        use iced_runtime::user_interface::{Cache, UserInterface};
        struct Find(&'static str, Option<Rectangle>);
        impl Operation for Find {
            fn container(
                &mut self,
                id: Option<&Id>,
                b: Rectangle,
                children: &mut dyn FnMut(&mut dyn Operation),
            ) {
                if id == Some(&Id::new(self.0)) {
                    assert!(self.1.replace(b).is_none());
                }
                children(self);
            }
        }
        let mut w = legacy();
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ));
        let dims = Size::new(1024., 680.);
        fn interact(
            w: &Workspace,
            r: &mut Renderer,
            id: &'static str,
            input: impl FnOnce(Rectangle) -> (Point, Vec<iced::Event>),
        ) -> Vec<Event> {
            let mut ui =
                UserInterface::build(w.view(true), Size::new(1024., 680.), Cache::new(), r);
            let mut find = Find(id, None);
            ui.operate(r, &mut find);
            let mut messages = vec![];
            let b = find.1.unwrap_or_else(|| panic!("missing {id}"));
            let (cursor, events) = input(b);
            let _ = ui.update(
                &events,
                mouse::Cursor::Available(cursor),
                r,
                &mut iced_core::clipboard::Null,
                &mut messages,
            );
            messages
                .into_iter()
                .map(|m| match m {
                    Msg::Physical(e) => e,
                    m => panic!("Unexpected {m:?}"),
                })
                .collect()
        }
        fn pressed() -> iced::Event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        }
        fn released() -> iced::Event {
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        }
        let click = |w: &Workspace, r: &mut Renderer, id| {
            let events = interact(w, r, id, |b| (b.center(), vec![pressed(), released()]));
            let [event] = events.try_into().unwrap_or_else(|v| panic!("{id}: {v:?}"));
            event
        };
        let pixel = |w: &Workspace, r: &mut Renderer, filename: &str| {
            let mut ui = UserInterface::build(w.view(true), dims, Cache::new(), r);
            let mut find = Find("drawing", None);
            ui.operate(r, &mut find);
            let b = find.1.unwrap();
            let at = w.viewport.map(b).pt((29., 16.));
            let wheel_at = if filename == "pcb-color-wheel.png" {
                let mut find = Find("pcb-color-wheel", None);
                ui.operate(r, &mut find);
                let rect = find.1.expect("color wheel");
                let d = w.color_draft.as_ref().unwrap().hsv;
                let radius = rect.width / 2. - 5.;
                let (s, c) = (d.hue * std::f32::consts::TAU).sin_cos();
                Some(
                    rect.center()
                        + iced::Vector::new(c * radius * d.saturation, -s * radius * d.saturation),
                )
            } else {
                None
            };
            let theme = Theme::Dark;
            ui.draw(
                r,
                &theme,
                &iced_core::renderer::Style { text_color: WHITE },
                mouse::Cursor::Available(Point::ORIGIN),
            );
            let Renderer::Secondary(r) = r else {
                unreachable!()
            };
            let (width, height) = (dims.width as u32, dims.height as u32);
            let mut pixels = tiny_skia::Pixmap::new(width, height).unwrap();
            let mut mask = tiny_skia::Mask::new(width, height).unwrap();
            let vp = iced_tiny_skia::graphics::Viewport::with_physical_size(
                Size::new(width, height),
                1.,
            );
            r.draw::<&str>(
                &mut pixels.as_mut(),
                &mut mask,
                &vp,
                &[Rectangle::with_size(dims)],
                INK,
                &[],
            );
            if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
                let mut rgba = pixels.data().to_vec();
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                image::save_buffer(
                    PathBuf::from(dir).join(filename),
                    &rgba,
                    width,
                    height,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            if let Some(p) = wheel_at {
                let (x, y) = (p.x as u32, p.y as u32);
                let mut dark = false;
                let mut nearly_white = false;
                for x in x - 6..=x + 6 {
                    for y in y - 6..=y + 6 {
                        let p = pixels.pixel(x, y).unwrap();
                        dark |= p.red() < 45 && p.green() < 45 && p.blue() < 45;
                        nearly_white |= p.red() > 188 && p.green() > 188 && p.blue() > 188;
                    }
                }
                assert!(
                    dark && nearly_white,
                    "selected marker lacks its black/white contrast at {p:?}"
                );
            }
            let p = pixels
                .pixel((at.x + b.x) as u32, (at.y + b.y) as u32)
                .unwrap();
            [p.blue(), p.green(), p.red()]
        };
        assert_eq!(pixel(&w, &mut r, "pcb-black-imported.png"), [0, 0, 0]);
        w.event(Event::Inspect(Inspector::Layers));
        w.event(click(&w, &mut r, "pcb-color-F.Mask"));
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#000000");
        w.event(Event::Color(Action::Input("#bf7123".into())));
        assert_eq!(pixel(&w, &mut r, "pcb-color-changed.png"), [103, 61, 19]);
        w.event(click(&w, &mut r, "pcb-color-close"));
        assert!(w.color_draft.is_none());
        // The real drag immediately changes the non-mask layer and produces
        // exactly one undo record, even with multiple pointer positions.
        let before = w.bytes().unwrap();
        let initial = w.edits.len();
        w.event(click(&w, &mut r, "pcb-color-F.SilkS"));
        let events = interact(&w, &mut r, "pcb-color-wheel", |b| {
            let mid = b.center();
            let end = Point::new(mid.x, b.y + 5.);
            (
                mid,
                vec![
                    pressed(),
                    iced::Event::Mouse(mouse::Event::CursorMoved { position: end }),
                    released(),
                ],
            )
        });
        let [press, drag, finish] = events.try_into().unwrap_or_else(|v| panic!("{v:?}"));
        w.event(press);
        assert_ne!(w.bytes().unwrap(), before);
        assert_eq!(w.edits.len(), initial + 1);
        w.event(drag);
        assert_eq!(w.pcb_layer_color("F.SilkS"), Some(rgb(0x77ee00)));
        assert_eq!(w.edits.len(), initial + 1);
        w.event(finish);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#77ee00");

        // Compose a value on the actual brightness rail. Hex and swatch
        // must update, and a previously selected hue survives true black.
        let rails = |w: &mut Workspace, r: &mut Renderer, p: f32| {
            let events = interact(w, r, "pcb-color-brightness", |b| {
                (
                    Point::new(b.x + b.width * p, b.center().y),
                    vec![pressed(), released()],
                )
            });
            let [change, end] = events.try_into().unwrap_or_else(|v| panic!("{v:?}"));
            w.event(change);
            w.event(end);
        };
        rails(&mut w, &mut r, 0.001);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#000000");
        assert!(w.color_draft.as_ref().unwrap().hsv.saturation > 0.99);
        rails(&mut w, &mut r, 0.999);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#80ff00");

        // A real text-input edit moves the virtual marker too.
        let key = |name: &str, text: Option<&str>, modifiers| {
            let k = iced::keyboard::Key::Character(name.into());
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: k.clone(),
                modified_key: k,
                text: text.map(Into::into),
                modifiers,
                physical_key: iced::keyboard::key::Physical::Unidentified(
                    iced::keyboard::key::NativeCode::Unidentified,
                ),
                location: iced::keyboard::Location::Standard,
            })
        };
        let events = interact(&w, &mut r, "pcb-color-hex", |b| {
            let command = iced::keyboard::Modifiers::COMMAND;
            let no_mod = iced::keyboard::Modifiers::empty();
            let mut events = vec![
                pressed(),
                released(),
                iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(command)),
                key("a", None, command),
                iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(no_mod)),
            ];
            for c in "#2756bd".chars() {
                let s = c.to_string();
                events.push(key(&s, Some(&s), no_mod));
            }
            (b.center(), events)
        });
        assert_eq!(events.len(), 7);
        for e in events {
            w.event(e);
        }
        let d = w.color_draft.as_ref().unwrap();
        assert_eq!(d.input, "#2756bd");
        assert_eq!(d.hsv.rgb(), [39, 86, 189]);
        assert!(d.hsv.hue > 0.6 && d.hsv.hue < 0.7);
        assert!(d.hsv.saturation > 0.7 && d.hsv.saturation < 0.9);
        assert_eq!(pixel(&w, &mut r, "pcb-color-wheel.png"), [103, 61, 19]);
        assert_eq!(w.pcb_layer_color("F.SilkS"), Some(rgb(0x2756bd)));
        assert_eq!(w.pcb_layer_color("F.Mask"), Some(rgb(0xbf7123)));
        assert_eq!(w.pcb_layer_color("B.Mask"), Some(rgb(0x345e97)));
        assert_eq!(w.edits.len(), initial + 4);
        w.event(Event::Undo);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#80ff00");
        w.event(Event::Redo);
        assert_eq!(w.color_draft.as_ref().unwrap().input, "#2756bd");
        w.event(click(&w, &mut r, "pcb-color-close"));
        assert!(w.color_draft.is_none());
        for _ in 0..4 {
            w.event(Event::Undo);
        }
        assert_eq!(w.bytes().unwrap(), before);
    }
}
