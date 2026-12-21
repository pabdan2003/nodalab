//! One-page, vector RGB Bode plot, in logical points, independent of the OS.
//! Standard PDF fonts are supplied by the reader, never copied or shipped.
//! Do not send plot backgrounds to the schematic's native print pipeline.
use super::*;
use std::fmt::Write as _;

struct Paper {
    ops: String,
    error: Option<String>,
    panel_y: f32,
}

impl Paper {
    fn ink(&mut self, c: Color, stroke: bool) {
        let _ = writeln!(
            self.ops,
            "{:.4} {:.4} {:.4} {}",
            c.r,
            c.g,
            c.b,
            if stroke { "RG" } else { "rg" }
        );
    }
}

// Symbol codes are Adobe Symbol's built-in encoding. A ToUnicode map keeps
// the actual math characters available to copy/search, including the minus.
const SYMBOLS: &[(char, u8, f32)] = &[
    ('√', 0xd6, 0.55),
    ('−', 0x2d, 0.55),
    ('Ω', b'W', 0.77),
    ('μ', b'm', 0.58),
    ('π', b'p', 0.55),
    ('Δ', b'D', 0.61),
    ('α', b'a', 0.63),
    ('β', b'b', 0.55),
    ('φ', b'f', 0.52),
    ('θ', b'q', 0.52),
    ('ω', b'w', 0.69),
    ('λ', b'l', 0.55),
    ('∞', 0xa5, 0.71),
    ('≤', 0xa3, 0.55),
    ('≥', 0xb3, 0.55),
];
fn glyph(ch: char) -> Option<(bool, u8, f32)> {
    if (' '..='~').contains(&ch) || ('\u{a0}'..='ÿ').contains(&ch) {
        Some((false, ch as u8, 0.6))
    } else if let Some((_, code, width)) = SYMBOLS.iter().find(|g| g.0 == ch) {
        Some((true, *code, *width))
    } else {
        Some((
            false,
            match ch {
                '–' => 0x96,
                '—' => 0x97,
                '‘' => 0x91,
                '’' => 0x92,
                '“' => 0x93,
                '”' => 0x94,
                '…' => 0x85,
                '•' => 0x95,
                '€' => 0x80,
                '\t' | '\r' | '\n' => b' ',
                _ => return None,
            },
            0.6,
        ))
    }
}

impl Painter for Paper {
    fn rectangle(&mut self, at: Point, size: Size, color: Color) {
        let Some(c) = paper_rect(color) else { return };
        self.ink(c, false);
        let _ = writeln!(
            self.ops,
            "{:.3} {:.3} {:.3} {:.3} re f",
            at.x,
            at.y + self.panel_y,
            size.width,
            size.height
        );
    }

    fn stroke_path(&mut self, path: &Shape, stroke: Stroke<'_>) {
        use canvas::path::lyon_path::Event;
        let canvas::Style::Solid(color) = stroke.style else {
            return;
        };
        self.ink(paper_trace(color), true);
        let _ = write!(self.ops, "{:.3} w [", stroke.width);
        for d in stroke.line_dash.segments {
            let _ = write!(self.ops, "{d:.3} ");
        }
        self.ops.push_str("] 0 d\n");
        let dy = self.panel_y;
        for e in path.raw().iter() {
            match e {
                Event::Begin { at } => {
                    let _ = writeln!(self.ops, "{:.3} {:.3} m", at.x, at.y + dy);
                }
                Event::Line { to, .. } => {
                    let _ = writeln!(self.ops, "{:.3} {:.3} l", to.x, to.y + dy);
                }
                Event::Cubic {
                    ctrl1, ctrl2, to, ..
                } => {
                    let _ = writeln!(
                        self.ops,
                        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                        ctrl1.x,
                        ctrl1.y + dy,
                        ctrl2.x,
                        ctrl2.y + dy,
                        to.x,
                        to.y + dy
                    );
                }
                Event::Quadratic { from, ctrl, to } => {
                    let a = from + (ctrl - from) * (2. / 3.);
                    let b = to + (ctrl - to) * (2. / 3.);
                    let _ = writeln!(
                        self.ops,
                        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                        a.x,
                        a.y + dy,
                        b.x,
                        b.y + dy,
                        to.x,
                        to.y + dy
                    );
                }
                Event::End { close: true, .. } => self.ops.push_str("h\n"),
                _ => {}
            }
        }
        self.ops.push_str("S\n");
    }

