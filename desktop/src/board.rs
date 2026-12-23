use crate::{App, Msg, Selection, Tool, document::*, sim::*, *};
use iced::{
    Point, Rectangle, Renderer, Size, alignment, mouse,
    widget::canvas::{self, Frame, Path, Stroke},
};
use serde_json::Value;

#[path = "board/digital_symbols.rs"]
mod digital_symbols;

mod devices;
mod semiconductors;

mod ink;
mod miniatures;
use ink::Ink;

mod keypad_view;
mod passives;
mod switches;
mod test_points;

#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    pub center: Pt,
    pub span: Pt,
    pub zoom: f64,
}
impl Viewport {
    // Qt opens a sheet at one logical point per scene unit, centred on
    // the origin. A zero span denotes absolute scale, independent of resize.
    pub fn initial(s: &Value) -> Self {
        if paper(s).is_some() {
            return Self::fit_paper(s);
        }
        Self {
            center: (0., 0.),
            span: (0., 0.),
            zoom: 1.,
        }
    }
    pub fn fit(s: &Value) -> Self {
        let mut low = Pt::default();
        let mut high = low;
        let mut first = true;
        for p in parts(s)
            .iter()
            .map(pos)
            .chain(wires(s).iter().flat_map(wire))
            .chain(paper(s).into_iter().flat_map(|(w, h)| [(-w, -h), (w, h)]))
        {
            if first {
                low = p;
                high = p;
                first = false;
            }
            low = (low.0.min(p.0), low.1.min(p.1));
            high = (high.0.max(p.0), high.1.max(p.1));
        }
        Self {
            center: ((low.0 + high.0) / 2. - 10., (low.1 + high.1) / 2. + 4.),
            span: (
                (high.0 - low.0 + 186.).max(540.),
                (high.1 - low.1 + 220.).max(380.),
            ),
            zoom: 1.,
        }
    }
    pub fn fit_paper(s: &Value) -> Self {
        paper(s).map_or_else(
            || Self::fit(s),
            |(w, h)| Self {
                center: (0., 0.),
                span: (w * 2.04, h * 2.04),
                zoom: 1.,
            },
        )
    }

    pub fn map(self, bounds: Rectangle) -> Map {
        Map {
            center: self.center,
            origin: Point::new(bounds.width / 2., bounds.height / 2.),
            scale: if self.span == (0., 0.) {
                self.zoom
            } else {
                ((bounds.width as f64 / self.span.0).min(bounds.height as f64 / self.span.1)
                    * self.zoom)
                    .max(1e-8)
            },
        }
    }
}
pub struct Map {
    center: Pt,
    origin: Point,
    pub scale: f64,
}
impl Map {
    pub fn pt(&self, (x, y): Pt) -> Point {
        Point::new(
            self.origin.x + ((x - self.center.0) * self.scale) as f32,
            self.origin.y + ((y - self.center.1) * self.scale) as f32,
        )
    }
    pub fn world(&self, p: Point) -> Pt {
        (
            self.center.0 + (p.x - self.origin.x) as f64 / self.scale,
            self.center.1 + (p.y - self.origin.y) as f64 / self.scale,
        )
    }
}
fn snap(p: Pt) -> Pt {
    (
        (p.0 / 20.).round_ties_even() * 20.,
        (p.1 / 20.).round_ties_even() * 20.,
    )
}
fn placement_point(s: &Value, p: Pt) -> Pt {
    if s["snap_enabled"] == false {
        p
    } else {
        snap(p)
    }
}
fn wire_delta(s: &Value, start: Pt, p: Pt, scale: f64) -> Option<Pt> {
    if distance(start, p) * scale <= 4. {
        return None;
    }
    let d = (p.0 - start.0, p.1 - start.1);
    let d = if s["snap_enabled"] == false {
        d
    } else {
        snap(d)
    };
    (d != (0., 0.)).then_some(d)
}
pub(super) fn wire_route(start: Pt, end: Pt, orthogonal: bool) -> [Option<[Pt; 2]>; 2] {
    let elbow = (end.0, start.1);
    if !orthogonal || near(start, elbow) || near(elbow, end) {
        [Some([start, end]), None]
    } else {
        [Some([start, elbow]), Some([elbow, end])]
    }
}
fn attach(s: &Value, p: Pt, scale: f64) -> Pt {
    // Qt gives the closest schematic pin priority, even when grid snap is off.
    // Keep the Rust editor's useful secondary snapping to wire ends and interiors.
    fn closest(it: impl Iterator<Item = Pt>, p: Pt, limit: f64) -> Option<Pt> {
        it.fold((limit, None), |best, q| {
            let d = distance(p, q);
            if d < best.0 { (d, Some(q)) } else { best }
        })
        .1
    }
    closest(parts(s).iter().flat_map(pins), p, 16.)
        .or_else(|| closest(wires(s).iter().flat_map(wire), p, 12. / scale))
        .or_else(|| {
            closest(
                wires(s).iter().map(|w| projection(p, wire(w))),
                p,
                12. / scale,
            )
        })
        .unwrap_or_else(|| placement_point(s, p))
}

// Foreground markers, not electrical modifications. As in Qt, only coincident
// free wire *ends* create a junction dot. Crossing two uninterrupted wires does
// not. Query nearby endpoints by the narrower of their X/Y coordinate ranges:
// long wires must not expand into millions of grid cells on a sparse drawing.
#[derive(Default)]
struct WireHints {
    junctions: Vec<Pt>,
    open: Vec<Pt>,
    terminals: Vec<Vec<Pt>>,
    net_ids: std::cell::OnceCell<Vec<Vec<isize>>>,
}
impl WireHints {
    fn new(s: &Value) -> Self {
        use std::collections::{HashMap, HashSet};
        let known = parts(s).iter().map(name).collect::<HashSet<_>>();
        let terminals = parts(s).iter().map(pins).collect::<Vec<_>>();
        let mut ends = Vec::new();
        let mut counts = HashMap::new();
        let lines = wires(s).iter().map(wire).collect::<Vec<_>>();
        for (j, (w, line)) in wires(s).iter().zip(&lines).enumerate() {
            for (k, &p) in line.iter().enumerate() {
                if w[["start", "end"][k]]
                    .as_str()
                    .is_some_and(|n| known.contains(n))
                {
                    continue;
                }
                let key = (
                    (p.0 / 5.).round_ties_even() as i64,
                    (p.1 / 5.).round_ties_even() as i64,
                );
                let count = counts.entry(key).or_insert((0usize, p));
                count.0 += 1;
                ends.push((j, p));
            }
        }
        let mut joined = vec![false; ends.len()];
        let mut xs = (0..ends.len()).collect::<Vec<_>>();
        let mut ys = xs.clone();
        xs.sort_unstable_by(|&i, &j| ends[i].1.0.total_cmp(&ends[j].1.0));
        ys.sort_unstable_by(|&i, &j| ends[i].1.1.total_cmp(&ends[j].1.1));
        let mut mark = |a: Pt, b: Pt, owner: Option<usize>, tol: f64| {
            let range = |offsets: &[usize], coord: fn(Pt) -> f64| {
                let (l, h) = (coord(a).min(coord(b)) - tol, coord(a).max(coord(b)) + tol);
                offsets.partition_point(|&i| coord(ends[i].1) < l)
                    ..offsets.partition_point(|&i| coord(ends[i].1) <= h)
            };
            let xr = range(&xs, |p| p.0);
            let yr = range(&ys, |p| p.1);
            let candidates = if xr.len() < yr.len() {
                &xs[xr]
            } else {
                &ys[yr]
            };
            for &i in candidates {
                let (j, p) = ends[i];
                if !joined[i] && Some(j) != owner && distance(p, projection(p, [a, b])) < tol {
                    joined[i] = true;
                }
            }
        };
        for &p in terminals.iter().flatten() {
            mark(p, p, None, 12.);
        }
        for (j, &[a, b]) in lines.iter().enumerate() {
            mark(a, b, Some(j), 10.);
        }
        Self {
            junctions: counts
                .into_values()
                .filter_map(|(n, p)| (n > 3).then_some(p))
                .collect(),
            open: ends
                .into_iter()
                .zip(joined)
                .filter_map(|((_, p), connected)| (!connected).then_some(p))
                .collect(),
            terminals,
            net_ids: Default::default(),
        }
    }
    fn closest_pin(&self, cursor: Pt) -> Option<(usize, usize)> {
        let mut best = (16., None);
        for (i, pins) in self.terminals.iter().enumerate() {
            for (j, &p) in pins.iter().enumerate() {
                let d = distance(p, cursor);
                if d < best.0 {
                    best = (d, Some((i, j)));
                }
            }
        }
        best.1
    }
    fn hovered_net(&self, s: &Value, p: Pt) -> impl Iterator<Item = Pt> + '_ {
        let selected = self.closest_pin(p).and_then(|(i, j)| {
            let ns = self
                .net_ids
                .get_or_init(|| extract(s, false).map(|(_, v)| v).unwrap_or_default());
            ns.get(i)?.get(j).copied()
        });
        self.terminals
            .iter()
            .zip(self.net_ids.get().into_iter().flatten())
            .flat_map(move |(pins, nets)| {
                pins.iter()
                    .zip(nets)
                    .filter_map(move |(&pt, &net)| (Some(net) == selected).then_some(pt))
            })
    }
}
// QGraphicsView starts the selection rectangle after a 10-point drag. Store
// both corners relative to the canvas so the preview and release use one box.
#[derive(Clone, Copy)]
struct Marquee {
    start: Point,
    end: Point,
    additive: bool,
}
impl Marquee {
    fn to(&mut self, cursor: Point, bounds: Rectangle) {
        self.end = Point::new(
            (cursor.x - bounds.x).clamp(0., bounds.width),
            (cursor.y - bounds.y).clamp(0., bounds.height),
        );
    }
    fn rect(self) -> Option<Rectangle> {
        let dx = (self.end.x - self.start.x).abs();
        let dy = (self.end.y - self.start.y).abs();
        (dx + dy >= 10.).then(|| {
            Rectangle::new(
                Point::new(self.start.x.min(self.end.x), self.start.y.min(self.end.y)),
                Size::new(dx.max(1.), dy.max(1.)),
            )
        })
    }
}

fn transformer(k: &str) -> bool {
    matches!(k, "XFMR" | "XFMR_CT")
}
pub(crate) fn part_hit_bounds(c: &Value) -> (Pt, Pt) {
    // QGraphicsItem uses ComponentItem::boundingRect for both a click and an
    // intersecting selection rectangle. In particular the headers lie outside
    // a board's body, and digital parts grow with their number of inputs/bits.
    let k = kind(c);
    if k != "KEYPAD4X4"
        && let Some(g) = boards::geometry(c)
    {
        let center = transform(c, (0., g.center));
        return (center, (g.width / 2. + 10. + 24., g.height / 2. + 24.));
    }
    let (yc, w, h): (f64, f64, f64) = match k {
        "KEYPAD4X4" => (0., 135., 112.),
        "GND" => (10., 20., 15.),
        "NODE" => (0., 8., 8.),
        "NET_LABEL_IN" | "NET_LABEL_OUT" => (-2., 18., 14.),
        "PORT" => (-3., 26., 17.),
        "SUBCKT" => {
            let ((w, h), _) = block_geometry(c);
            (0., w / 2. + 34., h / 2. + 22.)
        }
        "IC555" => (0., 95., 85.),
        "COUNTER" => {
            let bits = num(c, "dig_bits", 1.).clamp(1., 32.).trunc();
            (0., 50., (12. + 9. * bits).max(21.) + 20.)
        }
        "DFF" | "JKFF" | "TFF" | "SRFF" => (0., 44., 41.),
        "AND" | "OR" | "NOT" | "NAND" | "NOR" | "XOR" | "COMPARATOR" | "PWM" | "MUX2" => {
            let n = num(c, "dig_inputs", 2.).clamp(1., 32.).trunc();
            (0., 60., 40. + (n - 1.) * 10.)
        }
        "XFMR" | "XFMR_CT" => (5., 70., 40.),
        _ if catalog::symbol(k) == "REGULATOR" => (6.5, 67., 46.5),
        "BRIDGE" => (0., 70., 70.),
        "OSC" => (0., 50., 36.),
        "MULTIMETER" => (2., 60., 68.),
        "LAMP" => (6., 52., 70.),
        "DPDT" => (0., 62., 62.),
        "TL082" => (0., 64., 58.),
        _ if !catalog::model(k)["OP_AMPS"].is_null() => (0., 64., 58.),
        _ if !catalog::model(k).is_null() => (0., 55., 36.),
        _ => (0., 44., 35.),
    };
    (transform(c, (0., yc)), (w, h))
}

#[derive(Clone, Copy)]
struct SelectionArea {
    low: Pt,
    high: Pt,
}
impl SelectionArea {
    fn new(rect: Rectangle, map: &Map) -> Self {
        Self {
            low: map.world(rect.position()),
            high: map.world(Point::new(rect.x + rect.width, rect.y + rect.height)),
        }
    }
    fn wire(self, [a, b]: [Pt; 2]) -> bool {
        // Clip the actual segment to the rectangle. This includes through
        // wires even if neither endpoint is in the box, but not diagonals
        // whose bounding box overlaps the rectangle without touching it.
        let (mut enter, mut exit) = (0_f64, 1_f64);
        for (p, d, lo, hi) in [
            (a.0, b.0 - a.0, self.low.0 - 1., self.high.0 + 1.),
            (a.1, b.1 - a.1, self.low.1 - 1., self.high.1 + 1.),
        ] {
            if d == 0. {
                if p < lo || p > hi {
                    return false;
                }
            } else {
                let (lo, hi) = ((lo - p) / d, (hi - p) / d);
                enter = enter.max(lo.min(hi));
                exit = exit.min(lo.max(hi));
                if enter > exit {
                    return false;
                }
            }
        }
        true
    }
    fn part(self, c: &Value) -> bool {
        let (sin, cos) = num(c, "angle", 0.).to_radians().sin_cos();
        let ((x, y), (w, h)) = part_hit_bounds(c);
        let (a, b) = (
            (self.high.0 - self.low.0) / 2.,
            (self.high.1 - self.low.1) / 2.,
        );
        let (dx, dy) = (self.low.0 + a - x, self.low.1 + b - y);
        let (c, s) = (cos.abs(), sin.abs());
        dx.abs() <= a + w * c + h * s
            && dy.abs() <= b + w * s + h * c
            && (dx * cos + dy * sin).abs() <= w + a * c + b * s
            && (dy * cos - dx * sin).abs() <= h + a * s + b * c
    }
}

