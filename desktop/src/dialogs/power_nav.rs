//! Navigation for the power chart lives entirely in screen points.
use iced::{Point, Vector, mouse::ScrollDelta};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Navigation {
    Pan(Vector),
    ZoomAt { log_factor: f64, pivot: Vector },
    Reset,
}
impl Navigation {
    pub(crate) fn zoom_at(log_factor: f64, local_point: Point, base: Point) -> Self {
        Self::ZoomAt {
            log_factor,
            pivot: local_point - base,
        }
    }

    pub(super) fn wheel(
        delta: ScrollDelta,
        local_point: Point,
        base: Point,
        pixel_scale: f32,
    ) -> Option<Self> {
        match delta {
            // Precision scroll translates both axes. Convert physical
            // wheel pixels to the plot's logical points on Retina displays.
            ScrollDelta::Pixels { x, y } if x != 0. || y != 0. => {
                let scale = if pixel_scale.is_finite() && pixel_scale > 0. {
                    pixel_scale
                } else {
                    1.
                };
                Some(Self::Pan(Vector::new(x / scale, y / scale)))
            }
            // A detented mouse wheel continues to zoom about the pointer.
            ScrollDelta::Lines { y, .. } if y != 0. => Some(Self::zoom_at(
                f64::from(y) * 1.15_f64.ln(),
                local_point,
                base,
            )),
            _ => None,
        }
    }

    pub(super) fn apply(self, zoom: &mut f32, offset: &mut Vector) {
        match self {
            Self::Pan(delta) => {
                let next = *offset + delta;
                if next.x.is_finite() && next.y.is_finite() {
                    *offset = next;
                }
            }
            Self::ZoomAt { log_factor, pivot }
                if log_factor.is_finite() && pivot.x.is_finite() && pivot.y.is_finite() =>
            {
                let next =
                    (f64::from(*zoom) * log_factor.clamp(-10., 10.).exp()).clamp(0.2, 10.) as f32;
                *offset = *offset + (pivot - *offset) * (1. - next / *zoom);
                *zoom = next;
            }
            Self::ZoomAt { .. } => {}
            Self::Reset => {
                *zoom = 1.;
                *offset = Vector::ZERO;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precise_wheel_pans_both_axes_but_detented_wheel_zooms() {
        let base = Point::new(80., 60.);
        let focal = Point::new(210., 145.);
        let (mut zoom, mut offset) = (1., Vector::ZERO);
        let touchpad = Navigation::wheel(ScrollDelta::Pixels { x: 26., y: -58. }, focal, base, 2.)
            .expect("two-axis pan");
        touchpad.apply(&mut zoom, &mut offset);
        assert_eq!((zoom, offset), (1., Vector::new(13., -29.)));
        let mouse = Navigation::wheel(ScrollDelta::Lines { x: 0., y: 1. }, focal, base, 2.)
            .expect("mouse wheel zoom");
        mouse.apply(&mut zoom, &mut offset);
        assert!((zoom - 1.15).abs() < 1e-6);
        assert!(
            (base + offset + (focal - base - Vector::new(13., -29.)) * zoom).distance(focal) < 1e-5
        );
        assert!(Navigation::wheel(ScrollDelta::Lines { x: 1., y: 0. }, focal, base, 2.).is_none());
    }

    #[test]
    fn pinch_accumulates_and_clamps_about_the_focal_point_then_resets() {
        let pivot = Vector::new(60., 45.);
        let (mut zoom, mut offset) = (1., Vector::new(10., -3.));
        let fixed_in_world = pivot - offset;
        for (log_factor, expected) in [(0.25_f64.ln(), 0.25_f32), (-20., 0.2), (30., 10.)] {
            Navigation::ZoomAt { log_factor, pivot }.apply(&mut zoom, &mut offset);
            assert!((zoom - expected).abs() < 1e-6);
            let projection = fixed_in_world * zoom + offset;
            let error = projection - pivot;
            assert!(error.x.hypot(error.y) < 1e-4);
        }
        Navigation::Reset.apply(&mut zoom, &mut offset);
        assert_eq!((zoom, offset), (1., Vector::ZERO));
    }
}
