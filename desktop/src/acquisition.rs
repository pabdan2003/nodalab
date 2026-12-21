//! Time-domain displays consume solver traces or calibrated device samples.
use super::{document::*, sim::*};
use serde_json::Value;

#[derive(Default)]
pub struct Trace {
    pub external: bool,
    pub points: Vec<(f64, f64)>, // fraction of screen, volts
    pub scale: f64,
    pub position: f64,
}
impl Trace {
    pub fn range(&self) -> Option<(f64, f64)> {
        let (_, v) = *self.points.first()?;
        Some(
            self.points
                .iter()
                .fold((v, v), |(lo, hi), &(_, v)| (lo.min(v), hi.max(v))),
        )
    }
    // PyQt measures the median crossing interval of the visible trace,
    // rather than substituting the generator setting for the measurement.
    pub fn frequency(&self, time_div: f64) -> Option<f64> {
        let (lo, hi) = self.range()?;
        if hi - lo <= 1e-12 {
            return None;
        }
        let middle = (lo + hi) / 2.;
        let mut previous = None;
        let mut periods = Vec::new();
        for p in self.points.windows(2) {
            let [(x0, y0), (x1, y1)] = [p[0], p[1]];
            if y0 <= middle && middle < y1 {
                let edge = x0 + (x1 - x0) * (middle - y0) / (y1 - y0);
                if let Some(last) = previous
                    && edge > last
                {
                    periods.push(edge - last);
                }
                previous = Some(edge);
            }
        }
        let median = periods.len() / 2;
        if periods.is_empty() {
            return None;
        }
        let (_, period, _) = periods.select_nth_unstable_by(median, f64::total_cmp);
        Some(1. / (10. * time_div * *period))
    }
    pub fn divisions(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.points
            .iter()
            .map(|&(x, y)| (x, y / self.scale + self.position))
    }
    fn rescale(&mut self) {
        self.scale = auto_v_div(self.points.iter().map(|p| p.1));
    }
}

fn auto_v_div(samples: impl Iterator<Item = f64>) -> f64 {
    let peak = samples.map(f64::abs).fold(0., f64::max);
    if peak <= 1e-15 || !peak.is_finite() {
        return 1.;
    }
    let target = peak / 3.6;
    let unit = 10_f64.powf(target.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|k| k * unit)
        .find(|&v| v >= target)
        .unwrap_or(unit * 10.)
}

fn conditioned(
    points: impl Iterator<Item = (f64, f64)>,
    ac: bool,
    inverted: bool,
) -> Vec<(f64, f64)> {
    let mut points: Vec<_> = points.collect();
    let span = points
        .last()
        .zip(points.first())
        .map_or(0., |(b, a)| b.0 - a.0);
    // The solver keeps an entire contiguous capture. Use the time integral
    // of that capture, not only the zoomed window, as its DC reference.
    let offset = if !ac {
        0.
    } else if span <= 0. {
        points.first().map_or(0., |p| p.1)
    } else {
        points
            .windows(2)
            .map(|p| (p[1].0 - p[0].0) * (p[0].1 + p[1].1) * 0.5)
            .sum::<f64>()
            / span
    };
    let sign = if inverted { -1. } else { 1. };
    for (_, v) in &mut points {
        *v = sign * (*v - offset);
    }
    points
}
/// Search for an interpolated trigger after the signal has crossed the
/// hysteresis threshold. Both simulated and external acquisitions use this
/// rule. A single shot takes the first eligible edge; normal/auto the last.
pub(crate) fn trigger_edge(
    points: impl IntoIterator<Item = (f64, f64)>,
    level: f64,
    hysteresis: f64,
    falling: bool,
    range: std::ops::RangeInclusive<f64>,
    after: Option<f64>,
    single: bool,
) -> Option<f64> {
    let sign = if falling { -1. } else { 1. };
    let level = level * sign;
    let mut iter = points.into_iter();
    let mut prev = iter.next()?;
    let mut armed = false;
    let mut found = None;
    for next in iter {
        let (t0, v0) = prev;
        let (t1, v1) = next;
        prev = next;
        if t0 > *range.end() {
            break;
        }
        let (a, b) = (v0 * sign, v1 * sign);
        armed |= a <= level - hysteresis;
        if armed && a <= level && level < b {
            armed = false;
            let t = t0 + (level - a) * (t1 - t0) / (b - a);
            if range.contains(&t) && after.is_none_or(|previous| t > previous) {
                found = Some(t);
                if single {
                    break;
                }
            }
        }
    }
    found
}

#[derive(Default)]
pub struct Capture {
    pub channels: [Trace; 2],
    pub time_div: f64,
    pub triggered: bool,
    pub incomplete: bool,
}

