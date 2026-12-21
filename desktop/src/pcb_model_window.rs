// SPDX-License-Identifier: MIT
//! One detached footprint model editor; its preview is never the live PCB.
use super::*;
use physical::ModelAction as Action;

pub(super) struct Detached {
    id: window::Id,
    owner: u64,
    ready: bool,
    draft: physical::ModelEditor,
    picker: Option<u64>,
    ticket: u64,
}

impl App {
    pub(super) fn pcb_model_window(&self) -> Option<window::Id> {
        self.pcb_model.as_ref().map(|v| v.id)
    }

    pub(super) fn pcb_aux_focused(&self) -> bool {
        self.pcb3d_focused()
            || self
                .pcb_model_window()
                .is_some_and(|id| self.focused == Some(id))
    }

    pub(super) fn pcb_model_dirty(&self) -> bool {
        self.pcb_model
            .as_ref()
            .is_some_and(|v| v.owner == self.workspaces.pcb_generation && v.draft.changed())
    }

    pub(super) fn open_pcb_model_window(&mut self, index: Option<usize>) -> Task<Msg> {
        let blocked = self.tr(
            "Finish the open model editor before choosing another footprint.",
            "Cerrá el editor de modelo abierto antes de elegir otra huella.",
        );
        let Some(board) = self.physical.as_mut().filter(|w| !w.mask) else {
            return Task::none();
        };
        if !board.ready_for_model_window() {
            return Task::none();
        }
        let index = match index {
            Some(index) => index,
            None => match board.selected_model_target() {
                Some(index) => index,
                None => return Task::none(),
            },
        };
        if let Some(v) = self.pcb_model.as_mut() {
            if v.draft.index() != index {
                v.draft.fail(blocked.into());
            }
            if !v.ready {
                return Task::none();
            }
            let id = v.id;
            #[cfg(target_os = "macos")]
            return mac::present_pcb_model(id);
            #[cfg(not(target_os = "macos"))]
            return window::minimize(id, false).chain(window::gain_focus(id));
        }
        let draft = match physical::ModelEditor::open(board, index) {
            Ok(draft) => draft,
            Err(error) => {
                board.assembly_error(error);
                return Task::none();
            }
        };
        board.dismiss_footprint_properties();
        let (id, open) = window::open(window::Settings {
            size: iced::Size::new(820., 440.),
            min_size: Some(iced::Size::new(670., 365.)),
            position: window::Position::Centered,
            visible: !cfg!(target_os = "macos"),
            exit_on_close_request: false,
            ..Default::default()
        });
        self.pcb_model = Some(Detached {
            id,
            owner: self.workspaces.pcb_generation,
            ready: false,
            draft,
            picker: None,
            ticket: 0,
        });
        open.map(Msg::PcbModelReady)
    }

    pub(super) fn pcb_model_ready(&mut self, id: window::Id) -> Task<Msg> {
        let Some(v) = self
            .pcb_model
            .as_mut()
            .filter(|v| v.id == id && v.owner == self.workspaces.pcb_generation)
        else {
            return window::close(id);
        };
        v.ready = true;
        #[cfg(target_os = "macos")]
        return mac::present_pcb_model(id);
        #[cfg(not(target_os = "macos"))]
        window::gain_focus(id)
    }

    pub(super) fn close_pcb_model_window(&mut self, id: window::Id) -> Task<Msg> {
        if self.pcb_model_window() != Some(id) {
            return Task::none();
        }
        let v = self.pcb_model.take().unwrap();
        if self.focused == Some(id) {
            self.focused = self.main_window;
        }
        if v.ready {
            panels::dismiss(id)
        } else {
            Task::none()
        }
    }

    pub(super) fn close_replaced_model(&mut self) -> Task<Msg> {
        if let Some(v) = &self.pcb_model
            && v.owner != self.workspaces.pcb_generation
        {
            self.close_pcb_model_window(v.id)
        } else {
            Task::none()
        }
    }

