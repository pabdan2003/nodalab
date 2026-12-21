// SPDX-License-Identifier: MIT
//! Stroke the CC0 NormStroke pen centerlines, not the pseudoclosed TTF.
use super::{Pt, num, pcb, string};
use iced::widget::canvas::path::lyon_path::geom::{
    Angle, ArcFlags, CubicBezierSegment, QuadraticBezierSegment, SvgArc, point, vector,
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::OnceLock};
use tiny_skia::{LineCap, LineJoin, PathBuilder, PathSegment, Stroke};

const SOURCE: &str = include_str!("NormStroke.svg");
const CAP_HEIGHT: f64 = 800.;
const LIMIT: usize = 250_000;
const PLACEHOLDER: char = '□';

#[derive(Clone)]
struct Glyph {
    advance: f64,
    pens: Vec<Vec<Pt>>,
}

fn attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_once(key)?
        .1
        .split_once('"')
        .map(|(value, _)| value)
}

/// The pinned data uses only absolute, explicitly separated M/L/A commands.
/// Never apply this small parser to a project or a system font.
fn dataset() -> &'static BTreeMap<char, Glyph> {
    static TABLE: OnceLock<BTreeMap<char, Glyph>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = BTreeMap::new();
        for line in SOURCE.lines().filter(|line| line.starts_with("<glyph ")) {
            let unicode = attr(line, " unicode=\"").expect("pinned glyph Unicode");
            let ch = match unicode {
                "&lt;" => '<',
                "&gt;" => '>',
                "&amp;" => '&',
                "&quot;" => '"',
                "&apos;" => '\'',
                _ => {
                    let mut chars = unicode.chars();
                    let ch = chars.next().expect("pinned glyph is not empty");
                    assert!(chars.next().is_none(), "pinned glyph has one code point");
                    ch
                }
            };
            let advance = attr(line, " horiz-adv-x=\"")
                .expect("pinned glyph advance")
                .parse::<f64>()
                .expect("pinned glyph advance is numeric");
            let mut tokens = attr(line, " d=\"")
                .unwrap_or_default()
                .split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|t| !t.is_empty());
            let mut pens: Vec<Vec<Pt>> = Vec::new();
            while let Some(command) = tokens.next() {
                let mut next = || {
                    tokens
                        .next()
                        .and_then(|t| t.parse::<f64>().ok())
                        .expect("pinned glyph path number")
                };
                match command {
                    "M" => pens.push(vec![(next(), next())]),
                    "L" => pens
                        .last_mut()
                        .expect("line has a starting point")
                        .push((next(), next())),
                    "A" => {
                        let (rx, ry, turn) = (next(), next(), next());
                        let (large_arc, sweep) = (next() != 0., next() != 0.);
                        let (x, y) = (next(), next());
                        let pen = pens.last_mut().expect("arc has a starting point");
                        let &(u, v) = pen.last().expect("arc starts on a pen stroke");
                        let arc = SvgArc {
                            from: point(u, v),
                            to: point(x, y),
                            radii: vector(rx, ry),
                            x_rotation: Angle::degrees(turn),
                            flags: ArcFlags { large_arc, sweep },
                        };
                        arc.for_each_flattened(0.24, &mut |line| pen.push((line.to.x, line.to.y)));
                        // Exact endpoints preserve closed loops and avoid tiny
                        // gaps due to the endpoint-to-center arc calculation.
                        *pen.last_mut().unwrap() = (x, y);
                    }
                    _ => panic!("unknown path command in the pinned NormStroke asset"),
                }
            }
            map.insert(ch, Glyph { advance, pens });
        }
        assert_eq!(map.len(), 324, "unmodified upstream glyph inventory");
        let mu = map[&'μ'].clone();
        map.insert('µ', mu);
        for (ch, base) in [('¿', '?'), ('¡', '!')] {
            let mut glyph = map[&base].clone();
            for p in glyph.pens.iter_mut().flatten() {
                *p = (glyph.advance - p.0, CAP_HEIGHT - p.1);
            }
            map.insert(ch, glyph);
        }
        // Upstream advertises printable ASCII, but the pinned file omits
        // these three characters. Draw them directly; do not borrow a font.
        for (ch, advance, pen) in [
            ('^', 560., vec![(120., 460.), (280., 660.), (440., 460.)]),
            ('`', 400., vec![(130., 760.), (250., 640.)]),
            ('|', 400., vec![(200., -160.), (200., 760.)]),
        ] {
            map.insert(
                ch,
                Glyph {
                    advance,
                    pens: vec![pen],
                },
            );
        }
        map.insert(
            '°',
            Glyph {
                advance: 400.,
                pens: vec![
                    (0..=48)
                        .map(|i| {
                            let (s, c) =
                                (f64::from(i % 48) * std::f64::consts::TAU / 48.).sin_cos();
                            (200. + c * 80., 680. + s * 80.)
                        })
                        .collect(),
                ],
            },
        );
        map
    })
}

