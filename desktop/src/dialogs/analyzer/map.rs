use super::*;
use iced::widget::{column, tooltip};

const COLORS: [Color; 8] = [
    rgb(0xf5a623),
    rgb(0x4ecca3),
    rgb(0xe94560),
    rgb(0x6c8cff),
    rgb(0xff6f91),
    rgb(0x2dd4bf),
    rgb(0xffd166),
    rgb(0xa78bfa),
];

fn gray(v: usize) -> usize {
    v ^ (v >> 1)
}
fn map_index(bits: usize, row: usize, col: usize) -> usize {
    (gray(row) << bits) | gray(col)
}

#[test]
fn gray_cells_and_sop_pos_groups_match_qt() {
    let mut cases = Vec::new();
    for n in 1usize..=6 {
        let bits = n.div_ceil(2);
        let cells: Vec<_> = (0..1 << (n - bits))
            .flat_map(|r| (0..1 << bits).map(move |c| map_index(bits, r, c)))
            .collect();
        let mut sorted = cells.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..1 << n).collect::<Vec<_>>());
        for pos in [false, true] {
            let values = (0..1usize << n)
                .map(|i| {
                    if n > 2 && i == 5 {
                        2
                    } else {
                        u8::from((i % 4 == 1) || (i % 4 == 2))
                    }
                })
                .collect::<Vec<_>>();
            let table = Table {
                names: [
                    (0..n)
                        .map(|i| ((b'A' + i as u8) as char).to_string())
                        .collect(),
                    vec!["Y".into()],
                ],
                columns: vec![values.clone()],
                ..Default::default()
            };
            let groups = table
                .terms(0, pos)
                .unwrap()
                .iter()
                .map(|term| {
                    (0..1 << n)
                        .filter(|i| i & term.mask == term.bits)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            for (idx, v) in values.iter().enumerate().filter(|(_, v)| **v != 2) {
                assert_eq!(
                    groups.iter().any(|g| g.contains(&idx)),
                    *v == u8::from(!pos)
                );
            }
            if n <= 4 {
                cases.push(json!({"names":table.names[0],"cells":cells,"groups":groups,"values":values,"pos":pos}));
            }
        }
    }
    crate::tests::fixture("maps.json", json!(cases).to_string().as_bytes());
}

impl Table {
    pub(super) fn map_view<'a>(&'a self, a: &App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let n = self.names[0].len();
        if n > 6 {
            return text(t(
                "The map supports up to 6 inputs. Use Truth Table or Simplified Equations for a larger circuit.",
                "El mapa admite hasta 6 entradas. Para circuitos mayores, usa Tabla de verdad o Ecuaciones simplificadas."
            )).size(14).into();
        }
        let bits = n.div_ceil(2);

