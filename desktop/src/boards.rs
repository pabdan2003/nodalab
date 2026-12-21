//! Development board symbols use the same saved definitions as the Qt editor.
pub(crate) mod power;
use crate::document::*;
pub use power::{PowerReading, PowerState};
use serde_json::{Value, json};
use std::sync::OnceLock;

pub const TYPES: [&str; 5] = [
    "RP2040",
    "AVR_328P_STANDARD",
    "AVR_328P_COMPACT",
    "AVR_2560_EXTENDED",
    "AVR_32U4_USB",
];
fn definitions() -> &'static Vec<Value> {
    static ALL: OnceLock<Vec<Value>> = OnceLock::new();
    ALL.get_or_init(|| {
        let avr: Value = serde_json::from_str(include_str!(
            "../../backends/nodalab-avr-backend/src/nodalab_avr_backend/data/boards.json"
        ))
        .unwrap();
        let mut defs = vec![
            serde_json::from_str(include_str!(
                "../../backends/nodalab-rp2040-backend/src/nodalab_rp2040_backend/data/board.json"
            ))
            .unwrap(),
        ];
        defs.extend(avr.as_object().unwrap().values().cloned());
        defs
    })
}
pub(crate) fn template(k: &str) -> (&'static str, &'static Value) {
    let def = if k == "RP2040" {
        &definitions()[0]
    } else {
        definitions()
            .iter()
            .find(|d| d["component_type"] == k)
            .unwrap()
    };
    (
        if k == "RP2040" {
            "rp2040"
        } else {
            string(def, "id")
        },
        def,
    )
}
pub fn make(s: &Value, k: &str, p: Pt) -> Value {
    let (backend, def) = template(k);
    let prefix = if k == "RP2040" { "PICO" } else { "AVR" };
    let id = (1..)
        .map(|i| format!("{prefix}{i}"))
        .find(|id| parts(s).iter().all(|c| name(c) != id))
        .unwrap();
    json!({"name":id,"type":k,"external_definition":def,"external_backend":backend,"x":p.0,"y":p.1,"angle":0,"value":0.0,"unit":""})
}
pub fn chip(c: &Value) -> Option<&str> {
    let d = &c["external_definition"];
    if d["id"] == "rp2040-40-pin" {
        return Some("RP2040");
    }
    d["mcu"]
        .as_str()
        .filter(|v| matches!(*v, "atmega328p" | "atmega2560" | "atmega32u4"))
}
pub struct Geometry<'a> {
    pub width: f64,
    pub height: f64,
    pub center: f64,
    pub style: &'a str,
    pub pins: Vec<(&'a Value, Pt)>,
}
pub fn geometry(c: &Value) -> Option<Geometry<'_>> {
    let d = c.get("external_definition")?;
    let mut pins = list(d, "pins").iter().collect::<Vec<_>>();
    if !(1..=128).contains(&pins.len()) {
        return None;
    }
    pins.sort_by_key(|p| p["number"].as_u64());
    let layout = &d["header_layout"];
    let style = string(layout, "style");
    let (l, r) = (list(layout, "left"), list(layout, "right"));
    let mut positions = std::collections::BTreeMap::new();
    if !l.is_empty()
        && l.len() <= 128
        && r.len() == l.len()
        && matches!(style, "pico" | "dip" | "max" | "usb" | "mini")
    {
        for (side, seq) in [(-1., l), (1., r)] {
            for (i, v) in seq.iter().enumerate() {
                if let Some(n) = v.as_u64().filter(|&n| n > 0) {
                    positions.insert(n, (side, i));
                }
            }
        }
    }
    let headers = positions.len() == pins.len()
        && pins.iter().all(|p| {
            p["number"]
                .as_u64()
                .is_some_and(|n| positions.contains_key(&n))
        });
    let style = if headers { style } else { "" };
    let width = match style {
        "mini" | "pico" => 220.,
        "max" => 340.,
        "" => 180.,
        _ => 300.,
    };
    let n = pins.len();
    let rows = if headers { l.len() } else { n.div_ceil(2) };
    let height = 20. * (rows as f64 - 1.) + if headers { 36. } else { 28. };
    let pins = pins
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let (side, row) = if headers {
                positions[&p["number"].as_u64().unwrap()]
            } else if i < rows {
                (-1., i)
            } else {
                (1., n - 1 - i)
            };
            (
                p,
                (
                    side * (width / 2. + 10.),
                    (row as f64 - (rows / 2) as f64) * 20.,
                ),
            )
        })
        .collect();
    Some(Geometry {
        width,
        height: height.max(80.),
        center: if rows.is_multiple_of(2) { -10. } else { 0. },
        style,
        pins,
    })
}
/// Only identical contacts on the *same* board share a non-ground net. Qt
/// also treats the physical GND/AGND headers as circuit reference terminals.
pub(super) fn join_contacts(cs: &[Value], ns: &mut [Vec<isize>], count: usize) -> usize {
    if !cs.iter().any(|c| chip(c).is_some()) {
        return count;
    }
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Contact {
        Gpio(u64),
        Reset,
        FiveVolt,
    }
    let mut groups = Groups((0..=count).collect());
    for (c, pins) in cs.iter().zip(ns.iter()) {
        let Some(which) = chip(c) else { continue };
        let Some(g) = geometry(c) else { continue };
        let mut first = std::collections::BTreeMap::new();
        for ((spec, _), &n) in g.pins.iter().zip(pins) {
            // -1 is ground in NODALAB. Give it slot 0 in union-find.
            let index = (n + 1) as usize;
            let kind = string(spec, "kind");
            if matches!(kind, "ground" | "analog_ground") || matches!(name(spec), "GND" | "AGND") {
                groups.union(index, 0);
                continue;
            }
            let contact = if which != "RP2040" && kind == "reset" {
                Some(Contact::Reset)
            } else if which != "RP2040" && matches!(name(spec), "5V" | "ICSP 5V" | "IOREF") {
                Some(Contact::FiveVolt)
            } else {
                spec["gpio"].as_u64().map(Contact::Gpio)
            };
            if let Some(key) = contact {
                groups.union(index, *first.entry(key).or_insert(index));
            }
        }
    }
    let ground = groups.root(0);
    let mut compressed = std::collections::BTreeMap::new();
    for n in ns.iter_mut().flatten() {
        let root = groups.root((*n + 1) as usize);
        *n = if root == ground {
            -1
        } else {
            let next = compressed.len() as isize;
            *compressed.entry(root).or_insert(next)
        };
    }
    compressed.len()
}