pub(super) fn unsupported(raw: &Value) -> Vec<char> {
    let mut missing = Vec::new();
    for ch in string(raw, "text")
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
    {
        if !dataset().contains_key(&ch) && !missing.contains(&ch) {
            missing.push(ch);
            if missing.len() == 8 {
                break;
            }
        }
    }
    missing
}

pub(super) fn contours(raw: &Value) -> Result<Vec<Vec<Pt>>, String> {
    let label = string(raw, "text");
    let table = dataset();
    let size = num(raw, "size_mm", 2.);
    let width = num(raw, "width_mm", 0.15);
    if label.len() > 8192 || !(0.0..=10000.).contains(&size) || !(0.0..=1000.).contains(&width) {
        return Err("Invalid NormStroke label dimensions or length".into());
    }
    if size < 0.00001 || label.trim().is_empty() {
        return Ok(vec![]);
    }
    let scale = size / CAP_HEIGHT;
    let stroke = Stroke {
        width: if width >= 0.00001 { width as f32 } else { 0.15 },
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let mut path = PathBuilder::new();
    let (mut dx, mut dy) = (0., 0.);
    let mut points = 0usize;
    for ch in label.chars() {
        if ch == '\n' {
            dy += size * 1.5;
            dx = 0.;
            continue;
        }
        if ch == '\r' {
            continue;
        }
        if ch == '\t' {
            dx += table[&' '].advance * scale * 4.;
            continue;
        }
        let glyph = table.get(&ch).unwrap_or(&table[&PLACEHOLDER]);
        for pen in &glyph.pens {
            let (&first, rest) = pen.split_first().expect("glyph starts with a pen move");
            let mm = |(x, y): Pt| ((dx + x * scale) as f32, (dy - y * scale) as f32);
            let (x, y) = mm(first);
            path.move_to(x, y);
            let closed = rest.last().is_some_and(|p| *p == first);
            for &p in &rest[..rest.len() - usize::from(closed)] {
                let (x, y) = mm(p);
                path.line_to(x, y);
            }
            if closed {
                path.close();
            }
            points += pen.len();
            if points > LIMIT {
                return Err("NormStroke label exceeds the vector contour limit".into());
            }
        }
        dx += glyph.advance * scale;
    }

    let Some(ink) = path.finish().and_then(|path| path.stroke(&stroke, 4.)) else {
        return Ok(vec![]);
    };
    let (x, y) = pcb::mm(raw);
    let (sin, cos) = num(raw, "angle", 0.).to_radians().sin_cos();
    let back = raw["layer"] == "B.SilkS";
    let place = |p: tiny_skia::Point| {
        let (u, v) = (f64::from(p.x) * if back { -1. } else { 1. }, f64::from(p.y));
        (x + u * cos - v * sin, y + u * sin + v * cos)
    };
    let t = 0.005_f32.min(size as f32 / 600.);
    let mut rings = Vec::new();
    let mut ring = Vec::new();
    let mut last = point(0., 0.);
    let mut count = 0usize;
    let lyon = |p: tiny_skia::Point| point(p.x, p.y);
    for segment in ink.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                if ring.len() >= 3 {
                    rings.push(std::mem::take(&mut ring));
                }
                ring.clear();
                ring.push(place(p));
                last = lyon(p);
            }
            PathSegment::LineTo(p) => {
                ring.push(place(p));
                last = lyon(p);
                count += 1;
            }
            PathSegment::QuadTo(ctrl, p) => {
                QuadraticBezierSegment {
                    from: last,
                    ctrl: lyon(ctrl),
                    to: lyon(p),
                }
                .for_each_flattened(t, &mut |line| {
                    ring.push(place(tiny_skia::Point::from_xy(line.to.x, line.to.y)));
                    count += 1;
                });
                last = lyon(p);
            }
            PathSegment::CubicTo(c1, c2, p) => {
                CubicBezierSegment {
                    from: last,
                    ctrl1: lyon(c1),
                    ctrl2: lyon(c2),
                    to: lyon(p),
                }
                .for_each_flattened(t, &mut |line| {
                    ring.push(place(tiny_skia::Point::from_xy(line.to.x, line.to.y)));
                    count += 1;
                });
                last = lyon(p);
            }
            PathSegment::Close if ring.len() >= 3 => rings.push(std::mem::take(&mut ring)),
            PathSegment::Close => ring.clear(),
        }
        if count > LIMIT {
            return Err("NormStroke label exceeds the vector contour limit".into());
        }
    }
    if ring.len() >= 3 {
        rings.push(ring);
    }
    Ok(rings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normstroke_data_preserves_printable_ascii_spanish_and_engineering_units() {
        let map = dataset();
        assert_eq!(map.len(), 331);
        for ch in (' '..='~').chain("áéíóúüñÁÉÍÓÚÜÑ¿¡μµΩ±×°".chars()) {
            assert!(map.contains_key(&ch), "missing guaranteed character {ch}");
        }
        let label = json!({"text":"R100: ¡Señal, 10 μF / 10 µF, ±100 Ω, 20 °C!"});
        assert!(unsupported(&label).is_empty());
        assert_eq!(map[&'μ'].pens, map[&'µ'].pens);
        assert!(!contours(&label).unwrap().is_empty());
        let unknown = json!({"text":"🪐水🪐"});
        assert_eq!(unsupported(&unknown), vec!['🪐', '水']);
        assert_eq!(
            contours(&unknown).unwrap(),
            contours(&json!({"text":"□□□"})).unwrap()
        );
    }

    #[test]
    fn normstroke_preserves_stroke_width_counters_and_back_side_rotation() {
        let glyph = json!({"text":"O","size_mm":2.,"width_mm":0.22});
        let front = contours(&glyph).unwrap();
        assert!(
            front.len() >= 2,
            "O has an outside and a counter, not a solid disk"
        );
        let area = |ring: &[Pt]| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(&(x, y), &(u, v))| x * v - u * y)
                .sum::<f64>()
                / 2.
        };
        assert!(
            front.iter().any(|ring| area(ring) > 0.) && front.iter().any(|ring| area(ring) < 0.)
        );
        let mut edited = glyph;
        edited["layer"] = json!("B.SilkS");
        edited["x_mm"] = json!(7.);
        edited["y_mm"] = json!(12.);
        edited["angle"] = json!(90.);
        let back = contours(&edited).unwrap();
        assert_eq!(front.len(), back.len());
        for ((x, y), (u, v)) in front.into_iter().flatten().zip(back.into_iter().flatten()) {
            assert!((u - (7. - y)).abs() < 1e-9 && (v - (12. - x)).abs() < 1e-9);
        }
        let bounds = |width| {
            // NormStroke capital I has a single vertical pen path.
            contours(&json!({"text":"I","size_mm":2.,"width_mm":width}))
                .unwrap()
                .into_iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], (x, _)| {
                    [lo.min(x), hi.max(x)]
                })
        };
        let [a, b] = bounds(0.32);
        let [x, y] = bounds(0.15);
        assert!(
            ((b - a) - (y - x) - 0.17).abs() < 0.005,
            "physical line width is kept in millimetres"
        );
    }
}
