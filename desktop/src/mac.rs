use super::*;
use iced::futures::channel::mpsc;
use std::sync::OnceLock;

static EVENTS: OnceLock<mpsc::UnboundedSender<Msg>> = OnceLock::new();
static PENDING_FILES: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
pub fn register_documents() {
    extern "C" fn receive_file(path: *const std::ffi::c_char) {
        use std::os::unix::ffi::OsStrExt;
        if path.is_null() {
            return;
        }
        // AppKit lends the NUL-terminated path only during this callback.
        let bytes = unsafe { std::ffi::CStr::from_ptr(path) }.to_bytes();
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
        let Ok(mut pending) = PENDING_FILES.lock() else {
            return;
        };
        if let Some(sender) = EVENTS.get() {
            let _ = sender.unbounded_send(Msg::File(path));
        } else {
            pending.push(path)
        }
    }
    unsafe { nodalab_documents(receive_file) }
}
pub fn events() -> mpsc::UnboundedReceiver<Msg> {
    let (tx, rx) = mpsc::unbounded();
    let mut pending = PENDING_FILES.lock().unwrap();
    for path in pending.drain(..) {
        let _ = tx.unbounded_send(Msg::File(path));
    }
    let _ = EVENTS.set(tx);
    rx
}
// Both AppKit and the Iced canvas renderer run on the main thread. Use the
// actual painted bounds, not an asynchronous widget query for every event.
thread_local! {
    static CANVAS: std::cell::Cell<Option<iced::Rectangle>> = const { std::cell::Cell::new(None) };
    static PCB3D_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PCB3D_WINDOW: std::cell::Cell<Option<window::Id>>=const{std::cell::Cell::new(None)};
    static PCB3D_PRESENTED: std::cell::Cell<Option<window::Id>>=const{std::cell::Cell::new(None)};
    static PCB3D_WINDOW_CANVAS: std::cell::Cell<Option<iced::Rectangle>>=const{std::cell::Cell::new(None)};
    static PCB_MODEL_WINDOW: std::cell::Cell<Option<window::Id>>=const{std::cell::Cell::new(None)};
    static PCB_MODEL_PRESENTED: std::cell::Cell<Option<window::Id>>=const{std::cell::Cell::new(None)};
    static PCB_MODEL_CANVAS: std::cell::Cell<Option<iced::Rectangle>>=const{std::cell::Cell::new(None)};
    static PCB3D_CANVAS: std::cell::Cell<Option<iced::Rectangle>> = const { std::cell::Cell::new(None) };
    static BREADBOARD_ACTIVE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static NAVIGATION_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BODE_SHEET: std::cell::Cell<Option<window::Id>> = const { std::cell::Cell::new(None) };
    static BODE_PLOTS: std::cell::Cell<[Option<iced::Rectangle>;4]> = const {std::cell::Cell::new([None;4])};
    static POWER_SHEET: std::cell::Cell<Option<window::Id>> = const { std::cell::Cell::new(None) };
    static POWER_CHART: std::cell::Cell<Option<PowerHit>> = const { std::cell::Cell::new(None) };
}
pub fn pcb3d_canvas(bounds: iced::Rectangle) {
    if PCB3D_ACTIVE.get() {
        PCB3D_CANVAS.set(Some(bounds));
    }
}
pub fn pcb3d_window_canvas(id: window::Id, bounds: iced::Rectangle) {
    if PCB3D_WINDOW.get() == Some(id) {
        PCB3D_WINDOW_CANVAS.set(Some(bounds));
    }
}
pub fn pcb_model_window_canvas(id: window::Id, bounds: iced::Rectangle) {
    if PCB_MODEL_WINDOW.get() == Some(id) {
        PCB_MODEL_CANVAS.set(Some(bounds));
    }
}
pub fn canvas(bounds: Option<iced::Rectangle>) {
    CANVAS.set(bounds);
}
#[derive(Clone, Copy)]
struct PowerHit {
    id: window::Id,
    bounds: iced::Rectangle,
    base: iced::Point,
}

pub fn power_chart(
    id: window::Id,
    bounds: iced::Rectangle,
    base: iced::Point,
    cursor: iced::mouse::Cursor,
) {
    // Iced marks the base widget cursor unavailable under an overlay (for
    // example the scrollable Decimals menu), even inside the plot bounds.
    POWER_CHART.set(cursor.position().map(|_| PowerHit { id, bounds, base }));
}

