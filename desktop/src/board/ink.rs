//! Paint the shared schematic on screen or directly into a vector PDF.
use super::{Color, Frame, Path, Point, Rectangle, Size, Stroke, canvas};
use iced::{Vector, widget::image};

pub(super) enum Ink<'a> {
    Screen(&'a mut Frame),
    #[cfg(target_os = "macos")]
    Print(&'a mut crate::print_doc::PdfFrame),
}

impl Ink<'_> {
    pub(super) fn fill(&mut self, path: &Path, fill: impl Into<canvas::Fill>) {
        match self {
            Self::Screen(frame) => frame.fill(path, fill),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.fill(path, fill.into()),
        }
    }
    pub(super) fn stroke(&mut self, path: &Path, stroke: Stroke<'_>) {
        match self {
            Self::Screen(frame) => frame.stroke(path, stroke),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.stroke(path, stroke),
        }
    }
    pub(super) fn fill_rectangle(&mut self, at: Point, size: Size, color: Color) {
        match self {
            Self::Screen(frame) => frame.fill_rectangle(at, size, color),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.fill(&Path::rectangle(at, size), color.into()),
        }
    }
    pub(super) fn stroke_rectangle(&mut self, at: Point, size: Size, stroke: Stroke<'_>) {
        match self {
            Self::Screen(frame) => frame.stroke_rectangle(at, size, stroke),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.stroke(&Path::rectangle(at, size), stroke),
        }
    }
    pub(super) fn fill_text(&mut self, text: canvas::Text) {
        match self {
            Self::Screen(frame) => frame.fill_text(text),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.text(text),
        }
    }
    pub(super) fn draw_image(&mut self, bounds: Rectangle, handle: &image::Handle) {
        match self {
            Self::Screen(frame) => frame.draw_image(bounds, handle),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.image(bounds, handle),
        }
    }
    pub(super) fn translate(&mut self, vector: Vector) {
        match self {
            Self::Screen(frame) => frame.translate(vector),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.transform(0, vector.x, vector.y),
        }
    }
    pub(super) fn rotate(&mut self, radians: f32) {
        match self {
            Self::Screen(frame) => frame.rotate(radians),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.transform(1, radians, 0.),
        }
    }
    pub(super) fn scale_nonuniform(&mut self, scale: Vector) {
        match self {
            Self::Screen(frame) => frame.scale_nonuniform(scale),
            #[cfg(target_os = "macos")]
            Self::Print(frame) => frame.transform(2, scale.x, scale.y),
        }
    }
    pub(super) fn with_save(&mut self, draw: impl FnOnce(&mut Self)) {
        match self {
            Self::Screen(frame) => {
                frame.push_transform();
                draw(self);
                match self {
                    Self::Screen(frame) => frame.pop_transform(),
                    #[cfg(target_os = "macos")]
                    Self::Print(_) => {}
                }
            }
            #[cfg(target_os = "macos")]
            Self::Print(frame) => {
                frame.transform(3, 0., 0.);
                draw(self);
                if let Self::Print(frame) = self {
                    frame.transform(4, 0., 0.);
                }
            }
        }
    }
}
