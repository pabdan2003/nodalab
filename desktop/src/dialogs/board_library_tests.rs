//! Optional board libraries are a placement source, not firmware authority.
//! Construct dist-info metadata from the in-tree packages; never load a backend.
use super::*;
use std::{fs, path::Path};

const AVR: &str = include_str!("../../../backends/nodalab-avr-backend/pyproject.toml");
const PICO: &str = include_str!("../../../backends/nodalab-rp2040-backend/pyproject.toml");

fn plugin_fixture(profile: &Path, name: &str, manifest: &str) {
    let dest = profile
        .join("libraries")
        .join(format!("{name}-0.1.dist-info"));
    fs::create_dir_all(&dest).unwrap();
    fs::write(
        dest.join("METADATA"),
        format!("Name: {name}\nVersion: 0.1\n"),
    )
    .unwrap();
    let (_, section) = manifest
        .split_once("[project.entry-points.\"nodalab.backends\"]")
        .unwrap();
    let entries = section
        .lines()
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| line.split_once('='))
        .map(|(name, target)| format!("{} = {}\n", name.trim(), target.trim().trim_matches('"')))
        .collect::<String>();
    fs::write(
        dest.join("entry_points.txt"),
        format!("[nodalab.backends]\n{entries}"),
    )
    .unwrap();
}
fn board_ids(a: &App, menu: &str) -> Vec<&'static str> {
    a.menu_items(menu)
        .into_iter()
        .filter_map(|(_, action)| match action {
            Msg::Tool(Tool::Place(kind)) if boards::TYPES.contains(&kind) => Some(kind),
            _ => None,
        })
        .collect()
}

#[test]
fn optional_boards_follow_installed_profiles_in_library_and_search_never_tools() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    let read = || preferences::package_inventory(&profile.join("libraries"));
    let mut a = App::new();
    let _ = a.update(Msg::New);
    a.appearance.packages = read();
    for key in ["external", "tools", "search"] {
        assert!(board_ids(&a, key).is_empty());
    }
    plugin_fixture(profile, "nodalab-rp2040-backend", PICO);
    a.appearance.packages = read();
    assert_eq!(board_ids(&a, "external"), ["RP2040"]);
    assert_eq!(board_ids(&a, "search"), ["RP2040"]);
    assert!(board_ids(&a, "tools").is_empty());
    plugin_fixture(profile, "nodalab-avr-backend", AVR);
    a.appearance.packages = read();
    let all = [
        "AVR_328P_STANDARD",
        "AVR_2560_EXTENDED",
        "AVR_328P_COMPACT",
        "RP2040",
        "AVR_32U4_USB",
    ];
    assert_eq!(board_ids(&a, "external"), all);
    assert_eq!(board_ids(&a, "search"), all);
    assert!(board_ids(&a, "tools").is_empty());
    assert!(
        a.menu_items("external")
            .iter()
            .any(|(label, _)| label == "▣92   Max 2560")
    );
    a.filter = "mini".into();
    assert_eq!(board_ids(&a, "search"), ["AVR_328P_COMPACT"]);
    plugin_fixture(profile, "conflicting-provider", PICO);
    a.appearance.packages = read();
    assert_eq!(board_ids(&a, "external").len(), 4);
    assert!(!board_ids(&a, "external").contains(&"RP2040"));
    let _ = a.update(Msg::Show(Kind::Picker("external")));
    let dialog = a.dialog.as_ref().unwrap();
    assert_eq!(dialog.picker_rows().count(), 4);
    let _ = a.update(msg(Event::Item(picker::Item::Catalog("AVR_2560_EXTENDED"))));
    let _ = a.update(msg(Event::Accept));
    assert_eq!(a.tool, Tool::Place("AVR_2560_EXTENDED"));
    let _ = a.update(Msg::Place("AVR_2560_EXTENDED", (100., 80.)));
    let placed = parts(a.sheet())[0].clone();
    assert_eq!(placed["external_backend"], "avr-2560-extended");
    let (_, rect) = preview::sample("AVR_2560_EXTENDED");
    let (preview, _) = preview::sample("AVR_2560_EXTENDED");
    assert_eq!(
        preview["external_definition"],
        placed["external_definition"]
    );
    assert!(rect[3] > 400.);
    let saved = serde_json::to_vec(&*a.doc).unwrap();
    // Opening this project on a fresh installation preserves its pins and appearance.
    let mut clean = App::new();
    clean.appearance.packages = Default::default();
    clean.load(
        document::parse(&saved).unwrap(),
        "archived-board.csin".into(),
    );
    assert_eq!(parts(clean.sheet())[0], placed);
    assert_eq!(
        boards::geometry(&parts(clean.sheet())[0])
            .unwrap()
            .pins
            .len(),
        92
    );
    assert!(board_ids(&clean, "external").is_empty());
}