impl Capture {
    // Local drawing only. Never append these points to a Report or to the scope buffer.
    pub fn generator_preview(c: &Value) -> Self {
        let mut preview = Self::default();
        let amp = source_peak(c);
        let offset = num(c, "fgen_offset", 0.);
        let duty = num(c, "fgen_duty", 0.5);
        let phase = num(c, "phase_deg", 0.) / 360.;
        let trace = &mut preview.channels[0];
        trace.scale = ((amp.abs() + offset.abs()) / 2.8).max(1e-15);
        trace.points = (0..=240)
            .map(|i| {
                let x = i as f64 / 240.;
                let t = (x + phase).rem_euclid(1.);
                let y = match string(c, "fgen_waveform") {
                    "square" => {
                        if t < duty {
                            1.
                        } else {
                            -1.
                        }
                    }
                    "triangle" => 1. - 4. * (t - 0.5).abs(),
                    _ => (std::f64::consts::TAU * t).sin(),
                };
                (x, amp * y + offset)
            })
            .collect();
        preview
    }

    pub fn generator(c: &Value, report: Option<&Report>, i: usize) -> Self {
        let mut capture = Self::default();
        let Some(r) = report else {
            return capture;
        };
        let Analysis::Transient(duration) = r.mode else {
            return capture;
        };
        let dt = duration / (r.rows.len() - 1) as f64;
        let span = duration.min(1. / num(c, "frequency", 60.));
        capture.time_div = span / 10.;
        let trace = &mut capture.channels[0];
        // On disk terminal 2 is the positive pin of voltage sources.
        trace.points = r
            .rows
            .iter()
            .enumerate()
            .take_while(|(j, _)| *j as f64 * dt <= span + dt * 1e-8)
            .map(|(j, row)| (j as f64 * dt / span, -row[i].difference))
            .collect();
        trace.rescale();
        capture
    }
    pub fn scope(c: &Value, report: Option<&Report>, i: usize, sheet: &Value, auto: bool) -> Self {
        Self::scope_after(c, report, i, sheet, auto, None)
    }
    pub fn scope_after(
        c: &Value,
        report: Option<&Report>,
        i: usize,
        sheet: &Value,
        auto: bool,
        armed: Option<f64>,
    ) -> Self {
        let hz = report.map_or(0., |r| r.scope_frequency(sheet, i));
        let mut capture = Self {
            time_div: num(c, "osc_time_div", if hz > 0. { 0.4 / hz } else { 0.001 }),
            ..Self::default()
        };
        let Some(r) = report else {
            return capture;
        };
        let Analysis::Transient(duration) = r.mode else {
            return capture;
        };
        if r.rows.len() < 2 || !duration.is_finite() || duration <= 0. {
            return capture;
        }
        if c["osc_time_div"].is_null() {
            capture.time_div = capture.time_div.min(duration / 20.);
        }
        let span = capture.time_div * 10.;
        if !span.is_finite() || span <= 0. {
            return capture;
        }
        let dt = duration / (r.rows.len() - 1) as f64;
        capture.incomplete = span > duration + dt * 1e-8 || span < dt * 10.;
        let keys = [
            (
                "osc_enabled_a",
                "osc_coupling_a",
                "osc_invert_a",
                "osc_v_div_a",
                "osc_pos_a",
            ),
            (
                "osc_enabled_b",
                "osc_coupling_b",
                "osc_invert_b",
                "osc_v_div_b",
                "osc_pos_b",
            ),
        ];
        let sample = |second| {
            r.rows.iter().enumerate().filter_map(move |(j, row)| {
                let v = row.get(i)?.channel(second)?.0;
                v.is_finite().then_some((j as f64 * dt, v))
            })
        };
        let channels: [Vec<(f64, f64)>; 2] = std::array::from_fn(|idx| {
            let (enabled, coupling, invert, _, _) = keys[idx];
            if c[enabled] == false {
                Vec::new()
            } else {
                conditioned(sample(idx == 1), c[coupling] == "AC", c[invert] == true)
            }
        });
        let selected = usize::from(c["osc_trig_source"] == "B");
        let (enabled, _, _, scale, _) = keys[selected];
        let mode = string(c, "osc_trig_mode");
        let roll = !matches!(mode, "single" | "normal") && capture.time_div >= 0.1;
        let pre = capture.time_div * num(c, "osc_trig_position", 2.).clamp(0., 10.);
        let start = if roll || c[enabled] == false {
            None
        } else {
            let source = &channels[selected];
            let trigger_div = if auto || c[scale].is_null() {
                auto_v_div(source.iter().map(|p| p.1))
            } else {
                num(c, scale, 1.)
            };
            trigger_edge(
                source.iter().copied(),
                num(c, "osc_trig_level", 0.),
                (trigger_div * 0.02).max(1e-12),
                c["osc_trig_edge"] == "falling",
                pre..=(duration + pre - span + dt * 1e-8),
                armed.map(|t| t - r.start),
                mode == "single",
            )
            .map(|edge| edge - pre)
        };
        capture.triggered = start.is_some();
        if start.is_none() && matches!(mode, "single" | "normal") {
            return capture;
        }
        let start = start.unwrap_or_else(|| (duration - span).max(0.));
        for (idx, (enabled, _, _, scale, pos)) in keys.into_iter().enumerate() {
            let trace = &mut capture.channels[idx];
            trace.scale = num(c, scale, 1.).max(1e-15);
            trace.position = num(c, pos, 0.);
            if c[enabled] == false {
                continue;
            }
            trace.points = channels[idx]
                .iter()
                .copied()
                .filter_map(|(t, v)| {
                    let x = (t - start) / span;
                    (-1e-10..=1. + 1e-10).contains(&x).then_some((x, v))
                })
                .collect();
            if auto || c[scale].is_null() {
                trace.rescale();
            }
        }
        // Preserve the amplitude ratio when comparing two channels. A manual
        // scale on either channel still takes precedence over linked scaling.
        if (auto || (c["osc_v_div_a"].is_null() && c["osc_v_div_b"].is_null()))
            && capture.channels.iter().all(|ch| !ch.points.is_empty())
        {
            let shared = capture
                .channels
                .iter()
                .filter(|ch| {
                    ch.range()
                        .is_some_and(|(lo, hi)| lo.abs().max(hi.abs()) > 1e-15)
                })
                .map(|ch| ch.scale)
                .reduce(f64::max)
                .unwrap_or(1.);
            for trace in &mut capture.channels {
                trace.scale = shared;
            }
        }
        capture
    }
}

