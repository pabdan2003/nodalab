//! Iced desktop settings. Use the Qt JSON theme format without depending on Qt or Python.
use super::*;
use std::{fs, io::Read, process::Command};

const COLORS: &[&str] = &[
    "bg",
    "grid",
    "grid_line",
    "component",
    "comp_body",
    "comp_sel",
    "wire",
    "wire_sel",
    "node_dot",
    "text",
    "text_dim",
    "pin",
    "gnd",
    "toolbar",
    "panel",
    "panel_brd",
    "voltage",
    "current",
];
const PACKAGED: &[(&str, &str)] = &[
    ("UMG", include_str!("../../themes/UMG.json")),
    (
        "carbon_ember",
        include_str!("../../themes/carbon_ember.json"),
    ),
    ("netherglass", include_str!("../../themes/netherglass.json")),
    ("scarlet_web", include_str!("../../themes/scarlet_web.json")),
    (
        "solarized_dark",
        include_str!("../../themes/solarized_dark.json"),
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheme {
    id: String,
    name: String,
    pub description: String,
    colors: Value,
    external: bool,
}
impl std::fmt::Display for Scheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.external {
            write!(f, "{}  ({})", self.name, self.id)
        } else {
            f.write_str(&self.name)
        }
    }
}
impl Scheme {
    pub fn is_external(&self) -> bool {
        self.external
    }
    fn parse(id: &str, data: Value, external: bool) -> Option<Self> {
        let colors = if data["colors"].is_object() {
            &data["colors"]
        } else {
            &data
        };
        if COLORS
            .iter()
            .any(|&k| color(colors[k].as_str().unwrap_or("")).is_none())
        {
            return None;
        }
        Some(Self {
            id: id.into(),
            name: data["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(id)
                .into(),
            description: data["description"].as_str().unwrap_or_default().into(),
            colors: colors.clone(),
            external,
        })
    }
    #[cfg(target_os = "macos")]
    pub(super) fn printing() -> Self {
        let colors = COLORS
            .iter()
            .map(|&key| {
                let value = if matches!(key, "bg" | "panel" | "comp_body") {
                    "#ffffff"
                } else {
                    "#000000"
                };
                (key.to_owned(), json!(value))
            })
            .collect::<serde_json::Map<_, _>>();
        Self::parse("print", Value::Object(colors), false).expect("complete print palette")
    }
    pub fn color(&self, key: &str) -> Color {
        self.colors[key].as_str().and_then(color).unwrap_or(WHITE)
    }
    pub fn theme(&self, main: bool) -> Theme {
        ui_theme(
            format!("NODALAB {}", self.id),
            iced::theme::Palette {
                background: self.color(if main { "panel" } else { "bg" }),
                text: self.color("text"),
                primary: self.color("comp_sel"),
                success: self.color("current"),
                danger: RED,
            },
            [
                self.color("toolbar"),
                self.color("comp_body"),
                self.color("panel_brd"),
                self.color("text_dim"),
            ],
        )
    }
}
/// Map a single theme document onto the widget theme as well as the canvas.
pub(super) fn ui_theme(
    name: String,
    p: iced::theme::Palette,
    [toolbar, body, edge, dim]: [Color; 4],
) -> Theme {
    use iced::theme::palette::{Extended, Pair};
    Theme::custom_with_fn(name, p, |p| {
        let mut e = Extended::generate(p);
        e.background.weak = Pair::new(body, p.text);
        e.background.strong = Pair::new(edge, p.text);
        e.secondary.base = Pair::new(toolbar, p.text);
        e.secondary.weak = Pair::new(p.background, dim);
        e.secondary.strong = Pair::new(
            Color::from_rgb(
                toolbar.r.mul_add(0.45, edge.r * 0.55),
                toolbar.g.mul_add(0.45, edge.g * 0.55),
                toolbar.b.mul_add(0.45, edge.b * 0.55),
            ),
            p.text,
        );
        e
    })
}
fn color(code: &str) -> Option<Color> {
    let hex = code.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(rgb)
}
pub fn folder() -> Option<PathBuf> {
    // Isolate QA settings without moving HOME or hiding user-installed tools.
    std::env::var_os("NODALAB_PROFILE_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".nodalab")))
}
fn read_json(path: &Path) -> Option<Value> {
    const LIMIT: u64 = 256 * 1024;
    let mut data = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    serde_json::from_slice(&data).ok()
}
fn config(root: &Path, key: &str, file: &str) -> Option<String> {
    [file, "config.json"]
        .into_iter()
        .filter_map(|name| read_json(&root.join(name)))
        .find_map(|cfg| cfg[key].as_str().map(str::to_owned))
}
fn scan(root: Option<&Path>) -> Vec<Scheme> {
    let builtins: Value =
        serde_json::from_str(include_str!("themes.json")).expect("built-in themes");
    let mut schemes = builtins
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, v)| Scheme::parse(id, v.clone(), false).expect("valid built-in theme"))
        .collect::<Vec<_>>();
    schemes.extend(
        PACKAGED
            .iter()
            .filter_map(|(id, raw)| Scheme::parse(id, serde_json::from_str(raw).ok()?, true)),
    );
    for dir in root
        .into_iter()
        .flat_map(|p| fs::read_dir(p.join("themes")).into_iter().flatten())
    {
        let path = match dir {
            Ok(d) => d.path(),
            Err(_) => continue,
        };
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if schemes.iter().any(|t| t.id == id) {
            continue;
        }
        if let Some(scheme) = read_json(&path).and_then(|v| Scheme::parse(id, v, true)) {
            schemes.push(scheme);
        }
    }
    schemes
}