    pub(super) fn pcb_model_event(&mut self, id: window::Id, action: Action) -> Task<Msg> {
        let Some(v) = &mut self.pcb_model else {
            return Task::none();
        };
        if v.id != id || v.owner != self.workspaces.pcb_generation {
            return Task::none();
        }
        if matches!(action, Action::Cancel) {
            return self.close_pcb_model_window(id);
        }
        if v.picker.is_some() {
            return Task::none();
        }
        match action {
            Action::Browse => {
                v.ticket = v.ticket.wrapping_add(1);
                v.picker = Some(v.ticket);
                let ticket = v.ticket;
                let picker =
                    rfd::AsyncFileDialog::new().add_filter("STEP", &["step", "stp", "STEP", "STP"]);
                #[cfg(target_os = "macos")]
                return mac::pick_pcb_model(id, ticket, picker);
                #[cfg(not(target_os = "macos"))]
                return Task::perform(picker.pick_file(), move |p| {
                    Msg::PcbModelPicked(id, ticket, p.map(|p| p.path().to_owned()))
                });
            }
            Action::Apply => {
                let session = self.pcb_model.take().unwrap();
                let applied = self
                    .physical_editor_mut(workspaces::Kind::Pcb)
                    .ok_or_else(|| "Ya no está abierta la placa de este modelo.".to_owned())
                    .and_then(|pcb| session.draft.commit(pcb));
                self.pcb_model = Some(session);
                match applied {
                    Ok(()) => return self.close_pcb_model_window(id),
                    Err(error) => self.pcb_model.as_mut().unwrap().draft.fail(error),
                }
            }
            Action::Pose(..) | Action::Remove => v.draft.update(action),
            _ => (),
        }
        Task::none()
    }

    pub(super) fn pcb_model_picked(&mut self, id: window::Id, ticket: u64, path: Option<PathBuf>) {
        let Some(v) = self.pcb_model.as_mut().filter(|v| {
            v.id == id && v.owner == self.workspaces.pcb_generation && v.picker == Some(ticket)
        }) else {
            return;
        };
        v.picker = None;
        if let Some(path) = path {
            v.draft.choose_step(&path);
        }
    }

    pub(super) fn pcb_model_camera_event(
        &mut self,
        id: window::Id,
        action: physical::View3dAction,
    ) {
        if let Some(v) = self
            .pcb_model
            .as_mut()
            .filter(|v| v.id == id && v.owner == self.workspaces.pcb_generation)
        {
            v.draft.camera(action);
        }
    }

    pub(super) fn pcb_model_title(&self, id: window::Id) -> Option<String> {
        let v = self.pcb_model.as_ref().filter(|v| v.id == id)?;
        Some(format!(
            "{} · {}",
            self.tr("3D model", "Modelo 3D"),
            v.draft.reference()
        ))
    }

