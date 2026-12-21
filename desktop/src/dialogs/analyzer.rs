use super::*;
use iced::widget::{Row, checkbox, column};
mod map;
mod synthesis;
type Cover = std::cell::OnceCell<Result<synthesis::Plan, String>>;
const MAX_INPUTS: usize = 10;
const MAX_OUTPUTS: usize = 16;
const PAGE_ROWS: usize = 64;
#[derive(Debug, Clone)]
pub enum Change {
    Tab(usize),
    Page(usize),
    Select(usize, usize),
    Add(usize),
    Remove(usize),
    Set(usize, usize, String),
    Output(String),
    Binary(bool),
    Nand(bool),
    Options,
    Mode(bool),
    Simplify(bool, bool),
    Filter(String),
    Reveal(bool),
    Notation(usize),
}
#[derive(Clone)]
pub struct Table {
    names: [Vec<String>; 2],
    columns: Vec<Vec<u8>>,
    selected: [Option<usize>; 2],
    tab: usize,
    page: usize,
    output: usize,
    binary: bool,
    nand: bool,
    filter: Option<usize>,
    reveal: bool,
    notation: usize,
    pos: bool,
    covers: [[Cover; 2]; MAX_OUTPUTS],
}
impl Default for Table {
    fn default() -> Self {
        Self {
            names: [vec!["A".into(), "B".into()], vec!["Y".into()]],
            columns: vec![vec![0; 4]],
            selected: [None, None],
            tab: 0,
            page: 0,
            output: 0,
            binary: false,
            nand: false,
            filter: None,
            reveal: false,
            notation: 1,
            pos: false,
            covers: Default::default(),
        }
    }
}
fn change(c: Change) -> Msg {
    msg(Event::Analyze(c))
}
const KEYS: [&str; 2] = ["inputs", "outputs"];
impl Table {
    pub(super) fn update(&mut self, fields: &mut Fields, c: Change) -> Result<(), String> {
        if matches!(c, Change::Set(..) | Change::Add(_) | Change::Remove(_)) {
            self.covers = Default::default();
        }
        match c {
            Change::Mode(pos) => self.pos = pos,
            Change::Filter(name) => self.filter = self.names[1].iter().position(|x| x == &name),
            Change::Reveal(on) => {
                self.reveal = on;
                self.page = 0;
            }
            Change::Simplify(pos, from_map) => {
                self.pos = pos;
                if from_map {
                    self.filter = Some(self.output);
                }
                self.tab = 2;
            }
            Change::Notation(i) => self.notation = i,
            Change::Tab(i) => self.tab = i,
            Change::Page(i) => self.page = i,
            Change::Select(k, i) => self.selected[k] = Some(i),
            Change::Add(k) => {
                let mut names = self.names[k].clone();
                for x in fields[KEYS[k]]
                    .split(|ch: char| matches!(ch, ',' | ';') || ch.is_whitespace())
                    .filter(|x| !x.is_empty())
                {
                    let mut chars = x.chars();
                    if x.eq_ignore_ascii_case("gnd")
                        || x.len() > 24
                        || !chars
                            .next()
                            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
                        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                        || names.iter().chain(&self.names[1 - k]).any(|n| n == x)
                    {
                        return Err(format!("Nombre inválido o duplicado: {x}"));
                    }
                    let max = if k == 0 { MAX_INPUTS } else { MAX_OUTPUTS };
                    if names.len() >= max {
                        return Err(format!(
                            "{}: {max}",
                            if k == 0 {
                                "Máximo de entradas"
                            } else {
                                "Máximo de salidas"
                            }
                        ));
                    }
                    names.push(x.into());
                }
                if names.len() != self.names[k].len() {
                    self.names[k] = names;
                    if k == 0 {
                        self.page = 0;
                        for c in &mut self.columns {
                            c.resize(1 << self.names[0].len(), 0);
                        }
                    } else {
                        self.columns
                            .resize(self.names[1].len(), vec![0; 1 << self.names[0].len()]);
                    }
                }
                fields.get_mut(KEYS[k]).unwrap().clear();
            }
            Change::Remove(k) => {
                if let Some(i) = self.selected[k].take() {
                    self.names[k].remove(i);
                    if k == 0 {
                        self.page = 0;
                        self.columns = vec![vec![0; 1 << self.names[0].len()]; self.names[1].len()];
                    } else {
                        self.columns.remove(i);
                        self.output = 0;
                        self.filter = None;
                    }
                }
            }
            Change::Set(j, i, raw) => {
                let v = match raw.trim().to_ascii_lowercase().as_str() {
                    "1" | "true" | "high" | "h" => 1,
                    "x" | "d" | "dc" | "-" | "?" => 2,
                    _ => 0,
                };
                if let Some(cell) = self.columns.get_mut(j).and_then(|col| col.get_mut(i)) {
                    *cell = v;
                }
            }
            Change::Output(n) => {
                self.output = self.names[1].iter().position(|x| x == &n).unwrap_or(0)
            }
            Change::Nand(on) => self.nand = on,
            Change::Binary(on) => self.binary = on,
            Change::Options => (),
        }
        Ok(())
    }
    pub(super) fn generate(&self, a: &mut App, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty()
            || list(&a.doc, "sheets")
                .iter()
                .any(|s| string(s, "name") == name)
        {
            return Err("Nombre de hoja vacío o duplicado".into());
        }
        let generated = self.build(name)?;
        a.append_sheet(generated);
        a.viewport = board::Viewport::fit(a.sheet());
        Ok(())
    }
    fn visible_rows(&self) -> (usize, Vec<usize>) {
        let mut active = 0;
        let visible = (0..(1usize << self.names[0].len()))
            .filter(|&i| {
                let used = self.columns.iter().any(|col| col[i] != 2);
                active += usize::from(used);
                used || self.reveal
            })
            .collect();
        (active, visible)
    }
    fn cell(
        &self,
        row: usize,
        out: usize,
        tint: Option<Color>,
        width: iced::Length,
    ) -> iced::widget::TextInput<'_, Msg> {
        // Each cell stores a single digit; typing or pasting replaces it
        // immediately, without having to delete the previously displayed digit.
        text_input(["0", "1", "X"][self.columns[out][row] as usize], "")
            .align_x(iced::alignment::Horizontal::Center)
            .width(width)
            .padding([3, 4])
            .size(13)
            .style(move |theme, status| {
                let mut s = field_style(theme, status);
                s.placeholder = s.value;
                if let Some(color) = tint {
                    s.background = Color { a: 0.16, ..color }.into();
                    if status != iced::widget::text_input::Status::Focused {
                        s.border.color = color;
                    }
                }
                s
            })
            .on_input(move |v| change(Change::Set(out, row, v)))
    }
    pub(super) fn view<'a>(&'a self, a: &'a App, f: &'a Fields, options: bool) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        if options {
            return column![
                field(t("Sheet name","Nombre de hoja"),input(f,"sheet")),
                checkbox(t("Use only 2-input gates","Usar solo puertas de dos entradas"),self.binary).style(ui::check_style).on_toggle(|v|change(Change::Binary(v))).text_size(13),
                checkbox(t("Build using NAND gates only","Usar solo puertas NAND"),self.nand).style(ui::check_style).on_toggle(|v|change(Change::Nand(v))).text_size(13),
                text(t("These options define how to turn the minimized equations into a new sheet.","Estas opciones definen cómo convertir las ecuaciones minimizadas en una hoja nueva.")).size(12),
                row![horizontal_space(),choice(t("OK","Aceptar"),msg(Event::Accept),true),action(t("Cancel","Cancelar"),msg(Event::Cancel))].spacing(8)
            ].spacing(10).into();
        }
        let mut tabs = Row::new().spacing(2);
        for (i, label) in [
            t("Inputs and Outputs", "Entradas y salidas"),
            t("Truth Table", "Tabla de verdad"),
            t("Simplified Equations", "Ecuaciones simplificadas"),
            t("Karnaugh Map", "Mapa de Karnaugh"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.push(choice(label, change(Change::Tab(i)), self.tab == i));
        }
        let n = self.names[0].len();
        let content: Element<Msg> = if self.tab == 0 {
            let mut groups = Row::new().spacing(14);
            for (k, &key) in KEYS.iter().enumerate() {
                let mut names = Column::new();
                for (i, name) in self.names[k].iter().enumerate() {
                    names = names.push(
                        choice(
                            name,
                            change(Change::Select(k, i)),
                            self.selected[k] == Some(i),
                        )
                        .width(Fill)
                        .padding([2, 6]),
                    );
                }
                groups = groups.push(
                    column![
                        text(if k == 0 {
                            t("Inputs", "Entradas")
                        } else {
                            t("Outputs", "Salidas")
                        })
                        .size(13),
                        container(scrollable(names))
                            .padding(4)
                            .style(|_| container::Style::default().background(INK))
                            .width(Fill)
                            .height(Fill),
                        text_input(if k == 0 { "A, B, EN" } else { "Y, S, COUT" }, &f[key])
                            .on_input(move |s| msg(Event::Edit(key, s)))
                            .on_submit(change(Change::Add(k)))
                            .size(13)
                            .style(field_style)
                            .padding(5),
                        row![
                            choice(
                                if k == 0 {
                                    t("Add input", "Añadir entrada")
                                } else {
                                    t("Add output", "Añadir salida")
                                },
                                change(Change::Add(k)),
                                true
                            )
                            .width(Fill),
                            action(
                                t("Remove selected", "Quitar selección"),
                                change(Change::Remove(k))
                            )
                            .width(Fill)
                        ]
                        .spacing(5)
                    ]
                    .spacing(6)
                    .width(Fill),
                );
            }
            column![
                groups.height(Fill),
                text(t(
                    "Adding inputs extends the truth table. Removing inputs resets it.",
                    "Añadir entradas amplía la tabla de verdad. Quitarlas la reinicia."
                ))
                .size(12)
            ]
            .spacing(10)
            .into()
        } else if n == 0 || self.names[1].is_empty() {
            text(t(
                "Define inputs and outputs first.",
                "Define las entradas y salidas.",
            ))
            .into()
        } else if self.tab == 1 {
            let col_count = n + self.names[1].len() + 1;
            let wide = col_count > 12;
            let col_width = if wide { iced::Length::Fixed(64.) } else { Fill };
            let label = |v: String| {
                text(v)
                    .font(iced::Font::MONOSPACE)
                    .size(13)
                    .width(col_width)
            };
            let mut header = row![label("#".into())];
            for x in self.names.iter().flatten() {
                header = header.push(label(x.clone()));
            }
            let mut rows = Column::new();
            let all = t("All outputs", "Todas las salidas");
            let options = std::iter::once(all.to_owned())
                .chain(self.names[1].iter().cloned())
                .collect::<Vec<_>>();
            let (active, visible) = self.visible_rows();
            let last = visible.len().saturating_sub(1) / PAGE_ROWS;
            let page = self.page.min(last);
            for &i in visible.iter().skip(page * PAGE_ROWS).take(PAGE_ROWS) {
                let mut r = row![label(i.to_string())].align_y(Center);
                for bit in (0..n).rev() {
                    r = r.push(label(((i >> bit) & 1).to_string()));
                }
                for j in 0..self.columns.len() {
                    r = r.push(self.cell(i, j, None, col_width));
                }
                rows = rows.push(r);
            }
            let grid = column![header, scrollable(rows).height(Fill)].height(Fill);
            let grid: Element<Msg> = if wide {
                scrollable(grid.width((col_count * 64) as u16))
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new(),
                    ))
                    .height(Fill)
                    .into()
            } else {
                grid.into()
            };
            let horizontal_pages = |label: &'static str, target: Option<usize>| {
                iced::widget::button(text(label).size(12))
                    .on_press_maybe(target.map(|p| change(Change::Page(p))))
            };
            let page_controls: Element<Msg> = if last == 0 {
                horizontal_space().width(0).into()
            } else {
                row![
                    horizontal_pages("‹", page.checked_sub(1)),
                    text(format!("{} / {}", page + 1, last + 1)).size(12),
                    horizontal_pages("›", (page < last).then_some(page + 1)),
                ]
                .align_y(Center)
                .spacing(6)
                .into()
            };
            column![
                text(t(
                    "Enter 0, 1 or X (don't care) in an output cell.",
                    "Escribe 0, 1 o X (indiferente) en una celda de salida."
                ))
                .size(12),
                grid,
                row![
                    text(format!(
                        "{} {active}/{}",
                        t("Active rows", "Filas activas"),
                        1usize << n
                    ))
                    .size(12),
                    checkbox(t("Show X rows", "Mostrar filas X"), self.reveal)
                        .style(ui::check_style)
                        .text_size(12)
                        .on_toggle(|on| change(Change::Reveal(on))),
                    page_controls,
                    horizontal_space(),
                    text(t("Output to simplify", "Salida a simplificar")).size(13),
                    pick_list(
                        options,
                        Some(
                            self.filter
                                .map_or_else(|| all.to_owned(), |j| self.names[1][j].clone())
                        ),
                        |name| change(Change::Filter(name))
                    )
                    .style(ui::selector)
                    .text_size(13),
                ]
                .align_y(Center)
                .spacing(10),
                row![
                    horizontal_space(),
                    choice(
                        t("Minterms (SOP)", "Mínterminos (SOP)"),
                        change(Change::Simplify(false, false)),
                        true
                    ),
                    choice(
                        t("Maxterms (POS)", "Máxterminos (POS)"),
                        change(Change::Simplify(true, false)),
                        true
                    )
                ]
                .spacing(6)
            ]
            .spacing(10)
            .into()
        } else if self.tab == 2 {
            let notations = [
                t("Mathematical (overbar)", "Matemática (barra)"),
                t("Alternative Mathematical (')", "Matemática alternativa (')"),
                t("Logic", "Lógica"),
                t("Alternative Logic", "Lógica alternativa"),
                t("Boolean Programming", "Programación booleana"),
                t("Bitwise Programming", "Programación por bits"),
            ];
            let notation = pick_list(notations, Some(notations[self.notation]), move |s| {
                change(Change::Notation(
                    notations.iter().position(|&label| label == s).unwrap_or(1),
                ))
            })
            .style(ui::selector)
            .text_size(13);
            let mut eq = Column::new().spacing(16);
            for (j, y) in self.names[1].iter().enumerate() {
                if self.filter.is_some_and(|selected| selected != j) {
                    continue;
                }
                let set = |target: u8| {
                    self.columns[j]
                        .iter()
                        .enumerate()
                        .filter(|&(_, v)| *v == target)
                        .map(|(i, _)| i.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                };
                eq = eq.push(
                    text(format!(
                        "{y}     Σm = ({})    ΠM = ({})    d = ({})",
                        set(1),
                        set(0),
                        set(2)
                    ))
                    .size(13)
                    .color(MUTED)
                    .shaping(iced::widget::text::Shaping::Advanced),
                );
                for (pos, title) in [(false, "SOP"), (true, "POS")] {
                    let expr = self.equation(j, pos).unwrap_or_else(|e| e);
                    let qualifier = if self.exact(j, pos) {
                        ""
                    } else {
                        t(
                            "   · Equivalent, minimum not guaranteed",
                            "   · Equivalente, mínimo no garantizado",
                        )
                    };
                    eq = eq.push(
                        text(format!("{title}{qualifier}     {y} = {expr}"))
                            .color(if pos == self.pos { WHITE } else { WIRE })
                            .shaping(iced::widget::text::Shaping::Advanced)
                            .font(iced::Font::MONOSPACE)
                            .size(15),
                    );
                }
            }
            column![
                row![text(t("Notation", "Notación")).size(13), notation]
                    .spacing(10)
                    .align_y(Center),
                container(scrollable(eq).height(Fill))
                    .padding(8)
                    .width(Fill)
                    .style(|_| container::Style::default().background(INK)),
                choice(
                    t(
                        "Build Circuit Automatically…",
                        "Construir circuito automáticamente…"
                    ),
                    change(Change::Options),
                    true
                )
            ]
            .into()
        } else {
            self.map_view(a)
        };
        column![
            tabs,
            container(content)
                .height(Fill)
                .padding(12)
                .style(|_| container::Style::default().background(rgb(0x161616))),
            row![
                horizontal_space(),
                action(t("Close", "Cerrar"), msg(Event::Cancel))
            ]
        ]
        .spacing(6)
        .into()
    }
}

