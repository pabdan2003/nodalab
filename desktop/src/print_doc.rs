//! The print job is generated from the document, never from a screenshot.
use super::*;
use iced::{
    Point, Rectangle, alignment, font,
    widget::{canvas, image},
};
use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    ptr::NonNull,
};

#[repr(C)]
struct Segment {
    op: u32,
    coordinates: [f32; 6],
}

pub(crate) struct PdfFrame(NonNull<c_void>);

impl PdfFrame {
    fn open(path: &Path, title: &str) -> Result<Self, String> {
        let path = path_string(path)?;
        let title = c_title(title);
        let ctx = unsafe { nodalab_pdf_open(path.as_ptr(), title.as_ptr()) };
        NonNull::new(ctx)
            .map(Self)
            .ok_or_else(|| "Could not create the PDF file.".into())
    }

    pub(crate) fn transform(&mut self, op: i32, x: f32, y: f32) {
        unsafe {
            nodalab_pdf_transform(self.0.as_ptr(), op, x, y);
        }
    }

    pub(crate) fn fill(&mut self, path: &canvas::Path, fill: canvas::Fill) {
        let mode = i32::from(matches!(fill.rule, canvas::fill::Rule::EvenOdd));
        self.path(path, fill.style, mode, canvas::Stroke::default());
    }
    pub(crate) fn stroke(&mut self, path: &canvas::Path, stroke: canvas::Stroke<'_>) {
        self.path(path, stroke.style, 2, stroke);
    }

    fn path(
        &mut self,
        path: &canvas::Path,
        style: canvas::Style,
        mode: i32,
        stroke: canvas::Stroke<'_>,
    ) {
        use canvas::path::lyon_path::Event;
        let segments = path
            .raw()
            .iter()
            .filter_map(|event| {
                let (op, coordinates) = match event {
                    Event::Begin { at } => (0, [at.x, at.y, 0., 0., 0., 0.]),
                    Event::Line { to, .. } => (1, [to.x, to.y, 0., 0., 0., 0.]),
                    Event::Quadratic { ctrl, to, .. } => (2, [ctrl.x, ctrl.y, to.x, to.y, 0., 0.]),
                    Event::Cubic {
                        ctrl1, ctrl2, to, ..
                    } => (3, [ctrl1.x, ctrl1.y, ctrl2.x, ctrl2.y, to.x, to.y]),
                    Event::End { close: true, .. } => (4, [0.; 6]),
                    Event::End { close: false, .. } => return None,
                };
                coordinates
                    .iter()
                    .all(|value| value.is_finite())
                    .then_some(Segment { op, coordinates })
            })
            .collect::<Vec<_>>();
        // Print uses the neutral palette and static symbols. In particular,
        // the live LED gradient is not passed into this document renderer.
        let color = match style {
            canvas::Style::Solid(c) => c,
            canvas::Style::Gradient(canvas::gradient::Gradient::Linear(gradient)) => gradient
                .stops
                .iter()
                .flatten()
                .next()
                .map_or(Color::BLACK, |stop| stop.color),
        };
        let cap = match stroke.line_cap {
            canvas::LineCap::Butt => 0,
            canvas::LineCap::Round => 1,
            canvas::LineCap::Square => 2,
        };
        let join = match stroke.line_join {
            canvas::LineJoin::Miter => 0,
            canvas::LineJoin::Round => 1,
            canvas::LineJoin::Bevel => 2,
        };
        let dashes = stroke.line_dash.segments;
        unsafe {
            nodalab_pdf_path(
                self.0.as_ptr(),
                segments.as_ptr(),
                segments.len(),
                grayscale(color),
                color.a,
                stroke.width,
                mode,
                cap,
                join,
                dashes.as_ptr(),
                dashes.len(),
                stroke.line_dash.offset,
            );
        }
    }

    pub(crate) fn text(&mut self, text: canvas::Text) {
        let h = match text.horizontal_alignment {
            alignment::Horizontal::Left => 0,
            alignment::Horizontal::Center => 1,
            alignment::Horizontal::Right => 2,
        };
        let v = match text.vertical_alignment {
            alignment::Vertical::Top => 0,
            alignment::Vertical::Center => 1,
            alignment::Vertical::Bottom => 2,
        };
        let mono = matches!(
            text.font.family,
            font::Family::Monospace | font::Family::Name("Menlo")
        );
        let bold = matches!(
            text.font.weight,
            font::Weight::Semibold
                | font::Weight::Bold
                | font::Weight::ExtraBold
                | font::Weight::Black
        );
        unsafe {
            nodalab_pdf_text(
                self.0.as_ptr(),
                text.content.as_ptr(),
                text.content.len(),
                text.position.x,
                text.position.y,
                text.size.0,
                grayscale(text.color),
                text.color.a,
                h,
                v,
                i32::from(mono),
                i32::from(bold),
            );
        }
    }

