//! Framing and nominal labels from the original picker; glyphs stay shared with the schematic.
use super::*;
use iced::widget::canvas::{self, Frame, Path, Stroke};

pub(super) const WIDTH: f32 = 280.;
pub(super) const HEIGHT: f32 = 220.;
// A one-point frame and the two-point inset of QGraphicsView::fitInView.
const INSET: f32 = 3.;
const SCENE_MARGIN: f64 = 30.;

fn metadata() -> &'static Value {
    static PREVIEWS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    PREVIEWS.get_or_init(|| serde_json::from_str(include_str!("../picker-preview.json")).unwrap())
}
pub(super) fn sample(kind: &str) -> (Value, [f64; 4]) {
    if boards::TYPES.contains(&kind) {
        let board = boards::make(&Value::Null, kind, (0., 0.));
        let geometry = boards::geometry(&board).expect("known board geometry");
        let width = geometry.width + 28.;
        let height = geometry.height + 24.;
        let rect = [-width / 2., geometry.center - height / 2., width, height];
        return (board, rect);
    }
    let mut part = catalog::create(&Value::Null, kind, (0., 0.));
    let datum = &metadata()[kind];
    let Some(rect) = datum[3]
        .as_array()
        .and_then(|r| <&[Value; 4]>::try_from(r.as_slice()).ok())
    else {
        // New catalog entries still get a safe fit while their metadata is refreshed.
        let mut extent = (44f64, 35f64);
        for (x, y) in pins(&part) {
            extent.0 = extent.0.max(x.abs() + 5.);
            extent.1 = extent.1.max(y.abs() + 5.);
        }
        return (part, [-extent.0, -extent.1, extent.0 * 2., extent.1 * 2.]);
    };
    let desired = rect.each_ref().map(|f| f.as_f64().unwrap());
    part["name"] = datum[0].clone();
    part["value"] = datum[1].clone();
    part["unit"] = datum[2].clone();
    if let Some(parameters) = datum[4].as_object() {
        part.as_object_mut().unwrap().extend(parameters.clone());
    }
    (part, desired)
}
fn fitted([left, top, width, height]: [f64; 4], outer: iced::Size) -> board::Map {
    Viewport {
        center: (left + width * 0.5, top + height * 0.5),
        span: (width + 2. * SCENE_MARGIN, height + 2. * SCENE_MARGIN),
        zoom: 1.,
    }
    .map(Rectangle {
        width: (outer.width - 2. * INSET).max(1.),
        height: (outer.height - 2. * INSET).max(1.),
        ..Rectangle::default()
    })
}

pub(super) enum Sample<'a> {
    Catalog(&'static str),
    External(&'a Value),
}

pub(super) fn subcircuit_sample(definition: &Value) -> (Value, [f64; 4]) {
    let part = project::instance(&Value::Null, definition, (0., 0.));
    let ((w, h), _) = block_geometry(&part);
    (part, [-w / 2. - 18., -h / 2. - 18., w + 36., h + 36.])
}

pub(super) struct Canvas<'a>(pub Option<Sample<'a>>, pub &'a preferences::Scheme);
impl canvas::Program<Msg> for Canvas<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        frame.fill_rectangle(Point::ORIGIN, size, self.1.color("bg"));
        if let Some(example) = &self.0 {
            let (component, scene) = match example {
                Sample::Catalog(kind) => sample(kind),
                Sample::External(definition) => subcircuit_sample(definition),
            };
            let map = fitted(scene, size);
            frame.with_save(|frame| {
                frame.translate(iced::Vector::new(INSET, INSET));
                board::draw_part_themed(frame, &map, &component, false, None, Some(self.1));
            });
        }
        frame.stroke(
            &Path::rectangle(
                Point::new(0.5, 0.5),
                iced::Size::new((size.width - 1.).max(0.), (size.height - 1.).max(0.)),
            ),
            Stroke::default()
                .with_color(self.1.color("panel_brd"))
                .with_width(1.),
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_metadata_covers_all_picker_values_without_modifying_placement_defaults() {
        for (_, kind_id) in catalog::picker_items("search", true) {
            assert!(
                metadata()[kind_id].is_array(),
                "Missing preview data: {kind_id}"
            );
            let (_, rect) = sample(kind_id);
            assert!(rect.into_iter().all(f64::is_finite));
            assert!(rect[2] > 0. && rect[3] > 0.);
        }
        let (resistor, _) = sample("R");
        assert_eq!(name(&resistor), "R1");
        assert_eq!(value(&resistor), 1000.);
        assert_eq!(string(&resistor, "unit"), "");
        assert_eq!(
            string(&catalog::create(&empty(), "R", (0., 0.)), "unit"),
            "Ω"
        );
        let (impedance, _) = sample("Z");
        assert_eq!(num(&impedance, "z_imag", 0.), 50.);
        assert_eq!(
            num(&catalog::create(&empty(), "Z", (0., 0.)), "z_imag", 0.),
            0.
        );
    }

    #[test]
    fn aligned_to_qt_panel_scales_and_asymmetric_symbol_centers() {
        let size = iced::Size::new(WIDTH, HEIGHT);
        for (kind, scale, center) in [
            ("R", 214. / 130., (0., 0.)),
            ("GND", 214. / 90., (0., 10.)),
            ("XFMR_CT", 274. / 200., (0., 5.)),
            ("DPDT", 214. / 184., (0., 0.)),
            ("KEYPAD4X4", 214. / 284., (0., 0.)),
            ("IC555", 214. / 230., (0., 0.)),
        ] {
            let map = fitted(sample(kind).1, size);
            assert!((map.scale - scale).abs() < 1e-6, "{kind}: {}", map.scale);
            assert_eq!(
                map.pt(center),
                Point::new(WIDTH * 0.5 - INSET, HEIGHT * 0.5 - INSET)
            );
        }
    }
}
