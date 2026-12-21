//! Keyboard navigation for the modal component list.
use crate::{Msg, keyboard, window};
use iced::widget::{scrollable, text_input};

pub(crate) const SEARCH_ID: &str = "parts-filter";
pub(crate) const LIST_ID: &str = "parts-list";
pub(crate) const ROW_GAP: f32 = 2.;
pub(crate) const TEXT_LINE: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Previous,
    Next,
    First,
    Last,
    PageUp,
    PageDown,
    Tab,
    Accept,
    Cancel,
}

pub(crate) fn shortcut(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    captured: bool,
) -> Option<Key> {
    use keyboard::{Key::Named, key::Named as N};
    // Preserve normal defaults for Enter and Escape. Iced's editable search
    // already emits its submit; captured Escape only unfocuses the field.
    if matches!(key, Named(N::Enter)) && !captured {
        return Some(Key::Accept);
    }
    if matches!(key, Named(N::Escape)) && captured {
        return Some(Key::Cancel);
    }
    if captured || modifiers.command() || modifiers.control() || modifiers.alt() {
        return None;
    }
    if modifiers.shift() && !matches!(key, Named(N::Tab)) {
        return None;
    }
    match key {
        Named(N::ArrowUp) => Some(Key::Previous),
        Named(N::ArrowDown) => Some(Key::Next),
        Named(N::Home) => Some(Key::First),
        Named(N::End) => Some(Key::Last),
        Named(N::PageUp) => Some(Key::PageUp),
        Named(N::PageDown) => Some(Key::PageDown),
        Named(N::Tab) => Some(Key::Tab),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Catalog(&'static str),
    External(usize),
}

#[derive(Clone, Copy)]
pub(super) struct Row<'a> {
    pub label: &'a str,
    pub item: Item,
    pub top: f32,
    pub height: f32,
}
impl Row<'_> {
    fn bottom(self) -> f32 {
        self.top + self.height
    }
}
pub(super) fn rows<'a>(
    items: impl Iterator<Item = (&'a str, Item)>,
) -> impl Iterator<Item = Row<'a>> {
    let mut top = 0.;
    items.map(move |(label, item)| {
        let height = TEXT_LINE * label.lines().count().max(1) as f32 + 12.;
        let row = Row {
            label,
            item,
            height,
            top,
        };
        top += height + ROW_GAP;
        row
    })
}