#[derive(Debug, Clone)]
pub enum Event {
    Theme(String),
    Reload,
    Install,
    InstallComponents,
    Installed(Result<(), String>),
    OpenFolder(&'static str),
    Export,
}
pub struct Preferences {
    themes: Vec<Scheme>,
    selected: String,
    pub status: Option<String>,
    pub status_ok: bool,
    pub packages: Inventory,
    pub installing: bool,
}
impl Preferences {
    fn load(root: Option<&Path>) -> Self {
        let themes = scan(root);
        let selected = root
            .and_then(|path| config(path, "theme", "appearance-desktop.json"))
            .filter(|id| themes.iter().any(|t| &t.id == id))
            .unwrap_or_else(|| "dark".into());
        Self {
            themes,
            selected,
            status: None,
            status_ok: false,
            packages: root.map_or_else(Inventory::default, |root| {
                package_inventory(&root.join("libraries"))
            }),
            installing: false,
        }
    }
    pub fn new() -> Self {
        Self::load(folder().as_deref())
    }
    #[cfg(test)]
    pub(super) fn from_test_folder(root: &Path) -> Self {
        Self::load(Some(root))
    }
    pub fn scheme(&self) -> &Scheme {
        self.themes
            .iter()
            .find(|t| t.id == self.selected)
            .expect("selected theme exists")
    }
    pub fn options(&self) -> &[Scheme] {
        &self.themes
    }
    pub fn select(theme: Scheme) -> Msg {
        Msg::Preference(Event::Theme(theme.id))
    }
    fn select_id(&mut self, id: &str) {
        if self.themes.iter().any(|scheme| scheme.id == id) {
            self.selected = id.into();
        }
    }
    fn reload(&mut self, root: Option<&Path>) {
        self.themes = scan(root);
        if !self.themes.iter().any(|scheme| scheme.id == self.selected) {
            self.selected = "dark".into();
        }
    }
}
fn save_selection(root: &Path, selected: &str) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    atomic_write(
        &root.join("appearance-desktop.json"),
        json!({"theme":selected}).to_string().as_bytes(),
    )
}
pub(crate) fn open_folder(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = Command::new("explorer.exe");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}
impl App {
    pub fn preference_event(&mut self, event: Event) -> Task<Msg> {
        let root = folder();
        let unexpected = || "NODALAB settings folder not found".to_owned();
        self.appearance.status = None;
        self.appearance.status_ok = false;
        let effect = match event {
            Event::Theme(id) => {
                self.appearance.select_id(&id);
                if cfg!(test) || self.capture.is_some() {
                    Ok(())
                } else {
                    root.as_deref()
                        .ok_or_else(unexpected)
                        .and_then(|root| save_selection(root, &self.appearance.selected))
                }
            }
            Event::Install => {
                if self.appearance.installing {
                    return Task::none();
                }
                if let Some(path)=rfd::FileDialog::new().add_filter("Python wheel",&["whl"]).pick_file()
                 && rfd::MessageDialog::new().set_title("NODALAB")
                    .set_description(format!("{}\n{}",path.display(),self.tr("Install this trusted local package without downloading dependencies?", "¿Instalar este paquete local de confianza sin descargar dependencias?")))
                    .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes
                {
                    self.appearance.installing = true;
                    let (report, completion) = iced::futures::channel::oneshot::channel();
                    let start = std::thread::Builder::new().name("nodalab-install-library".into()).spawn(move || {
                        let result = root.ok_or_else(unexpected).and_then(|dir| install_wheel(&path, &dir));
                        let _ = report.send(result);
                    });
                    return Task::perform(async move {
                        drop(start.map_err(|e| e.to_string())?);
                        completion.await.map_err(|e| e.to_string())?
                    }, |r| Msg::Preference(Event::Installed(r)));
                }
                Ok(())
            }
            Event::InstallComponents => {
                if self.appearance.installing {
                    return Task::none();
                }
                let Some(path) = rfd::FileDialog::new()
                    .set_title(self.tr(
                        "Install component library",
                        "Instalar biblioteca de componentes",
                    ))
                    .add_filter("NODALAB library (.nodalab-library.json)", &["json"])
                    .pick_file()
                else {
                    return Task::none();
                };
                let result = root
                    .ok_or_else(unexpected)
                    .and_then(|dir| plugin_library::install(&path, &dir.join("libraries")));
                self.appearance.packages = installed_packages();
                if result.is_ok() {
                    self.appearance.status_ok = true;
                    self.appearance.status = Some(self.tr(
                        "Component library installed. Find it under External libraries in the schematic.",
                        "Biblioteca instalada. Búscala en Bibliotecas externas del esquemático."
                    ).into());
                }
                result
            }
            Event::Installed(r) => {
                self.appearance.installing = false;
                self.appearance.packages = installed_packages();
                if r.is_ok() {
                    self.appearance.status_ok = true;
                    self.appearance.status = Some(self.tr(
                        "Local package installed. Backends load only when a supported action is confirmed.",
                        "Paquete local instalado. Los motores solo se cargan al confirmar una acción compatible."
                    ).into());
                }
                r
            }
            Event::Reload => {
                self.appearance.reload(root.as_deref());
                self.appearance.packages = installed_packages();
                Ok(())
            }
            Event::OpenFolder(name) => root
                .as_deref()
                .ok_or_else(unexpected)
                .and_then(|root| open_folder(&root.join(name))),
            Event::Export => {
                let current = self.appearance.scheme();
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .set_file_name(format!("{}_copy.json", current.id));
                if let Some(dir) = root
                    .as_ref()
                    .map(|p| p.join("themes"))
                    .filter(|p| p.is_dir())
                {
                    dialog = dialog.set_directory(dir);
                }
                match dialog.save_file() {
                    None => Ok(()),
                    Some(path) => {
                        let data = json!({
                            "name": format!("{} (copy)", current.name),
                            "description": current.description,
                            "colors": current.colors,
                        });
                        serde_json::to_vec_pretty(&data)
                            .map_err(|e| e.to_string())
                            .and_then(|bytes| atomic_write(&path, &bytes))
                    }
                }
            }
        };
        if let Err(err) = effect {
            self.appearance.status = Some(err);
        }
        Task::none()
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum PicoStatus {
    #[default]
    NotInstalled,
    Ambiguous,
    NoPython,
    Detected,
}
impl PicoStatus {
    pub(crate) fn text(self, a: &App) -> &'static str {
        match self {
            Self::NotInstalled => a.tr(
                "RP2040: install the local backend wheel in Settings.",
                "RP2040: instala el complemento local .whl en Ajustes.",
            ),
            Self::Ambiguous => a.tr(
                "RP2040: multiple providers detected. Keep only one.",
                "RP2040: se encontraron varios proveedores. Conserva solo uno.",
            ),
            Self::NoPython => a.tr(
                "RP2040: backend found, but Python 3 was not located.",
                "RP2040: complemento encontrado, pero falta localizar Python 3.",
            ),
            Self::Detected => a.tr(
                "RP2040: backend and Python found. Loads only when you start firmware.",
                "RP2040: complemento y Python encontrados. Solo se cargan al iniciar el firmware.",
            ),
        }
    }
}

#[derive(Default)]
pub struct Inventory {
    pub labels: Vec<String>,
    pub components: Vec<plugin_library::Component>,
    pub problems: Vec<String>,
    providers: std::collections::BTreeMap<String, usize>,
}
impl Inventory {
    pub(crate) fn provider_count(&self, name: &str) -> usize {
        self.providers.get(name).copied().unwrap_or(0)
    }
    /// Installable board symbols, never a claim that a firmware engine is running.
    pub(crate) fn board_rows(&self) -> Vec<(String, &'static str)> {
        let mut rows = Vec::new();
        for kind in boards::TYPES {
            let (backend, def) = boards::template(kind);
            if self.provider_count(backend) == 1 {
                let name = string(def, "name");
                let count = def["pin_count"].as_u64().unwrap_or_default();
                rows.push((name, format!("▣{count}   {name}"), kind));
            }
        }
        rows.sort_unstable_by_key(|(name, _, _)| *name);
        rows.into_iter()
            .map(|(_, label, kind)| (label, kind))
            .collect()
    }
    pub(crate) fn pico(&self, python_found: bool) -> PicoStatus {
        match self.provider_count("rp2040") {
            0 => PicoStatus::NotInstalled,
            1 if python_found => PicoStatus::Detected,
            1 => PicoStatus::NoPython,
            _ => PicoStatus::Ambiguous,
        }
    }
}
pub fn installed_packages() -> Inventory {
    // Inventory only: never import or execute Python entry points.
    folder().map_or_else(Inventory::default, |root| {
        package_inventory(&root.join("libraries"))
    })
}

pub(crate) fn verify_pico_provider(folder: &Path) -> Result<(), String> {
    match wheel_inventory(folder).provider_count("rp2040") {
        0 => Err("Instala el paquete RP2040 local en Ajustes".into()),
        1 => Ok(()),
        _ => Err("Hay más de un proveedor RP2040. Conserva uno en Bibliotecas externas.".into()),
    }
}

pub(crate) fn package_inventory(folder: &Path) -> Inventory {
    let mut inventory = wheel_inventory(folder);
    let libraries = plugin_library::scan(folder);
    inventory.labels.extend(libraries.labels);
    inventory.components = libraries.components;
    inventory.problems = libraries.problems;
    inventory
}

fn wheel_inventory(folder: &Path) -> Inventory {
    let read = |p: PathBuf| {
        let mut data = String::new();
        if p.symlink_metadata().is_ok_and(|m| m.is_file())
            && let Ok(file) = fs::File::open(p)
        {
            let _ = file.take(128 * 1024).read_to_string(&mut data);
        }
        data
    };
    let mut packages = Inventory::default();
    for item in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = item.path();
        if !item.file_type().is_ok_and(|f| f.is_dir())
            || path.extension().is_none_or(|ext| ext != "dist-info")
        {
            continue;
        }
        let headers = read(path.join("METADATA"));
        let field = |prefix: &str| {
            headers
                .lines()
                .take_while(|l| !l.is_empty())
                .find_map(|l| l.strip_prefix(prefix))
                .map(str::trim)
        };
        let mut label = match (field("Name:"), field("Version:")) {
            (Some(n), Some(v)) => format!("{n} {v}"),
            _ => path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        let mut group = false;
        let mut names = Vec::new();
        let entries = read(path.join("entry_points.txt"));
        for line in entries.lines().map(str::trim) {
            if line.starts_with('[') {
                group = line == "[nodalab.backends]";
            } else if group
                && !line.starts_with(['#', ';'])
                && let Some((name, provider)) = line.split_once('=')
                && !name.trim().is_empty()
                && !provider.trim().is_empty()
            {
                names.push(name.trim());
            }
        }
        if !names.is_empty() {
            names.sort_unstable();
            names.dedup();
            for &name in &names {
                *packages.providers.entry(name.to_owned()).or_default() += 1;
            }
            label.push_str(&format!("  ·  {}", names.join(", ")));
        }
        packages.labels.push(label);
    }
    packages
        .labels
        .sort_unstable_by_key(|name| name.to_ascii_lowercase());
    packages
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backend_discovery_reads_only_declared_metadata() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("example_sim-1.4.dist-info");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("METADATA"), "Name: example-sim\nVersion: 1.4\n").unwrap();
        fs::write(
            folder.join("entry_points.txt"),
            "[nodalab.backends]\nboard = example:run\n[console_scripts]\ntool = example:main",
        )
        .unwrap();
        assert_eq!(
            package_inventory(root.path()).labels,
            ["example-sim 1.4  ·  board"]
        );
        assert_eq!(
            package_inventory(root.path()).pico(true),
            PicoStatus::NotInstalled
        );
    }

    #[test]
    fn pico_status_is_based_on_one_named_provider_without_importing_it() {
        let root = tempfile::tempdir().unwrap();
        let add = |name: &str, entry: &str| {
            let path = root.path().join(format!("{name}-1.0.dist-info"));
            fs::create_dir(&path).unwrap();
            fs::write(
                path.join("METADATA"),
                format!("Name: {name}\nVersion: 1.0\n"),
            )
            .unwrap();
            fs::write(path.join("entry_points.txt"), entry).unwrap();
        };
        // Merely declaring an entry in another group, or an empty value,
        // cannot enable the monitor.
        add("unrelated", "[console_scripts]\nrp2040 = unrelated:main");
        add("incomplete", "[nodalab.backends]\nrp2040 = ");
        assert!(verify_pico_provider(root.path()).is_err());
        // The module does not exist: a scan must succeed without importing it.
        add(
            "first",
            "[nodalab.backends]\nrp2040 = no_such_module:backend",
        );
        assert_eq!(
            package_inventory(root.path()).pico(false),
            PicoStatus::NoPython
        );
        assert_eq!(
            package_inventory(root.path()).pico(true),
            PicoStatus::Detected
        );
        assert!(verify_pico_provider(root.path()).is_ok());
        add("second", "[nodalab.backends]\nrp2040 = also_absent:get");
        assert_eq!(
            package_inventory(root.path()).pico(true),
            PicoStatus::Ambiguous
        );
        assert!(verify_pico_provider(root.path()).is_err());
    }

    #[test]
    fn pending_wheel_completion_reaches_closed_preferences_and_other_dialog() {
        let mut a = App::new();
        a.load(empty(), "settings-fixture.csin".into());
        let _ = a.update(Msg::Preferences);
        assert!(a.preferences);
        a.appearance.installing = true;
        let _ = a.update(Msg::Dismiss);
        assert!(!a.preferences);
        let _ = a.update(Msg::Show(dialogs::Kind::Serial));
        assert!(a.dialog.is_some());
        let _ = a.update(Msg::Preference(Event::Installed(Err("test result".into()))));
        assert!(!a.appearance.installing);
        assert_eq!(a.appearance.status.as_deref(), Some("test result"));
    }

    #[test]
    fn reads_qt_themes_and_keeps_rust_settings_separate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("themes")).unwrap();
        let qt = json!({"theme":"light","language":"es"});
        fs::write(root.join("config.json"), qt.to_string()).unwrap();
        fs::write(root.join("themes/custom.json"), PACKAGED[1].1).unwrap();
        fs::write(
            root.join("themes/broken.json"),
            r##"{"colors":{"bg":"#GGffee"}}"##,
        )
        .unwrap();
        let mut prefs = Preferences::load(Some(root));
        assert_eq!(prefs.selected, "light");
        assert_eq!(prefs.scheme().color("bg"), iced::Color::WHITE);
        assert!(prefs.options().iter().any(|s| s.id == "custom"));
        assert!(!prefs.options().iter().any(|s| s.id == "broken"));
        assert_eq!(prefs.options().iter().filter(|s| s.id == "dark").count(), 1);
        prefs.select_id("custom");
        save_selection(root, &prefs.selected).unwrap();
        assert_eq!(Preferences::load(Some(root)).selected, "custom");
        assert_eq!(read_json(&root.join("config.json")), Some(qt));
        fs::remove_file(root.join("themes/custom.json")).unwrap();
        prefs.reload(Some(root));
        assert_eq!(prefs.selected, "dark");
    }
}