pub fn power_scroll_scale() -> f32 {
    // The Canvas receives winit pixel deltas. Match its backing scale to
    // recover the actual movement in the same points as Iced's layout.
    unsafe { nodalab_power_backing_scale() as f32 }
}

pub fn bode_chart(id: window::Id, index: usize, bounds: iced::Rectangle, active: bool) {
    if BODE_SHEET.get() != Some(id) {
        return;
    }
    let mut plots = BODE_PLOTS.get();
    if index == 0 {
        plots.fill(None);
    }
    if let Some(slot) = plots.get_mut(index) {
        *slot = active.then_some(bounds);
    }
    BODE_PLOTS.set(plots);
}

pub fn update_navigation(app: &App) {
    if PCB3D_WINDOW.replace(app.pcb3d_window()) != app.pcb3d_window() {
        PCB3D_WINDOW_CANVAS.set(None);
    }
    if PCB_MODEL_WINDOW.replace(app.pcb_model_window()) != app.pcb_model_window() {
        PCB_MODEL_CANVAS.set(None);
    }
    let breadboard = !app.home && app.physical.is_none() && app.bench.is_some();
    if BREADBOARD_ACTIVE.replace(breadboard) != breadboard {
        CANVAS.set(None);
    }
    let pcb3d = !app.home && app.physical.as_ref().is_some_and(|w| w.viewing_3d());
    if PCB3D_ACTIVE.replace(pcb3d) != pcb3d {
        PCB3D_CANVAS.set(None);
        CANVAS.set(None);
    }
    let bode = app.dialog.as_ref().and_then(|d| d.bode_window());
    if BODE_SHEET.replace(bode) != bode {
        BODE_PLOTS.set([None; 4]);
    }
    let power = app.dialog.as_ref().and_then(|dialog| dialog.power_window());
    if POWER_SHEET.replace(power) != power {
        POWER_CHART.set(None);
    }
    // Modals and inline overlays must receive their own scroll events. Actual
    // editor bounds continue to come from the last canvas layout.
    NAVIGATION_ENABLED.set(
        !app.home
            && !app
                .physical
                .as_ref()
                .is_some_and(physical::Workspace::footprint_properties_active)
            && app.pcb_setup.is_none()
            && !app.preferences
            && app.hardware_dialog().is_none()
            && app.menu.is_none()
            && app
                .dialog
                .as_ref()
                .is_none_or(|d| d.is_serial() || d.is_rtl())
            && !app
                .panels
                .iter()
                .any(|panel| !panels::instrument(&panel.kind)),
    );
}
extern "C" fn receive(group: i32, index: i32, delta: f64, x: f64, y: f64) -> i32 {
    if (-6..=-4).contains(&group)
        || group == -3 && (matches!(index, 2 | 4) || index == 0 && PCB3D_ACTIVE.get())
    {
        return match pcb3d_relay(group, index, delta, x, y) {
            ChartRelay::Hit if group == -3 => 2,
            ChartRelay::Hit => 1,
            ChartRelay::Message(msg) => publish(msg),
            ChartRelay::Miss => 0,
        };
    }
    if index == 1 && group < 0 {
        return match chart_relay(group, delta, x, y) {
            ChartRelay::Hit => 1,
            ChartRelay::Message(msg) => publish(msg),
            ChartRelay::Miss => 0,
        };
    }
    let p = iced::Point::new(x as f32, y as f32);
    let active_bounds = || NAVIGATION_ENABLED.get().then(|| CANVAS.get()).flatten();
    let msg = match group {
        -7 if index == 0
            && BREADBOARD_ACTIVE.get()
            && delta.is_finite()
            && active_bounds().is_some_and(|b| b.contains(p)) =>
        {
            Msg::Breadboard(breadboard::Action::Camera(
                -delta.to_radians() as f32,
                0.,
                1.,
            ))
        }
        -7 => return 0,
        -3 => return i32::from(active_bounds().is_some_and(|b| b.contains(p))),
        -2 if x.is_finite() && y.is_finite() && active_bounds().is_some() => {
            Msg::ScrollPad((x, y), active_bounds())
        }
        -1 if delta.is_finite() && active_bounds().is_some_and(|b| b.contains(p)) => {
            Msg::Magnify(delta, p, active_bounds())
        }
        -2 | -1 => return 0,
        _ => {
            let Some(key) = GROUPS.get(group as usize) else {
                return 0;
            };
            Msg::Command(key, index as usize)
        }
    };
    publish(msg)
}
fn pcb3d_relay(group: i32, index: i32, delta: f64, x: f64, y: f64) -> ChartRelay {
    use physical::View3dAction as A;
    let detached = index >= 2;
    let model = index >= 4;
    let id = if model {
        PCB_MODEL_WINDOW
            .get()
            .filter(|id| PCB_MODEL_PRESENTED.get() == Some(*id))
    } else {
        PCB3D_WINDOW
            .get()
            .filter(|id| detached && PCB3D_PRESENTED.get() == Some(*id))
    };
    if detached && id.is_none() || !detached && (!NAVIGATION_ENABLED.get() || !PCB3D_ACTIVE.get()) {
        return ChartRelay::Miss;
    }
    let Some(b) = (if model {
        PCB_MODEL_CANVAS.get()
    } else if detached {
        PCB3D_WINDOW_CANVAS.get()
    } else {
        PCB3D_CANVAS.get()
    }) else {
        return ChartRelay::Miss;
    };
    let index = index % 2;
    let p = iced::Point::new(x as f32, y as f32);
    if !p.x.is_finite() || !p.y.is_finite() || !delta.is_finite() {
        return ChartRelay::Miss;
    }
    // For scroll packets, x/y are movement (not a position); AppKit just
    // hit-tested the pointer in this same synchronous event callback.
    if group != -4 && !b.contains(p) {
        return ChartRelay::Miss;
    }
    let action = match group {
        -3 => return ChartRelay::Hit,
        -4 => {
            let scale = if index == 1 { 20. } else { 1. };
            let (px, py) = ((x * scale).trunc(), (y * scale).trunc());
            if px == 0. && py == 0. {
                // Sub-point touch movement falls back to eighths of a degree.
                let angle = |v: f64| {
                    if index == 1 {
                        (v * 10000.).trunc().clamp(-120., 120.) / 8.
                    } else {
                        (v * 2.).trunc() / 8.
                    }
                };
                A::Orbit(angle(x), angle(y))
            } else {
                A::Orbit(px * 0.55, py * 0.55)
            }
        }
        -5 if delta > -1. => A::Zoom(
            1. + delta,
            [f64::from(p.x - b.center_x()), f64::from(p.y - b.center_y())],
        ),
        // AppKit's clockwise convention is opposite to the viewer's yaw.
        -6 => A::Orbit(-delta, 0.),
        _ => return ChartRelay::Miss,
    };
    ChartRelay::Message(match id {
        Some(id) if model => Msg::PcbModelCamera(id, action),
        Some(id) => Msg::Pcb3d(id, action),
        None => Msg::Physical(physical::Event::View3d(action)),
    })
}

