//! Matrix keypad: a closed button joins one row net to one column net.
//! Assignments are document properties. Momentary contacts are runtime only.
use super::*;
use std::{borrow::Cow, collections::BTreeMap};

pub const KIND: &str = "KEYPAD4X4";
pub const LABELS: [&str; 16] = [
    "1", "2", "3", "A", "4", "5", "6", "B", "7", "8", "9", "C", "*", "0", "#", "D",
];
pub const FIELDS: [&str; 16] = [
    "keypad.0",
    "keypad.1",
    "keypad.2",
    "keypad.3",
    "keypad.4",
    "keypad.5",
    "keypad.6",
    "keypad.7",
    "keypad.8",
    "keypad.9",
    "keypad.10",
    "keypad.11",
    "keypad.12",
    "keypad.13",
    "keypad.14",
    "keypad.15",
];
pub const PINS: [(i32, i32); 8] = [
    (-110, -60),
    (-110, -20),
    (-110, 20),
    (-110, 60),
    (110, -60),
    (110, -20),
    (110, 20),
    (110, 60),
];

pub fn button(index: usize) -> (Pt, Pt) {
    let x = -78. + (index % 4) as f64 * 42.;
    let y = -64. + (index / 4) as f64 * 35.;
    ((x, y), (x + 30., y + 25.))
}

pub fn hit(c: &Value, p: Pt) -> Option<usize> {
    let (sin, cos) = num(c, "angle", 0.).to_radians().sin_cos();
    let (x, y) = pos(c);
    let (dx, dy) = (p.0 - x, p.1 - y);
    let local = |v: f64, flip: &str| if c[flip] == true { -v } else { v };
    let (x, y) = (
        local(dx * cos + dy * sin, "flip_x"),
        local(dy * cos - dx * sin, "flip_y"),
    );
    (0..16).find(|&i| {
        let ((l, t), (r, b)) = button(i);
        (l..=r).contains(&x) && (t..=b).contains(&y)
    })
}

pub fn binding(c: &Value, i: usize) -> &str {
    let saved = list(c, "keypad_keys");
    saved
        .get(i)
        .and_then(Value::as_str)
        .unwrap_or_else(|| LABELS[i.saturating_sub(saved.len())])
}

pub fn set_binding(c: &mut Value, field: &str, value: &Value) -> bool {
    let Some(i) = FIELDS.iter().position(|&key| key == field) else {
        return false;
    };
    let mut keys: Vec<_> = (0..16).map(|j| binding(c, j).to_owned()).collect();
    keys[i] = value.as_str().unwrap_or("").trim().to_uppercase();
    c["keypad_keys"] = json!(keys);
    true
}

pub fn key_name(k: &keyboard::Key) -> Option<String> {
    use keyboard::{Key, key::Named};
    match k {
        Key::Named(Named::Space) => Some("SPACE".into()),
        Key::Character(c) if !c.trim().is_empty() => Some(c.trim().to_uppercase()),
        _ => None,
    }
}

pub fn identity(key: &keyboard::Key, location: keyboard::Location) -> Option<String> {
    key_name(key).map(|k| format!("{location:?}:{k}"))
}

pub(crate) type Contacts = BTreeMap<String, u16>;
#[derive(Default)]
pub struct State {
    held: BTreeMap<String, Contacts>,
    pulses: BTreeMap<(String, usize), u64>,
    token: u64,
}

impl State {
    pub fn mask(&self, name: &str) -> u16 {
        let keys = self
            .held
            .values()
            .filter_map(|states| states.get(name))
            .fold(0, |bits, v| bits | v);
        self.pulses
            .keys()
            .filter(|(part, _)| part == name)
            .fold(keys, |bits, (_, i)| bits | (1 << i))
    }

    pub fn contacts(&self) -> Contacts {
        let mut masks = Contacts::new();
        for held in self.held.values() {
            for (name, mask) in held {
                *masks.entry(name.clone()).or_default() |= mask;
            }
        }
        for (name, id) in self.pulses.keys() {
            *masks.entry(name.clone()).or_default() |= 1 << id;
        }
        masks
    }

    fn press(&mut self, keys: Contacts, id: String) -> bool {
        if self.held.contains_key(&id) {
            return false;
        }
        let changes = keys
            .iter()
            .any(|(part, bits)| self.mask(part) & bits != *bits);
        self.held.insert(id, keys);
        changes
    }

    pub fn release(&mut self, id: &str) -> bool {
        self.held.remove(id).is_some_and(|keys| {
            keys.iter()
                .any(|(part, bits)| self.mask(part) & bits != *bits)
        })
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.held.is_empty() || !self.pulses.is_empty();
        self.held.clear();
        self.pulses.clear();
        changed
    }

