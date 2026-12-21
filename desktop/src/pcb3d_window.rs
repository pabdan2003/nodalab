// SPDX-License-Identifier: MIT
//! Independent 3D assembly window. The board and its edit history remain
//! in the physical workspace; only a view snapshot and camera live here.
use super::*;
use iced::widget::{column, text};

pub(super) struct Detached {
    id: window::Id,
    owner: u64,
    title: String,
    viewer: physical::AssemblyViewer,
    ready: bool,
    error: Option<String>,
}

impl App {
    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn pcb3d_test_camera(&self) -> [f64; 5] {
        self.pcb3d.as_ref().unwrap().viewer.test_camera()
    }
    pub(super) fn pcb3d_window(&self) -> Option<window::Id> {
        self.pcb3d.as_ref().map(|v| v.id)
    }

    pub(super) fn pcb3d_focused(&self) -> bool {
        self.pcb3d_window()
            .is_some_and(|id| self.focused == Some(id))
    }

    pub(super) fn open_pcb3d_window(&mut self) -> Task<Msg> {
        let Some(w) = self
            .physical
            .as_mut()
            .filter(|w| !w.mask && !w.footprint_properties_active())
        else {
            return Task::none();
        };
        if let Some(v) = self.pcb3d.as_ref() {
            if !v.ready {
                return Task::none();
            }
            #[cfg(target_os = "macos")]
            return mac::present_pcb3d(v.id);
            #[cfg(not(target_os = "macos"))]
            return window::minimize(v.id, false).chain(window::gain_focus(v.id));
        }
        let viewer = match w.assembly_viewer() {
            Ok(viewer) => viewer,
            Err(error) => {
                w.assembly_error(error);
                return Task::none();
            }
        };
        let (id, open) = window::open(window::Settings {
            size: iced::Size::new(1020., 700.),
            min_size: Some(iced::Size::new(560., 410.)),
            position: window::Position::Centered,
            visible: !cfg!(target_os = "macos"),
            exit_on_close_request: false,
            ..Default::default()
        });
        self.pcb3d = Some(Detached {
            id,
            owner: self.workspaces.pcb_generation,
            title: w.title.clone(),
            viewer,
            ready: false,
            error: None,
        });
        open.map(Msg::Pcb3dReady)
    }

    pub(super) fn pcb3d_ready(&mut self, id: window::Id) -> Task<Msg> {
        let Some(v) = self.pcb3d.as_mut().filter(|v| v.id == id) else {
            return window::close(id);
        };
        v.ready = true;
        #[cfg(target_os = "macos")]
        {
            mac::present_pcb3d(id)
        }
        #[cfg(not(target_os = "macos"))]
        {
            window::gain_focus(id)
        }
    }

    pub(super) fn close_pcb3d_window(&mut self, id: window::Id) -> Task<Msg> {
        if self.pcb3d_window() != Some(id) {
            return Task::none();
        }
        let viewer = self.pcb3d.take().unwrap();
        if self.focused == Some(id) {
            self.focused = self.main_window;
        }
        if viewer.ready {
            panels::dismiss(id)
        } else {
            Task::none()
        }
    }

    pub(super) fn close_replaced_pcb_view(&mut self) -> Task<Msg> {
        if let Some(viewer) = &self.pcb3d
            && viewer.owner != self.workspaces.pcb_generation
        {
            self.close_pcb3d_window(viewer.id)
        } else {
            Task::none()
        }
    }

    pub(super) fn pcb3d_camera_event(&mut self, id: window::Id, action: physical::View3dAction) {
        if let Some(viewer) = self.pcb3d.as_mut().filter(|v| v.id == id) {
            viewer.viewer.update(action);
        }
    }

    pub(super) fn refresh_pcb3d_window(&mut self, id: window::Id) {
        let Some(viewer) = self
            .pcb3d
            .as_ref()
            .filter(|v| v.id == id && v.owner == self.workspaces.pcb_generation)
        else {
            return;
        };
        let Some(w) = self.physical_editor(workspaces::Kind::Pcb) else {
            return;
        };
        let b = w.effective_board();
        let view_id = viewer.id;
        let Some(viewer) = self.pcb3d.as_mut().filter(|v| v.id == view_id) else {
            return;
        };
        viewer.error = b.and_then(|b| viewer.viewer.refresh(&b, None)).err();
    }

    pub(super) fn pcb3d_title(&self, id: window::Id) -> Option<String> {
        self.pcb3d.as_ref().filter(|v| v.id == id).map(|v| {
            format!(
                "{} — {}",
                self.tr("PCB 3D View", "Vista 3D de PCB"),
                v.title
            )
        })
    }

