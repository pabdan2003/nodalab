//! Device time can be nonuniform. Keep it intact through triggering and analysis.
use super::*;
use stream::Sample;

#[derive(Default)]
pub(in crate::panels) struct Screen {
    history: VecDeque<Sample>,
    window: Vec<Sample>,
    pub end: f64,
    pub paused: bool,
    pub triggered: bool,
    last_edge: Option<f64>,
    pub lost: bool,
}

fn span(d: &Value) -> f64 {
    10. * num(d, "osc_time_div", 0.001).max(1e-15)
}
const KEYS: [[&str; 5]; 2] = [
    [
        "osc_enabled_a",
        "osc_coupling_a",
        "osc_invert_a",
        "osc_v_div_a",
        "osc_pos_a",
    ],
    [
        "osc_enabled_b",
        "osc_coupling_b",
        "osc_invert_b",
        "osc_v_div_b",
        "osc_pos_b",
    ],
];

impl Screen {
    pub fn reset_trigger(&mut self) {
        self.triggered = false;
        self.last_edge = None;
    }
    pub fn reconfigure(&mut self, key: &str, d: &Value) {
        if super::super::scope::affects_trigger(key, d) {
            self.reset_trigger();
            if d["osc_trig_mode"] == "single" {
                self.last_edge = self.history.back().map(|s| s[0]);
            }
        }
    }
    pub fn action(&mut self, event: &Event) {
        match event {
            Event::Hold if !self.paused => self.paused = true,
            Event::Clear => {
                *self = Self {
                    paused: self.paused,
                    ..Self::default()
                }
            }
            Event::Hold => *self = Self::default(),
            Event::Arm => {
                self.triggered = false;
                self.last_edge = self.history.back().map(|s| s[0]);
            }
            _ => (),
        }
    }
    pub fn empty(&self) -> bool {
        self.window.is_empty()
    }
    pub(super) fn push(&mut self, d: &Value, pending: stream::Pending) {
        let single = d["osc_trig_mode"] == "single";
        let normal = d["osc_trig_mode"] == "normal";
        if self.paused || (single && self.triggered) || pending.samples.is_empty() {
            return;
        }
        let total = span(d);
        let roll = !single && !normal && total >= 1.;
        self.lost |= pending.lost;
        if pending.lost {
            self.history.clear();
            self.window.clear();
            self.reset_trigger();
        }
        self.history.extend(pending.samples);
        let latest = self.history.back().unwrap()[0];
        let post = total * (1. - num(d, "osc_trig_position", 2.).clamp(0., 10.) / 10.);
        let edge = if roll {
            None
        } else {
            self.trigger(d, latest - post, single)
        };
        if let Some(t) = edge {
            self.triggered = true;
            self.last_edge = Some(t);
            self.end = t + post;
        } else if roll || (!normal && !single && self.last_edge.is_none_or(|t| latest - t > total))
        {
            self.end = latest;
            self.triggered = false;
        }
        if edge.is_some() || (!normal && !single && !self.triggered) {
            self.window.clear();
            self.window.extend(
                self.history
                    .iter()
                    .filter(|s| s[0] >= self.end - total && s[0] <= self.end)
                    .copied(),
            );
        }
        while self
            .history
            .front()
            .is_some_and(|s| s[0] < latest - total * 1.1)
        {
            self.history.pop_front();
        }
        // Bound long sweeps while retaining actual minima/maxima of both
        // channels and their timestamps, never interpolated extra samples.
        if self.history.len() > 12000 {
            self.history = compact(self.history.make_contiguous()).into();
        }
        if self.window.len() > 12000 {
            self.window = compact(&self.window);
        }
    }
    fn trigger(&self, d: &Value, before: f64, single: bool) -> Option<f64> {
        let ch = usize::from(d["osc_trig_source"] == "B");
        let [on, coupling, invert, scale, _] = KEYS[ch];
        if d[on] == false {
            return None;
        }
        let center = if d[coupling] == "AC" {
            self.history.iter().map(|s| s[ch + 1]).sum::<f64>() / self.history.len() as f64
        } else {
            0.
        };
        let sign = if d[invert] == true { -1. } else { 1. };
        crate::acquisition::trigger_edge(
            self.history
                .iter()
                .map(|s| (s[0], sign * (s[ch + 1] - center))),
            num(d, "osc_trig_level", 0.),
            (num(d, scale, 1.) * 0.02).max(1e-12),
            d["osc_trig_edge"] == "falling",
            f64::NEG_INFINITY..=before,
            self.last_edge,
            single,
        )
    }
    pub fn capture(&self, d: &Value) -> Capture {
        let total = span(d);
        let mut capture = Capture {
            triggered: self.triggered,
            time_div: total / 10.,
            ..Default::default()
        };
        for (i, [on, coupling, invert, scale, pos]) in KEYS.into_iter().enumerate() {
            let trace = &mut capture.channels[i];
            trace.external = true;
            trace.scale = num(d, scale, 1.).max(1e-15);
            trace.position = num(d, pos, 0.);
            if d[on] == false {
                continue;
            }
            let points = self.window.iter().filter(|s| s[0] >= self.end - total);
            let center = if d[coupling] == "AC" {
                points.clone().map(|s| s[i + 1]).sum::<f64>() / points.clone().count().max(1) as f64
            } else {
                0.
            };
            let sign = if d[invert] == true { -1. } else { 1. };
            trace.points = points
                .map(|s| {
                    (
                        (s[0] - (self.end - total)) / total,
                        sign * (s[i + 1] - center),
                    )
                })
                .collect();
        }
        capture
    }
}