struct DragPreview {
    key: (u64, usize, Vec<Selection>, Pt),
    sheet: Value,
}

#[derive(Default)]
pub struct Interaction {
    probe_drag: Option<test_points::Drag>,
    probe_cache: std::cell::RefCell<test_points::Cache>,
    drag: Option<(usize, Pt)>,
    wire_drag: Option<(usize, Pt)>,
    last_click: Option<(Selection, Point, std::time::Instant)>,
    pan: Option<(mouse::Button, Point)>,
    touch_pan: Option<(iced::touch::Finger, Point)>,
    modifiers: keyboard::Modifiers,
    marquee: Option<Marquee>,
    title_click: Option<(Point, std::time::Instant)>,
    logo: logo::Cache,
    hints: std::cell::RefCell<Option<(u64, usize, WireHints)>>,
    hover_pin: Option<(usize, usize)>,
    drag_preview: std::cell::RefCell<Option<DragPreview>>,
}
impl Interaction {
    fn cancel_pick(&mut self) {
        self.probe_drag = None;
        self.drag = None;
        self.wire_drag = None;
        self.marquee = None;
        self.last_click = None;
        self.title_click = None;
    }
}

pub struct Board<'a>(pub &'a App);
impl canvas::Program<Msg> for Board<'_> {
    type State = Interaction;
    fn update(
        &self,
        state: &mut Interaction,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::{Button::*, Event::*};
        let idle = (Ignored, None);
        let app = self.0;
        if let canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = &event {
            let changed = state.modifiers.shift() != m.shift();
            state.modifiers = *m;
            if changed && app.tool == Tool::Wire && app.anchor.is_some() {
                return (Ignored, Some(Msg::Refresh));
            }
        }
        let map = app.viewport.map(bounds);
        if app.tool != Tool::Pan {
            state.touch_pan = None;
            if state.pan.is_some_and(|(button, _)| button == Left) {
                state.pan = None;
            }
        }
        if let canvas::Event::Touch(ev) = event
            && app.tool == Tool::Pan
        {
            use iced::touch::Event::*;
            return match ev {
                FingerPressed { id, position }
                    if bounds.contains(position)
                        && state.pan.is_none()
                        && state.touch_pan.is_none() =>
                {
                    state.cancel_pick();
                    state.touch_pan = Some((id, position));
                    (Captured, Some(Msg::Refresh))
                }
                FingerMoved { id, position }
                    if let Some((owner, last)) = state.touch_pan
                        && id == owner =>
                {
                    state.touch_pan = Some((id, position));
                    (Captured, Some(pan_delta(last, position, map.scale)))
                }
                FingerLifted { id, .. } | FingerLost { id, .. }
                    if state.touch_pan.is_some_and(|(owner, _)| id == owner) =>
                {
                    state.touch_pan = None;
                    (Captured, Some(Msg::Refresh))
                }
                _ => idle,
            };
        }
        let canvas::Event::Mouse(ev) = event else {
            return idle;
        };
        let s = app.sheet();
        if app.tool != Tool::Select {
            state.marquee = None;
        }
        if let Some(mut marquee) = state.marquee {
            // Keep the active drag when the pointer crosses into a panel.
            // Canvas presses still require the pointer to start inside.
            match ev {
                CursorMoved { position } => {
                    marquee.to(position, bounds);
                    state.marquee = Some(marquee);
                    return (Captured, Some(Msg::Refresh));
                }
                ButtonReleased(Left) => {
                    state.marquee = None;
                    if let Some(position) = cursor.position() {
                        marquee.to(position, bounds);
                    }
                    let Some(rect) = marquee.rect() else {
                        return (Captured, Some(Msg::Refresh));
                    };
                    let area = SelectionArea::new(rect, &map);
                    let mut selected = if marquee.additive {
                        app.selections()
                    } else {
                        vec![]
                    };
                    let hits = wires(s)
                        .iter()
                        .enumerate()
                        .filter(|(_, w)| area.wire(wire(w)))
                        .map(|(i, _)| Selection::Wire(i))
                        .chain(
                            parts(s)
                                .iter()
                                .enumerate()
                                .filter(|(_, c)| area.part(c))
                                .map(|(i, _)| Selection::Part(i)),
                        );
                    for item in hits {
                        if !marquee.additive || !app.marked(item) {
                            selected.push(item);
                        }
                    }
                    return (Captured, Some(Msg::Group(selected)));
                }
                // CursorLeft means the window, not just the canvas. Don't
                // leave a selection drag stuck if release won't reach Iced.
                CursorLeft => {
                    state.marquee = None;
                    return (Captured, Some(Msg::Refresh));
                }
                ButtonPressed(Middle | Right) | ButtonReleased(Middle | Right) => return idle,
                _ => (),
            }
        }
        let Some(point) = cursor.position_in(bounds) else {
            if matches!(ev, ButtonReleased(_) | CursorLeft) {
                *state = Interaction {
                    modifiers: state.modifiers,
                    ..Default::default()
                };
            }
            return idle;
        };
        let p = map.world(point);
        if app.tool == Tool::Select && state.pan.is_none() {
            match ev {
                ButtonPressed(button @ (Left | Right)) => {
                    if let Some((drag, msg)) = test_points::press(s, &map, point, button == Right) {
                        state.cancel_pick();
                        state.probe_drag = drag;
                        return (Captured, Some(msg));
                    }
                }
                ButtonReleased(Left) if state.probe_drag.is_some() => {
                    return (
                        Captured,
                        Some(state.probe_drag.take().unwrap().finish(s, &map, point)),
                    );
                }
                CursorMoved { .. } if state.probe_drag.is_some() => {
                    return (Captured, Some(Msg::Refresh));
                }
                _ => (),
            }
        } else {
            state.probe_drag = None;
        }
        let additive = state.modifiers.shift() || state.modifiers.command();
        let hit = || {
            parts(s).iter().enumerate().rev().find(|(_, c)| {
                let ((x, y), (w, h)) = part_hit_bounds(c);
                let (sin, cos) = num(c, "angle", 0.).to_radians().sin_cos();
                let (dx, dy) = (p.0 - x, p.1 - y);
                (dx * cos + dy * sin).abs() < w && (dy * cos - dx * sin).abs() < h
            })
        };
        let msg = match ev {
            WheelScrolled { delta } => {
                let dy = match delta {
                    mouse::ScrollDelta::Pixels { x, y }
                        if cfg!(target_os = "macos")
                            && !state.modifiers.command()
                            && !state.modifiers.control() =>
                    {
                        let pan = Msg::Pan((-(x as f64) / map.scale, -(y as f64) / map.scale));
                        return (Captured, Some(pan));
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => y / 50.,
                    mouse::ScrollDelta::Lines { y, .. } => y,
                };
                Msg::Zoom(1.15_f64.powf(dy as f64), Some(p))
            }
            ButtonPressed(_) if state.touch_pan.is_some() => return (Captured, None),
            ButtonPressed(button @ (Middle | Right)) => {
                if button == Right
                    && let Some((i, _)) = hit().or_else(|| {
                        parts(s).iter().enumerate().rev().find(|(_, c)| {
                            pins(c)
                                .into_iter()
                                .any(|pin| distance(p, pin) * map.scale < 8.)
                        })
                    })
                {
                    *state = Interaction {
                        modifiers: state.modifiers,
                        ..Default::default()
                    };
                    let x = point.x.min((bounds.width - 250.).max(0.)) + bounds.x;
                    let y = point.y.min((bounds.height - 440.).max(0.)) + bounds.y;
                    return (Captured, Some(Msg::Context(i, x, y)));
                }
                state.pan = Some((button, point));
                Msg::Refresh
            }
            ButtonPressed(Left) if state.pan.is_some() => return (Captured, None),
            ButtonPressed(Left) => {
                state.marquee = None;
                match app.tool {
                    Tool::Pan => {
                        state.cancel_pick();
                        state.pan = Some((Left, point));
                        Msg::Refresh
                    }
                    Tool::Probe(q) => probes::snap(s, p, map.scale).map_or(Msg::Refresh, |t| {
                        Msg::TestPoint(probes::Edit::Add(
                            t,
                            q,
                            test_points::placement(&map, map.pt(t.point(s).unwrap()), q),
                        ))
                    }),
                    Tool::Wire => Msg::Connect(attach(s, p, map.scale), state.modifiers.shift()),
                    Tool::Place(k) => Msg::Place(k, placement_point(s, p)),
                    Tool::Repeat => Msg::Shelf(ui::shelf::Action::Stamp(placement_point(s, p))),
                    Tool::Select => {
                        if let Some((w, h)) = paper(s)
                            && s["title_block_visible"] == true
                        {
                            let logo = title_logo(s, &state.logo).is_some();
                            let layout = title_layout(s, app.english, paper_inner(w, h), logo);
                            if p.0 >= layout.left - layout.logo_width
                                && p.0 <= layout.right
                                && p.1 >= layout.top
                                && p.1 <= layout.bottom
                            {
                                let now = std::time::Instant::now();
                                state.last_click = None;
                                if state.title_click.take().is_some_and(|(last, time)| {
                                    now.duration_since(time).as_millis() < 500
                                        && last.distance(point) < 6.
                                }) {
                                    return (Captured, Some(Msg::Show(dialogs::Kind::Title)));
                                }
                                state.title_click = Some((point, now));
                                return (Captured, Some(Msg::Select(None)));
                            }
                        }
                        state.title_click = None;
                        if let Some((i, c)) = hit() {
                            if additive {
                                state.last_click = None;
                                return (Captured, Some(app.extend_selection(Selection::Part(i))));
                            }
                            let now = std::time::Instant::now();
                            if state.last_click.take().is_some_and(|(j, q, t)| {
                                Selection::Part(i) == j
                                    && now.duration_since(t).as_millis() < 500
                                    && q.distance(point) < 6.
                            }) {
                                state.drag = None;
                                if kind(c) == keypad::KIND {
                                    return (
                                        Captured,
                                        keypad::hit(c, p).map(|key| Msg::KeypadClick(i, key)),
                                    );
                                }
                                return (Captured, Some(Msg::Activate(i)));
                            }
                            state.last_click = Some((Selection::Part(i), point, now));
                            let (x, y) = pos(c);
                            state.drag = Some((i, (x - p.0, y - p.1)));
                            if app.marked(Selection::Part(i)) {
                                Msg::Refresh
                            } else {
                                Msg::Select(Some(Selection::Part(i)))
                            }
                        } else if let Some(i) = wires(s)
                            .iter()
                            .position(|w| distance(p, projection(p, wire(w))) * map.scale < 7.)
                        {
                            let item = Selection::Wire(i);
                            if additive {
                                state.last_click = None;
                                return (Captured, Some(app.extend_selection(item)));
                            }
                            let now = std::time::Instant::now();
                            if state.last_click.take().is_some_and(|(j, q, t)| {
                                j == item
                                    && now.duration_since(t).as_millis() < 500
                                    && q.distance(point) < 6.
                            }) {
                                state.wire_drag = None;
                                return (Captured, Some(Msg::Vertex(i, p)));
                            }
                            state.last_click = Some((item, point, now));
                            state.wire_drag = Some((i, p));
                            if app.marked(item) {
                                Msg::Refresh
                            } else {
                                Msg::Select(Some(item))
                            }
                        } else {
                            state.last_click = None;
                            state.marquee = Some(Marquee {
                                start: point,
                                end: point,
                                additive,
                            });
                            if additive {
                                Msg::Refresh
                            } else {
                                Msg::Select(None)
                            }
                        }
                    }
                }
            }
            CursorMoved { .. } => {
                if let Some((button, last)) = state.pan {
                    state.pan = Some((button, point));
                    pan_delta(last, point, map.scale)
                } else if state.wire_drag.is_some()
                    || state.drag.is_some()
                    || app.tool != Tool::Select
                {
                    Msg::Refresh
                } else {
                    let pin = state
                        .hints
                        .borrow()
                        .as_ref()
                        .and_then(|(_, _, h)| h.closest_pin(p));
                    if pin == state.hover_pin {
                        return idle;
                    }
                    state.hover_pin = pin;
                    Msg::Refresh
                }
            }
            ButtonReleased(button) if state.pan.is_some_and(|(pressed, _)| button == pressed) => {
                state.pan = None;
                Msg::Refresh
            }
            ButtonReleased(Left) if state.pan.is_some() => return (Captured, None),
            ButtonReleased(Left) => {
                if let Some((i, start)) = state.wire_drag.take() {
                    if let Some(delta) = wire_delta(s, start, p, map.scale) {
                        state.last_click = None;
                        return (Captured, Some(Msg::MoveWire(i, delta)));
                    }
                    return (Captured, Some(Msg::Refresh));
                }
                if let Some((i, d)) = state
                    .drag
                    .take()
                    .filter(|(i, _)| app.marked(Selection::Part(*i)) && *i < parts(s).len())
                {
                    let dest = (p.0 + d.0, p.1 + d.1);
                    if distance(dest, pos(&parts(s)[i])) * map.scale > 4. {
                        Msg::Move(i, placement_point(s, dest))
                    } else {
                        Msg::Refresh
                    }
                } else {
                    Msg::Refresh
                }
            }
            _ => return idle,
        };
        (Captured, Some(msg))
    }
    fn mouse_interaction(
        &self,
        state: &Interaction,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> mouse::Interaction {
        if !c.is_over(b) {
            mouse::Interaction::default()
        } else if state.drag.is_some() || state.wire_drag.is_some() || state.pan.is_some() {
            mouse::Interaction::Grabbing
        } else if self.0.tool == Tool::Pan {
            mouse::Interaction::Grab
        } else if self.0.tool != Tool::Select {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        state: &Interaction,
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let app = self.0;
        let scheme = app.appearance.scheme();
        let s = app.sheet();
        #[cfg(target_os = "macos")]
        crate::mac::canvas(Some(b));
        let map = app.viewport.map(b);
        let z = map.scale as f32;
        let mut screen = Frame::new(renderer, b.size());
        let mut f = Ink::Screen(&mut screen);
        f.fill_rectangle(Point::ORIGIN, b.size(), scheme.color("bg"));
        let mut step = 20.;
        while step * map.scale < 14. {
            step *= 2.;
        }
        let (x, y) = map.world(Point::ORIGIN);
        let mut grid = |vertical: bool, start: f64, range: f32| {
            let mut v = (start / step).ceil() as i64;
            while (v as f64) * step < start + range as f64 / map.scale {
                let p = map.pt((v as f64 * step, v as f64 * step));
                let a = if vertical {
                    Point::new(p.x, 0.)
                } else {
                    Point::new(0., p.y)
                };
                let d = if vertical {
                    Point::new(p.x, b.height)
                } else {
                    Point::new(b.width, p.y)
                };
                if v % 5 == 0 {
                    stroke(&mut f, a, d, scheme.color("grid_line"), 1.);
                } else {
                    let path = Path::line(a, d);
                    f.stroke(
                        &path,
                        Stroke {
                            line_dash: canvas::LineDash {
                                segments: &[1., 2.],
                                offset: 0,
                            },
                            ..Stroke::default()
                        }
                        .with_color(scheme.color("grid_line"))
                        .with_width(0.8),
                    );
                }
                v += 1;
            }
        };
        grid(true, x, b.width);
        grid(false, y, b.height);
        draw_paper(&mut f, &map, app, &state.logo);
        let cursor = cursor.position_in(b).map(|p| map.world(p));
        let marquee = state
            .marquee
            .filter(|_| app.tool == Tool::Select)
            .and_then(Marquee::rect);
        let area = marquee.map(|rect| SelectionArea::new(rect, &map));
        let delta = state
            .drag
            .zip(cursor)
            .and_then(|((i, d), p)| {
                let from = pos(parts(s).get(i)?);
                let dest = (p.0 + d.0, p.1 + d.1);
                let target = placement_point(s, dest);
                (app.marked(Selection::Part(i)) && distance(from, dest) * map.scale > 4.)
                    .then_some((target.0 - from.0, target.1 - from.1))
            })
            .or_else(|| {
                let ((i, start), p) = state.wire_drag.zip(cursor)?;
                if !app.marked(Selection::Wire(i)) {
                    return None;
                }
                wire_delta(s, start, p, map.scale)
            });
        // Paint the connected draft without modifying history, simulation or
        // the document. Cache between frames for an unchanged grid position.
        let mut draft = state.drag_preview.borrow_mut();
        if let Some(delta) = delta.filter(|delta| *delta != (0., 0.)) {
            let key = (app.revision, app.idx, app.selections(), delta);
            if draft.as_ref().is_none_or(|p| p.key != key) {
                let mut sheet = json!({"components": parts(s), "wires": wires(s)});
                crate::selection::translate_items(&mut sheet, &key.2, delta);
                *draft = Some(DragPreview { key, sheet });
            }
        } else {
            *draft = None;
        }
        let drawing = draft.as_ref().map_or(s, |p| &p.sheet);
        let width = (2. * z).clamp(1.3, 3.5);
        for (i, w) in wires(drawing).iter().enumerate() {
            let [a, d] = wire(w);
            let selected =
                app.marked(Selection::Wire(i)) || area.is_some_and(|area| area.wire([a, d]));
            stroke(
                &mut f,
                map.pt(a),
                map.pt(d),
                scheme.color(if selected { "wire_sel" } else { "wire" }),
                if selected { width + 2. } else { width },
            );
        }
        for (i, c) in parts(drawing).iter().enumerate() {
            let selected = app.marked(Selection::Part(i)) || area.is_some_and(|a| a.part(c));
            draw_part(&mut f, &map, c, selected, Some((app, i)));
        }
        if draft.is_none() {
            let mut hints = state.hints.borrow_mut();
            if hints
                .as_ref()
                .is_none_or(|(rev, idx, _)| *rev != app.revision || *idx != app.idx)
            {
                *hints = Some((app.revision, app.idx, WireHints::new(s)));
            }
            if let Some((_, _, h)) = hints.as_ref() {
                for &p in &h.junctions {
                    f.fill(&Path::circle(map.pt(p), 4. * z), WIRE);
                }
                for &(x, y) in &h.open {
                    let warning = rgb(0xe59a3a);
                    stroke(
                        &mut f,
                        map.pt((x - 4., y - 4.)),
                        map.pt((x + 4., y + 4.)),
                        warning,
                        width,
                    );
                    stroke(
                        &mut f,
                        map.pt((x - 4., y + 4.)),
                        map.pt((x + 4., y - 4.)),
                        warning,
                        width,
                    );
                }
                if let Some(p) = cursor {
                    for pt in h.hovered_net(s, p) {
                        f.stroke(
                            &Path::circle(map.pt(pt), 8. * z),
                            Stroke::default()
                                .with_color(scheme.color("comp_sel"))
                                .with_width(width),
                        );
                    }
                }
            }
        }
        if let Some(p) = cursor {
            match app.tool {
                Tool::Repeat => draw_part(
                    &mut f,
                    &map,
                    &app.repeat_part(placement_point(s, p)),
                    true,
                    None,
                ),
                Tool::Place(k) => draw_part(
                    &mut f,
                    &map,
                    &app.placement(k, placement_point(s, p)),
                    true,
                    None,
                ),
                Tool::Wire => {
                    let q = attach(s, p, map.scale);
                    if let Some(a) = app.anchor {
                        for [start, end] in wire_route(a, q, state.modifiers.shift())
                            .into_iter()
                            .flatten()
                        {
                            stroke(
                                &mut f,
                                map.pt(start),
                                map.pt(end),
                                scheme.color("comp_sel"),
                                width,
                            );
                        }
                    }
                    f.stroke(
                        &Path::circle(map.pt(q), 7.),
                        Stroke::default()
                            .with_color(scheme.color("comp_sel"))
                            .with_width(2.),
                    );
                }
                _ => (),
            }
        }
        test_points::draw(&mut f, app, state, &map, drawing, cursor);
        if let Some(rect) = marquee {
            let accent = scheme.color("comp_sel");
            f.fill_rectangle(rect.position(), rect.size(), Color { a: 0.12, ..accent });
            f.stroke_rectangle(
                rect.position(),
                rect.size(),
                Stroke::default().with_color(accent),
            );
        }
        vec![screen.into_geometry()]
    }
}
fn pan_delta(last: Point, point: Point, scale: f64) -> Msg {
    Msg::Pan((
        f64::from(last.x - point.x) / scale,
        f64::from(last.y - point.y) / scale,
    ))
}

fn stroke(f: &mut Ink<'_>, a: Point, b: Point, color: Color, w: f32) {
    // Iced Tiny-Skia culls strokes against their path bounds, before
    // expanding by stroke width. A horizontal/vertical path therefore
    // disappears on the CPU renderer. Butt-cap rectangles retain the
    // same geometry and work in Metal and the vector PDF, too.
    if a == b {
        return;
    }
    if a.x == b.x {
        f.fill_rectangle(
            Point::new(a.x - w / 2., a.y.min(b.y)),
            Size::new(w, (b.y - a.y).abs()),
            color,
        );
    } else if a.y == b.y {
        f.fill_rectangle(
            Point::new(a.x.min(b.x), a.y - w / 2.),
            Size::new((b.x - a.x).abs(), w),
            color,
        );
    } else {
        f.stroke(
            &Path::line(a, b),
            Stroke::default().with_color(color).with_width(w),
        );
    }
}
fn label(f: &mut Ink<'_>, position: Point, content: impl Into<String>, color: Color, size: f32) {
    f.fill_text(canvas::Text {
        content: content.into(),
        position,
        color,
        size: size.into(),
        horizontal_alignment: alignment::Horizontal::Center,
        vertical_alignment: alignment::Vertical::Center,
        ..Default::default()
    });
}
// A closed strip has a nonzero bounding box even for axis-aligned
// segments, unlike Iced/Tiny-Skia's culled two-point strokes.
pub(crate) fn symbol_line(f: &mut Frame, a: Point, b: Point, color: Color, width: f32) {
    draw_symbol_line(&mut Ink::Screen(f), a, b, color, width);
}

fn draw_symbol_line(f: &mut Ink<'_>, a: Point, b: Point, color: Color, width: f32) {
    let (x, y) = (b.x - a.x, b.y - a.y);
    let length = x.hypot(y);
    if length == 0. {
        return;
    }
    let half = 0.5 * width / length;
    let (u, v) = (half * x, half * y);
    let corners = [
        Point::new(a.x - u - v, a.y - v + u),
        Point::new(b.x + u - v, b.y + v + u),
        Point::new(b.x + u + v, b.y + v - u),
        Point::new(a.x - u + v, a.y - v - u),
    ];
    f.fill(
        &Path::new(|p| {
            p.move_to(corners[0]);
            for point in corners.into_iter().skip(1) {
                p.line_to(point);
            }
            p.close();
        }),
        color,
    );
}
const TRANSFORMER_WIRE_ROOTS: [Pt; 5] = [
    (-40., -20.),
    (-40., 20.),
    (40., -20.),
    (40., 20.),
    (40., 0.),
];

fn winding_curves(x: f64) -> [[Pt; 3]; 8] {
    // Qt uses four 10-unit semicircles per winding. Each semi-circle is
    // represented by its two cubic quarters, exactly like QPainterPath::arcTo.
    let dir = -x.signum();
    let outside = x + 5. * dir;
    let bend = 5. * (4. / 3.) * (2_f64.sqrt() - 1.);
    let tangent = x + dir * bend;
    std::array::from_fn(|i| {
        let y = -20. + 10. * (i / 2) as f64;
        if i % 2 == 0 {
            [(tangent, y), (outside, y + 5. - bend), (outside, y + 5.)]
        } else {
            [(outside, y + 5. + bend), (tangent, y + 10.), (x, y + 10.)]
        }
    })
}

fn transformer_voltage(v: f64) -> String {
    // Match Qt/Python's default :g: six significant digits, no padded zeros.
    let scientific = format!("{v:.5e}");
    let Some((digits, e)) = scientific.split_once('e') else {
        return scientific;
    };
    let Ok(e) = e.parse::<i32>() else {
        return scientific;
    };
    if !(-4..6).contains(&e) {
        let digits = digits.trim_end_matches('0').trim_end_matches('.');
        return format!("{digits}e{e:+03}");
    }
    let decimals = (5 - e) as usize;
    let fixed = format!("{v:.decimals$}");
    if decimals == 0 {
        fixed
    } else {
        fixed.trim_end_matches('0').trim_end_matches('.').into()
    }
}

fn transformer_ratio_label(c: &Value) -> String {
    let center_tap = kind(c) == "XFMR_CT";
    let p = value(c);
    let primary = if p > 0. { p } else { 120. };
    let ratio = num(c, "xfmr_ratio", if center_tap { 5. } else { 2. });
    let secondary = if ratio > 0. { primary / ratio } else { 0. };
    let output = if center_tap {
        let half = transformer_voltage(secondary / 2.);
        format!("{half}–0–{half}")
    } else {
        transformer_voltage(secondary)
    };
    format!("{} → {output} V", transformer_voltage(primary))
}

fn draw_transformer(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    selected: bool,
    scheme: Option<&preferences::Scheme>,
) {
    let theme = |k, default| scheme.map_or(default, |t| t.color(k));
    let wire = theme("wire", WIRE);
    let pin = theme("pin", PART);
    let part = theme("component", PART);
    let text = theme("text", WHITE);
    let dim = theme("text_dim", MUTED);
    let z = m.scale as f32;
    let pt = |p| m.pt(transform(c, p));
    let pen = |color, width| {
        Stroke::default()
            .with_color(color)
            .with_width(width * z)
            .with_line_cap(canvas::LineCap::Square)
    };
    let terminals = pins(c);
    for (origin, &end) in TRANSFORMER_WIRE_ROOTS.into_iter().zip(&terminals) {
        draw_symbol_line(f, pt(origin), m.pt(end), wire, 2. * z);
    }
    for &end in terminals.iter().skip(2) {
        let terminal = Path::circle(m.pt(end), 4. * z);
        f.fill(&terminal, pin);
        f.stroke(&terminal, pen(wire, 2.));
    }
    let winding = if selected {
        theme("comp_sel", BLUE)
    } else {
        part
    };
    for x in [-40., 40.] {
        let coil = Path::new(|path| {
            path.move_to(pt((x, -20.)));
            for [a, b, c] in winding_curves(x) {
                path.bezier_curve_to(pt(a), pt(b), pt(c));
            }
        });
        f.stroke(&coil, pen(winding, 1.8));
    }
    for x in [-3., 3.] {
        draw_symbol_line(f, pt((x, -22.)), pt((x, 22.)), text, 1.4 * z);
    }
    for x in [-32., 32.] {
        let polarity = Path::circle(pt((x, -24.)), 1.8 * z);
        f.fill(&polarity, part);
        f.stroke(&polarity, pen(part, 1.));
    }
    let center = pt((0., 0.));
    f.with_save(|f| {
        f.translate(iced::Vector::new(center.x, center.y));
        f.rotate(num(c, "angle", 0.).to_radians() as f32);
        f.scale_nonuniform(iced::Vector::new(
            if c["flip_x"] == true { -1. } else { 1. },
            if c["flip_y"] == true { -1. } else { 1. },
        ));
        let font = if cfg!(target_os = "macos") {
            iced::Font::with_name("Menlo")
        } else {
            iced::Font::MONOSPACE
        };
        for (y, content, color, size) in [
            (-25., name(c).to_owned(), text, 8.),
            (33., transformer_ratio_label(c), dim, 7.),
        ] {
            f.fill_text(canvas::Text {
                content,
                position: Point::new(0., y * z),
                size: (size * z).into(),
                font,
                color,
                horizontal_alignment: alignment::Horizontal::Center,
                vertical_alignment: alignment::Vertical::Center,
                ..Default::default()
            });
        }
    });
    for &end in terminals.iter().take(2) {
        // Primary pins have the same pin-color outline as their center in Qt.
        f.fill(&Path::circle(m.pt(end), 5. * z), pin);
    }
}

// Physical package colors remain visible without any simulated emission.
fn led_palette(k: &str) -> (Color, Color) {
    let (off, on) = match k {
        "green" => (0x407d43, 0x50ff50),
        "blue" => (0x425fa9, 0x50a0ff),
        "yellow" => (0xa58a32, 0xfff03c),
        "white" => (0xc9d0da, 0xffffff),
        "orange" => (0xaa642e, 0xffaa1e),
        _ => (0x9b4145, 0xff3c3c),
    };
    (rgb(off), rgb(on))
}
fn led_power(current: f64, digital: bool) -> Option<f32> {
    if digital {
        Some(1.)
    } else if current > 1e-6 {
        Some((current / 0.01).sqrt().clamp(0.15, 1.) as f32)
    } else {
        None
    }
}
// Original compact Rust symbol. The narrower body never moves the circuit pins.
const DIODE_HALF_WIDTH: f64 = 14.;
const DIODE_HALF_HEIGHT: f64 = 15.;
const DIODE_TRIANGLE: [Pt; 3] = [
    (-DIODE_HALF_WIDTH, -DIODE_HALF_HEIGHT),
    (-DIODE_HALF_WIDTH, DIODE_HALF_HEIGHT),
    (DIODE_HALF_WIDTH, 0.),
];
const LED_RAYS: [(Pt, Pt); 2] = [((-2., -12.), (8., -22.)), ((8., -12.), (18., -22.))];

fn draw_led(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    selected: bool,
    power: Option<f32>,
    scheme: Option<&preferences::Scheme>,
) {
    let theme = |key, fallback| scheme.map_or(fallback, |t| t.color(key));
    let z = m.scale as f32;
    let pt = |p| m.pt(transform(c, p));
    let k = string(c, "led_color");
    let (off, lit) = led_palette(k);
    let mix = |a: Color, b: Color, t: f32| {
        let blend = |x, y| x + (y - x) * t;
        Color::from_rgb(blend(a.r, b.r), blend(a.g, b.g), blend(a.b, b.b))
    };
    let white = k == "white";
    let body = power.map_or(off, |p| mix(off, lit, 0.58 + 0.42 * p));
    let border = if selected {
        theme("comp_sel", BLUE)
    } else if white {
        rgb(0x596477)
    } else {
        mix(
            body,
            Color::WHITE,
            if power.is_some() { 0.45 } else { 0.28 },
        )
    };
    let pen = |color, width: f32| {
        Stroke::default()
            .with_color(color)
            .with_width((width * z).max(0.75))
            .with_line_cap(canvas::LineCap::Round)
            .with_line_join(canvas::LineJoin::Round)
    };
    let wire = theme("wire", WIRE);
    let (dx, dy) = (DIODE_HALF_WIDTH, DIODE_HALF_HEIGHT);
    for (a, b) in [((-40., 0.), (-dx, 0.)), ((dx, 0.), (40., 0.))] {
        draw_symbol_line(f, pt(a), pt(b), wire, (2. * z).max(0.75));
    }
    if let Some(p) = power {
        for (radius, alpha) in [(25., 0.13), (19., 0.22)] {
            f.fill(
                &Path::circle(pt((0., 0.)), radius * z),
                Color {
                    a: alpha * p,
                    ..lit
                },
            );
        }
    }
    let lens = Path::new(|path| {
        let [a, b, c] = DIODE_TRIANGLE.map(pt);
        path.move_to(a);
        path.line_to(b);
        path.line_to(c);
        path.close();
    });
    if power.is_some() {
        let highlight = canvas::gradient::Linear::new(pt((-dx, -dy)), pt((dx, dy)))
            .add_stop(0., body)
            .add_stop(0.56, mix(body, Color::WHITE, 0.68))
            .add_stop(1., body);
        f.fill(&lens, highlight);
    } else {
        f.fill(&lens, body);
    }
    f.stroke(&lens, pen(border, 2.));
    draw_symbol_line(f, pt((dx, -dy)), pt((dx, dy)), border, (2. * z).max(0.75));
    // Parallel shafts and complete, separated two-sided arrowheads. A light
    // LED has a dark backing so its rays don't disappear in a light theme.
    let arrow = if power.is_some() {
        mix(lit, Color::WHITE, 0.45)
    } else {
        mix(off, Color::WHITE, 0.30)
    };
    let width = if power.is_some() { 2. } else { 1.65 };
    for (start, tip) in LED_RAYS {
        let ray = Path::new(|path| {
            path.move_to(pt(start));
            path.line_to(pt(tip));
            path.move_to(pt((tip.0 - 5.5, tip.1 + 1.5)));
            path.line_to(pt(tip));
            path.line_to(pt((tip.0 - 1.5, tip.1 + 5.5)));
        });
        if white {
            f.stroke(&ray, pen(rgb(0x586377), width + 1.15));
        }
        f.stroke(&ray, pen(arrow, width));
    }
}

fn draw_part(f: &mut Ink<'_>, m: &Map, c: &Value, selected: bool, source: Option<(&App, usize)>) {
    paint_part(
        f,
        m,
        c,
        selected,
        source,
        source.map(|(app, _)| app.appearance.scheme()),
    );
}
pub(crate) fn draw_part_themed(
    f: &mut Frame,
    m: &Map,
    c: &Value,
    selected: bool,
    source: Option<(&App, usize)>,
    scheme: Option<&preferences::Scheme>,
) {
    paint_part(&mut Ink::Screen(f), m, c, selected, source, scheme);
}

fn paint_part(
    f: &mut Ink<'_>,
    m: &Map,
    c: &Value,
    selected: bool,
    source: Option<(&App, usize)>,
    scheme: Option<&preferences::Scheme>,
) {
    let rgb_key = |key, default| scheme.map_or(default, |theme| theme.color(key));
    let part = rgb_key("component", PART);
    let base_wire = rgb_key("wire", WIRE);
    let foreground = rgb_key("text", WHITE);
    let accent = rgb_key("comp_sel", BLUE);
    let panel = rgb_key("panel", PANEL);
    let part_body = rgb_key("comp_body", BODY);
    let background = rgb_key("bg", INK);
    let edge = rgb_key("panel_brd", EDGE);
    let muted = rgb_key("text_dim", MUTED);
    let reading = source.and_then(|(a, i)| a.reading(i));
    let k = catalog::symbol(kind(c));
    let z = m.scale as f32;
    let color = if selected { accent } else { part };
    let w = (2. * z).clamp(1.4, 3.4);
    let pt = |x: f64, y: f64| m.pt(transform(c, (x, y)));
    let seg = |f: &mut Ink<'_>, a, b, d, e| stroke(f, pt(a, b), pt(d, e), color, w);
    let leads = |f: &mut Ink<'_>, g: f64| {
        stroke(f, pt(-40., 0.), pt(-g, 0.), base_wire, w);
        stroke(f, pt(g, 0.), pt(40., 0.), base_wire, w);
    };
    let mut top = -25.;
    let mut bottom = 25.;
    let txt = (11. * z).clamp(9., 21.);
    let mut detail = si(value(c), string(c, "unit")).replace(' ', "");
    if let Some(g) = boards::geometry(c) {
        devices::draw(
            f,
            m,
            c,
            &g,
            if selected { accent } else { rgb(0x76aaa9) },
            base_wire,
        );
        top = g.center - g.height / 2. - 12.;
        detail.clear();
    } else {
        match k {
            "NET_LABEL_IN" | "NET_LABEL_OUT" => {
                draw_symbol_line(f, pt(-15., 0.), pt(9., 0.), color, 2. * z);
                let arrow = Path::new(|p| {
                    p.move_to(pt(15., 0.));
                    p.line_to(pt(9., -3.3));
                    p.line_to(pt(9., 3.3));
                    p.close();
                });
                f.fill(&arrow, color);
                f.stroke(
                    &arrow,
                    Stroke::default().with_color(color).with_width(2. * z),
                );
                label(
                    f,
                    pt(0., -9.5),
                    passives::caption(c, "sheet_label"),
                    foreground,
                    txt * 0.84,
                );
            }
            "PORT" => {
                let shape = Path::new(|p| {
                    p.move_to(pt(-22., -8.));
                    for (x, y) in [(4., -8.), (12., 0.), (4., 8.), (-22., 8.)] {
                        p.line_to(pt(x, y));
                    }
                    p.close();
                });
                f.fill(&shape, part_body);
                f.stroke(&shape, Stroke::default().with_color(color).with_width(w));
                draw_symbol_line(f, pt(12., 0.), pt(16., 0.), base_wire, 2. * z);
                label(
                    f,
                    pt(-7., 0.),
                    passives::caption(c, "port_name"),
                    foreground,
                    txt * 0.8,
                );
                let direction = string(c, "port_dir");
                label(
                    f,
                    pt(0., -15.),
                    if direction.is_empty() {
                        "IN".into()
                    } else {
                        direction.to_uppercase()
                    },
                    muted,
                    txt * 0.7,
                );
            }
            "SUBCKT" => {
                let ((width, height), local) = block_geometry(c);
                let (a, b) = (width / 2., height / 2.);
                let text = Color::parse(string(c, "ic_text_color")).unwrap_or(foreground);
                let custom_body = Color::parse(string(c, "ic_body_color")).unwrap_or(part_body);
                let outline = Path::new(|p| {
                    p.move_to(pt(-a, -b));
                    p.line_to(pt(-6., -b));
                    p.bezier_curve_to(pt(-6., -b + 8.), pt(6., -b + 8.), pt(6., -b));
                    p.line_to(pt(a, -b));
                    p.line_to(pt(a, b));
                    p.line_to(pt(-a, b));
                    p.close();
                });
                f.fill(&outline, custom_body);
                f.stroke(&outline, Stroke::default().with_color(color).with_width(w));
                for ((x, y), pin) in local.into_iter().zip(list(c, "ic_pins")) {
                    let (u, v) = (x.clamp(-a, a), y.clamp(-b, b));
                    stroke(f, pt(x, y), pt(u, v), base_wire, w);
                    label(
                        f,
                        pt(u + (u - x) * 0.73, v + (v - y) * 0.73),
                        name(pin),
                        text,
                        txt * 0.72,
                    );
                }
                let title = string(c, "ic_label");
                label(
                    f,
                    pt(0., 0.),
                    if title.is_empty() {
                        string(c, "subckt_name")
                    } else {
                        title
                    },
                    text,
                    txt * 0.9,
                );
                top = -b - 12.;
                detail.clear();
            }
            "KEYPAD4X4" => keypad_view::draw(
                f,
                m,
                c,
                source.map_or(0, |(a, _)| a.keypad.mask(name(c))),
                keypad_view::Paint {
                    outline: color,
                    accent,
                    body: part_body,
                    panel,
                    text: foreground,
                    muted,
                    wire: base_wire,
                },
            ),
            "MUX2" | "IC555" | "ADC_BRIDGE" | "DAC_BRIDGE" | "COMPARATOR" => {
                digital_symbols::draw(
                    f,
                    m,
                    c,
                    digital_symbols::Paint {
                        outline: color,
                        wire: base_wire,
                        body: part_body,
                        title: part,
                        label: muted,
                        width: w,
                    },
                );
                // Keep the timer reference between its two upper pin rows.
                top = if k == "IC555" { -41. } else { -25. };
                detail.clear();
            }
            "COUNTER" => {
                let n = pins(c).len() - 1;
                let h = 23f64.max(9. * n as f64 + 5.);
                let shape = Path::new(|p| {
                    p.move_to(pt(-30., -h));
                    p.line_to(pt(30., -h));
                    p.line_to(pt(30., h));
                    p.line_to(pt(-30., h));
                    p.close();
                });
                f.fill(&shape, part_body);
                f.stroke(&shape, Stroke::default().with_color(color).with_width(w));
                seg(f, -40., 0., -30., 0.);
                let mut count = 0u32;
                for j in 0..n {
                    let y = (2. * j as f64 + 1. - n as f64) * 9.;
                    seg(f, 30., y, 40., y);
                    if reading.is_some_and(|r| {
                        r.volts[if j == 0 { 0 } else { j + 1 }] >= if r.logic { 0.5 } else { 3.5 }
                    }) {
                        count |= 1 << j;
                    }
                }
                label(
                    f,
                    pt(0., 0.),
                    format!("CNT {count:0n$b}"),
                    color,
                    txt * 0.78,
                );
                top = -h - 13.;
                detail.clear();
            }
            "DFF" | "SRFF" | "JKFF" | "TFF" => {
                let shape = Path::new(|p| {
                    p.move_to(pt(-30., -23.));
                    p.line_to(pt(30., -23.));
                    p.line_to(pt(30., 23.));
                    p.line_to(pt(-30., 23.));
                    p.close();
                });
                f.fill(&shape, part_body);
                f.stroke(&shape, Stroke::default().with_color(color).with_width(w));
                for y in [-11., 11.] {
                    seg(f, -40., y, -30., y);
                    seg(f, 30., y, 40., y);
                }
                seg(f, 0., -33., 0., -23.);
                seg(f, 0., 23., 0., 33.);
                let (a, b) = match k {
                    "SRFF" => ("S", "R"),
                    "JKFF" => ("J", "K"),
                    "DFF" => ("D", "CLK"),
                    _ => ("T", "CLK"),
                };
                for (x, y, s) in [
                    (-22., -11., a),
                    (-20., 11., b),
                    (23., -11., "Q"),
                    (23., 11., "Q′"),
                    (0., -16., k),
                ] {
                    label(f, pt(x, y), s, color, txt * 0.7);
                }
                let bit = reading.map_or("–", |r| {
                    if r.volts[0] >= if r.logic { 0.5 } else { 3.5 } {
                        "1"
                    } else {
                        "0"
                    }
                });
                label(f, pt(0., 2.), bit, foreground, txt);
                detail.clear();
                top = -45.;
            }
            "AND" | "NAND" | "OR" | "NOR" | "XOR" | "NOT" => {
                let count = pins(c).len() - 1;
                let h = (count + 1) as f64 * 10.;
                let invert = matches!(k, "NAND" | "NOR" | "NOT");
                let end = if invert { 23. } else { 30. };
                let half = (end + 30.) / 2.;
                let or = matches!(k, "OR" | "NOR" | "XOR");
                let shape = Path::new(|p| {
                    p.move_to(pt(-30., -h));
                    if k == "NOT" {
                        p.line_to(pt(end, 0.));
                        p.line_to(pt(-30., h));
                    } else if or {
                        p.quadratic_curve_to(pt(-30. + half * 1.1, -h), pt(end, 0.));
                        p.quadratic_curve_to(pt(-30. + half * 1.1, h), pt(-30., h));
                        p.quadratic_curve_to(pt(-30. + half * 0.5, 0.), pt(-30., -h));
                    } else {
                        let a = half - 30.;
                        p.line_to(pt(a, -h));
                        p.bezier_curve_to(
                            pt(a + half * 0.552, -h),
                            pt(end, -h * 0.552),
                            pt(end, 0.),
                        );
                        p.bezier_curve_to(pt(end, h * 0.552), pt(a + half * 0.552, h), pt(a, h));
                        p.line_to(pt(-30., h));
                    }
                    p.close();
                });
                let pen = Stroke::default().with_color(color).with_width(w);
                f.fill(&shape, part_body);
                f.stroke(&shape, pen);
                if k == "XOR" {
                    f.stroke(
                        &Path::new(|p| {
                            p.move_to(pt(-35., -h));
                            p.quadratic_curve_to(pt(-35. + half * 0.5, 0.), pt(-35., h));
                        }),
                        pen,
                    );
                }
                for j in 0..count {
                    let y = (2. * j as f64 - count as f64 + 1.) * 10.;
                    let edge = if or {
                        -30. + half * 0.25 * (1. - (y / h).powi(2))
                    } else {
                        -30.
                    };
                    if c["dig_input_neg"][j] == true {
                        f.stroke(&Path::circle(pt(edge - 3.5, y), 3.5 * z), pen);
                        seg(f, -40., y, edge - 7., y);
                    } else {
                        seg(f, -40., y, edge, y);
                    }
                }
                if invert {
                    f.stroke(&Path::circle(pt(26.5, 0.), 3.5 * z), pen);
                }
                seg(f, 30., 0., 40., 0.);
                top = -h - 12.;
                detail.clear();
            }
            "GND" => {
                passives::ground(f, m, c, color);
                detail.clear();
            }
            "NODE" => {
                f.fill(&Path::circle(pt(0., 0.), 5.5 * z), color);
                detail.clear();
            }
            "V" | "VAC" | "I" => passives::source(f, m, c, [base_wire, color, part_body, part]),
            "R" | "POT" | "LDR" | "FSR" | "PTC" | "PTC_SWITCH" | "NTC" | "STRAIN" | "SHUNT"
            | "Z" => {
                if matches!(k, "POT" | "Z") {
                    for (a, b) in [(-40., -30.), (30., 40.)] {
                        draw_symbol_line(f, pt(a, 0.), pt(b, 0.), base_wire, 2. * z);
                    }
                } else {
                    leads(f, 30.);
                }
                let outline = Path::new(|p| {
                    p.move_to(pt(-30., -15.));
                    p.line_to(pt(30., -15.));
                    p.line_to(pt(30., 15.));
                    p.line_to(pt(-30., 15.));
                    p.close();
                });
                f.fill(&outline, part_body);
                f.stroke(&outline, Stroke::default().with_color(color).with_width(w));
                if matches!(k, "NTC" | "PTC" | "PTC_SWITCH")
                    || catalog::model(kind(c))["NTC_MODELS"].is_array()
                {
                    seg(f, -22., 20., -14., 20.);
                    seg(f, -14., 20., 15., -20.);
                } else if k == "Z" {
                    detail = miniatures::impedance_caption(c);
                } else {
                    for j in 0..6 {
                        let x = -30. + 10. * j as f64;
                        let y = if j % 2 == 0 { 9. } else { -9. };
                        stroke(f, pt(x, y), pt(x + 10., -y), part, (1.5 * z).clamp(1., 3.));
                    }
                }
                if k == "POT" {
                    switches::draw_pot_arrow(f, m, c, accent, muted);
                    top = -36.;
                    bottom = 28.;
                    detail = si(value(c), "Ω").replace(' ', "");
                }
                if k == "LDR" {
                    for x in [-12., 4.] {
                        seg(f, x - 7., -22., x, -12.);
                        seg(f, x, -12., x - 5., -14.);
                        seg(f, x, -12., x, -17.);
                    }
                }
                let kind = kind(c);
                let model = catalog::model(kind);
                if let Some(nominal) = model["NTC_MODELS"][0].as_f64() {
                    detail = format!("NTC {}k · {} °C", nominal / 1000., value(c));
                } else if model["TEMPERATURE_RANGES"].is_array() {
                    detail = format!("{kind} · {} °C", value(c));
                } else if sensors::range(c).is_some() {
                    let tag = match kind {
                        "STRAIN" => "SG",
                        "PTC_SWITCH" => "PTC-S",
                        _ => kind,
                    };
                    detail = format!("{tag} · {} {}", value(c), string(c, "unit"));
                }
            }
            "C" => {
                // The engine keeps the C alias for all three capacitor types.
                // Only the electrolytic's drawing has a curved negative plate.
                let line = |f: &mut Ink<'_>, a: Pt, b: Pt, ink| {
                    draw_symbol_line(f, pt(a.0, a.1), pt(b.0, b.1), ink, w);
                };
                for (a, b) in [((-40., 0.), (-8., 0.)), ((8., 0.), (40., 0.))] {
                    line(f, a, b, base_wire);
                }
                line(f, (-8., -15.), (-8., 15.), color);
                if kind(c) == "C_ELECTROLYTIC" {
                    let plate = Path::new(|path| {
                        path.move_to(pt(12., -15.));
                        path.quadratic_curve_to(pt(4., 0.), pt(12., 15.));
                    });
                    f.stroke(&plate, Stroke::default().with_color(color).with_width(w));
                    line(f, (-22., -12.), (-14., -12.), color);
                    line(f, (-18., -16.), (-18., -8.), color);
                } else {
                    line(f, (8., -15.), (8., 15.), color);
                }
            }
            "L" => passives::inductor(f, m, c, base_wire, color),
            "LED" => {
                let current = source
                    .and_then(|(a, i)| a.report.as_ref()?.led_current(i))
                    .or_else(|| reading.and_then(|r| r.current))
                    .unwrap_or_default();
                let digital = reading.is_some_and(|r| r.logic && r.volts[0] > r.volts[1]);
                draw_led(f, m, c, selected, led_power(current, digital), scheme);
                top = -34.;
                detail.clear();
            }
            "LAMP" => {
                switches::draw_bulb(f, m, c, selected, reading, base_wire, accent);
                top = -44.;
                bottom = 46.;
            }
            "SPST" | "SPDT" | "SPDT3" | "DPDT" | "RELAY" => {
                let relay_active = reading.and_then(|r| r.relay_closed).unwrap_or(false);
                switches::draw_switch(
                    f,
                    m,
                    c,
                    relay_active,
                    [base_wire, color, rgb_key("pin", PART)],
                );
                if k == "DPDT" {
                    top = -52.;
                }
                detail.clear();
            }
            "LOGIC_STATE" | "CLK" => {
                let high = reading.map_or(value(c) > 0., |r| {
                    r.volts[0] >= if r.logic { 0.5 } else { 3.5 }
                });
                let fill = if k == "CLK" {
                    if c["clk_running"] == true {
                        if high { 0x3498db } else { 0x2980b9 }
                    } else if high {
                        0xbdc3c7
                    } else {
                        0x7f8c8d
                    }
                } else if high {
                    0x27ae60
                } else {
                    0xc0392b
                };
                let shape = Path::new(|p| {
                    p.move_to(pt(-24., -15.));
                    p.line_to(pt(24., -15.));
                    p.quadratic_curve_to(pt(30., -15.), pt(30., -9.));
                    p.line_to(pt(30., 9.));
                    p.quadratic_curve_to(pt(30., 15.), pt(24., 15.));
                    p.line_to(pt(-24., 15.));
                    p.quadratic_curve_to(pt(-30., 15.), pt(-30., 9.));
                    p.line_to(pt(-30., -9.));
                    p.quadratic_curve_to(pt(-30., -15.), pt(-24., -15.));
                    p.close();
                });
                f.fill(&shape, rgb(fill));
                f.stroke(&shape, Stroke::default().with_color(color).with_width(w));
                seg(f, 30., 0., 40., 0.);
                label(
                    f,
                    pt(0., 0.),
                    if high { "1" } else { "0" },
                    foreground,
                    txt * 2.,
                );
                detail.clear();
                if k == "CLK" {
                    for (a, b, d, e) in [
                        (-26., -4., -23., -4.),
                        (-23., -4., -23., -11.),
                        (-23., -11., -16., -11.),
                        (-16., -11., -16., -4.),
                        (-16., -4., -13., -4.),
                    ] {
                        stroke(f, pt(a, b), pt(d, e), foreground, 1.5 * z);
                    }
                    detail = si(num(c, "frequency", 1.), "Hz");
                }
            }
            "MULTIMETER" => {
                top = -59.;
                detail.clear();
                bottom = 49.;
                for x in [-40., 40.] {
                    stroke(f, pt(x, 22.), pt(x, 60.), base_wire, w);
                }
                let reading = source.and_then(|(a, i)| a.meter_display(i, false));
                f.with_save(|f| {
                    let center = pt(0., 0.);
                    f.translate(iced::Vector::new(center.x, center.y));
                    f.rotate(num(c, "angle", 0.).to_radians() as f32);
                    f.translate(iced::Vector::new(-center.x, -center.y));

                    let shell = Path::rounded_rectangle(
                        Point::new(center.x - 50. * z, center.y - 38. * z),
                        Size::new(100. * z, 60. * z),
                        (4. * z).into(),
                    );
                    f.fill(&shell, part_body);
                    f.stroke(&shell, Stroke::default().with_color(color).with_width(w));
                    let lcd = Path::rounded_rectangle(
                        Point::new(center.x - 44. * z, center.y - 33. * z),
                        Size::new(88. * z, 25. * z),
                        (2. * z).into(),
                    );
                    f.fill(&lcd, background);
                    f.stroke(&lcd, Stroke::default().with_color(edge).with_width(1.));
                    let mut t = canvas::Text {
                        content: reading.unwrap_or("− − −".into()),
                        position: Point::new(center.x, center.y - 20. * z),
                        color: part,
                        size: (txt * 1.15).into(),
                        font: iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::MONOSPACE
                        },
                        horizontal_alignment: alignment::Horizontal::Center,
                        vertical_alignment: alignment::Vertical::Center,
                        ..Default::default()
                    };
                    f.fill_text(t.clone());
                    t.position.y = center.y + 7. * z;
                    t.content = if c["meter_quantity"] == "OHM" {
                        "Ω".into()
                    } else {
                        format!(
                            "{} {}",
                            if c["meter_quantity"] == "A" { "A" } else { "V" },
                            if c["meter_coupling"] == "AC" {
                                "AC"
                            } else {
                                "DC"
                            }
                        )
                    };
                    t.color = muted;
                    t.size = txt.into();
                    t.font = iced::Font::MONOSPACE;
                    f.fill_text(t);
                });
                for x in [-40., 40.] {
                    label(
                        f,
                        pt(if x < 0. { -49. } else { 49. }, 46.),
                        if x < 0. { "+" } else { "−" },
                        if x < 0. { rgb(0xe94560) } else { foreground },
                        txt,
                    );
                }
            }
            "OSC" | "FGEN" => {
                let scope = k == "OSC";
                let (a, b) = if scope { (30., 22.) } else { (34., 19.) };
                let rect = |w: f64, h: f64, y: f64| {
                    Path::new(|p| {
                        p.move_to(pt(-w, y - h));
                        p.line_to(pt(w, y - h));
                        p.line_to(pt(w, y + h));
                        p.line_to(pt(-w, y + h));
                        p.close();
                    })
                };
                if scope {
                    for x in [-1., 1.] {
                        for y in [-1., 1.] {
                            seg(f, 40. * x, 20. * y, 30. * x, 10. * y);
                        }
                    }
                } else {
                    leads(f, a);
                }
                let body = rect(a, b, 0.);
                f.fill(&body, part_body);
                f.stroke(&body, Stroke::default().with_color(color).with_width(w));
                if scope {
                    let lcd = rect(26., 15., 1.);
                    f.fill(&lcd, rgb(0x141e16));
                    f.stroke(&lcd, Stroke::default().with_color(edge));
                    for (x, y, s) in [
                        (-25., -11., "A+"),
                        (-25., 11., "A−"),
                        (25., -11., "B+"),
                        (25., 11., "B−"),
                    ] {
                        label(f, pt(x, y), s, foreground, 7. * z);
                    }
                }
                let capture = source.and_then(|(app, i)| {
                    let r = app.report.as_deref()?;
                    if !matches!(r.mode, Analysis::Transient(_)) {
                        return None;
                    }
                    Some(if scope {
                        acquisition::Capture::scope(c, Some(r), i, app.sheet(), false)
                    } else {
                        acquisition::Capture::generator(c, Some(r), i)
                    })
                });
                if let Some(data) = capture {
                    if !scope {
                        label(f, pt(-28., 0.), "−", foreground, 10. * z);
                        label(f, pt(28., 0.), "+", foreground, 10. * z);
                    }
                    for (ch, trace) in data.channels.iter().enumerate() {
                        if trace.points.len() < 2 {
                            continue;
                        }
                        let waveform = Path::new(|p| {
                            for (j, (x, y)) in trace.divisions().enumerate() {
                                let q = pt(40. * x - 20., 1. - 3. * y.clamp(-4., 4.));
                                if j == 0 {
                                    p.move_to(q);
                                } else {
                                    p.line_to(q);
                                }
                            }
                        });
                        let hue = if !scope {
                            rgb(0x50dc78)
                        } else if ch == 0 {
                            rgb(0xffd45c)
                        } else {
                            rgb(0x65d9ff)
                        };
                        f.stroke(
                            &waveform,
                            Stroke::default()
                                .with_color(hue)
                                .with_width((1.3 * z).max(1.)),
                        );
                    }
                } else {
                    miniatures::idle(f, m, c, scope, part);
                }
                label(
                    f,
                    pt(if scope { 0. } else { -21. }, -b + 5.),
                    if scope { "XSC" } else { "FGEN" },
                    muted,
                    7. * z,
                );
                top = -b - 12.;
                bottom = b + 12.;
                detail.clear();
                if !scope {
                    detail = si(num(c, "frequency", 60.), "Hz");
                }
            }
            "XFMR" | "XFMR_CT" => draw_transformer(f, m, c, selected, scheme),
            k if semiconductors::handles(k) => semiconductors::draw(f, m, c, selected, scheme),
            _ => {
                let (a, b) = (27., 24.);
                let rect = Path::new(|p| {
                    p.move_to(pt(-a, -b));
                    p.line_to(pt(a, -b));
                    p.line_to(pt(a, b));
                    p.line_to(pt(-a, b));
                    p.close();
                });
                for pin in pins(c) {
                    stroke(f, m.pt(pin), pt(0., 0.), color, w);
                }
                f.fill(&rect, background);
                f.stroke(&rect, Stroke::default().with_color(color).with_width(w));
                label(
                    f,
                    pt(0., 0.),
                    if k == "COUNTER" { "CNT" } else { k },
                    color,
                    txt * 0.84,
                );
                top = -b - 15.;
                detail.clear();
            }
        }
    }
    if z > 0.32
        && !transformer(k)
        && !semiconductors::handles(k)
        && !matches!(
            k,
            "GND" | "NODE" | "PORT" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "KEYPAD4X4"
        )
    {
        if k != kind(c) && k != "C" && !catalog::model(kind(c))["TEMPERATURE_RANGES"].is_array() {
            detail = kind(c).into();
        }
        let origin = pt(0., 0.);
        f.with_save(|f| {
            f.translate(iced::Vector::new(origin.x, origin.y));
            f.rotate(num(c, "angle", 0.).to_radians() as f32);
            let print = |f: &mut Ink<'_>, y: f64, content: &str, color: Color| {
                f.fill_text(canvas::Text {
                    content: content.into(),
                    position: Point::new(0., y as f32 * z),
                    color,
                    size: txt.into(),
                    font: iced::Font::MONOSPACE,
                    horizontal_alignment: alignment::Horizontal::Center,
                    vertical_alignment: alignment::Vertical::Center,
                    ..Default::default()
                });
            };
            print(f, top, name(c), foreground);
            if !detail.is_empty() {
                print(f, bottom, &detail, muted);
            }
        });
    }
    for (n, p) in pins(c).iter().enumerate() {
        let a = m.pt(*p);
        let reference_pin = matches!(
            k,
            "V" | "VAC"
                | "I"
                | "L"
                | "Z"
                | "GND"
                | "PORT"
                | "NET_LABEL_IN"
                | "NET_LABEL_OUT"
                | "KEYPAD4X4"
        );
        let pin_color = if k == "MULTIMETER" && n == 0 {
            rgb(0xe94560)
        } else if reference_pin {
            rgb_key("pin", PART)
        } else {
            part
        };
        if !transformer(k) && !switches::is_switch(k) && k != "NODE" {
            let pin_radius = if reference_pin {
                5. * z
            } else {
                ((if k == "MULTIMETER" { 5.5 } else { 4.7 }) * z).clamp(2., 9.)
            };
            f.fill(&Path::circle(a, pin_radius), pin_color);
        }
    }
}

