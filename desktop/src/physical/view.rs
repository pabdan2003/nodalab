use super::Event as E;
use super::*;
use crate::number_input::{Step, input as number_input};
use crate::ui::{
    action, check_style, choice, field_style, heading, selector, theme_surface, themed_control,
};
use iced::{
    Alignment::Center,
    Font, Point, Rectangle, Renderer, alignment, mouse,
    widget::{
        Column, Row, button,
        canvas::{self, Frame, Path, Stroke},
        column, container, horizontal_space, pick_list, row, scrollable, text, text_input,
    },
};

struct Drawing<'a>(&'a Workspace, CanvasInk);

#[derive(Clone, Copy, PartialEq)]
pub(super) struct CanvasInk {
    bg: Color,
    grid: Color,
    accent: Color,
    label_bg: Color,
    label_text: Color,
}
impl CanvasInk {
    fn new(mask: bool, scheme: Option<&crate::preferences::Scheme>) -> Self {
        scheme.map_or(
            Self {
                bg: INK,
                grid: if mask { EDGE } else { rgb(0x292929) },
                accent: if mask { WHITE } else { BLUE },
                label_bg: INK,
                label_text: WHITE,
            },
            |s| Self {
                bg: s.color("bg"),
                grid: s.color("grid_line"),
                accent: s.color("comp_sel"),
                label_bg: if mask { s.color("panel") } else { INK },
                label_text: if mask { s.color("text") } else { WHITE },
            },
        )
    }
}

/// Iced's Tiny-Skia clipping uses the centerline bounds, losing a perfectly
/// horizontal/vertical stroke when one bound has zero length. Fill the exact
/// same-width capsule for those straight copper tracks instead.
fn copper_capsule(a: Point, b: Point, width: f32) -> Path {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy);
    if length == 0. {
        return Path::circle(a, width / 2.);
    }
    let r = width / 2.;
    let t = r * 0.552_284_8;
    let (ux, uy) = (dx / length, dy / length);
    let p = |x: f32, y: f32| Point::new(a.x + ux * x - uy * y, a.y + uy * x + ux * y);
    // Four accurately rounded quarter curves, all in one fill so a dimmed
    // trace does not get opaque at the cap/body joins through double blending.
    Path::new(|path| {
        path.move_to(p(0., r));
        path.line_to(p(length, r));
        path.bezier_curve_to(p(length + t, r), p(length + r, t), p(length + r, 0.));
        path.bezier_curve_to(p(length + r, -t), p(length + t, -r), p(length, -r));
        path.line_to(p(0., -r));
        path.bezier_curve_to(p(-t, -r), p(-r, -t), p(-r, 0.));
        path.bezier_curve_to(p(-r, t), p(-t, r), p(0., r));
        path.close();
    })
}

fn exposed_color<'a>(
    w: &Workspace,
    bits: u8,
    colors: &'a BTreeMap<&str, Color>,
) -> Option<&'a Color> {
    let front = ["F.Cu", "B.Cu"];
    let preferred = usize::from(w.pcb_mask_layer() == "B.Mask");
    [preferred, 1 - preferred].into_iter().find_map(|i| {
        let name = front[i];
        (bits & (1 << i) != 0 && !w.hidden.contains(name))
            .then(|| colors.get(name))
            .flatten()
    })
}

/// Dark drill holes keep a white identifier. For an exposed surface pad
/// choose light/dark annotation by its rendered background's luminance.
fn pad_number_color(copper: Color) -> Color {
    let linear = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luma = 0.2126 * linear(copper.r) + 0.7152 * linear(copper.g) + 0.0722 * linear(copper.b);
    if luma > 0.18 { Color::BLACK } else { WHITE }
}

const DRAG_THRESHOLD: f32 = 3.;

#[derive(Default)]
struct State {
    additive: bool,
    gesture: Gesture,
}

#[derive(Default)]
enum Gesture {
    #[default]
    Idle,
    Pan(mouse::Button, Point),
    Mask(Pt, Point, Mode),
    PendingContext {
        index: usize,
        screen: Point,
    },
    Item(Drag),
    Marquee {
        origin: Pt,
        screen: Point,
    },
}

