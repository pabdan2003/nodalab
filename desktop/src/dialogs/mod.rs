//! Sheet-owned tools. Each window has its own draft, and cancellable jobs are
//! addressed by window id so that late events cannot populate a new tool.
pub mod analyzer;
mod bands;
mod blocks;
#[cfg(test)]
mod board_library_tests;
mod mos;
pub(crate) mod picker;
pub(crate) mod power;
pub(crate) mod power_nav;
mod preview;
#[cfg(all(test, target_os = "macos"))]
mod render_tests;
mod rtl;
mod serial;
pub(crate) type HeaderLevels = (usize, Vec<(usize, bool)>);
pub(crate) mod sweep;
mod vcd;
use super::*;
use crate::ui::{action, bold, choice, field_style};
use iced::{
    Alignment::Center,
    Point, Rectangle, Renderer, mouse,
    widget::{
        Column,
        canvas::{self, Frame, Path as Shape, Stroke},
        column, container, horizontal_space, pick_list, radio, row, scrollable, text, text_input,
    },
};
use sim::sweep::Sweep;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Mos,
    Dimensions,
    Instance,
    NewCell,
    ExtractCell,
    ImportCell,
    Analyzer,
    Serial,
    Rtl,
    Vcd,
    BuildLogic,
    Library,
    CreateBlock,
    Symbol(usize),
    Picker(&'static str),
    Unit(Pt),
    Bode,
    Dc,
    Power,
    Erc,
    Bands,
    Title,
    PaperSize,
    PaperWidth,
    Rename(usize),
    Clock,
}
#[derive(Debug, Clone)]
pub enum Event {
    PlaceMos,
    Edit(&'static str, String),
    Side(usize, String),
    Analyze(analyzer::Change),
    Serial(serial::Action),
    VcdReady(window::Id, Result<Arc<vcd::Trace>, String>),
    VcdSignal(window::Id, usize),
    VcdPage(window::Id, bool),
    Item(picker::Item),
    PickerViewport(window::Id, scrollable::Viewport),
    Accept,
    Cancel,
    Done(Arc<AtomicBool>, Result<Arc<Sweep>, String>),
    Cursor(f64),
    Bode(sweep::Navigation),
    Export,
    MapShot(window::Id, Rectangle, window::Screenshot),
    LoadLogo,
    LoadRtl,
    CompileRtl,
    LoadRtlFirmware,
    ImportBlock,
    ManageLibraries,
    Band(usize, usize),
    Count(usize),
    Plot(window::Id, power_nav::Navigation),
}
type Fields = BTreeMap<&'static str, String>;
pub struct Dialog {
    pub id: window::Id,
    kind: Kind,
    blocks: BTreeMap<String, Value>,
    pins: Vec<Value>,
    serial: serial::Console,
    rtl: Option<rtl::Session>,
    fields: Fields,
    mask_cells: Vec<String>,
    mask_library: Option<Box<physical::Workspace>>,
    error: String,
    options: Vec<(String, picker::Item)>,
    warnings: Vec<(String, &'static str)>,
    selected: Option<picker::Item>,
    external: Vec<crate::plugin_library::Component>,
    picker: picker::State,
    sweep: Option<Arc<Sweep>>,
    running: Option<Arc<AtomicBool>>,
    cursor: usize,
    bode: sweep::Viewport,
    bands: bands::Bands,
    power: power::Power,
    logo: logo::Cache,
    vcd: vcd::State,
}
impl Drop for Dialog {
    fn drop(&mut self) {
        self.cancel();
    }
}
fn msg(e: Event) -> Msg {
    Msg::Dialog(e)
}
fn input<'a>(fields: &'a Fields, key: &'static str) -> Element<'a, Msg> {
    text_input("", &fields[key])
        .size(13)
        .padding(6)
        .style(field_style)
        .on_input(move |s| msg(Event::Edit(key, s)))
        .on_submit(msg(Event::Accept))
        .into()
}
// Only call this for semantically numeric inputs, not a title, pin,
// search term, serial command or 0/1/X truth-table state.
fn number_field<'a>(
    fields: &'a Fields,
    key: &'static str,
    step: crate::number_input::Step,
) -> Element<'a, Msg> {
    let input =
        crate::number_input::input("", &fields[key], step, move |s| msg(Event::Edit(key, s)))
            .size(13)
            .padding(6)
            .style(field_style)
            .on_submit(msg(Event::Accept));
    container(input)
        .id(container::Id::new(format!("dialog-number-{key}")))
        .into()
}
fn field<'a>(label: impl Into<String>, el: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    row![text(label.into()).size(13).width(146), el.into()]
        .align_y(Center)
        .spacing(6)
        .into()
}
fn pick<'a>(fields: &'a Fields, key: &'static str, opts: Vec<String>) -> Element<'a, Msg> {
    pick_list(
        opts,
        fields.get(key).cloned().filter(|s| !s.is_empty()),
        move |s| msg(Event::Edit(key, s)),
    )
    .style(ui::selector)
    .width(Fill)
    .text_size(12)
    .padding(6)
    .into()
}
fn limit_title_text(text: &str) -> String {
    let mut length = 0;
    text.chars()
        .take_while(|c| {
            length += c.len_utf16();
            length <= 80
        })
        .collect()
}

pub(crate) const TITLE: [(&str, &str, &str); 6] = [
    ("title", "Title", "Título"),
    ("project", "Project", "Proyecto"),
    ("author", "Author", "Autor"),
    ("date", "Date", "Fecha"),
    ("revision", "Revision", "Revisión"),
    ("sheet", "Sheet", "Hoja"),
];