#[test]
fn map_and_table_share_edits_and_recompute_selected_equations() {
    let mut table = Table::default();
    let mut f = Fields::from([("outputs", "Z".into())]);
    table.update(&mut f, Change::Add(1)).unwrap();
    assert_eq!(table.equation(1, false).unwrap(), "0");
    for row in [0, 1] {
        table
            .update(&mut f, Change::Set(1, row, "1".into()))
            .unwrap();
    }
    table.update(&mut f, Change::Output("Z".into())).unwrap();
    table.update(&mut f, Change::Simplify(false, true)).unwrap();
    assert_eq!(table.equation(1, false).unwrap(), "A'");
    table.update(&mut f, Change::Notation(4)).unwrap();
    assert_eq!(table.equation(1, false).unwrap(), "!A");
    assert_eq!(table.equation(1, true).unwrap(), "(!A)");
    let circuit = table.build("Demo").unwrap();
    let outputs = parts(&circuit)
        .iter()
        .filter(|c| kind(c) == "NET_LABEL_OUT")
        .map(|c| string(c, "sheet_label"))
        .collect::<Vec<_>>();
    assert_eq!(outputs, ["Z"]);
}

#[test]
fn exact_cell_input_and_variable_edits_keep_prior_truth_table_rows() {
    let mut table = Table::default();
    let mut fields = Fields::from([("inputs", "C; _enable".into())]);
    table
        .update(&mut fields, Change::Set(0, 0, "high".into()))
        .unwrap();
    table
        .update(&mut fields, Change::Set(0, 1, "-".into()))
        .unwrap();
    table.update(&mut fields, Change::Add(0)).unwrap();
    assert_eq!(table.names[0], ["A", "B", "C", "_enable"]);
    assert_eq!(table.columns[0].len(), 16);
    assert_eq!(&table.columns[0][..4], &[1, 2, 0, 0]);
    table
        .update(&mut fields, Change::Set(0, 1, "0".into()))
        .unwrap();
    assert_eq!(table.columns[0][1], 0);
    fields.insert("inputs", "9tmp".into());
    assert!(table.update(&mut fields, Change::Add(0)).is_err());
}

