use crate::document::*;
use serde_json::{Value, json};
type Part = (&'static str, &'static str, f64, &'static str);
pub const GROUPS: &[(&str, &[Part])] = &[
    (
        "FUENTES",
        &[
            ("GND", "Tierra", 1., ""),
            ("PORT", "Puerto", 0., ""),
            ("NET_LABEL_IN", "Etiqueta de entrada", 0., ""),
            ("NET_LABEL_OUT", "Etiqueta de salida", 0., ""),
            ("V", "Fuente CC", 5., "V"),
            ("VAC", "Fuente CA", 120., "V"),
            ("I", "Corriente", 0.001, "A"),
            ("FGEN", "Generador", 5., "V"),
        ],
    ),
    (
        "PASIVOS",
        &[
            ("R", "Resistencia", 1000., "Ω"),
            ("POT", "Potenciómetro", 10000., ""),
            ("C", "Condensador", 1e-6, "F"),
            ("L", "Inductor", 1e-3, "H"),
            ("Z", "Impedancia", 1., ""),
            ("XFMR", "Transformador", 120., "V"),
            ("SPST", "Interruptor", 1., ""),
            ("SPDT", "Conmutador", 1., ""),
        ],
    ),
    (
        "MEDICIÓN",
        &[
            ("MULTIMETER", "Multímetro", 0., ""),
            ("OSC", "Osciloscopio", 0., ""),
        ],
    ),
    (
        "SENSORES",
        &[
            ("LDR", "Fotoresistencia", 10., "lx"),
            ("NTC", "Termistor NTC", 25., "°C"),
            ("PTC", "Termistor PTC", 25., "°C"),
            ("PTC_SWITCH", "PTC conmutado", 25., "°C"),
            ("SHUNT", "Shunt", 25., "°C"),
            ("FSR", "Fuerza", 1., "N"),
            ("STRAIN", "Galgas", 0., "µε"),
        ],
    ),
    (
        "MISC",
        &[
            ("DPDT", "DPDT", 0., ""),
            ("SPDT3", "SPDT 3", 0., ""),
            ("RELAY", "Relay", 1., ""),
            ("TL082", "TL082", 1e5, "V/V"),
            ("LAMP", "Lamp", 3., "V"),
            ("KEYPAD4X4", "Teclado 4×4", 0., ""),
        ],
    ),
    (
        "DIGITAL",
        &[
            ("LOGIC_STATE", "Nivel lógico", 0., ""),
            ("CLK", "Reloj", 0., ""),
            ("AND", "AND", 1., ""),
            ("OR", "OR", 1., ""),
            ("XOR", "XOR", 1., ""),
            ("NOT", "NOT", 1., ""),
            ("NAND", "NAND", 1., ""),
            ("NOR", "NOR", 1., ""),
            ("ADC_BRIDGE", "Convertidor A/D", 1., ""),
            ("DAC_BRIDGE", "Convertidor D/A", 1., ""),
            ("COMPARATOR", "Comparador", 1., ""),
            ("MUX2", "Multiplexor", 1., ""),
            ("COUNTER", "Contador", 1., ""),
            ("DFF", "Biestable D", 1., ""),
            ("SRFF", "Biestable SR", 1., ""),
            ("TFF", "Biestable T", 1., ""),
            ("JKFF", "Biestable JK", 1., ""),
        ],
    ),
    (
        "ACTIVOS",
        &[
            ("D", "Diodo", 1e-14, "A"),
            ("LED", "LED", 0., "A"),
            ("BRIDGE", "Rectificador", 0.7, ""),
            ("BJT_NPN", "NPN", 100., "hFE"),
            ("BJT_PNP", "PNP", 100., "hFE"),
            ("NMOS", "NMOS", 1e-3, "A/V²"),
            ("PMOS", "PMOS", 1e-3, "A/V²"),
            ("OPAMP", "Operacional", 1e5, "V/V"),
            ("IC555", "Temporizador", 1., ""),
        ],
    ),
];
pub fn models() -> &'static serde_json::Map<String, Value> {
    static MODELS: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    MODELS.get_or_init(|| serde_json::from_str(include_str!("models.json")).unwrap())
}
pub fn model(k: &str) -> &'static Value {
    models().get(k).unwrap_or(&Value::Null)
}
pub fn symbol(k: &str) -> &str {
    match string(model(k), "symbol") {
        "" => k,
        "R" if crate::sensors::is_generic(k) => k,
        "C_ELECTROLYTIC" => "C",
        sym => sym,
    }
}
pub fn create(s: &Value, k: &str, p: Pt) -> Value {
    let model = model(k);
    let (v, unit) = GROUPS
        .iter()
        .flat_map(|g| g.1)
        .find(|item| item.0 == k)
        .map(|t| (t.2, t.3))
        .unwrap_or_else(|| (value(model), string(model, "unit")));
    let prefix = match k {
        _ if !model.is_null() => string(model, "reference"),
        "NET_LABEL_IN" | "NET_LABEL_OUT" => "NL",
        "PORT" => "P",
        "SUBCKT" => "X",
        "MULTIMETER" => "XMM",
        "KEYPAD4X4" => "KP",
        "OSC" => "XSC",
        "LOGIC_STATE" => "LS",
        "COUNTER" => "CNT",
        "MUX2" => "MUX",
        "IC555" => "U555",
        "TL082" => "U",
        _ => k,
    };
    let name = (1..)
        .map(|i| format!("{prefix}{i}"))
        .find(|n| !parts(s).iter().any(|c| name(c) == n))
        .unwrap();
    let mut c = json!({"type":k,"name":name,"x":p.0,"y":p.1,"angle":0,"value":v,"unit":unit,"node1":"","node2":"","node3":""});
    match k {
        "VAC" => {
            c["frequency"] = json!(60.);
            c["ac_mode"] = json!("rms");
        }
        "FGEN" => {
            c["frequency"] = json!(1000.);
            c["fgen_waveform"] = json!("sin");
            c["fgen_offset"] = json!(0.);
            c["fgen_duty"] = json!(0.5);
            c["ac_mode"] = json!("peak");
        }
        "PORT" => {
            c["port_name"] = json!("IN");
            c["port_dir"] = json!("in");
        }
        "NET_LABEL_IN" | "NET_LABEL_OUT" => c["sheet_label"] = json!("NET"),
        "ADC_BRIDGE" | "DAC_BRIDGE" | "COMPARATOR" => {
            c["dig_bits_adc"] = json!(8);
            c["dig_vref"] = json!(3.3);
            c["dig_analog_node"] = json!("");
            c["dig_clk"] = json!("");
        }
        "JKFF" => c["dig_clk"] = json!("CLK"),
        "COUNTER" => c["dig_bits"] = json!(1),
        "CLK" => {
            c["clk_running"] = json!(false);
            c["frequency"] = json!(60.);
        }
        "NOT" => c["dig_inputs"] = json!(1),
        "POT" => c["pot_wiper"] = json!(0.5),
        "KEYPAD4X4" => c["keypad_keys"] = json!(crate::keypad::LABELS),
        "LDR" => c["light_full_scale"] = json!(100.),
        "MULTIMETER" => {
            c["meter_quantity"] = json!("V");
            c["meter_coupling"] = json!("DC");
        }
        "LED" => c["led_color"] = json!("red"),
        "Z" => {
            c["z_real"] = json!(100.);
            c["z_mode"] = json!("rect");
        }
        "XFMR" => c["xfmr_ratio"] = json!(10.),
        "XFMR_CT" => c["xfmr_ratio"] = json!(5.),
        _ => (),
    };
    c
}

