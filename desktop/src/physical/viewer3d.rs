//! Native, read-only PCB assembly viewer. No CAD executable or Qt runtime.
mod fold;
mod raster;
mod scene;
use super::{Event, Msg};
use iced::{
    Alignment, Border, Color, Element,
    Length::Fill,
    Point, Rectangle, Renderer, Theme, mouse,
    widget::{
        button,
        canvas::{self, Cache},
        column, container, horizontal_space, image, row, text,
    },
    window,
};
pub(crate) use raster::cover;
pub(crate) use scene::{Tri, model_triangles};
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Orbit(f64, f64),
    Zoom(f64, [f64; 2]),
    Front,
    Back,
    Fit,
    ToggleFold,
    Layer(Option<usize>),
}
#[derive(Clone, Copy, Debug)]
struct Camera {
    yaw: f64,
    pitch: f64,
    zoom: f64,
    pan: [f64; 2],
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: -25.,
            pitch: 39.,
            zoom: 1.,
            pan: [0.; 2],
        }
    }
}
impl Camera {
    fn apply(&mut self, action: Action) {
        match action {
            Action::Fit => *self = Self::default(),
            Action::Front | Action::Back => {
                *self = Self {
                    yaw: 0.,
                    pitch: if matches!(action, Action::Back) {
                        163.
                    } else {
                        17.
                    },
                    ..Self::default()
                }
            }
            Action::Orbit(x, y) if x.is_finite() && y.is_finite() => {
                self.yaw = (self.yaw + x).rem_euclid(360.);
                self.pitch = (self.pitch + y).clamp(1., 179.);
            }
            Action::Zoom(f, p) if f.is_finite() && f > 0. && p.iter().all(|v| v.is_finite()) => {
                let zoom = (self.zoom * f).clamp(0.35, 8.);
                let ratio = zoom / self.zoom;
                self.pan = std::array::from_fn(|i| p[i] + (self.pan[i] - p[i]) * ratio);
                self.zoom = zoom;
            }
            _ => (),
        }
    }
}
pub struct Viewer {
    scene: scene::Scene,
    isolated: Option<(usize, scene::Scene)>,
    layer_error: Option<String>,
    cam: Camera,
    coupon: bool,
    cache: Cache,
    drawn_background: std::cell::Cell<Color>,
}
impl Viewer {
    pub fn new(board: &Value, focus: Option<usize>) -> Result<Self, String> {
        let scene = scene::Scene::build(board, focus)?;
        let mut cam = Camera::default();
        if focus.is_some_and(|ix| board["footprints"][ix]["side"] == "B.Cu") {
            cam.apply(Action::Back);
        }
        Ok(Self {
            scene,
            isolated: None,
            layer_error: None,
            cam,
            coupon: focus.is_some(),
            cache: Cache::new(),
            drawn_background: std::cell::Cell::new(Color::TRANSPARENT),
        })
    }
    pub fn refresh(&mut self, board: &Value, focus: Option<usize>) -> Result<(), String> {
        let mut scene = scene::Scene::build(board, focus)?;
        scene.show_folded = self.scene.folded.is_none() || self.scene.show_folded;
        self.isolated = self
            .isolated
            .as_ref()
            .and_then(|(old, _)| {
                let name = &self.scene.copper[*old].name;
                scene.copper.iter().position(|l| &l.name == name)
            })
            .map(|i| scene.isolate(i).map(|foil| (i, foil)))
            .transpose()?;
        self.layer_error = None;
        self.scene = scene;
        self.coupon = focus.is_some();
        self.cache.clear();
        Ok(())
    }
    fn displayed(&self) -> &scene::Scene {
        self.isolated.as_ref().map_or(&self.scene, |(_, s)| s)
    }
    pub fn update(&mut self, a: Action) {
        if matches!(a, Action::ToggleFold) && self.scene.folded.is_some() {
            self.scene.show_folded = !self.scene.show_folded;
            self.cam.pan = [0.; 2];
            self.cam.zoom = 1.;
        }
        if let Action::Layer(selection) = a {
            self.layer_error = None;
            self.isolated = match selection
                .map(|i| self.scene.isolate(i).map(|s| (i, s)))
                .transpose()
            {
                Ok(view) => view,
                Err(e) => {
                    self.layer_error = Some(e);
                    None
                }
            };
        }
        self.cam.apply(a);
        self.cache.clear();
    }
    pub fn view(&self, en: bool) -> Element<'_, Msg> {
        self.view_in(en, Target::Inline)
    }
    pub(crate) fn view_for_window(&self, en: bool, id: window::Id) -> Element<'_, Msg> {
        self.view_in(en, Target::Assembly(id))
    }
    pub(super) fn view_for_model(&self, en: bool, id: window::Id) -> Element<'_, Msg> {
        self.view_in(en, Target::Model(id))
    }
    fn view_in(&self, en: bool, target: Target) -> Element<'_, Msg> {
        let id = if let Target::Assembly(id) = target {
            Some(id)
        } else {
            None
        };
        let tr = |english, spanish| if en { english } else { spanish };
        let front = control(
            "pcb-3d-front",
            tr("Front", "Frente"),
            camera_message(target, Action::Front),
        );
        let back = control(
            "pcb-3d-back",
            tr("Back", "Reverso"),
            camera_message(target, Action::Back),
        );
        let viewport = container(
            canvas::Canvas::new(Draw(self, target))
                .width(Fill)
                .height(Fill),
        )
        .id(container::Id::new("pcb-3d-viewport"))
        .width(Fill)
        .height(Fill);
        let s = &self.scene;
        let omission = if s.skipped > 0 {
            Some(format!(
                "{}: {} · {}",
                tr("Models omitted", "Modelos omitidos"),
                s.skipped,
                s.reports.join("; ")
            ))
        } else if s.missing > 0 {
            Some(format!(
                "{}: {} · {}: {}",
                tr("STEP models", "Modelos STEP"),
                s.fitted,
                tr("Without STEP", "Sin STEP"),
                s.missing
            ))
        } else {
            None
        };
        let mut col = if self.coupon {
            // The Qt model editor places its angle presets below the sample.
            column![viewport, row![front, back].spacing(6)]
        } else {
            let [x, y, u, v] = s.rect;
            let dimensions = format!("{} × {} mm", mm_caption(u - x), mm_caption(v - y));
            let assembly = tr("Assembly", "Montaje");
            let options: Vec<&str> = std::iter::once(assembly)
                .chain(s.copper.iter().map(|l| l.name.as_str()))
                .collect();
            let selected = self
                .isolated
                .as_ref()
                .map_or(assembly, |(i, _)| s.copper[*i].name.as_str());
            let layer = iced::widget::pick_list(options, Some(selected), move |name| {
                camera_message(
                    target,
                    Action::Layer(s.copper.iter().position(|l| l.name == name)),
                )
            })
            .text_size(12);
            let mut header = row![
                front,
                back,
                control(
                    "pcb-3d-reset",
                    tr("Reset view", "Restablecer vista"),
                    camera_message(target, Action::Fit)
                ),
                layer,
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            if s.folded.is_some() && self.isolated.is_none() {
                header = header.push(control(
                    "pcb-3d-fold",
                    if s.show_folded {
                        tr("Flatten", "Aplanar")
                    } else {
                        tr("Fold", "Doblar")
                    },
                    camera_message(target, Action::ToggleFold),
                ));
            }
            let header = header.push(horizontal_space()).push(
                container(text(dimensions).size(12)).id(container::Id::new("pcb-3d-dimensions")),
            );
            let close = control(
                "pcb-3d-close",
                tr("Close", "Cerrar"),
                id.map_or(Msg::Physical(Event::Close3d), Msg::WindowClose),
            );
            let status = self
                .layer_error
                .as_ref()
                .or(s.copper_error.as_ref())
                .map(|e| {
                    format!(
                        "{}: {e}",
                        tr("Copper preview unavailable", "Vista de cobre no disponible")
                    )
                })
                .unwrap_or_default();
            let mut footer = row![text(status).size(12), horizontal_space()]
                .spacing(6)
                .align_y(Alignment::Center);
            if let Some(id) = id {
                footer = footer.push(control(
                    "pcb-3d-refresh",
                    tr("Refresh board", "Actualizar placa"),
                    Msg::Pcb3dRefresh(id),
                ));
            }
            let footer = footer.push(close);
            column![
                header,
                viewport,
                container(text(tr(
                    "Trackpad: two fingers to orbit, pinch to zoom · Mouse: drag to orbit, wheel to zoom",
                    "Trackpad: dos dedos para girar, pellizco para zoom · Ratón: arrastre para girar, rueda para zoom",
                )).size(12).line_height(iced::widget::text::LineHeight::Absolute(iced::Pixels(15.))))
                .id(container::Id::new("pcb-3d-instructions")),
                footer,
            ]
        };
        if let Some(e) = &s.bend_error {
            col = col.push(text(e).size(13));
        }
        if let Some(message) = omission {
            col = col.push(text(message).size(12));
        }
        if s.missing_fonts != 0 {
            col = col.push(
                text(format!(
                    "{}: {}",
                    tr(
                        "Missing font, using NormStroke",
                        "Fuente no instalada, se usa NormStroke"
                    ),
                    s.missing_fonts
                ))
                .size(12),
            );
        }
        if s.replaced_glyphs != 0 {
            col = col.push(
                text(format!(
                    "{}: {}",
                    tr(
                        "Labels with characters shown as □",
                        "Rótulos con caracteres mostrados como □"
                    ),
                    s.replaced_glyphs
                ))
                .size(12),
            );
        }
        if s.text_omitted > 0 {
            col = col.push(
                text(format!(
                    "{}: {}",
                    tr(
                        "Silkscreen labels omitted",
                        "Rótulos de serigrafía omitidos"
                    ),
                    s.text_omitted
                ))
                .size(12),
            );
        }
        container(
            col.spacing(6)
                .padding(if self.coupon { 0 } else { 11 })
                .width(Fill)
                .height(Fill),
        )
        .width(Fill)
        .height(Fill)
        .style(|theme: &Theme| {
            container::Style::default()
                .background(theme.palette().background)
                .color(theme.palette().text)
        })
        .into()
    }
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn test_camera(&self) -> [f64; 5] {
        [
            self.cam.yaw,
            self.cam.pitch,
            self.cam.zoom,
            self.cam.pan[0],
            self.cam.pan[1],
        ]
    }
    #[cfg(test)]
    pub(crate) fn frame_rgba(&self, w: usize, h: usize) -> Vec<u8> {
        raster::pixels(self.displayed(), &self.cam, w, h, 1., [24, 27, 30, 255])
    }
}
#[derive(Clone, Copy)]
enum Target {
    Inline,
    Assembly(window::Id),
    Model(window::Id),
}
fn camera_message(target: Target, action: Action) -> Msg {
    match target {
        Target::Assembly(id) => Msg::Pcb3d(id, action),
        Target::Model(id) => Msg::PcbModelCamera(id, action),
        Target::Inline => Msg::Physical(Event::View3d(action)),
    }
}
fn mm_caption(mm: f64) -> String {
    format!("{mm:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

/// Like the legacy controls, every action looks like a button before hover.
fn control(id: &'static str, label: &'static str, message: Msg) -> Element<'static, Msg> {
    container(
        button(text(label).size(12))
            .height(27)
            .padding([4, 9])
            .on_press(message)
            .style(|theme: &Theme, status| {
                let palette = theme.palette();
                let bg = palette.background;
                let fg = palette.text;
                let light = bg.r * 0.2126 + bg.g * 0.7152 + bg.b * 0.0722 > 0.5;
                let tint = |t| {
                    Color::from_rgb(
                        bg.r + (fg.r - bg.r) * t,
                        bg.g + (fg.g - bg.g) * t,
                        bg.b + (fg.b - bg.b) * t,
                    )
                };
                let weight = match status {
                    button::Status::Active if light => 0.015,
                    button::Status::Active => 0.075,
                    button::Status::Hovered if light => 0.06,
                    button::Status::Hovered => 0.13,
                    button::Status::Pressed => 0.19,
                    _ => 0.075,
                };
                button::Style {
                    background: Some(tint(weight).into()),
                    text_color: fg,
                    border: Border {
                        color: tint(if light { 0.33 } else { 0.16 }),
                        width: 1.,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }
            }),
    )
    .id(container::Id::new(id))
    .into()
}
#[derive(Default)]
struct Drag {
    last: Option<Point>,
    focus: Option<bool>,
}
struct Draw<'a>(&'a Viewer, Target);
impl canvas::Program<Msg> for Draw<'_> {
    type State = Drag;
    fn update(
        &self,
        s: &mut Drag,
        e: canvas::Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> (canvas::event::Status, Option<Msg>) {
        use canvas::event::Status::*;
        use mouse::Event::*;
        let emit = |action| (Captured, Some(camera_message(self.1, action)));
        if let canvas::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key,
            modified_key,
            modifiers,
            ..
        }) = &e
        {
            use iced::keyboard::{Key, key::Named};
            if matches!(key, Key::Named(Named::Tab)) {
                s.focus = Some(false);
            }
            if !s.focus.unwrap_or(!self.0.coupon)
                || modifiers.command()
                || modifiers.control()
                || modifiers.alt()
                || modifiers.logo()
            {
                return (Ignored, None);
            }
            let a = match modified_key.as_ref() {
                Key::Named(Named::ArrowLeft) => Action::Orbit(-7., 0.),
                Key::Named(Named::ArrowRight) => Action::Orbit(7., 0.),
                Key::Named(Named::ArrowUp) => Action::Orbit(0., -7.),
                Key::Named(Named::ArrowDown) => Action::Orbit(0., 7.),
                Key::Character("+" | "=") => Action::Zoom(1.15, [0.; 2]),
                Key::Character("-") => Action::Zoom(1. / 1.15, [0.; 2]),
                Key::Character("0") => Action::Fit,
                _ => return (Ignored, None),
            };
            return emit(a);
        }
        let canvas::Event::Mouse(e) = e else {
            return (Ignored, None);
        };
        if matches!(e, ButtonPressed(_)) {
            s.focus = Some(c.is_over(b));
        }
        if matches!(e, ButtonReleased(mouse::Button::Left)) && s.last.take().is_some() {
            return (Captured, None);
        }
        if let CursorMoved { position } = e
            && let Some(last) = &mut s.last
        {
            let delta = position - *last;
            *last = position;
            return emit(Action::Orbit(
                f64::from(delta.x) * 0.55,
                f64::from(delta.y) * 0.55,
            ));
        }
        let Some(p) = c.position_in(b) else {
            return (Ignored, None);
        };
        let a = match e {
            ButtonPressed(mouse::Button::Left) => {
                s.last = c.position();
                return (Captured, None);
            }
            WheelScrolled {
                delta: mouse::ScrollDelta::Lines { y, .. },
            } => Action::Zoom(
                1.15f64.powf(f64::from(y)),
                [
                    f64::from(p.x - b.width / 2.),
                    f64::from(p.y - b.height / 2.),
                ],
            ),
            WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x, y },
            } => Action::Orbit(f64::from(x) * 0.55, f64::from(y) * 0.55),
            _ => return (Ignored, None),
        };
        emit(a)
    }
    fn mouse_interaction(
        &self,
        state: &Drag,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.last.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Drag,
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        #[cfg(target_os = "macos")]
        match self.1 {
            Target::Assembly(id) => crate::mac::pcb3d_window_canvas(id, b),
            Target::Model(id) => crate::mac::pcb_model_window_canvas(id, b),
            Target::Inline => crate::mac::pcb3d_canvas(b),
        }
        if b.width < 1. || b.height < 1. {
            return vec![];
        }
        let background = theme.palette().background;
        if self.0.drawn_background.replace(background) != background {
            self.0.cache.clear();
        }
        let geometry = self.0.cache.draw(renderer, b.size(), |frame| {
            let ratio = (1536. / f64::from(b.width.max(b.height))).min(1.5);
            let (w, h) = (
                (f64::from(b.width) * ratio).round().max(1.) as usize,
                (f64::from(b.height) * ratio).round().max(1.) as usize,
            );
            let pixels = raster::pixels(
                self.0.displayed(),
                &self.0.cam,
                w,
                h,
                ratio,
                background.into_rgba8(),
            );
            let img = image::Handle::from_rgba(w as u32, h as u32, pixels);
            frame.draw_image(Rectangle::new(Point::ORIGIN, b.size()), &img);
        });
        vec![geometry]
    }
}
#[cfg(test)]
mod tests;