    fn label(&mut self, label: canvas::Text) {
        use iced::alignment::Horizontal;
        let sz = label.size.0;
        let mut width = 0.;
        let base = if label.font.weight == iced::font::Weight::Bold {
            "FB"
        } else {
            "FR"
        };
        let mut runs = String::new();
        let mut last = "";
        for ch in label.content.chars() {
            let Some((symbol, code, advance)) = glyph(ch) else {
                self.error.get_or_insert_with(||format!("The PDF font cannot display {ch:?} (U+{:04X}). Use SVG to keep the label. / La fuente del PDF no admite ese carácter; usá SVG.",ch as u32));
                return;
            };
            width += advance * sz;
            let font = if symbol { "FS" } else { base };
            if font != last {
                if !last.is_empty() {
                    runs.push_str("> Tj ");
                }
                let _ = write!(runs, "/{font} {sz:.3} Tf <");
                last = font;
            }
            let _ = write!(runs, "{code:02X}");
        }
        if last.is_empty() {
            return;
        }
        runs.push_str("> Tj");
        let x = label.position.x
            - match label.horizontal_alignment {
                Horizontal::Center => width * 0.5,
                Horizontal::Right => width,
                _ => 0.,
            };
        let y = self.panel_y + label.position.y + 0.87 * sz;
        self.ink(paper_label(label.color), false);
        let _ = writeln!(self.ops, "BT 1 0 0 -1 {x:.3} {y:.3} Tm {runs} ET");
    }
}

fn stream(body: &str) -> String {
    format!("<< /Length {} >>\nstream\n{}\nendstream", body.len(), body)
}
fn document(ops: &str) -> Vec<u8> {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /NodalabSymbol def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
    );
    let _ = writeln!(cmap, "{} beginbfchar", SYMBOLS.len());
    for &(ch, c, _) in SYMBOLS {
        let _ = writeln!(cmap, "<{c:02X}> <{:04X}>", ch as u32);
    }
    cmap.push_str("endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend end");
    let page = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /FR 5 0 R /FB 6 0 R /FS 7 0 R >> >> /Contents 4 0 R >>",
        FIGURE_SIZE.width, FIGURE_SIZE.height
    );
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        &page,
        &stream(ops),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Symbol /ToUnicode 8 0 R >>",
        &stream(&cmap),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (n, obj) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        let _ = writeln!(pdf, "{} 0 obj\n{obj}\nendobj", n + 1);
    }
    let xref = pdf.len();
    let _ = writeln!(pdf, "xref\n0 {}\n0000000000 65535 f ", offsets.len() + 1);
    for off in offsets {
        let _ = writeln!(pdf, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
        objs.len() + 1
    );
    pdf.into_bytes()
}

pub(in crate::dialogs::sweep) fn write_plot(
    path: &std::path::Path,
    s: &Sweep,
    appearance: &Appearance,
    english: bool,
    paint: impl FnMut(usize, &mut dyn Painter, Rectangle),
) -> Result<(), String> {
    let mut p = Paper {
        ops: format!("q 1 0 0 -1 0 {} cm\n", FIGURE_SIZE.height),
        error: None,
        panel_y: 0.,
    };
    draw_paper_panels(&mut p, s, appearance, english, |p, y| p.panel_y = y, paint);
    if let Some(e) = p.error {
        return Err(e);
    }
    p.ops.push_str("Q\n");
    atomic_write(path, &document(&p.ops))
}
