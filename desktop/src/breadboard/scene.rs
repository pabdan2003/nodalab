// SPDX-License-Identifier: MIT
use super::*;
use iced::{
    Size, Vector,
    alignment::{Horizontal, Vertical},
};
pub(super) struct Scene<'a>(pub &'a Bench, pub &'a [Value]);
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
impl Map {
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
    fn jumper(&self, f: &mut canvas::Frame, [a, b]: Lead, color: u32) {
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
        let mut at = self.p([m, y, 1.]);
        at.y -= self.scale
            * if kind(c) == "LED" || kind(c) == "C" {
                1.85
            } else {
                1.15
            };
        let size = (self.scale * 0.58).clamp(9., 18.);
        let width = (name(c).chars().count() as f32 * 0.65 + 0.65) * size;
        f.fill_rectangle(
            at - Vector::new(width / 2., size * 0.66),
            Size::new(width, size * 1.32),
            rgb(0x213349),
        );
        f.fill_text(canvas::Text {
            content: name(c).into(),
            position: at,
            color: WHITE,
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
        let canvas::Event::Mouse(e) = event else {
            return (Ignored, None);
        };
        if matches!(e, ButtonReleased(_) | CursorLeft) {
            *drag = None
        }
        let Some(pos) = cursor.position_in(r) else {
            return (Ignored, None);
        };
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
            WheelScrolled { delta } => {
                let d = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 40.,
                };
                Action::Camera(0., 0., 1.15f32.powf(d))
            }
            ButtonPressed(b @ (Button::Left | Button::Right)) => {
                match map.pick(self.0.board.cols, pos) {
                    Some(h) if b == Button::Left => Action::Hit(h),
                    Some(h) => Action::Remove(h),
                    None => {
                        *drag = Some((pos, b == Button::Right));
                        return (Captured, None);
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
        let bench = self.0;
        let b = &bench.board;
        let mut f = canvas::Frame::new(r, bounds.size());
        f.translate(Vector::new(
            bounds.x.round() - bounds.x,
            bounds.y.round() - bounds.y,
        ));
        f.fill_rectangle(Point::ORIGIN, bounds.size(), rgb(0x101c2c));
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
            if !p.is_empty() {
                m.component(
                    &mut f,
                    &self.1[i],
                    p,
                    bench
                        .solution
                        .as_ref()
                        .and_then(|s| s.currents[i])
                        .is_some_and(|v| v > 0.0001),
                )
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
        if let Some(h) = hover {
            if let Some(a) = bench.start
                && a != h
            {
                m.jumper(&mut f, [a, h], 0xffae22)
            }
            let mut tip = label(h);
            if let Some(v) = bench.solution.as_ref().and_then(|s| s.volts[strip(h)]) {
                tip += &format!("   {}", si(v, "V"))
            }
            for (i, p) in b.pins.iter().enumerate() {
                if let Some(j) = p.iter().position(|&k| k == h) {
                    tip += &format!("   {} · {}", name(&self.1[i]), j + 1)
                }
            }
            f.fill_rectangle(Point::new(8., 8.), Size::new(240., 27.), rgb(0x203850));
            f.fill_text(canvas::Text {
                content: tip,
                position: Point::new(16., 12.),
                size: 15.into(),
                color: WHITE,
                ..Default::default()
            });
        }
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            let (_, Some(Msg::Breadboard(op))) = Scene(&b, parts(a.sheet())).update(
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
