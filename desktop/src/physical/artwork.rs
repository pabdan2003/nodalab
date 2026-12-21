// SPDX-License-Identifier: MIT
//! Make one binary grid for preview, optional manual placement and export.
use super::*;
use crate::number_input::{Step, input};
use crate::ui::field_style;
use iced::Alignment::Center;
use iced::widget::{
    Space, checkbox, column, container, horizontal_space, image as picture, pick_list, row, text,
};
use image::{ImageFormat, RgbaImage};
use pcb_properties::dialog_button;
use std::io::{Cursor, Read};

#[derive(Clone, Debug)]
pub enum Action {
    Width(String),
    Pitch(String),
    Threshold(String),
    Back(bool),
    Invert(bool),
    Center,
    Place,
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::Artwork(a))
}

fn load(path: &Path) -> Result<RgbaImage, String> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > LIMIT {
        return Err("Image exceeds 64 MiB".into());
    }
    let format = image::guess_format(&data).map_err(|e| e.to_string())?;
    let orientation = exif::Reader::new()
        .read_from_container(&mut Cursor::new(&data))
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?
                .value
                .get_uint(0)
        })
        .unwrap_or(1);
    let format = match format {
        ImageFormat::Png | ImageFormat::Bmp => format,
        ImageFormat::Jpeg => {
            data =
                crate::logo::jpeg_to_png(&data).ok_or("Invalid JPEG or larger than 4096 × 4096")?;
            ImageFormat::Png
        }
        _ => return Err("PNG, JPEG, BMP".into()),
    };
    let mut reader = image::io::Reader::with_format(Cursor::new(data), format);
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(LIMIT);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    if img.width() == 0
        || img.height() == 0
        || u64::from(img.width()) * u64::from(img.height()) > LIMIT / 4
    {
        return Err("Invalid image dimensions".into());
    }
    Ok(match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate90().flipv(),
        8 => img.rotate270(),
        _ => img,
    }
    .into_rgba8())
}

// Coverage weights for shrinking, pixel-centred interpolation for enlarging.
// Multiply by alpha before filtering so transparent colours never leak into ink.
fn weights(src: u32, dst: u32) -> Vec<Vec<(u32, f64)>> {
    let scale = f64::from(src) / f64::from(dst);
    (0..dst)
        .map(|i| {
            if src == dst {
                return vec![(i, 1.)];
            }
            if src < dst {
                let p = ((i as f64 + 0.5) * scale - 0.5).clamp(0., (src - 1) as f64);
                let j = p.floor() as u32;
                return vec![(j, 1. - p.fract()), ((j + 1).min(src - 1), p.fract())];
            }
            let a = i as f64 * scale;
            let b = (i + 1) as f64 * scale;
            (a.floor() as u32..(b.ceil() as u32).min(src))
                .map(|k| {
                    let p = k as f64;
                    (k, ((p + 1.).min(b) - p.max(a)) / scale)
                })
                .collect()
        })
        .collect()
}
fn raster(src: &RgbaImage, w: usize, h: usize) -> pcb::Ink {
    let xx = weights(src.width(), w as u32);
    let yy = weights(src.height(), h as u32);
    let mut pixels = Vec::with_capacity(w * h);
    for row in yy {
        for col in &xx {
            let (mut alpha, mut gray) = (0., 0.);
            for &(y, wy) in &row {
                for &(x, wx) in col {
                    let [r, g, b, a] = src.get_pixel(x, y).0;
                    let mass = wx * wy * f64::from(a);
                    alpha += mass;
                    gray +=
                        mass * (299. * f64::from(r) + 587. * f64::from(g) + 114. * f64::from(b));
                }
            }
            pixels.push(if alpha.round() >= 128. {
                Some((gray / (1000. * alpha) + 1e-8).floor() as u8)
            } else {
                None
            });
        }
    }
    pcb::Ink {
        w,
        h,
        pixels,
        threshold: 128,
    }
}