#[cfg(target_os = "macos")]
mod iced_ui {
    use super::*;
    use iced_core::{
        Font, Pixels, Size,
        widget::{Id, Operation},
    };
    use iced_runtime::{UserInterface, user_interface::Cache};
    #[derive(Default)]
    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn container(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            visit: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0)) {
                assert!(self.1.replace(bounds).is_none());
            }
            visit(self)
        }
    }
    fn click(a: &mut App, id: window::Id, target: &'static str, size: Size) {
        let mut renderer =
            Renderer::Secondary(iced_tiny_skia::Renderer::new(Font::MONOSPACE, Pixels(14.)));
        let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), &mut renderer);
        let mut find = Find(target, None);
        ui.operate(&renderer, &mut find);
        let center = find.1.expect("button not in active UI").center();
        assert!(center.x < size.width && center.y < size.height);
        let mut emitted = vec![];
        let events = [
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let _ = ui.update(
            &events,
            mouse::Cursor::Available(center),
            &mut renderer,
            &mut iced_core::clipboard::Null,
            &mut emitted,
        );
        assert_eq!(emitted.len(), 1, "{target}: {emitted:?}");
        drop(ui);
        let _ = a.update(emitted.pop().unwrap());
    }
    #[test]
    fn optional_boards_desktop_and_touch_toolbar_clicks_open_library_and_management() {
        for touch in [false, true] {
            let mut a = App::new();
            let _ = a.update(Msg::New);
            a.appearance.packages = Default::default();
            a.set_touch_mode(touch, None);
            let id = window::Id::unique();
            a.main_window = Some(id);
            click(
                &mut a,
                id,
                "schematic-external-libraries",
                Size::new(1440., 900.),
            );
            let d = a.dialog.as_ref().expect("toolbar opened library");
            assert_eq!(d.kind, Kind::Picker("external"));
            assert!(d.options.is_empty() && d.selected.is_none());
            let id = d.id;
            let _ = a.update(msg(Event::Accept));
            assert!(a.dialog.is_some());
            click(
                &mut a,
                id,
                "manage-external-libraries",
                Size::new(644., 410.),
            );
            assert!(a.preferences && a.settings_window.is_some() && a.dialog.is_none());
        }
    }
    #[test]
    fn declarative_iced_toolbar_selects_installed_filter_and_dispatches_placement() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("libraries");
        let source = tmp.path().join("passive-lab.nodalab-library.json");
        fs::write(&source, plugin_library::TEST_LIBRARY).unwrap();
        plugin_library::install(&source, &profile).unwrap();
        let mut app = App::new();
        let _ = app.update(Msg::New);
        app.appearance.packages = preferences::package_inventory(&profile);
        let main = window::Id::unique();
        app.main_window = Some(main);
        click(
            &mut app,
            main,
            "schematic-external-libraries",
            Size::new(1440., 900.),
        );
        let d = app.dialog.as_ref().unwrap();
        let i = d
            .external
            .iter()
            .position(|c| c.key().ends_with("/rc-low-pass"))
            .unwrap();
        let target = match i {
            0 => "external-component-0",
            1 => "external-component-1",
            _ => panic!("unexpected fixture row"),
        };
        let dlg = d.id;
        click(&mut app, dlg, target, Size::new(644., 410.));
        assert_eq!(
            app.dialog.as_ref().unwrap().selected,
            Some(picker::Item::External(i))
        );
        click(
            &mut app,
            dlg,
            "picker-place-component",
            Size::new(644., 410.),
        );
        assert!(app.dialog.is_none());
        assert_eq!(app.tool, Tool::Place("SUBCKT"));
        let _ = app.update(Msg::Place("SUBCKT", (100., 80.)));
        assert_eq!(
            parts(app.sheet())[0]["external_library"]["component"],
            "rc-low-pass"
        );
    }
}