pub(super) struct State {
    viewport: f32,
    offset: f32,
    list_focus: bool,
}
impl Default for State {
    fn default() -> Self {
        // The dialog's initial scroll viewport. Layout reports its actual
        // height on the first draw when it is scrollable.
        Self {
            viewport: 262.,
            offset: 0.,
            list_focus: false,
        }
    }
}
impl State {
    pub fn viewport(&mut self, viewport: scrollable::Viewport) {
        self.viewport = viewport.bounds().height;
        self.offset = viewport.absolute_offset().y;
    }
    pub fn select(&self, rows: &[Row<'_>], selected: Option<Item>, key: Key) -> Option<usize> {
        let last = rows.len().checked_sub(1)?;
        let Some(current) = rows.iter().position(|row| Some(row.item) == selected) else {
            return Some(if matches!(key, Key::Last | Key::PageUp | Key::Previous) {
                last
            } else {
                0
            });
        };
        let current_row = rows[current];
        let page = (self.viewport - current_row.height).max(current_row.height);
        Some(match key {
            Key::Previous => current.saturating_sub(1),
            Key::Next => (current + 1).min(last),
            Key::First => 0,
            Key::Last => last,
            Key::PageUp => {
                let limit = (current_row.top - page).max(0.);
                rows[..current]
                    .iter()
                    .position(|row| row.top >= limit)
                    .unwrap_or(current.saturating_sub(1))
            }
            Key::PageDown => {
                let limit = current_row.bottom() + page;
                rows.iter()
                    .rposition(|row| row.bottom() <= limit)
                    .unwrap_or(current + 1)
                    .max((current + 1).min(last))
                    .min(last)
            }
            _ => current,
        })
    }
    fn visible_offset(&self, top: f32, height: f32) -> f32 {
        let bottom = top + height;
        if top < self.offset || height > self.viewport {
            top
        } else if bottom > self.offset + self.viewport {
            bottom - self.viewport
        } else {
            self.offset
        }
    }
    pub fn reveal(&mut self, top: f32, height: f32) -> iced::Task<Msg> {
        if self.viewport <= 0. {
            return iced::Task::none();
        }
        let offset = self.visible_offset(top, height);
        if (offset - self.offset).abs() < f32::EPSILON {
            return iced::Task::none();
        }
        self.offset = offset;
        scrollable::scroll_to(
            scrollable::Id::new(LIST_ID),
            scrollable::AbsoluteOffset { x: 0., y: offset },
        )
    }
    pub fn reset_query(&mut self) -> iced::Task<Msg> {
        self.list_focus = false;
        self.offset = 0.;
        scrollable::scroll_to(
            scrollable::Id::new(LIST_ID),
            scrollable::AbsoluteOffset::default(),
        )
    }
    pub fn tab(&mut self) -> iced::Task<Msg> {
        self.list_focus = !self.list_focus;
        // The list selection is managed by this dialog, not an Iced editable
        // widget. Focusing its ID leaves the search field unfocused so that
        // Home/End are list-navigation keys instead of caret movements.
        text_input::focus(text_input::Id::new(if self.list_focus {
            LIST_ID
        } else {
            SEARCH_ID
        }))
    }
    pub fn on_row_press(&mut self) {
        self.list_focus = true;
    }
    pub fn list_focused(&self) -> bool {
        self.list_focus
    }
}

pub(crate) fn message(
    event: &iced::Event,
    status: iced::event::Status,
    id: window::Id,
) -> Option<Msg> {
    if let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
        shortcut(key, *modifiers, status == iced::event::Status::Captured)
            .map(|key| Msg::PickerKey(id, key))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_keyboard_respects_search_commands_and_submits_only_once() {
        use keyboard::{Key::Named, key::Named as N};
        let plain = keyboard::Modifiers::empty();
        assert_eq!(
            shortcut(&Named(N::ArrowDown), plain, false),
            Some(Key::Next)
        );
        assert_eq!(
            shortcut(&Named(N::ArrowUp), plain, false),
            Some(Key::Previous)
        );
        assert_eq!(shortcut(&Named(N::ArrowLeft), plain, false), None);
        assert_eq!(shortcut(&Named(N::Home), plain, true), None);
        assert_eq!(shortcut(&Named(N::Home), plain, false), Some(Key::First));
        assert_eq!(
            shortcut(&Named(N::Tab), keyboard::Modifiers::SHIFT, false),
            Some(Key::Tab)
        );
        assert_eq!(
            shortcut(&Named(N::ArrowDown), keyboard::Modifiers::CTRL, false),
            None
        );
        assert_eq!(shortcut(&Named(N::Enter), plain, true), None);
        assert_eq!(shortcut(&Named(N::Enter), plain, false), Some(Key::Accept));
        assert_eq!(shortcut(&Named(N::Escape), plain, true), Some(Key::Cancel));
    }
    #[test]
    fn picker_navigation_clamps_skips_hidden_rows_and_reveals_the_selected_row() {
        let rows = rows(
            [
                ("Resistance", Item::Catalog("R")),
                ("Two-line\nswitch", Item::Catalog("DPDT")),
                ("LED", Item::Catalog("LED")),
            ]
            .into_iter(),
        )
        .collect::<Vec<_>>();
        let viewport = State {
            viewport: 46.,
            ..State::default()
        };
        assert_eq!(rows[1].top, rows[0].bottom() + ROW_GAP);
        assert_eq!(rows[2].top, rows[1].bottom() + ROW_GAP);
        assert_eq!(
            viewport.select(&rows, Some(Item::Catalog("R")), Key::Previous),
            Some(0)
        );
        assert_eq!(
            viewport.select(&rows, Some(Item::Catalog("R")), Key::Next),
            Some(1)
        );
        assert_eq!(
            viewport.select(&rows, Some(Item::Catalog("DPDT")), Key::Last),
            Some(2)
        );
        assert_eq!(
            viewport.select(&rows, Some(Item::Catalog("LED")), Key::Next),
            Some(2)
        );
        assert_eq!(viewport.select(&[], None, Key::Next), None);
        assert_eq!(viewport.visible_offset(rows[0].top, rows[0].height), 0.);
        assert_eq!(
            viewport.visible_offset(rows[1].top, rows[1].height),
            rows[1].bottom() - viewport.viewport
        );
        let bottom = State {
            offset: viewport.visible_offset(rows[2].top, rows[2].height),
            ..viewport
        };
        assert_eq!(bottom.visible_offset(rows[0].top, rows[0].height), 0.);
    }
}