struct Drag {
    target: placement::Pick,
    pointer_from: Pt,
    screen_from: Point,
    item_from: Pt,
}
impl Drag {
    fn delta(&self, p: Pt) -> Pt {
        (p.0 - self.pointer_from.0, p.1 - self.pointer_from.1)
    }
    fn dest(&self, p: Pt) -> Pt {
        let (x, y) = self.delta(p);
        (x + self.item_from.0, y + self.item_from.1)
    }
}
impl canvas::Program<Msg> for Drawing<'_> {
    type State = State;
    fn update(
        &self,
        state: &mut State,
        event: canvas::Event,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::{Button::*, Event::*};
        let idle = (Ignored, None);
        let consumed = (Captured, None);
        let w = self.0;
        let pcb_pick = !w.mask && w.mode == Mode::Inspect;
        if (!pcb_pick
            && !(w.mask
                && w.mode == Mode::Inspect
                && matches!(state.gesture, Gesture::Marquee { .. })))
            && matches!(
                state.gesture,
                Gesture::Marquee { .. } | Gesture::Item(_) | Gesture::PendingContext { .. }
            )
        {
            state.gesture = Gesture::Idle;
        }
        if let canvas::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) = &event {
            state.additive = mods.shift() || mods.command() || mods.control();
        }
        let canvas::Event::Mouse(ev) = event else {
            if matches!(
                event,
                canvas::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                })
            ) {
                state.gesture = Gesture::Idle;
            }
            return idle;
        };

        // A marquee that began on the canvas may end just outside it. Clip
        // its endpoint to the frame; never retain a drag with a lost release.
        let q = cursor.position_in(b).or_else(|| {
            matches!(state.gesture, Gesture::Marquee { .. })
                .then(|| {
                    cursor.position().map(|p| {
                        Point::new(
                            (p.x - b.x).clamp(0., b.width),
                            (p.y - b.y).clamp(0., b.height),
                        )
                    })
                })
                .flatten()
        });
        let Some(q) = q else {
            state.gesture = Gesture::Idle;
            return idle;
        };
        let m = w.viewport.map(b);
        let p = m.world(q);
        let event = match ev {
            WheelScrolled { delta } if cursor.is_over(b) => {
                let dy = match delta {
                    mouse::ScrollDelta::Pixels { x, y } if cfg!(target_os = "macos") => {
                        return (
                            Captured,
                            Some(Msg::Physical(E::Pan((
                                -(x as f64) / m.scale,
                                -(y as f64) / m.scale,
                            )))),
                        );
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => y / 50.,
                    mouse::ScrollDelta::Lines { y, .. } => y,
                };
                E::Zoom((dy as f64 * 0.13).exp(), p)
            }
            ButtonPressed(Right) if w.mask && matches!(w.mode, Mode::Polygon | Mode::Path) => {
                E::MaskEdit(MaskAction::Finish)
            }
            ButtonPressed(Right)
                if pcb_pick
                    && cursor.is_over(b)
                    && let Some(index) = w.hit_footprint(p) =>
            {
                state.gesture = Gesture::PendingContext { index, screen: q };
                return consumed;
            }
            ButtonPressed(button @ (Middle | Right)) if cursor.is_over(b) => {
                state.gesture = Gesture::Pan(button, q);
                return consumed;
            }
            ButtonPressed(Left) if cursor.is_over(b) => {
                if !matches!(state.gesture, Gesture::Idle) {
                    return consumed;
                }
                if pcb_pick {
                    let target = w
                        .hit_outline_handle(p, 6.5 / m.scale)
                        .map(placement::Pick::ResizeOutline)
                        .or_else(|| w.pcb_pick(p));
                    if let Some(d) = target.and_then(|target| {
                        let item_from = match target {
                            placement::Pick::Silk(_) => p,
                            placement::Pick::Via(i) => w.through_via_center(i)?,
                            placement::Pick::Track(_) => p,
                            placement::Pick::Footprint(i) => w.footprint_center(i)?,
                            placement::Pick::Outline | placement::Pick::WholeBoard => {
                                let [x, y, _, _] = w.board_outline().ok()?;
                                (x, y)
                            }
                            placement::Pick::ResizeOutline(h) => w.outline_anchor(h)?,
                        };
                        Some(Drag {
                            target,
                            pointer_from: p,
                            screen_from: q,
                            item_from,
                        })
                    }) {
                        let resize = matches!(d.target, placement::Pick::ResizeOutline(_));
                        state.gesture = Gesture::Item(d);
                        if resize {
                            return consumed;
                        }
                    } else {
                        state.gesture = Gesture::Marquee {
                            origin: p,
                            screen: q,
                        };
                        return consumed;
                    }
                } else if w.mask && matches!(w.mode, Mode::Inspect | Mode::Mask) {
                    if w.mode == Mode::Inspect {
                        let hit = w.hit_mask(p);
                        if hit.is_none() || state.additive {
                            state.gesture = Gesture::Marquee {
                                origin: p,
                                screen: q,
                            };
                            return consumed;
                        }
                        state.gesture = Gesture::Mask(w.snap(p), q, w.mode.clone());
                        if w.editor.selected.len() > 1
                            && hit.is_some_and(|i| w.editor.selected.contains(&i))
                        {
                            return consumed;
                        }
                    } else {
                        state.gesture = Gesture::Mask(w.snap(p), q, w.mode.clone());
                    }
                }
                E::Click(p)
            }
            ButtonReleased(button) => match &state.gesture {
                Gesture::PendingContext { index, screen } if button == Right => {
                    let (index, screen) = (*index, *screen);
                    state.gesture = Gesture::Idle;
                    if q.distance(screen) >= DRAG_THRESHOLD {
                        let from = m.world(screen);
                        E::Pan((from.0 - p.0, from.1 - p.1))
                    } else if w.hit_footprint(p) == Some(index) {
                        let x =
                            q.x.clamp(0., (b.width - pcb_properties::CONTEXT_WIDTH).max(0.));
                        let y =
                            q.y.clamp(0., (b.height - pcb_properties::CONTEXT_HEIGHT).max(0.));
                        E::Properties(PropertiesAction::Context(index, [x, y]))
                    } else {
                        return consumed;
                    }
                }
                Gesture::Mask(origin, screen, mode) if button == Left => {
                    let from = *origin;
                    let press = m.world(*screen);
                    let moving = mode == &w.mode && w.mask && q.distance(*screen) >= DRAG_THRESHOLD;
                    state.gesture = Gesture::Idle;
                    let to = w.snap(p);
                    if !moving && w.mask && w.mode == Mode::Inspect && w.editor.selected.len() > 1 {
                        return (Captured, Some(Msg::Physical(E::Click(press))));
                    }
                    if !moving || from == to {
                        return consumed;
                    }
                    if w.mode == Mode::Mask {
                        if w.anchor != Some(from) {
                            return consumed;
                        }
                        E::Click(p)
                    } else {
                        E::MaskEdit(MaskAction::Move((to.0 - from.0, to.1 - from.1)))
                    }
                }
                Gesture::Pan(pressed, _) if *pressed == button => {
                    state.gesture = Gesture::Idle;
                    return consumed;
                }
                Gesture::Item(_) | Gesture::Marquee { .. } if button == Left => {
                    match std::mem::take(&mut state.gesture) {
                        Gesture::Item(d) if q.distance(d.screen_from) >= DRAG_THRESHOLD => {
                            match d.target {
                                placement::Pick::Silk(i) => {
                                    E::Text(pcb_text::Action::Drag(i, d.delta(p)))
                                }
                                placement::Pick::Via(i) => E::MoveThroughVia(i, d.dest(p)),
                                placement::Pick::Track(i) => E::MoveTrack(i, d.delta(p)),
                                placement::Pick::Footprint(i) => E::MoveFootprint(i, d.dest(p)),
                                placement::Pick::Outline => E::MoveBoardOutline(d.dest(p)),
                                placement::Pick::WholeBoard => E::MoveWholeBoard(d.dest(p)),
                                placement::Pick::ResizeOutline(h) => {
                                    E::ResizeBoardOutline(h, d.delta(p))
                                }
                            }
                        }
                        Gesture::Marquee { origin, screen } if w.mask => {
                            if q.distance(screen) >= DRAG_THRESHOLD {
                                E::MaskEdit(MaskAction::BoxSelect(origin, p, state.additive))
                            } else if state.additive {
                                E::MaskEdit(MaskAction::Toggle(origin))
                            } else {
                                E::Click(origin)
                            }
                        }
                        Gesture::Marquee { origin, screen }
                            if q.distance(screen) >= DRAG_THRESHOLD =>
                        {
                            E::MarqueeFootprints(origin, p)
                        }
                        Gesture::Marquee { origin, .. } => E::Click(origin),
                        _ => return consumed,
                    }
                }
                _ => return idle,
            },
            CursorMoved { .. } => match &mut state.gesture {
                Gesture::PendingContext { screen, .. } => {
                    if q.distance(*screen) < DRAG_THRESHOLD {
                        return consumed;
                    }
                    let from = m.world(*screen);
                    state.gesture = Gesture::Pan(Right, q);
                    E::Pan((from.0 - p.0, from.1 - p.1))
                }
                Gesture::Pan(_, previous) => {
                    let from = m.world(std::mem::replace(previous, q));
                    E::Pan((from.0 - p.0, from.1 - p.1))
                }
                Gesture::Mask(..) | Gesture::Marquee { .. } | Gesture::Item(_) => return consumed,
                Gesture::Idle => return idle,
            },
            _ => return idle,
        };
        (Captured, Some(Msg::Physical(event)))
    }
    fn mouse_interaction(
        &self,
        state: &State,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !cursor.is_over(b) {
            return mouse::Interaction::default();
        }
        match state.gesture {
            Gesture::Pan(..) | Gesture::Mask(..) | Gesture::Item(_) => mouse::Interaction::Grabbing,
            Gesture::Marquee { .. } => mouse::Interaction::Crosshair,
            Gesture::Idle | Gesture::PendingContext { .. } => mouse::Interaction::default(),
        }
    }
    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let w = self.0;
        let ink = self.1;
        // Iced's geometry cache is size-keyed, not theme-keyed. A palette
        // change can redraw without a physical document event.
        if w.cache_canvas_ink.replace(Some(ink)) != Some(ink) {
            w.cache.clear();
        }
        #[cfg(target_os = "macos")]
        crate::mac::canvas(Some(b));
        let m = w.viewport.map(b);
        let main = w.cache.draw(renderer, b.size(), |f| {
            f.fill_rectangle(Point::ORIGIN, b.size(), ink.bg);
            let low = m.world(Point::ORIGIN);
            let high = m.world(Point::new(b.width, b.height));
            let mut grid = w.step();
            while grid * m.scale < 16. {
                grid *= if w.mask { 2. } else { 5. };
            }
            let mut x = (low.0 / grid).ceil() * grid;
            while x <= high.0 {
                let mut y = (low.1 / grid).ceil() * grid;
                while y <= high.1 {
                    f.fill_rectangle(m.pt((x, y)), iced::Size::new(1.3, 1.3), ink.grid);
                    y += grid;
                }
                x += grid;
            }
            if !w.mask
                && w.show_board
                && let Ok([x, y, u, v]) = w.board_outline()
            {
                let a = m.pt((x, y));
                let b = m.pt((u, v));
                f.fill_rectangle(a, iced::Size::new(b.x - a.x, b.y - a.y), w.pcb_mask_color());
            }
            let layer_colors = (!w.mask).then(|| w.pcb_palette());
            let selected_trace = (w.mode == Mode::Inspect)
                .then(|| w.selected_track_shape())
                .flatten();
            let mut mechanical = vec![];
            if !w.mask
                && let Ok(bounds) = w.board_outline()
            {
                let _ = flex::render(w.board(), bounds, &mut mechanical);
            }
            for s in w
                .pours
                .iter()
                .flatten()
                .chain(w.shapes())
                .chain(&mechanical)
            {
                let [x, y, u, v] = s.bounds;
                if w.hidden.contains(&s.layer)
                    || s.points.is_empty()
                    || x - s.width > high.0
                    || y - s.width > high.1
                    || u + s.width < low.0
                    || v + s.width < low.1
                {
                    continue;
                }
                let pcb_color = if let (Some(bits), Some(colors)) = (s.copper_paint, &layer_colors)
                {
                    let Some(color) = exposed_color(w, bits, colors).copied() else {
                        continue;
                    };
                    color
                } else {
                    layer_colors
                        .as_ref()
                        .and_then(|colors| colors.get(s.layer.as_str()))
                        .copied()
                        .unwrap_or(s.color)
                };
                if !s.label.is_empty() {
                    let size = if w.mask {
                        13.
                    } else {
                        (m.scale * s.width) as f32
                    };
                    let pos = m.pt(s.points[0]);
                    if w.mask {
                        let label_width = 8. * s.label.chars().count() as f32 + 6.;
                        f.fill_rectangle(
                            Point::new(pos.x - label_width / 2., pos.y - 9.),
                            iced::Size::new(label_width, 18.),
                            Color {
                                a: 0.82,
                                ..ink.label_bg
                            },
                        );
                    }
                    f.fill_text(canvas::Text {
                        content: s.label.clone(),
                        position: pos,
                        color: if w.mask { ink.label_text } else { pcb_color },
                        size: size.clamp(9., 24.).into(),
                        font: Font::MONOSPACE,
                        horizontal_alignment: alignment::Horizontal::Center,
                        vertical_alignment: alignment::Vertical::Center,
                        ..Default::default()
                    });
                    continue;
                }
                let focused_net = !w.mask && !w.highlight.is_empty() && !s.net.is_empty();
                let highlighted = focused_net && s.net == w.highlight;
                let selected = selected_trace.is_some_and(|t| std::ptr::eq(t, s));
                let halo = if selected {
                    rgb(0xf2ce72)
                } else {
                    rgb(0x76e3c6)
                };
                let color = if focused_net && !highlighted && !selected {
                    Color {
                        a: 0.32,
                        ..pcb_color
                    }
                } else {
                    pcb_color
                };
                if !w.mask && !s.filled && s.copper != 0 && ((x == u && y < v) || (y == v && x < u))
                {
                    let a = m.pt((x, y));
                    let b = m.pt((u, v));
                    if highlighted || selected {
                        f.fill(
                            &copper_capsule(
                                a,
                                b,
                                ((s.width + 0.35) * m.scale).clamp(1.8, 12000.) as f32,
                            ),
                            halo,
                        );
                    }
                    f.fill(
                        &copper_capsule(a, b, (s.width * m.scale).clamp(0.8, 12000.) as f32),
                        color,
                    );
                    continue;
                }
                let path = Path::new(|p| {
                    p.move_to(m.pt(s.points[0]));
                    for &point in &s.points[1..] {
                        p.line_to(m.pt(point));
                    }
                    if s.filled {
                        p.close();
                    }
                });
                if highlighted || selected {
                    // A net focus is a mint outline, not a yellow copper
                    // color. Draw the original layer color on top.
                    let pen = Stroke::default()
                        .with_color(halo)
                        .with_width(((s.width + 0.35) * m.scale).clamp(1.8, 12000.) as f32)
                        .with_line_cap(canvas::LineCap::Round)
                        .with_line_join(canvas::LineJoin::Round);
                    f.stroke(&path, pen);
                }
                if s.filled {
                    f.fill(
                        &path,
                        if w.mask {
                            Color { a: 0.055, ..color }
                        } else {
                            color
                        },
                    );
                    if w.mask {
                        f.stroke(
                            &path,
                            Stroke::default()
                                .with_color(Color { a: 0.32, ..color })
                                .with_width(1.),
                        );
                    }
                } else {
                    let pen = Stroke::default()
                        .with_color(Color {
                            a: if w.mask { 0.07 } else { color.a },
                            ..color
                        })
                        .with_width((s.width * m.scale).clamp(0.8, 12000.) as f32);
                    f.stroke(
                        &path,
                        if w.mask {
                            pen
                        } else {
                            pen.with_line_cap(canvas::LineCap::Round)
                                .with_line_join(canvas::LineJoin::Round)
                        },
                    );
                }
            }
            if let Some(colors) = &layer_colors {
                w.paint_silk_texts(f, |p| m.pt(p), colors, ink.accent);
                w.paint_via_selection(f, |p| m.pt(p), m.scale, ink.accent);
                if let Some(trace) = selected_trace {
                    for &point in &trace.points {
                        f.fill(
                            &Path::circle(m.pt(point), (m.scale * 0.22).clamp(1.4, 3.5) as f32),
                            rgb(0xf2ce72),
                        );
                    }
                }
            }
            if w.mask && w.guides {
                for s in w
                    .shapes()
                    .filter(|s| s.terminal.is_some() && !w.hidden.contains(&s.layer))
                {
                    let [x, y, u, v] = s.bounds;
                    let at = m.pt(((x + u) * 0.5, (y + v) * 0.5));
                    if at.x < 0.
                        || at.y < 0.
                        || at.x > b.width
                        || at.y > b.height
                        || (u - x).max(v - y) * m.scale < 12.
                    {
                        continue;
                    }
                    let pos = Point::new(
                        at.x,
                        if s.terminal == Some('G') {
                            m.pt((x, y)).y - 8.
                        } else {
                            m.pt((u, v)).y + 8.
                        },
                    );
                    f.fill_rectangle(
                        Point::new(pos.x - 6., pos.y - 7.),
                        iced::Size::new(12., 14.),
                        ink.label_bg,
                    );
                    f.fill_text(canvas::Text {
                        content: s.terminal.unwrap().to_string(),
                        position: pos,
                        color: ink.label_text,
                        size: 11.into(),
                        horizontal_alignment: alignment::Horizontal::Center,
                        vertical_alignment: alignment::Vertical::Center,
                        ..Default::default()
                    });
                }
            }
            if !w.mask {
                if w.whole_selected
                    && w.mode == Mode::Inspect
                    && !w.hidden.contains("Edge.Cuts")
                    && let Ok([x, y, u, v]) = w.board_outline()
                {
                    let a = m.pt((x, y));
                    let b = m.pt((u, v));
                    let mut pen = Stroke::default().with_color(ink.accent).with_width(2.);
                    pen.line_dash.segments = &[5., 3.];
                    f.stroke(
                        &Path::rectangle(a, iced::Size::new(b.x - a.x, b.y - a.y)),
                        pen,
                    );
                }
                if let Some(handles) = w.resize_handles() {
                    if let Ok([x, y, u, v]) = w.board_outline() {
                        let a = m.pt((x, y));
                        let b = m.pt((u, v));
                        let path = Path::rectangle(a, iced::Size::new(b.x - a.x, b.y - a.y));
                        f.stroke(
                            &path,
                            Stroke::default().with_color(ink.accent).with_width(1.6),
                        );
                    }
                    for (_, p) in handles {
                        let p = m.pt(p);
                        let box_path = Path::rectangle(
                            Point::new(p.x - 4.5, p.y - 4.5),
                            iced::Size::new(9., 9.),
                        );
                        f.fill(&box_path, ink.bg);
                        f.stroke(
                            &box_path,
                            Stroke::default().with_color(ink.accent).with_width(1.5),
                        );
                    }
                }
                for (_, [x, y, u, v]) in w.selected_footprint_outlines() {
                    let a = m.pt((x, y));
                    let b = m.pt((u, v));
                    f.stroke(
                        &Path::rectangle(a, iced::Size::new(b.x - a.x, b.y - a.y)),
                        Stroke::default().with_color(ink.accent).with_width(1.5),
                    );
                }
                if w.guides
                    && let Some(guides) = &w.airwires
                {
                    for &[a, b] in guides {
                        let mut pen = Stroke::default().with_color(rgb(0x829c92)).with_width(1.);
                        pen.line_dash.segments = &[3., 3.];
                        f.stroke(&Path::line(m.pt(a), m.pt(b)), pen);
                    }
                }
                for (i, fp) in w.live_footprints() {
                    let silk = if fp["side"] == "B.Cu" {
                        "B.SilkS"
                    } else {
                        "F.SilkS"
                    };
                    if w.show_values && !w.hidden.contains(silk) && m.scale >= 6. {
                        let (x, y) = w.footprint_center(i).unwrap_or_else(|| pcb::mm(fp));
                        f.fill_text(canvas::Text {
                            content: string(fp, "value").into(),
                            position: m.pt((x, y + num(fp, "height_mm", 2.) / 2. + 1.)),
                            color: rgb(0xa2b5a7),
                            size: (m.scale as f32 * 0.85).clamp(9., 22.).into(),
                            horizontal_alignment: alignment::Horizontal::Center,
                            vertical_alignment: alignment::Vertical::Center,
                            ..Default::default()
                        });
                    }
                    if w.show_numbers && !w.hidden.contains("Pads") {
                        for pad in list(fp, "pads") {
                            let color = match (pcb::pad_paint_layers(fp, pad), &layer_colors) {
                                (Some(bits), Some(colors)) => {
                                    let Some(&surface) = exposed_color(w, bits, colors) else {
                                        continue;
                                    };
                                    if num(pad, "drill_mm", 0.) > 0. && !w.hidden.contains("Drill")
                                    {
                                        WHITE
                                    } else {
                                        let net = string(pad, "net");
                                        let dimmed = !net.is_empty()
                                            && !w.highlight.is_empty()
                                            && net != w.highlight;
                                        let surface = if dimmed {
                                            let mask = if w.show_board {
                                                w.pcb_mask_color()
                                            } else {
                                                INK
                                            };
                                            Color::from_rgb(
                                                0.32 * surface.r + 0.68 * mask.r,
                                                0.32 * surface.g + 0.68 * mask.g,
                                                0.32 * surface.b + 0.68 * mask.b,
                                            )
                                        } else {
                                            surface
                                        };
                                        pad_number_color(surface)
                                    }
                                }
                                _ => WHITE,
                            };
                            let span =
                                m.scale * num(pad, "width_mm", 1.).min(num(pad, "height_mm", 1.));
                            if span < 15. {
                                continue;
                            }
                            f.fill_text(canvas::Text {
                                content: pad["number"].to_string().trim_matches('"').to_owned(),
                                position: m.pt(w.place_footprint(i, fp, pcb::mm(pad))),
                                color,
                                size: (span as f32 * 0.38).clamp(8., 14.).into(),
                                horizontal_alignment: alignment::Horizontal::Center,
                                vertical_alignment: alignment::Vertical::Center,
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            if w.mask {
                let selected = w
                    .selection_boxes()
                    .into_values()
                    .map(|b| (Some(b), ink.accent));
                for (r, color) in selected.chain([(w.checks.bounds(), rgb(0xff5268))]) {
                    if let Some([x, y, u, v]) = r {
                        let a = m.pt((x, y));
                        let b = m.pt((u, v));
                        f.stroke(
                            &Path::rectangle(
                                Point::new(a.x - 4., a.y - 4.),
                                iced::Size::new(b.x - a.x + 8., b.y - a.y + 8.),
                            ),
                            Stroke::default().with_width(2.).with_color(color),
                        );
                    }
                }
                for pair in w.editor.pending.windows(2) {
                    f.stroke(
                        &Path::line(m.pt(pair[0]), m.pt(pair[1])),
                        Stroke::default().with_width(2.).with_color(ink.accent),
                    );
                }
            }
        });
        let mut geometry = vec![main];
        if let Some(p) = cursor.position_in(b) {
            let mut f = Frame::new(renderer, b.size());
            let end = m.pt(w.snap(m.world(p)));
            if w.mask {
                if let Some(&a) = w.editor.pending.last() {
                    f.stroke(
                        &Path::line(m.pt(a), end),
                        Stroke::default().with_width(1.5).with_color(ink.accent),
                    );
                }
                if let Gesture::Mask(origin, _, Mode::Inspect) = state.gesture
                    && let Some([x, y, u, v]) =
                        w.selection_boxes().into_values().reduce(Workspace::union)
                {
                    let point = w.snap(m.world(p));
                    let (dx, dy) = (point.0 - origin.0, point.1 - origin.1);
                    let a = m.pt((x + dx, y + dy));
                    let b = m.pt((u + dx, v + dy));
                    f.stroke(
                        &Path::rectangle(a, iced::Size::new(b.x - a.x, b.y - a.y)),
                        Stroke::default().with_color(ink.accent).with_width(1.5),
                    );
                }
            }
            if let Gesture::Marquee { origin, screen } = state.gesture
                && w.mode == Mode::Inspect
                && screen.distance(p) >= DRAG_THRESHOLD
            {
                let a = m.pt(origin);
                let path = Path::rectangle(
                    Point::new(a.x.min(p.x), a.y.min(p.y)),
                    iced::Size::new((a.x - p.x).abs().max(1.), (a.y - p.y).abs().max(1.)),
                );
                f.fill(
                    &path,
                    Color {
                        a: 0.16,
                        ..ink.accent
                    },
                );
                let mut pen = Stroke::default().with_color(ink.accent).with_width(1.4);
                pen.line_dash.segments = &[5., 3.];
                f.stroke(&path, pen);
            }
            if let Gesture::Item(d) = &state.gesture
                && d.screen_from.distance(p) >= DRAG_THRESHOLD
                && w.mode == Mode::Inspect
            {
                let world = m.world(p);
                let dest = w.snap_placement(d.dest(world));
                match d.target {
                    placement::Pick::Silk(i) => {
                        w.text_drag_ghost(i, d.delta(world), &mut f, |p| m.pt(p), ink.accent)
                    }
                    placement::Pick::Track(i) => {
                        if let Some(track) = w.pick_track(i) {
                            let (x, y) = w.snap_placement(d.delta(world));
                            let at = |(u, v)| m.pt((u + x, v + y));
                            let color = w.pcb_layer_color(&track.layer).unwrap_or(track.color);
                            for pair in track.points.windows(2) {
                                let width = (track.width * m.scale).clamp(0.8, 12000.) as f32;
                                f.fill(
                                    &copper_capsule(at(pair[0]), at(pair[1]), width + 2.),
                                    ink.accent,
                                );
                            }
                            for pair in track.points.windows(2) {
                                let width = (track.width * m.scale).clamp(0.8, 12000.) as f32;
                                f.fill(&copper_capsule(at(pair[0]), at(pair[1]), width), color);
                            }
                        }
                    }
                    placement::Pick::Via(_) => {
                        let c = m.pt(dest);
                        f.stroke(
                            &Path::circle(c, 4.),
                            Stroke::default().with_color(ink.accent).with_width(1.5),
                        );
                    }
                    placement::Pick::Outline
                    | placement::Pick::ResizeOutline(_)
                    | placement::Pick::WholeBoard => {
                        let preview = match d.target {
                            placement::Pick::WholeBoard => {
                                w.board_outline().ok().map(|[x, y, r, b]| {
                                    [dest.0, dest.1, dest.0 + r - x, dest.1 + b - y]
                                })
                            }
                            placement::Pick::Outline => w.preview_outline_move(d.dest(world)),
                            placement::Pick::ResizeOutline(h) => {
                                w.preview_outline_resize(h, d.delta(world))
                            }
                            _ => None,
                        };
                        if let Some([x, y, r, b]) = preview {
                            let from = m.pt((x, y));
                            let to = m.pt((r, b));
                            let mut stroke =
                                Stroke::default().with_color(ink.accent).with_width(1.8);
                            stroke.line_dash.segments = &[5., 3.];
                            f.stroke(
                                &Path::rectangle(
                                    from,
                                    iced::Size::new(to.x - from.x, to.y - from.y),
                                ),
                                stroke,
                            );
                        }
                    }
                    placement::Pick::Footprint(i) => {
                        let (dx, dy) = (dest.0 - d.item_from.0, dest.1 - d.item_from.1);
                        let mut group = w.footprint_selection().collect::<HashSet<_>>();
                        group.insert(i);
                        for s in w.base.iter().filter(|s| {
                            s.footprint_index
                                .is_some_and(|index| group.contains(&index))
                                && s.label.is_empty()
                                && !w.hidden.contains(&s.layer)
                                && !s.points.is_empty()
                        }) {
                            let offset = |p: Pt| m.pt((p.0 + dx, p.1 + dy));
                            let path = Path::new(|path| {
                                path.move_to(offset(s.points[0]));
                                for &p in &s.points[1..] {
                                    path.line_to(offset(p));
                                }
                                if s.filled {
                                    path.close();
                                }
                            });
                            f.stroke(
                                &path,
                                Stroke::default().with_color(ink.accent).with_width(1.5),
                            );
                        }
                    }
                }
            }
            if let Some(a) = w.anchor
                && w.mode == Mode::Track
                && let Some((target, net)) = w.terminal_at(m.world(p), &w.layer)
                && let Some(width) = parse_si(&w.width)
                && let Ok(Some(edit)) = w.route_candidate(a, target, net, width)
            {
                // Overlay only changed copper. Cancel never touches the journal.
                let batch = &edit.json["routing_batch"];
                let draw = |f: &mut Frame, t: &Value| {
                    if let Ok(pts) = points(t, "points") {
                        for pair in pts.windows(2) {
                            f.stroke(&Path::line(m.pt(pair[0]),m.pt(pair[1])),Stroke::default().with_color(ink.accent).with_width((num(t,"width_mm",0.25)*m.scale).max(2.) as f32));
                        }
                    }
                };
                if batch.is_null() {
                    draw(&mut f, &edit.json)
                } else {
                    let mut old = w.tracks_now();
                    for t in list(batch, "tracks") {
                        if old.next() != Some(t) {
                            draw(&mut f, t)
                        }
                    }
                    for (v, old) in list(batch, "vias").iter().zip(w.vias_now()) {
                        if v != old {
                            f.stroke(
                                &Path::circle(
                                    m.pt(pcb::mm(v)),
                                    (num(v, "diameter_mm", 0.7) * m.scale / 2.) as f32,
                                ),
                                Stroke::default().with_color(ink.accent).with_width(2.),
                            );
                        }
                    }
                }
            } else if let Some(a) = w.anchor {
                let start = m.pt(a);
                let path = if w.mode == Mode::Mask {
                    Path::rectangle(
                        Point::new(start.x.min(end.x), start.y.min(end.y)),
                        iced::Size::new((start.x - end.x).abs(), (start.y - end.y).abs()),
                    )
                } else {
                    Path::line(start, end)
                };
                f.stroke(
                    &path,
                    Stroke::default().with_color(ink.accent).with_width(1.5),
                );
            }
            if let Mode::Mos(pmos, width, length, n) = w.mode
                && let Ok(shapes) = engine::transistor(pmos, width, length, n, [0, 0])
            {
                for s in shapes
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["layer"][0] != 6)
                {
                    let path = Path::new(|path| {
                        for (i, xy) in list(s, "xy").iter().enumerate() {
                            let p = Point::new(
                                end.x + (xy[0].as_f64().unwrap_or(0.) * m.scale) as f32,
                                end.y - (xy[1].as_f64().unwrap_or(0.) * m.scale) as f32,
                            );
                            if i == 0 {
                                path.move_to(p);
                            } else {
                                path.line_to(p);
                            }
                        }
                    });
                    f.stroke(&path, Stroke::default().with_color(ink.accent));
                }
            }
            if w.mode != Mode::Inspect {
                f.stroke(
                    &Path::circle(end, 5.),
                    Stroke::default().with_color(ink.accent).with_width(1.5),
                );
                if w.mode == Mode::Silk
                    && let Some(artwork) = &w.silk
                {
                    let width = (parse_si(&w.width).unwrap_or(0.) * m.scale) as f32;
                    let height = width * artwork.h as f32 / artwork.w as f32;
                    if (0.0..1e5).contains(&width) && height < 1e5 {
                        f.stroke(
                            &Path::rectangle(
                                Point::new(end.x - width / 2., end.y - height / 2.),
                                iced::Size::new(width, height),
                            ),
                            Stroke::default().with_color(ink.accent),
                        );
                    }
                }
            }
            geometry.push(f.into_geometry());
        }
        geometry
    }
}
fn event(e: E) -> Msg {
    Msg::Physical(e)
}
fn mask_field<'a>(
    id: &'static str,
    name: &str,
    value: &'a str,
    step: Step,
    quantum_nm: i64,
    f: fn(String) -> E,
) -> Element<'a, Msg> {
    row![
        text(name.to_owned()).size(13).width(104),
        number_input("", value, step, move |s| event(f(s)))
            .id(text_input::Id::new(id))
            .style(field_style)
            .padding(5)
            .size(13)
            // The mask engine accepts integer dimensions and a fixed lattice;
            // do not auto-correct an invalid manually typed dimension.
            .steps_enabled(value.parse::<i64>().is_ok_and(|n| n % quantum_nm == 0))
    ]
    .align_y(Center)
    .into()
}
impl Workspace {
    fn grid_choices(&self, steps: &[f64], unit: &str) -> Row<'static, Msg> {
        let mut row = Row::new().spacing(4);
        for &v in steps {
            row = row.push(
                choice(format!("{v} {unit}"), event(E::Grid(v)), self.grid == v).padding([5, 4]),
            );
        }
        row
    }
    #[cfg(all(test, target_os = "macos"))]
    pub fn view(&self, en: bool) -> Element<'_, Msg> {
        self.view_with_pcb_side(en, None)
    }

    pub fn view_with_pcb_side(
        &self,
        en: bool,
        appearance: Option<&crate::preferences::Scheme>,
    ) -> Element<'_, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        if let Some(d) = &self.checks.draft {
            return self.reference_view(en, d);
        }
        if let Some(p) = &self.pex {
            return p.view(en);
        }
        if self.mask && self.eda.visible {
            return self.eda.view(en);
        }
        if let Some(v) = &self.viewer_3d {
            if let Some(d) = &self.draft_3d {
                return self.model_editor(en, d, v);
            }
            return v.view(en);
        }
        let tools = if self.mask {
            self.mask_toolbar(en)
        } else {
            self.pcb_toolbar(en)
        };
        let right: Element<'_, Msg> = if !self.mask {
            self.pcb_side(en, appearance)
        } else {
            let mut right = Column::new().spacing(7).padding(10).width(324);
            let mut tabs = Row::new().spacing(3);
            for (tab, title) in [
                (Inspector::Layers, tr("Geometry", "Geometría")),
                (Inspector::Checks, tr("Verification", "Verificación")),
            ] {
                tabs = tabs.push(
                    choice(title, event(E::Inspect(tab)), self.inspector == tab).padding([5, 4]),
                );
            }
            right = right.push(tabs);
            if self.inspector != Inspector::Checks {
                let cells = list(&self.data, "cells")
                    .iter()
                    .map(|c| name(c).to_owned())
                    .collect::<Vec<_>>();
                right = right
                    .push(
                        row![
                            text(tr("Cell", "Celda")).size(13),
                            pick_list(cells, Some(self.root.clone()), |s| event(E::Cell(s)))
                                .width(Fill)
                                .text_size(13)
                                .style(selector),
                            action("+", Msg::Show(crate::dialogs::Kind::NewCell))
                        ]
                        .spacing(5)
                        .align_y(Center),
                    )
                    .push(
                        row![
                            action(
                                tr("Instance…", "Instancia…"),
                                Msg::Show(crate::dialogs::Kind::Instance)
                            ),
                            action(
                                tr("Import GDS…", "Importar GDS…"),
                                Msg::Show(crate::dialogs::Kind::ImportCell)
                            )
                        ]
                        .spacing(5),
                    )
                    .push(
                        text(format!("1 DBU = {:.5} nm", self.nm))
                            .size(12)
                            .style(super::pcb_toolbar::muted_text),
                    )
                    .push(heading(tr("MASK GEOMETRY", "GEOMETRÍA DE MÁSCARA")));
                match self.mode {
                    Mode::Mos(pmos, width, length, fingers) => {
                        right = right.push(
                            text(format!(
                                "{} LV · {} × {} nm · {}",
                                if pmos { "PMOS" } else { "NMOS" },
                                width,
                                length,
                                fingers
                            ))
                            .size(13),
                        );
                    }
                    Mode::Mask
                    | Mode::Metal
                    | Mode::Pin
                    | Mode::Path
                    | Mode::Polygon
                    | Mode::Inspect => {
                        let mut layers = match self.mode {
                            Mode::Mask | Mode::Path | Mode::Polygon | Mode::Inspect => vec![
                                "1/0", "5/0", "6/0", "8/0", "10/0", "14/0", "31/0", "30/0", "50/0",
                                "67/0",
                            ],
                            Mode::Metal | Mode::Pin => vec!["8/0", "10/0", "30/0", "50/0", "67/0"],
                            Mode::Silk => vec!["F.SilkS", "B.SilkS"],
                            _ => unreachable!(),
                        }
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                        if matches!(
                            self.mode,
                            Mode::Mask | Mode::Polygon | Mode::Path | Mode::Inspect
                        ) {
                            let (layer, datatype) = self.layer.split_once('/').unwrap_or(("", ""));
                            let component = |value: &str, first: bool| {
                                number_input("", value, Step::integer(0, 32767), move |raw| {
                                    let part = raw.trim();
                                    let next = if !part.is_empty()
                                        && !part.parse::<u16>().is_ok_and(|v| v <= 32767)
                                    {
                                        self.layer.clone()
                                    } else if first {
                                        format!("{part}/{datatype}")
                                    } else {
                                        format!("{layer}/{part}")
                                    };
                                    event(E::Layer(next))
                                })
                                .style(field_style)
                                .padding(5)
                                .size(13)
                            };
                            right = right.push(
                                row![
                                    text(tr("Layer", "Capa")).size(13),
                                    component(layer, true),
                                    text(tr("Datatype", "Tipo")).size(13),
                                    component(datatype, false)
                                ]
                                .align_y(Center)
                                .spacing(6),
                            );
                            layers.extend((200..214).map(|i| format!("{i}/100")));
                            for k in self.layers.keys() {
                                if !layers.contains(k) {
                                    layers.push(k.clone());
                                }
                            }
                        }
                        let display = |k: &str| format!("{k}  {}", layout::layer_name(k));
                        let opts = layers.iter().map(|k| display(k)).collect::<Vec<_>>();
                        right = right.push(
                            pick_list(opts, Some(display(&self.layer)), |s: String| {
                                event(E::Layer(
                                    s.split_whitespace().next().unwrap_or_default().into(),
                                ))
                            })
                            .width(Fill)
                            .text_size(13)
                            .style(selector),
                        );
                        {
                            let (step, quantum_nm) = if self.mode == Mode::Metal {
                                // Metal1 accepts 160 nm; the other via-connected
                                // routing layers start at 200 nm in this engine.
                                let min = if self.layer == "8/0" { 160. } else { 200. };
                                (Step::decimal(10, 0).bounded(min, 100_000.), 10)
                            } else {
                                (Step::integer(1, i32::MAX as i128), 1)
                            };
                            right = right.push(mask_field(
                                "silicon-width",
                                tr("Width (nm)", "Ancho (nm)"),
                                &self.width,
                                step,
                                quantum_nm,
                                E::Width,
                            ));
                        }
                    }
                    _ => (),
                }
                let mask = |a| event(E::MaskEdit(a));
                right = right
                    .push(
                        row![
                            text(tr("Grid (nm)", "Rejilla (nm)")).size(13).width(104),
                            number_input(
                                "",
                                &self.editor.grid_text,
                                Step::localized(1, 0).bounded(1., 10_000_000.),
                                |s| event(E::MaskEdit(MaskAction::GridText(s)))
                            )
                            .style(field_style)
                            .padding(5)
                            .size(13)
                        ]
                        .align_y(Center),
                    )
                    .push(self.grid_choices(&[1., 5., 10., 50.], "nm"))
                    .push(
                        row![
                            action(
                                tr("Zoom to grid", "Zoom a rejilla"),
                                mask(MaskAction::ZoomGrid)
                            ),
                            action(
                                tr("Route nets", "Enrutar redes"),
                                mask(MaskAction::Route(self.editor.children))
                            )
                        ]
                        .spacing(6),
                    )
                    .push(
                        iced::widget::checkbox(
                            tr("Include referenced cells", "Incluir celdas referenciadas"),
                            self.editor.children,
                        )
                        .size(15)
                        .text_size(13)
                        .style(check_style)
                        .on_toggle(|v| event(E::MaskEdit(MaskAction::Children(v)))),
                    )
                    .push(
                        iced::widget::checkbox(
                            tr("MOS terminals · S G D B", "Terminales MOS · S G D B"),
                            self.guides,
                        )
                        .size(15)
                        .text_size(13)
                        .style(check_style)
                        .on_toggle(|_| event(E::Guides)),
                    )
                    .push(self.geometry_options(en))
                    .push(heading(tr("LAYERS / DATATYPE", "CAPAS / TIPO")));
                let mut layers = Column::new().spacing(1);
                let mut sorted = self.layers.iter().collect::<Vec<_>>();
                sorted.sort_by_key(|(k, _)| {
                    k.split_once('/')
                        .map(|(l, d)| (l.parse::<u16>().ok(), d.parse::<u16>().ok()))
                });
                for (layer, &col) in sorted {
                    let hidden = self.hidden.contains(layer);
                    let name = text(format!("{layer}  {}", layout::layer_name(layer)))
                        .size(13)
                        .style(move |theme| text::Style {
                            color: Some(theme_surface(
                                theme,
                                if hidden { "text_dim" } else { "text" },
                            )),
                        });
                    let show = row![Self::swatch(if hidden { EDGE } else { col }), name]
                        .align_y(Center)
                        .spacing(7);
                    let toggle = button(show)
                        .padding([2, 4])
                        .width(Fill)
                        .style(|theme, status| themed_control(theme, status, false))
                        .on_press(event(E::Hide(layer.to_owned())));
                    layers = layers.push(row![toggle].align_y(Center).spacing(4));
                }
                right = right.push(layers).push(
                    row![
                        action(tr("All", "Todas"), event(E::Isolate(false))),
                        action(tr("Isolate", "Aislar"), event(E::Isolate(true))),
                    ]
                    .spacing(8),
                );
            } else {
                right = right.push(self.verification_panel(en));
            }
            if self.inspector == Inspector::Layers {
                right = right.push(action(
                    tr("Check dimensions", "Comprobar dimensiones"),
                    event(E::Check),
                ));
            }
            if !self.status.is_empty() {
                right = right.push(
                    container(
                        text(self.status.chars().take(200).collect::<String>())
                            .size(13)
                            .style(|theme| {
                                let light = super::sidebar::is_light(theme_surface(theme, "panel"));
                                text::Style {
                                    color: Some(if self.error {
                                        rgb(if light { 0x98292d } else { 0xff9a9a })
                                    } else if self.warning {
                                        rgb(if light { 0x855411 } else { 0xffc261 })
                                    } else {
                                        theme_surface(theme, "text")
                                    }),
                                }
                            }),
                    )
                    .width(Fill)
                    .padding(8)
                    .style(|theme| {
                        container::Style::default().background(theme_surface(theme, "panel"))
                    }),
                );
            }
            if self.inspector == Inspector::Layers {
                scrollable(right).width(324).height(Fill).into()
            } else {
                right.into()
            }
        };
        let drawing = container(
            canvas(Drawing(self, CanvasInk::new(self.mask, appearance)))
                .width(Fill)
                .height(Fill),
        )
        .id(container::Id::new("drawing"))
        .width(Fill)
        .height(Fill)
        .into();
        let content = row![self.wrap_pcb_context(drawing, en), right].height(Fill);
        let status = row![
            text(&self.title).size(12),
            horizontal_space(),
            text(if self.mask {
                tr(
                    "Drag to select   ·   Shift adds   ·   Right drag to pan",
                    "Arrastra para seleccionar   ·   Mayús añade   ·   Botón derecho desplaza",
                )
            } else if cfg!(target_os = "macos") {
                tr(
                    "Drag empty space to select   ·   Two-finger pan",
                    "Arrastra en vacío para seleccionar   ·   Dos dedos para desplazar",
                )
            } else {
                tr(
                    "Drag empty space to select   ·   Right drag to pan",
                    "Arrastra en vacío para seleccionar   ·   Clic derecho para desplazar",
                )
            })
            .style(super::pcb_toolbar::muted_text)
            .size(12)
        ]
        .padding([5, 10]);
        let base = column![
            container(tools)
                .id(container::Id::new("physical-toolbar"))
                .width(Fill)
                .style(|theme| container::Style::default()
                    .background(theme_surface(theme, "toolbar"))
                    .color(theme_surface(theme, "text"))),
            content,
            container(status)
                .id(container::Id::new("physical-status"))
                .width(Fill)
                .style(|theme| container::Style::default()
                    .background(theme_surface(theme, "panel"))
                    .color(theme_surface(theme, "text")))
        ]
        .into();
        if let Some(d) = &self.board_tool {
            return d.view(base, en);
        }
        if let Some(r) = &self.rules {
            return r.view(base, en);
        }
        self.wrap_stack(
            self.wrap_artwork(self.wrap_pcb_properties(base, en), en),
            en,
        )
    }
}
#[cfg(test)]
mod silk_input_tests {
    use super::*;
    use canvas::{Program, event::Status::Captured};
    #[test]
    fn pcb_silk_rotated_item_drag_releases_at_snap_without_panning() {
        let mut w = Workspace::new_pcb().unwrap();
        w.handle(E::Text(SilkAction::Add)).unwrap();
        w.handle(E::Click((10., 10.))).unwrap();
        for (i, v) in [(0, "HELLO"), (1, "10"), (2, "10"), (3, "2"), (4, "45")] {
            w.handle(E::Text(SilkAction::Field(i, v.into()))).unwrap();
        }
        let [x, y, u, v] = w.silk_texts[0].bounds;
        let start = ((x + u) / 2., (y + v) / 2.);
        assert_eq!(w.hit_text(start), Some(0));
        assert_eq!(w.hit_text((x + 0.01, v - 0.01)), None);
        let bounds = Rectangle::with_size(iced::Size::new(810., 640.));
        let map = w.viewport.map(bounds);
        let orig = w.viewport.center;
        let mut s = State::default();
        let mut send = |w: &Workspace, world: Pt, ev: mouse::Event| {
            let pos = map.pt(world);
            Drawing(w, CanvasInk::new(w.mask, None)).update(
                &mut s,
                canvas::Event::Mouse(ev),
                bounds,
                mouse::Cursor::Available(pos),
            )
        };
        let (step, Some(Msg::Physical(press))) =
            send(&w, start, mouse::Event::ButtonPressed(mouse::Button::Left))
        else {
            panic!()
        };
        assert_eq!(step, Captured);
        w.event(press);
        let end = (start.0 + 3.02, start.1 + 1.98);
        let (step, m) = send(
            &w,
            end,
            mouse::Event::CursorMoved {
                position: map.pt(end),
            },
        );
        assert_eq!(step, Captured);
        assert!(m.is_none());
        let (_, Some(Msg::Physical(release))) =
            send(&w, end, mouse::Event::ButtonReleased(mouse::Button::Left))
        else {
            panic!()
        };
        w.event(release);
        assert_eq!(
            pcb::mm(&w.effective_board().unwrap()["texts"][0]),
            (13., 12.)
        );
        assert_eq!(w.viewport.center, orig);
        w.event(E::Undo);
        assert_eq!(
            pcb::mm(&w.effective_board().unwrap()["texts"][0]),
            (10., 10.)
        );
    }
}
#[cfg(test)]
mod placement_input_tests {
    use super::*;
    use canvas::{Program, event::Status::Captured};
    fn board() -> Value {
        json!({"format":"nodalab-pcb","version":"1.0","board":{
            "width_mm":40,"height_mm":30,"outline":[0,0,40,30],
            "footprints":[
                {"reference":"J1","side":"B.Cu","x_mm":10,"y_mm":10,"angle":90,
                 "width_mm":2,"height_mm":2,"marker":"retained",
                 "model_3d":{"name":"fixture.stp","offset":[0.1,0.2,0.3],"rotation":[90,0,0],
                             "vertices":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]],"colors":[[120,130,140]]},
                 "pads":[{"number":1,"x_mm":0,"y_mm":2,"layers":["F.Cu","B.Cu"],
                          "net":"A","width_mm":1,"height_mm":1,"drill_mm":0.3}]},
                {"reference":"J2","side":"B.Cu","x_mm":25,"y_mm":10,"width_mm":2,"height_mm":2,
                 "pads":[{"number":1,"x_mm":0,"y_mm":0,"net":"A","layers":["F.Cu","B.Cu"],"width_mm":1,"height_mm":1,"drill_mm":0.3}]}
            ],
            "tracks":[{"net":"A","layer":"B.Cu","width_mm":0.3,"points":[[8,10],[25,10]]}],
            "vias":[{"net":"A","layers":["F.Cu","B.Cu"],"x_mm":27,"y_mm":15,"drill_mm":0.3,
                     "diameter_mm":0.8,"technology":"mechanical","marker":"via unchanged"}],
            "unrelated_document_key":"unchanged"
        }})
    }
    pub(super) fn ws() -> Workspace {
        Workspace::from_bytes(
            "placement.kpcb".into(),
            serde_json::to_vec(&board()).unwrap(),
            false,
        )
        .unwrap()
    }
    fn drag(w: &mut Workspace, start: Pt, end: Pt, pans: bool) {
        let bounds = Rectangle::with_size(iced::Size::new(810., 640.));
        let m = w.viewport.map(bounds);
        let mut state = State::default();
        let send = |w: &mut Workspace, state: &mut State, at: Pt, kind: mouse::Event| {
            let (status, msg) = Drawing(w, CanvasInk::new(w.mask, None)).update(
                state,
                canvas::Event::Mouse(kind),
                bounds,
                mouse::Cursor::Available(m.pt(at)),
            );
            assert_eq!(status, Captured);
            if let Some(Msg::Physical(e)) = &msg {
                w.event(e.clone());
            }
            msg
        };
        let button = if pans {
            mouse::Button::Right
        } else {
            mouse::Button::Left
        };
        let press = send(w, &mut state, start, mouse::Event::ButtonPressed(button));
        assert_eq!(matches!(press, Some(Msg::Physical(E::Click(_)))), !pans);
        let moved = send(
            w,
            &mut state,
            end,
            mouse::Event::CursorMoved {
                position: m.pt(end),
            },
        );
        assert_eq!(matches!(moved, Some(Msg::Physical(E::Pan(_)))), pans);
        let released = send(w, &mut state, end, mouse::Event::ButtonReleased(button));
        assert_eq!(released.is_none(), pans || start == end);
    }
    #[test]
    fn pcb_placement_drag_from_back_pad_preserves_copper_and_undo() {
        let mut w = ws();
        let camera = w.viewport.center;
        let old = board()["board"].clone();
        assert!(w.airwires.as_ref().unwrap().is_empty());
        let old_pad = (8., 10.);
        assert_eq!(w.hit_footprint(old_pad), Some(0));
        drag(&mut w, old_pad, (11., 13.), false);
        assert_eq!(w.viewport.center, camera);
        assert_eq!(w.edits.len(), 1);
        let b = w.effective_board().unwrap();
        assert_eq!(pcb::mm(&b["footprints"][0]), (13., 13.));
        assert_eq!(
            b["footprints"][0]["model_3d"],
            old["footprints"][0]["model_3d"]
        );
        assert_eq!(b["footprints"][0]["pads"], old["footprints"][0]["pads"]);
        assert_eq!(b["footprints"][0]["marker"], "retained");
        assert_eq!(b["footprints"][0]["angle"], 90);
        assert_eq!(b["tracks"], old["tracks"]);
        assert_eq!(b["vias"], old["vias"]);
        assert_eq!(w.airwires.as_ref().unwrap(), &[[(11., 13.), (25., 10.)]]);
        assert_eq!(w.hit_footprint(old_pad), None);
        assert_eq!(w.hit_footprint((11., 13.)), Some(0));
        w.event(E::Mode(Mode::Track));
        w.event(E::TrackLayer("B.Cu".into()));
        w.event(E::Click((11., 13.)));
        assert_eq!(w.anchor, Some((11., 13.)));
        w.event(E::Esc);
        assert!(w.status.is_empty());
        let loaded =
            Workspace::from_bytes("reopened.kpcb".into(), w.bytes().unwrap(), false).unwrap();
        assert_eq!(loaded.hit_footprint((11., 13.)), Some(0));
        assert_eq!(loaded.airwires, w.airwires);
        w.event(E::Undo);
        assert_eq!(w.footprint_center(0), Some((10., 10.)));
        assert!(w.airwires.as_ref().unwrap().is_empty());
        w.event(E::Redo);
        assert_eq!(w.footprint_center(0), Some((13., 13.)));
        assert_eq!(w.airwires, loaded.airwires);
        drag(&mut w, (35., 25.), (34., 24.), true);
        assert_ne!(w.viewport.center, camera);
        assert_eq!(w.edits.len(), 1);
    }
    #[test]
    fn pcb_placement_drag_via_in_canvas_keeps_net_and_validates() {
        let mut w = ws();
        let camera = w.viewport.center;
        let source = w.effective_board().unwrap();
        drag(&mut w, (27.2, 15.), (30.2, 17.), false);
        assert_eq!(w.through_via_center(0), Some((30., 17.)));
        let actual = w.effective_board().unwrap();
        let via = &actual["vias"][0];
        assert_eq!(via["net"], "A");
        assert_eq!(via["diameter_mm"], 0.8);
        assert_eq!(via["marker"], "via unchanged");
        assert_eq!(actual["tracks"], source["tracks"]);
        assert_eq!(actual["footprints"], source["footprints"]);
        assert_eq!(w.viewport.center, camera);
        drag(&mut w, (30., 17.), (40., 17.), false);
        assert!(w.error);
        assert_eq!(w.through_via_center(0), Some((30., 17.)));
        assert_eq!(w.edits.len(), 1);
        w.event(E::Undo);
        assert_eq!(w.through_via_center(0), Some((27., 15.)));
        w.event(E::Redo);
        assert_eq!(w.through_via_center(0), Some((30., 17.)));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "net_highlight_tests.rs"]