impl Dialog {
    fn cancel(&mut self) {
        if let Some(token) = self.running.take() {
            token.store(true, Ordering::Relaxed);
        }
    }
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn title(&self, a: &App) -> String {
        let t = |en, es| a.tr(en, es);
        if self.kind == Kind::Serial
            && let Some(board) = self.serial.board_reference()
        {
            return format!("{board} · {}", t("Serial monitor", "Monitor serie"));
        }
        match self.kind {
            Kind::Rtl => t(
                "RTL schematic co-simulation",
                "Cosimulación RTL del esquema",
            ),
            Kind::Serial => t("Serial monitor", "Monitor serie"),
            Kind::Vcd => t("VCD Trace", "Traza VCD"),
            Kind::Analyzer => t("Analyze Digital Circuit", "Analizar circuito digital"),
            Kind::BuildLogic => t(
                "Build Circuit Automatically",
                "Construir circuito automáticamente",
            ),
            Kind::Library => t("Subcircuits", "Subcircuitos"),
            Kind::CreateBlock => t("Create Subcircuit", "Crear subcircuito"),
            Kind::Symbol(i) => match crate::document::kind(&parts(a.sheet())[i]) {
                "PORT" => t("Subcircuit Port", "Puerto del subcircuito"),
                "SUBCKT" => t("IC Appearance", "Apariencia del CI"),
                _ => t("Net label", "Etiqueta de red"),
            },
            Kind::Picker(group) => match group {
                "passive" => t("Passive", "Pasivos"),
                "sources" => t("Sources", "Fuentes"),
                "instruments" => t("Instruments", "Instrumentos"),
                "sensors" => t("Sensors", "Sensores"),
                "digital" => "Digital",
                "semi" => t("Semiconductors", "Semiconductores"),
                "ref" => t("Reference", "Referencia"),
                "misc" => t("Miscellaneous", "Varios"),
                "external" => t("External libraries", "Bibliotecas externas"),
                _ => t("Search components", "Buscar componentes"),
            },
            Kind::Unit(_) => t("TL082 — Select Unit", "TL082 — Seleccionar unidad"),
            Kind::Bode => t(
                "Bode / Transfer Function Analysis",
                "Bode / Función de transferencia",
            ),
            Kind::Dc => t("DC source sweep", "Barrido de fuente CC"),
            Kind::Power => t("Power Triangle", "Triángulo de potencias"),
            Kind::Erc => t("Electrical Rules Check", "Reglas eléctricas"),
            Kind::Bands => t("Resistor Color Code", "Código de colores"),
            Kind::Rename(_) => t("Rename sheet", "Renombrar hoja"),
            Kind::Mos => "MOS · SG13G2",
            Kind::Dimensions => t("Rectangle dimensions", "Dimensiones del rectángulo"),
            Kind::Instance => t("Instance", "Instancia"),
            Kind::ExtractCell => t("Cell from selection", "Celda desde selección"),
            Kind::ImportCell => t("Import GDS cell", "Importar celda GDS"),
            Kind::NewCell => t("New cell", "Nueva celda"),
            Kind::Title => t("Edit title block", "Editar cajetín"),
            Kind::PaperSize => t("Paper size", "Tamaño de papel"),
            Kind::PaperWidth => t("Paper line width", "Grosor del marco"),
            Kind::Clock => t("CLK Frequency", "Frecuencia CLK"),
        }
        .into()
    }
    fn new(a: &App, id: window::Id, kind: Kind) -> Self {
        let mut d = Self {
            id,
            kind,
            blocks: Default::default(),
            pins: vec![],
            serial: Default::default(),
            rtl: None,
            fields: Fields::new(),
            mask_cells: vec![],
            mask_library: None,
            error: String::new(),
            options: vec![],
            warnings: vec![],
            selected: None,
            external: Vec::new(),
            picker: Default::default(),
            sweep: None,
            running: None,
            cursor: 0,
            bode: Default::default(),
            bands: Default::default(),
            power: Default::default(),
            logo: Default::default(),
            vcd: Default::default(),
        };
        match kind {
            Kind::Mos => d.init_mos(),
            Kind::Dimensions => d.fields.extend(
                [
                    ("x", "0"),
                    ("y", "0"),
                    ("width", "10000"),
                    ("height", "10000"),
                ]
                .map(|(k, v)| (k, v.to_owned())),
            ),
            Kind::NewCell | Kind::ExtractCell => {
                d.fields.insert("cell", String::new());
            }
            Kind::Instance => {
                let cells = a.physical.as_ref().unwrap().placement_choices();
                if cells.is_empty() {
                    d.error = a.tr("Create another cell first. Cyclic references are not allowed.","Crea otra celda primero. Las referencias cíclicas no están permitidas.").into();
                }
                d.fields
                    .insert("cell", cells.first().cloned().unwrap_or_default());
                d.mask_cells = cells;
            }
            Kind::Serial => {
                d.init_serial();
                d.serial.origin(a);
                if let Some(i) = a.selected()
                    && let Some(chip) = boards::chip(&parts(a.sheet())[i])
                {
                    d.fields.insert("chip", chip.to_owned());
                    d.serial.bind(a, i);
                }
            }
            Kind::Analyzer | Kind::BuildLogic => {
                for k in ["inputs", "outputs"] {
                    d.fields.insert(k, String::new());
                }
                d.fields.insert(
                    "sheet",
                    a.tr("Simplified circuit", "Circuito simplificado").into(),
                );
            }
            Kind::Library | Kind::CreateBlock => {
                d.blocks = project::library();
                d.fields.insert(
                    "block",
                    if kind == Kind::Library {
                        d.blocks.keys().next().cloned().unwrap_or_default()
                    } else {
                        String::new()
                    },
                );
            }
            Kind::Symbol(i) => {
                let c = &parts(a.sheet())[i];
                let keys: &[&str] = match crate::document::kind(c) {
                    "SUBCKT" => &["ic_label", "ic_body_color", "ic_text_color"],
                    "PORT" => &["port_name", "port_dir"],
                    _ => &["sheet_label"],
                };
                for &key in keys {
                    d.fields.insert(key, string(c, key).into());
                }
                d.pins = list(c, "ic_pins").to_vec();
            }
            Kind::Picker(key) => {
                d.options = a
                    .menu_items(key)
                    .into_iter()
                    .filter_map(|(label, m)| {
                        if let Msg::Tool(Tool::Place(k)) = m {
                            Some((label, picker::Item::Catalog(k)))
                        } else {
                            None
                        }
                    })
                    .collect();
                if matches!(key, "external" | "search") {
                    d.external.clone_from(&a.appearance.packages.components);
                    let clip = |s: &str| {
                        if s.chars().count() > 34 {
                            format!("{}…", s.chars().take(33).collect::<String>())
                        } else {
                            s.to_owned()
                        }
                    };
                    d.options
                        .extend(d.external.iter().enumerate().map(|(i, c)| {
                            (
                                format!(
                                    "▣   {}\n    {}",
                                    clip(c.display_name()),
                                    clip(c.library_name())
                                ),
                                picker::Item::External(i),
                            )
                        }));
                }
                d.fields.insert("query", String::new());
                d.selected = d.options.first().map(|o| o.1);
            }
            Kind::Unit(_) => {
                d.fields.insert("unit", "A".into());
            }
            Kind::Rename(i) => {
                d.fields.insert("sheet", a.sheet_label(i));
            }
            Kind::PaperSize => {
                let paper = string(a.sheet(), "paper_format");
                let paper = if board::PAPER_SIZES.contains(&paper) {
                    paper
                } else {
                    "A4"
                };
                d.fields.insert("paper", paper.into());
            }
            Kind::PaperWidth => {
                d.fields
                    .insert("line", num(a.sheet(), "paper_line_width", 2.5).to_string());
            }
            Kind::Title => {
                d.fields.insert(
                    "logo_data",
                    string(&a.sheet()["title_block"], "logo_data").to_owned(),
                );
                d.fields.insert(
                    "logo_mode",
                    if a.sheet()["title_block"]["logo_mode"] == "monochrome" {
                        "monochrome"
                    } else {
                        "color"
                    }
                    .into(),
                );
                for (k, _, _) in TITLE {
                    d.fields
                        .insert(k, limit_title_text(string(&a.sheet()["title_block"], k)));
                }
            }
            Kind::Clock => {
                let f = parts(a.sheet())
                    .iter()
                    .find(|c| document::kind(c) == "CLK")
                    .map_or(1., |c| num(c, "frequency", 1.));
                d.fields.insert("hz", f.to_string());
            }
            Kind::Power => {
                d.fields.extend([
                    ("pf", "1.000".into()),
                    (
                        "type",
                        a.tr("Auto (same domain)", "Auto (mismo dominio)").into(),
                    ),
                    ("decimals", "4".into()),
                ]);
                d.power = power::Power::new(a);
            }
            Kind::Erc => d.warnings = electrical_rules(a),
            Kind::Bode | Kind::Dc => d.init_sweep(a),
            _ => (),
        }
        d
    }
    fn matches(&self, label: &str, item: picker::Item) -> bool {
        match item {
            picker::Item::Catalog(k) => ui::picker_matches(&self.fields["query"], label, k),
            picker::Item::External(i) => {
                let c = &self.external[i];
                ui::picker_matches(
                    &self.fields["query"],
                    &format!("{} {}", c.display_name(), c.library_name()),
                    c.key(),
                )
            }
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn power_window(&self) -> Option<window::Id> {
        (self.kind == Kind::Power).then_some(self.id)
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn bode_window(&self) -> Option<window::Id> {
        (self.kind == Kind::Bode).then_some(self.id)
    }
    pub(crate) fn is_rtl(&self) -> bool {
        self.kind == Kind::Rtl
    }
    pub(crate) fn is_serial(&self) -> bool {
        self.kind == Kind::Serial
    }
    pub(crate) fn is_picker(&self) -> bool {
        matches!(self.kind, Kind::Picker(_))
    }
    fn picker_rows(&self) -> impl Iterator<Item = picker::Row<'_>> {
        picker::rows(
            self.options
                .iter()
                .filter(|(label, item)| self.matches(label, *item))
                .map(|(label, k)| (label.as_str(), *k)),
        )
    }
    pub fn view<'a>(&'a self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let ok = |title| choice(title, msg(Event::Accept), true);
        let cancel = || action(t("Cancel", "Cancelar"), msg(Event::Cancel));
        let body: Element<Msg> = match self.kind {
            Kind::Picker(_) => {
                let mut options = Column::new().spacing(picker::ROW_GAP);
                for row in self.picker_rows() {
                    let option = ui::picker_option(
                        row.label,
                        msg(Event::Item(row.item)),
                        self.selected == Some(row.item),
                        row.height,
                    );
                    options = match row.item {
                        picker::Item::Catalog(_) => options.push(option),
                        picker::Item::External(i) => options.push(
                            container(option)
                                .id(container::Id::new(format!("external-component-{i}"))),
                        ),
                    };
                }
                if self.kind == Kind::Picker("external") && self.options.is_empty() {
                    options = options.push(text(t(
                        "No compatible components installed. Install a local library or check the inventory in Settings.",
                        "No hay componentes compatibles instalados. Instala una biblioteca local o revisa la lista en Ajustes."
                    )).size(13));
                }
                let id = self.id;
                let list_focused = self.picker.list_focused();
                let left = column![
                    text_input(
                        t("Part, voltage or footprint", "Componente, voltaje o huella"),
                        &self.fields["query"]
                    )
                    .id(text_input::Id::new(picker::SEARCH_ID))
                    .style(field_style)
                    .size(13)
                    .padding(6)
                    .on_input(|s| msg(Event::Edit("query", s)))
                    .on_submit(msg(Event::Accept)),
                    container(
                        scrollable(options)
                            .id(scrollable::Id::new(picker::LIST_ID))
                            .on_scroll(move |viewport| msg(Event::PickerViewport(id, viewport)))
                    )
                    .style(move |_| {
                        let style = container::Style::default().background(BODY);
                        if list_focused {
                            style.border(iced::Border {
                                color: BLUE,
                                width: 1.,
                                ..Default::default()
                            })
                        } else {
                            style
                        }
                    })
                    .height(Fill)
                    .width(Fill)
                    .padding(5),
                    row![
                        horizontal_space(),
                        container(
                            ok(t("Place", "Colocar"))
                                .on_press_maybe(self.selected.map(|_| msg(Event::Accept))),
                        )
                        .id(container::Id::new("picker-place-component")),
                        cancel()
                    ]
                    .spacing(10)
                ]
                .spacing(10)
                .width(315);
                let preview = column![
                    text(t("Preview", "Vista previa"))
                        .font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..if cfg!(target_os = "macos") {
                                iced::Font::with_name("Menlo")
                            } else {
                                iced::Font::MONOSPACE
                            }
                        })
                        .size(12)
                        .color(a.appearance.scheme().color("component")),
                    canvas::Canvas::new(preview::Canvas(
                        self.selected.map(|choice| match choice {
                            picker::Item::Catalog(k) => preview::Sample::Catalog(k),
                            picker::Item::External(i) =>
                                preview::Sample::External(self.external[i].definition()),
                        }),
                        a.appearance.scheme(),
                    ))
                    .width(preview::WIDTH)
                    .height(preview::HEIGHT)
                ]
                .spacing(10)
                .width(preview::WIDTH);
                let main = row![left, preview].height(Fill).spacing(14);
                if self.kind == Kind::Picker("external") {
                    column![
                        text(t("Installed components", "Componentes instalados")).size(14).font(bold()),
                        main,
                        text(t(
                            "Install a local .nodalab-library.json for schematic components, or a trusted .whl for optional board backends, in Settings.",
                            "Desde Ajustes, instala un .nodalab-library.json local para componentes o un .whl de confianza para placas opcionales."
                        )).size(12),
                        container(action(t("Manage libraries…", "Gestionar bibliotecas…"), msg(Event::ManageLibraries)))
                            .id(container::Id::new("manage-external-libraries"))
                    ].spacing(6).height(Fill).into()
                } else {
                    main.into()
                }
            }
            Kind::Unit(_) => {
                let unit = |k: &'static str, pins: &str| {
                    radio(
                        format!("{} {k}  ({pins})", t("Unit", "Unidad")),
                        k,
                        Some(self.fields["unit"].as_str()),
                        |v| msg(Event::Edit("unit", v.into())),
                    )
                    .size(16)
                    .text_size(13)
                };
                column![text(t("The TL082 contains two op-amps in the same IC. Which unit would you like to place on the schematic?","El TL082 contiene dos operacionales en el mismo integrado. Elige la unidad que quieres colocar.")).size(13).center().width(Fill),
                   row![unit("A","1 · 2 · 3"),horizontal_space(),unit("B","7 · 6 · 5")],ok(t("Place","Colocar")).width(Fill)].spacing(18).into()
            }
            Kind::Rename(_) => column![
                field(t("New name", "Nombre nuevo"), input(&self.fields, "sheet")),
                row![horizontal_space(), ok("OK"), cancel()]
            ]
            .spacing(12)
            .into(),
            Kind::Title | Kind::Clock => {
                let mut fields = Column::new().spacing(7);
                if self.kind == Kind::Title {
                    for (k, en, es) in TITLE {
                        fields = fields.push(
                            row![
                                text(format!("{}:", t(en, es))).width(74).size(13),
                                input(&self.fields, k)
                            ]
                            .align_y(Center),
                        );
                    }
                    let mono = self.fields["logo_mode"] == "monochrome";
                    let preview: Element<Msg> =
                        if let Some(handle) = self.logo.get(&self.fields["logo_data"], mono) {
                            iced::widget::image(handle).width(96).height(64).into()
                        } else {
                            text(t("No logo", "Sin logo")).size(11).width(96).into()
                        };
                    let modes = [t("Color", "Color"), t("Monochrome", "Monocromo")];
                    fields = fields.push(
                        row![
                            text(t("Logo:", "Logotipo:")).size(13).width(68),
                            preview,
                            action(t("Load…", "Cargar…"), msg(Event::LoadLogo)),
                            action(
                                t("Clear", "Quitar"),
                                msg(Event::Edit("logo_data", String::new()))
                            ),
                            pick_list(modes, Some(modes[mono as usize]), move |v| msg(
                                Event::Edit(
                                    "logo_mode",
                                    if v == modes[1] { "monochrome" } else { "color" }.into()
                                )
                            ))
                            .style(ui::selector)
                            .text_size(12)
                        ]
                        .spacing(6)
                        .align_y(Center),
                    );
                } else {
                    fields = fields.push(field(
                        t("Frequency (Hz)", "Frecuencia (Hz)"),
                        number_field(
                            &self.fields,
                            "hz",
                            crate::number_input::Step::engineering(1, 0)
                                .bounded(f64::MIN_POSITIVE, f64::MAX),
                        ),
                    ));
                }
                fields
                    .push(row![horizontal_space(), ok("OK"), cancel()].spacing(8))
                    .into()
            }
            Kind::PaperSize | Kind::PaperWidth => {
                let setting = if self.kind == Kind::PaperSize {
                    field(
                        t("Paper", "Papel"),
                        pick(
                            &self.fields,
                            "paper",
                            board::PAPER_SIZES.map(String::from).to_vec(),
                        ),
                    )
                } else {
                    field(
                        t("Width", "Grosor"),
                        number_field(
                            &self.fields,
                            "line",
                            crate::number_input::Step::localized(1, 1).bounded(0.5, 10.),
                        ),
                    )
                };
                column![
                    setting,
                    row![horizontal_space(), ok("OK"), cancel()].spacing(8)
                ]
                .spacing(10)
                .into()
            }
            Kind::Mos => self.mos_view(a),
            Kind::Dimensions
            | Kind::Instance
            | Kind::NewCell
            | Kind::ExtractCell
            | Kind::ImportCell => self.mask_form(a),
            Kind::Dc | Kind::Bode => self.sweep_view(a),
            Kind::Power => self.power.view(a, &self.fields, self.id),
            Kind::Erc => {
                let mut list = Column::new().spacing(8);
                if self.warnings.is_empty() {
                    list = list.push(text(t("No warnings", "Sin advertencias")));
                }
                for (detail, severity) in &self.warnings {
                    list = list.push(
                        row![
                            text(*severity).color(rgb(0xf2b45f)).font(bold()),
                            text(detail)
                        ]
                        .spacing(10),
                    );
                }
                column![
                    scrollable(list).height(Fill),
                    row![
                        horizontal_space(),
                        action(t("Close", "Cerrar"), msg(Event::Cancel))
                    ]
                ]
                .into()
            }
            Kind::Library | Kind::CreateBlock | Kind::Symbol(_) => self.blocks_view(a),
            Kind::Analyzer | Kind::BuildLogic => {
                a.table.view(a, &self.fields, self.kind == Kind::BuildLogic)
            }
            Kind::Serial => self.serial_view(a),
            Kind::Rtl => self.rtl_view(a),
            Kind::Vcd => self.vcd.view(a, self.id, self.error.is_empty()),
            Kind::Bands => self.bands.view(a),
        };
        let mut page = column![body].height(Fill).spacing(6);
        let power_theme =
            (self.kind == Kind::Power || self.is_mask()).then(|| a.appearance.scheme());
        if !self.error.is_empty() {
            let error_color = power_theme.map_or(RED, |t| t.color("text"));
            page = page.push(text(&self.error).color(error_color).size(12));
        }
        let background = power_theme.map_or(PANEL, |t| t.color("panel"));
        container(page)
            .width(Fill)
            .height(Fill)
            .padding(14)
            .style(move |_| container::Style::default().background(background))
            .into()
    }
}
impl App {
    pub fn open_dialog(&mut self, kind: Kind) -> Task<Msg> {
        self.open_dialog_path(kind, None)
    }
    pub(crate) fn open_dialog_path(&mut self, kind: Kind, trace: Option<PathBuf>) -> Task<Msg> {
        if kind.is_mask()
            && !self
                .physical
                .as_ref()
                .is_some_and(physical::Workspace::mask_editor_available)
        {
            return Task::none();
        }
        if kind == Kind::Rtl && (!self.paused || self.busy) {
            self.fail(self.tr(
                "Stop the simulation before stepping RTL",
                "Detén la simulación antes de avanzar RTL",
            ));
            return Task::none();
        }
        self.menu = None;
        self.filter.clear();
        let library = if kind == Kind::ImportCell {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("GDSII", &["gds", "gdsii"])
                .pick_file()
            else {
                return Task::none();
            };
            match physical::Workspace::open(&path) {
                Ok(w) => Some(Box::new(w)),
                Err(e) => {
                    self.fail(e);
                    return Task::none();
                }
            }
        } else {
            None
        };
        let vcd_path = if trace.is_some() {
            trace
        } else if kind == Kind::Vcd {
            let Some(path) = rfd::FileDialog::new()
                .set_title(self.tr("Open VCD Trace", "Abrir traza VCD"))
                .add_filter("VCD", &["vcd"])
                .pick_file()
            else {
                return Task::none();
            };
            Some(path)
        } else {
            None
        };
        let (w, h) = match kind {
            Kind::Vcd => (680., 490.),
            Kind::Picker("external") => (644., 410.),
            Kind::Picker(_) => (644., 358.),
            Kind::Unit(_) => (362., 166.),
            Kind::Mos => (384., 316.),
            Kind::Dimensions => (366., 240.),
            Kind::Instance | Kind::NewCell | Kind::ExtractCell | Kind::ImportCell => (410., 190.),
            Kind::Title => (510., 370.),
            Kind::PaperSize | Kind::PaperWidth => (415., 128.),
            Kind::Rename(_) => (410., 124.),
            Kind::Clock => (386., 133.),
            Kind::Dc => (525., 480.),
            Kind::Bode => (1040., 740.),
            Kind::Power => (830., 615.),
            Kind::Erc => (535., 338.),
            Kind::Serial => (630., 474.),
            Kind::Rtl => (660., 470.),
            Kind::Analyzer => (820., 580.),
            Kind::BuildLogic => (448., 226.),
            Kind::Library => (380., 350.),
            Kind::CreateBlock => (450., 185.),
            Kind::Symbol(i) => match crate::document::kind(&parts(self.sheet())[i]) {
                "SUBCKT" => (380., 420.),
                "PORT" => (320., 168.),
                _ => (320., 140.),
            },
            Kind::Bands => (524., 520.),
        };
        let (id, open) = window::open(window::Settings {
            size: iced::Size::new(w, h),
            min_size: Some(iced::Size::new(w.min(730.), h.min(470.))),
            resizable: !matches!(kind, Kind::Unit(_) | Kind::Clock),
            visible: !cfg!(target_os = "macos"),
            position: window::Position::Centered,
            exit_on_close_request: false,
            ..Default::default()
        });
        let mut dialog = Dialog::new(self, id, kind);
        if let Some(w) = library {
            dialog.mask_cells = w.library_names();
            dialog.fields.insert(
                "cell",
                dialog.mask_cells.first().cloned().unwrap_or_default(),
            );
            dialog.mask_library = Some(w);
        }
        self.dialog = Some(dialog);
        #[cfg(target_os = "macos")]
        let opened = open.then(move |id| {
            if matches!(kind, Kind::Power | Kind::Bode) {
                mac::present_chart(id)
            } else {
                mac::present(id, !matches!(kind, Kind::Serial | Kind::Rtl))
            }
        });
        #[cfg(not(target_os = "macos"))]
        let opened = open.map(Msg::Focus);
        if matches!(kind, Kind::Picker(_)) {
            opened.chain(text_input::focus(text_input::Id::new(picker::SEARCH_ID)))
        } else if let Some(path) = vcd_path {
            opened.chain(Task::perform(
                async move { vcd::Trace::load(&path).map(Arc::new) },
                move |result| msg(Event::VcdReady(id, result)),
            ))
        } else {
            opened
        }
    }
    pub(crate) fn picker_event(&mut self, key: picker::Key) -> Task<Msg> {
        let Some(dialog) = self.dialog.as_mut().filter(|dialog| dialog.is_picker()) else {
            return Task::none();
        };
        match key {
            picker::Key::Accept => return self.dialog_event(Event::Accept),
            picker::Key::Cancel => return self.dialog_event(Event::Cancel),
            picker::Key::Tab => return dialog.picker.tab(),
            _ => {}
        }
        let choice = {
            let rows = dialog.picker_rows().collect::<Vec<_>>();
            dialog
                .picker
                .select(&rows, dialog.selected, key)
                .map(|index| (rows[index].item, rows[index].top, rows[index].height))
        };
        if let Some((kind, top, height)) = choice {
            dialog.selected = Some(kind);
            dialog.picker.reveal(top, height)
        } else {
            Task::none()
        }
    }
    pub fn dialog_event(&mut self, event: Event) -> Task<Msg> {
        let Some(mut d) = self.dialog.take() else {
            return Task::none();
        };
        let mut task = Task::none();
        match event {
            Event::Serial(serial::Action::Refresh(id)) if id == d.id => {}
            Event::Serial(serial::Action::Refresh(_)) => {}
            Event::Serial(serial::Action::Supply(mode)) if d.kind == Kind::Serial => {
                let changed = d.serial.change_supply(self, mode);
                self.dialog = Some(d);
                if changed && !self.paused {
                    self.refresh_simulation();
                }
                return Task::none();
            }
            Event::Serial(cmd) if d.kind == Kind::Serial => {
                d.error.clear();
                match d.serial_event(cmd) {
                    Ok(t) => task = t,
                    Err(e) => d.error = e,
                }
            }
            Event::Serial(_) => (),
            Event::VcdReady(id, result) if id == d.id && d.kind == Kind::Vcd => match result {
                Ok(trace) => d.vcd.set(trace),
                Err(error) => d.error = error,
            },
            Event::VcdSignal(id, index) if id == d.id && d.kind == Kind::Vcd => {
                d.vcd.select(index);
                task = vcd::scroll_to_start();
            }
            Event::VcdPage(id, next) if id == d.id && d.kind == Kind::Vcd => {
                d.vcd.page(next);
                task = vcd::scroll_to_start();
            }
            Event::VcdReady(..) | Event::VcdSignal(..) | Event::VcdPage(..) => {}
            Event::Analyze(analyzer::Change::Options) => {
                return panels::dismiss(d.id).chain(self.open_dialog(Kind::BuildLogic));
            }
            Event::Analyze(c) => {
                d.error = self
                    .table
                    .update(&mut d.fields, c)
                    .err()
                    .unwrap_or_default();
            }
            Event::Cancel if d.kind == Kind::BuildLogic => {
                return panels::dismiss(d.id).chain(self.open_dialog(Kind::Analyzer));
            }
            Event::ManageLibraries if d.kind == Kind::Picker("external") => {
                return panels::dismiss(d.id).chain(self.dispatch(Msg::Preferences));
            }
            Event::ManageLibraries => {}
            Event::ImportBlock => {
                if d.kind == Kind::Library
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("NODALAB .sub.json", &["json"])
                        .pick_file()
                {
                    match project::import_block(&path) {
                        Ok(def) => {
                            d.error.clear();
                            d.fields.insert("block", name(&def).into());
                            d.blocks.insert(name(&def).into(), def);
                        }
                        Err(error) => d.error = error,
                    }
                }
            }
            Event::LoadRtl | Event::CompileRtl => {
                let external = matches!(event, Event::CompileRtl);
                if d.is_rtl()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("RTL", &["json"])
                        .pick_file()
                && (!external || rfd::MessageDialog::new().set_title("Icarus Verilog")
                        .set_description(format!("{}\n{}",path.display(),self.tr("Run only HDL projects you trust. Compile and run these sources?", "Ejecuta solo proyectos HDL de confianza. ¿Compilar y ejecutar estas fuentes?")))
                        .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes) {
                        match d.load_rtl(&path, external) {
                            Ok(()) => { self.reset_results(); d.error.clear(); }
                            Err(e) => d.error = e,
                        }
                }
            }
            Event::LoadRtlFirmware => {
                if d.can_load_rtl_firmware()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Intel HEX", &["hex"])
                        .pick_file()
                {
                    d.error = project::prepare(&self.doc, self.idx)
                        .and_then(|s| d.load_rtl_firmware(&s, &path))
                        .err()
                        .unwrap_or_default();
                }
            }
            Event::Cancel => {
                if d.is_rtl() {
                    self.reset_results();
                    self.notice(self.tr("Simulation stopped", "Simulación detenida"));
                }
                return panels::dismiss(d.id);
            }
            Event::Plot(id, nav) if id == d.id && d.kind == Kind::Power => {
                nav.apply(&mut d.power.zoom, &mut d.power.offset);
            }
            Event::Plot(..) => {}
            Event::LoadLogo => {
                if let Some(file) = rfd::FileDialog::new()
                    .set_title(self.tr("Load Logo", "Cargar logotipo"))
                    .add_filter(self.tr("Images", "Imágenes"), logo::EXTENSIONS)
                    .pick_file()
                {
                    if let Some(data) = logo::load(&file) {
                        d.fields.insert("logo_data", data);
                        d.error.clear();
                    } else {
                        d.error = self
                            .tr(
                                "Invalid or oversized image (maximum 4096 × 4096, 16 MiB)",
                                "Imagen inválida o demasiado grande (máximo 4096 × 4096, 16 MiB)",
                            )
                            .into();
                    }
                }
            }
            Event::Side(j, side) => d.pins[j]["side"] = json!(side),
            Event::Item(k) if d.is_picker() => {
                if d.picker_rows().any(|row| row.item == k) {
                    d.selected = Some(k);
                    d.picker.on_row_press();
                }
            }
            Event::Item(_) => {}
            Event::PickerViewport(id, viewport) if id == d.id && d.is_picker() => {
                d.picker.viewport(viewport)
            }
            Event::PickerViewport(..) => (),
            Event::Count(n) => d.bands.set_count(n),
            Event::Band(i, v) => d.bands.colors[i] = v,
            Event::Edit(key, s) => {
                let s = if d.kind == Kind::Title && TITLE.iter().any(|(k, _, _)| *k == key) {
                    limit_title_text(&s)
                } else {
                    s
                };
                if key == "chip" && d.kind == Kind::Serial {
                    d.init_serial();
                    d.serial.reset_chip();
                }
                d.fields.insert(key, s);
                d.error.clear();
                d.power.correction = None;
                d.sweep = None;
                d.cancel();
                if key == "query" && d.is_picker() {
                    let first = d.picker_rows().next().map(|row| row.item);
                    d.selected = first;
                    task = d.picker.reset_query();
                }
            }
            Event::PlaceMos | Event::Accept if d.kind == Kind::Mos => {
                match d.apply_mos(self, matches!(event, Event::PlaceMos)) {
                    Ok(()) => return panels::dismiss(d.id),
                    Err(e) => d.error = e,
                }
            }
            Event::PlaceMos => (),
            Event::Accept => match d.kind {
                Kind::Mos => unreachable!(),
                Kind::Dimensions
                | Kind::Instance
                | Kind::NewCell
                | Kind::ExtractCell
                | Kind::ImportCell => match d.apply_mask_form(self) {
                    Ok(()) => return panels::dismiss(d.id),
                    Err(e) => d.error = e,
                },
                Kind::Rtl => {
                    if let Some(rtl) = d.rtl.as_mut() {
                        self.reset_results();
                        let result =
                            project::prepare(&self.doc, self.idx).and_then(|s| rtl.step(&s));
                        match result {
                            Ok(report) => {
                                d.error.clear();
                                self.accept(Ok(Arc::new(report)));
                            }
                            Err(e) => d.error = e,
                        }
                    }
                }
                Kind::Analyzer | Kind::Serial | Kind::Vcd => return panels::dismiss(d.id),
                Kind::BuildLogic => {
                    match self.table.clone().generate(self, d.fields["sheet"].trim()) {
                        Ok(()) => return panels::dismiss(d.id),
                        Err(e) => d.error = e,
                    }
                }
                Kind::Library | Kind::CreateBlock | Kind::Symbol(_) => match d.apply_block(self) {
                    Ok(()) => return panels::dismiss(d.id),
                    Err(e) => d.error = e,
                },
                Kind::Power => {
                    if let Err(e) = d.power.correct(self, &d.fields) {
                        d.error = e.into();
                    } else {
                        d.error.clear();
                    }
                }
                Kind::Erc => return panels::dismiss(d.id),
                Kind::Picker(_) => {
                    if let Some(choice) = d.selected {
                        self.tool = Tool::Place(match choice {
                            picker::Item::Catalog(k) => k,
                            picker::Item::External(i) => {
                                self.block = d.external[i].definition().clone();
                                "SUBCKT"
                            }
                        });
                        self.anchor = None;
                        self.select(None);
                        return panels::dismiss(d.id);
                    }
                }
                Kind::Unit(p) => {
                    let mut c = catalog::create(self.sheet(), "TL082", p);
                    let suffix = &d.fields["unit"];
                    let number = (1..)
                        .find(|n| {
                            !parts(self.sheet()).iter().any(|c| {
                                ["", "A", "B"].iter().any(|u| name(c) == format!("U{n}{u}"))
                            })
                        })
                        .unwrap();
                    c["name"] = json!(format!("U{number}{suffix}"));
                    c["tl082_unit"] = json!(suffix);
                    c["unit"] = json!("V/V");
                    self.insert_part(c);
                    return panels::dismiss(d.id);
                }
                Kind::Rename(i) => {
                    let name = d.fields["sheet"].trim();
                    if !name.is_empty() {
                        if name != string(sheet(&self.doc, i), "name") {
                            self.save_history();
                            sheet_mut(Arc::make_mut(&mut self.doc), i)["name"] = json!(name);
                        }
                        return panels::dismiss(d.id);
                    }
                    d.error = self.tr("Enter a sheet name", "Escribe un nombre").into();
                }
                Kind::PaperSize => {
                    let paper = d.fields["paper"].as_str();
                    if board::PAPER_SIZES.contains(&paper) {
                        if string(self.sheet(), "paper_format") != paper {
                            self.save_history();
                            self.edit()["paper_format"] = json!(paper);
                            if self.sheet()["paper_visible"] == true {
                                self.viewport = Viewport::fit_paper(self.sheet());
                            }
                        }
                        return panels::dismiss(d.id);
                    }
                }
                Kind::PaperWidth => {
                    let width = d.fields["line"].trim().replace(',', ".").parse::<f64>();
                    if let Ok(width) = width
                        && (0.5..=10.).contains(&width)
                    {
                        let width = (width * 10.).round() / 10.;
                        if num(self.sheet(), "paper_line_width", 2.5) != width {
                            self.save_history();
                            self.edit()["paper_line_width"] = json!(width);
                        }
                        return panels::dismiss(d.id);
                    }
                    d.error = self
                        .tr(
                            "Width must be 0.5–10",
                            "El grosor debe estar entre 0,5 y 10",
                        )
                        .into();
                }
                Kind::Title => {
                    self.save_history();
                    for (k, _, _) in TITLE {
                        self.edit()["title_block"][k] = json!(d.fields[k].trim());
                    }
                    for k in ["logo_data", "logo_mode"] {
                        self.edit()["title_block"][k] = json!(d.fields[k]);
                    }
                    self.edit()["paper_visible"] = json!(true);
                    self.edit()["title_block_visible"] = json!(true);
                    self.viewport = Viewport::fit_paper(self.sheet());
                    return panels::dismiss(d.id);
                }
                Kind::Clock => {
                    if let Some(hz) = parse_si(&d.fields["hz"]).filter(|v| *v > 0.) {
                        self.checkpoint();
                        for c in self.edit()["components"].as_array_mut().unwrap() {
                            if kind(c) == "CLK" {
                                c["frequency"] = json!(hz);
                            }
                        }
                        self.refresh_simulation();
                        return panels::dismiss(d.id);
                    }
                    d.error = self.tr("Invalid frequency", "Frecuencia inválida").into();
                }
                Kind::Dc | Kind::Bode => task = d.run(self),
                Kind::Bands => return panels::dismiss(d.id),
            },
            Event::Done(token, result) => {
                if d.running.as_ref().is_some_and(|p| Arc::ptr_eq(p, &token)) {
                    d.running = None;
                    match result {
                        Ok(s) => d.sweep = Some(s),
                        Err(e) => d.error = e,
                    }
                }
            }
            Event::Cursor(x) => {
                if let Some(s) = &d.sweep {
                    d.cursor = s.nearest_frequency_sample(x);
                }
            }
            Event::Bode(command) => {
                if d.kind == Kind::Bode {
                    task = d.navigate_bode(command);
                }
            }
            Event::Export if d.kind == Kind::Analyzer => {
                let id = d.id;
                task =
                    container::visible_bounds(container::Id::new("kmap")).and_then(move |bounds| {
                        window::screenshot(id)
                            .map(move |shot| msg(Event::MapShot(id, bounds, shot)))
                    });
            }
            Event::MapShot(id, bounds, shot) => {
                if id == d.id && d.kind == Kind::Analyzer {
                    d.error = self
                        .table
                        .export_map(bounds, shot)
                        .err()
                        .unwrap_or_default();
                }
            }
            Event::Export => {
                if let Some(s) = &d.sweep
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name(if d.kind == Kind::Dc {
                            "dc-sweep.csv"
                        } else {
                            "bode.csv"
                        })
                        .save_file()
                    && let Err(e) = atomic_write(&path, s.csv().as_bytes())
                {
                    d.error = e;
                }
            }
        }
        self.dialog = Some(d);
        task
    }
    pub fn insert_part(&mut self, c: Value) {
        let i = parts(self.sheet()).len();
        self.checkpoint();
        self.edit()["components"].as_array_mut().unwrap().push(c);
        self.tool = Tool::Select;
        self.select(Some(Selection::Part(i)));
        self.refresh_simulation();
    }
}

