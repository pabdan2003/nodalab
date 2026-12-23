use super::*;
use crate::probes::{self, Contacts, Edit, Marker, Quantity, Target};

#[derive(Clone, Copy)]
pub(super) struct Drag {
    marker: Marker,
    start: Point,
    label: bool,
}
impl Drag {
    fn offset(self, p: Point) -> Pt {
        let (x, y) = self.marker.offset;
        (
            x + f64::from(p.x - self.start.x),
            y + f64::from(p.y - self.start.y),
        )
    }
    pub(super) fn finish(self, s: &Value, map: &Map, p: Point) -> Msg {
        if p.distance(self.start) < 3. {
            return Msg::Refresh;
        }
        if self.label {
            return Msg::TestPoint(Edit::Label(self.marker, self.offset(p)));
        }
        probes::snap(s, map.world(p), map.scale)
            .map_or(Msg::Refresh, |t| Msg::TestPoint(Edit::Move(self.marker, t)))
    }
}
pub(super) fn placement(map: &Map, a: Point, q: Quantity) -> Pt {
    let dx = if a.x + 120. > map.origin.x * 2. {
        -62.
    } else {
        62.
    };
    let below = a.y < 60. || (q == Quantity::Current && a.y + 72. < map.origin.y * 2.);
    (dx, if below { 56. } else { -42. })
}
fn center(a: Point, (x, y): Pt) -> Point {
    Point::new(a.x + x as f32, a.y + y as f32)
}
// Side panels can shrink the canvas without changing the saved offset.
// Paint and hit-test the same on-screen badge; keep print coordinates intact.
fn visible_center(map: &Map, a: Point, offset: Pt) -> Point {
    let mut p = center(a, offset);
    if a.x >= 0. && a.x <= map.origin.x * 2. && a.y >= 0. && a.y <= map.origin.y * 2. {
        let dx = (map.origin.x - 57.).max(0.);
        let dy = (map.origin.y - 17.).max(0.);
        p.x = p.x.clamp(map.origin.x - dx, map.origin.x + dx);
        p.y = p.y.clamp(map.origin.y - dy, map.origin.y + dy);
    }
    p
}
pub(super) fn press(s: &Value, map: &Map, p: Point, right: bool) -> Option<(Option<Drag>, Msg)> {
    let mut hit = None;
    for marker in probes::markers(s) {
        let Some(q) = marker.target.point(s) else {
            continue;
        };
        let a = map.pt(q);
        let b = visible_center(map, a, marker.offset);
        let label = (p.x - b.x).abs() <= 53. && (p.y - b.y).abs() <= 13.;
        if label || (!right && p.distance(a) <= 7.) {
            hit = Some(if right {
                (None, Msg::TestPoint(Edit::Remove(marker)))
            } else {
                (
                    Some(Drag {
                        marker,
                        start: p,
                        label,
                    }),
                    Msg::Select(None),
                )
            });
        }
    }
    hit
}