    pub(crate) fn image(&mut self, bounds: Rectangle, image: &image::Handle) {
        if let image::Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = image
            && pixels.len() == *width as usize * *height as usize * 4
        {
            unsafe {
                nodalab_pdf_image(
                    self.0.as_ptr(),
                    pixels.as_ptr(),
                    *width,
                    *height,
                    bounds.x,
                    bounds.y,
                    bounds.width,
                    bounds.height,
                );
            }
        }
    }
}

impl Drop for PdfFrame {
    fn drop(&mut self) {
        unsafe { nodalab_pdf_close(self.0.as_ptr()) }
    }
}

fn path_string(path: &Path) -> Result<CString, String> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| "Invalid PDF path.".into())
}
fn c_title(title: &str) -> CString {
    CString::new(title.replace('\0', "")).unwrap_or_default()
}
fn grayscale(color: Color) -> f32 {
    (0.299 * color.r + 0.587 * color.g + 0.114 * color.b).clamp(0., 1.)
}

fn page_layout(s: &Value, points: Pt) -> (Point, f64) {
    let (w, h) = board::paper_halves(s);
    let (mut low, mut high) = ((-w, -h), (w, h));
    let mut include = |(x, y): Pt, pad: f64| {
        if x.is_finite() && y.is_finite() {
            low.0 = low.0.min(x - pad);
            low.1 = low.1.min(y - pad);
            high.0 = high.0.max(x + pad);
            high.1 = high.1.max(y + pad);
        }
    };
    for c in parts(s) {
        let label_margin = (name(c).chars().count() as f64 * 3.5 + 8.).max(60.);
        include(pos(c), label_margin);
        for p in pins(c) {
            include(p, 12.);
        }
    }
    for p in wires(s).iter().flat_map(wire) {
        include(p, 2.);
    }
    for m in probes::markers(s) {
        if let Some((x, y)) = m.target.point(s) {
            include((x + m.offset.0, y + m.offset.1), 55.);
        }
    }
    let scale = (points.0 / (high.0 - low.0)).min(points.1 / (high.1 - low.1));
    (Point::new(-low.0 as f32, -low.1 as f32), scale)
}

fn write_pdf(path: &Path, doc: &Value, title: &str, english: bool) -> Result<(), String> {
    let (w, h) = board::paper_halves(sheet(doc, 0));
    let to_points = |half| 2. * half / 7. * 72. / 25.4;
    let points = (to_points(w), to_points(h));
    let mut pdf = PdfFrame::open(path, title)?;
    for i in 0..list(doc, "sheets").len().max(1) {
        let s = sheet(doc, i);
        let (origin, scale) = page_layout(s, points);
        if !scale.is_finite() || scale <= 0. {
            return Err("Invalid drawing bounds.".to_owned());
        }
        unsafe {
            nodalab_pdf_page(pdf.0.as_ptr(), points.0, points.1, scale);
        }
        board::print_sheet(&mut pdf, s, english, origin);
        unsafe {
            nodalab_pdf_done_page(pdf.0.as_ptr());
        }
    }
    drop(pdf);
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 0) {
        Ok(())
    } else {
        Err("PDF generation produced no document.".into())
    }
}

fn export_pdf(output: &Path, doc: &Value, title: &str, english: bool) -> Result<(), String> {
    if !output
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
    {
        return Err("Use a .pdf output file.".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix(".nodalab-print-")
        .tempfile_in(parent)
        .map_err(|e| e.to_string())?;
    write_pdf(stage.path(), doc, title, english)?;
    stage.persist(output).map_err(|e| e.to_string())?;
    Ok(())
}

impl App {
    pub(super) fn schematic_print(&mut self, export: bool) {
        let title = Path::new(&self.title)
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("NODALAB");
        let result = if export {
            let Some(output) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .set_file_name(format!("{title}.pdf"))
                .save_file()
            else {
                return;
            };
            export_pdf(&output, &self.doc, title, self.english).map(|()| Some(output))
        } else {
            (|| {
                let temp = tempfile::Builder::new()
                    .prefix("nodalab-print-")
                    .suffix(".pdf")
                    .tempfile()
                    .map_err(|e| e.to_string())?;
                write_pdf(temp.path(), &self.doc, title, self.english)?;
                let path = path_string(temp.path())?;
                let title = c_title(title);
                match unsafe { nodalab_pdf_print(path.as_ptr(), title.as_ptr()) } {
                    1 | 2 => Ok(None),
                    _ => Err(self
                        .tr(
                            "Could not open the print panel.",
                            "No se pudo abrir el panel de impresión.",
                        )
                        .into()),
                }
            })()
        };
        match result {
            Ok(Some(output)) => self.notice(format!(
                "{}: {}",
                self.tr("PDF exported", "PDF exportado"),
                output.display()
            )),
            Ok(None) => {}
            Err(error) => self.fail(error),
        }
    }
}

pub(super) fn command_line(input: &Path, output: &Path) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|e| e.to_string())?;
    let doc = parse(&bytes)?;
    let title = input
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("NODALAB");
    export_pdf(output, &doc, title, true)
}

