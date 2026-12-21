// SPDX-License-Identifier: MIT
//! The hue/saturation disk is an original, shared raster; its marker and input
//! are an Iced Canvas. The separate brightness control does not recolor the disk.
use super::{Action, Event, Msg};
use iced::{
    Element, Point, Rectangle, Renderer, Size, Theme, Vector, mouse, touch,
    widget::{canvas, container, image},
};
use std::{f32::consts::TAU, sync::LazyLock};

const DIAMETER: u16 = 144;
const INSET: f32 = 5.;

#[derive(Clone, Copy)]
pub(super) struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl Hsv {
    pub fn from_rgb(rgb: [u8; 3], neutral_hue: f32) -> Self {
        let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.);
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        let hue = if delta == 0. {
            neutral_hue
        } else {
            let sector = if value == r {
                (g - b) / delta
            } else if value == g {
                (b - r) / delta + 2.
            } else {
                (r - g) / delta + 4.
            };
            (sector / 6.).rem_euclid(1.)
        };
        let saturation = if value == 0. { 0. } else { delta / value };
        Self {
            hue,
            saturation,
            value,
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        let chroma = self.value * self.saturation;
        let h = self.hue.rem_euclid(1.) * 6.;
        let x = chroma * (1. - (h.rem_euclid(2.) - 1.).abs());
        let complement = self.value - chroma;
        let rgb = match h as u8 {
            0 => [chroma, x, 0.],
            1 => [x, chroma, 0.],
            2 => [0., chroma, x],
            3 => [0., x, chroma],
            4 => [x, 0., chroma],
            _ => [chroma, 0., x],
        };
        rgb.map(|channel| ((channel + complement) * 255.).round() as u8)
    }
}

fn wheel_radius(size: Size) -> f32 {
    size.width.min(size.height) / 2. - INSET
}

fn offset_to_hs(offset: Vector, radius: f32) -> (f32, f32) {
    let angle = (-offset.y).atan2(offset.x);
    let hue = (angle / TAU).rem_euclid(1.);
    let saturation = (offset.x.hypot(offset.y) / radius).clamp(0., 1.);
    (hue, saturation)
}

static DISK: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let diameter = usize::from(DIAMETER);
    let midpoint = f32::from(DIAMETER) / 2.;
    let radius = midpoint - INSET;
    let mut pixels = Vec::with_capacity(diameter * diameter * 4);
    for y in 0..diameter {
        for x in 0..diameter {
            let offset = Vector::new(x as f32 + 0.5 - midpoint, y as f32 + 0.5 - midpoint);
            let (hue, saturation) = offset_to_hs(offset, radius);
            let distance = offset.x.hypot(offset.y);
            let alpha = ((radius + 0.5 - distance).clamp(0., 1.) * 255.).round() as u8;
            let [r, g, b] = Hsv {
                hue,
                saturation,
                value: 1.,
            }
            .rgb();
            pixels.extend([r, g, b, alpha]);
        }
    }
    pixels
});

pub(super) struct Preview {
    hue_saturation: [f32; 2],
    image: image::Handle,
}

impl Preview {
    pub fn new(hsv: Hsv) -> Self {
        Self {
            hue_saturation: [hsv.hue, hsv.saturation],
            image: wheel_image(hsv),
        }
    }
    pub fn update(&mut self, hsv: Hsv) {
        let hs = [hsv.hue, hsv.saturation];
        if self.hue_saturation != hs {
            self.hue_saturation = hs;
            self.image = wheel_image(hsv);
        }
    }
}