fn publish(msg: Msg) -> i32 {
    i32::from(
        EVENTS
            .get()
            .is_some_and(|sender| sender.unbounded_send(msg).is_ok()),
    )
}

enum ChartRelay {
    Hit,
    Miss,
    Message(Msg),
}

/// Native pinch -1 carries the actual pointer location. The separate -3
/// hit-test also stops the AppKit monitor from consuming unrelated events.
fn chart_relay(group: i32, delta: f64, x: f64, y: f64) -> ChartRelay {
    use dialogs::power_nav::Navigation;
    if let Some(id) = BODE_SHEET.get() {
        let point = iced::Point::new(x as f32, y as f32);
        let Some(bounds) = BODE_PLOTS
            .get()
            .into_iter()
            .flatten()
            .find(|b| b.contains(point))
        else {
            return ChartRelay::Miss;
        };
        return match group {
            -3 => ChartRelay::Hit,
            -1 if delta.is_finite() => ChartRelay::Message(Msg::Dialog(dialogs::Event::Bode(
                dialogs::sweep::Navigation::Pinch(
                    id,
                    ((x - f64::from(bounds.x)) / f64::from(bounds.width)).clamp(0., 1.),
                    (-delta).exp(),
                ),
            ))),
            _ => ChartRelay::Miss,
        };
    }
    let Some(PowerHit { id, bounds, base }) = POWER_CHART
        .get()
        .filter(|hit| POWER_SHEET.get() == Some(hit.id))
    else {
        return ChartRelay::Miss;
    };
    let p = iced::Point::new(x as f32, y as f32);
    if !p.x.is_finite() || !p.y.is_finite() {
        return ChartRelay::Miss;
    }
    let nav = match group {
        -3 if bounds.contains(p) => return ChartRelay::Hit,
        -1 if delta.is_finite() && bounds.contains(p) => Navigation::zoom_at(
            delta,
            iced::Point::new(p.x - bounds.x, p.y - bounds.y),
            base,
        ),
        _ => return ChartRelay::Miss,
    };
    ChartRelay::Message(Msg::Dialog(dialogs::Event::Plot(id, nav)))
}