    pub(super) fn pcb3d_view(&self, id: window::Id) -> Option<Element<'_, Msg>> {
        let v = self.pcb3d.as_ref().filter(|v| v.id == id)?;
        let canvas = v.viewer.view_for_window(self.english, id);
        if let Some(err) = &v.error {
            Some(column![text(err).size(13).color(RED), canvas].into())
        } else {
            Some(canvas)
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use iced::{Font, Point, Rectangle, Renderer, Size, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};

    fn send(a: &mut App, m: Msg) {
        let _ = a.update(m);
    }
    fn pcb(a: &App) -> &physical::Workspace {
        a.physical_editor(workspaces::Kind::Pcb).unwrap()
    }
    fn title(a: &App, id: window::Id) -> String {
        a.title(id)
    }
    fn add_silk(a: &mut App, text: &str, p: Pt) {
        use physical::{Event as E, SilkAction as S};
        for m in [
            E::Text(S::Add),
            E::Click(p),
            E::Text(S::Field(0, text.into())),
        ] {
            send(a, Msg::Physical(m));
        }
    }
    fn dirty_app() -> (App, window::Id) {
        let id = window::Id::unique();
        let mut a = App::new();
        a.main_window = Some(id);
        a.replace_physical(physical::Workspace::new_pcb().unwrap());
        send(&mut a, Msg::Focus(id));
        add_silk(&mut a, "Assembly label", (12., 14.));
        assert!(pcb(&a).dirty());
        (a, id)
    }
    fn open(a: &mut App) -> window::Id {
        send(a, Msg::Physical(physical::Event::Preview3d));
        let id = a.pcb3d_window().unwrap();
        send(a, Msg::Pcb3dReady(id));
        id
    }
    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            rect: Rectangle,
            kids: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0)) {
                self.1 = Some(rect);
            }
            kids(self);
        }
    }
    fn ui<'a>(
        a: &'a App,
        id: window::Id,
        r: &mut Renderer,
    ) -> UserInterface<'a, Msg, Theme, Renderer> {
        UserInterface::build(a.window_view(id), Size::new(1000., 650.), Cache::new(), r)
    }
    fn locate(
        ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
        r: &Renderer,
        id: &'static str,
    ) -> Option<Rectangle> {
        let mut p = Find(id, None);
        ui.operate(r, &mut p);
        p.1
    }
    fn click(a: &App, id: window::Id, r: &mut Renderer, target: &'static str) -> Msg {
        let mut view = ui(a, id, r);
        let p = locate(&mut view, r, target).unwrap().center();
        let mut messages = vec![];
        let _ = view.update(
            &[
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ],
            mouse::Cursor::Available(Point::new(p.x, p.y)),
            r,
            &mut iced_core::clipboard::Null,
            &mut messages,
        );
        assert_eq!(messages.len(), 1, "{target}: {messages:?}");
        messages.remove(0)
    }
    #[test]
    fn pcb3d_window_routes_actual_widgets_and_keeps_editor() {
        let (mut a, main) = dirty_app();
        let was = pcb(&a).effective_board().unwrap();
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::MONOSPACE,
            iced_core::Pixels(14.),
        ));
        let button = click(&a, main, &mut r, "pcb-assembly-3d");
        assert!(matches!(button, Msg::Physical(physical::Event::Preview3d)));
        send(&mut a, button);
        let viewer = a.pcb3d_window().unwrap();
        send(&mut a, Msg::Pcb3dReady(viewer));
        assert_ne!(viewer, main);
        assert!(title(&a, viewer).contains("PCB.kpcb"));
        assert_eq!(a.active_workspace(), Some(workspaces::Kind::Pcb));
        assert!(!pcb(&a).viewing_3d());
        assert!(pcb(&a).dirty());
        let again = click(&a, main, &mut r, "pcb-assembly-3d");
        send(&mut a, again);
        assert_eq!(
            a.pcb3d_window(),
            Some(viewer),
            "repeat action focuses the existing window"
        );
        let mut editor = ui(&a, main, &mut r);
        assert!(locate(&mut editor, &r, "drawing").is_some());
        assert!(locate(&mut editor, &r, "pcb-3d-viewport").is_none());
        drop(editor);
        let mut window = ui(&a, viewer, &mut r);
        assert!(locate(&mut window, &r, "pcb-3d-viewport").is_some());
        assert!(locate(&mut window, &r, "workspace-tabs").is_none());
        drop(window);
        let close = click(&a, viewer, &mut r, "pcb-3d-close");
        assert!(matches!(close,Msg::WindowClose(id) if id==viewer));
        send(&mut a, close);
        assert_eq!(a.pcb3d_window(), None);
        assert_eq!(a.active_workspace(), Some(workspaces::Kind::Pcb));
        assert_eq!(pcb(&a).effective_board().unwrap(), was);
        assert!(pcb(&a).dirty());
    }

    #[test]
    fn pcb3d_window_routes_shortcuts_refresh_and_document_lifetime() {
        use physical::View3dAction::Orbit;
        let (mut a, main) = dirty_app();
        let view = open(&mut a);
        let initial = pcb(&a).effective_board().unwrap();
        send(&mut a, Msg::Focus(view));
        assert!(a.menu_items("edit").is_empty());
        let first = a.pcb3d.as_ref().unwrap().viewer.test_camera();
        send(&mut a, Msg::Pcb3d(view, Orbit(22., 6.)));
        let rotated = a.pcb3d.as_ref().unwrap().viewer.test_camera();
        assert_ne!(first, rotated);
        send(&mut a, Msg::WindowShortcut(view, Box::new(Msg::Undo)));
        send(&mut a, Msg::PickerKey(view, dialogs::picker::Key::Accept));
        assert_eq!(pcb(&a).effective_board().unwrap(), initial);
        send(&mut a, Msg::Focus(main));
        let prior = a.pcb3d.as_ref().unwrap().viewer.frame_rgba(300, 220);
        add_silk(&mut a, "AN ADDED LABEL", (48., 32.));
        assert_eq!(
            a.pcb3d.as_ref().unwrap().viewer.frame_rgba(300, 220),
            prior,
            "viewer remains a snapshot"
        );
        send(&mut a, Msg::Pcb3dRefresh(view));
        assert_ne!(
            a.pcb3d.as_ref().unwrap().viewer.frame_rgba(300, 220),
            prior,
            "Refresh picks up unsaved editor geometry"
        );
        assert_eq!(a.pcb3d.as_ref().unwrap().viewer.test_camera(), rotated);
        send(&mut a, Msg::Schematic);
        assert_eq!(a.pcb3d_window(), Some(view));
        send(&mut a, Msg::Pcb3dRefresh(view));
        assert!(
            a.pcb3d.as_ref().unwrap().error.is_none(),
            "refresh a parked board"
        );
        a.workspaces.confirm_in_tests = Some(false);
        send(&mut a, Msg::WorkspaceClose(workspaces::Kind::Pcb));
        assert_eq!(a.pcb3d_window(), Some(view));
        assert!(pcb(&a).dirty());
        send(&mut a, Msg::WindowShortcut(view, Box::new(Msg::Dismiss)));
        assert_eq!(a.pcb3d_window(), None);
        send(&mut a, Msg::Pcb);
        let current = open(&mut a);
        assert_ne!(view, current);
        send(&mut a, Msg::Focus(current));
        let old_pcb = pcb(&a).effective_board().unwrap();
        send(&mut a, Msg::WindowShortcut(view, Box::new(Msg::Undo)));
        send(&mut a, Msg::PickerKey(view, dialogs::picker::Key::Accept));
        send(&mut a, Msg::Focus(view));
        send(&mut a, Msg::WindowClose(view));
        assert_eq!(a.focused, Some(current));
        assert_eq!(a.pcb3d_window(), Some(current));
        assert_eq!(pcb(&a).effective_board().unwrap(), old_pcb);
        let current_cam = a.pcb3d.as_ref().unwrap().viewer.test_camera();
        send(&mut a, Msg::Pcb3d(view, Orbit(80., 5.)));
        assert_eq!(a.pcb3d.as_ref().unwrap().viewer.test_camera(), current_cam);
        let fresh = tempfile::tempdir().unwrap();
        let file = fresh.path().join("replacement.kpcb");
        std::fs::write(
            &file,
            serde_json::to_vec(&json!({"board":{"width_mm":14,"height_mm":22,"footprints":[]}}))
                .unwrap(),
        )
        .unwrap();
        send(&mut a, Msg::File(file.clone()));
        assert_eq!(
            a.pcb3d_window(),
            Some(current),
            "refusing replacement keeps both windows"
        );
        a.workspaces.confirm_in_tests = Some(true);
        send(&mut a, Msg::File(file));
        assert!(a.pcb3d.is_none());
        assert_eq!(pcb(&a).title, "replacement.kpcb");
        assert_eq!(a.active_workspace(), Some(workspaces::Kind::Pcb));
        let next = open(&mut a);
        send(&mut a, Msg::WorkspaceClose(workspaces::Kind::Pcb));
        assert!(a.pcb3d.is_none());
        send(&mut a, Msg::Pcb3dReady(next));
        assert!(a.pcb3d.is_none(), "stale opener cannot resurrect window");
    }
}
