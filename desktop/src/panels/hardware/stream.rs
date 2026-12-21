//! USB-CDC/serial receive path. Timestamps come from the device, not the GUI.
use super::*;
use iced::futures::channel::mpsc;
use serial2::SerialPort;
use std::{
    io,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) type Sample = [f64; 3]; // seconds, A volts, B volts
const TICK: Duration = Duration::from_millis(20);
const LIMIT: usize = 262144;

#[derive(Default)]
pub(super) struct Pending {
    pub connected: bool,
    pub error: Option<String>,
    pub samples: VecDeque<Sample>,
    pub lost: bool,
}
impl Pending {
    fn extend(&mut self, samples: impl Iterator<Item = Sample>) {
        for s in samples {
            if self.samples.len() == LIMIT {
                self.samples.pop_front();
                self.lost = true;
            }
            self.samples.push_back(s);
        }
    }
}

struct Calibration {
    gain: [f64; 2],
    offset: [f64; 2],
}
impl Calibration {
    fn new(cfg: &Value) -> Self {
        Self {
            gain: [num(cfg, "gain_a", 1.), num(cfg, "gain_b", 1.)],
            offset: [num(cfg, "offset_a", 0.), num(cfg, "offset_b", 0.)],
        }
    }
    fn sample(&self, t: f64, a: f64, b: f64) -> Sample {
        [
            t,
            self.gain[0] * a + self.offset[0],
            self.gain[1] * b + self.offset[1],
        ]
    }
}

#[derive(Default)]
struct Decoder {
    buf: Vec<u8>,
    previous: Option<(u32, u64, u64)>,
    elapsed: u64,
}
impl Decoder {
    fn feed(&mut self, data: &[u8], cal: &Calibration, out: &mut Pending) {
        self.buf.extend_from_slice(data);
        let mut pos = 0;
        while self.buf.len() - pos >= 2 {
            if self.buf[pos..pos + 2] != [0xaa, 0x55] {
                pos += 1;
                continue;
            }
            let p = &self.buf[pos..];
            if p.len() < 10 {
                break;
            }
            let ts = u32::from_le_bytes(p[2..6].try_into().unwrap());
            let dt = u16::from_le_bytes([p[6], p[7]]) as u64;
            let n = u16::from_le_bytes([p[8], p[9]]) as usize;
            if n == 0 || dt == 0 {
                pos += 2;
                continue;
            }
            let end = 10 + 4 * n;
            if p.len() < end {
                break;
            }
            if let Some((last, span, step)) = self.previous {
                let jump = u64::from(ts.wrapping_sub(last));
                // Preserve jitter and 32-bit wrap. Never interpolate over a
                // missing block or concatenate a restarted device clock.
                let overlap = jump <= span - step;
                if overlap || jump > span + step.max(dt) {
                    out.samples.clear();
                    out.lost = true;
                }
                if overlap || (ts < last && jump > span + step.max(dt)) {
                    self.elapsed = 0;
                } else {
                    self.elapsed += jump;
                }
            }
            self.previous = Some((ts, n as u64 * dt, dt));
            out.extend(
                p[10..end]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let t = (self.elapsed + i as u64 * dt) as f64 / 1e6;
                        let volts = |x, y| f64::from(i16::from_le_bytes([x, y])) / 1000.;
                        cal.sample(t, volts(p[0], p[1]), volts(p[2], p[3]))
                    }),
            );
            pos += end;
        }
        self.buf.drain(..pos);
    }
}

struct Mock {
    start: f64,
    dt: f64,
    n: usize,
    period: f64,
    amp: f64,
    wave: String,
}
impl Mock {
    fn new(cfg: &Value) -> Self {
        let rate = num(cfg, "mock_rate", 50000.);
        Self {
            start: 0.,
            dt: 1. / rate,
            n: ((rate * 0.02) as usize).max(8),
            period: 1. / num(cfg, "mock_freq", 1000.),
            amp: num(cfg, "mock_amp", 1.),
            wave: string(cfg, "mock_wave").into(),
        }
    }
    fn generate(&mut self, cal: &Calibration, out: &mut Pending) {
        let y = |p: f64| match self.wave.as_str() {
            "square" => {
                if p < 0.5 {
                    self.amp
                } else {
                    -self.amp
                }
            }
            "triangle" => 4. * self.amp * p.min(1. - p) - self.amp,
            _ => self.amp * (std::f64::consts::TAU * p).sin(),
        };
        out.extend((0..self.n).map(|i| {
            let t = self.start + i as f64 * self.dt;
            let phase = t / self.period;
            cal.sample(t, y(phase.fract()), y((phase + 0.25).fract()))
        }));
        self.start += self.n as f64 * self.dt;
    }
}

enum Source {
    Serial(SerialPort),
    Mock(Mock),
}