fn compact(src: &[Sample]) -> Vec<Sample> {
    // Qt uses 8000/4 buckets per trace. Keep the union of both channels'
    // extrema and the two endpoints (at most 6 * 2000 samples) so serial
    // decoding still sees synchronized pairs. Ties keep the earliest sample.
    const BUCKETS: usize = 8000 / 4;
    let mut out = Vec::with_capacity(6 * BUCKETS);
    for chunk in src.chunks(src.len().div_ceil(BUCKETS).max(1)) {
        let mut indices = [0, chunk.len() - 1, 0, 0, 0, 0];
        for (i, s) in chunk.iter().enumerate() {
            for c in 1..=2 {
                if s[c] < chunk[indices[2 * c]][c] {
                    indices[2 * c] = i;
                }
                if s[c] > chunk[indices[2 * c + 1]][c] {
                    indices[2 * c + 1] = i;
                }
            }
        }
        indices.sort_unstable();
        for (j, i) in indices.into_iter().enumerate() {
            if j == 0 || indices[j - 1] != i {
                out.push(chunk[i]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_close_pulses_survive_long_acquisition() {
        let mut screen = Screen::default();
        let d = json!({"osc_time_div":0.1});
        let samples = (0..12001)
            .map(|i| {
                [
                    i as f64 / 20000.,
                    if i == 3 || i == 7 { 1. } else { 0. },
                    if i == 4 || i == 8 { -1. } else { 0. },
                ]
            })
            .collect();
        screen.push(
            &d,
            stream::Pending {
                samples,
                ..Default::default()
            },
        );
        for samples in [&screen.window, &screen.history.iter().copied().collect()] {
            for (ch, expected) in [(1, [3, 7]), (2, [4, 8])] {
                let pulses: Vec<_> = samples
                    .iter()
                    .filter(|s| s[ch] != 0.)
                    .map(|s| (s[0] * 20000.).round() as usize)
                    .collect();
                assert_eq!(pulses, expected);
            }
        }
        let capture = screen.capture(&d);
        assert_eq!(
            capture.channels[0]
                .points
                .iter()
                .filter(|p| p.1 > 0.)
                .count(),
            2
        );
    }
    #[test]
    fn long_sweeps_retain_both_channel_extrema_and_cover_the_display() {
        let mut s = Screen::default();
        for j in 0..20 {
            let samples = (0..5000)
                .map(|i| {
                    [
                        (5000 * j + i) as f64 / 100000.,
                        if i == 124 { 2. } else { 0. },
                        if i == 126 { -3. } else { 0. },
                    ]
                })
                .collect();
            s.push(
                &json!({"osc_time_div":0.1}),
                stream::Pending {
                    samples,
                    ..Default::default()
                },
            );
            assert!(s.history.len() <= 12000 && s.window.len() <= 12000);
        }
        let c = s.capture(&json!({"osc_time_div":0.1}));
        assert_eq!(c.channels[0].range(), Some((0., 2.)));
        assert_eq!(c.channels[1].range(), Some((-3., 0.)));
        assert!(c.channels[0].points[0].0 < 0.001);
        assert_eq!(c.channels[0].points.last().unwrap().0, 1.);
    }
}