    fn pulse(&mut self, name: String, i: usize) -> (u64, bool) {
        let changed = self.mask(&name) & (1 << i) == 0;
        self.token = self.token.wrapping_add(1);
        self.pulses.insert((name, i), self.token);
        (self.token, changed)
    }

    pub fn finish_pulse(&mut self, name: String, i: usize, token: u64) -> bool {
        let key = (name, i);
        if self.pulses.get(&key) != Some(&token) {
            return false;
        }
        self.pulses.remove(&key);
        self.mask(&key.0) & (1 << i) == 0
    }
}

pub fn connect<'a>(s: Cow<'a, Value>, contacts: &Contacts) -> Result<Cow<'a, Value>, String> {
    if contacts.is_empty() {
        return Ok(s);
    }
    let closed: Vec<_> = parts(&s)
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            (kind(c) == KIND)
                .then(|| contacts.get(name(c)).map(|&mask| (i, mask)))
                .flatten()
        })
        .collect();
    if closed.is_empty() {
        return Ok(s);
    }
    let (n, mut nets) = extract(&s, false)?;
    let idx = |net: isize| (net + 1) as usize;
    let mut groups = document::Groups((0..=n).collect());
    for (i, mask) in closed {
        let pins = &nets[i];
        for b in (0..16).filter(|&b| mask & (1 << b) != 0) {
            groups.union(idx(pins[b / 4]), idx(pins[4 + b % 4]));
        }
    }
    let mut numbering = BTreeMap::from([(groups.root(0), -1isize)]);
    for net in nets.iter_mut().flatten() {
        let root = groups.root(idx(*net));
        let next = numbering.len() as isize - 1;
        *net = *numbering.entry(root).or_insert(next);
    }
    let s = s.into_owned();
    // The private compiled copy is the only place the merged net indices live.
    Ok(Cow::Owned(
        json!({"components":s["components"], "connections":nets}),
    ))
}

impl App {
    pub(super) fn keypad_press(&mut self, key: &str, identity: String) -> bool {
        let mut contacts = Contacts::new();
        for c in parts(self.sheet()).iter().filter(|c| kind(c) == KIND) {
            let bits = (0..16)
                .filter(|&i| binding(c, i).trim().to_uppercase() == key)
                .fold(0, |m, i| m | (1 << i));
            if bits != 0 {
                contacts.insert(name(c).to_owned(), bits);
            }
        }
        if contacts.is_empty() {
            return false;
        }
        if self.keypad.press(contacts, identity) {
            self.keypad_changed();
        }
        true
    }

    pub(super) fn keypad_changed(&mut self) {
        if !self.paused {
            self.refresh_simulation();
        }
    }