#[test]
fn declarative_library_package_places_reopens_and_solves_without_registry() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile/libraries");
    let source = tmp.path().join("passive-lab.nodalab-library.json");
    fs::write(&source, plugin_library::TEST_LIBRARY).unwrap();
    plugin_library::install(&source, &profile).unwrap();
    let mut app = App::new();
    let _ = app.update(Msg::New);
    app.appearance.packages = preferences::package_inventory(&profile);
    assert_eq!(app.appearance.packages.components.len(), 2);
    assert!(
        app.menu_items("tools")
            .iter()
            .all(|(label, _)| !label.contains("Passive Lab"))
    );

    let _ = app.update(Msg::Show(Kind::Picker("search")));
    let _ = app.update(msg(Event::Edit("query", "divider".into())));
    let d = app.dialog.as_ref().unwrap();
    let id = d.id;
    let matches = d.picker_rows().collect::<Vec<_>>();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].label.contains("Passive lab"));
    let picker::Item::External(i) = matches[0].item else {
        panic!("component did not come from the installed library");
    };
    let def = d.external[i].definition().clone();
    let (preview, _) = preview::subcircuit_sample(&def);
    assert_eq!(pins(&preview).len(), 3);
    let _ = app.update(Msg::PickerKey(id, picker::Key::Accept));
    assert_eq!(app.tool, Tool::Place("SUBCKT"));
    let _ = app.update(Msg::Place("SUBCKT", (0., 0.)));
    assert!(app.dialog.is_none());
    let inst = &parts(app.sheet())[0];
    let p = pins(inst);
    let pin = |port| {
        p[list(inst, "ic_pins")
            .iter()
            .position(|p| name(p) == port)
            .unwrap()]
    };
    let input = pin("IN");
    let gnd = pin("REF");

    // Wire a 6 V source to the component's input and reference.
    let s = app.edit();
    let mut src = catalog::create(s, "V", (-280., 0.));
    src["value"] = json!(6.);
    let ground = catalog::create(s, "GND", (-240., 180.));
    let v = pins(&src);
    let g = pins(&ground)[0];
    s["components"]
        .as_array_mut()
        .unwrap()
        .extend([src, ground]);
    s["wires"] = json!([line(v[1], input), line(v[0], g), line(gnd, g)]);
    let saved = serde_json::to_vec(&*app.doc).unwrap();
    let original = document::parse(&saved).unwrap();
    let expect = |doc: &Value| {
        let report = project::run(doc, 0, Analysis::Dc).unwrap();
        assert!(
            (report.rows[0][0].volts[1] - 2.).abs() < 1e-8,
            "{:?}",
            report.rows[0][0].volts
        );
    };
    expect(&original);
    fs::rename(
        profile.join("passive-lab.nodalab-library.json"),
        tmp.path().join("removed.nodalab-library.json"),
    )
    .unwrap();
    let mut clean = App::new();
    clean.appearance.packages = preferences::package_inventory(&profile);
    clean.load(
        document::parse(&saved).unwrap(),
        "portable-divider.csin".into(),
    );
    assert!(clean.appearance.packages.components.is_empty());
    assert_eq!(pins(&parts(clean.sheet())[0]), p);
    assert_eq!(*clean.doc, original);
    expect(&clean.doc);
}