pub fn attach(id: window::Id) -> Task<Msg> {
    window::run_with_handle(id, |handle| {
        if let window::raw_window_handle::RawWindowHandle::AppKit(mac) = handle.as_raw() {
            // The callback runs on the event-loop thread. The bridge keeps
            // only a weak window reference, never the borrowed view pointer.
            unsafe {
                nodalab_editor(mac.ns_view.as_ptr());
            }
        }
        Msg::Refresh
    })
}
pub fn present(id: window::Id, modal: bool) -> Task<Msg> {
    present_role(id, if modal { 1 } else { 2 })
}
pub fn present_pcb3d(id: window::Id) -> Task<Msg> {
    window::run_with_handle(id, move |handle| {
        if PCB3D_WINDOW.get() != Some(id) {
            // A close/replacement may have raced with NSWindow creation.
            return Msg::Pcb3dReady(id);
        }
        if let window::raw_window_handle::RawWindowHandle::AppKit(mac) = handle.as_raw() {
            PCB3D_PRESENTED.set(Some(id));
            unsafe {
                nodalab_panel(mac.ns_view.as_ptr(), 4);
            }
        }
        Msg::Focus(id)
    })
}
pub fn present_pcb_model(id: window::Id) -> Task<Msg> {
    window::run_with_handle(id, move |handle| {
        if PCB_MODEL_WINDOW.get() != Some(id) {
            return Msg::PcbModelReady(id);
        }
        if let window::raw_window_handle::RawWindowHandle::AppKit(mac) = handle.as_raw() {
            PCB_MODEL_PRESENTED.set(Some(id));
            unsafe { nodalab_panel(mac.ns_view.as_ptr(), 5) };
        }
        Msg::Focus(id)
    })
}
pub fn pick_pcb_model(id: window::Id, ticket: u64, picker: rfd::AsyncFileDialog) -> Task<Msg> {
    use window::raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
    };
    struct Parent<'a>(WindowHandle<'a>);
    impl HasWindowHandle for Parent<'_> {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Ok(self.0)
        }
    }
    impl HasDisplayHandle for Parent<'_> {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::appkit())
        }
    }
    // rfd creates/retains its NSWindow and starts the sheet before returning
    // the future. The borrowed AppKit handle never leaves this callback.
    window::run_with_handle(id, move |handle| {
        if PCB_MODEL_WINDOW.get() != Some(id) || PCB_MODEL_PRESENTED.get() != Some(id) {
            return None;
        }
        Some(picker.set_parent(&Parent(handle)).pick_file())
    })
    .then(move |future| match future {
        Some(future) => Task::perform(future, move |file| {
            Msg::PcbModelPicked(id, ticket, file.map(|file| file.path().to_owned()))
        }),
        None => Task::done(Msg::PcbModelPicked(id, ticket, None)),
    })
}