pub fn labels() -> &'static Value {
    static LABELS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    LABELS.get_or_init(|| serde_json::from_str(include_str!("labels.json")).unwrap())
}

/// Built-in picker rows use the same localized text and ordering as PyQt6.
/// Keep the visible label separate from the stable type used to place a part.
pub fn picker_items(category: &str, english: bool) -> Vec<(&'static str, &'static str)> {
    static PICKER: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    let picker = PICKER.get_or_init(|| serde_json::from_str(include_str!("picker.json")).unwrap());
    let mut items: Vec<_> = picker
        .iter()
        .filter(|(key, _)| category == "search" || *key == category)
        .flat_map(|(_, rows)| rows.as_array().unwrap())
        .filter_map(|row| {
            let kind = row[0].as_str().unwrap();
            let known = models().contains_key(kind)
                || GROUPS
                    .iter()
                    .any(|(_, parts)| parts.iter().any(|p| p.0 == kind));
            known.then(|| (row[if english { 1 } else { 2 }].as_str().unwrap(), kind))
        })
        .collect();
    if matches!(category, "digital" | "search") {
        for (id, en, es) in [
            (
                "ADC_BRIDGE",
                "ADC   Analog to digital",
                "ADC   Analógico a digital",
            ),
            (
                "DAC_BRIDGE",
                "DAC   Digital to analog",
                "DAC   Digital a analógico",
            ),
            ("COMPARATOR", "CMP   Comparator", "CMP   Comparador"),
        ] {
            if !items.iter().any(|item| item.1 == id) {
                items.push((if english { en } else { es }, id));
            }
        }
    }
    // The Rust preview already exposes schematic ports here; Qt keeps them in
    // its subcircuit tools. Leave that existing route available.
    if matches!(category, "ref" | "search") && !items.iter().any(|&(_, kind)| kind == "PORT") {
        items.push((
            if english {
                "⊞   Port"
            } else {
                "⊞   Puerto"
            },
            "PORT",
        ));
    }
    items
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    #[test]
    fn passive_picker_uses_qt_labels_symbols_and_stable_ids() {
        let rows = picker_items("passive", false);
        assert_eq!(
            rows,
            [
                ("━┤ZZZ├━   Resistencia", "R"),
                ("━┤Z⇗├━   Potenciómetro", "POT"),
                ("━┤  ├━   Capacitor", "C"),
                ("━┤+ )━   Capacitor electrolítico", "C_ELECTROLYTIC"),
                ("━┤  ├━   Capacitor cerámico", "C_CERAMIC"),
                ("━⌒⌒⌒━   Inductor", "L"),
                ("━┤▭├━   Impedancia", "Z"),
                ("⌇⌇   Transformador", "XFMR"),
                ("⌇⌇   Transformador con toma central", "XFMR_CT"),
            ]
        );
        let rows = picker_items("passive", true);
        assert_eq!(rows[3].0, "━┤+ )━   Electrolytic capacitor");
        assert_eq!(rows[4].0, "━┤  ├━   Ceramic capacitor");
        assert_eq!(rows[8].0, "⌇⌇   Center-tapped transformer");
        // Renaming the options must not change the on-disk types or values.
        for (slot, nominal, pin_count) in [(3, 2200e-6, 2), (4, 100e-9, 2), (8, 120., 5)] {
            let (_, kind_id) = rows[slot];
            let part = create(&empty(), kind_id, (0., 0.));
            assert_eq!(kind(&part), kind_id);
            assert_eq!(value(&part), nominal);
            assert_eq!(pins(&part).len(), pin_count);
        }
    }

    #[test]
    fn picker_metadata_remains_searchable_without_showing_raw_ids() {
        let (label, kind) = picker_items("passive", false)[4];
        assert!(!label.contains(kind));
        let matches = |q| crate::ui::picker_matches(q, label, kind);
        assert!(matches("C_CERAMIC"));
        assert!(matches("0805 cerámico"));
        assert!(matches("Cerámico CAPACITOR"));
        assert!(!matches("electrolítico 0805"));
        let (label, kind) = picker_items("semi", true)
            .into_iter()
            .find(|&(_, kind)| kind == "1N4733A")
            .unwrap();
        assert!(crate::ui::picker_matches("5.1 Zener", label, kind));
    }

    #[test]
    fn picker_snapshot_keeps_every_previously_placeable_type() {
        use std::collections::HashSet;
        let previous: HashSet<_> = GROUPS
            .iter()
            .flat_map(|(_, parts)| parts.iter().map(|p| p.0))
            .chain(models().keys().map(String::as_str))
            .collect();
        let rows = picker_items("search", true);
        let current: HashSet<_> = rows.iter().map(|&(_, kind)| kind).collect();
        assert_eq!(current, previous);
        assert_eq!(rows.len(), current.len(), "each type appears once");
    }
}