fn wheel_image(hsv: Hsv) -> image::Handle {
    let mut pixels = DISK.clone();
    let diameter = usize::from(DIAMETER);
    let mid = f32::from(DIAMETER) / 2.;
    let (s, c) = (hsv.hue * TAU).sin_cos();
    let radius = (mid - INSET) * hsv.saturation;
    let (cx, cy) = (mid + c * radius, mid - s * radius);
    let min_x = (cx - 7.).floor().max(0.) as usize;
    let min_y = (cy - 7.).floor().max(0.) as usize;
    let max_x = ((cx + 7.).ceil() as usize).min(diameter - 1);
    let max_y = ((cy + 7.).ceil() as usize).min(diameter - 1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let opacity = (6.3 - d).min(d - 2.1).clamp(0., 1.);
            if opacity == 0. {
                continue;
            }
            let white = (5.0 - d).min(d - 2.9).clamp(0., 1.);
            let ink = 17. + white * 238.;
            let i = (y * diameter + x) * 4;
            let behind = f32::from(pixels[i + 3]) / 255. * (1. - opacity);
            let alpha = opacity + behind;
            for c in &mut pixels[i..i + 3] {
                *c = ((ink * opacity + f32::from(*c) * behind) / alpha).round() as u8;
            }
            pixels[i + 3] = (alpha * 255.).round() as u8;
        }
    }
    image::Handle::from_rgba(u32::from(DIAMETER), u32::from(DIAMETER), pixels)
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Mouse,
    Touch(touch::Finger),
}

struct Wheel(image::Handle);

impl canvas::Program<Msg> for Wheel {
    type State = Option<Pointer>;

    fn update(
        &self,
        pointer: &mut Self::State,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::{Captured, Ignored};
        use mouse::{Button::Left, Event::*};
        let selection = |position: Point, start: bool| {
            let offset = position - bounds.center();
            let (h, s) = offset_to_hs(offset, wheel_radius(bounds.size()));
            (
                Captured,
                Some(Msg::Physical(Event::Color(Action::Wheel(h, s, start)))),
            )
        };
        let inside = |position: Point| {
            let offset = position - bounds.center();
            offset.x.hypot(offset.y) <= wheel_radius(bounds.size()) + 1.
        };
        match event {
            canvas::Event::Mouse(ButtonPressed(Left)) if pointer.is_none() => {
                if let Some(position) = cursor.position().filter(|p| inside(*p)) {
                    *pointer = Some(Pointer::Mouse);
                    return selection(position, true);
                }
            }
            canvas::Event::Mouse(CursorMoved { position }) if *pointer == Some(Pointer::Mouse) => {
                return selection(position, false);
            }
            canvas::Event::Mouse(ButtonReleased(Left) | CursorLeft)
                if *pointer == Some(Pointer::Mouse) =>
            {
                *pointer = None;
                return (Captured, Some(Msg::Physical(Event::Color(Action::Release))));
            }
            canvas::Event::Touch(touch::Event::FingerPressed { id, position })
                if pointer.is_none() && inside(position) =>
            {
                *pointer = Some(Pointer::Touch(id));
                return selection(position, true);
            }
            canvas::Event::Touch(touch::Event::FingerMoved { id, position })
                if *pointer == Some(Pointer::Touch(id)) =>
            {
                return selection(position, false);
            }
            canvas::Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) if *pointer == Some(Pointer::Touch(id)) => {
                *pointer = None;
                return (Captured, Some(Msg::Physical(Event::Color(Action::Release))));
            }
            _ => (),
        }
        (Ignored, None)
    }

    fn draw(
        &self,
        _: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.draw_image(Rectangle::new(Point::ORIGIN, bounds.size()), &self.0);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.position().is_some_and(|p| {
            let d = p - bounds.center();
            d.x.hypot(d.y) <= wheel_radius(bounds.size()) + 1.
        }) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::None
        }
    }
}

pub(super) fn view(preview: &Preview) -> Element<'static, Msg> {
    let input = canvas::Canvas::new(Wheel(preview.image.clone()))
        .width(DIAMETER)
        .height(DIAMETER);
    container(input)
        .id(container::Id::new("pcb-color-wheel"))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcb_color_hsv_roundtrips_hex_primaries_and_neutrals() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(5) {
                    let rgb = [r, g, b];
                    assert_eq!(Hsv::from_rgb(rgb, 0.).rgb(), rgb);
                }
            }
        }
        for rgb in [[0, 0, 0], [255, 255, 255], [4, 5, 6], [254, 17, 201]] {
            assert_eq!(Hsv::from_rgb(rgb, 0.8).rgb(), rgb);
        }
    }
}
