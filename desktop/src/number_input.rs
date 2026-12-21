// SPDX-License-Identifier: MIT
//! Units and bounds are declared by each numeric control, never inferred from
//! a text box's contents. Keep Iced's normal password-free editor for all
//! painting, focus, clipboard, ordinary keys, selection and touch behavior.
use crate::{Element, Msg, Theme};
use iced::{
    Event, Length, Padding, Pixels, Rectangle, Renderer, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, renderer,
        widget::{Operation, Tree, tree},
    },
    event, keyboard, mouse,
    widget::text_input,
};
use std::cell::RefCell;

#[derive(Clone, Copy)]
enum Notation {
    Plain,
    Localized,
    Integer,
    Si(Increment),
}
#[derive(Clone, Copy)]
enum Increment {
    Display,
    Physical,
    Precision,
}

#[derive(Clone, Copy)]
pub(crate) struct Step {
    ticks: i128,
    places: u32,
    range: Option<(f64, f64)>,
    notation: Notation,
    implicit_unit: f64,
}
impl Step {
    pub const MM: Self = Self::decimal(1, 1);
    pub const FINE_MM: Self = Self::decimal(1, 2);
    pub const TRACK_WIDTH: Self = Self::decimal(5, 2);
    pub const DEG: Self = Self::decimal(1, 0);

    pub const fn decimal(ticks: i128, places: u32) -> Self {
        Self {
            ticks,
            places,
            range: None,
            notation: Notation::Plain,
            implicit_unit: 1.,
        }
    }
    pub const fn localized(ticks: i128, places: u32) -> Self {
        let mut step = Self::decimal(ticks, places);
        step.notation = Notation::Localized;
        step
    }
    pub const fn integer(min: i128, max: i128) -> Self {
        let mut step = Self::decimal(1, 0).bounded(min as f64, max as f64);
        step.notation = Notation::Integer;
        step
    }
    /// Increment by the declared amount in the prefix currently displayed.
    pub const fn engineering(ticks: i128, places: u32) -> Self {
        let mut step = Self::decimal(ticks, places);
        step.notation = Notation::Si(Increment::Display);
        step
    }
    /// Use a base-unit increment even when a different SI prefix is displayed.
    pub const fn physical(ticks: i128, places: u32) -> Self {
        let mut step = Self::engineering(ticks, places);
        step.notation = Notation::Si(Increment::Physical);
        step
    }
    pub const fn precision() -> Self {
        let mut step = Self::engineering(1, 0);
        step.notation = Notation::Si(Increment::Precision);
        step
    }
    /// Apply a unit selector only to bare values; explicit SI suffixes win.
    pub const fn in_unit(mut self, factor: f64) -> Self {
        self.implicit_unit = factor;
        self
    }
    pub const fn bounded(mut self, min: f64, max: f64) -> Self {
        self.range = Some((min, max));
        self
    }
    fn accepts(self, n: f64) -> bool {
        n.is_finite() && self.range.is_none_or(|(min, max)| (min..=max).contains(&n))
    }

    /// Decimal arithmetic preserves typed digits and avoids machine-float tails.
    pub(crate) fn stepped(self, raw: &str, up: bool) -> Option<String> {
        let raw = raw.trim();
        if self.ticks <= 0 || self.places > 24 || raw.len() > 64 {
            return None;
        }
        if matches!(self.notation, Notation::Integer) {
            let n = raw.parse::<i128>().ok()?;
            let next = if up {
                n.checked_add(self.ticks)?
            } else {
                n.checked_sub(self.ticks)?
            };
            return (self.accepts(n as f64) && self.accepts(next as f64)).then(|| next.to_string());
        }
        if !self.implicit_unit.is_finite() || self.implicit_unit <= 0. {
            return None;
        }
        let (literal, suffix, exponent, multiplier) = match self.notation {
            Notation::Si(_) => match si_suffix(raw) {
                Some((literal, suffix, exponent)) => {
                    (literal, suffix, exponent, 10_f64.powi(exponent))
                }
                None => {
                    let exp = self.implicit_unit.log10().round() as i32;
                    if matches!(self.notation, Notation::Si(Increment::Physical))
                        && 10_f64.powi(exp) != self.implicit_unit
                    {
                        return None;
                    }
                    (raw, "", exp, self.implicit_unit)
                }
            },
            _ => (raw, "", 0, 1.),
        };
        let decimal_comma =
            matches!(self.notation, Notation::Si(_) | Notation::Localized) && literal.contains(',');
        let normalized = if decimal_comma {
            literal.replace(',', ".")
        } else {
            literal.to_owned()
        };
        if !self.accepts(normalized.parse::<f64>().ok()? * multiplier) {
            return None;
        }
        let (mantissa, scale) = decimal(&normalized)?;
        let increment_places = match self.notation {
            Notation::Si(Increment::Physical) => (self.places as i32).checked_add(exponent)?,
            Notation::Si(Increment::Precision) => scale as i32,
            _ => self.places as i32,
        };
        let places = scale.max(increment_places.max(0) as u32);
        let pow = |n| 10_i128.checked_pow(n);
        let origin = mantissa.checked_mul(pow(places - scale)?)?;
        let delta = self
            .ticks
            .checked_mul(pow((places as i32).checked_sub(increment_places)? as u32)?)?;
        let next = if up {
            origin.checked_add(delta)?
        } else {
            origin.checked_sub(delta)?
        };
        let place = pow(places)? as u128;
        let absolute = next.unsigned_abs();
        let sign = if next < 0 { "-" } else { "" };
        let sep = if decimal_comma { ',' } else { '.' };
        let result = if places == 0 {
            format!("{sign}{absolute}")
        } else {
            let f = absolute % place;
            format!(
                "{sign}{}{sep}{f:0width$}",
                absolute / place,
                width = places as usize
            )
        };
        let n = result.replace(',', ".").parse::<f64>().ok()? * multiplier;
        self.accepts(n).then(|| format!("{result}{suffix}"))
    }
}

