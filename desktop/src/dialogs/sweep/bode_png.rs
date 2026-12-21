//! Export the actual Bode drawing to a transparent CPU buffer, no window.
use super::*;

const SCALE: f32 = 2.;

struct PlotImage {
    pixels: tiny_skia::Pixmap,
    panel_y: f32,
}

impl PlotImage {
    fn transform(&self) -> tiny_skia::Transform {
        tiny_skia::Transform::from_row(SCALE, 0., 0., SCALE, 0., self.panel_y * SCALE)
    }

    fn ink(color: Color) -> tiny_skia::Paint<'static> {
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        let [r, g, b, a] = color.into_rgba8();
        paint.set_color_rgba8(r, g, b, a);
        paint
    }

    fn fill(&mut self, path: &tiny_skia::Path, color: Color) {
        self.pixels.fill_path(
            path,
            &Self::ink(color),
            tiny_skia::FillRule::Winding,
            self.transform(),
            None,
        );
    }
}

fn raster_path(path: &Shape) -> Option<tiny_skia::Path> {
    use canvas::path::lyon_path::Event;
    let mut builder = tiny_skia::PathBuilder::new();
    for event in path.raw().iter() {
        match event {
            Event::Begin { at } => builder.move_to(at.x, at.y),
            Event::Line { to, .. } => builder.line_to(to.x, to.y),
            Event::Quadratic { ctrl, to, .. } => builder.quad_to(ctrl.x, ctrl.y, to.x, to.y),
            Event::Cubic {
                ctrl1, ctrl2, to, ..
            } => builder.cubic_to(ctrl1.x, ctrl1.y, ctrl2.x, ctrl2.y, to.x, to.y),
            Event::End { close: true, .. } => builder.close(),
            Event::End { close: false, .. } => {}
        }
    }
    builder.finish()
}

impl Painter for PlotImage {
    fn rectangle(&mut self, at: Point, size: Size, color: Color) {
        // WHITE is the live per-sample cursor, not part of the printed plot.
        if color == WHITE {
            return;
        }
        if let (Some(c), Some(rect)) = (
            paper_rect(color),
            tiny_skia::Rect::from_xywh(at.x, at.y, size.width, size.height),
        ) {
            self.pixels
                .fill_rect(rect, &Self::ink(c), self.transform(), None);
        }
    }

    fn stroke_path(&mut self, path: &Shape, stroke: Stroke<'_>) {
        let (canvas::Style::Solid(c), Some(path)) = (stroke.style, raster_path(path)) else {
            return;
        };
        let style = tiny_skia::Stroke {
            width: stroke.width,
            dash: tiny_skia::StrokeDash::new(stroke.line_dash.segments.to_vec(), 0.),
            ..Default::default()
        };
        self.pixels.stroke_path(
            &path,
            &Self::ink(paper_trace(c)),
            &style,
            self.transform(),
            None,
        );
    }

    fn label(&mut self, mut label: canvas::Text) {
        label.color = paper_label(label.color);
        label.shaping = iced::widget::text::Shaping::Advanced;
        label.draw_with(|outline, c| {
            if let Some(path) = raster_path(&outline) {
                self.fill(&path, c);
            }
        });
    }
}

pub(in crate::dialogs::sweep) fn write_plot(
    path: &std::path::Path,
    s: &Sweep,
    appearance: &Appearance,
    english: bool,
    paint: impl FnMut(usize, &mut dyn Painter, Rectangle),
) -> Result<(), String> {
    let mut img = PlotImage {
        pixels: tiny_skia::Pixmap::new(
            (FIGURE_SIZE.width * SCALE) as u32,
            (FIGURE_SIZE.height * SCALE) as u32,
        )
        .ok_or("Could not allocate the Bode plot / No se pudo preparar la gráfica de Bode")?,
        panel_y: 0.,
    };
    draw_paper_panels(
        &mut img,
        s,
        appearance,
        english,
        |p, y| p.panel_y = y,
        paint,
    );
    let bytes = img.pixels.encode_png().map_err(|e| e.to_string())?;
    atomic_write(path, &bytes)
}