pub fn present_chart(id: window::Id) -> Task<Msg> {
    present_role(id, 3)
}
fn present_role(id: window::Id, role: i32) -> Task<Msg> {
    window::run_with_handle(id, move |handle| {
        if let window::raw_window_handle::RawWindowHandle::AppKit(mac) = handle.as_raw() {
            unsafe {
                nodalab_panel(mac.ns_view.as_ptr(), role);
            }
        }
        Msg::Focus(id)
    })
}
pub fn dismiss(id: window::Id) -> Task<Msg> {
    window::run_with_handle(id, move |handle| {
        if PCB3D_PRESENTED.get() == Some(id) {
            PCB3D_PRESENTED.set(None);
        }
        if PCB_MODEL_PRESENTED.get() == Some(id) {
            PCB_MODEL_PRESENTED.set(None);
        }
        if let window::raw_window_handle::RawWindowHandle::AppKit(mac) = handle.as_raw() {
            unsafe {
                nodalab_panel(mac.ns_view.as_ptr(), 0);
            }
        }
    })
    .then(move |()| window::close(id))
}
unsafe extern "C" {
    fn nodalab_documents(callback: extern "C" fn(*const std::ffi::c_char));
    fn nodalab_context(data: *const u8, len: usize);
    fn nodalab_panel(view: *mut std::ffi::c_void, role: i32);
    fn nodalab_editor(view: *mut std::ffi::c_void);
    fn nodalab_power_backing_scale() -> f64;
    fn nodalab_menu(
        data: *const u8,
        len: usize,
        send: extern "C" fn(i32, i32, f64, f64, f64) -> i32,
    );
}
const GROUPS: [&str; 8] = [
    "app",
    "file",
    "workspaces",
    "edit",
    "view",
    "tools",
    "context",
    "probes",
];
fn shortcut(msg: &Msg) -> &'static str {
    match msg {
        Msg::New => "n",
        Msg::Open => "o",
        Msg::Save => "s",
        Msg::SchematicPrint(false) => "p",
        Msg::SaveAs => "+s",
        Msg::Home => "+h",
        Msg::Schematic => "+e",
        Msg::Pcb => "+p",
        Msg::NewMask => "+i",
        Msg::AddSheet => "t",
        Msg::Undo => "z",
        Msg::Redo => "+z",
        Msg::SelectAll => "a",
        Msg::Copy => "c",
        Msg::Cut => "x",
        Msg::Paste => "v",
        Msg::Duplicate => "d",
        Msg::SpiceExchange(false) => "e",
        Msg::Rotate => "=",
        Msg::RotateLeft => "-",
        Msg::Fit => "0",
        Msg::Clear => "l",
        Msg::Clock => "k",
        Msg::Preferences => ",",
        Msg::Close => "q",
        Msg::Properties => "i",
        _ => "",
    }
}
fn menu_sections(a: &App) -> Vec<Value> {
    let t = |en, es| a.tr(en, es);
    let mut menus = vec![];
    for (section, (key, title)) in GROUPS
        .iter()
        .zip([
            "NODALAB",
            t("File", "Archivo"),
            t("Workspaces", "Espacios"),
            t("Edit", "Editar"),
            t("View", "Ver"),
            if a.physical.as_ref().is_some_and(|w| w.mask) {
                t("Microelectronics", "Microelectrónica")
            } else {
                t("Tools", "Herramientas")
            },
        ])
        .enumerate()
    {
        if (a.home && section > 2) || (a.pcb_aux_focused() && section > 1) {
            continue;
        }
        let mut items = vec![];
        if section == 0 {
            items.push(json!([t("About NODALAB", "Acerca de NODALAB"), "", -5]));
            items.push(json!([t("Hide NODALAB", "Ocultar NODALAB"), "h", -2]));
        }
        for (index, (label, msg)) in a.menu_items(key).iter().enumerate() {
            items.push(json!([
                label,
                shortcut(msg),
                section * 100 + index,
                a.menu_checked(msg)
            ]));
        }
        if section == 1 {
            items.push(json!([t("Close window", "Cerrar ventana"), "w", -1]));
        }
        menus.push(json!([title, items]));
    }
    menus.push(json!([
        t("Window", "Ventana"),
        [[t("Minimize", "Minimizar"), "m", -3], ["Zoom", "", -4]]
    ]));
    menus
}

pub fn install(a: &App) {
    let bytes = serde_json::to_vec(&menu_sections(a)).unwrap();
    // AppKit copies the buffer synchronously, and receive has static lifetime.
    unsafe {
        nodalab_menu(bytes.as_ptr(), bytes.len(), receive);
    }
}

pub fn context(app: &App) {
    let Some(i) = app.selected() else {
        return;
    };
    let probes = list(&parts(app.sheet())[i], "probes");
    let items = |group: &str| {
        let id = GROUPS.iter().position(|k| *k == group).unwrap();
        app.menu_items(group)
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let checked = matches!(&msg,Msg::Probe(k) if probes.contains(&json!(k)));
                json!([
                    label,
                    id * 100 + index,
                    checked,
                    matches!(msg, Msg::Menu("probes", ..))
                ])
            })
            .collect::<Vec<_>>()
    };
    let bytes = serde_json::to_vec(&[items("context"), items("probes")]).unwrap();
    unsafe {
        nodalab_context(bytes.as_ptr(), bytes.len());
    }
}