pub(crate) const PAPER_SIZES: [&str; 13] = [
    "LETTER", "LEGAL", "A0", "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10",
];

// Half extents in scene units, same 7 units/mm and landscape orientation as Qt.
fn paper(s: &Value) -> Option<Pt> {
    (s["paper_visible"] == true).then(|| paper_halves(s))
}
pub(super) fn paper_halves(s: &Value) -> Pt {
    let (w, h) = match string(s, "paper_format") {
        "LETTER" => (279., 216.),
        "LEGAL" => (356., 216.),
        "A0" => (1189., 841.),
        "A1" => (841., 594.),
        "A2" => (594., 420.),
        "A3" => (420., 297.),
        "A5" => (210., 148.),
        "A6" => (148., 105.),
        "A7" => (105., 74.),
        "A8" => (74., 52.),
        "A9" => (52., 37.),
        "A10" => (37., 26.),
        _ => (297., 210.),
    };
    (w * 3.5, h * 3.5)
}

fn paper_inner(w: f64, h: f64) -> Pt {
    let margin = 84_f64.min(w * 0.16).min(h * 0.30);
    (w - margin, h - margin)
}

fn title_logo(s: &Value, cache: &logo::Cache) -> Option<iced::widget::image::Handle> {
    cache.get(
        string(&s["title_block"], "logo_data"),
        s["title_block"]["logo_mode"] == "monochrome",
    )
}

