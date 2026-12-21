// SPDX-License-Identifier: MIT
use super::*;
use iced::Size;
use iced_core::widget::{Id, Operation};
use iced_runtime::user_interface::{Cache, UserInterface};

const SIZE: Size = Size::new(1024., 680.);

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
fn bounds(
    ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
    r: &Renderer,
    id: &'static str,
) -> Rectangle {
    let mut found = Find(id, None);
    ui.operate(r, &mut found);
    found.1.unwrap_or_else(|| panic!("missing {id}"))
}
fn click(w: &Workspace, r: &mut Renderer, id: &'static str) -> Msg {
    let mut ui = UserInterface::build(w.view(true), SIZE, Cache::new(), r);
    let b = bounds(&mut ui, r, id);
    let pos = if id == "drawing" {
        let p = w.viewport.map(b).pt((30., 17.));
        Point::new(p.x + b.x, p.y + b.y)
    } else {
        b.center()
    };
    let events = [
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let mut messages = vec![];
    let _ = ui.update(
        &events,
        mouse::Cursor::Available(pos),
        r,
        &mut iced_core::clipboard::Null,
        &mut messages,
    );
    let [msg] = messages
        .try_into()
        .unwrap_or_else(|v| panic!("{id}: {v:?}"));
    msg
}
fn sample(w: &Workspace, r: &mut Renderer, output: &str) -> ([u8; 3], [u8; 3], bool) {
    let mut ui = UserInterface::build(w.view(true), SIZE, Cache::new(), r);
    let b = bounds(&mut ui, r, "drawing");
    let map = w.viewport.map(b);
    let themed = Theme::Dark;
    ui.draw(
        r,
        &themed,
        &iced_core::renderer::Style { text_color: WHITE },
        mouse::Cursor::Available(Point::ORIGIN),
    );
    let Renderer::Secondary(r) = r else {
        unreachable!()
    };
    let (width, height) = (SIZE.width as u32, SIZE.height as u32);
    let mut pixels = tiny_skia::Pixmap::new(width, height).unwrap();
    let mut mask = tiny_skia::Mask::new(width, height).unwrap();
    let vp = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(width, height), 1.);
    r.draw::<&str>(
        &mut pixels.as_mut(),
        &mut mask,
        &vp,
        &[Rectangle::with_size(SIZE)],
        INK,
        &[],
    );
    let probe = |p: Pt| {
        let p = map.pt(p);
        ((p.x + b.x).round() as u32, (p.y + b.y).round() as u32)
    };
    let read = |x, y| {
        let p = pixels.pixel(x, y).unwrap();
        [p.blue(), p.green(), p.red()]
    };
    let (sx, sy) = probe((6., 17.)); // VIN trace, away from both pads
    let (ox, oy) = probe((38.1, 9.45)); // separate LED pad, away from its drill
    let mint = (sx - 7..=sx + 7).any(|x| {
        let [r, g, b] = read(x, sy);
        g > 165 && b > 130 && g.saturating_sub(r) > 52
    });
    if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
        let mut rgba = pixels.data().to_vec();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        image::save_buffer(
            PathBuf::from(dir).join(output),
            &rgba,
            width,
            height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    (read(sx, sy), read(ox, oy), mint)
}

#[test]
fn pcb_net_focus_preserves_layer_color_and_clears_on_click_or_escape() {
    let path = std::path::Path::new("../artifacts/pcb-iteration-4/pcb-acceptance.kpcb");
    let w = Workspace::open(path).unwrap();
    let original = w.bytes().unwrap();
    let mut a = App::new();
    a.replace_physical(w);
    let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
        Font::with_name("Helvetica Neue"),
        iced_core::Pixels(14.),
    ));
    let w = |a: &App| a.physical.as_ref().unwrap().highlight.clone();
    let msg = click(a.physical.as_ref().unwrap(), &mut r, "pcb-net-VIN");
    let _ = a.update(msg);
    assert_eq!(w(&a), "VIN");
    let (net_copper, dimmed, mint) = sample(
        a.physical.as_ref().unwrap(),
        &mut r,
        "pcb-inspect-highlight-focused.png",
    );
    assert_eq!(net_copper, [237, 105, 99]);
    assert!(dimmed[0] < 150);
    assert!(mint);
    let msg = click(a.physical.as_ref().unwrap(), &mut r, "drawing");
    let _ = a.update(msg);
    assert!(w(&a).is_empty());
    assert_eq!(
        sample(
            a.physical.as_ref().unwrap(),
            &mut r,
            "pcb-inspect-highlight-cleared.png"
        ),
        ([237, 105, 99], [237, 105, 99], false)
    );
    let msg = click(a.physical.as_ref().unwrap(), &mut r, "pcb-net-VIN");
    let _ = a.update(msg);
    let _ = a.update(Msg::Dismiss);
    assert!(w(&a).is_empty());
    assert_eq!(a.physical.as_ref().unwrap().bytes().unwrap(), original);
    assert!(!a.physical.as_ref().unwrap().dirty());
}
