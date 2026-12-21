//! Attach values to the visible portion of their own vector after pan/zoom.
use iced::{Color, Point, Rectangle, Size, Vector};

#[derive(Clone, Copy, Debug)]
pub(super) struct Edge {
    pub a: Point,
    pub b: Point,
}

impl Edge {
    pub fn new(a: Point, b: Point) -> Self {
        Self { a, b }
    }

    fn at(self, t: f32) -> Point {
        self.a + (self.b - self.a) * t
    }

    fn nearest(self, p: Point) -> Point {
        let d = self.b - self.a;
        let square = dot(d, d);
        self.at(if square > 0. {
            (dot(p - self.a, d) / square).clamp(0., 1.)
        } else {
            0.
        })
    }

    /// Clip a segment to a rectangular viewport. Also handles a collapsed
    /// arrow (eg. Q = 0 at the endpoint of P).
    fn visible(self, rect: Rectangle) -> Option<Self> {
        let mut low = 0.0f32;
        let mut high = 1.0f32;
        for (a, b, min, max) in [
            (self.a.x, self.b.x, rect.x, rect.x + rect.width),
            (self.a.y, self.b.y, rect.y, rect.y + rect.height),
        ] {
            let d = b - a;
            if ![a, d].iter().all(|x| x.is_finite()) {
                return None;
            }
            if d.abs() < 1e-6 {
                if a < min || a > max {
                    return None;
                }
            } else {
                let s = (min - a) / d;
                let t = (max - a) / d;
                low = low.max(s.min(t));
                high = high.min(s.max(t));
                if low > high {
                    return None;
                }
            }
        }
        Some(Self::new(self.at(low), self.at(high)))
    }

    pub fn outside(self, inside: Point, fallback: Vector) -> Vector {
        let d = self.b - self.a;
        let len = d.x.hypot(d.y);
        if len <= 1. {
            return fallback;
        }
        let normal = Vector::new(-d.y / len, d.x / len);
        let inside = dot(inside - self.a, normal);
        if inside.abs() < 0.3 {
            if dot(normal, fallback) >= 0. {
                normal
            } else {
                -normal
            }
        } else if inside > 0. {
            -normal
        } else {
            normal
        }
    }
}

fn dot(a: Vector, b: Vector) -> f32 {
    a.x * b.x + a.y * b.y
}

pub(super) struct Label {
    pub text: String,
    pub edge: Edge,
    pub normal: Vector,
    pub ink: Color,
}

#[derive(Clone, Copy)]
pub(super) struct Placed<'a> {
    pub label: &'a Label,
    pub rect: Rectangle,
    pub size: f32,
    pub anchor: Point,
}

impl Placed<'_> {
    pub fn label_edge(&self) -> Point {
        let r = self.rect;
        Point::new(
            self.anchor.x.clamp(r.x, r.x + r.width),
            self.anchor.y.clamp(r.y, r.y + r.height),
        )
    }
}

/// Prefer the outside of the triangle, then slide along the same visible
/// segment or switch sides. Never pin labels to fixed screen coordinates.
pub(super) fn place(size: Size, labels: &[Label]) -> Vec<Placed<'_>> {
    const MARGIN: f32 = 4.;
    let viewport = Rectangle::with_size(size);
    let edges: Vec<_> = labels.iter().map(|l| l.edge.visible(viewport)).collect();
    let mut ranked = Vec::with_capacity(labels.len());
    for (label, visible) in labels.iter().zip(&edges) {
        let Some(visible) = visible else {
            ranked.push(Vec::new());
            continue;
        };
        let mut candidates = Vec::new();
        let samples: &[f32] = if visible.a.distance(visible.b) < 1. {
            &[0.55]
        } else {
            &[0.55, 0.38, 0.72, 0.23, 0.86, 0.08, 0.97, -0.08, 1.08]
        };
        for size_px in [13.0, 11.0] {
            // Canvas uses a monospaced face. Leave a few extra logical pixels
            // around its widest SI glyphs.
            let width = label.text.chars().count() as f32 * size_px * 0.63 + 8.;
            let height = size_px + 8.;
            if width + 2. * MARGIN > size.width || height + 2. * MARGIN > size.height {
                continue;
            }
            for &t in samples {
                let at = visible.at(t);
                for side in [1.0, -1.0] {
                    let n = label.normal * side;
                    let radius = (n.x.abs() * width + n.y.abs() * height) * 0.5;
                    for gap in [4., 10., 17.] {
                        let ideal = at + n * (radius + gap);
                        let center = Point::new(
                            ideal
                                .x
                                .clamp(MARGIN + width * 0.5, size.width - MARGIN - width * 0.5),
                            ideal
                                .y
                                .clamp(MARGIN + height * 0.5, size.height - MARGIN - height * 0.5),
                        );
                        let rect = Rectangle::new(
                            Point::new(center.x - width * 0.5, center.y - height * 0.5),
                            Size::new(width, height),
                        );
                        let placed = Placed {
                            label,
                            rect,
                            size: size_px,
                            anchor: visible.nearest(center),
                        };
                        if placed.anchor.distance(placed.label_edge()) > 25. {
                            continue;
                        }
                        let hits = edges
                            .iter()
                            .flatten()
                            .filter(|e| e.visible(rect).is_some())
                            .count();
                        let cost = hits as f32 * 130.
                            + (t - 0.55f32).abs() * 23.
                            + gap
                            + ideal.distance(center) * 2.
                            + if side < 0. { 8. } else { 0. }
                            + (13. - size_px) * 11.;
                        candidates.push((cost, placed));
                    }
                }
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        ranked.push(candidates.into_iter().map(|(_, p)| p).collect::<Vec<_>>());
    }
    // When P and S′ share a line (unity correction), greedily centering P
    // can leave no place for S′. Use a small bounded search for all values.
    // The auxiliary angle never displaces a power value.
    let required: Vec<_> = (0..labels.len())
        .filter(|&i| !labels[i].text.starts_with('φ') && !ranked[i].is_empty())
        .collect();
    let mut constrained = required.clone();
    constrained.sort_by_key(|&i| ranked[i].len());
    let mut placed = Vec::new();
    if !assign(&ranked, &constrained, &mut placed, &mut 600) {
        for &i in &required {
            if let Some(&p) = ranked[i].iter().find(|p| fits(p, &placed)) {
                placed.push(p);
            }
        }
    }
    for (i, _) in labels
        .iter()
        .enumerate()
        .filter(|(_, l)| l.text.starts_with('φ'))
    {
        if let Some(&p) = ranked[i].iter().find(|p| fits(p, &placed)) {
            placed.push(p);
        }
    }
    placed
}

fn fits(p: &Placed<'_>, used: &[Placed<'_>]) -> bool {
    !used.iter().any(|l| l.rect.expand(2.0).intersects(&p.rect))
}