struct TitleLayout {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    row: f64,
    logo_width: f64,
    font_size: f64,
    lines: [String; 6],
}

fn title_layout(s: &Value, english: bool, (x, y): Pt, has_logo: bool) -> TitleLayout {
    let row = 150_f64.min(y * 0.7) / 6.;
    let lines = dialogs::TITLE.map(|(key, en, es)| {
        format!(
            "{}: {}",
            if english { en } else { es },
            string(&s["title_block"], key)
        )
    });
    let length = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f64;
    let logo_width = if has_logo { 120_f64.min(x * 0.24) } else { 0. };
    let font_size = (row * 0.75).min((2. * x - 16. - logo_width) / (length * 0.62));
    let base = (2. * x * 0.45).min(420.);
    let block_width = (length * 0.62 * font_size + 16. + logo_width)
        .max(base)
        .min(2. * x);
    TitleLayout {
        left: x - block_width + logo_width,
        right: x,
        top: y - 6. * row,
        bottom: y,
        row,
        logo_width,
        font_size,
        lines,
    }
}

fn draw_paper(f: &mut Ink<'_>, map: &Map, app: &App, cache: &logo::Cache) {
    paint_paper(
        f,
        map,
        app.sheet(),
        cache,
        app.appearance.scheme(),
        app.english,
        false,
    );
}