pub(crate) fn python() -> Result<PathBuf, String> {
    let env = std::env::var_os("PATH").unwrap_or_default();
    let dir = ["/opt/homebrew/bin", "/usr/local/bin"]
        .map(PathBuf::from)
        .into_iter()
        .chain(std::env::split_paths(&env));
    std::env::var_os("NODALAB_PYTHON")
        .map(PathBuf::from)
        .into_iter()
        .chain(dir.map(|d| {
            d.join(if cfg!(windows) {
                "python.exe"
            } else {
                "python3"
            })
        }))
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| "Instala Python 3 o define NODALAB_PYTHON".to_owned())
}

fn install_wheel(path: &Path, root: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.is_file() || path.extension().is_none_or(|s| s != "whl") {
        return Err("Selecciona un archivo .whl local".into());
    }
    let libraries = root.join("libraries");
    fs::create_dir_all(&libraries).map_err(|e| e.to_string())?;
    let stage = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    let result = Command::new(python()?)
        .args([
            "-I",
            "-B",
            "-m",
            "pip",
            "--isolated",
            "--disable-pip-version-check",
            "install",
            "--no-input",
            "--no-index",
            "--no-deps",
            "--no-compile",
            "--no-cache-dir",
            "--target",
        ])
        .arg(stage.path())
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .chars()
            .take(500)
            .collect());
    }
    publish_package(stage.path(), &libraries).map_err(|e| e.to_string())
}

