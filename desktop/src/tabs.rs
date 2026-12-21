use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub enum Action {
    Press(usize),
    Enter(usize),
    Release,
    Close(usize),
}

#[derive(Default)]
pub struct Tabs {
    clicked: Option<(usize, Instant)>,
    drag: Option<(usize, bool)>,
    viewports: Vec<Option<Viewport>>,
}

fn index_after_move(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

impl App {
    pub(super) fn sheet_count(&self) -> usize {
        list(&self.doc, "sheets").len().max(1)
    }

    pub(super) fn sheet_label(&self, i: usize) -> String {
        let name = string(sheet(&self.doc, i), "name");
        if name.is_empty() {
            format!("{} {}", self.tr("Sheet", "Hoja"), i + 1)
        } else {
            name.to_owned()
        }
    }

    pub(super) fn next_sheet_name(&self) -> String {
        let count = self.sheet_count();
        let prefix = self.tr("Sheet", "Hoja");
        let names: Vec<_> = (0..count).map(|i| self.sheet_label(i)).collect();
        (count + 1..)
            .map(|i| format!("{prefix} {i}"))
            .find(|name| !names.contains(name))
            .unwrap()
    }

    pub(super) fn remember_sheet_view(&mut self) {
        let count = self.sheet_count();
        self.tabs.viewports.resize(count, None);
        self.tabs.viewports[self.idx] = Some(self.viewport);
    }

    fn restore_sheet_view(&mut self) {
        if let Some(view) = self.tabs.viewports.get(self.idx).copied().flatten() {
            self.viewport = view;
        }
    }

    pub(super) fn select_sheet(&mut self, i: usize) {
        if i == self.idx || i >= self.sheet_count() {
            return;
        }
        self.remember_sheet_view();
        self.paused = true;
        self.idx = i;
        self.reset();
        self.restore_sheet_view();
    }

    fn move_sheet(&mut self, from: usize, to: usize) {
        self.remember_sheet_view();
        let docs = Arc::make_mut(&mut self.doc)["sheets"]
            .as_array_mut()
            .unwrap();
        let doc = docs.remove(from);
        docs.insert(to, doc);
        let view = self.tabs.viewports.remove(from);
        self.tabs.viewports.insert(to, view);
        self.idx = index_after_move(self.idx, from, to);
        for panel in &mut self.panels {
            panel.sheet = index_after_move(panel.sheet, from, to);
        }
    }

    pub fn tab_event(&mut self, action: Action) -> Task<Msg> {
        let count = self.sheet_count();
        match action {
            Action::Press(i) if i < count => {
                if i != self.idx
                    && let Err(id) = self.sync_instruments()
                {
                    self.tabs.drag = None;
                    return window::gain_focus(id);
                }
                let now = Instant::now();
                if self.tabs.clicked.take().is_some_and(|(j, t)| {
                    i == j && now.duration_since(t) < Duration::from_millis(450)
                }) {
                    self.tabs.drag = None;
                    return self.open_dialog(dialogs::Kind::Rename(i));
                }
                self.tabs.clicked = Some((i, now));
                self.tabs.drag = Some((i, false));
                self.select_sheet(i);
            }
            Action::Release => self.tabs.drag = None,
            Action::Enter(j) if j < count => {
                if let Some((i, moved)) = self.tabs.drag
                    && i != j
                    && i < count
                {
                    if !moved {
                        self.save_history();
                    }
                    self.move_sheet(i, j);
                    self.tabs.clicked = None;
                    self.tabs.drag = Some((j, true));
                }
            }
            Action::Close(i) if i < count => {
                self.tabs.clicked = None;
                self.tabs.drag = None;
                if count <= 1 {
                    self.notice(self.tr(
                        "The last sheet cannot be closed",
                        "No se puede cerrar la última hoja",
                    ));
                } else {
                    let name = self.sheet_label(i);
                    let description = if self.english {
                        format!("Close \"{name}\"? Its components will be lost.")
                    } else {
                        format!("¿Cerrar \"{name}\"? Se perderán sus componentes.")
                    };
                    if rfd::MessageDialog::new()
                        .set_title(self.tr("Close sheet", "Cerrar hoja"))
                        .set_description(description)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        == rfd::MessageDialogResult::Yes
                    {
                        return self.remove_sheet(i);
                    }
                }
            }
            _ => (),
        }
        Task::none()
    }

    fn remove_sheet(&mut self, i: usize) -> Task<Msg> {
        let n = self.sheet_count();
        if n < 2 || i >= n {
            return Task::none();
        }
        self.remember_sheet_view();
        self.checkpoint();
        Arc::make_mut(&mut self.doc)["sheets"]
            .as_array_mut()
            .unwrap()
            .remove(i);
        self.tabs.viewports.remove(i);
        let mut tasks = Vec::new();
        self.panels.retain_mut(|panel| {
            if panel.sheet == i {
                tasks.push(panels::dismiss(panel.id));
                false
            } else {
                if panel.sheet > i {
                    panel.sheet -= 1;
                }
                true
            }
        });
        self.idx = if self.idx > i {
            self.idx - 1
        } else {
            self.idx.min(n - 2)
        };
        self.paused = true;
        self.reset();
        self.restore_sheet_view();
        Task::batch(tasks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_sheets() -> App {
        let mut a = App::new();
        a.english = true;
        let sheets = ["Sheet 1", "Sheet 4", "Sheet 3"].map(|name| {
            json!({"name": name, "components": [{"type": "OSC", "name": "XSC1", "x": 0, "y": 0}], "wires": []})
        });
        a.load(json!({"sheets": sheets}), "tabs.csin".into());
        a
    }

    #[test]
    fn every_intervening_index_follows_the_sheet() {
        let n = 6;
        for from in 0..n {
            for to in 0..n {
                let mut order = (0..n).collect::<Vec<_>>();
                order.remove(from);
                order.insert(to, from);
                for initial in 0..n {
                    assert_eq!(order[index_after_move(initial, from, to)], initial);
                }
            }
        }
    }

    #[test]
    fn switching_and_dragging_keep_sheet_view_and_unique_name() {
        let mut a = three_sheets();
        a.viewport.zoom = 2.;
        let _ = a.tab_event(Action::Press(2));
        a.viewport.zoom = 7.;
        let _ = a.tab_event(Action::Enter(0));
        let _ = a.tab_event(Action::Release);
        assert_eq!(a.idx, 0);
        assert_eq!(a.sheet_label(0), "Sheet 3");
        assert_eq!(a.next_sheet_name(), "Sheet 5");
        a.select_sheet(1);
        assert_eq!(a.sheet_label(1), "Sheet 1");
        assert_eq!(a.viewport.zoom, 2.);
        a.select_sheet(0);
        assert_eq!(a.viewport.zoom, 7.);
    }

    #[test]
    fn closing_sheet_does_not_rebind_identical_instrument_on_next_sheet() {
        let mut a = three_sheets();
        a.select_sheet(1);
        let _ = a.open_panel(0);
        let id = a.panels[0].id;
        let _ = a.remove_sheet(0);
        assert_eq!(a.idx, 0);
        assert_eq!(a.panels[0].sheet, 0);
        assert_eq!(a.panels[0].id, id);
        let _ = a.remove_sheet(0);
        assert_eq!(a.sheet_label(0), "Sheet 3");
        assert!(a.panels.is_empty());
        let _ = a.remove_sheet(0);
        assert_eq!(a.sheet_count(), 1);
    }
}