fn paint_paper(
    f: &mut Ink<'_>,
    map: &Map,
    s: &Value,
    cache: &logo::Cache,
    scheme: &preferences::Scheme,
    english: bool,
    printing: bool,
) {
    let Some((w, h)) = (if printing {
        Some(paper_halves(s))
    } else {
        paper(s)
    }) else {
        return;
    };
    let border = scheme.color("panel_brd");
    let accent = scheme.color("comp_sel");
    let wire = scheme.color("wire");
    let z = map.scale as f32;
    let ink = Stroke::default()
        .with_width((num(s, "paper_line_width", 2.5).clamp(0.5, 10.) as f32 * z).max(0.6));
    let rect = |x: f64, y: f64| {
        Path::rectangle(
            map.pt((-x, -y)),
            Size::new(2. * x as f32 * z, 2. * y as f32 * z),
        )
    };
    let (x, y) = paper_inner(w, h);
    if printing {
        // Qt deliberately prints only the inner page margin with a solid pen.
        f.stroke(&rect(x, y), ink.with_color(Color::BLACK));
    } else {
        f.stroke(&rect(w, h), ink.with_color(border));
        f.stroke(
            &rect(x, y),
            Stroke {
                line_dash: canvas::LineDash {
                    segments: &[6., 4.],
                    offset: 0,
                },
                ..ink.with_color(accent)
            },
        );
    }
    if s["title_block_visible"] != true
        && !(printing
            && (dialogs::TITLE
                .iter()
                .any(|(key, _, _)| !string(&s["title_block"], key).trim().is_empty())
                || !string(&s["title_block"], "logo_data").is_empty()))
    {
        return;
    }
    let logo = title_logo(s, cache);
    let TitleLayout {
        left,
        top,
        row,
        lines,
        logo_width: lw,
        font_size: size,
        ..
    } = title_layout(s, english, (x, y), logo.is_some());
    let rect = Path::rectangle(
        map.pt((left - lw, top)),
        Size::new((x - left + lw) as f32 * z, (6. * row) as f32 * z),
    );
    f.fill(&rect, scheme.color("panel"));
    f.stroke(&rect, ink.with_color(accent));
    if let Some(handle) = logo {
        f.draw_image(
            Rectangle::new(
                map.pt((left - lw + 8., top + 8.)),
                Size::new((lw - 16.) as f32 * z, (6. * row - 16.) as f32 * z),
            ),
            &handle,
        );
        stroke(
            f,
            map.pt((left, top)),
            map.pt((left, y)),
            accent,
            z.max(0.5),
        );
    }
    for (i, content) in lines.into_iter().enumerate() {
        let row_y = top + i as f64 * row;
        if i > 0 {
            stroke(
                f,
                map.pt((left, row_y)),
                map.pt((x, row_y)),
                accent,
                z.max(0.5),
            );
        }
        f.fill_text(canvas::Text {
            content,
            position: map.pt((left + 8., row_y + row / 2.)),
            color: wire,
            size: (size as f32 * z).into(),
            font: iced::Font::MONOSPACE,
            vertical_alignment: alignment::Vertical::Center,
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::*;
    #[test]
    fn snap_is_optional_and_selects_closest_pin_even_at_different_zoom_levels() {
        let s = json!({"snap_enabled":false,"components":[
            {"name":"A","type":"R","x":0,"y":0},{"name":"B","type":"R","x":8,"y":0}],
            "wires":[]});
        for zoom in [0.25, 1., 4.] {
            assert_eq!(attach(&s, (47., 0.), zoom), (48., 0.));
            assert_eq!(attach(&s, (101., 55.), zoom), (101., 55.));
        }
        assert_eq!(placement_point(&s, (9., 15.)), (9., 15.));
        assert_eq!(placement_point(&json!({}), (10., 30.)), (0., 40.));
    }
    #[test]
    fn foreground_marks_only_real_open_ends_and_four_way_junctions_not_crossings() {
        let s = json!({"components":[{"name":"R1","type":"R","x":-80,"y":0}],"wires":[
            line((-40.,0.),(0.,0.)),line((0.,0.),(40.,0.)),
            line((0.,-40.),(0.,0.)),line((0.,0.),(0.,40.)),
            line((20.,-80.),(20.,80.)),line((20.,40.),(60.,40.))]});
        let hints = WireHints::new(&s);
        assert_eq!(hints.junctions, vec![(0., 0.)]);
        assert_eq!(
            hints.open,
            vec![
                (40., 0.),
                (0., -40.),
                (0., 40.),
                (20., -80.),
                (20., 80.),
                (60., 40.)
            ]
        );
        assert!(!hints.open.contains(&(20., 40.))); // free end terminating along another wire
    }
    #[test]
    fn hover_is_scoped_to_the_electrical_net_and_does_not_change_the_sheet() {
        let s = json!({"components":[{"name":"A","type":"R","x":0,"y":0},
               {"name":"B","type":"R","x":160,"y":0}],"wires":[line((40.,0.),(120.,0.))]});
        let h = WireHints::new(&s);
        assert_eq!(
            h.hovered_net(&s, (45., 0.)).collect::<Vec<_>>(),
            vec![(40., 0.), (120., 0.)]
        );
        assert_eq!(
            h.hovered_net(&s, (-40., 0.)).collect::<Vec<_>>(),
            vec![(-40., 0.)]
        );
        assert_eq!(h.hovered_net(&s, (80., 99.)).count(), 0);
    }
}

#[cfg(test)]
mod marquee_tests {
    use super::*;
    use canvas::Program;
    use mouse::{Button::*, Event::*};

    const BOUNDS: Rectangle = Rectangle {
        x: 214.,
        y: 88.,
        width: 700.,
        height: 480.,
    };

    fn fixture() -> App {
        let mut app = App::new();
        app.home = false;
        app.started = true;
        app.viewport = Viewport {
            center: (0., 0.),
            span: (700., 480.),
            zoom: 1.,
        };
        *app.edit() = json!({"components":[
            {"name":"R1","type":"R","x":-80,"y":-40},
            {"name":"R2","type":"R","x":80,"y":-40},
            {"name":"R3","type":"R","x":200,"y":120}],
            "wires":[line((-40.,-40.),(40.,-40.)),line((-200.,50.),(200.,50.)),
                     line((100.,150.),(180.,90.))]});
        app
    }
    fn point(app: &App, world: Pt) -> Point {
        let point = app.viewport.map(BOUNDS).pt(world);
        Point::new(BOUNDS.x + point.x, BOUNDS.y + point.y)
    }
    fn send(app: &mut App, state: &mut Interaction, event: canvas::Event, p: Point) -> Option<Msg> {
        let (_, msg) = Board(app).update(state, event, BOUNDS, mouse::Cursor::Available(p));
        if let Some(msg) = &msg {
            let _ = app.update(msg.clone());
        }
        msg
    }
    fn gesture(app: &mut App, state: &mut Interaction, from: Pt, to: Pt) {
        let (a, b) = (point(app, from), point(app, to));
        send(app, state, canvas::Event::Mouse(ButtonPressed(Left)), a);
        send(
            app,
            state,
            canvas::Event::Mouse(CursorMoved { position: b }),
            b,
        );
        send(app, state, canvas::Event::Mouse(ButtonReleased(Left)), b);
    }

    #[test]
    fn probes_snap_drag_reattach_and_remove_with_history() {
        let mut app = fixture();
        let mut state = Interaction::default();
        let _ = app.update(Msg::Tool(Tool::Probe(probes::Quantity::Voltage)));
        gesture(&mut app, &mut state, (0., -37.), (0., -37.));
        let marker = |app: &App| probes::markers(app.sheet()).next().unwrap();
        assert_eq!(marker(&app).target.point(app.sheet()), Some((0., -40.)));
        gesture(&mut app, &mut state, (62., -82.), (102., -92.));
        assert_eq!(marker(&app).offset, (102., -52.));
        gesture(&mut app, &mut state, (0., -40.), (40., 50.));
        assert_eq!(marker(&app).target.owner, Selection::Wire(1));
        gesture(&mut app, &mut state, (40., 50.), (-40., -40.));
        assert_eq!(marker(&app).target.owner, Selection::Part(0));
        let p = point(&app, (62., -92.));
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonPressed(Right)),
            p,
        );
        assert_eq!(probes::markers(app.sheet()).count(), 0);
        let _ = app.update(Msg::Undo);
        assert_eq!(marker(&app).target.owner, Selection::Part(0));
    }

    #[test]
    fn primary_drag_selects_parts_and_crossing_wires_without_moving_the_view() {
        let mut app = fixture();
        let mut state = Interaction::default();
        let original = app.doc.clone();
        let before = app.viewport;
        let (a, b) = (point(&app, (140., 80.)), point(&app, (-140., -80.)));
        assert!(matches!(
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(ButtonPressed(Left)),
                a
            ),
            Some(Msg::Select(None))
        ));
        assert!(state.pan.is_none());
        assert!(state.marquee.unwrap().rect().is_none());
        assert!(matches!(
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(CursorMoved { position: b }),
                b
            ),
            Some(Msg::Refresh)
        ));
        assert_eq!(
            state.marquee.unwrap().rect().unwrap().size(),
            Size::new(280., 160.)
        );
        assert!(matches!(
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(ButtonReleased(Left)),
                b
            ),
            Some(Msg::Group(_))
        ));
        assert_eq!(
            app.selections(),
            vec![
                Selection::Wire(0),
                Selection::Wire(1),
                Selection::Part(0),
                Selection::Part(1)
            ]
        );
        let copy = app.copied_items().unwrap();
        assert_eq!((parts(&copy).len(), wires(&copy).len()), (2, 2));
        assert_eq!(
            (app.viewport.center, app.viewport.zoom),
            (before.center, before.zoom)
        );
        assert_eq!(app.doc, original);
        assert!(state.marquee.is_none());

        gesture(&mut app, &mut state, (-270., -120.), (275., 210.));
        assert_eq!(app.selections().len(), 6);
        gesture(&mut app, &mut state, (-250., -150.), (-251., -151.));
        assert!(app.selections().is_empty());
        let menu = app
            .menu_items("edit")
            .into_iter()
            .map(|(_, msg)| msg)
            .find(|msg| matches!(msg, Msg::SelectAll))
            .unwrap();
        let _ = app.update(menu);
        assert_eq!(app.selections().len(), 6);
    }

    #[test]
    fn marquee_adds_instead_of_toggling_and_clips_to_the_canvas() {
        for modifiers in [keyboard::Modifiers::SHIFT, keyboard::Modifiers::COMMAND] {
            let mut app = fixture();
            app.edit()["components"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name":"off-canvas","type":"R","x":440,"y":120}));
            let mut state = Interaction::default();
            app.mark(vec![Selection::Part(0), Selection::Wire(2)]);
            send(
                &mut app,
                &mut state,
                canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
                Point::ORIGIN,
            );
            let (a, b) = (point(&app, (150., -120.)), point(&app, (630., 500.)));
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(ButtonPressed(Left)),
                a,
            );
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(CursorMoved { position: b }),
                b,
            );
            let outline = state.marquee.unwrap().rect().unwrap();
            assert_eq!(outline.x + outline.width, BOUNDS.width);
            assert_eq!(outline.y + outline.height, BOUNDS.height);
            send(
                &mut app,
                &mut state,
                canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(
                    keyboard::Modifiers::empty(),
                )),
                b,
            );
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(ButtonReleased(Left)),
                b,
            );
            // The old part and wire survive even after releasing the modifier.
            // The enclosed resistor and crossing wire are added; nothing twice.
            assert_eq!(
                app.selections(),
                vec![
                    Selection::Part(0),
                    Selection::Wire(2),
                    Selection::Wire(1),
                    Selection::Part(2)
                ]
            );
            assert!(state.marquee.is_none());
        }
    }

    #[test]
    fn marquee_uses_symbol_and_segment_intersection_not_centers_or_diagonal_bounds() {
        let mut app = fixture();
        let mut state = Interaction::default();
        gesture(&mut app, &mut state, (-121., -80.), (-117., -4.));
        assert_eq!(app.selections(), vec![Selection::Part(0)]);
        gesture(&mut app, &mut state, (102., 94.), (109., 105.));
        assert!(app.selections().is_empty());
        let rotated = json!({"type":"R","x":0,"y":0,"angle":90});
        assert!(
            SelectionArea {
                low: (-2., 39.),
                high: (2., 42.)
            }
            .part(&rotated)
        );
        assert!(
            !SelectionArea {
                low: (39., -2.),
                high: (42., 2.)
            }
            .part(&rotated)
        );
    }

    #[test]
    fn qt_default_pick_bounds_match_for_every_reference_symbol() {
        // Bounds recorded from the local Qt reference:
        // ComponentItem(kind, kind + "1").boundingRect().getRect().
        // These fixtures are test-only; Qt is not needed by the Rust app.
        let rows: Vec<Value> =
            serde_json::from_str(include_str!("board/qt-pick-bounds.json")).unwrap();
        for row in rows {
            for k in row["types"].as_array().unwrap() {
                let c = json!({"type":k});
                let ((cx, cy), (w, h)) = part_hit_bounds(&c);
                let actual = json!([cx - w, cy - h, 2. * w, 2. * h]);
                assert_eq!(actual, row["qt_rect"], "Qt bounds for {k}");
            }
        }
    }

    #[test]
    fn qt_board_header_and_dynamic_gate_can_be_picked_and_marqueed() {
        // From QGraphicsScene::items at these points/rectangles on the same
        // items: Pico bounds (-144,-242,288,464); 8-input AND (-60,-110,120,220).
        let cases = [
            (
                boards::make(&Value::Null, "RP2040", (0., 0.)),
                (-120., -200.),
                (-160., -226.),
                (-139., -215.),
                (145., 0.),
            ),
            (
                json!({"type":"AND", "name":"U1", "x":0, "y":0, "dig_inputs":8}),
                (0., 75.),
                (72., 118.),
                (52., 91.),
                (0., 112.),
            ),
        ];
        for (c, pin, from, to, miss) in cases {
            for (angle, flip_y) in [(0, false), (90, true), (180, true), (270, false)] {
                let mut app = fixture();
                let mut c = c.clone();
                c["angle"] = angle.into();
                c["flip_y"] = flip_y.into();
                *app.edit() = json!({"components":[&c], "wires":[]});
                let mut state = Interaction::default();
                let press = |app: &mut App, state: &mut Interaction, q: Pt| {
                    let p = point(app, transform(&c, q));
                    send(app, state, canvas::Event::Mouse(ButtonPressed(Left)), p);
                    send(app, state, canvas::Event::Mouse(ButtonReleased(Left)), p);
                };
                press(&mut app, &mut state, pin);
                assert_eq!(
                    app.selections(),
                    vec![Selection::Part(0)],
                    "{} click",
                    kind(&c)
                );
                press(&mut app, &mut state, miss);
                assert!(app.selections().is_empty(), "{} outside", kind(&c));
                gesture(&mut app, &mut state, transform(&c, from), transform(&c, to));
                assert_eq!(
                    app.selections(),
                    vec![Selection::Part(0)],
                    "{} marquee",
                    kind(&c)
                );
            }
        }
    }

    #[test]
    fn button_pan_preserves_selection_and_wire_and_place_tools_dont_start_marquees() {
        let mut app = fixture();
        let mut state = Interaction::default();
        app.mark(vec![Selection::Part(0)]);
        let (a, b) = (point(&app, (0., -120.)), point(&app, (55., -90.)));
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonPressed(Middle)),
            a,
        );
        assert!(matches!(
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(CursorMoved { position: b }),
                b
            ),
            Some(Msg::Pan(_))
        ));
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonReleased(Middle)),
            b,
        );
        assert_eq!(app.viewport.center, (-55., -30.));
        assert_eq!(app.selections(), vec![Selection::Part(0)]);
        assert!(state.pan.is_none() && state.marquee.is_none());

        let _ = app.update(Msg::Tool(Tool::Place("R")));
        gesture(&mut app, &mut state, (-240., -140.), (-160., -130.));
        assert_eq!(parts(app.sheet()).len(), 4);
        assert_eq!(pos(&parts(app.sheet())[3]), (-240., -140.));
        assert!(state.marquee.is_none());

        let _ = app.update(Msg::Tool(Tool::Wire));
        gesture(&mut app, &mut state, (-120., -140.), (-80., -120.));
        assert_eq!(app.anchor, Some((-120., -140.)));
        assert_eq!(wires(app.sheet()).len(), 3);
        gesture(&mut app, &mut state, (-60., -140.), (-40., -100.));
        assert_eq!(app.anchor, None);
        assert_eq!(
            wire(&wires(app.sheet())[3]),
            [(-120., -140.), (-60., -140.)]
        );
        assert!(state.marquee.is_none());
    }

    #[test]
    fn two_point_wire_matches_qt_and_shift_keeps_orthogonal_routing() {
        let start = (-120., -100.);
        let end = (100., 80.);
        let corner = (100., -100.);
        for orthogonal in [false, true] {
            let mut app = fixture();
            let mut state = Interaction::default();
            *app.edit() = json!({"components": [], "wires": []});
            let original = app.doc.clone();
            let _ = app.update(Msg::Tool(Tool::Wire));
            gesture(&mut app, &mut state, start, start);
            assert_eq!(app.anchor, Some(start));
            if orthogonal {
                let p = point(&app, end);
                send(
                    &mut app,
                    &mut state,
                    canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(
                        keyboard::Modifiers::SHIFT,
                    )),
                    p,
                );
            }
            gesture(&mut app, &mut state, end, end);
            let segments: Vec<_> = wires(app.sheet()).iter().map(wire).collect();
            if orthogonal {
                assert_eq!(segments, [[start, corner], [corner, end]]);
            } else {
                assert_eq!(segments, [[start, end]]);
            }
            assert_eq!(app.anchor, None);
            assert_eq!(app.tool, Tool::Wire);
            let _ = app.update(Msg::Undo);
            assert_eq!(app.doc, original);
        }
    }

    #[test]
    fn right_click_preserves_group_geometry_and_routes_net_rename() {
        let mut app = fixture();
        app.english = true;
        let mut state = Interaction::default();
        let items = vec![Selection::Part(0), Selection::Part(1), Selection::Wire(0)];
        app.mark(items.clone());
        let mut menu = |app: &mut App, at: Pt, action: &str| {
            let p = point(app, at);
            let _ = send(
                app,
                &mut state,
                canvas::Event::Mouse(ButtonPressed(Right)),
                p,
            );
            let actions = app.menu_items("context");
            let (i, (_, msg)) = actions
                .iter()
                .enumerate()
                .find(|(_, (label, _))| label == action)
                .expect("action in context menu");
            #[cfg(target_os = "macos")]
            let event = {
                let _ = msg;
                Msg::Command("context", i)
            };
            #[cfg(not(target_os = "macos"))]
            let event = {
                let _ = i;
                msg.clone()
            };
            let _ = app.update(event);
        };
        let original = app.doc.clone();
        menu(&mut app, (-80., -40.), "Rotate 90° Right");
        assert_eq!(
            app.selected(),
            Some(0),
            "context targets the clicked component"
        );
        assert_eq!(app.selections(), items);
        assert_eq!(num(&parts(app.sheet())[0], "angle", 0.), 90.);
        assert_eq!(num(&parts(app.sheet())[1], "angle", 0.), 90.);
        assert_eq!(num(&parts(app.sheet())[2], "angle", 0.), 0.);
        let test_wire = |app: &App, ps: [Pt; 2]| {
            let [a, b] = wire(&wires(app.sheet())[0]);
            assert!(distance(a, ps[0]) < 1e-8 && distance(b, ps[1]) < 1e-8);
        };
        test_wire(&app, [(-80., 0.), (80., -80.)]);
        menu(&mut app, (-80., -40.), "Flip on X Axis");
        for i in 0..2 {
            assert_eq!(parts(app.sheet())[i]["flip_x"], true);
        }
        test_wire(&app, [(-80., -80.), (80., 0.)]);
        menu(&mut app, (-80., -40.), "Flip on Y Axis");
        for i in 0..2 {
            assert_eq!(parts(app.sheet())[i]["flip_y"], true);
        }
        test_wire(&app, [(-80., -80.), (80., 0.)]);
        for _ in 0..3 {
            let _ = app.update(Msg::Undo);
        }
        assert_eq!(app.doc, original);

        let label = catalog::create(app.sheet(), "NET_LABEL_IN", (-240., 0.));
        app.edit()["components"].as_array_mut().unwrap().push(label);
        menu(&mut app, (-240., 0.), "Rename Net Label…");
        let _ = app.update(Msg::Dialog(dialogs::Event::Edit(
            "sheet_label",
            " SIGNAL ".into(),
        )));
        let _ = app.update(Msg::Dialog(dialogs::Event::Accept));
        assert_eq!(parts(app.sheet())[3]["sheet_label"], "SIGNAL");
        let _ = app.update(Msg::Undo);
        assert_eq!(parts(app.sheet())[3]["sheet_label"], "NET");
    }

    #[cfg(target_os = "macos")]
    fn paint(app: &App, state: &Interaction, cursor: Point, name: &str) -> Vec<u8> {
        use iced_tiny_skia::graphics::{Viewport as RenderViewport, geometry::Renderer as _};
        use image::ImageEncoder;
        let [w, h] = [BOUNDS.width as u32, BOUNDS.height as u32];
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            iced_core::Font::default(),
            iced_core::Pixels(14.),
        ));
        let scheme = app.appearance.scheme();
        let theme = scheme.theme(true);
        let canvas = Board(app);
        for layer in canvas.draw(state, &r, &theme, BOUNDS, mouse::Cursor::Available(cursor)) {
            r.draw_geometry(layer);
        }
        let Renderer::Secondary(r) = &mut r else {
            unreachable!()
        };
        let mut pixels = tiny_skia::Pixmap::new(w, h).unwrap();
        r.draw::<&str>(
            &mut pixels.as_mut(),
            &mut tiny_skia::Mask::new(w, h).unwrap(),
            &RenderViewport::with_physical_size(Size::new(w, h), 1.),
            &[Rectangle::with_size(BOUNDS.size())],
            scheme.color("bg"),
            &[],
        );
        let mut rgba = pixels.data().to_vec();
        for p in rgba.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        let mut png = vec![];
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, w, h, image::ColorType::Rgba8)
            .unwrap();
        crate::tests::fixture(name, &png);
        rgba
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn probes_render_live_samples() {
        let mut app = fixture();
        app.load(
            parse(include_bytes!("../../examples/light-divider.csin")).unwrap(),
            "divider".into(),
        );
        for c in app.edit()["components"].as_array_mut().unwrap() {
            c["probes"] = json!([]);
        }
        app.viewport = Viewport {
            center: (90., 0.),
            span: (0., 0.),
            zoom: 1.,
        };
        let state = Interaction::default();
        let cursor = Point::ORIGIN;
        for (p, q) in [
            ((-100., -120.), probes::Quantity::Current),
            ((100., -120.), probes::Quantity::Voltage),
        ] {
            app.edit_probe(probes::Edit::Add(
                probes::snap(app.sheet(), p, 1.).unwrap(),
                q,
                test_points::placement(
                    &app.viewport.map(BOUNDS),
                    app.viewport.map(BOUNDS).pt(p),
                    q,
                ),
            ));
        }
        let idle = paint(&app, &state, cursor, "probes-idle.png");
        app.accept(Ok(Arc::new(sim::run(app.sheet(), Analysis::Dc).unwrap())));
        let live = paint(&app, &state, cursor, "probes-live.png");
        assert!(idle != live);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn offscreen_drag_keeps_wires_attached_before_release_like_qt() {
        let mut app = fixture();
        let mut state = Interaction::default();
        let a = point(&app, (-80., -40.));
        let b = point(&app, (-80., 40.));
        // The old CPU path also dropped purely vertical wires.
        app.edit()["wires"]
            .as_array_mut()
            .unwrap()
            .push(line((190., -60.), (190., 60.)));
        let original = app.doc.clone();
        let history = app.undo.len();
        let expected_color = app.appearance.scheme().color("wire").into_rgba8();
        let wire_visible = |rgba: &[u8], x: usize, y: usize| {
            (y - 1..=y + 1).any(|i| {
                (x - 1..=x + 1).any(|j| {
                    let index = 4 * (i * BOUNDS.width as usize + j);
                    rgba[index..index + 3]
                        .iter()
                        .zip(expected_color)
                        .all(|(a, b)| a.abs_diff(b) <= 10)
                })
            })
        };
        let before = paint(&app, &state, a, "canvas-drag-before.png");
        assert!(wire_visible(&before, 350, 200));
        assert!(!wire_visible(&before, 350, 240));
        assert!(wire_visible(&before, 540, 240));
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonPressed(Left)),
            a,
        );
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(CursorMoved { position: b }),
            b,
        );
        let during = paint(&app, &state, b, "canvas-drag-during.png");
        assert!(
            !wire_visible(&during, 350, 200),
            "old cable moved with the pin"
        );
        assert!(
            wire_visible(&during, 350, 240),
            "diagonal cable drawn before release"
        );
        assert_eq!(app.doc, original);
        assert_eq!(app.undo.len(), history);
        let shape = state.drag_preview.borrow().as_ref().unwrap().sheet.clone();
        let _ = send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonReleased(Left)),
            b,
        );
        let after = paint(&app, &state, b, "canvas-drag-after.png");
        assert!(wire_visible(&after, 350, 240));
        assert_eq!(parts(app.sheet()), parts(&shape));
        assert_eq!(wires(app.sheet()), wires(&shape));
        assert_eq!(wire(&wires(app.sheet())[0]), [(-40., 40.), (40., -40.)]);
        assert_eq!(app.undo.len(), history + 1);
        let _ = app.update(Msg::Undo);
        assert_eq!(app.doc, original);
    }

    #[test]
    fn hand_tool_pans_with_click_drag_without_editing_or_deselecting() {
        let mut app = fixture();
        let mut state = Interaction::default();
        let start = (-80., -40.);
        let a = point(&app, start);
        let b = point(&app, (-32., 0.));
        app.mark(vec![Selection::Part(0), Selection::Wire(0)]);
        let _ = app.update(Msg::Tool(Tool::Pan));
        let doc = app.doc.clone();
        assert_eq!(
            Board(&app).mouse_interaction(&state, BOUNDS, mouse::Cursor::Available(a)),
            mouse::Interaction::Grab
        );
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonPressed(Left)),
            a,
        );
        assert_eq!(
            Board(&app).mouse_interaction(&state, BOUNDS, mouse::Cursor::Available(a)),
            mouse::Interaction::Grabbing
        );
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(CursorMoved { position: b }),
            b,
        );
        assert_eq!(app.viewport.center, (-48., -40.));
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(ButtonReleased(Left)),
            b,
        );
        assert!(state.pan.is_none() && state.drag.is_none() && state.marquee.is_none());
        send(
            &mut app,
            &mut state,
            canvas::Event::Mouse(CursorMoved { position: a }),
            a,
        );
        assert_eq!(app.viewport.center, (-48., -40.));
        assert_eq!(app.viewport.zoom, 1.);
        assert_eq!(
            app.selections(),
            vec![Selection::Part(0), Selection::Wire(0)]
        );
        assert_eq!(app.doc, doc);
    }

    #[test]
    fn hand_tool_tracks_one_finger_and_releases_after_cancel() {
        use iced::touch::{Event::*, Finger};
        let mut app = fixture();
        let mut state = Interaction::default();
        app.tool = Tool::Pan;
        let doc = app.doc.clone();
        let a = point(&app, (-80., -40.));
        let b = point(&app, (-32., 0.));
        let id = Finger(9);
        for event in [
            FingerPressed { id, position: a },
            FingerMoved {
                id: Finger(10),
                position: b,
            },
            FingerMoved { id, position: b },
            FingerLost { id, position: b },
            FingerMoved { id, position: a },
        ] {
            send(&mut app, &mut state, canvas::Event::Touch(event), a);
        }
        assert_eq!(app.viewport.center, (-48., -40.));
        assert_eq!(app.viewport.zoom, 1.);
        assert!(state.touch_pan.is_none());
        assert_eq!(app.doc, doc);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_pixel_scroll_fallback_pans_each_axis_without_change_to_zoom_or_selection() {
        let mut app = fixture();
        let mut state = Interaction::default();
        app.mark(vec![Selection::Part(0)]);
        let p = point(&app, (0., 0.));
        for (x, y, expected) in [(20., 0., (-20., 0.)), (0., -15., (-20., 15.))] {
            assert!(matches!(
                send(
                    &mut app,
                    &mut state,
                    canvas::Event::Mouse(WheelScrolled {
                        delta: mouse::ScrollDelta::Pixels { x, y }
                    }),
                    p
                ),
                Some(Msg::Pan(_))
            ));
            assert_eq!(app.viewport.center, expected);
            assert_eq!(app.viewport.zoom, 1.);
            assert_eq!(app.selections(), vec![Selection::Part(0)]);
        }
        send(
            &mut app,
            &mut state,
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(
                keyboard::Modifiers::COMMAND,
            )),
            p,
        );
        assert!(matches!(
            send(
                &mut app,
                &mut state,
                canvas::Event::Mouse(WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0., y: 50. }
                }),
                p
            ),
            Some(Msg::Zoom(_, Some(_)))
        ));
        assert!((app.viewport.zoom - 1.15).abs() < 1e-10);
    }
}