// Only expose the wheel's importable modules and metadata. Never overwrite an
// installed package or copy generated entry point scripts to the user's PATH.
fn publish_package(stage: &Path, libraries: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let mut pending = Vec::new();
    for item in fs::read_dir(stage)? {
        let item = item?;
        let name = item.file_name();
        if name == "bin" || name == "Scripts" {
            continue;
        }
        let target = libraries.join(&name);
        if target.symlink_metadata().is_ok() {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                format!("Ya existe {}", target.display()),
            ));
        }
        if item.file_type()?.is_symlink() || name.to_string_lossy().ends_with(".pth") {
            return Err(Error::other(
                "La biblioteca contiene un enlace o archivo .pth",
            ));
        }
        pending.push((item.path(), target));
    }
    if wheel_inventory(stage).labels.is_empty() {
        return Err(Error::other("Faltan los metadatos del paquete"));
    }
    for (i, (path, target)) in pending.iter().enumerate() {
        if let Err(e) = fs::rename(path, target) {
            for (src, dst) in pending[..i].iter().rev() {
                let _ = fs::rename(dst, src);
            }
            return Err(e);
        }
    }
    Ok(())
}
#[test]
fn installing_libraries_never_replaces_user_code() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path().join("stage");
    let library = tmp.path().join("library");
    fs::create_dir_all(stage.join("demo-1.dist-info")).unwrap();
    fs::create_dir_all(&library).unwrap();
    fs::write(stage.join("demo.py"), "new").unwrap();
    fs::write(library.join("demo.py"), "original").unwrap();
    assert!(publish_package(&stage, &library).is_err());
    assert_eq!(fs::read(library.join("demo.py")).unwrap(), b"original");
    assert!(!library.join("demo-1.dist-info").exists());
}
#[test]
#[ignore = "requires an explicit local test wheel"]
fn wheel_installs_in_temporary_profile() {
    let file = PathBuf::from(std::env::var_os("NODALAB_TEST_WHEEL").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    install_wheel(&file, tmp.path()).unwrap();
    let installed = package_inventory(&tmp.path().join("libraries"));
    assert!(installed.labels.iter().any(|s| s.contains("rp2040")));
    assert_eq!(installed.pico(true), PicoStatus::Detected);
    assert!(verify_pico_provider(&tmp.path().join("libraries")).is_ok());
    assert!(install_wheel(&file, tmp.path()).is_err());
}
#[cfg(all(test, target_os = "macos"))]
mod chrome_render_tests {
    use super::*;
    use iced::{Font, Point, Rectangle, Renderer, Size, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Rects(BTreeMap<String, Rectangle>);
    impl Operation for Rects {
        fn container(
            &mut self,
            id: Option<&Id>,
            rect: Rectangle,
            kids: &mut dyn FnMut(&mut dyn Operation),
        ) {
            for name in [
                "workspace-tabs",
                "schematic-toolbar",
                "schematic-sheet-tabs",
                "schematic-inspector",
                "schematic-status",
                "schematic-popup",
                "drawing",
            ] {
                if id == Some(&Id::new(name)) {
                    self.0.insert(name.into(), rect);
                }
            }
            kids(self);
        }
    }
    const W: u32 = 1040;
    const H: u32 = 685;
    fn draw(a: &App, id: window::Id, r: &mut Renderer) -> (tiny_skia::Pixmap, Rects) {
        let t = a.window_theme(id);
        let size = Size::new(W as f32, H as f32);
        let mut ui = UserInterface::build(a.window_view(id), size, Cache::new(), r);
        let mut rect = Rects::default();
        ui.operate(r, &mut rect);
        ui.draw(
            r,
            &t,
            &iced_core::renderer::Style {
                text_color: t.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
        let Renderer::Secondary(cpu) = r else {
            panic!("expected CPU renderer")
        };
        let mut p = tiny_skia::Pixmap::new(W, H).unwrap();
        cpu.draw::<&str>(
            &mut p.as_mut(),
            &mut tiny_skia::Mask::new(W, H).unwrap(),
            &iced_tiny_skia::graphics::Viewport::with_physical_size(Size::new(W, H), 1.),
            &[Rectangle::with_size(size)],
            t.palette().background,
            &[],
        );
        (p, rect)
    }
    fn rgb_at(p: &tiny_skia::Pixmap, q: Point) -> [u8; 4] {
        let n = ((q.y as u32 * W + q.x as u32) * 4) as usize;
        let [b, g, r, a] = p.data()[n..n + 4].try_into().unwrap();
        [r, g, b, a]
    }
    fn record(id: &str, p: &tiny_skia::Pixmap) {
        let mut rgba = p.data().to_vec();
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(W, H, rgba)
            .unwrap()
            .write_to(&mut encoded, image::ImageOutputFormat::Png)
            .unwrap();
        crate::tests::fixture(id, encoded.get_ref());
    }
    #[test]
    fn workspace_theme_schematic_chrome_follows_palette() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("themes")).unwrap();
        let mut external: Value = serde_json::from_str(include_str!("themes.json")).unwrap();
        let t = &mut external["forest"];
        t["name"] = json!("QA imported scheme");
        t["colors"]["toolbar"] = json!("#2a1749");
        t["colors"]["panel"] = json!("#072f30");
        t["colors"]["comp_body"] = json!("#12504b");
        t["colors"]["panel_brd"] = json!("#347365");
        fs::write(
            tmp.path().join("themes").join("qa-imported.json"),
            serde_json::to_vec(t).unwrap(),
        )
        .unwrap();
        let id = window::Id::unique();
        let mut a = App::new();
        a.appearance = Preferences::load(Some(tmp.path()));
        a.main_window = Some(id);
        a.load(json!({"components":[{"type":"R","name":"R1","value":1000.,"node1":"0","node2":"Out","x":0,"y":0}],"wires":[]}),"QA theme fixture".into());
        a.home = false;
        a.touch_mode = false;
        let _ = a.update(Msg::AddSheet);
        let document = a.doc.clone();
        let vp = a.viewport;
        let mut render = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ));
        for (theme, slug) in [
            ("dark", "dark"),
            ("light", "light"),
            ("nodalab", "lavanda"),
            ("qa-imported", "custom"),
        ] {
            a.preferences = true;
            let _ = a.update(Msg::Preference(Event::Theme(theme.into())));
            a.preferences = false;
            let s = a.appearance.scheme();
            assert_eq!(s.id, theme);
            assert!(Arc::ptr_eq(&document, &a.doc));
            assert_eq!(a.viewport.center, vp.center);
            assert_eq!(a.viewport.zoom, vp.zoom);
            let (png, ids) = draw(&a, id, &mut render);
            for (widget, keys) in [
                ("workspace-tabs", "toolbar"),
                ("schematic-toolbar", "toolbar"),
                ("schematic-sheet-tabs", "panel"),
                ("schematic-status", "toolbar"),
                ("schematic-inspector", "panel"),
            ] {
                let b = ids.0[widget];
                let at = Point::new(b.x + b.width - 28., b.y + 1.5); // Padding, not text or scrollbar.
                assert_eq!(
                    rgb_at(&png, at),
                    s.color(keys).into_rgba8(),
                    "{theme}: {widget}"
                );
            }
            let bg = s.color("bg").into_rgba8();
            let b = ids.0["drawing"];
            assert!(
                (0..45).any(
                    |delta| rgb_at(&png, Point::new(b.x + 8. + delta as f32, b.y + 22.)) == bg
                )
            );
            record(&format!("theme-schematic-{slug}.png"), &png);
        }
        let _ = a.update(Msg::Menu("view", 20., 80.));
        let s = a.appearance.scheme();
        let (png, ids) = draw(&a, id, &mut render);
        let b = ids.0["schematic-popup"];
        assert_eq!(
            rgb_at(&png, Point::new(b.x + 3., b.y + 15.)),
            s.color("comp_body").into_rgba8()
        );
        record("theme-schematic-menu-custom.png", &png);
        let other_id = window::Id::unique();
        a.settings_window = Some(other_id);
        let (settings, _) = draw(&a, other_id, &mut render);
        assert_eq!(
            rgb_at(&settings, Point::new(W as f32 - 3., 8.)),
            a.appearance.scheme().color("bg").into_rgba8()
        );
    }

    #[test]
    fn pcb30_actual_canvas_theme_refreshes_cached_chrome_and_keeps_saved_pigments() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("themes")).unwrap();
        let mut data: Value = serde_json::from_str(include_str!("themes.json")).unwrap();
        let custom = &mut data["forest"];
        custom["name"] = json!("PCB QA custom");
        custom["colors"]["bg"] = json!("#12344D");
        custom["colors"]["grid_line"] = json!("#F19D62");
        custom["colors"]["comp_sel"] = json!("#E644CE");
        fs::write(
            tmp.path().join("themes").join("pcb-qa.json"),
            serde_json::to_vec(custom).unwrap(),
        )
        .unwrap();

        let board = json!({"format":"nodalab-pcb","board":{
            "outline":[0.,0.,40.,28.],
            "footprints":[{"reference":"P1","x_mm":26.,"y_mm":14.,"width_mm":4.,"height_mm":4.,"pads":[
                {"number":1,"x_mm":0.,"y_mm":0.,"net":"B","pad_type":"smd","layers":["F.Cu"],"shape":"rect","width_mm":2.,"height_mm":2.}
            ],"side":"B.Cu"}],
            "tracks":[{"net":"A","layer":"F.Cu","width_mm":1.0,"points":[[7.,12.],[17.,12.]]}],
            "texts":[{"text":"F.SILK","x_mm":13.,"y_mm":19.,"size_mm":1.4,"angle":0.,"layer":"F.SilkS"}],
            "layers":[{"name":"F.Cu","color":"#31A662"},{"name":"B.Cu","color":"#3358BD"},
                      {"name":"F.Mask","color":"#65845D"},{"name":"F.SilkS","color":"#DB9370"}],
        }});
        let raw = serde_json::to_vec(&board).unwrap();
        let tmp_board = tmp.path().join("test.kpcb");
        fs::write(&tmp_board, &raw).unwrap();
        let id = window::Id::unique();
        let mut a = App::new();
        a.main_window = Some(id);
        a.appearance = Preferences::load(Some(tmp.path()));
        assert_eq!(a.appearance.scheme().id, "dark");
        a.replace_physical(physical::Workspace::open(&tmp_board).unwrap());
        // Select the actual PCB outer edge. The contour and resize handles
        // should follow the accent while keeping the underlying board pigment.
        let _ = a.update(Msg::Physical(physical::Event::Click((0., 12.))));
        let view = a.physical.as_ref().unwrap().viewport;
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ));
        let mut initial_material = None;
        let mut initial_dark = None;
        for (theme, slug) in [
            ("dark", "dark"),
            ("light", "light"),
            ("pcb-qa", "custom"),
            ("dark", "dark-again"),
        ] {
            // This goes through the real preference dispatch. No manual
            // clearing of the physical geometry cache between the renders.
            let park = theme == "light";
            if park {
                let _ = a.update(Msg::Schematic);
                assert!(a.physical.is_none());
            }
            let _ = a.preference_event(Event::Theme(theme.into()));
            if park {
                let _ = a.update(Msg::Pcb);
                assert!(a.physical.is_some());
            }
            let scheme = a.appearance.scheme();
            assert_eq!(scheme.id, theme);
            let (p, rects) = draw(&a, id, &mut r);
            let b = rects.0["drawing"];
            let map = view.map(b);
            let screen = |world| {
                let p = map.pt(world);
                Point::new(b.x + p.x, b.y + p.y)
            };
            let [left, top] = [screen((0., 0.)).x, screen((0., 0.)).y];
            let [right, bottom] = [screen((40., 28.)).x, screen((40., 28.)).y];
            let outside = (b.y.ceil() as u32 + 3..(b.y + b.height).floor() as u32 - 3)
                .flat_map(|y| {
                    (b.x.ceil() as u32 + 3..(b.x + b.width).floor() as u32 - 3)
                        .map(move |x| Point::new(x as f32, y as f32))
                })
                .filter(|q| {
                    q.x < left - 9. || q.x > right + 9. || q.y < top - 9. || q.y > bottom + 9.
                });
            let bg = scheme.color("bg").into_rgba8();
            let grid = scheme.color("grid_line").into_rgba8();
            let delta = |a: [u8; 4], b: [u8; 4]| {
                a[..3]
                    .iter()
                    .zip(&b[..3])
                    .map(|(&a, &b)| u16::from(a.abs_diff(b)))
                    .sum::<u16>()
            };
            let mut counts = [0usize; 2];
            for q in outside {
                let c = rgb_at(&p, q);
                counts[0] += usize::from(c == bg);
                counts[1] += usize::from(delta(c, grid) < (delta(bg, grid) * 2 / 3).min(50));
            }
            assert!(
                counts[0] > 3000 && counts[1] > 20,
                "{theme}: background/grid evidence {counts:?}"
            );
            let accent = scheme.color("comp_sel").into_rgba8();
            let handle = screen((0., 0.));
            let selected = ((handle.y as i32 - 7)..=(handle.y as i32 + 7))
                .flat_map(|y| {
                    ((handle.x as i32 - 7)..=(handle.x as i32 + 7))
                        .map(move |x| Point::new(x as f32, y as f32))
                })
                .filter(|&q| delta(rgb_at(&p, q), accent) <= 35)
                .count();
            assert!(
                selected > 9,
                "{theme}: selected handle accent evidence {selected}"
            );
            // Compare every pixel of a broad interior region (including the
            // front track, back pad, mask and the whole silk label).
            let material = ((top as u32 + 8)..(bottom as u32 - 8))
                .flat_map(|y| {
                    (left as u32 + 8..right as u32 - 8).map(move |x| Point::new(x as f32, y as f32))
                })
                .map(|q| rgb_at(&p, q))
                .collect::<Vec<_>>();
            if let Some(first) = &initial_material {
                assert_eq!(
                    *first, material,
                    "{theme}: saved pigments changed with theme"
                );
            } else {
                initial_material = Some(material);
            }
            assert_eq!(rgb_at(&p, screen((12., 12.))), [49, 166, 98, 255]);
            // Pad number can occupy its center: sample inside one flank.
            assert_eq!(rgb_at(&p, screen((26.64, 14.4))), [51, 88, 189, 255]);
            let w = a.physical.as_ref().unwrap();
            assert_eq!(fs::read(&tmp_board).unwrap(), raw);
            assert!(!w.dirty());
            assert_eq!(w.viewport.center, view.center);
            assert_eq!(w.viewport.zoom, view.zoom);
            if slug == "dark" {
                initial_dark = Some(p.data().to_vec());
            }
            if slug == "dark-again" {
                // Compare only the canvas itself so menu selection chrome
                // unrelated to the document cannot make this flaky.
                let before = initial_dark.as_ref().unwrap();
                for y in b.y.ceil() as usize + 2..(b.y + b.height).floor() as usize - 2 {
                    let i = (y * W as usize + b.x.ceil() as usize + 2) * 4;
                    let j = (y * W as usize + (b.x + b.width).floor() as usize - 2) * 4;
                    assert_eq!(before[i..j], p.data()[i..j]);
                }
            }
            record(&format!("pcb30-canvas-{slug}.png"), &p);
        }
    }
}