fn electrical_rules(a: &App) -> Vec<(String, &'static str)> {
    let s = a.sheet();
    let t = |en, es| a.tr(en, es);
    let mut warnings = vec![];
    let Ok((n, net)) = extract(s, false) else {
        return vec![(
            t("Cannot extract nets", "No se pudieron extraer las redes").into(),
            "Error",
        )];
    };
    let mut counts = vec![0; n];
    for &i in net.iter().flatten().filter(|&&i| i >= 0) {
        counts[i as usize] += 1;
    }
    let mut analog = false;
    let mut floating = vec![];
    for (c, pins) in parts(s).iter().zip(net) {
        let k = kind(c);
        if logic::digital(k)
            || matches!(
                k,
                "GND" | "NODE" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "PORT" | "KEYPAD4X4"
            )
            || c["external_definition"].is_object()
        {
            continue;
        }
        analog = true;
        for (i, id) in pins.into_iter().enumerate() {
            if id >= 0 && counts[id as usize] == 1 {
                floating.push(format!("{} · pin {}", name(c), i + 1));
            }
        }
    }
    let warn = t("Warning", "Advertencia");
    if analog && !parts(s).iter().any(|c| kind(c) == "GND") {
        warnings.push((
            t(
                "No ground node (GND) was found.",
                "Falta una conexión a tierra (GND).",
            )
            .into(),
            warn,
        ));
    }
    for pin in floating {
        warnings.push((
            format!("{} · {pin}", t("Floating pin", "Terminal flotante")),
            warn,
        ));
    }
    let points = parts(s).iter().flat_map(pins).collect::<Vec<_>>();
    let lines = wires(s).iter().map(wire).collect::<Vec<_>>();
    for (i, line) in lines.iter().enumerate() {
        for &p in line {
            if !points.iter().any(|q| near(*q, p))
                && !lines
                    .iter()
                    .enumerate()
                    .any(|(j, l)| j != i && distance(p, projection(p, *l)) < 12.)
            {
                warnings.push((
                    format!(
                        "{} · ({}, {})",
                        t("Dangling wire endpoint", "Extremo de cable suelto"),
                        p.0,
                        p.1
                    ),
                    warn,
                ));
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_chart_events_mutate_only_the_open_triangles_viewport() {
        use iced::Vector;
        use power_nav::Navigation;
        let mut a = App::new();
        a.load(
            parse(include_bytes!("../../../examples/power-factor.csin")).unwrap(),
            "power-test.csin".into(),
        );
        let _ = a.update(Msg::Show(Kind::Power));
        let first = a.dialog.as_ref().unwrap().id;
        let _ = a.update(msg(Event::Plot(
            first,
            Navigation::Pan(Vector::new(13., -21.)),
        )));
        let power = &a.dialog.as_ref().unwrap().power;
        assert_eq!((power.zoom, power.offset), (1., Vector::new(13., -21.)));
        let pivot = Vector::new(60., 30.);
        let _ = a.update(msg(Event::Plot(
            first,
            Navigation::ZoomAt {
                log_factor: 2_f64.ln(),
                pivot,
            },
        )));
        let power = &a.dialog.as_ref().unwrap().power;
        assert_eq!((power.zoom, power.offset), (2., Vector::new(-34., -72.)));
        let _ = a.update(msg(Event::Plot(first, Navigation::Reset)));
        let power = &a.dialog.as_ref().unwrap().power;
        assert_eq!((power.zoom, power.offset), (1., Vector::ZERO));
        let _ = a.update(Msg::Dismiss);
        let _ = a.update(Msg::Show(Kind::Power));
        let second = a.dialog.as_ref().unwrap();
        assert_ne!(first, second.id);
        let _ = a.update(msg(Event::Plot(
            first,
            Navigation::Pan(Vector::new(70., 80.)),
        )));
        assert_eq!(a.dialog.as_ref().unwrap().power.offset, Vector::ZERO);
    }

    #[test]
    fn erc_preserves_sheet_and_distinguishes_open_ends() {
        let mut a = App::new();
        a.load(
            json!({"components":[{"name":"R1","type":"R","x":0,"y":0}],
            "wires":[line((-200.,0.),(-40.,0.)),line((-200.,0.),(-200.,200.))]}),
            "erc.csin".into(),
        );
        let before = a.doc.clone();
        let warnings = electrical_rules(&a);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert_eq!(before, a.doc);
    }
    #[test]
    fn paper_settings_persist_without_showing_or_editing_title() {
        let mut a = App::new();
        a.load(
            json!({"components": [], "wires": [], "title_block": {"title": "Original"}}),
            "paper.csin".into(),
        );
        let _ = a.open_dialog(Kind::PaperSize);
        let _ = a.dialog_event(Event::Edit("paper", "A3".into()));
        let _ = a.dialog_event(Event::Accept);
        assert_eq!(a.sheet()["paper_format"], "A3");
        assert_ne!(a.sheet()["paper_visible"], true);
        let _ = a.open_dialog(Kind::PaperWidth);
        let _ = a.dialog_event(Event::Edit("line", "0,4".into()));
        let _ = a.dialog_event(Event::Accept);
        assert!(a.dialog.is_some());
        let _ = a.dialog_event(Event::Edit("line", "5,2".into()));
        let _ = a.dialog_event(Event::Accept);
        assert_eq!(a.sheet()["paper_line_width"], 5.2);
        assert_eq!(a.sheet()["title_block"]["title"], "Original");
        assert_ne!(a.sheet()["title_block_visible"], true);
        let _ = a.open_dialog(Kind::Title);
        let _ = a.dialog_event(Event::Edit("author", "🦀".repeat(50)));
        let _ = a.dialog_event(Event::Accept);
        assert_eq!(a.sheet()["title_block"]["author"], "🦀".repeat(40));
        assert_eq!(a.sheet()["paper_visible"], true);
        assert_eq!(a.sheet()["paper_format"], "A3");
        assert_eq!(a.sheet()["paper_line_width"], 5.2);
    }

    #[test]
    fn title_and_unit_are_undoable_and_open_stopped() {
        let mut a = App::new();
        a.load(
            json!({"components":[],"wires":[],"title_block":{"logo_data":"untouched"}}),
            "sheet.csin".into(),
        );
        let _ = a.open_dialog(Kind::Title);
        let _ = a.dialog_event(Event::Edit("project", "NODALAB".into()));
        let _ = a.dialog_event(Event::Accept);
        assert_eq!(a.sheet()["title_block"]["project"], "NODALAB");
        assert_eq!(a.sheet()["title_block"]["logo_data"], "untouched");
        assert!(a.viewport.span.0 > 2079.);
        let _ = a.open_dialog(Kind::Unit((20., 0.)));
        let _ = a.dialog_event(Event::Edit("unit", "B".into()));
        let _ = a.dialog_event(Event::Accept);
        assert_eq!(name(&parts(a.sheet())[0]), "U1B");
        assert_eq!(parts(a.sheet())[0]["tl082_unit"], "B");
        assert!(a.report.is_none() && a.live.is_none());
        let _ = a.update(Msg::Undo);
        assert!(parts(a.sheet()).is_empty());
    }
}

#[cfg(test)]
mod picker_dispatch_tests {
    use super::*;

    #[test]
    fn picker_accepts_the_keyboard_selection_only_from_its_own_window() {
        let mut app = App::new();
        let _ = app.update(Msg::New);
        let _ = app.open_dialog(Kind::Picker("passive"));
        let popup = app.dialog.as_ref().unwrap();
        let popup_id = popup.id;
        let expected = popup
            .picker_rows()
            .take(2)
            .map(|row| row.item)
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 2);
        assert_eq!(popup.selected, Some(expected[0]));

        let _ = app.update(Msg::PickerKey(window::Id::unique(), picker::Key::Next));
        assert_eq!(app.dialog.as_ref().unwrap().selected, Some(expected[0]));
        let _ = app.update(Msg::PickerKey(popup_id, picker::Key::Next));
        assert_eq!(app.dialog.as_ref().unwrap().selected, Some(expected[1]));
        assert!(parts(app.sheet()).is_empty());
        let _ = app.update(Msg::PickerKey(popup_id, picker::Key::Accept));
        assert!(app.dialog.is_none());
        let picker::Item::Catalog(kind) = expected[1] else {
            panic!("unexpected external row")
        };
        assert_eq!(app.tool, Tool::Place(kind));
        assert!(parts(app.sheet()).is_empty());
    }

    #[test]
    fn editing_the_search_resets_selection_and_enter_ignores_no_results() {
        let mut app = App::new();
        let _ = app.open_dialog(Kind::Picker("passive"));
        let id = app.dialog.as_ref().unwrap().id;
        let _ = app.update(Msg::PickerKey(id, picker::Key::Last));
        let _ = app.dialog_event(Event::Edit("query", "nothing-matches-xxyxy".into()));
        let _ = app.update(Msg::PickerKey(id, picker::Key::Next));
        let _ = app.update(Msg::PickerKey(id, picker::Key::Accept));
        assert!(app.dialog.as_ref().is_some_and(|d| d.selected.is_none()));
        let _ = app.dialog_event(Event::Edit("query", String::new()));
        let dialog = app.dialog.as_ref().unwrap();
        assert_eq!(
            dialog.selected,
            dialog.picker_rows().next().map(|row| row.item)
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod numeric_keyboard_tests {
    use super::*;
    use iced::{Font, Rectangle, Renderer, Size, keyboard, mouse};
    use iced_core::widget::{Id, Operation};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use keyboard::key::{Named, NativeCode, Physical};

    struct Find<'a>(&'a str, Option<Rectangle>);
    impl Operation for Find<'_> {
        fn container(
            &mut self,
            id: Option<&Id>,
            b: Rectangle,
            kids: &mut dyn FnMut(&mut dyn Operation),
        ) {
            if id == Some(&Id::new(self.0.to_owned())) {
                assert!(self.1.replace(b).is_none());
            }
            kids(self);
        }
    }

    pub(crate) fn press(view: Element<'_, Msg>, id: &str, dir: Named) -> Vec<Msg> {
        let mut r = Renderer::Secondary(iced_tiny_skia::Renderer::new(
            Font::with_name("Helvetica Neue"),
            iced_core::Pixels(14.),
        ));
        let mut ui = UserInterface::build(view, Size::new(1024., 980.), Cache::new(), &mut r);
        let mut found = Find(id, None);
        ui.operate(&r, &mut found);
        let at = found.1.unwrap_or_else(|| panic!("missing {id}")).center();
        assert!((0.0..980.).contains(&at.y));
        let key = keyboard::Key::Named(dir);
        let es = [
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                text: None,
                modifiers: keyboard::Modifiers::empty(),
                physical_key: Physical::Unidentified(NativeCode::Unidentified),
                location: keyboard::Location::Standard,
            }),
        ];
        let mut msgs = Vec::new();
        let (_, statuses) = ui.update(
            &es,
            mouse::Cursor::Available(at),
            &mut r,
            &mut iced_core::clipboard::Null,
            &mut msgs,
        );
        assert_eq!(
            statuses.last(),
            Some(&iced_core::event::Status::Captured),
            "{id}: arrow escaped field"
        );
        msgs
    }

    #[test]
    fn app31_clock_and_paper_width_use_keyboard_steps_without_committing_the_document() {
        let mut a = App::new();
        let id = window::Id::unique();
        let mut d = Dialog::new(&a, id, Kind::Clock);
        d.fields.insert("hz", "2.25k".into());
        let msgs = press(d.view(&a), "dialog-number-hz", Named::ArrowUp);
        assert!(matches!(&msgs[..],[Msg::Dialog(Event::Edit("hz",s))] if s=="3.25k"));
        let original = a.doc.clone();
        a.dialog = Some(d);
        for m in msgs {
            let _ = a.update(m);
        }
        assert_eq!(a.dialog.as_ref().unwrap().fields["hz"], "3.25k");
        assert!(Arc::ptr_eq(&original, &a.doc));

        let mut d = Dialog::new(&a, id, Kind::PaperWidth);
        d.fields.insert("line", "2,5".into());
        let msgs = press(d.view(&a), "dialog-number-line", Named::ArrowDown);
        assert!(matches!(&msgs[..],[Msg::Dialog(Event::Edit("line",s))] if s=="2,4"));
        d.fields.insert("line", "0,5".into());
        assert!(press(d.view(&a), "dialog-number-line", Named::ArrowDown).is_empty());
        assert!(Arc::ptr_eq(&original, &a.doc));
    }
}
