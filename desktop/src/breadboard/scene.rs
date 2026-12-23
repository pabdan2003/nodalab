// SPDX-License-Identifier: MIT
use super::*;
use iced::{
    Size, Vector,
    alignment::{Horizontal, Vertical},
};
pub(super) struct Scene<'a>(pub &'a Bench, pub &'a App);
type P = [f32; 3];
pub(super) struct Camera {
    yaw: f32,
    tilt: f32,
    zoom: f32,
    pub pan: Vector,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: -0.09,
            tilt: 1.02,
            zoom: 1.,
            pan: Vector::ZERO,
        }
    }
}
impl Camera {
    pub fn zoom_at(&mut self, factor: f32, pivot: Vector) {
        let old = self.zoom;
        self.adjust(0., 0., factor);
        self.pan = pivot - (pivot - self.pan) * (self.zoom / old);
    }
    pub fn adjust(&mut self, y: f32, t: f32, z: f32) {
        self.yaw = (self.yaw + y).clamp(-1.45, 1.45);
        self.tilt = (self.tilt + t).clamp(0.38, std::f32::consts::FRAC_PI_2);
        self.zoom = (self.zoom * z).clamp(0.6, 5.);
    }
}
struct Map {
    center: Point,
    scale: f32,
    s: f32,
    c: f32,
    t: f32,
    u: f32,
    mid: f32,
}
fn hole(h: Hole) -> P {
    [
        1. + (h / ROWS) as f32,
        [
            1., 2., 4., 5., 6., 7., 8., 11., 12., 13., 14., 15., 17., 18.,
        ][h % ROWS],
        0.,
    ]
}
fn center(p: &[Hole]) -> P {
    let mut c = [0.; 3];
    for &h in p {
        let a = hole(h);
        for i in 0..2 {
            c[i] += a[i] / p.len() as f32;
        }
    }
    c
}
impl Map {
    // Project the already posed STEP triangles in millimetres onto a 2.54 mm
    // grid. Use a common depth buffer, including across different components.
    fn models(&self, bench: &Bench, frame: &mut canvas::Frame, size: Size) {
        let ratio = (3072. / size.width.max(size.height)).min(1.5);
        let (w, h) = (
            (size.width * ratio).ceil() as usize,
            (size.height * ratio).ceil() as usize,
        );
        if w == 0 || h == 0 {
            return;
        }
        let mut rgba = vec![0u8; w * h * 4];
        let mut depth = vec![f64::NEG_INFINITY; w * h];
        for (pins, model) in bench.board.pins.iter().zip(&bench.models) {
            let Some(tris) = model else {
                continue;
            };
            let [cx, cy, _] = center(pins);
            for tri in tris {
                let vertices = tri.p.map(|p| {
                    [
                        cx + p[0] as f32 / 2.54,
                        cy + p[1] as f32 / 2.54,
                        p[2] as f32 / 2.54,
                    ]
                });
                if vertices.iter().all(|p| p[2] < 0.) {
                    continue;
                }
                let projected = vertices.map(|[x, y, z]| {
                    let pos = self.p([x, y, z]);
                    let d = ((x - self.mid) * self.s + (y - 9.5) * self.c) * self.u + z * self.t;
                    [(pos.x * ratio) as f64, (pos.y * ratio) as f64, d as f64]
                });
                physical::cover(projected, w, h, |i, d| {
                    let board_d = (((i / w) as f32 + 0.5) / ratio - self.center.y) * self.u
                        / (self.scale * self.t);
                    if d > depth[i] && d >= board_d as f64 - 0.02 {
                        depth[i] = d;
                        rgba[i * 4..i * 4 + 3].copy_from_slice(&tri.c);
                        rgba[i * 4 + 3] = 255;
                    }
                });
            }
        }
        frame.draw_image(
            Rectangle::with_size(size),
            &iced::widget::image::Handle::from_rgba(w as u32, h as u32, rgba),
        );
    }

