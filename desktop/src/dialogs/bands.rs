use super::*;
use iced::widget::column;
const COLORS: [u32; 13] = [
    0x1a1a1a, 0x7a3a00, 0xc8222b, 0xff8c00, 0xf0d000, 0x1ea71e, 0x1e6cd0, 0x8c1eff, 0x7a7a7a,
    0xf0f0f0, 0xcc9c2c, 0xc0c0c0, 0xcda374,
];
const TOL: [f64; 13] = [0., 1., 2., 0., 0., 0.5, 0.25, 0.1, 0.05, 0., 5., 10., 20.];
const TC: [usize; 9] = [250, 100, 50, 15, 25, 20, 10, 5, 1];
fn mult(k: usize) -> f64 {
    10f64.powi(match k {
        10 => -1,
        11 => -2,
        _ => k as i32,
    })
}
#[derive(Clone, Copy)]
pub struct Bands {
    n: usize,
    pub colors: [usize; 6],
}
impl Default for Bands {
    fn default() -> Self {
        Self {
            n: 4,
            colors: [1, 0, 2, 10, 0, 0],
        }
    }
}
impl Bands {
    pub fn set_count(&mut self, n: usize) {
        self.n = n;
        self.colors = if n >= 5 {
            [1, 0, 0, 1, 10, 1]
        } else {
            [1, 0, 2, 10, 0, 0]
        };
    }
    fn digits(&self) -> usize {
        if self.n >= 5 { 3 } else { 2 }
    }
    fn result(&self) -> (f64, f64) {
        let n = self.digits();
        let base = self.colors[..n].iter().fold(0, |v, d| v * 10 + d);
        (
            base as f64 * mult(self.colors[n]),
            if self.n == 3 {
                20.
            } else {
                TOL[self.colors[n + 1]]
            },
        )
    }
    pub fn view<'a>(&self, a: &'a App) -> Element<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let names = if a.english {
            [
                "Black", "Brown", "Red", "Orange", "Yellow", "Green", "Blue", "Violet", "Gray",
                "White", "Gold", "Silver", "(none)",
            ]
        } else {
            [
                "Negro",
                "Marrón",
                "Rojo",
                "Naranja",
                "Amarillo",
                "Verde",
                "Azul",
                "Violeta",
                "Gris",
                "Blanco",
                "Oro",
                "Plata",
                "(ninguna)",
            ]
        };
        let mut buttons = row![text(t("Number of bands", "Número de bandas")).size(13)]
            .spacing(15)
            .align_y(Center);
        for n in 3..=6 {
            buttons = buttons.push(
                radio(n.to_string(), n, Some(self.n), |v| msg(Event::Count(v)))
                    .text_size(13)
                    .size(16),
            );
        }
        let mut page =
            column![buttons, canvas::Canvas::new(*self).height(103).width(Fill)].spacing(9);
        let n = self.digits();
        for (i, &selected) in self.colors.iter().enumerate().take(self.n) {
            let (label, indices): (_, Vec<usize>) = if i < n {
                (
                    format!("{} {}", t("Digit", "Dígito"), i + 1),
                    (0..10).collect(),
                )
            } else if i == n {
                (
                    t("Multiplier", "Multiplicador").to_owned(),
                    (0..12).collect(),
                )
            } else if i == n + 1 {
                (
                    t("Tolerance", "Tolerancia").to_owned(),
                    (0..13).filter(|&k| TOL[k] > 0.).collect(),
                )
            } else {
                (t("Temperature", "Temperatura").to_owned(), (0..9).collect())
            };
            let desc = |k: usize| {
                format!(
                    "{}    {}",
                    names[k],
                    if i < n {
                        k.to_string()
                    } else if i == n {
                        format!("× {}", mult(k))
                    } else if i == n + 1 {
                        format!("±{} %", TOL[k])
                    } else {
                        format!("{} ppm/°C", TC[k])
                    }
                )
            };
            let values = indices.iter().map(|&k| desc(k)).collect::<Vec<_>>();

            let opts = values.clone();
            page = page.push(
                row![
                    text(format!("{} {} · {label}", t("Band", "Banda"), i + 1))
                        .width(Fill)
                        .size(13),
                    container(iced::widget::Space::new(17, 17)).style(move |_| {
                        container::Style::default().background(rgb(COLORS[selected]))
                    }),
                    pick_list(values, Some(desc(selected)), move |s| msg(Event::Band(
                        i,
                        indices[opts.iter().position(|v| v == &s).unwrap()]
                    )))
                    .width(208)
                    .text_size(13)
                    .padding(6)
                ]
                .align_y(Center)
                .spacing(10),
            );
        }
        let (r, tol) = self.result();
        let diff = r * tol / 100.;
        let tc = if self.n == 6 {
            format!("   ·   {} ppm/°C", TC[self.colors[5]])
        } else {
            String::new()
        };
        page = page.push(
            container(
                column![
                    text(format!("{}   ±{tol} %", si(r, "Ω")))
                        .size(22)
                        .font(bold())
                        .color(RED),
                    text(format!(
                        "{}   {} … {}{tc}",
                        t("Range", "Rango"),
                        si(r - diff, "Ω"),
                        si(r + diff, "Ω")
                    ))
                    .size(13)
                ]
                .align_x(Center)
                .spacing(6),
            )
            .center_x(Fill)
            .padding(12)
            .style(|_| container::Style::default().background(INK)),
        );
        scrollable(page.push(row![
            horizontal_space(),
            action(t("Close", "Cerrar"), msg(Event::Cancel))
        ]))
        .into()
    }
}
impl canvas::Program<Msg> for Bands {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(r, b.size());
        let w = b.width;
        let h = b.height / 2.;
        let line = Shape::line(Point::new(0., h), Point::new(w, h));
        f.stroke(&line, Stroke::default().with_width(3.).with_color(MUTED));
        let rod = Shape::line(Point::new(w * 0.18, h), Point::new(w * 0.82, h));
        f.stroke(
            &rod,
            Stroke::default()
                .with_line_cap(canvas::LineCap::Round)
                .with_width(55.)
                .with_color(rgb(0xcca476)),
        );
        let n = self.digits();
        for (i, &k) in self.colors[..self.n].iter().enumerate() {
            if k == 12 {
                continue;
            }
            let x = if i <= n {
                0.235 + i as f32 * 0.107
            } else if i == 5 {
                0.82
            } else {
                0.705
            };
            f.fill_rectangle(
                Point::new(w * x - 8., h - 27.),
                iced::Size::new(16., 54.),
                rgb(COLORS[k]),
            );
        }
        vec![f.into_geometry()]
    }
}
#[cfg(test)]
#[test]
fn defaults_and_special_bands() {
    let mut b = Bands::default();
    for n in 3..=6 {
        b.set_count(n);
        assert_eq!(b.result(), (1000., if n == 3 { 20. } else { 5. }));
    }
    b.colors = [4, 7, 0, 11, 6, 5];
    assert_eq!(b.result(), (4.7, 0.25));
}
