// SPDX-License-Identifier: MIT
//! Shared component shelf for the two projections of a schematic sheet.
use super::*;
use iced::widget::{column, text_input as input, tooltip};
use std::collections::HashMap;

const SEARCH: &str = "schematic-parts-search";
const LIST: &str = "schematic-parts-list";
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Page {
    #[default]
    Sheet,
    Catalog,
    Instruments,
    Reference,
    Probes,
    Blocks,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Source {
    Sheet(usize),
    Catalog(&'static str),
    External(usize),
}
#[derive(Clone, Debug)]
pub(crate) enum Action {
    Collapse,
    Focus,
    Page(Page),
    Query(String),
    Pick(Source),
    Stamp(Pt),
}
fn msg(a: Action) -> Msg {
    Msg::Shelf(a)
}
#[derive(Default)]
pub(crate) struct State {
    collapsed: bool,
    page: Page,
    query: String,
    pub(crate) template: Value,
}
impl State {
    pub(crate) fn reset_sheet(&mut self) {
        self.template = Value::Null;
        self.query.clear();
    }
}
struct Entry {
    source: Source,
    title: String,
    detail: String,
    count: usize,
}

fn clean(c: &Value) -> Value {
    let mut out = c.clone();
    if let Some(o) = out.as_object_mut() {
        o.retain(|k, _| {
            !matches!(
                k.as_str(),
                "x" | "y"
                    | "name"
                    | "probes"
                    | "probe_offsets"
                    | "test_points"
                    | "mb102"
                    | "timer_nodes"
                    | "dig_input_nodes"
                    | "dig_analog_node"
                    | "dig_clk"
                    | "sheet_label"
                    | "port_name"
            ) && !k
                .strip_prefix("node")
                .is_some_and(|n| n.parse::<usize>().is_ok())
        });
    }
    out
}
fn summary(c: &Value) -> String {
    let unit = string(c, "unit");
    let k = kind(c);
    let description = match k {
        "SUBCKT" => string(c, "subckt_name").to_string(),
        "LED" => string(c, "led_color").into(),
        "NET_LABEL_IN" | "NET_LABEL_OUT" => string(c, "sheet_label").into(),
        _ if matches!(unit, "Ω" | "H" | "F" | "V" | "A" | "Hz") => si(value(c), unit),
        _ => String::new(),
    };
    format!("{k}   {description}").trim_end().to_owned()
}
fn sheet_entries(s: &Value) -> Vec<Entry> {
    let mut found = HashMap::new();
    let mut entries: Vec<Entry> = vec![];
    for (i, c) in parts(s).iter().enumerate() {
        let mut key = clean(c);
        if let Some(o) = key.as_object_mut() {
            o.sort_keys();
        } else {
            continue;
        }
        let index = *found.entry(key.to_string()).or_insert_with(|| {
            entries.push(Entry {
                source: Source::Sheet(i),
                title: summary(c),
                detail: String::new(),
                count: 0,
            });
            entries.len() - 1
        });
        let item = &mut entries[index];
        if item.count < 3 {
            if item.count > 0 {
                item.detail.push_str(", ")
            }
            item.detail.push_str(name(c))
        } else if item.count == 3 {
            item.detail.push_str("…")
        }
        item.count += 1;
    }
    entries
}
fn normalized(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            _ => c,
        })
        .collect()
}
fn label(s: &str) -> &str {
    s.split_once("   ").map_or(s, |(_, label)| label).trim()
}
fn search(app: &App) -> Vec<Entry> {
    let q = normalized(app.shelf.query.trim());
    let mut hits = vec![];
    let mut add = |source: Source, k: &str, title: &str, detail: &str, other: &str| {
        let aliases = match k {
            "C" => "condensador",
            "IC555" => "ne555 lm555",
            "GND" => "masa ground",
            "V" => "dc bateria",
            "R" => "resistor resistencia",
            "LED" => "diodo emisor",
            _ => "",
        };
        let keywords = normalized(&format!("{title} {detail} {other} {aliases}"));
        if !picker_matches(&q, &keywords, k) {
            return;
        }
        let rank = if k.eq_ignore_ascii_case(&q) || normalized(title) == q {
            0
        } else if normalized(title).starts_with(&q) || k.to_lowercase().starts_with(&q) {
            1
        } else {
            2
        };
        hits.push((
            rank,
            Entry {
                source,
                title: title.into(),
                detail: detail.into(),
                count: 0,
            },
        ));
    };
    let lang = app.english;
    for ((title, k), (other, _)) in catalog::picker_items("search", lang)
        .into_iter()
        .zip(catalog::picker_items("search", !lang))
    {
        add(Source::Catalog(k), k, label(title), k, label(other))
    }
    for (title, k) in app.appearance.packages.board_rows() {
        add(Source::Catalog(k), k, label(&title), k, "")
    }
    for (i, c) in app.appearance.packages.components.iter().enumerate() {
        add(
            Source::External(i),
            c.key(),
            c.display_name(),
            c.library_name(),
            "",
        )
    }
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, e)| e).collect()
}
impl App {
    fn source(&self, src: Source) -> Option<Value> {
        match src {
            Source::Sheet(i) => parts(self.sheet()).get(i).cloned(),
            Source::Catalog(k) => Some(self.placement(k, (0., 0.))),
            Source::External(i) => Some(project::instance(
                self.sheet(),
                self.appearance.packages.components.get(i)?.definition(),
                (0., 0.),
            )),
        }
    }
    pub(crate) fn repeat_part(&self, p: Pt) -> Value {
        let mut c = self.shelf.template.clone();
        let k = kind(&c);
        let mut fresh = if boards::TYPES.contains(&k) {
            boards::make(self.sheet(), k, p)
        } else {
            catalog::create(self.sheet(), k, p)
        };
        if k == "TL082" {
            let n = (1..)
                .find(|n| {
                    parts(self.sheet())
                        .iter()
                        .all(|v| ["", "A", "B"].iter().all(|u| name(v) != format!("U{n}{u}")))
                })
                .unwrap();
            fresh["name"] = json!(format!("U{n}{}", string(&c, "tl082_unit")));
        }
        for key in ["x", "y", "name", "port_name", "sheet_label"] {
            if fresh.get(key).is_none() {
                continue;
            }
            c[key] = fresh[key].take()
        }
        c
    }
    pub(crate) fn shelf_event(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Collapse => self.shelf.collapsed = !self.shelf.collapsed,
            Action::Focus => {
                self.shelf.collapsed = false;
                return input::focus(input::Id::new(SEARCH));
            }
            Action::Page(page) => {
                self.shelf.page = page;
                self.shelf.collapsed = false;
                self.shelf.query.clear();
            }
            Action::Query(q) => {
                if matches!(self.tool, Tool::Repeat | Tool::Place(_)) {
                    self.tool = Tool::Select;
                }
                self.shelf.query = q;
            }
            Action::Pick(src) => {
                let Some(c) = self.source(src) else {
                    return Task::none();
                };
                if let Some(b) = self.bench.as_mut() {
                    b.cancel()
                }
                self.anchor = None;
                self.select(None);
                self.shelf.template = clean(&c);
                if !self.shelf.query.is_empty() {
                    self.shelf.page = Page::Sheet;
                }
                self.shelf.query.clear();
                self.tool = if src == Source::Catalog("TL082") {
                    Tool::Place("TL082")
                } else {
                    Tool::Repeat
                };
                if matches!(src, Source::Sheet(_)) {
                    return Task::none();
                }
                // Leave all text fields unfocused so Esc and tool shortcuts work.
                return input::focus(input::Id::new("schematic-canvas"));
            }
            Action::Stamp(p) => {
                if self.tool == Tool::Repeat {
                    let c = self.repeat_part(p);
                    self.insert_part(c);
                    self.tool = Tool::Repeat;
                }
                return Task::none();
            }
        }
        scrollable::snap_to(scrollable::Id::new(LIST), scrollable::RelativeOffset::START)
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Fold(bool),
    Search,
    Sheet,
    Catalog,
    Instruments,
    Reference,
    Probes,
    Blocks,
}
impl canvas::Program<Msg> for Glyph {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &Renderer,
        t: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use canvas::{Path, Stroke};
        let mut f = canvas::Frame::new(r, b.size());
        let pen = Stroke::default()
            .with_width(1.55)
            .with_color(t.palette().text)
            .with_line_cap(canvas::LineCap::Round)
            .with_line_join(canvas::LineJoin::Round);
        let p = Point::new;
        let stroke = |pts: &[(f32, f32)]| {
            Path::new(|path| {
                path.move_to(p(pts[0].0, pts[0].1));
                for &(x, y) in &pts[1..] {
                    path.line_to(p(x, y))
                }
            })
        };
        match self {
            Glyph::Fold(closed) => {
                f.stroke(&Path::rectangle(p(1.5, 2.5), Size::new(17., 15.)), pen);
                f.fill_rectangle(p(5.3, 3.), Size::new(1.5, 14.), t.palette().text);
                let d = if *closed { 1. } else { -1. };
                f.stroke(
                    &stroke(&[
                        (12. - d * 1.5, 7.),
                        (12. + d * 1.5, 10.),
                        (12. - d * 1.5, 13.),
                    ]),
                    pen,
                )
            }
            Glyph::Search => {
                let ring = Path::new(|path| {
                    path.circle(p(8., 8.), 6.5);
                    path.circle(p(8., 8.), 4.8);
                });
                f.fill(
                    &ring,
                    canvas::Fill {
                        style: canvas::Style::Solid(t.palette().text),
                        rule: canvas::fill::Rule::EvenOdd,
                    },
                );
                f.stroke(&Path::line(p(12., 12.), p(18., 18.)), pen)
            }
            Glyph::Sheet => {
                for y in [4., 10., 16.] {
                    f.fill(&Path::circle(p(3., y), 1.5), t.palette().text);
                    f.fill_rectangle(p(7., y - 0.75), Size::new(11., 1.5), t.palette().text)
                }
            }
            Glyph::Catalog => {
                for x in [2., 11.] {
                    for y in [2., 11.] {
                        f.stroke(&Path::rectangle(p(x, y), Size::new(6.5, 6.5)), pen)
                    }
                }
            }
            Glyph::Instruments => {
                f.stroke(&Path::rectangle(p(1., 2.), Size::new(18., 14.)), pen);
                f.stroke(
                    &stroke(&[
                        (3., 10.),
                        (6., 10.),
                        (8., 5.),
                        (12., 13.),
                        (14., 8.),
                        (17., 8.),
                    ]),
                    pen,
                );
                f.fill_rectangle(p(6., 18.), Size::new(8., 1.5), t.palette().text);
            }
            Glyph::Reference => {
                f.stroke(&stroke(&[(10., 1.), (10., 9.), (1., 9.), (19., 9.)]), pen);
                f.stroke(&stroke(&[(4., 13.), (16., 13.), (16., 13.1)]), pen);
                f.stroke(&stroke(&[(7., 17.), (13., 17.), (13., 17.1)]), pen);
            }
            Glyph::Probes => {
                f.stroke(&stroke(&[(1., 16.), (6., 16.), (10., 11.)]), pen);
                f.stroke(
                    &stroke(&[(8., 9.), (15., 2.), (18., 5.), (11., 12.), (8., 9.)]),
                    pen,
                );
                f.stroke(&Path::line(p(6.5, 7.5), p(12.5, 13.5)), pen);
                f.fill(&Path::circle(p(5., 16.), 2.1), t.palette().primary);
            }
            Glyph::Blocks => {
                f.stroke(&Path::rectangle(p(5., 3.), Size::new(10., 14.)), pen);
                for y in [6., 10., 14.] {
                    for x in [1., 15.] {
                        f.fill_rectangle(p(x, y - 0.75), Size::new(4., 1.5), t.palette().text)
                    }
                }
            }
        }
        vec![f.into_geometry()]
    }
}