    pub(super) fn keypad_pulse(&mut self, part: usize, key: usize) -> Task<Msg> {
        let Some(c) = parts(self.sheet()).get(part).filter(|c| kind(c) == KIND) else {
            return Task::none();
        };
        if key >= 16 {
            return Task::none();
        }
        let name = name(c).to_owned();
        let (token, changed) = self.keypad.pulse(name.clone(), key);
        if changed {
            self.keypad_changed();
        }
        let (send, receive) = iced::futures::channel::oneshot::channel();
        if std::thread::Builder::new()
            .name("keypad-pulse".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(120));
                let _ = send.send(());
            })
            .is_err()
        {
            if self.keypad.finish_pulse(name, key, token) {
                self.keypad_changed();
            }
            return Task::none();
        }
        Task::perform(
            async move {
                let _ = receive.await;
            },
            move |_| Msg::KeypadEnd(name.clone(), key, token),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circuit() -> Value {
        let mut kp = catalog::create(&empty(), KIND, (0., 0.));
        kp["node1"] = json!("SRC");
        kp["node5"] = json!("OUT");
        json!({"components":[
            kp,
            {"type":"V","name":"V1","value":5.0,"node1":"0","node2":"SRC","x":-300,"y":0},
            {"type":"R","name":"R1","value":1000.0,"node1":"OUT","node2":"0","x":300,"y":0}
        ],"wires":[]})
    }

    #[test]
    fn keypad_press_and_release_drive_a_real_dc_load_without_editing_document() {
        let mut app = App::new();
        app.load(circuit(), "matrix.csin".into());
        let base = app.doc.clone();
        app.paused = false;
        app.refresh_simulation();
        assert_eq!(app.report.as_ref().unwrap().rows[0][2].difference, 0.);
        app.keypad_press("1", "Standard:1".into());
        assert!((app.report.as_ref().unwrap().rows[0][2].difference - 5.).abs() < 1e-9);
        assert!(app.keypad.release("Standard:1"));
        app.keypad_changed();
        assert_eq!(app.report.as_ref().unwrap().rows[0][2].difference, 0.);
        assert!(Arc::ptr_eq(&base, &app.doc) && !app.dirty());
    }

    #[test]
    fn keypad_multi_key_contact_graph_shows_ghost_path_and_correct_releases() {
        let mut s = circuit();
        for i in [0, 1, 4] {
            assert!(set_binding(&mut s["components"][0], FIELDS[i], &json!("Z")));
        }
        let mut a = App::new();
        a.load(s.clone(), "matrix.csin".into());
        assert!(a.keypad_press("Z", "Standard:Z".into()));
        assert_eq!(a.keypad.mask("KP1"), 19);
        let merged = connect(Cow::Borrowed(&s), &a.keypad.contacts()).unwrap();
        let nets = extract(&merged, false).unwrap().1;
        let pins = &nets[0];
        assert_eq!(pins[0], pins[1]);
        assert_eq!(pins[4], pins[5]);
        assert_eq!(pins[0], pins[4]);
        assert_ne!(pins[0], pins[2]);
        assert!(a.keypad.release("Standard:Z"));
        assert!(matches!(
            connect(Cow::Borrowed(&s), &a.keypad.contacts()).unwrap(),
            Cow::Borrowed(_)
        ));
        assert!(!a.dirty());
    }

    #[test]
    fn keypad_pulse_and_keyboard_overlap_dont_leave_a_stuck_button() {
        let mut a = State::default();
        let (first, _) = a.pulse("KP1".into(), 14);
        let (second, _) = a.pulse("KP1".into(), 14);
        assert!(!a.finish_pulse("KP1".into(), 14, first));
        assert!(!a.press(
            Contacts::from([("KP1".into(), 1 << 14)]),
            "Standard:3".into()
        ));
        assert!(!a.finish_pulse("KP1".into(), 14, second));
        assert_eq!(a.mask("KP1"), 1 << 14);
        assert!(a.release("Standard:3"));
        assert_eq!(a.mask("KP1"), 0);
    }

    #[test]
    fn keypad_shifted_symbol_release_and_focus_loss_follow_keyboard_events() {
        let mut app = App::new();
        app.load(circuit(), "matrix.csin".into());
        let id = window::Id::unique();
        app.main_window = Some(id);
        let other = window::Id::unique();
        let _ = app.update(Msg::KeyDown(other, "#".into(), "Standard:3".into()));
        assert_eq!(app.keypad.mask("KP1"), 0);
        let _ = app.update(Msg::KeyDown(id, "#".into(), "Standard:3".into()));
        assert_eq!(app.keypad.mask("KP1"), 1 << 14);
        let _ = app.update(Msg::KeyUp(id, "Standard:3".into()));
        assert_eq!(app.keypad.mask("KP1"), 0);
        let _ = app.update(Msg::KeyDown(id, "*".into(), "Standard:8".into()));
        assert_eq!(app.keypad.mask("KP1"), 1 << 12);
        let _ = app.update(Msg::ReleaseKeys(id));
        assert_eq!(app.keypad.mask("KP1"), 0);
        assert!(app.paused && app.report.is_none() && !app.dirty());
    }

    #[test]
    fn keypad_keycapture_applies_only_on_accept_and_roundtrips() {
        // Opening a panel returns its UI Task; this test checks that task's
        // real event handlers without asking the OS to open a window.
        let mut app = App::new();
        app.load(circuit(), "matrix.csin".into());
        let _ = app.open_panel(0);
        let id = app.panels[0].id;
        let _ = app.update(Msg::Panel(id, panels::Event::CaptureKey(FIELDS[0])));
        let _ = app.update(Msg::Hotkey("Z".into()));
        assert_eq!(binding(&parts(app.sheet())[0], 0), "1");
        let _ = app.update(Msg::Panel(id, panels::Event::Apply));
        assert_eq!(binding(&parts(app.sheet())[0], 0), "Z");
        let saved = parse(&serde_json::to_vec(&*app.doc).unwrap()).unwrap();
        assert_eq!(binding(&parts(&saved)[0], 0), "Z");
        assert!(parts(&saved)[0].get("keypad_pressed").is_none());
    }

    #[test]
    fn keypad_button_geometry_and_catalogue_match_qt() {
        assert!(
            catalog::picker_items("search", true)
                .iter()
                .any(|(_, k)| *k == KIND)
        );
        let mut c = catalog::create(&empty(), KIND, (300., 320.));
        assert_eq!(list(&c, "keypad_keys").len(), 16);
        assert_eq!(binding(&c, 14), "#");
        assert_eq!(pins(&c).len(), 8);
        c["angle"] = json!(90);
        c["flip_x"] = json!(true);
        c["flip_y"] = json!(true);
        for i in 0..16 {
            let (a, b) = button(i);
            assert_eq!(
                hit(&c, transform(&c, ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5))),
                Some(i)
            );
        }
    }
}