#[test]
fn large_truth_table_keeps_full_row_indices_and_all_output_columns() {
    let mut table = Table::default();
    let mut f = Fields::from([
        ("inputs", "C,D,E,F,G,H,I,J".into()),
        (
            "outputs",
            (1..MAX_OUTPUTS)
                .map(|n| format!("Y{n}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
    ]);
    table.update(&mut f, Change::Set(0, 3, "1".into())).unwrap();
    table.update(&mut f, Change::Add(0)).unwrap();
    table.update(&mut f, Change::Add(1)).unwrap();
    assert_eq!(table.columns.len(), MAX_OUTPUTS);
    assert_eq!(table.columns[0].len(), 1024);
    let (_, row_indices) = table.visible_rows();
    let last = row_indices.chunks(PAGE_ROWS).last().unwrap();
    assert_eq!(last, (960..1024).collect::<Vec<_>>());
    table.update(&mut f, Change::Page(15)).unwrap();
    assert_eq!(table.page, 15);
    table
        .update(&mut f, Change::Set(15, last[63], "1".into()))
        .unwrap();
    assert_eq!(table.columns[15][1023], 1);
    assert_eq!(table.columns[0][3], 1);
    for j in 0..MAX_OUTPUTS {
        table.update(&mut f, Change::Set(j, 4, "X".into())).unwrap();
    }
    assert!(!table.visible_rows().1.contains(&4));
    table.update(&mut f, Change::Reveal(true)).unwrap();
    assert_eq!(table.visible_rows().0, 1023);
    assert!(table.visible_rows().1.contains(&4));
    assert_eq!(table.page, 0);

    f.insert("inputs", "K,L".into());
    assert!(table.update(&mut f, Change::Add(0)).is_err());
    assert_eq!(table.names[0].len(), MAX_INPUTS);
    assert_eq!(table.columns[15][1023], 1);
}