/// Exactly the suffixes accepted by document::parse_si, including the
/// project's two Unicode micro spellings. Preserve any separator before it.
fn si_suffix(raw: &str) -> Option<(&str, &str, i32)> {
    let unit = raw.chars().last()?;
    let exp = match unit {
        'p' => -12,
        'n' => -9,
        'u' | 'µ' | 'μ' => -6,
        'm' => -3,
        'k' | 'K' => 3,
        'M' => 6,
        'G' => 9,
        _ => return None,
    };
    let literal = raw[..raw.len() - unit.len_utf8()].trim_end();
    Some((literal, &raw[literal.len()..], exp))
}

fn decimal(raw: &str) -> Option<(i128, u32)> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 64 {
        return None;
    }
    let (mantissa, e) = match raw.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (raw, 0),
    };
    let negative = mantissa.starts_with('-');
    let mantissa = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
    let (integral, fraction) = match mantissa.split_once('.') {
        Some((_, "")) => return None, // still typing a decimal
        Some(p) => p,
        None => (mantissa, ""),
    };
    if integral.is_empty() && fraction.is_empty() {
        return None;
    }
    if !integral
        .bytes()
        .chain(fraction.bytes())
        .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let signed = |s: &str| {
        if negative {
            format!("-{s}")
        } else {
            s.to_owned()
        }
    };
    let value = signed(&format!("{integral}{fraction}"))
        .parse::<i128>()
        .ok()?;
    let scale = (fraction.len() as i32).checked_sub(e)?;
    if !(-24..=24).contains(&scale) {
        return None;
    }
    if scale >= 0 {
        Some((value, scale as u32))
    } else {
        Some((
            value.checked_mul(10_i128.checked_pow(scale.unsigned_abs())?)?,
            0,
        ))
    }
}

#[derive(Clone)]
enum Edit {
    Change(String),
    Submit,
}
struct InputState {
    model: String,
    pending: RefCell<String>,
}
type Native<'a> = text_input::TextInput<'a, Edit, Theme, Renderer>;
type NativeState = text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