    pub(super) fn pcb_model_view(&self, id: window::Id) -> Option<Element<'_, Msg>> {
        let v = self.pcb_model.as_ref().filter(|v| v.id == id)?;
        Some(v.draft.view(self.english, id, v.picker.is_some()))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use iced::{Font, Point, Rectangle, Renderer, Size, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use physical::{Event as E, PropertiesAction as P};
    use workspaces::Kind;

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
        UserInterface::build(a.window_view(id), Size::new(1040., 720.), Cache::new(), r)
    }
    fn find(
        ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
        r: &Renderer,
        id: &'static str,
    ) -> Option<Rectangle> {
        let mut p = Find(id, None);
        ui.operate(r, &mut p);
        p.1
    }
    fn mounted(a: &App, id: window::Id, widget_id: &'static str, r: &mut Renderer) -> bool {
        find(&mut ui(a, id, r), r, widget_id).is_some()
    }
    fn pointer(
        ui: &mut UserInterface<'_, Msg, Theme, Renderer>,
        r: &mut Renderer,
        point: Point,
        b: mouse::Button,
    ) -> Msg {
        let mut out = vec![];
        let _ = ui.update(
            &[
                iced::Event::Mouse(mouse::Event::ButtonPressed(b)),
                iced::Event::Mouse(mouse::Event::ButtonReleased(b)),
            ],
            mouse::Cursor::Available(point),
            r,
            &mut iced_core::clipboard::Null,
            &mut out,
        );
        assert_eq!(out.len(), 1, "{out:?}");
        out.remove(0)
    }
    fn click(a: &App, id: window::Id, r: &mut Renderer, widget: &'static str) -> Msg {
        let mut ui = ui(a, id, r);
        let p = find(&mut ui, r, widget)
            .unwrap_or_else(|| panic!("Missing {widget}"))
            .center();
        pointer(&mut ui, r, p, mouse::Button::Left)
    }
    fn right_click(a: &App, id: window::Id, r: &mut Renderer) -> Msg {
        let (x, y) = center(a);
        let mut ui = ui(a, id, r);
        let b = find(&mut ui, r, "drawing").unwrap();
        let p = a
            .physical_editor(Kind::Pcb)
            .unwrap()
            .viewport
            .map(b)
            .pt((x, y));
        pointer(
            &mut ui,
            r,
            Point::new(p.x + b.x, p.y + b.y),
            mouse::Button::Right,
        )
    }
    fn render(a: &App, id: window::Id, r: &mut Renderer, name: &str) {
        let Some(dir) = std::env::var_os("NODALAB_TEST_OUTPUT") else {
            return;
        };
        let size = Size::new(1040., 720.);
        let mut ui = ui(a, id, r);
        let theme = a.window_theme(id);
        ui.draw(
            r,
            &theme,
            &iced_core::renderer::Style {
                text_color: theme.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
        let Renderer::Secondary(r) = r else {
            unreachable!()
        };
        let v = iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(1040, 720), 1.);
        let mut pix = tiny_skia::Pixmap::new(1040, 720).unwrap();
        let mut mask = tiny_skia::Mask::new(1040, 720).unwrap();
        r.draw::<&str>(
            &mut pix.as_mut(),
            &mut mask,
            &v,
            &[Rectangle::with_size(size)],
            theme.palette().background,
            &[],
        );
        let mut bytes = pix.data().to_vec();
        for px in bytes.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        image::save_buffer(
            Path::new(&dir).join(name),
            &bytes,
            1040,
            720,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    fn send(a: &mut App, m: Msg) {
        let _ = a.update(m);
    }
    fn board(a: &App) -> Value {
        a.physical_editor(Kind::Pcb)
            .unwrap()
            .effective_board()
            .unwrap()
    }
    fn center(a: &App) -> Pt {
        let b = board(a);
        (
            b["footprints"][0]["x_mm"].as_f64().unwrap(),
            b["footprints"][0]["y_mm"].as_f64().unwrap(),
        )
    }
    fn fixture() -> (App, window::Id, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("dialog-test.kpcb");
        let mut b: Value = serde_json::from_str(include_str!(
            "../../artifacts/pcb-iteration-4/pcb-acceptance.kpcb"
        ))
        .unwrap();
        b["board"]["tracks"] = json!([]);
        b["board"]["footprints"][0]["model_3d"] = json!({"name":"sample.stp",
            "vertices":[[-1.,0.,0.],[1.,0.,0.],[0.,1.,1.]],"faces":[[0,1,2]],"colors":[[140,100,20]],
            "offset":[0.,0.,0.],"rotation":[0.,0.,0.]});
        std::fs::write(&path, serde_json::to_vec(&b).unwrap()).unwrap();
        let mut a = App::new();
        let main = window::Id::unique();
        a.main_window = Some(main);
        a.replace_physical(physical::Workspace::open(&path).unwrap());
        send(&mut a, Msg::Focus(main));
        (a, main, tmp)
    }
    fn renderer() -> Renderer {
        Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::MONOSPACE,
            iced_core::Pixels(14.),
        ))
    }
    const STEP:&str="ISO-10303-21;HEADER;FILE_DESCRIPTION(('NODALAB test'),'2;1');ENDSEC;DATA;
        #1=SHAPE_REPRESENTATION('',(#2),#30);#2=FACETED_BREP('',#3);
        #3=CLOSED_SHELL('',(#4));#4=FACE('',(#5));#5=FACE_OUTER_BOUND('',#6,.T.);
        #6=POLY_LOOP('',(#7,#8,#9));#7=CARTESIAN_POINT('',(0.,0.,0.));
        #8=CARTESIAN_POINT('',(10.,0.,0.));#9=CARTESIAN_POINT('',(0.,2.,3.));
        #30=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#31)) REPRESENTATION_CONTEXT('',''));
        #31=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));ENDSEC;END-ISO-10303-21;";

    #[test]
    fn pcb_model_window_context_properties_actual_widgets_and_ticketed_step() {
        let (mut a, main, tmp) = fixture();
        let mut r = renderer();
        let original = board(&a);
        send(&mut a, Msg::Physical(E::Preview3d));
        let assembly = a.pcb3d_window().unwrap();
        let context = right_click(&a, main, &mut r);
        assert!(matches!(
            context,
            Msg::Physical(E::Properties(P::Context(0, _)))
        ));
        send(&mut a, context);
        assert!(mounted(&a, main, "pcb-context-model", &mut r));
        render(&a, main, &mut r, "pcb32-right-click.png");
        let props = click(&a, main, &mut r, "pcb-context-properties");
        send(&mut a, props);
        for id in [
            "pcb-properties-footprint",
            "pcb-properties-x",
            "pcb-properties-y",
            "pcb-properties-angle",
            "pcb-properties-value",
            "pcb-properties-side",
        ] {
            assert!(mounted(&a, main, id, &mut r), "{id}");
        }
        render(&a, main, &mut r, "pcb32-properties.png");
        let edit = click(&a, main, &mut r, "pcb-properties-model");
        assert!(matches!(edit, Msg::Physical(E::Properties(P::EditModel))));
        send(&mut a, edit);
        let model = a.pcb_model_window().unwrap();
        assert_ne!(model, main);
        assert_ne!(model, assembly);
        assert!(a.title(model).contains("R1"));
        assert!(mounted(&a, main, "drawing", &mut r));
        assert!(!mounted(&a, main, "pcb-3d-viewport", &mut r));
        assert!(mounted(&a, model, "pcb-3d-viewport", &mut r));
        assert!(mounted(&a, assembly, "pcb-3d-viewport", &mut r));
        assert!(!mounted(&a, assembly, "pcb-model-browse", &mut r));
        let model_front = click(&a, model, &mut r, "pcb-3d-front");
        let assembly_back = click(&a, assembly, &mut r, "pcb-3d-back");
        assert!(
            matches!(model_front,Msg::PcbModelCamera(id,physical::View3dAction::Front) if id==model)
        );
        assert!(
            matches!(assembly_back,Msg::Pcb3d(id,physical::View3dAction::Back) if id==assembly)
        );
        send(&mut a, model_front);
        send(&mut a, assembly_back);
        send(&mut a, Msg::PcbModelReady(model));
        send(&mut a, Msg::Focus(model));

        let browse = click(&a, model, &mut r, "pcb-model-browse");
        assert!(matches!(browse,Msg::PcbModel(id,Action::Browse) if id==model));
        send(&mut a, browse); // external picker task not executed in offscreen test
        let ticket = a.pcb_model.as_ref().unwrap().ticket;
        let file = tmp.path().join("temporary.STEP");
        std::fs::write(&file, STEP).unwrap();
        send(
            &mut a,
            Msg::PcbModelPicked(assembly, ticket, Some(file.clone())),
        );
        send(
            &mut a,
            Msg::PcbModelPicked(model, ticket.wrapping_add(1), Some(file.clone())),
        );
        assert!(!a.pcb_model_dirty());
        assert_eq!(a.pcb_model.as_ref().unwrap().picker, Some(ticket));
        send(&mut a, Msg::PcbModelPicked(model, ticket, Some(file)));
        send(&mut a, Msg::PcbModel(model, Action::Pose(0, "1.25".into())));
        assert!(a.pcb_model_dirty());
        assert_eq!(board(&a), original);
        render(&a, model, &mut r, "pcb32-detached-step.png");
        assert!(a.menu_items("edit").is_empty());
        send(&mut a, Msg::WindowShortcut(model, Box::new(Msg::Undo)));
        assert_eq!(board(&a), original);
        let approve = click(&a, model, &mut r, "pcb-model-ok");
        send(&mut a, Msg::WorkspaceSelect(Kind::Schematic));
        send(&mut a, approve);
        assert_eq!(a.active_workspace(), Some(Kind::Schematic));
        assert!(a.pcb_model_window().is_none());
        assert_eq!(a.pcb3d_window(), Some(assembly));
        assert_eq!(
            board(&a)["footprints"][0]["model_3d"]["name"],
            "temporary.STEP"
        );
        assert_eq!(
            board(&a)["footprints"][0]["model_3d"]["offset"],
            json!([1.25, 0., 0.])
        );
        send(&mut a, Msg::WorkspaceSelect(Kind::Pcb));
        send(&mut a, Msg::Focus(main));
        send(&mut a, Msg::WindowShortcut(main, Box::new(Msg::Undo)));
        assert_eq!(board(&a), original);
    }

    #[test]
    fn pcb_model_window_m_and_context_keep_one_and_close_refuses_stale_callbacks() {
        let (mut a, main, _tmp) = fixture();
        let mut r = renderer();
        let original = board(&a);
        let context = right_click(&a, main, &mut r);
        send(&mut a, context);
        let menu = click(&a, main, &mut r, "pcb-context-model");
        assert!(matches!(
            menu,
            Msg::Physical(E::Properties(P::ContextModel(0)))
        ));
        send(&mut a, menu);
        let model = a.pcb_model_window().unwrap();
        let identity = keypad::identity(
            &keyboard::Key::Character("m".into()),
            keyboard::Location::Standard,
        )
        .unwrap();
        send(&mut a, Msg::KeyDown(main, "M".into(), identity.clone()));
        assert_eq!(a.pcb_model_window(), Some(model));
        send(&mut a, Msg::PcbModel(model, Action::Remove));
        assert!(a.pcb_model_dirty());
        assert_eq!(board(&a), original);
        send(&mut a, Msg::WindowClose(model));
        assert!(a.pcb_model_window().is_none());
        assert_eq!(board(&a), original);
        send(&mut a, Msg::KeyDown(main, "M".into(), identity));
        let new = a.pcb_model_window().unwrap();
        assert_ne!(new, model);
        send(&mut a, Msg::PcbModel(model, Action::Remove));
        send(
            &mut a,
            Msg::PcbModelPicked(model, 1, Some(PathBuf::from("/not/a/user/file.stp"))),
        );
        send(&mut a, Msg::WindowShortcut(model, Box::new(Msg::Undo)));
        assert_eq!(a.pcb_model_window(), Some(new));
        assert!(!a.pcb_model_dirty());
        send(&mut a, Msg::PcbModel(new, Action::Pose(1, "3".into())));
        a.workspaces.confirm_in_tests = Some(false);
        send(&mut a, Msg::WorkspaceClose(Kind::Pcb));
        assert_eq!(a.pcb_model_window(), Some(new));
        a.workspaces.confirm_in_tests = Some(true);
        send(&mut a, Msg::WorkspaceClose(Kind::Pcb));
        assert!(a.pcb_model_window().is_none());
        assert!(a.physical_editor(Kind::Pcb).is_none());
        send(&mut a, Msg::PcbModelReady(new));
        assert!(a.pcb_model_window().is_none());
    }

    #[test]
    fn pcb_model_window_ignores_a_stale_alignment_after_main_footprint_edit() {
        let (mut a, _main, _tmp) = fixture();
        let old = board(&a);
        let center = center(&a);
        send(&mut a, Msg::Physical(E::Click(center)));
        send(&mut a, Msg::Hotkey("M".into()));
        let model = a.pcb_model_window().unwrap();
        send(&mut a, Msg::PcbModel(model, Action::Pose(0, "1.25".into())));
        for action in [P::Open(0), P::Field(2, "20".to_owned()), P::Apply] {
            send(&mut a, Msg::Physical(E::Properties(action)));
        }
        assert_eq!(board(&a)["footprints"][0]["angle"].as_f64(), Some(20.));
        send(&mut a, Msg::PcbModel(model, Action::Apply));
        assert_eq!(a.pcb_model_window(), Some(model));
        assert_eq!(
            board(&a)["footprints"][0]["model_3d"],
            old["footprints"][0]["model_3d"]
        );
    }
}