impl Trace {
    pub fn at(&self, x: f64) -> Option<f64> {
        if !(self.points.first()?.0..=self.points.last()?.0).contains(&x) {
            return None;
        }
        let j = self.points.partition_point(|&(t, _)| t < x);
        if j == 0 {
            return Some(self.points[0].1);
        }
        let (x0, y0) = self.points[j - 1];
        let Some(&(x1, y1)) = self.points.get(j) else {
            return Some(y0);
        };
        Some(y0 + (y1 - y0) * (x - x0) / (x1 - x0))
    }
    pub fn statistics(&self) -> Option<(f64, f64)> {
        if self.points.len() == 1 {
            let v = self.points[0].1;
            return Some((v, v.abs()));
        }
        let span = self.points.last()?.0 - self.points.first()?.0;
        if span <= 0. {
            return None;
        }
        let (mut mean, mut power) = (0., 0.);
        for pair in self.points.windows(2) {
            let ((x, a), (y, b)) = (pair[0], pair[1]);
            mean += (y - x) * (a + b) / 2.;
            // Qt integrates measured squared samples by trapezoids. The
            // solver integrates the square of its linear interpolant.
            power += (y - x)
                * if self.external {
                    (a * a + b * b) / 2.
                } else {
                    (a * a + a * b + b * b) / 3.
                };
        }
        Some((mean / span, (power / span).sqrt()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_hysteresis_interpolates_both_edges_without_false_triggers() {
        let edges = [
            (0., -0.01),
            (1., 0.01),
            (2., -1.),
            (3., 1.),
            (4., -1.),
            (5., 1.),
        ];
        assert_eq!(
            trigger_edge(edges, 0., 0.02, false, 0. ..=5., None, true),
            Some(2.5)
        );
        assert_eq!(
            trigger_edge(edges, 0., 0.02, false, 0. ..=5., None, false),
            Some(4.5)
        );
        assert_eq!(
            trigger_edge(edges, 0., 0.02, true, 0. ..=5., Some(2.), true),
            Some(3.5)
        );
        assert_eq!(
            trigger_edge(edges, 0., 0.02, false, 0. ..=2., None, true),
            None
        );
    }

    #[test]
    fn scope_roll_and_disabled_channel_respect_trigger_mode() {
        let report = Report {
            start: 0.,
            mode: Analysis::Transient(2.),
            nets: vec![vec![]],
            rows: (0..=200)
                .map(|i| {
                    vec![Reading {
                        difference: (std::f64::consts::TAU * i as f64 / 50.).sin(),
                        ..Default::default()
                    }]
                    .into()
                })
                .collect(),
        };
        let sheet = json!({"components":[]});
        let run = |d| Capture::scope(&d, Some(&report), 0, &sheet, false);
        let roll = run(json!({"osc_time_div":0.1}));
        assert!(!roll.triggered);
        assert_eq!(roll.channels[0].points.last().unwrap().0, 1.);
        let auto = run(json!({"osc_time_div":0.025}));
        assert!(auto.triggered);
        let normal =
            run(json!({"osc_time_div":0.025,"osc_trig_mode":"normal","osc_enabled_a":false}));
        assert!(!normal.triggered);
        assert!(normal.channels[0].points.is_empty());
    }

    #[test]
    fn scope_frequency_uses_the_median_crossing_interval() {
        let points = vec![
            (0., -1.),
            (0.1, 1.),
            (0.2, -1.),
            (0.3, 1.),
            (0.4, -1.),
            (0.5, 1.),
            (0.8, -1.),
            (0.9, 1.),
        ];
        for external in [true, false] {
            let trace = Trace {
                points: points.clone(),
                external,
                ..Default::default()
            };
            let hz = trace.frequency(0.1).unwrap();
            assert!((hz - 5.).abs() < 1e-12);
            assert_eq!(trace.at(0.95), None);
        }
    }
}