mod net_highlight_tests;

#[cfg(all(test, target_os = "macos"))]
mod gesture_tests {
    use super::*;
    use iced::Size;
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use mouse::{Button::*, Event::*};

    struct Find(Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            b: Rectangle,
            children: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new("drawing")) {
                assert!(self.0.replace(b).is_none());
            }
            children(self);
        }
    }

    fn renderer() -> Renderer {
        Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ))
    }

    // A real Iced widget sequence, with the same Canvas state retained from
    // MouseDown through its MouseUp (not three separate dispatcher calls).
    fn action(
        w: &mut Workspace,
        start: Pt,
        end: Pt,
        button: mouse::Button,
        proof: bool,
    ) -> Vec<Msg> {
        let mut r = renderer();
        let size = Size::new(1024., 680.);
        let mut ui = UserInterface::build(w.view(true), size, Cache::new(), &mut r);
        let mut find = Find(None);
        ui.operate(&r, &mut find);
        let b = find.0.unwrap();
        let map = w.viewport.map(b);
        let point = |p| {
            let p = map.pt(p);
            Point::new(p.x + b.x, p.y + b.y)
        };
        let (start, end) = (point(start), point(end));
        let mut msgs = Vec::new();
        let mut send =
            |ui: &mut UserInterface<'_, Msg, Theme, Renderer>, r: &mut Renderer, p, e| {
                let _ = ui.update(
                    &[iced::Event::Mouse(e)],
                    mouse::Cursor::Available(p),
                    r,
                    &mut iced_core::clipboard::Null,
                    &mut msgs,
                );
            };
        send(&mut ui, &mut r, start, ButtonPressed(button));
        send(&mut ui, &mut r, end, CursorMoved { position: end });
        if proof {
            // Verify the canvas really paints the live rectangle, not merely
            // a selection message with no visible dragging feedback.
            ui.draw(
                &mut r,
                &Theme::Dark,
                &iced_core::renderer::Style { text_color: WHITE },
                mouse::Cursor::Available(end),
            );
            let Renderer::Secondary(rr) = &mut r else {
                unreachable!()
            };
            let (w, h) = (size.width as u32, size.height as u32);
            let vp = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(w, h), 1.);
            let mut rgba = tiny_skia::Pixmap::new(w, h).unwrap();
            let mut mask = tiny_skia::Mask::new(w, h).unwrap();
            rr.draw::<&str>(
                &mut rgba.as_mut(),
                &mut mask,
                &vp,
                &[Rectangle::with_size(size)],
                INK,
                &[],
            );
            let x0 = start.x.min(end.x) as u32;
            let x1 = start.x.max(end.x) as u32;
            let y = start.y.min(end.y) as u32;
            let edge = |(x, y)| {
                let p = rgba.pixel(x, y).unwrap();
                p.red() > 150
                    && p.red() > p.green().saturating_add(30)
                    && p.green() > p.blue().saturating_add(25)
            };
            assert!(
                (x0 + 3..x1 - 3)
                    .filter(|&x| (y - 1..=y + 1).any(|y| edge((x, y))))
                    .count()
                    > 10
            );
            if let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") {
                let mut pixels = rgba.data().to_vec();
                for p in pixels.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
                image::save_buffer(
                    std::path::Path::new(&dir).join("pcb27-marquee-in-progress.png"),
                    &pixels,
                    w,
                    h,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
        send(&mut ui, &mut r, end, ButtonReleased(button));
        drop(ui);
        for m in &msgs {
            if let Msg::Physical(e) = m {
                w.event(e.clone());
            }
        }
        msgs
    }

    fn fixture() -> Workspace {
        let w = super::placement_input_tests::ws();
        assert_eq!(w.footprint_center(0), Some((10., 10.)));
        w
    }

    #[test]
    fn mask39_iced_marquee_group_edits_and_navigation() {
        let mut w = Workspace::new_mask().unwrap();
        w.event(E::Grid(5.));
        w.event(E::Mode(Mode::Mask));
        for x in [0., 1500., 4000.] {
            w.event(E::Click((x, 0.)));
            w.event(E::Click((x + 800., 800.)));
        }
        w.event(E::Mode(Mode::Inspect));
        w.viewport.center = (2100., 500.);
        w.viewport.span = (6500., 4800.);
        let camera = w.viewport.center;
        let initial = w.bytes().unwrap();
        let ids = |w: &Workspace| w.editor.selected.iter().copied().collect::<Vec<_>>();
        let msgs = action(&mut w, (-400., -400.), (3000., 1200.), Left, false);
        assert!(
            matches!(
                msgs.as_slice(),
                [Msg::Physical(E::MaskEdit(MaskAction::BoxSelect(..)))]
            ),
            "{msgs:?}"
        );
        assert_eq!(ids(&w), [0, 1]);
        assert_eq!(w.viewport.center, camera);
        action(&mut w, (300., 300.), (800., 800.), Left, false);
        assert_eq!(ids(&w), [0, 1]);
        assert_eq!(w.base[0].bounds[0], 500.);
        assert_eq!(w.base[1].bounds[0], 2000.);
        assert_eq!(w.base[2].bounds[0], 4000.);
        w.event(E::Undo);
        assert_eq!(initial, w.bytes().unwrap());
        w.event(E::MaskEdit(MaskAction::SelectAll));
        w.event(E::MaskEdit(MaskAction::Toggle((4500., 400.))));
        assert_eq!(ids(&w), [0, 1]);
        for op in [
            MaskAction::Turn(true),
            MaskAction::Mirror(true),
            MaskAction::Duplicate,
            MaskAction::Delete,
        ] {
            w.event(E::MaskEdit(op));
            assert!(!w.error, "{}", w.status);
        }
        assert_eq!(w.base.len(), 3);
        for _ in 0..4 {
            w.event(E::Undo);
        }
        assert_eq!(initial, w.bytes().unwrap());
        action(&mut w, (-400., -400.), (3000., 1200.), Right, false);
        assert_ne!(w.viewport.center, camera);
    }
    #[test]
    fn pcb27_iced_marquee_never_pans_and_moves_group_as_one_undo() {
        let mut w = fixture();
        let camera = w.viewport.center;
        let original = w.bytes().unwrap();
        let msgs = action(&mut w, (4., 6.), (32., 14.), Left, true);
        assert!(matches!(
            msgs.as_slice(),
            [Msg::Physical(E::MarqueeFootprints(..))]
        ));
        assert_eq!(w.viewport.center, camera);
        assert_eq!(w.footprint_selection().collect::<Vec<_>>(), [0, 1]);
        assert!(!w.dirty());
        assert_eq!(w.bytes().unwrap(), original);

        let msgs = action(&mut w, (10., 10.), (13., 12.), Left, false);
        assert!(matches!(
            msgs.as_slice(),
            [
                Msg::Physical(E::Click(_)),
                Msg::Physical(E::MoveFootprint(0, _))
            ]
        ));
        assert_eq!(w.footprint_center(0), Some((13., 12.)));
        assert_eq!(w.footprint_center(1), Some((28., 12.)));
        assert_eq!(w.viewport.center, camera);
        assert_eq!(w.edits.len(), 1);
        w.event(E::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        w.event(E::Redo);
        assert_eq!(w.footprint_center(1), Some((28., 12.)));
        action(&mut w, (32., 16.), (32., 16.), Left, false);
        assert!(w.footprint_selection().next().is_none());
    }

    #[test]
    fn pcb_board_move_marquee_at_actual_iced_canvas_keeps_camera_and_connectivity() {
        let mut w = fixture();
        let original = w.bytes().unwrap();
        let camera = (w.viewport.center, w.viewport.span, w.viewport.zoom);
        let m = action(&mut w, (-1., -1.), (41., 31.), Left, true);
        assert!(matches!(
            m.as_slice(),
            [Msg::Physical(E::MarqueeFootprints(..))]
        ));
        assert!(w.whole_selected, "{}", w.status);
        assert!(w.resize_handles().is_none());
        assert!(w.footprint_selection().next().is_none());
        assert!(!w.dirty());
        let m = action(&mut w, (10., 10.), (13., 12.), Left, false);
        assert!(matches!(
            m.as_slice(),
            [
                Msg::Physical(E::Click(_)),
                Msg::Physical(E::MoveWholeBoard(_))
            ]
        ));
        assert!(!w.error, "{}", w.status);
        assert_eq!(w.board_outline().unwrap(), [3., 2., 43., 32.]);
        assert_eq!(w.footprint_center(0), Some((13., 12.)));
        assert_eq!(w.footprint_center(1), Some((28., 12.)));
        assert_eq!(w.through_via_center(0), Some((30., 17.)));
        assert!(w.airwires.as_ref().unwrap().is_empty());
        assert_eq!(
            (w.viewport.center, w.viewport.span, w.viewport.zoom),
            camera
        );
        assert_eq!(w.edits.len(), 1);
        w.event(E::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        w.event(E::Redo);
        assert_eq!(w.board_outline().unwrap(), [3., 2., 43., 32.]);
        w.event(E::Esc);
        assert!(!w.whole_selected);
        assert!(matches!(
            w.pcb_pick((13., 12.)),
            Some(placement::Pick::Footprint(0))
        ));
    }

    #[test]
    fn pcb31_iced_drag_trace_preserves_pads_and_indicates_open_net() {
        let mut w = fixture();
        let original = w.bytes().unwrap();
        let old = w.effective_board().unwrap();
        let center = w.viewport.center;
        assert!(matches!(
            w.pcb_pick((8., 10.)),
            Some(placement::Pick::Footprint(0))
        ));
        assert!(matches!(
            w.pcb_pick((14., 10.1)),
            Some(placement::Pick::Track(0))
        ));
        assert!(w.airwires.as_ref().unwrap().is_empty());
        let msgs = action(&mut w, (14., 10.1), (16., 12.1), Left, false);
        assert!(matches!(
            msgs.as_slice(),
            [
                Msg::Physical(E::Click(_)),
                Msg::Physical(E::MoveTrack(0, _))
            ]
        ));
        assert_eq!(w.viewport.center, center);
        assert!(!w.error, "{}", w.status);
        assert!(w.status.contains("perdió"));
        assert_eq!(w.airwires.as_ref().unwrap().len(), 1);
        let board = w.effective_board().unwrap();
        assert_eq!(
            board["tracks"][0]["points"],
            json!([[10., 12.], [27., 12.]])
        );
        assert_eq!(board["tracks"][0]["layer"], "B.Cu");
        assert_eq!(board["tracks"][0]["net"], "A");
        assert_eq!(board["tracks"][0]["width_mm"], 0.3);
        for k in ["footprints", "vias", "outline"] {
            assert_eq!(board[k], old[k], "{k}");
        }
        let w2 = Workspace::from_bytes("saved.kpcb".into(), w.bytes().unwrap(), false).unwrap();
        assert_eq!(w2.effective_board().unwrap(), board);
        assert_eq!(w2.airwires, w.airwires);
        assert_eq!(w.edits.len(), 1);
        w.event(E::Undo);
        assert_eq!(w.bytes().unwrap(), original);
        assert!(w.airwires.as_ref().unwrap().is_empty());
        w.event(E::Redo);
        assert_eq!(w.effective_board().unwrap(), board);
        w.event(E::Hide("B.Cu".into()));
        assert!(w.hit_track((15., 12.)).is_none());
        w.event(E::Esc);
        assert!(w.selected_track_shape().is_none());
    }

    #[test]
    fn pcb29_iced_selects_actual_edge_and_resizes_corner_inside_canvas() {
        let mut w = fixture();
        let original = w.bytes().unwrap();
        assert!(!w.hit_board_edge((17., 24.)));
        let before = w.effective_board().unwrap();
        let camera = w.viewport.center;
        let click = action(&mut w, (0., 10.), (0., 10.), Left, false);
        assert!(matches!(click.as_slice(), [Msg::Physical(E::Click(_))]));
        assert_eq!(w.resize_handles().unwrap().len(), 8);
        assert!(!w.dirty());
        let movement = action(&mut w, (0., 7.), (3., 10.), Left, false);
        assert!(matches!(
            movement.as_slice(),
            [
                Msg::Physical(E::Click(_)),
                Msg::Physical(E::MoveBoardOutline(_))
            ]
        ));
        assert_eq!(w.board_outline().unwrap(), [3., 3., 43., 33.]);
        let resize = action(&mut w, (3., 3.), (6., 7.), Left, true);
        assert!(matches!(
            resize.as_slice(),
            [Msg::Physical(E::ResizeBoardOutline(
                board_outline::Handle::Nw,
                _
            ))]
        ));
        assert_eq!(w.board_outline().unwrap(), [6., 7., 43., 33.]);
        assert_eq!(w.viewport.center, camera);
        let after = w.effective_board().unwrap();
        for key in ["footprints", "tracks", "vias"] {
            assert_eq!(after[key], before[key]);
        }
        assert_eq!(w.edits.len(), 2);
        w.event(E::Undo);
        assert_eq!(w.board_outline().unwrap(), [3., 3., 43., 33.]);
        w.event(E::Undo);
        assert_eq!(w.bytes().unwrap(), original);
    }

    #[test]
    fn pcb27_canvas_gestures_coexist_with_right_pan_route_and_quartz_navigation() {
        let mut w = fixture();
        let camera = w.viewport.center;
        let msgs = action(&mut w, (5., 6.), (8., 8.), Right, false);
        assert!(matches!(msgs.as_slice(), [Msg::Physical(E::Pan(_))]));
        assert_ne!(w.viewport.center, camera);
        assert!(w.footprint_selection().next().is_none());
        w.event(E::Mode(Mode::Track));
        w.event(E::TrackLayer("B.Cu".into()));
        let msgs = action(&mut w, (8., 10.), (18., 10.), Left, false);
        assert!(matches!(msgs.as_slice(), [Msg::Physical(E::Click(_))]));
        assert_eq!(w.anchor, Some((8., 10.)));
        w.event(E::Esc);

        let mut app = App::new();
        app.replace_physical(w);
        let bounds = Rectangle {
            x: 30.,
            y: 60.,
            width: 720.,
            height: 550.,
        };
        let (center, scale) = {
            let w = app.physical.as_ref().unwrap();
            (w.viewport.center, w.viewport.map(bounds).scale)
        };
        // Exercise the application-level messages used by the AppKit relay,
        // independently of pointer-drag states. This is not a trackpad run.
        let _ = app.update(Msg::ScrollPad((18., -22.), Some(bounds)));
        let w = app.physical.as_ref().unwrap();
        assert_eq!(
            w.viewport.center,
            (center.0 - 18. / scale, center.1 + 22. / scale)
        );
        let pointer = Point::new(230., 260.);
        let local = Point::new(pointer.x - bounds.x, pointer.y - bounds.y);
        let prior = w.viewport.map(bounds).world(local);
        let zoom = w.viewport.zoom;
        let _ = app.update(Msg::Magnify(1.15_f64.ln(), pointer, Some(bounds)));
        let w = app.physical.as_ref().unwrap();
        assert!((w.viewport.zoom - zoom * 1.15).abs() < 1e-8);
        let after = w.viewport.map(bounds).world(local);
        assert!((prior.0 - after.0).abs() < 1e-8 && (prior.1 - after.1).abs() < 1e-8);
        assert!(w.footprint_selection().next().is_none());
    }
}

#[cfg(test)]
mod pcb_properties_gesture_tests {
    use super::*;
    use canvas::{Program, event::Status};
    #[test]
    fn pcb_properties_right_press_routes_short_click_but_never_drag_or_empty_click() {
        let mut w = Workspace::open(std::path::Path::new(
            "../artifacts/pcb-iteration-4/pcb-acceptance.kpcb",
        ))
        .unwrap();
        let original = w.bytes().unwrap();
        let initial = w.viewport.center;
        let b = Rectangle::with_size(iced::Size::new(900., 600.));
        let mut state = State::default();
        let mut fire = |w: &Workspace, q: Point, event: mouse::Event| {
            Drawing(w, CanvasInk::new(w.mask, None)).update(
                &mut state,
                canvas::Event::Mouse(event),
                b,
                mouse::Cursor::Available(q),
            )
        };
        let pin = pcb::mm(&w.board()["footprints"][0]);
        assert_eq!(w.hit_footprint(pin), Some(0));
        let start = w.viewport.map(b).pt(pin);
        let press = mouse::Event::ButtonPressed(mouse::Button::Right);
        let release = mouse::Event::ButtonReleased(mouse::Button::Right);
        assert!(matches!(fire(&w, start, press), (Status::Captured, None)));
        let (_, Some(Msg::Physical(ctx @ E::Properties(PropertiesAction::Context(0, _))))) =
            fire(&w, start, release)
        else {
            panic!("short right release must show Properties menu")
        };
        w.handle(ctx).unwrap();
        assert!(w.footprint_properties_active());
        assert_eq!(w.viewport.center, initial);
        w.handle(E::Esc).unwrap();
        assert!(!w.footprint_properties_active());
        assert!(matches!(fire(&w, start, press), (Status::Captured, None)));
        let q = Point::new(start.x + 20., start.y + 14.);
        let (_, Some(Msg::Physical(pan @ E::Pan(_)))) =
            fire(&w, q, mouse::Event::CursorMoved { position: q })
        else {
            panic!("right drag must pan")
        };
        w.handle(pan).unwrap();
        assert_ne!(w.viewport.center, initial);
        assert!(matches!(fire(&w, q, release), (Status::Captured, None)));
        assert!(!w.footprint_properties_active());
        let empty = w.viewport.map(b).pt((30., 17.));
        assert!(w.hit_footprint((30., 17.)).is_none());
        assert!(matches!(fire(&w, empty, press), (Status::Captured, None)));
        assert!(matches!(fire(&w, empty, release), (Status::Captured, None)));
        assert!(!w.footprint_properties_active());
        assert_eq!(w.bytes().unwrap(), original);
    }
}
