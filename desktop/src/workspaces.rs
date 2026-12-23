//! Workspace tabs are independent from the sheets inside a schematic document.
//! Move the complete editor (including undo, selection and camera) on navigation;
//! ask about data loss only when actually replacing, closing or quitting.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Schematic,
    Pcb,
    Silicon,
}
impl Kind {
    pub(super) fn physical(mask: bool) -> Self {
        if mask { Self::Silicon } else { Self::Pcb }
    }
}
#[derive(Default)]
pub(super) struct State {
    order: Vec<Kind>,
    pub(super) pcb_generation: u64,
    #[cfg(test)]
    pub(super) confirm_in_tests: Option<bool>,
    pcb: Option<physical::Workspace>,
    silicon: Option<physical::Workspace>,
    setup: Option<Value>,
    pub(super) setup_changed: bool,
    pub(super) setup_title: String,
}
impl State {
    fn register(&mut self, kind: Kind) {
        if !self.order.contains(&kind) {
            self.order.push(kind);
        }
    }
    fn slot(&mut self, kind: Kind) -> &mut Option<physical::Workspace> {
        match kind {
            Kind::Pcb => &mut self.pcb,
            Kind::Silicon => &mut self.silicon,
            Kind::Schematic => unreachable!("schematic lives in App"),
        }
    }
}
impl App {
    pub(super) fn workspace_tabs(&self) -> &[Kind] {
        &self.workspaces.order
    }
    pub(super) fn current_workspace(&self) -> Kind {
        if self.pcb_setup.is_some() {
            Kind::Pcb
        } else {
            self.physical
                .as_ref()
                .map_or(Kind::Schematic, |w| Kind::physical(w.mask))
        }
    }
    pub(super) fn active_workspace(&self) -> Option<Kind> {
        (!self.home).then(|| self.current_workspace())
    }
    fn park_workspace(&mut self) {
        if let Some(mut w) = self.physical.take() {
            w.dismiss_footprint_properties();
            let kind = Kind::physical(w.mask);
            *self.workspaces.slot(kind) = Some(w);
        }
        if let Some(draft) = self.pcb_setup.take() {
            self.workspaces.setup = Some(draft);
        }
    }
    fn reveal(&mut self, kind: Kind) {
        self.workspaces.register(kind);
        self.home = false;
        self.started = true;
        self.settings = false;
        self.menu = None;
    }
    pub(super) fn select_workspace(&mut self, kind: Kind) {
        if self.current_workspace() != kind {
            // Construct first: if the engine rejects a fresh document the
            // current editor remains visible and untouched.
            let next = match kind {
                Kind::Schematic => None,
                Kind::Pcb if self.workspaces.setup.is_some() => None,
                other => match self.workspaces.slot(other).take().map_or_else(
                    || {
                        if other == Kind::Pcb {
                            physical::Workspace::new_pcb()
                        } else {
                            physical::Workspace::new_mask()
                        }
                    },
                    Ok,
                ) {
                    Ok(w) => Some(w),
                    Err(error) => {
                        self.fail(error);
                        return;
                    }
                },
            };
            self.park_workspace();
            self.physical = next;
            if kind == Kind::Pcb {
                self.pcb_setup = self.workspaces.setup.take();
            }
        }
        self.reveal(kind);
        if kind == Kind::Schematic {
            self.reload_bread_models();
        }
    }
    pub(super) fn replace_physical(&mut self, w: physical::Workspace) {
        let kind = Kind::physical(w.mask);
        self.park_workspace();
        *self.workspaces.slot(kind) = None;
        if kind == Kind::Pcb {
            self.clear_setup();
            self.workspaces.pcb_generation = self.workspaces.pcb_generation.wrapping_add(1);
        }
        self.physical = Some(w);
        self.reveal(kind);
    }
    pub(super) fn open_linked_pcb(&mut self) {
        self.select_workspace(Kind::Schematic);
        // Reuse a board (even if dirty) or a pending assignment first. Only
        // prepare a *new* board when the schematic offers usable footprints.
        if !self.workspace_tabs().contains(&Kind::Pcb)
            && home::has_assignable_footprints(self.sheet())
        {
            self.begin_pcb_setup();
        } else {
            self.select_workspace(Kind::Pcb);
        }
    }
    pub(super) fn begin_pcb_setup(&mut self) {
        self.workspaces.register(Kind::Schematic);
        self.park_workspace();
        self.pcb_setup = self.workspaces.setup.take().or_else(|| {
            self.workspaces.setup_changed = false;
            self.workspaces.setup_title = self.title.clone();
            Some(self.sheet().clone())
        });
        self.reveal(Kind::Pcb);
    }
    fn clear_setup(&mut self) {
        self.pcb_setup = None;
        self.workspaces.setup = None;
        self.workspaces.setup_changed = false;
        self.workspaces.setup_title.clear();
    }
    pub(super) fn cancel_pcb_setup(&mut self) {
        if self.workspaces.setup_changed
            && !self
                .confirm_names(&[self.tr("PCB footprint assignments", "Asignación de huellas PCB")])
        {
            return;
        }
        self.clear_setup();
        if self.workspaces.pcb.is_none() {
            self.workspaces.order.retain(|k| *k != Kind::Pcb);
        }
        self.select_workspace(Kind::Schematic);
    }
    pub(super) fn physical_editor(&self, kind: Kind) -> Option<&physical::Workspace> {
        self.physical
            .as_ref()
            .filter(|w| Kind::physical(w.mask) == kind)
            .or(match kind {
                Kind::Schematic => None,
                Kind::Pcb => self.workspaces.pcb.as_ref(),
                Kind::Silicon => self.workspaces.silicon.as_ref(),
            })
    }
    pub(super) fn physical_editor_mut(&mut self, kind: Kind) -> Option<&mut physical::Workspace> {
        if self
            .physical
            .as_ref()
            .is_some_and(|w| Kind::physical(w.mask) == kind)
        {
            return self.physical.as_mut();
        }
        match kind {
            Kind::Pcb => self.workspaces.pcb.as_mut(),
            Kind::Silicon => self.workspaces.silicon.as_mut(),
            Kind::Schematic => None,
        }
    }
    // Gather names before displaying a single prompt. Cancel never destroys
    // one hidden document while asking about the next.
    fn discard_names(&self, kinds: &[Kind], include_setup: bool) -> Vec<&str> {
        let mut names = Vec::new();
        for &kind in kinds {
            if kind == Kind::Schematic {
                if self.dirty() {
                    names.push(self.title.as_str());
                }
            } else if let Some(w) = self
                .physical_editor(kind)
                .filter(|w| w.dirty() || kind == Kind::Pcb && self.pcb_model_dirty())
            {
                names.push(w.title.as_str());
            }
            if kind == Kind::Pcb && include_setup && self.workspaces.setup_changed {
                names.push(self.tr("PCB footprint assignments", "Asignación de huellas PCB"));
            }
        }
        names
    }
    pub(super) fn confirm_workspace_loss(&self, kinds: &[Kind], include_setup: bool) -> bool {
        self.confirm_names(&self.discard_names(kinds, include_setup))
    }
    fn confirm_names(&self, names: &[&str]) -> bool {
        if names.is_empty() {
            return true;
        }
        #[cfg(test)]
        if let Some(answer) = self.workspaces.confirm_in_tests {
            return answer;
        }
        rfd::MessageDialog::new()
            .set_title("NODALAB")
            .set_description(format!(
                "{}\n{}",
                self.tr(
                    "Discard unsaved changes?",
                    "¿Descartar los cambios sin guardar?"
                ),
                names.join("\n")
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }
    pub(super) fn close_workspace(&mut self, kind: Kind) {
        let Some(index) = self.workspaces.order.iter().position(|k| *k == kind) else {
            return;
        };
        let active = self.current_workspace() == kind;
        let home = self.home;
        if active {
            self.park_workspace();
        }
        self.workspaces.order.remove(index);
        match kind {
            Kind::Schematic => {
                self.reset_schematic(empty(), self.tr("Untitled.csin", "Sin título.csin").into())
            }
            Kind::Pcb => {
                self.clear_setup();
                self.workspaces.pcb = None;
                self.workspaces.pcb_generation = self.workspaces.pcb_generation.wrapping_add(1);
            }
            Kind::Silicon => self.workspaces.silicon = None,
        }
        if self.workspaces.order.is_empty() {
            self.home = true;
            self.started = false;
            self.menu = None;
        } else if active {
            let next = self.workspaces.order[index.min(self.workspaces.order.len() - 1)];
            self.select_workspace(next);
            self.home = home;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;
    use physical::{Event, Mode};
    fn send(a: &mut App, msg: Msg) {
        let _ = a.update(msg);
    }
    fn physical(a: &mut App, event: Event) {
        send(a, Msg::Physical(event));
    }

    #[test]
    fn same_keyboard_event_rotates_all_editors_without_zoom() {
        use iced::{
            event::Status,
            keyboard::{
                Key, Modifiers,
                key::{NativeCode, Physical},
            },
        };
        let mut a = App::new();
        let id = window::Id::unique();
        let key = |c: &str, shift: bool| {
            let k = Key::Character(c.into());
            let pressed = iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: k.clone(),
                modified_key: k,
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                modifiers: if shift {
                    Modifiers::COMMAND | Modifiers::SHIFT
                } else {
                    Modifiers::COMMAND
                },
                location: keyboard::Location::Standard,
                text: None,
            });
            assert!(App::editor_shortcut(pressed.clone(), Status::Captured, id).is_none());
            App::editor_shortcut(pressed, Status::Ignored, id).unwrap()
        };
        send(&mut a, Msg::Schematic);
        send(&mut a, Msg::Place("R", (120., 40.)));
        send(&mut a, Msg::Select(Some(Selection::Part(0))));
        a.main_window = Some(id);
        let zoom = a.viewport.zoom;
        send(&mut a, key("=", true));
        assert_eq!(parts(a.sheet())[0]["angle"], 90.);
        send(&mut a, key("-", false));
        assert_eq!(parts(a.sheet())[0]["angle"], 0.);
        assert_eq!(zoom, a.viewport.zoom);
        // Avoid installing real AppKit menus when switching workspaces in this test.
        a.main_window = None;
        send(
            &mut a,
            Msg::File(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../artifacts/pcb-iteration-4/pcb-acceptance.kpcb"),
            ),
        );
        for mask in [false, true] {
            if mask {
                send(&mut a, Msg::NewMask);
                a.physical
                    .as_mut()
                    .unwrap()
                    .configure_mos(false, 1000, 130, 1, Some([0, 0]))
                    .unwrap();
            }
            a.main_window = Some(id);
            send(&mut a, key("a", false));
            let zoom = a.physical.as_ref().unwrap().viewport.zoom;
            let dirty = a.physical.as_ref().unwrap().dirty();
            send(&mut a, key("+", false));
            assert!(a.physical.as_ref().unwrap().dirty());
            assert_eq!(a.physical.as_ref().unwrap().viewport.zoom, zoom);
            send(&mut a, key("_", true));
            assert_eq!(a.physical.as_ref().unwrap().viewport.zoom, zoom);
            send(&mut a, key("z", false));
            send(&mut a, key("z", false));
            assert_eq!(a.physical.as_ref().unwrap().dirty(), dirty);
            a.main_window = None;
        }
    }

    #[test]
    fn navigation_does_not_discard_dirty_documents_cameras_sheets_or_undo() {
        let mut a = App::new();
        assert!(a.workspace_tabs().is_empty());
        send(&mut a, Msg::Schematic);
        send(&mut a, Msg::AddSheet);
        let i = a.idx;
        send(&mut a, Msg::Place("R", (120., 40.)));
        send(&mut a, Msg::Select(Some(Selection::Part(0))));
        send(&mut a, Msg::Pan((4., 7.)));
        let (schematic, camera, history) = (a.doc.clone(), a.viewport.center, a.undo.len());
        send(&mut a, Msg::Pcb);
        let board = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../artifacts/pcb-iteration-4/pcb-acceptance.kpcb");
        send(&mut a, Msg::File(board));
        physical(&mut a, Event::Mode(Mode::Track));
        physical(&mut a, Event::Click((41.27, 10.)));
        physical(&mut a, Event::Click((41., 27.)));
        physical(&mut a, Event::Pan((7., -3.)));
        let pcb_camera = a.physical.as_ref().unwrap().viewport.center;
        assert!(a.physical.as_ref().unwrap().dirty());
        send(&mut a, Msg::NewMask);
        physical(&mut a, Event::Mode(Mode::Mos(false, 1000, 130, 1)));
        physical(&mut a, Event::Click((0., 0.)));
        physical(&mut a, Event::Pan((100., -300.)));
        let silicon_camera = a.physical.as_ref().unwrap().viewport.center;
        assert!(a.physical.as_ref().unwrap().dirty());
        send(&mut a, Msg::Home);
        assert_eq!(a.active_workspace(), None);
        assert_eq!(a.discard_names(a.workspace_tabs(), true).len(), 3);
        send(&mut a, Msg::Resume);
        assert_eq!(a.active_workspace(), Some(Silicon));
        send(&mut a, Msg::WorkspaceSelect(Schematic));
        assert!(Arc::ptr_eq(&a.doc, &schematic));
        assert_eq!(
            (a.idx, a.viewport.center, a.undo.len()),
            (i, camera, history)
        );
        assert_eq!(a.selected, Some(Selection::Part(0)));
        send(&mut a, Msg::WorkspaceSelect(Pcb));
        assert_eq!(a.physical.as_ref().unwrap().viewport.center, pcb_camera);
        send(&mut a, Msg::Undo);
        assert!(!a.physical.as_ref().unwrap().dirty());
        send(&mut a, Msg::NewMask);
        assert!(a.physical.as_ref().unwrap().dirty());
        assert_eq!(a.physical.as_ref().unwrap().viewport.center, silicon_camera);
        send(&mut a, Msg::Pcb);
        send(&mut a, Msg::Redo);
        assert!(a.physical.as_ref().unwrap().dirty());
        assert_eq!(a.workspace_tabs(), &[Schematic, Pcb, Silicon]);
    }

    #[test]
    fn closing_chooses_neighbour_and_last_returns_home() {
        let mut a = App::new();
        for msg in [Msg::NewMask, Msg::Schematic, Msg::Pcb, Msg::Pcb] {
            send(&mut a, msg);
        }
        assert_eq!(a.workspace_tabs(), &[Silicon, Schematic, Pcb]);
        send(&mut a, Msg::WorkspaceClose(Schematic));
        assert_eq!(a.active_workspace(), Some(Pcb));
        send(&mut a, Msg::WorkspaceClose(Pcb));
        assert_eq!(a.active_workspace(), Some(Silicon));
        send(&mut a, Msg::WorkspaceClose(Silicon));
        assert!(a.home && !a.started && a.workspace_tabs().is_empty());
        send(&mut a, Msg::Pcb);
        assert_eq!(a.workspace_tabs(), &[Pcb]);
        assert_eq!(a.active_workspace(), Some(Pcb));
    }

    #[test]
    fn setup_survives_switch_and_is_separate_from_existing_board() {
        let mut a = App::new();
        a.load(parse(EXAMPLES[0].2).unwrap(), "example.csin".into());
        send(&mut a, Msg::Pcb);
        physical(&mut a, Event::Pan((3., 4.)));
        let camera = a.physical.as_ref().unwrap().viewport.center;
        send(&mut a, Msg::BuildPcb);
        send(&mut a, Msg::Footprint(0, "draft".into()));
        assert!(a.workspaces.setup_changed);
        send(&mut a, Msg::NewMask);
        send(&mut a, Msg::Schematic);
        send(&mut a, Msg::Pcb);
        assert_eq!(
            a.pcb_setup.as_ref().unwrap()["components"][0]["footprint_name"],
            "draft"
        );
        assert!(a.discard_names(&[Pcb], false).is_empty());
        assert_eq!(a.discard_names(&[Pcb], true).len(), 1);
        a.workspaces.confirm_in_tests = Some(false);
        send(&mut a, Msg::Dismiss);
        assert!(a.pcb_setup.is_some());
        a.workspaces.confirm_in_tests = Some(true);
        send(&mut a, Msg::Dismiss);
        assert_eq!(a.active_workspace(), Some(Schematic));
        send(&mut a, Msg::Pcb);
        assert_eq!(a.physical.as_ref().unwrap().viewport.center, camera);
        assert!(a.discard_names(&[Pcb], true).is_empty());
        send(&mut a, Msg::BuildPcb);
        send(&mut a, Msg::Generate);
        assert!(a.pcb_setup.is_none());
        assert!(
            a.physical.as_ref().unwrap().dirty(),
            "unsaved generated board"
        );
        send(&mut a, Msg::NewMask);
        assert_eq!(a.discard_names(&[Pcb], false), ["example.kpcb"]);
    }
}