pub(crate) struct Input<'a> {
    control: Native<'a>,
    raw: String,
    step: Step,
    stepped_enabled: bool,
    on_change: Box<dyn Fn(String) -> Msg + 'a>,
    on_submit: Option<Msg>,
}
pub(crate) fn input<'a>(
    placeholder: &str,
    value: &str,
    step: Step,
    on_change: impl Fn(String) -> Msg + 'a,
) -> Input<'a> {
    Input {
        control: Native::new(placeholder, value).on_input(Edit::Change),
        raw: value.to_owned(),
        step,
        stepped_enabled: true,
        on_change: Box::new(on_change),
        on_submit: None,
    }
}
impl<'a> Input<'a> {
    pub fn steps_enabled(mut self, b: bool) -> Self {
        self.stepped_enabled = b;
        self
    }
    pub fn on_submit(mut self, msg: Msg) -> Self {
        self.control = self.control.on_submit(Edit::Submit);
        self.on_submit = Some(msg);
        self
    }
    pub fn id(mut self, id: text_input::Id) -> Self {
        self.control = self.control.id(id);
        self
    }
    pub fn size(mut self, n: impl Into<Pixels>) -> Self {
        self.control = self.control.size(n);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.control = self.control.width(width);
        self
    }
    pub fn padding(mut self, p: impl Into<Padding>) -> Self {
        self.control = self.control.padding(p);
        self
    }
    pub fn style(
        mut self,
        f: impl Fn(&Theme, text_input::Status) -> text_input::Style + 'a,
    ) -> Self {
        self.control = self.control.style(f);
        self
    }
    fn child(&self) -> &(dyn Widget<Edit, Theme, Renderer> + 'a) {
        &self.control
    }
}
impl<'a> From<Input<'a>> for Element<'a, Msg> {
    fn from(field: Input<'a>) -> Self {
        Element::new(field)
    }
}
impl Widget<Msg, Theme, Renderer> for Input<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<InputState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(InputState {
            model: self.raw.clone(),
            pending: RefCell::new(self.raw.clone()),
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.child())]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<InputState>();
        if state.model != self.raw {
            state.model.clone_from(&self.raw);
            state.pending.get_mut().clone_from(&self.raw);
        }
        tree.diff_children(&[self.child()]);
    }
    fn size(&self) -> Size<Length> {
        self.child().size()
    }
    fn layout(&self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.child().layout(&mut tree.children[0], r, limits)
    }
    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.child().operate(&mut tree.children[0], layout, r, op);
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        clip: &Rectangle,
    ) {
        self.child()
            .draw(&tree.children[0], r, theme, style, layout, cursor, clip)
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        clip: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.child()
            .mouse_interaction(&tree.children[0], layout, cursor, clip, r)
    }
    fn on_event(
        &mut self,
        tree: &mut Tree,
        e: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        cb: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        clip: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<InputState>();
        let child = &mut tree.children[0];
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = &e
            && modifiers.is_empty()
            && matches!(
                key.as_ref(),
                keyboard::Key::Named(
                    keyboard::key::Named::ArrowUp | keyboard::key::Named::ArrowDown
                )
            )
            && child.state.downcast_ref::<NativeState>().is_focused()
        {
            let up = matches!(
                key.as_ref(),
                keyboard::Key::Named(keyboard::key::Named::ArrowUp)
            );
            if self.stepped_enabled
                && let Some(next) = self.step.stepped(state.pending.get_mut(), up)
            {
                state.pending.get_mut().clone_from(&next);
                shell.publish((self.on_change)(next));
            }
            // An invalid/empty value is not overwritten, and the arrow must
            // not propagate to the board, graph or component picker.
            return event::Status::Captured;
        }
        let mut messages = Vec::new();
        let mut inner = Shell::new(&mut messages);
        let result = Widget::on_event(
            &mut self.control,
            child,
            e,
            layout,
            cursor,
            r,
            cb,
            &mut inner,
            clip,
        );
        shell.merge(inner, |m| match m {
            Edit::Change(v) => {
                state.pending.replace(v.clone());
                (self.on_change)(v)
            }
            Edit::Submit => self.on_submit.clone().expect("registered submit"),
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engineering_arrows_preserve_prefixes_locale_and_physical_bounds() {
        let precise = Step::precision();
        for (from, to) in [
            ("4.7k", "4.8k"),
            ("100n", "101n"),
            ("20m", "21m"),
            ("2,5 K", "2,6 K"),
            ("0.0000001", "0.0000002"),
            ("10u", "11u"),
            ("10µ", "11µ"),
            ("10μ", "11μ"),
            ("-40,5", "-40,4"),
        ] {
            assert_eq!(precise.stepped(from, true).as_deref(), Some(to), "{from}");
        }
        assert_eq!(
            Step::physical(1, 0).stepped("2k", true).as_deref(),
            Some("2.001k")
        );
        assert_eq!(
            Step::physical(1, 2).stepped("2m", true).as_deref(),
            Some("12m")
        );
        assert_eq!(
            Step::physical(1, 0)
                .in_unit(1000.)
                .stepped("2", true)
                .as_deref(),
            Some("2.001")
        );

        assert_eq!(
            Step::engineering(1, 0)
                .in_unit(1e3)
                .bounded(1., 3000.)
                .stepped("2", true)
                .as_deref(),
            Some("3")
        );
        assert_eq!(
            Step::engineering(1, 0)
                .in_unit(1e3)
                .bounded(1., 3000.)
                .stepped("3k", true),
            None
        );
        assert_eq!(
            Step::engineering(1, 0)
                .in_unit(1e3)
                .bounded(1., 3000.)
                .stepped("2k", true)
                .as_deref(),
            Some("3k")
        );
        assert_eq!(
            Step::integer(2, 32).stepped("31", true).as_deref(),
            Some("32")
        );
        assert_eq!(Step::integer(2, 32).stepped("2.5", true), None);
        assert_eq!(Step::integer(2, 32).stepped("2", false), None);
        assert_eq!(
            Step::localized(1, 0).stepped("90,5", true).as_deref(),
            Some("91,5")
        );
        assert_eq!(Step::localized(1, 0).stepped("5k", true), None);
        for bad in ["4.", "20ms", "-", "3,,0", "NaN", "-", "1e", "µ"] {
            assert_eq!(precise.stepped(bad, true), None, "{bad}");
        }
    }
    #[test]
    fn pcb31_decimal_arrow_steps_keep_precision_and_never_repair_invalid() {
        assert_eq!(
            Step::TRACK_WIDTH.stepped("0.254", true).as_deref(),
            Some("0.304")
        );
        assert_eq!(
            Step::TRACK_WIDTH.stepped("0.304", false).as_deref(),
            Some("0.254")
        );
        assert_eq!(
            Step::MM.stepped("3.20e-2", false).as_deref(),
            Some("-0.0680")
        );
        assert_eq!(Step::DEG.stepped("-0.125", true).as_deref(), Some("0.875"));
        let bounded = Step::MM.bounded(2.4, 10_000.);
        for bad in [
            "",
            "-",
            ".",
            "2.",
            "0",
            "-1",
            "2.3",
            "inf",
            "1e",
            "banana",
            "1e40",
            "1e-30",
            "0.123456789012345678901234567",
        ] {
            assert_eq!(bounded.stepped(bad, true), None, "{bad}");
        }
        assert_eq!(bounded.stepped("2.4", false), None);
        assert_eq!(bounded.stepped("10000", true), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pcb31_real_iced_arrows_require_focus_and_capture_empty_input_without_guessing() {
        use iced::{
            Font, Point,
            keyboard::{
                Key,
                key::{Named, NativeCode, Physical},
            },
            widget::{column, container},
        };
        use iced_core::widget::{Id, Operation};
        use iced_runtime::user_interface::{Cache, UserInterface};
        struct Find(&'static str, Option<Rectangle>);
        impl Operation for Find {
            fn container(
                &mut self,
                id: Option<&Id>,
                b: Rectangle,
                kids: &mut dyn FnMut(&mut dyn Operation),
            ) {
                if id == Some(&Id::new(self.0)) {
                    self.1 = Some(b);
                }
                kids(self);
            }
        }
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            Pixels(14.),
        ));
        let content = column![
            container(input("width", "0.254", Step::TRACK_WIDTH, Msg::Filter))
                .id(container::Id::new("numeric")),
            container(input("width", "", Step::MM, Msg::Filter))
                .id(container::Id::new("empty-numeric")),
            container(text_input::TextInput::new("name", "C1").on_input(Msg::Filter))
                .id(container::Id::new("plain-name")),
        ];
        let mut ui = UserInterface::build(content, Size::new(300., 200.), Cache::new(), &mut r);
        let key = |k| {
            let key = Key::Named(k);
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: None,
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            })
        };
        let send = |ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
                    r: &mut Renderer,
                    es: &[Event],
                    p: Point| {
            let mut m = Vec::new();
            let (_, status) = ui.update(
                es,
                mouse::Cursor::Available(p),
                r,
                &mut iced_core::clipboard::Null,
                &mut m,
            );
            (status, m)
        };
        let (_, unfocused) = send(
            &mut ui,
            &mut r,
            &[key(Named::ArrowUp)],
            Point::new(150., 135.),
        );
        assert!(unfocused.is_empty());
        let focus = |id, ui: &mut UserInterface<'_, Msg, Theme, Renderer>, r: &mut Renderer| {
            let mut found = Find(id, None);
            ui.operate(r, &mut found);
            let at = found.1.unwrap().center();
            let _ = send(
                ui,
                r,
                &[
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ],
                at,
            );
        };
        focus("numeric", &mut ui, &mut r);
        // Repeat in a single Iced update as well as after moving the pointer.
        let (status, m) = send(
            &mut ui,
            &mut r,
            &[
                key(Named::ArrowUp),
                key(Named::ArrowUp),
                key(Named::ArrowDown),
            ],
            Point::new(150., 135.),
        );
        assert!(status.iter().all(|s| *s == event::Status::Captured));
        let values = m
            .into_iter()
            .map(|m| match m {
                Msg::Filter(s) => s,
                _ => panic!("{m:?}"),
            })
            .collect::<Vec<_>>();
        assert_eq!(values, ["0.304", "0.354", "0.304"]);
        focus("empty-numeric", &mut ui, &mut r);
        let (status, m) = send(
            &mut ui,
            &mut r,
            &[key(Named::ArrowUp)],
            Point::new(150., 135.),
        );
        assert_eq!(status, [event::Status::Captured]);
        assert!(m.is_empty());
        focus("plain-name", &mut ui, &mut r);
        let (_, m) = send(
            &mut ui,
            &mut r,
            &[key(Named::ArrowUp)],
            Point::new(150., 135.),
        );
        assert!(m.is_empty());
    }
}