struct Preview<'a>(Value, &'a preferences::Scheme);
impl canvas::Program<Msg> for Preview<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(r, b.size());

        let (center, (mut w, mut h)) = board::part_hit_bounds(&self.0);
        if num(&self.0, "angle", 0.).rem_euclid(180.) == 90. {
            std::mem::swap(&mut w, &mut h)
        }
        let map = Viewport {
            center,
            span: (w * 2. + 16., h * 2. + 16.),
            zoom: 1.,
        }
        .map(b);
        board::draw_part_themed(&mut f, &map, &self.0, false, None, Some(self.1));
        // Render thin capacitor leads and plates together as one outline per
        // terminal. Small separate strips can disappear in the CPU preview.
        if matches!(kind(&self.0), "C" | "C_CERAMIC") {
            for sign in [-1., 1.] {
                let line = canvas::Path::new(|p| {
                    let at = |x, y| map.pt(transform(&self.0, (sign * x, y)));
                    p.move_to(at(40., 0.));
                    p.line_to(at(8., 0.));
                    p.move_to(at(8., -15.));
                    p.line_to(at(8., 15.));
                });
                f.stroke(
                    &line,
                    canvas::Stroke::default()
                        .with_color(self.1.color("component"))
                        .with_width(2.),
                );
            }
        }
        vec![f.into_geometry()]
    }
}
impl App {
    pub(crate) fn libraries(&self) -> Element<'_, Msg> {
        let t = |en, es| self.tr(en, es);
        let state = &self.shelf;
        let searching = !state.query.trim().is_empty();
        let active = |p| !state.collapsed && !searching && state.page == p;
        let rail_button =
            |icon: Glyph, title: &'static str, a: Action, on: bool, id: &'static str| {
                let btn = button(canvas(icon).width(20).height(20))
                    .padding(7)
                    .on_press(msg(a))
                    .style(move |t, s| {
                        let mut st = themed_control(t, s, on);
                        if on && s == button::Status::Active {
                            st.background = Some(theme_surface(t, "panel_brd").into())
                        }
                        st
                    });
                container(
                    tooltip(
                        btn,
                        container(text(title).size(12))
                            .padding(5)
                            .style(container::rounded_box),
                        tooltip::Position::Right,
                    )
                    .gap(5),
                )
                .id(container::Id::new(id))
            };
        let rail = column![
            rail_button(
                Glyph::Fold(state.collapsed),
                if state.collapsed {
                    t("Expand", "Expandir")
                } else {
                    t("Collapse", "Contraer")
                },
                Action::Collapse,
                false,
                "shelf-fold"
            ),
            rail_button(
                Glyph::Search,
                t("Find component", "Buscar componente"),
                Action::Focus,
                searching && !state.collapsed,
                "shelf-find"
            ),
            rail_button(
                Glyph::Sheet,
                t("On sheet", "En la hoja"),
                Action::Page(Page::Sheet),
                active(Page::Sheet),
                "shelf-sheet"
            ),
            rail_button(
                Glyph::Catalog,
                t("Catalog", "Catálogo"),
                Action::Page(Page::Catalog),
                active(Page::Catalog),
                "shelf-catalog"
            ),
            rail_button(
                Glyph::Instruments,
                t("Instruments", "Instrumentos"),
                Action::Page(Page::Instruments),
                active(Page::Instruments),
                "shelf-instruments"
            ),
            rail_button(
                Glyph::Reference,
                t("Reference", "Referencia"),
                Action::Page(Page::Reference),
                active(Page::Reference),
                "shelf-reference"
            ),
            rail_button(
                Glyph::Probes,
                t("Probes", "Sondas"),
                Action::Page(Page::Probes),
                active(Page::Probes),
                "shelf-probes"
            ),
            rail_button(
                Glyph::Blocks,
                t("Subcircuits", "Subcircuitos"),
                Action::Page(Page::Blocks),
                active(Page::Blocks),
                "shelf-blocks"
            )
        ]
        .spacing(4)
        .padding(4);
        let strip = container(scrollable(rail).direction(vertical()))
            .width(42)
            .height(Fill)
            .style(|t| container::Style::default().background(theme_surface(t, "toolbar")));
        if state.collapsed {
            return strip.into();
        }
        let entries = if searching {
            search(self)
        } else if state.page == Page::Sheet {
            sheet_entries(self.sheet())
        } else if matches!(state.page, Page::Instruments | Page::Reference) {
            let category = if state.page == Page::Reference {
                "ref"
            } else {
                "instruments"
            };
            catalog::picker_items(category, self.english)
                .into_iter()
                .map(|(title, k)| Entry {
                    source: Source::Catalog(k),
                    title: label(title).into(),
                    detail: k.into(),
                    count: 0,
                })
                .collect()
        } else {
            vec![]
        };
        let mut field = input(t("Find component…", "Buscar componente…"), &state.query)
            .id(input::Id::new(SEARCH))
            .style(field_style)
            .size(13)
            .padding(7)
            .on_input(|v| msg(Action::Query(v)));
        if searching && let Some(first) = entries.first() {
            field = field.on_submit(msg(Action::Pick(first.source)))
        }
        let mut field_row = row![field].align_y(Center);
        if !state.query.is_empty() {
            field_row = field_row.push(tiny("×", msg(Action::Query(String::new()))))
        }
        let title = if searching {
            format!("{}   {}", t("RESULTS", "RESULTADOS"), entries.len())
        } else {
            match state.page {
                Page::Sheet => format!(
                    "{}   {}",
                    t("ON SHEET", "EN LA HOJA"),
                    parts(self.sheet()).len()
                ),
                Page::Instruments => t("INSTRUMENTS", "INSTRUMENTOS").into(),
                Page::Reference => t("REFERENCE", "REFERENCIA").into(),
                Page::Catalog => t("CATALOG", "CATÁLOGO").into(),
                Page::Probes => t("PROBES", "SONDAS").into(),
                Page::Blocks => t("SUBCIRCUITS", "SUBCIRCUITOS").into(),
            }
        };
        let mut body = Column::new().width(Fill).spacing(3);
        let mut panel = column![field_row].spacing(7);
        let preview = if searching {
            entries.first().and_then(|e| self.source(e.source))
        } else if self.tool == Tool::Repeat {
            Some(self.repeat_part((0., 0.)))
        } else if let Tool::Place(k) = self.tool {
            Some(self.placement(k, (0., 0.)))
        } else {
            self.selected()
                .map(|i| parts(self.sheet())[i].clone())
                .or_else(|| entries.first().and_then(|e| self.source(e.source)))
        };
        if let Some(c) = preview {
            panel = panel.push(
                container(
                    canvas(Preview(c, self.appearance.scheme()))
                        .width(Fill)
                        .height(89),
                )
                .style(|t| container::Style::default().background(theme_surface(t, "bg"))),
            );
        }
        panel = panel.push(
            row![
                text(title).size(11).font(bold()),
                horizontal_space(),
                tiny(
                    if searching || state.page != Page::Sheet {
                        t("Sheet", "Hoja")
                    } else {
                        t("Catalog", "Catálogo")
                    },
                    msg(Action::Page(if searching || state.page != Page::Sheet {
                        Page::Sheet
                    } else {
                        Page::Catalog
                    }))
                )
            ]
            .align_y(Center),
        );
        if searching
            || matches!(
                state.page,
                Page::Sheet | Page::Reference | Page::Instruments
            )
        {
            if entries.is_empty() {
                body = body
                    .push(
                        text(if searching {
                            t("No matches", "Sin coincidencias")
                        } else {
                            t(
                                "Parts placed here will be ready to reuse.",
                                "Aquí aparecerán las piezas que coloques.",
                            )
                        })
                        .size(13),
                    )
                    .push(
                        action(
                            t("Browse catalog", "Abrir catálogo"),
                            msg(Action::Page(Page::Catalog)),
                        )
                        .width(Fill),
                    );
            }
            for (i, e) in entries.into_iter().enumerate() {
                let on = if searching {
                    i == 0
                } else if let Source::Sheet(j) = e.source {
                    self.tool == Tool::Repeat && clean(&parts(self.sheet())[j]) == state.template
                } else {
                    false
                };
                let bottom = if e.count > 1 {
                    format!("{}   ×{}", e.detail, e.count)
                } else {
                    e.detail
                };
                let item = button(
                    column![
                        text(e.title).size(13),
                        text(bottom).size(11).style(|t| theme_label(t, "text_dim"))
                    ]
                    .spacing(2),
                )
                .width(Fill)
                .padding([5, 7])
                .style(move |t, s| themed_control(t, s, on))
                .on_press(msg(Action::Pick(e.source)));
                let mut wrap = container(item);
                if i == 0 {
                    wrap = wrap.id(container::Id::new("shelf-first"))
                }
                body = body.push(wrap);
            }
        } else {
            match state.page {
                Page::Catalog => {
                    for (key, title) in [
                        ("passive", t("Passive", "Pasivos")),
                        ("sources", t("Sources", "Fuentes")),
                        ("semi", t("Semiconductors", "Semiconductores")),
                        ("sensors", t("Sensors", "Sensores")),
                        ("misc", t("Miscellaneous", "Varios")),
                        ("digital", "Digital"),
                    ] {
                        body = body
                            .push(action(title, Msg::Show(dialogs::Kind::Picker(key))).width(Fill))
                    }
                }
                Page::Probes => body = body.push(self.probe_library()),
                Page::Blocks => {
                    body = body
                        .push(
                            action(
                                t("Subcircuits…", "Subcircuitos…"),
                                Msg::Show(dialogs::Kind::Library),
                            )
                            .width(Fill),
                        )
                        .push(
                            action(
                                t("+ Create block", "+ Crear bloque"),
                                Msg::Show(dialogs::Kind::CreateBlock),
                            )
                            .width(Fill),
                        )
                }
                Page::Sheet | Page::Reference | Page::Instruments => unreachable!(),
            }
        }
        panel = panel
            .push(
                scrollable(body)
                    .id(scrollable::Id::new(LIST))
                    .direction(vertical())
                    .height(Fill),
            )
            .push(iced::widget::horizontal_rule(1))
            .push(self.external_library_button(self.touch_mode));
        row![
            strip,
            container(panel)
                .id(container::Id::new("shelf-panel"))
                .width(194)
                .height(Fill)
                .padding(8)
                .style(|t| container::Style::default().background(theme_surface(t, "comp_body")))
        ]
        .height(Fill)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> App {
        let mut a = App::new();
        a.load(empty(), "shelf.csin".into());
        a
    }
    #[test]
    fn bilingual_catalog_search() {
        let mut a = editor();
        for (q, k) in [
            ("0805 ceramico", "C_CERAMIC"),
            ("resistencia", "R"),
            ("Resistor", "R"),
            ("ne555", "IC555"),
            ("5.1 Zener", "1N4733A"),
        ] {
            let _ = a.update(msg(Action::Query(q.into())));
            assert!(
                search(&a)
                    .iter()
                    .any(|item| item.source == Source::Catalog(k)),
                "{q}"
            );
        }
    }
    #[test]
    fn sheet_variants_and_repeated_placement() {
        let mut a = editor();
        for v in [1000., 10000.] {
            let mut r = a.placement("R", (v, 0.));
            r["value"] = json!(v);
            r["node1"] = json!("N1");
            r["probes"] = json!(["V1"]);
            a.insert_part(r);
        }
        let _ = a.update(msg(Action::Pick(Source::Sheet(1))));
        for x in [120., 240.] {
            let _ = a.update(msg(Action::Stamp((x, 0.))));
        }
        let items = sheet_entries(a.sheet());
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].count, 3);
        assert_eq!(items[1].detail, "R2, R3, R4");
        let r = &parts(a.sheet())[3];
        assert_eq!(value(r), 10000.);
        assert!(r["node1"].is_null() && r["probes"].is_null());
        let _ = a.update(Msg::Dismiss);
        assert!(a.tool == Tool::Select);
        let _ = a.update(Msg::Undo);
        assert_eq!(sheet_entries(a.sheet())[1].count, 2);
    }
    #[test]
    fn shelf_stamps_on_breadboard() {
        use crate::breadboard::Action::{Hit, Open};
        let mut a = editor();
        let _ = a.update(Msg::Breadboard(Open));
        let _ = a.update(msg(Action::Query("R".into())));
        let first = search(&a)[0].source;
        let _ = a.update(msg(Action::Pick(first)));
        assert!(a.shelf.query.is_empty() && a.shelf.page == Page::Sheet);
        for h in [2, 9] {
            let _ = a.update(Msg::Breadboard(Hit(h)));
            assert!(a.tool == Tool::Repeat);
        }
        assert_eq!(sheet_entries(a.sheet())[0].detail, "R1, R2");
    }
}