#[test]
fn qt_header_anchor_fixture() {
    let mut cases = Vec::new();
    for k in TYPES {
        let c = make(&Value::Null, k, (0., 0.));
        let p = pins(&c);
        assert_eq!(p.len(), list(&c["external_definition"], "pins").len());
        assert!(!geometry(&c).unwrap().style.is_empty());
        assert!(p.iter().all(|(x, y)| x % 20. == 0. && y % 20. == 0.));
        cases.push(json!({"component":c,"positions":p}));
    }
    crate::tests::fixture("boards.json", json!(cases).to_string().as_bytes());
}

#[test]
fn connector_aliases_are_electrical_and_scoped_to_each_board() {
    let a = make(&Value::Null, "AVR_328P_STANDARD", (0., 0.));
    let b = make(&Value::Null, "AVR_328P_STANDARD", (800., 0.));
    let pico = make(&Value::Null, "RP2040", (1600., 0.));
    let sheet = json!({"components": [a,b,pico], "wires":[]});
    let check = |nets: &[Vec<isize>]| {
        for pin in &nets[..2] {
            assert_eq!(pin[27], pin[34], "D13 and ICSP SCK are one pin");
            assert_eq!(pin[12], pin[30], "A4 and SDA are one pin");
            assert_eq!(pin[2], pin[36], "RESET and ICSP RESET");
            assert_eq!(pin[1], pin[4], "IOREF and 5V");
            assert_eq!(pin[4], pin[33], "5V and ICSP 5V");
            assert_ne!(pin[3], pin[4], "3V3 must not short to 5V");
            assert_eq!(pin[5], -1);
            assert_eq!(pin[37], -1);
        }
        assert_ne!(nets[0][27], nets[1][27], "board-local GPIO");
        assert_ne!(nets[0][4], nets[1][4], "distinct board power rails");
        assert_eq!(nets[2][32], -1, "Pico AGND");
        assert_ne!(nets[2][38], nets[2][39], "VSYS is not shorted to VBUS");
    };
    let (_, wired) = extract(&sheet, true).unwrap();
    check(&wired);
    let mut explicit = sheet.clone();
    explicit.as_object_mut().unwrap().remove("wires");
    let mut n = 0..;
    let rows: Vec<Vec<usize>> = parts(&explicit)
        .iter()
        .map(|c| n.by_ref().take(pins(c).len()).collect())
        .collect();
    explicit["connections"] = json!(rows);
    check(&extract(&explicit, true).unwrap().1);
}