    fn new(b: &Bench, r: Rectangle) -> Self {
        let cam = &b.camera;
        let (s, c) = cam.yaw.sin_cos();
        let (t, u) = cam.tilt.sin_cos();
        let w = b.board.cols as f32 + 7.;
        let scale = (r.width / (w * c + 21. * s.abs() + 2.))
            .min(r.height / ((w * s.abs() + 21. * c) * t + 5. * u + 2.))
            .max(0.1)
            * cam.zoom;
        Self {
            center: Point::new(r.width * 0.5, r.height * 0.5) + cam.pan,
            scale,
            s,
            c,
            t,
            u,
            mid: w * 0.5 - 6.,
        }
    }
    fn p(&self, [x, y, z]: P) -> Point {
        let (x, y) = (x - self.mid, y - 9.5);
        self.center
            + Vector::new(
                x * self.c - y * self.s,
                (y * self.c + x * self.s) * self.t - z * self.u,
            ) * self.scale
    }
    fn pick(&self, cols: usize, pos: Point) -> Option<Hole> {
        let d = (pos - self.center) * (1. / self.scale);
        let x = d.x * self.c + d.y / self.t * self.s + self.mid;
        let col = (x.round() as isize - 1).clamp(0, cols as isize - 1) as usize;
        (col * ROWS..(col + 1) * ROWS)
            .filter_map(|h| {
                let r = self.p(hole(h)).distance(pos);
                (r < self.scale * 0.49).then_some((h, r))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|p| p.0)
    }
    fn poly(&self, f: &mut canvas::Frame, pts: &[P], color: u32) {
        let shape = canvas::Path::new(|b| {
            b.move_to(self.p(pts[0]));
            for &p in &pts[1..] {
                b.line_to(self.p(p))
            }
            b.close()
        });
        f.fill(&shape, rgb(color))
    }
    fn block(&self, f: &mut canvas::Frame, [x, y, z]: P, [w, d, h]: P, top: u32, side: u32) {
        let (r, b, k) = (x + w, y + d, z + h);
        let a = if self.s > 0. { r } else { x };
        self.poly(f, &[[a, y, z], [a, b, z], [a, b, k], [a, y, k]], side);
        self.poly(f, &[[x, b, z], [r, b, z], [r, b, k], [x, b, k]], side);
        self.poly(f, &[[x, y, k], [r, y, k], [r, b, k], [x, b, k]], top);
    }
    fn line(&self, f: &mut canvas::Frame, a: P, b: P, width: f32, color: u32) {
        f.stroke(
            &canvas::Path::line(self.p(a), self.p(b)),
            canvas::Stroke::default()
                .with_color(rgb(color))
                .with_width((width * self.scale).max(1.))
                .with_line_cap(canvas::LineCap::Round),
        )
    }
    fn dot(&self, f: &mut canvas::Frame, a: P, r: f32, color: u32) {
        f.fill(&canvas::Path::circle(self.p(a), r * self.scale), rgb(color))
    }
    fn text(&self, f: &mut canvas::Frame, p: P, s: impl Into<String>, size: f32, color: u32) {
        f.fill_text(canvas::Text {
            content: s.into(),
            position: self.p(p),
            color: rgb(color),
            size: (size * self.scale).clamp(8., 22.).into(),
            horizontal_alignment: Horizontal::Center,
            vertical_alignment: Vertical::Center,
            ..Default::default()
        });
    }
    fn path([a, b]: Lead) -> Vec<P> {
        let (p, q) = (hole(a), hole(b));
        let lift = 1.1 + ((p[0] - q[0]).abs() + (p[1] - q[1]).abs()).sqrt() * 0.32;
        let mut path = vec![p];
        for i in 0..=14 {
            let t = i as f32 / 14.;
            path.push([
                p[0] + (q[0] - p[0]) * t,
                p[1] + (q[1] - p[1]) * t,
                0.65 + lift * 4. * t * (1. - t),
            ])
        }
        path.push(q);
        path
    }
    fn jumper(&self, f: &mut canvas::Frame, lead: Lead, color: u32) {
        let path = Self::path(lead);
        let [p, q] = lead.map(hole);
        let shape = canvas::Path::new(|builder| {
            builder.move_to(self.p(p));
            for &v in &path[1..] {
                builder.line_to(self.p(v))
            }
        });
        for (w, c) in [(0.24, 0x172336), (0.16, color)] {
            f.stroke(
                &shape,
                canvas::Stroke::default()
                    .with_width(w * self.scale)
                    .with_color(rgb(c))
                    .with_line_join(canvas::LineJoin::Round),
            );
        }
        for [x, y, _] in [p, q] {
            self.block(
                f,
                [x - 0.18, y - 0.18, 0.],
                [0.36, 0.36, 0.55],
                color,
                0x233243,
            );
        }
    }
    fn component(&self, f: &mut canvas::Frame, c: &Value, p: &[Hole], lit: bool) {
        let [x, y, _] = hole(p[0]);
        if kind(c) == "IC555" && p.len() == 8 && p[0] == p[7] + 1 {
            let [mx, my, _] = center(p);
            for &h in p {
                let [px, py, _] = hole(h);
                self.line(f, hole(h), [px, py, 0.7], 0.15, 0x778492);
                self.line(f, [px, py, 0.7], [px, my, 0.7], 0.17, 0xc6cbd1);
            }
            self.block(
                f,
                [mx - 1.86, my - 1.14, 0.34],
                [3.72, 2.28, 1.04],
                0x273448,
                0x111b2a,
            );
            self.dot(f, [mx - 1.47, my + 0.75, 1.4], 0.15, 0xffd66e);
            self.text(f, [mx, my, 1.4], "555", 0.68, 0xe6ecf1);
            return;
        }
        let end = hole(*p.last().unwrap())[0];
        let m = (x + end) / 2.;
        self.line(f, [x, y + 0.14, 0.], [end, y + 0.14, 0.], 0.43, 0xa9b4ba);
        for &h in p {
            let [a, b, _] = hole(h);
            self.line(f, hole(h), [a, b, 0.86], 0.14, 0x637487);
            self.line(f, [a, b, 0.86], [m, b, 0.86], 0.12, 0x8e9dad);
        }
        match kind(c) {
            "R" | "D" | "L" => {
                let r = kind(c) == "R";
                for (z, w, col) in [
                    (0.8, 0.89, 0x765432),
                    (0.9, 0.79, if r { 0xecc78a } else { 0x293441 }),
                    (1.14, 0.13, if r { 0xffdfaf } else { 0x566576 }),
                ] {
                    self.line(f, [m - 0.95, y, z], [m + 0.95, y, z], w, col)
                }
                if r {
                    let v = value(c).abs();
                    let exp = v.log10().floor() as i32;
                    let n = (v / 10f64.powi(exp.saturating_sub(1))).round() as usize;
                    let bands = [
                        0x242020, 0x884324, 0xe03429, 0xfa8625, 0xedcc23, 0x278d48, 0x2463bb,
                        0x764090, 0x808080, 0xffffff, 0xc39b31, 0xb2b6bc,
                    ];
                    let mult = if exp == 0 {
                        10
                    } else if exp < 0 {
                        11
                    } else {
                        (exp - 1) as usize
                    };
                    for (dx, k) in [(-0.81, n / 10), (-0.34, n % 10), (0.12, mult), (0.88, 10)] {
                        self.line(
                            f,
                            [m + dx, y - 0.36, 0.96],
                            [m + dx, y + 0.36, 0.96],
                            0.21,
                            *bands.get(k).unwrap_or(&0xeeeeee),
                        )
                    }
                } else {
                    self.line(
                        f,
                        [m + 0.74, y - 0.32, 1.],
                        [m + 0.74, y + 0.32, 1.],
                        0.21,
                        0xdddddd,
                    )
                }
            }
            "LED" | "C" => {
                let led = kind(c) == "LED";
                let color = if led {
                    if lit { 0xff4a23 } else { 0xb12c34 }
                } else {
                    0x15619c
                };
                self.dot(f, [m, y, 0.76], 0.9, 0x283041);
                self.line(f, [m, y, 0.75], [m, y, 1.9], 1.55, color);
                self.dot(
                    f,
                    [m, y, 1.9],
                    0.73,
                    if led && lit {
                        0xffb342
                    } else if led {
                        0xf44343
                    } else {
                        0xadd5dc
                    },
                );
                self.dot(f, [m - 0.23, y - 0.14, 2.], 0.17, 0xffefdc);
            }
            _ => {
                self.block(
                    f,
                    [x - 0.38, y - 0.55, 0.38],
                    [end - x + 0.76, 1.1, 0.89],
                    0x273448,
                    0x111b2a,
                );
                self.dot(f, [x, y, 1.28], 0.13, 0xffd66e);
                for (pin, &h) in p.iter().enumerate() {
                    self.text(f, hole(h), format!("{}", pin + 1), 0.39, 0x26384a)
                }
            }
        }
    }
    fn tag(
        &self,
        f: &mut canvas::Frame,
        c: &Value,
        p: &[Hole],
        scheme: &preferences::Scheme,
        model: Option<&[physical::Tri]>,
    ) {
        let [m, y, _] = center(p);
        let mut at = self.p([m, y, 1.]);
        at.y -= self.scale
            * if kind(c) == "LED" || kind(c) == "C" {
                1.85
            } else {
                1.15
            };
        if let Some(tris) = model {
            for tri in tris {
                for [dx, dy, z] in tri.p {
                    let top = self.p([m + dx as f32 / 2.54, y + dy as f32 / 2.54, z as f32 / 2.54]);
                    at.y = at.y.min(top.y - 11.);
                }
            }
        }
        let size = (self.scale * 0.58).clamp(9., 18.);
        let width = (name(c).chars().count() as f32 * 0.65 + 0.65) * size;
        f.fill_rectangle(
            at - Vector::new(width / 2., size * 0.66),
            Size::new(width, size * 1.32),
            scheme.color("panel"),
        );
        f.fill_text(canvas::Text {
            content: name(c).into(),
            position: at,
            color: scheme.color("text"),
            size: size.into(),
            horizontal_alignment: Horizontal::Center,
            vertical_alignment: Vertical::Center,
            ..Default::default()
        });
    }
    fn module(&self, f: &mut canvas::Frame, b: &Assembly) {
        self.block(
            f,
            [-5.25, 0.35, -0.2],
            [5.65, 18.3, 0.6],
            0x172b38,
            0x071119,
        );
        for i in 0..2 {
            let y = [1.5, 17.5][i];
            for j in 0..3 {
                let x = -4. + j as f32 * 1.15;
                self.block(
                    f,
                    [x - 0.44, y - 0.52, 0.4],
                    [0.88, 1.04, 0.45],
                    0x0a151d,
                    0x0b161b,
                );
                self.dot(f, [x, y, 0.94], 0.16, 0xe3b95d);
            }
            let v = b.rails[i];
            let x = match v {
                33 => -4.,
                50 => -1.7,
                _ => -2.85,
            };
            self.block(
                f,
                [x - 0.46, y - 0.58, 0.9],
                [0.92, 1.16, 0.8],
                0xffd253,
                0xa76311,
            );
            self.text(
                f,
                [-2.4, if i == 0 { 3. } else { 15.95 }, 0.5],
                match v {
                    33 => "3.3 V",
                    50 => "5 V",
                    _ => "OFF",
                },
                0.7,
                0xffdf89,
            );
        }
        self.text(f, [-2.45, 9.7, 0.48], "MB102", 0.87, 0xe9f7ff);
        self.block(f, [-5.65, 5., 0.4], [2.9, 2.8, 1.35], 0x384654, 0x080d12);
        self.line(f, [-5.65, 6.4, 1.5], [-3.55, 6.4, 1.5], 1.7, 0x10151d);
        self.block(f, [-5.56, 11.5, 0.4], [3.37, 2.7, 1.28], 0xbacbd5, 0x647688);
        for x in [-4.9, -3.1] {
            self.block(f, [x, 12.45, 1.69], [0.43, 0.76, 0.02], 0x455767, 0x43566b);
        }
        for y in [4.1, 10.54, 15.28] {
            for i in 0..6 {
                self.dot(f, [-4.45 + i as f32 * 0.62, y, 0.43], 0.13, 0xd3b775);
            }
        }
        for y in [5., 7.7, 11.6, 14.2] {
            self.dot(f, [-1., y, 0.6], 0.62, 0x0b111a);
            self.dot(f, [-1., y, 1.1], 0.55, 0xaec2c8);
        }
        self.dot(
            f,
            [-1., 8.8, 0.58],
            0.26,
            if b.rails == [0, 0] {
                0x465959
            } else {
                0x69ff93
            },
        )
    }
}
impl canvas::Program<Msg> for Scene<'_> {
    type State = Option<(Point, bool)>;
    fn update(
        &self,
        drag: &mut Self::State,
        event: canvas::Event,
        r: Rectangle,
        cursor: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::{Button, Event::*};
        let (e, cursor) = match event {
            canvas::Event::Mouse(e) => (e, cursor),
            canvas::Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => (
                ButtonPressed(Button::Left),
                mouse::Cursor::Available(position),
            ),
            canvas::Event::Touch(iced::touch::Event::FingerMoved { position, .. }) => {
                (CursorMoved { position }, mouse::Cursor::Available(position))
            }
            canvas::Event::Touch(_) => {
                *drag = None;
                return (Ignored, None);
            }
            _ => return (Ignored, None),
        };
        if matches!(e, ButtonReleased(_) | CursorLeft) {
            *drag = None
        }
        let Some(pos) = cursor.position_in(r) else {
            return (Ignored, None);
        };
        if matches!(e, ButtonPressed(Button::Left)) && self.1.tool == Tool::Pan {
            *drag = Some((pos, false));
            return (Captured, None);
        }
        let map = Map::new(self.0, r);
        if matches!(e, ButtonPressed(Button::Left)) {
            for (i, y) in [1.5, 17.5].into_iter().enumerate() {
                for (x, v) in [(-4., 33), (-2.85, 0), (-1.7, 50)] {
                    if map.p([x, y, 1.]).distance(pos) < map.scale * 0.57 {
                        return (Captured, Some(msg(Action::Power(i, v))));
                    }
                }
            }
        }
        if matches!(e, ButtonPressed(Button::Right)) {
            for &lead in self.0.board.leads.iter().rev() {
                if Map::path(lead).windows(2).any(|p| {
                    let pt = |v: P| {
                        let p = map.p(v);
                        (p.x as f64, p.y as f64)
                    };
                    let hit = (pos.x as f64, pos.y as f64);
                    distance(hit, projection(hit, [pt(p[0]), pt(p[1])]))
                        < (map.scale * 0.24).max(4.) as f64
                }) {
                    return (Captured, Some(msg(Action::Remove(lead[0]))));
                }
            }
        }
        if matches!(e, ButtonPressed(Button::Left))
            && self.1.tool == Tool::Select
            && self.0.moving.is_none()
            && self.0.start.is_none()
        {
            for (i, p) in self.0.board.pins.iter().enumerate().rev() {
                if p.is_empty() {
                    continue;
                }
                let [x, y, _] = center(p);
                if map.p([x, y, 1.]).distance(pos) < map.scale * 0.73 {
                    return (Captured, Some(Msg::Activate(i)));
                }
            }
        }
        let event = match e {
            ButtonPressed(Button::Middle) => {
                *drag = Some((pos, false));
                return (Captured, None);
            }
            CursorMoved { .. } if drag.is_some() => {
                let (last, orbit) = drag.as_mut().unwrap();
                let d = pos - *last;
                *last = pos;
                if *orbit {
                    Action::Camera(d.x * 0.007, -d.y * 0.007, 1.)
                } else {
                    Action::Pan(d.x, d.y)
                }
            }
            WheelScrolled { delta } => match delta {
                mouse::ScrollDelta::Lines { y, .. } => Action::Zoom(
                    1.15f32.powf(y),
                    pos - Point::new(r.width / 2., r.height / 2.),
                ),
                mouse::ScrollDelta::Pixels { x, y } => Action::Pan(x, y),
            },
            ButtonPressed(b @ (Button::Left | Button::Right)) => {
                match map.pick(self.0.board.cols, pos) {
                    Some(h) if b == Button::Left => Action::Hit(h),
                    Some(h) => Action::Remove(h),
                    None => {
                        *drag = Some((pos, b == Button::Right));
                        return (Captured, Some(Msg::Select(None)));
                    }
                }
            }
            _ => return (Ignored, None),
        };
        (Captured, Some(msg(event)))
    }
    fn mouse_interaction(
        &self,
        _: &Self::State,
        r: Rectangle,
        c: mouse::Cursor,
    ) -> mouse::Interaction {
        if c.is_over(r) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Self::State,
        r: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        #[cfg(target_os = "macos")]
        crate::mac::canvas(Some(bounds));
        let scheme = self.1.appearance.scheme();
        let bench = self.0;
        let b = &bench.board;
        let mut f = canvas::Frame::new(r, bounds.size());
        f.translate(Vector::new(
            bounds.x.round() - bounds.x,
            bounds.y.round() - bounds.y,
        ));
        f.fill_rectangle(Point::ORIGIN, bounds.size(), scheme.color("bg"));
        let map = Map::new(bench, bounds);
        let m = &map;
        let hover = cursor.position_in(bounds).and_then(|p| m.pick(b.cols, p));
        let w = b.cols as f32 + 1.;
        m.block(&mut f, [0., 0., -1.35], [w, 19., 1.25], 0xc3cdd4, 0x8999a7);
        for (y, d) in [(0., 2.96), (3.08, 5.97), (9.95, 5.97), (16.04, 2.96)] {
            m.block(&mut f, [0., y, -0.32], [w, d, 0.32], 0xebece6, 0x9aa7af);
        }
        for (y, c) in [
            (0.38, 0xeb5150),
            (2.62, 0x207ed3),
            (16.38, 0x207ed3),
            (18.62, 0xeb5150),
        ] {
            m.line(&mut f, [0.52, y, 0.01], [w - 0.52, y, 0.01], 0.09, c)
        }
        let roots = b.roots();
        for h in 0..b.cols * ROWS {
            let [x, y, _] = hole(h);
            let on = hover
                .or(bench.start)
                .is_some_and(|v| roots[strip(h)] == roots[strip(v)]);
            let c = if Some(h) == bench.start {
                0xffb82e
            } else if on {
                0x00c9ae
            } else {
                0xbac2c3
            };
            m.block(&mut f, [x - 0.32, y - 0.32, 0.], [0.64, 0.64, 0.01], c, c);
            m.block(
                &mut f,
                [x - 0.17, y - 0.17, 0.02],
                [0.34, 0.34, 0.01],
                0x26303a,
                0x374152,
            );
            if h % ROWS == 2 && (h / ROWS == 0 || (h / ROWS + 1) % 5 == 0) {
                for yy in [3.39, 15.61] {
                    m.text(
                        &mut f,
                        [x, yy, 0.],
                        (h / ROWS + 1).to_string(),
                        0.44,
                        0x536779,
                    )
                }
            }
            if h / ROWS == b.cols - 1 {
                let sym = if POS.contains(&(h % ROWS)) {
                    "+"
                } else if NEG.contains(&(h % ROWS)) {
                    "−"
                } else {
                    &label(h)[..1]
                };
                m.text(&mut f, [w - 0.36, y, 0.], sym, 0.49, 0x354555)
            }
        }
        m.module(&mut f, b);
        for (i, p) in b.pins.iter().enumerate() {
            if !p.is_empty() && !bench.models.get(i).is_some_and(Option::is_some) {
                m.component(
                    &mut f,
                    &parts(self.1.sheet())[i],
                    p,
                    self.1
                        .reading(i)
                        .and_then(|r| r.current)
                        .is_some_and(|v| v > 0.0001),
                )
            }
        }
        let mut layers = vec![f.into_geometry()];
        if bench.models.iter().any(Option::is_some) {
            layers.push(
                bench
                    .model_layer
                    .draw(r, bounds.size(), |f| m.models(bench, f, bounds.size())),
            );
        }
        let mut f = canvas::Frame::new(r, bounds.size());
        for (i, p) in b.pins.iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            let c = &parts(self.1.sheet())[i];
            if kind(c) == "LED"
                && bench.models.get(i).is_some_and(Option::is_some)
                && self
                    .1
                    .reading(i)
                    .and_then(|r| r.current)
                    .is_some_and(|v| v > 0.0001)
            {
                let [x, y, _] = center(p);
                m.dot(&mut f, [x, y, 2.5], 0.29, 0xffed9f);
            }
        }
        for (i, &lead) in b.leads.iter().enumerate() {
            let c = if lead.contains(&hover.unwrap_or(usize::MAX)) {
                0xff9036
            } else if lead.iter().any(|&h| strip(h) == 1) {
                0x2584e7
            } else if lead.iter().any(|&h| strip(h) < 3) {
                0xed4147
            } else {
                [0x08b691, 0xfca52a, 0x945de5, 0x009dbb][i % 4]
            };
            m.jumper(&mut f, lead, c)
        }
        for (i, p) in b.pins.iter().enumerate() {
            if !p.is_empty() {
                m.tag(
                    &mut f,
                    &parts(self.1.sheet())[i],
                    p,
                    scheme,
                    bench.models.get(i).and_then(|v| v.as_deref()),
                );
            }
        }
        for mark in probes::markers(self.1.sheet()) {
            if let Selection::Part(i) = mark.target.owner
                && let Some(&h) = b.pins.get(i).and_then(|p| p.get(mark.target.at as usize))
            {
                let color = if mark.quantity == probes::Quantity::Voltage {
                    0x0084bd
                } else {
                    0xe47915
                };
                let [x, y, _] = hole(h);
                m.line(&mut f, hole(h), [x - 0.65, y - 1., 1.], 0.13, color);
                m.dot(&mut f, [x - 0.65, y - 1., 1.], 0.52, color);
                m.text(
                    &mut f,
                    [x - 0.65, y - 1., 1.],
                    mark.quantity.symbol(),
                    0.62,
                    0xffffff,
                );
            }
        }
        if let Some(h) = hover {
            if let Some(a) = bench.start
                && a != h
            {
                m.jumper(&mut f, [a, h], 0xffae22)
            }
            let mut tip = label(h);
            if let Some(v) = b
                .contact(h)
                .and_then(|(i, j)| self.1.reading(i)?.pin_value(j, false))
            {
                tip += &format!("   {}", si(v, "V"))
            }
            for (i, p) in b.pins.iter().enumerate() {
                if let Some(j) = p.iter().position(|&k| k == h) {
                    tip += &format!("   {} · {}", name(&parts(self.1.sheet())[i]), j + 1)
                }
            }
            f.fill_rectangle(
                Point::new(8., 8.),
                Size::new(240., 27.),
                scheme.color("panel"),
            );
            f.fill_text(canvas::Text {
                content: tip,
                position: Point::new(16., 12.),
                size: 15.into(),
                color: scheme.color("text"),
                ..Default::default()
            });
        }
        layers.push(f.into_geometry());
        layers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn breadboard_trackpad_anchors_zoom_and_never_pans_schematic() {
        let mut a = example();
        let r = Rectangle::new(Point::new(220., 125.), Size::new(800., 600.));
        let after = |a: &App| Map::new(a.bench.as_ref().unwrap(), r);
        let original = a.viewport.center;
        let saved = a.doc.clone();
        let p = after(&a).p(hole(6));
        let _ = a.update(Msg::ScrollPad((33., -18.), Some(r)));
        let q = after(&a).p(hole(6));
        assert!(q.distance(p + Vector::new(33., -18.)) < 0.001);
        let z = after(&a).scale;
        let _ = a.update(Msg::Magnify(0.3, Point::new(q.x + r.x, q.y + r.y), Some(r)));
        assert!(after(&a).scale > z);
        assert!(after(&a).p(hole(6)).distance(q) < 0.001);
        assert_eq!(a.viewport.center, original);
        assert!(Arc::ptr_eq(&saved, &a.doc));
    }
    #[test]
    fn breadboard_clicks_follow_projection() {
        use canvas::Program;
        let a = example();
        let mut a = a;
        let mut b = a.bench.take().unwrap();
        let rect = Rectangle::with_size(Size::new(900., 620.));
        for yaw in [-0.6, 0.45, 0.25] {
            b.camera.adjust(yaw, -0.15, 1.03);
            let m = Map::new(&b, rect);
            for h in 0..b.board.cols * ROWS {
                assert_eq!(m.pick(b.board.cols, m.p(hole(h))), Some(h))
            }
        }
        b.camera = Camera::default();
        let m = Map::new(&b, rect);
        let mut click = |pos| {
            let (_, Some(Msg::Breadboard(op))) = Scene(&b, &a).update(
                &mut None,
                canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                rect,
                mouse::Cursor::Available(pos),
            ) else {
                panic!("click missed")
            };
            b.event(a.sheet(), op).unwrap();
        };
        click(m.p([-4., 1.5, 1.]));
        click(m.p(hole(3)));
        click(m.p(hole(8)));
        assert_eq!(b.board.rails[0], 33);
        assert_eq!(b.board.leads.last(), Some(&[3, 8]));
    }
}