fn assign<'a>(
    ranked: &[Vec<Placed<'a>>],
    pending: &[usize],
    used: &mut Vec<Placed<'a>>,
    budget: &mut usize,
) -> bool {
    let Some((&first, rest)) = pending.split_first() else {
        return true;
    };
    for &p in &ranked[first] {
        if *budget == 0 {
            return false;
        }
        if fits(&p, used) {
            *budget -= 1;
            used.push(p);
            if assign(ranked, rest, used, budget) {
                return true;
            }
            used.pop();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(o: Point, e: Point, a: Point, target: Option<Point>) -> Vec<Label> {
        let s = Edge::new(o, a);
        let make = |text: &str, edge, normal| Label {
            text: text.into(),
            edge,
            normal,
            ink: Color::WHITE,
        };
        let mut labels = vec![
            make("Q = −8.660 kVar", Edge::new(e, a), Vector::new(1., 0.)),
            make(
                "P = 5.000 kW",
                Edge::new(o, e),
                Vector::new(0., if a.y > e.y { -1. } else { 1. }),
            ),
            make("S = 10.00 kVA", s, s.outside(e, Vector::new(0., -1.))),
        ];
        if let Some(target) = target {
            let corrected = Edge::new(o, target);
            labels.push(make(
                "S′ = 5.000 kVA",
                corrected,
                corrected.outside(a, Vector::new(0., -1.)),
            ));
        }
        labels
    }

    fn check(size: Size, labels: &[Label], count: usize) {
        let placed = place(size, labels);
        assert_eq!(
            placed.len(),
            count,
            "{:?}",
            placed
                .iter()
                .map(|l| (&l.label.text, l.rect))
                .collect::<Vec<_>>()
        );
        let viewport = Rectangle::with_size(size);
        for (i, l) in placed.iter().enumerate() {
            assert!(viewport.contains(Point::new(l.rect.x, l.rect.y)));
            assert!(viewport.contains(Point::new(
                l.rect.x + l.rect.width,
                l.rect.y + l.rect.height
            )));
            assert!(!placed[..i].iter().any(|p| p.rect.intersects(&l.rect)));
            assert!(l.anchor.distance(l.label.edge.nearest(l.anchor)) < 1e-3);
            assert!(l.anchor.distance(l.label_edge()) <= 25.);
        }
    }

    #[test]
    fn labels_fit_for_both_reactive_signs_and_collapsed_q() {
        let size = Size::new(420., 190.);
        let o = Point::new(88., 90.);
        let e = Point::new(278., 90.);
        for q in [-58., 0., 0.08, 63.] {
            let a = e + Vector::new(0., q);
            check(size, &case(o, e, a, None), 3);
            for q2 in [0., q + 1., -q] {
                check(size, &case(o, e, a, Some(e + Vector::new(0., q2))), 4);
            }
        }
    }

    #[test]
    fn pan_and_pinch_cannot_leave_a_label_for_a_hidden_vector() {
        let size = Size::new(320., 158.);
        let (o, e, a) = (
            Point::new(66., 33.),
            Point::new(225., 33.),
            Point::new(225., 120.),
        );
        let initial = case(o, e, a, None);
        check(size, &initial, 3);
        let shift = Vector::new(-105., 22.);
        let panned = case(o + shift, e + shift, a + shift, None);
        check(size, &panned, 3);
        let base = Point::new(100., 75.);
        let project = |p| base + (p - base) * 2.8;
        let zoomed = case(project(o), project(e), project(a), None);
        let after = place(size, &zoomed);
        assert!(!after.iter().any(|l| l.label.text.starts_with('Q')));
        assert!(after.iter().any(|l| l.label.text.starts_with('S')));
        let offscreen = case(
            o + Vector::new(1000., 0.),
            e + Vector::new(1000., 0.),
            a + Vector::new(1000., 0.),
            None,
        );
        assert!(place(size, &offscreen).is_empty());
    }
}