unsafe extern "C" {
    fn nodalab_pdf_open(path: *const c_char, title: *const c_char) -> *mut c_void;
    fn nodalab_pdf_page(ctx: *mut c_void, width: f64, height: f64, scale: f64);
    fn nodalab_pdf_done_page(ctx: *mut c_void);
    fn nodalab_pdf_close(ctx: *mut c_void);
    fn nodalab_pdf_transform(ctx: *mut c_void, op: i32, x: f32, y: f32);
    fn nodalab_pdf_path(
        ctx: *mut c_void,
        parts: *const Segment,
        count: usize,
        gray: f32,
        alpha: f32,
        width: f32,
        mode: i32,
        cap: i32,
        join: i32,
        dash: *const f32,
        dash_count: usize,
        dash_offset: usize,
    );
    fn nodalab_pdf_text(
        ctx: *mut c_void,
        bytes: *const u8,
        length: usize,
        x: f32,
        y: f32,
        size: f32,
        gray: f32,
        alpha: f32,
        horizontal: i32,
        vertical: i32,
        mono: i32,
        bold: i32,
    );
    fn nodalab_pdf_image(
        ctx: *mut c_void,
        rgba: *const u8,
        width: u32,
        height: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    );
    fn nodalab_pdf_print(path: *const c_char, title: *const c_char) -> i32;
    #[cfg(test)]
    fn nodalab_pdf_probe(
        path: *const c_char,
        index: usize,
        text: *const c_char,
        width: *mut f64,
        height: *mut f64,
    ) -> i32;
}

pub(crate) fn print_copper(bytes: &[u8]) -> Result<(), String> {
    let temp = tempfile::Builder::new()
        .prefix("nodalab-copper-")
        .suffix(".pdf")
        .tempfile()
        .map_err(|e| e.to_string())?;
    std::fs::write(temp.path(), bytes).map_err(|e| e.to_string())?;
    let path = path_string(temp.path())?;
    let title = c_title("NODALAB PCB");
    match unsafe { nodalab_pdf_print(path.as_ptr(), title.as_ptr()) } {
        1 | 2 => Ok(()),
        _ => Err("Could not open print panel / No se pudo abrir el panel de impresión".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf_page(path: &Path, index: usize, text: &str) -> Option<Pt> {
        let (mut width, mut height) = (0., 0.);
        let path = path_string(path).unwrap();
        let text = CString::new(text).unwrap();
        let ok = unsafe {
            nodalab_pdf_probe(path.as_ptr(), index, text.as_ptr(), &mut width, &mut height)
        };
        (ok == 1).then_some((width, height))
    }

    #[test]
    fn multipage_vector_pdf_preserves_titles_labels_and_landscape_first_sheet_size() {
        let mut part = catalog::create(&empty(), "R", (20., -20.));
        part["name"] = json!("R_PRINT_ONE");
        let mut far = catalog::create(&empty(), "V", (1600., 90.));
        far["name"] = json!("V_PRINT_SECOND");
        let doc = json!({"sheets":[
            {"paper_format":"A5","paper_visible":false,"title_block_visible":false,
             "title_block":{"title":"FIRST PRINT PAGE"},"components":[part],"wires":[]},
            {"paper_format":"A3","paper_visible":true,"title_block_visible":false,
             "title_block":{"title":"SECOND PRINT PAGE"},"components":[far],"wires":[]}
        ]});
        let original = doc.clone();
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("vector.pdf");
        export_pdf(&target, &doc, "Nodalab · test", true).unwrap();

        let (w, h) = pdf_page(&target, 0, "R_PRINT_ONE").expect("searchable reference on page 1");
        assert!(
            (w - 595.27559).abs() < 0.02 && (h - 419.527559).abs() < 0.02,
            "{w}x{h}"
        );
        let second =
            pdf_page(&target, 1, "V_PRINT_SECOND").expect("searchable reference on page 2");
        assert_eq!(second, (w, h)); // first sheet selects the print job paper
        assert!(pdf_page(&target, 0, "FIRST PRINT PAGE").is_some());
        assert!(pdf_page(&target, 1, "SECOND PRINT PAGE").is_some());
        assert!(pdf_page(&target, 1, "R_PRINT_ONE").is_none());
        assert!(pdf_page(&target, 2, "").is_none()); // no extra page
        assert_eq!(doc, original); // no visibility or design edit
        let bytes = std::fs::read(&target).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(
            !bytes
                .windows(b"/Subtype /Image".len())
                .any(|w| w == b"/Subtype /Image")
        );
    }

    #[test]
    fn print_layout_includes_content_beyond_the_paper() {
        let mut part = catalog::create(&empty(), "R", (-2300., 0.));
        part["name"] = json!("A_REFERENCE_THAT_IS_SUBSTANTIALLY_LONGER");
        let s =
            json!({"paper_format":"A4","components":[part],"wires":[line((0.,0.), (1300.,2500.))]});
        let points = (841.88976, 595.27559);
        let (origin, scale) = page_layout(&s, points);
        assert!(origin.x >= 2430.);
        assert!(origin.y >= 735.);
        assert!(((origin.y as f64 + 2500.) * scale) < points.1);
        assert!(scale < 72. / 25.4 / 7.);
    }
}