#[test]
fn native_menu_routes_match_the_active_workspace() {
    let mut a = App::new();
    a.english = true;
    for space in ["home", "schematic", "pcb", "micro"] {
        a.home = space == "home";
        a.physical = match space {
            "pcb" => Some(physical::Workspace::new_pcb().unwrap()),
            "micro" => Some(physical::Workspace::new_mask().unwrap()),
            _ => None,
        };
        let sections = menu_sections(&a);
        assert_eq!(sections.len(), if a.home { 4 } else { 7 });
        assert_eq!(sections.last().unwrap()[0], "Window");
        let mut shortcuts = std::collections::HashSet::new();
        for section in &sections {
            for item in section[1].as_array().unwrap() {
                let key = item[1].as_str().unwrap();
                assert!(key.is_empty() || shortcuts.insert(key), "{space}: {key}");
                let tag = item[2].as_i64().unwrap();
                if tag >= 0 {
                    let (section, index) = (tag as usize / 100, tag as usize % 100);
                    assert_eq!(item[0], a.menu_items(GROUPS[section])[index].0);
                }
            }
        }
        let labels = serde_json::to_string(&sections).unwrap();
        // Routing lives in the real PCB toolbar rather than in any native menu.
        assert!(!labels.contains("Route track"));
        assert_eq!(labels.contains("3D View"), space == "pcb");
        assert_eq!(labels.contains("MOS…"), space == "micro");
        assert!(!labels.contains("NMOS") && !labels.contains("PMOS"));
        if !a.home {
            for key in ["=", "-", "s", "+s", "n", "a", "0", "z", "+z"] {
                assert!(shortcuts.contains(key), "{space}: missing {key}");
            }
        }
        assert_eq!(labels.contains("Transient"), space == "schematic");
        assert!(!labels.contains("Examples"));
        assert!(!labels.contains("Simulate / Stop"));
        println!("{space} {labels}");
    }
}