#[cfg(test)]
mod symbol_tests {
    use super::*;

    #[test]
    fn transformer_symbol_matches_qt_windings_terminals_and_labels() {
        let ordinary = catalog::create(&json!({}), "XFMR", (0., 0.));
        let tap = catalog::create(&json!({}), "XFMR_CT", (0., 0.));
        let ordinary_pins = [(-60., -20.), (-60., 20.), (60., -20.), (60., 20.)];
        assert_eq!(pins(&ordinary), ordinary_pins);
        let mut tapped_pins = ordinary_pins.to_vec();
        tapped_pins.push((60., 0.));
        assert_eq!(pins(&tap), tapped_pins);
        assert_eq!(TRANSFORMER_WIRE_ROOTS[4], (40., 0.));
        for (x, middle) in [(-40., -35.), (40., 35.)] {
            let curves = winding_curves(x);
            for turn in 0..4 {
                let top = -20. + turn as f64 * 10.;
                let q = turn * 2;
                assert_eq!(curves[q][2], (middle, top + 5.));
                assert_eq!(curves[q + 1][2], (x, top + 10.));
                assert!((curves[q][0].0.abs() - 37.238576251).abs() < 1e-8);
            }
        }
        assert_eq!(transformer_ratio_label(&ordinary), "120 → 12 V");
        assert_eq!(transformer_ratio_label(&tap), "120 → 12–0–12 V");
        let rotated = json!({
            "type":"XFMR_CT","name":"TX","x":50,"y":40,"angle":90,"flip_x":true,
            "value":115,"xfmr_ratio":7
        });
        assert_eq!(
            transformer_ratio_label(&rotated),
            "115 → 8.21429–0–8.21429 V"
        );
        assert!(distance(pins(&rotated)[4], (50., -20.)) < 1e-9);
        assert!(distance(part_hit_bounds(&rotated).0, (45., 40.)) < 1e-9);
        assert_eq!(transformer_voltage(0.000012345678), "1.23457e-05");
        assert_eq!(transformer_voltage(16_000_000.), "1.6e+07");
        assert_eq!(
            transformer_ratio_label(&json!({"type":"XFMR"})),
            "120 → 60 V"
        );
        assert_eq!(
            transformer_ratio_label(&json!({"type":"XFMR","xfmr_ratio":0})),
            "120 → 0 V"
        );
    }