        let labels = |names: &[String], code: usize| {
            if names.is_empty() {
                "1".to_owned()
            } else {
                format!("{}={:0width$b}", names.join(""), code, width = names.len())
            }
        };
        let label = |s: String| {
            text(s)
                .font(iced::Font::MONOSPACE)
                .size(12)
                .width(Fill)
                .center()
        };
        let controls = row![
            text(t("Output", "Salida")).size(13),
            pick_list(
                self.names[1].clone(),
                Some(self.names[1][self.output].clone()),
                |x| change(Change::Output(x))
            )
            .style(ui::selector)
            .text_size(13),
            text(t("Visible groups", "Grupos visibles")).size(13),
            pick_list(
                ["SOP", "POS"],
                Some(if self.pos { "POS" } else { "SOP" }),
                |x| change(Change::Mode(x == "POS"))
            )
            .style(ui::selector)
            .text_size(13),
            horizontal_space(),
            choice(t("Export PNG", "Exportar PNG"), msg(Event::Export), true)
        ]
        .spacing(10)
        .align_y(Center);
        let terms = match self.terms(self.output, self.pos) {
            Ok(v) => v,
            Err(e) => return column![controls, text(e).color(RED)].into(),
        };
        let mut head = row![label(self.names[1][self.output].clone())];
        for col in 0..1 << bits {
            head = head.push(label(labels(&self.names[0][n - bits..], gray(col))));
        }
        let mut map = column![head].spacing(3);
        for row in 0..1 << (n - bits) {
            let mut r = row![label(labels(&self.names[0][..n - bits], gray(row)))]
                .align_y(Center)
                .spacing(3);
            for col in 0..1 << bits {
                let index = map_index(bits, row, col);
                let mut marks = Row::new().spacing(2);
                let mut hint = Vec::new();
                let mut tint = None;
                for (i, cube) in terms
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| index & p.mask == p.bits)
                {
                    let color = COLORS[i % COLORS.len()];
                    tint.get_or_insert(color);
                    marks = marks.push(
                        container(iced::widget::Space::new(Fill, 3))
                            .width(Fill)
                            .style(move |_| container::Style::default().background(color)),
                    );
                    hint.push(format!("G{}   {}", i + 1, self.term(cube, self.pos)));
                }
                let b = column![self.cell(index, self.output, tint, Fill), marks.height(3)]
                    .spacing(3)
                    .width(Fill);
                r = if hint.is_empty() {
                    r.push(b)
                } else {
                    r.push(
                        tooltip(
                            b,
                            text(hint.join("\n"))
                                .size(13)
                                .shaping(iced::widget::text::Shaping::Advanced),
                            tooltip::Position::Top,
                        )
                        .style(|_| container::Style::default().background(INK))
                        .snap_within_viewport(true),
                    )
                };
            }
            map = map.push(r);
        }
        let mut legend = Column::new().spacing(4);
        for (i, cube) in terms.iter().enumerate() {
            legend = legend.push(
                text(format!("G{}   {}", i + 1, self.term(cube, self.pos)))
                    .color(COLORS[i % COLORS.len()])
                    .size(13)
                    .shaping(iced::widget::text::Shaping::Advanced),
            );
        }
        column![
            controls,
            container(map)
                .id(container::Id::new("kmap"))
                .padding(8)
                .width(Fill)
                .style(|_| container::Style::default().background(INK)),
            scrollable(
                column![
                    text(format!(
                        "{} = {}",
                        self.names[1][self.output],
                        self.equation(self.output, self.pos).unwrap_or_default()
                    ))
                    .size(14)
                    .shaping(iced::widget::text::Shaping::Advanced),
                    legend
                ]
                .spacing(8)
            )
            .height(Fill),
            row![
                horizontal_space(),
                action(
                    t("K-map to SOP", "Mapa a SOP"),
                    change(Change::Simplify(false, true))
                ),
                action(
                    t("K-map to POS", "Mapa a POS"),
                    change(Change::Simplify(true, true))
                ),
            ]
        ]
        .spacing(8)
        .into()
    }
    pub(in crate::dialogs) fn export_map(
        &self,
        bounds: Rectangle,
        shot: window::Screenshot,
    ) -> Result<(), String> {
        if self.tab != 3 {
            return Ok(());
        }
        let data = map_png(bounds, &shot)?;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{}_kmap.png", self.names[1][self.output]))
            .save_file()
        {
            atomic_write(&path, &data)?;
        }
        Ok(())
    }
}

fn map_png(bounds: Rectangle, shot: &window::Screenshot) -> Result<Vec<u8>, String> {
    let px = |v: f32| (v as f64 * shot.scale_factor).round() as u32;
    let crop = shot
        .crop(Rectangle {
            x: px(bounds.x),
            y: px(bounds.y),
            width: px(bounds.width),
            height: px(bounds.height),
        })
        .map_err(|_| "Mapa fuera de la ventana")?;
    let mut png = vec![];
    let mut encoder = png::Encoder::new(&mut png, crop.size.width, crop.size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&crop.bytes))
        .map_err(|e| e.to_string())?;
    Ok(png)
}

#[test]
fn export_retina_excludes_surrounding_dialog() {
    let shot = window::Screenshot::new((0..96u8).collect::<Vec<_>>(), iced::Size::new(6, 4), 2.);
    let png = map_png(
        Rectangle {
            x: 1.,
            y: 0.,
            width: 1.,
            height: 2.,
        },
        &shot,
    )
    .unwrap();
    let pixels = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(pixels.dimensions(), (2, 4));
    assert_eq!(pixels[(0, 0)].0, [8, 9, 10, 11]);
    assert_eq!(pixels[(1, 3)].0, [84, 85, 86, 87]);
}