#[test]
fn trackpad_monitor_does_not_capture_outside_the_editor_or_under_preferences() {
    let mut app = App::new();
    let b = iced::Rectangle {
        x: 36.,
        y: 64.,
        width: 650.,
        height: 420.,
    };
    canvas(Some(b));
    update_navigation(&app);
    assert_eq!(receive(-3, 0, 0., 300., 240.), 0);
    app.home = false;
    update_navigation(&app);
    assert_eq!(receive(-3, 0, 0., 300., 240.), 1);
    assert_eq!(receive(-3, 0, 0., 800., 240.), 0);
    app.preferences = true;
    update_navigation(&app);
    assert_eq!(receive(-3, 0, 0., 300., 240.), 0);
    canvas(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialogs::power_nav::Navigation;
    use iced::{Point, Rectangle, Vector};

    #[test]
    fn pcb3d_appkit_orbit_pinch_twist_and_momentum_are_scoped_to_the_live_view() {
        type Dispatch = extern "C" fn(i32, i32, f64, f64, f64) -> i32;
        unsafe extern "C" {
            fn nodalab_pcb_input(
                emit: Dispatch,
                kind: i32,
                cancelled: i32,
                live: i32,
                precise: i32,
                phased: i32,
                momentum: i32,
                delta: f64,
                x: f64,
                y: f64,
                dx: f64,
                dy: f64,
            ) -> i32;
        }
        thread_local! {
            static OUT: std::cell::RefCell<Vec<Msg>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        extern "C" fn route(k: i32, i: i32, d: f64, x: f64, y: f64) -> i32 {
            if let ChartRelay::Message(msg) = pcb3d_relay(k, i + 2, d, x, y) {
                OUT.with_borrow_mut(|v| v.push(msg));
                1
            } else {
                0
            }
        }
        let mut app = App::new();
        app.replace_physical(physical::Workspace::new_pcb().unwrap());
        let b = Rectangle {
            x: 50.,
            y: 40.,
            width: 640.,
            height: 480.,
        };
        canvas(Some(b)); // PCB layout must never receive the detached viewer's wheel.
        let _ = app.update(Msg::Physical(physical::Event::Preview3d));
        let id = app.pcb3d_window().unwrap();
        assert_eq!(receive(-3, 2, 0., 190., 140.), 0);
        pcb3d_window_canvas(window::Id::unique(), b);
        assert_eq!(receive(-3, 2, 0., 190., 140.), 0);
        pcb3d_window_canvas(id, b);
        PCB3D_PRESENTED.set(Some(window::Id::unique()));
        assert_eq!(
            receive(-3, 2, 0., 190., 140.),
            0,
            "an old host window cannot steer a new preview"
        );
        PCB3D_PRESENTED.set(Some(id));
        assert_eq!(receive(-3, 2, 0., 49., 140.), 0);
        assert_eq!(receive(-3, 2, 0., 190., 140.), 2);
        assert_eq!(receive(-3, 0, 0., 190., 140.), 1);
        let inject = |kind, cancelled, active, precise, momentum, amount| unsafe {
            nodalab_pcb_input(
                route, kind, cancelled, active, precise, precise, momentum, amount, 190., 140.,
                18., 12.,
            )
        };
        assert_eq!(inject(-4, 0, 1, 1, 0, 0.), 1);
        assert_eq!(inject(-4, 0, 1, 1, 1, 0.), 1); // must consume without orbit
        assert_eq!(inject(-4, 1, 1, 1, 0, 0.), 1);
        assert_eq!(inject(-4, 0, 1, 0, 0, 0.), 0); // standard mouse wheel -> canvas
        assert_eq!(inject(-5, 0, 1, 0, 0, 0.25), 1);
        assert_eq!(inject(-6, 0, 1, 0, 0, -12.), 1); // AppKit -12 = clockwise +12
        assert_eq!(inject(-5, 0, 0, 0, 0, 0.25), 1); // inert begin/end
        let msgs = OUT.with_borrow_mut(std::mem::take);
        assert_eq!(msgs.len(), 3);
        for m in msgs {
            let _ = app.update(m);
        }
        let cam = app.pcb3d_test_camera();
        assert!((cam[0] - 356.9).abs() < 1e-9 && (cam[1] - 45.6).abs() < 1e-9);
        assert_eq!(&cam[2..], &[1.25, 45., 35.]); // anchor relative to 3D viewport, not window
        app.preferences = true;
        update_navigation(&app);
        assert_eq!(receive(-3, 0, 0., 190., 140.), 0);
        assert_eq!(receive(-3, 2, 0., 190., 140.), 2);
        app.preferences = false;
        let _ = app.update(Msg::WindowClose(id));
        assert!(matches!(
            pcb3d_relay(-5, 2, 0.25, 190., 140.),
            ChartRelay::Miss
        ));
        assert_eq!(receive(-3, 2, 0., 190., 140.), 0);
        assert_eq!(receive(-3, 0, 0., 190., 140.), 1);
    }

    #[test]
    fn pcb_model_window_native_hit_test_keeps_assembly_and_step_separate() {
        use physical::View3dAction as A;
        let assembly = window::Id::unique();
        let model = window::Id::unique();
        let old = window::Id::unique();
        let sample = Rectangle {
            x: 340.,
            y: 20.,
            width: 400.,
            height: 320.,
        };
        PCB3D_WINDOW.set(Some(assembly));
        PCB3D_PRESENTED.set(Some(assembly));
        pcb3d_window_canvas(assembly, Rectangle { x: 0., ..sample });
        PCB_MODEL_WINDOW.set(Some(model));
        PCB_MODEL_PRESENTED.set(Some(old));
        pcb_model_window_canvas(old, sample);
        assert_eq!(receive(-3, 4, 0., 400., 140.), 0);
        pcb_model_window_canvas(model, sample);
        assert_eq!(receive(-3, 4, 0., 400., 140.), 0);
        PCB_MODEL_PRESENTED.set(Some(model));
        assert_eq!(receive(-3, 4, 0., 400., 140.), 2);
        assert_eq!(receive(-3, 4, 0., 120., 140.), 0);
        assert_eq!(receive(-3, 2, 0., 120., 140.), 2);
        assert!(matches!(pcb3d_relay(-5,4,0.25,400.,140.),
            ChartRelay::Message(Msg::PcbModelCamera(id,A::Zoom(factor,[-140.,-40.])))
                if id==model && factor==1.25));
        assert!(matches!(pcb3d_relay(-6,2,10.,120.,140.),
            ChartRelay::Message(Msg::Pcb3d(id,A::Orbit(-10.,0.))) if id==assembly));
        PCB_MODEL_WINDOW.set(None);
        assert_eq!(receive(-3, 4, 0., 400., 140.), 0);
        assert_eq!(receive(-3, 2, 0., 120., 140.), 2);
    }

    #[test]
    fn bode_pinch_uses_current_graph_and_rejects_stale_windows() {
        let mut app = App::new();
        app.load(
            parse(include_bytes!("../../examples/active-filters.csin")).unwrap(),
            "test.csin".into(),
        );
        let _ = app.update(Msg::Show(dialogs::Kind::Bode));
        let id = app.dialog.as_ref().unwrap().id;
        let bounds = Rectangle {
            x: 100.,
            y: 200.,
            width: 400.,
            height: 300.,
        };
        bode_chart(id, 0, bounds, true);
        assert!(
            matches!(chart_relay(-1,0.25,200.,210.),ChartRelay::Message(Msg::Dialog(dialogs::Event::Bode(dialogs::sweep::Navigation::Pinch(i,0.25,f)))) if i==id && f<1.)
        );
        assert!(matches!(chart_relay(-3, 0., 90., 210.), ChartRelay::Miss));
        let _ = app.update(Msg::Dismiss);
        bode_chart(id, 0, bounds, true);
        assert!(matches!(
            chart_relay(-1, 0.25, 200., 210.),
            ChartRelay::Miss
        ));
    }
    #[test]
    fn power_chart_native_route_limits_gestures_to_current_plotted_sheet() {
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../examples/power-factor.csin")).unwrap(),
            "power-test.csin".into(),
        );
        let _ = a.update(Msg::Show(dialogs::Kind::Power));
        let id = a.dialog.as_ref().unwrap().id;
        let bounds = Rectangle {
            x: 20.,
            y: 100.,
            width: 250.,
            height: 190.,
        };
        let cursor = iced::mouse::Cursor::Available(Point::new(80., 160.));
        power_chart(id, bounds, Point::new(60., 50.), cursor);
        assert!(matches!(chart_relay(-3, 0., 80., 160.), ChartRelay::Hit));
        assert!(matches!(chart_relay(-3, 0., 80., 96.), ChartRelay::Miss));
        assert!(matches!(chart_relay(-3, 0., 280., 160.), ChartRelay::Miss));
        assert!(matches!(chart_relay(-1, 0.18, 96., 167.),
            ChartRelay::Message(Msg::Dialog(dialogs::Event::Plot(target, Navigation::ZoomAt { log_factor: 0.18, pivot: Vector { x: 16., y: 17. } })))
                if target == id));
        assert!(matches!(chart_relay(-1, 0.18, 80., 96.), ChartRelay::Miss));
        power_chart(
            id,
            bounds,
            Point::new(60., 50.),
            iced::mouse::Cursor::Unavailable,
        ); // open combo menu
        assert!(matches!(chart_relay(-1, 0.18, 96., 167.), ChartRelay::Miss));
        let _ = a.update(Msg::Dismiss);
        let _ = a.update(Msg::Show(dialogs::Kind::Bode));
        power_chart(id, bounds, Point::new(60., 50.), cursor); // late render from dismissed sheet
        assert!(matches!(chart_relay(-3, 0., 80., 160.), ChartRelay::Miss));
        assert!(matches!(chart_relay(-1, 0.18, 96., 167.), ChartRelay::Miss));
    }
}

#[test]
fn schematic_view_items_report_checkmarks_without_changing_shortcuts() {
    let mut a = App::new();
    a.home = false;
    a.english = true;
    let view = |a: &App, title: &str| {
        menu_sections(a)[4][1]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item[0] == title)
            .unwrap()[3]
            .as_bool()
            .unwrap()
    };
    assert!(view(&a, "Snap to Grid"));
    assert!(!view(&a, "Touch Mode"));
    let _ = a.update(Msg::SnapGrid);
    a.set_touch_mode(true, None);
    assert!(!view(&a, "Snap to Grid"));
    assert!(view(&a, "Touch Mode"));
    assert_eq!(shortcut(&Msg::Home), "+h");
    assert!(
        menu_sections(&a)[0][1]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item[0] == "Hide NODALAB" && item[1] == "h" && item[2] == -2)
    );
}