#[derive(Default)]
pub(super) struct Cache {
    key: (u64, usize),
    traces: Vec<(Target, Contacts)>,
}
pub(super) fn draw(
    f: &mut Ink<'_>,
    app: &App,
    state: &Interaction,
    map: &Map,
    s: &Value,
    cursor: Option<Pt>,
) {
    let mut cache = state.probe_cache.borrow_mut();
    if cache.key != (app.revision, app.idx) {
        cache.key = (app.revision, app.idx);
        cache.traces.clear();
    }
    let mut count = 0;
    for (index, mut m) in probes::markers(s).enumerate() {
        let Some(q) = m.target.point(s) else { continue };
        let mut a = map.pt(q);
        let mut moving = false;
        if let Some(d) = state.probe_drag.filter(|d| d.marker == m)
            && let Some(p) = cursor
        {
            if d.label {
                m.offset = d.offset(map.pt(p));
            } else {
                a = map.pt(probes::snap(s, p, map.scale)
                    .and_then(|t| t.point(s))
                    .unwrap_or(p));
                moving = true;
            }
        }
        let mut logic = false;
        let reading = if moving || app.report.is_none() {
            None
        } else {
            if cache
                .traces
                .get(count)
                .is_none_or(|(target, _)| *target != m.target)
            {
                cache.traces.truncate(count);
                cache
                    .traces
                    .push((m.target, Contacts::trace(app.sheet(), m.target)));
            }
            logic = cache.traces[count].1.logic(app, m);
            let c = &cache.traces[count].1;
            let v = if let Some(row) = app.probe_plot.held_row() {
                c.read_row(app.sheet(), row, m)
            } else {
                c.read(app, m)
            };
            count += 1;
            v
        };
        let arrow = if let Selection::Wire(i) = m.target.owner
            && m.quantity == Quantity::Current
        {
            Some(wire(&wires(s)[i]))
        } else {
            None
        };
        let val = if !moving && app.report.is_some() && reading.is_none() {
            app.tr("N/A", "N/D").into()
        } else {
            reading
                .map(|v| {
                    if logic {
                        return format!("bit {v}");
                    }
                    si(
                        v,
                        if m.quantity == Quantity::Current {
                            "A"
                        } else {
                            "V"
                        },
                    )
                })
                .unwrap_or_else(|| "—".into())
        };
        badge(
            f,
            app.appearance.scheme(),
            a,
            visible_center(map, a, m.offset),
            m.quantity,
            &val,
            arrow,
            app.probe_plot
                .open
                .then(|| crate::probe_plot::trace_color(index, m.quantity)),
        );
    }
    if let Tool::Probe(q) = app.tool
        && let Some(p) = cursor
    {
        let tip = probes::snap(s, p, map.scale).and_then(|t| t.point(s));
        let a = map.pt(tip.unwrap_or(p));
        let label = if tip.is_some() {
            app.tr("Place", "Colocar")
        } else {
            app.tr("Pin / wire", "Pin / cable")
        };
        badge(
            f,
            app.appearance.scheme(),
            a,
            visible_center(map, a, placement(map, a, q)),
            q,
            label,
            None,
            None,
        );
    }
}
fn badge(
    f: &mut Ink<'_>,
    theme: &preferences::Scheme,
    a: Point,
    b: Point,
    q: Quantity,
    val: &str,
    arrow: Option<[Pt; 2]>,
    trace: Option<Color>,
) {
    let accent = trace.unwrap_or_else(|| {
        theme.color(if q == Quantity::Voltage {
            "comp_sel"
        } else {
            "current"
        })
    });
    let panel = theme.color("panel");
    stroke(f, a, b, accent, 1.5);
    f.fill(&Path::circle(a, 5.), panel);
    f.stroke(
        &Path::circle(a, 5.),
        Stroke::default().with_color(accent).with_width(2.),
    );
    if let Some([u, v]) = arrow {
        let angle = (v.1 - u.1).atan2(v.0 - u.0);
        let (sn, cs) = angle.sin_cos();
        let at = |x: f64, y: f64| {
            Point::new(
                a.x + (cs * x - sn * y) as f32,
                a.y + (sn * x + cs * y) as f32,
            )
        };
        f.fill(
            &Path::new(|p| {
                p.move_to(at(7., 0.));
                p.line_to(at(-3., -4.));
                p.line_to(at(-3., 4.));
                p.close();
            }),
            accent,
        );
    } else {
        f.fill(&Path::circle(a, 2.), accent);
    }
    let body = Path::rounded_rectangle(
        Point::new(b.x - 53., b.y - 13.),
        Size::new(106., 26.),
        6.into(),
    );
    f.fill(&body, panel);
    f.stroke(&body, Stroke::default().with_color(accent).with_width(1.4));
    for (x, content, color) in [(-44., q.symbol(), accent), (-26., val, theme.color("text"))] {
        f.fill_text(canvas::Text {
            content: content.to_owned(),
            position: Point::new(b.x + x, b.y),
            font: iced::Font::MONOSPACE,
            size: 11.into(),
            color,
            vertical_alignment: alignment::Vertical::Center,
            ..Default::default()
        });
    }
}

#[cfg(target_os = "macos")]
pub(super) fn print(f: &mut Ink<'_>, theme: &preferences::Scheme, map: &Map, s: &Value) {
    for m in probes::markers(s) {
        let Some(p) = m.target.point(s) else { continue };
        let a = map.pt(p);
        let arrow = if let Selection::Wire(i) = m.target.owner
            && m.quantity == Quantity::Current
        {
            Some(wire(&wires(s)[i]))
        } else {
            None
        };
        badge(
            f,
            theme,
            a,
            center(a, m.offset),
            m.quantity,
            "—",
            arrow,
            None,
        );
    }
}