    #[test]
    fn capacitor_draw_variants_preserve_pins_serialization_and_ac_model() {
        for (k, nominal) in [("C_ELECTROLYTIC", 2200e-6), ("C_CERAMIC", 100e-9)] {
            let mut cap = catalog::create(&json!({}), k, (180., 0.));
            cap["node1"] = json!("VOUT");
            cap["node2"] = json!("0");
            let sheet = json!({"components":[
                {"name":"V1","type":"VAC","value":1.,"x":-180,"y":0,"node1":"0","node2":"VIN"},
                {"name":"R1","type":"R","value":1000.,"x":0,"y":0,"node1":"VIN","node2":"VOUT"},
                cap],"wires":[]});
            let saved = serde_json::to_vec(&sheet).unwrap();
            let restored = parse(&saved).unwrap();
            assert_eq!(restored, sheet);
            let cap = &parts(&restored)[2];
            assert_eq!((kind(cap), value(cap)), (k, nominal));
            assert_eq!(pins(cap), [(140., 0.), (220., 0.)]);
            let mut generic = restored.clone();
            generic["components"][2]["type"] = json!("C");
            assert_eq!(
                extract(&restored, true).unwrap(),
                extract(&generic, true).unwrap()
            );
            let ac = |sheet: &Value| {
                sim::run(sheet, Analysis::Ac(50.)).unwrap().rows[0][2]
                    .channel(false)
                    .unwrap()
            };
            let (v, phase) = ac(&restored);
            assert!(v > 0. && phase.is_some_and(f64::is_finite));
            assert_eq!((v, phase), ac(&generic));
        }
    }