pub(super) struct Draft {
    src: RgbaImage,
    board: [f64; 2],
    width: String,
    pitch: String,
    threshold: String,
    back: bool,
    invert: bool,
    cells: Option<pcb::Ink>,
    preview: Option<picture::Handle>,
    ready: Result<String, (&'static str, &'static str)>,
}
fn mm(s: &str, max: f64) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok().filter(|v: &f64| {
        (0.01..=max).contains(v) && (*v * 100. - (*v * 100.).round()).abs() < 1e-7
    })
}
impl Draft {
    fn new(src: RgbaImage, board: [f64; 2], back: bool) -> Self {
        let width = (board[0] * 0.8)
            .min(board[1] * 0.8 * src.width() as f64 / src.height() as f64)
            .clamp(0.01, 25.);
        let mut d = Self {
            src,
            board,
            width: format!("{width:.2}"),
            pitch: "0.15".into(),
            threshold: "128".into(),
            back,
            invert: false,
            cells: None,
            preview: None,
            ready: Ok(String::new()),
        };
        d.ready = d.render();
        d
    }
    fn render(&mut self) -> Result<String, (&'static str, &'static str)> {
        self.preview = None;
        let width = mm(&self.width, self.board[0].min(10000.)).ok_or((
            "Check width against the board.",
            "Revisa el ancho de la placa.",
        ))?;
        let pitch = mm(&self.pitch, 10.).ok_or((
            "Cell size must be 0.01–10 mm.",
            "La celda debe medir de 0,01 a 10 mm.",
        ))?;
        let threshold = self
            .threshold
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n <= 256)
            .ok_or((
                "Threshold must be 0–256.",
                "El umbral debe estar entre 0 y 256.",
            ))?;
        let w = ((width / pitch + 1e-9) as usize).max(1);
        let h = ((w as f64 * self.src.height() as f64 / self.src.width() as f64).round_ties_even()
            as usize)
            .max(1);
        if w.max(h) > 1024 {
            return Err((
                "Increase cell size or reduce width.",
                "Aumenta el tamaño de celda o reduce el ancho.",
            ));
        }
        if self.cells.as_ref().is_none_or(|c| (c.w, c.h) != (w, h)) {
            self.cells = Some(raster(&self.src, w, h))
        }
        let cells = self.cells.as_mut().unwrap();
        cells.threshold = threshold;
        let mut rgba = Vec::with_capacity(w * h * 4);
        let mut any = false;
        for row in cells.pixels.chunks_exact(w) {
            for x in 0..w {
                let on = cells.visible(row[if self.back { w - 1 - x } else { x }], self.invert);
                any |= on;
                let v = if on { 255 } else { 0 };
                rgba.extend([v, v, v, 255]);
            }
        }
        if !any {
            return Err((
                "No ink. Adjust threshold or invert ink.",
                "Sin tinta. Ajusta el umbral o invierte la tinta.",
            ));
        }
        self.preview = Some(picture::Handle::from_rgba(w as u32, h as u32, rgba));
        let height = width * h as f64 / w as f64;
        if height > self.board[1] {
            return Err((
                "Image is taller than the board.",
                "La imagen excede la altura de la placa.",
            ));
        }
        if cells.rectangles(self.invert).len() > 150000 {
            return Err((
                "Too many details. Increase cell size.",
                "Demasiados detalles. Aumenta la celda.",
            ));
        }
        Ok(format!("{width:.2} × {height:.2} mm   ·   {w} × {h} px"))
    }
    fn layer(&self) -> &'static str {
        if self.back { "B.SilkS" } else { "F.SilkS" }
    }
}
impl Workspace {
    pub(super) fn open_artwork(&mut self, path: &Path) -> Result<(), String> {
        let [x, y, u, v] = self.board_outline()?;
        let d = Draft::new(
            load(path)?,
            [u - x, v - y],
            self.pcb_mask_layer() == "B.Mask",
        );
        self.dismiss_footprint_properties();
        self.artwork = Some(d);
        Ok(())
    }
    pub(super) fn artwork_event(&mut self, a: Action) -> Result<(), String> {
        let Some(d) = self.artwork.as_mut() else {
            return Ok(());
        };
        match a {
            Action::Width(s) => d.width = s,
            Action::Pitch(s) => d.pitch = s,
            Action::Threshold(s) => d.threshold = s,
            Action::Back(b) => d.back = b,
            Action::Invert(b) => d.invert = b,
            Action::Center | Action::Place => {
                if d.ready.is_err() {
                    return Ok(());
                }
                let d = self.artwork.as_ref().unwrap();
                let edit = if matches!(a, Action::Center) {
                    let [x, y, u, v] = self.board_outline()?;
                    Some(self.artwork_edit(
                        d.cells.as_ref().unwrap(),
                        ((x + u) / 2., (y + v) / 2.),
                        mm(&d.width, u - x).ok_or("Invalid width")?,
                        d.layer(),
                        d.invert,
                    )?)
                } else {
                    None
                };
                let d = self.artwork.take().unwrap();
                self.text_draft = None;
                self.whole_selected = false;
                self.anchor = None;
                self.select_track(None);
                if let Some(edit) = edit {
                    for s in &edit.shapes {
                        self.layers.insert(s.layer.clone(), s.color);
                        self.hidden.remove(&s.layer);
                    }
                    self.redo.clear();
                    self.edits.push(edit);
                    self.mode = Mode::Inspect;
                    self.status.clear();
                } else {
                    self.mode = Mode::Silk;
                    self.layer = d.layer().into();
                    self.width = d.width.replace(',', ".");
                    self.invert = d.invert;
                    self.silk = d.cells;
                    self.inspector = Inspector::Layers;
                    self.status = "Clic para colocar la imagen".into();
                }
                return Ok(());
            }
        }
        d.ready = d.render();
        Ok(())
    }
    pub(super) fn wrap_artwork<'a>(&'a self, base: Element<'a, Msg>, en: bool) -> Element<'a, Msg> {
        let Some(d) = &self.artwork else { return base };
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let mut preview = container(Space::new(360, 200));
        if let Some(p) = &d.preview {
            preview = container(
                picture(p.clone())
                    .width(360)
                    .height(200)
                    .filter_method(picture::FilterMethod::Nearest),
            );
        }
        let preview = preview
            .width(360)
            .height(200)
            .style(|_| container::Style::default().background(rgb(0x111820)))
            .id(container::Id::new("silk-preview"));
        let field = |label: &'static str, value: &str, step: Step, action: fn(String) -> Action| {
            row![
                text(label).size(13).width(151),
                input("", value, step, move |s| event(action(s))).style(field_style)
            ]
            .align_y(Center)
        };
        let enabled = d.ready.is_ok();
        let status = match &d.ready {
            Ok(msg) => text(msg),
            Err((a, b)) => text(tr(a, b)).color(RED),
        };
        let fields = column![
            text(tr(
                "Import silkscreen image",
                "Importar imagen de serigrafía"
            ))
            .size(16),
            preview,
            text(tr(
                "White areas print as ink. Black areas stay clear.",
                "El blanco se imprime. El negro queda sin tinta."
            ))
            .size(13),
            row![
                text(tr("Layer", "Capa")).size(13).width(151),
                pick_list(["F.SilkS", "B.SilkS"], Some(d.layer()), |s| event(
                    Action::Back(s == "B.SilkS")
                ))
                .width(Fill)
                .text_size(13)
            ]
            .align_y(Center),
            field(
                tr("Width (mm)", "Ancho (mm)"),
                &d.width,
                Step::MM.bounded(0.01, d.board[0]),
                Action::Width
            ),
            field(
                tr("Cell size (mm)", "Tamaño de celda (mm)"),
                &d.pitch,
                Step::FINE_MM.bounded(0.01, 10.),
                Action::Pitch
            ),
            field(
                tr("Threshold", "Umbral"),
                &d.threshold,
                Step::integer(0, 256),
                Action::Threshold
            ),
            checkbox(tr("Invert ink", "Invertir tinta"), d.invert)
                .on_toggle(|b| event(Action::Invert(b)))
                .text_size(13)
                .size(16),
            status.size(13),
            row![
                dialog_button(
                    tr("Place…", "Colocar…"),
                    enabled.then(|| event(Action::Place)),
                    false
                ),
                horizontal_space(),
                dialog_button(
                    tr("Cancel", "Cancelar"),
                    Some(Msg::Physical(Event::Esc)),
                    false
                ),
                container(dialog_button(
                    tr("OK", "Aceptar"),
                    enabled.then(|| event(Action::Center)),
                    true
                ))
                .id(container::Id::new("silk-center"))
            ]
            .spacing(7)
        ]
        .spacing(10)
        .width(360);
        pcb_properties::modal(base, fields.into(), 406, 552)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threshold_bounds_no_ink_transparency_and_grid_limit() {
        let src = RgbaImage::from_raw(
            4,
            1,
            vec![
                0, 0, 0, 0, 127, 127, 127, 128, 128, 128, 128, 255, 255, 255, 255, 255,
            ],
        )
        .unwrap();
        let mut draft = Draft::new(src, [50., 30.], false);
        draft.width = "4".into();
        draft.pitch = "1".into();
        assert!(draft.render().is_ok());
        let c = draft.cells.as_ref().unwrap();
        assert_eq!(c.rectangles(false), [[1, 0, 1, 1]]);
        assert_eq!(c.rectangles(true), [[2, 0, 2, 1]]);
        draft.threshold = "0".into();
        assert!(draft.render().is_err() && draft.preview.is_none());
        draft.threshold = "256".into();
        assert!(draft.render().is_ok());
        assert_eq!(
            draft.cells.as_ref().unwrap().rectangles(false),
            [[1, 0, 3, 1]]
        );
        draft.width = "10.25".into();
        draft.pitch = "0,01".into();
        assert!(draft.render().is_err() && draft.preview.is_none());
    }
    #[test]
    fn top_bottom_ink_placements_use_same_cells_and_restore_on_undo() {
        let tmp = tempfile::tempdir().unwrap();
        let src = RgbaImage::from_fn(40, 20, |x, y| {
            image::Rgba(if x < 10 || x > 30 && y > 5 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            })
        });
        let path = tmp.path().join("input.png");
        src.save(&path).unwrap();
        let mut w = Workspace::new_pcb().unwrap();
        let before = w.bytes().unwrap();
        w.open_artwork(&path).unwrap();
        w.handle(Event::Esc).unwrap();
        assert_eq!(w.bytes().unwrap(), before);
        let [x, y, u, v] = w.board_outline().unwrap();
        for back in [false, true] {
            w.open_artwork(&path).unwrap();
            for a in [
                Action::Width("12".into()),
                Action::Pitch("0.3".into()),
                Action::Back(back),
                Action::Center,
            ] {
                w.handle(Event::Artwork(a)).unwrap();
            }
            let edit = w.edits.last().unwrap();
            assert_eq!(edit.json["x_mm"], (x + u) / 2.);
            assert_eq!(edit.json["y_mm"], (y + v) / 2.);
            assert_eq!(
                edit.json["rectangles"],
                json!([[0, 0, 10, 20], [31, 6, 9, 14]])
            );
            assert_eq!(edit.shapes[0].points[0].0 < (x + u) / 2., !back);
        }
        let bytes = w.bytes().unwrap();
        let copy = Workspace::from_bytes("copy.kpcb".into(), bytes.clone(), false).unwrap();
        assert_eq!(copy.board()["silk_images"][1]["layer"], "B.SilkS");
        crate::tests::fixture("silk33.kpcb", &bytes);
        crate::tests::fixture("silk33.png", &std::fs::read(path).unwrap());
        w.event(Event::Undo);
        w.event(Event::Undo);
        assert_eq!(w.bytes().unwrap(), before);
        w.event(Event::Redo);
        w.event(Event::Redo);
        assert_eq!(w.bytes().unwrap(), bytes);
    }
}