impl Source {
    fn open(cfg: &Value) -> io::Result<Self> {
        if cfg["is_mock"] == true && cfg["port"] == MOCK {
            return Ok(Self::Mock(Mock::new(cfg)));
        }
        let path = std::path::Path::new(string(cfg, "port"));
        // A project may name a port that disappeared, or even a regular file.
        if !SerialPort::available_ports()?.iter().any(|p| p == path) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let port = SerialPort::open(path, num(cfg, "baud", 921600.) as u32)?;
        Ok(Self::Serial(port))
    }
}

pub(super) struct Feed {
    queue: Arc<Mutex<Pending>>,
    stop: Arc<AtomicBool>,
    reader: Option<thread::JoinHandle<()>>,
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.reader.take() {
            let _ = worker.join();
        }
    }
}

impl Feed {
    pub fn start(cfg: Value) -> io::Result<(Self, mpsc::Receiver<()>)> {
        let cal = Calibration::new(&cfg);
        Self::spawn(cal, move || Source::open(&cfg))
    }
    fn spawn(
        cal: Calibration,
        open: impl FnOnce() -> io::Result<Source> + Send + 'static,
    ) -> io::Result<(Self, mpsc::Receiver<()>)> {
        let (mut tx, rx) = mpsc::channel(1);
        let queue = Arc::new(Mutex::new(Pending::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let q = queue.clone();
        let done = stop.clone();
        let reader = thread::Builder::new()
            .name("nodalab-scope".into())
            .spawn(move || {
                let run = || -> io::Result<()> {
                    let mut source = open()?;
                    if let Source::Serial(port) = &mut source {
                        port.set_read_timeout(TICK)?;
                    }
                    q.lock().unwrap().connected = true;
                    let _ = tx.try_send(());
                    let mut decoder = Decoder::default();
                    let mut data = [0; 4096];
                    let mut next = Instant::now();
                    while !done.load(Ordering::Acquire) {
                        match &mut source {
                            Source::Serial(port) => match port.read(&mut data) {
                                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                                Ok(n) => decoder.feed(&data[..n], &cal, &mut q.lock().unwrap()),
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        io::ErrorKind::TimedOut
                                            | io::ErrorKind::Interrupted
                                            | io::ErrorKind::WouldBlock
                                    ) => {}
                                Err(e) => return Err(e),
                            },
                            Source::Mock(generator) => {
                                thread::sleep(next.saturating_duration_since(Instant::now()));
                                generator.generate(&cal, &mut q.lock().unwrap());
                            }
                        }
                        // Coalesce notifications, never samples. An outstanding wake
                        // also covers any bytes arriving before the GUI drains it.
                        if Instant::now() >= next && !q.lock().unwrap().samples.is_empty() {
                            let _ = tx.try_send(());
                            next = Instant::now() + TICK;
                        }
                    }
                    Ok(())
                };
                if let Err(e) = run() {
                    q.lock().unwrap().error = Some(e.to_string());
                    let _ = tx.try_send(());
                }
            })?;
        Ok((
            Self {
                queue,
                stop,
                reader: Some(reader),
            },
            rx,
        ))
    }
    pub fn take(&self) -> Pending {
        std::mem::take(&mut *self.queue.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(ts: u32, dt: u16, values: &[[i16; 2]]) -> Vec<u8> {
        let mut bytes = vec![0xaa, 0x55];
        bytes.extend(ts.to_le_bytes());
        bytes.extend(dt.to_le_bytes());
        bytes.extend((values.len() as u16).to_le_bytes());
        for value in values.iter().flatten() {
            bytes.extend(value.to_le_bytes());
        }
        bytes
    }
    #[test]
    fn split_sync_noise_invalid_headers_and_clock_rollover() {
        let cal = Calibration::new(&json!({"gain_a":2.0,"offset_b":-0.25}));
        let mut buf = vec![1, 3, 0xaa, 0xaa];
        buf.extend(packet(0, 2, &[]));
        buf.extend(packet(0, 0, &[[0, 0]]));
        buf.extend(packet(u32::MAX - 3, 2, &[[-2000, 500], [0, -1000]]));
        buf.extend(packet(0, 2, &[[250, 0]]));
        let mut d = Decoder::default();
        let mut out = Pending::default();
        for b in buf {
            d.feed(&[b], &cal, &mut out);
        }
        assert_eq!(
            out.samples,
            [[0., -4., 0.25], [2e-6, 0., -1.25], [4e-6, 0.5, -0.25]]
        );
        assert!(d.buf.is_empty());
    }

    #[test]
    fn missing_block_restarts_visible_history_without_inventing_samples() {
        let mut d = Decoder::default();
        let cal = Calibration::new(&json!({}));
        let mut out = Pending::default();
        for ts in [100, 200, 3000] {
            d.feed(
                &packet(ts, 50, &[[1000, 1000], [2000, -2000]]),
                &cal,
                &mut out,
            );
        }
        assert!(out.lost);
        assert_eq!(out.samples, [[0.0029, 1., 1.], [0.00295, 2., -2.]]);
        d.feed(&packet(1, 50, &[[0, 0]]), &cal, &mut out);
        assert_eq!(out.samples, [[0., 0., 0.]]);
    }
    fn save_case(name: &str, cfg: &Value, bytes: &[u8], block: Pending) {
        let settings = json!({"osc_trig_source":"B","osc_trig_edge":"falling",
            "osc_trig_level":0.1,"osc_invert_b":true,"osc_coupling_a":"AC"});
        let mut case = json!({"cfg":cfg,"bytes":bytes,"samples":block.samples});
        let mut screen = screen::Screen::default();
        screen.push(&settings, block);
        let capture = screen.capture(&settings);
        assert!(capture.triggered);
        case["end"] = json!(screen.end);
        case["channels"]=json!(capture.channels.map(|ch|{
            let (avg,rms)=ch.statistics().unwrap();
            let (lo,hi)=ch.range().unwrap();
            json!({"points":ch.points,"average":avg,"rms":rms,"vpp":hi-lo,"frequency":ch.frequency(capture.time_div)})
        }));
        crate::tests::fixture(name, &serde_json::to_vec(&case).unwrap());
    }
    #[test]
    fn quadrature_sources_match_reference_cases() {
        for wave in ["sine", "triangle", "square"] {
            let cfg = json!({"is_mock":true,"mock_wave":wave,"mock_freq":500.0,"mock_amp":1.25,
                           "gain_a":-2.0,"offset_a":0.75,"gain_b":0.5,"offset_b":-0.05});
            let mut block = Pending::default();
            Mock::new(&cfg).generate(&Calibration::new(&cfg), &mut block);
            assert_eq!(block.samples.len(), 1000);
            save_case(&format!("scope-{wave}.json"), &cfg, &[], block);
        }
    }
    #[cfg(unix)]
    #[test]
    fn serial_reader_pty_two_frames_and_hangup() {
        use nix::sys::termios::{SetArg, cfmakeraw, tcgetattr, tcsetattr};
        use std::io::Write;
        let pair = nix::pty::openpty(None, None).unwrap();
        let mut raw = tcgetattr(&pair.slave).unwrap();
        cfmakeraw(&mut raw);
        tcsetattr(&pair.slave, SetArg::TCSANOW, &raw).unwrap();
        let mut master = std::fs::File::from(pair.master);
        let cfg = json!({"gain_a":1.5,"offset_a":0.05,"gain_b":-0.25,"offset_b":-0.2});
        let (feed, _rx) = Feed::spawn(Calibration::new(&cfg), move || {
            Ok(Source::Serial(SerialPort::from(pair.slave)))
        })
        .unwrap();
        let values: Vec<_> = (0..640)
            .map(|j| {
                let p = std::f64::consts::TAU * (j as f64 / 40.);
                [
                    (3200. * p.sin()).round() as i16,
                    (1800. * p.cos()).round() as i16,
                ]
            })
            .collect();
        let mut bytes = vec![0x70, 0, 0xaa];
        bytes.extend(packet(41350, 25, &values[..320]));
        bytes.extend(packet(49350, 25, &values[320..]));
        master.write_all(&bytes[..4]).unwrap();
        thread::sleep(TICK * 2);
        master.write_all(&bytes[4..]).unwrap();
        let mut block = Pending::default();
        let deadline = Instant::now() + Duration::from_secs(3);
        while block.samples.len() < 640 {
            thread::sleep(TICK);
            let mut next = feed.take();
            assert!(next.error.is_none(), "{:?}", next.error);
            block.samples.append(&mut next.samples);
            assert!(Instant::now() < deadline);
        }
        assert_eq!(block.samples.len(), 640);
        assert_eq!(block.samples[0], [0., 0.05, -0.65]);
        assert_eq!(block.samples[639][0], 639. * 25. / 1e6);
        save_case("scope-serial.json", &cfg, &bytes, block);
        master
            .write_all(&packet(57000, 25, &values[..8])[..11])
            .unwrap();
        drop(master);
        while feed.take().error.is_none() {
            assert!(Instant::now() < deadline, "port hangup not reported");
            thread::sleep(TICK);
        }
        drop(feed);
        // A new device can start at a completely unrelated hardware time.
        // A truncated frame from the lost port must not seed its decoder.
        let pair = nix::pty::openpty(None, None).unwrap();
        let mut raw = tcgetattr(&pair.slave).unwrap();
        cfmakeraw(&mut raw);
        tcsetattr(&pair.slave, SetArg::TCSANOW, &raw).unwrap();
        let mut new_master = std::fs::File::from(pair.master);
        let (reconnected, _rx) = Feed::spawn(Calibration::new(&cfg), move || {
            Ok(Source::Serial(SerialPort::from(pair.slave)))
        })
        .unwrap();
        new_master
            .write_all(&packet(9, 125, &[[2000, 0], [0, 1000]]))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let next = reconnected.take();
            assert!(next.error.is_none());
            if !next.samples.is_empty() {
                assert_eq!(next.samples.len(), 2);
                assert_eq!(next.samples[0], [0., 3.05, -0.2]);
                assert_eq!(next.samples[1], [0.000125, 0.05, -0.45]);
                assert!(!next.lost);
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(TICK);
        }
    }
}