    #[test]
    fn led_palette_and_illumination_are_independent_and_rays_stay_separate() {
        let styles = ["red", "green", "blue", "yellow", "white", "orange"].map(led_palette);
        for (i, &(off, on)) in styles.iter().enumerate() {
            assert_ne!(off, on);
            assert!(styles[..i].iter().all(|&(other, _)| off != other));
            assert_eq!(off.a, 1.);
            assert_eq!(on.a, 1.);
        }
        assert!(styles[1].0.g > styles[1].0.r && styles[1].0.g > styles[1].0.b);
        assert!(styles[2].0.b > styles[2].0.r && styles[2].0.b > styles[2].0.g);
        assert_eq!(styles[4].1, Color::WHITE);
        assert!(styles[4].0.r > 0.75 && styles[4].0.g > 0.75 && styles[4].0.b > 0.75);
        assert_eq!(led_power(0., false), None);
        assert_eq!(led_power(-1., false), None);
        assert_eq!(led_power(0., true), Some(1.));
        assert_eq!(led_power(0.01, false), Some(1.));
        assert!(led_power(0.001, false).unwrap() < 1.);
        for (start, tip) in LED_RAYS {
            assert_eq!((tip.0 - start.0, tip.1 - start.1), (10., -10.));
        }
        assert_eq!(LED_RAYS[1].1.0 - LED_RAYS[0].1.0, 10.);
    }

    #[test]
    fn led_and_diode_use_the_original_compact_body_without_moving_pins() {
        assert_eq!(DIODE_TRIANGLE, [(-14., -15.), (-14., 15.), (14., 0.)]);
        for id in ["LED", "D", "1N4148", "1N4733A", "BAT54", "SS14"] {
            let part = catalog::create(&json!({}), id, (0., 0.));
            assert_eq!(kind(&part), id);
            assert_eq!(pins(&part), [(-40., 0.), (40., 0.)]);
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn print_sheet(
    frame: &mut crate::print_doc::PdfFrame,
    sheet: &Value,
    english: bool,
    origin: Point,
) {
    let mut f = Ink::Print(frame);
    let map = Map {
        center: (0., 0.),
        origin,
        scale: 1.,
    };
    let scheme = preferences::Scheme::printing();
    let cache = logo::Cache::default();
    paint_paper(&mut f, &map, sheet, &cache, &scheme, english, true);
    for wire in wires(sheet) {
        let [a, b] = document::wire(wire);
        stroke(&mut f, map.pt(a), map.pt(b), Color::BLACK, 2.);
    }
    for component in parts(sheet) {
        paint_part(&mut f, &map, component, false, None, Some(&scheme));
    }
    test_points::print(&mut f, &scheme, &map, sheet);
}
