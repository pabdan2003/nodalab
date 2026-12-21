//! Device-specific schematic editors. Keep these *drafts* separate from the
//! original document and preserve the same .csin fields consumed by Qt.
use super::*;

const TIMER: [(&str, &str); 8] = [
    ("timer.0", "1 GND"),
    ("timer.1", "2 TRIG"),
    ("timer.2", "3 OUT"),
    ("timer.3", "4 RESET"),
    ("timer.4", "5 CTRL"),
    ("timer.5", "6 THRESH"),
    ("timer.6", "7 DISCH"),
    ("timer.7", "8 VCC"),
];

fn volts(c: &Value) -> (f64, f64) {
    let p = value(c);
    let primary = if p > 0. { p } else { 120. };
    // Qt restores old .csin entries without xfmr_ratio with 2 (5 with a CT).
    let ratio = num(c, "xfmr_ratio", if kind(c) == "XFMR_CT" { 5. } else { 2. });
    (primary, primary / if ratio > 0. { ratio } else { 1. })
}
pub(super) fn draft_transformer(
    c: &mut Value,
    inputs: &BTreeMap<&'static str, String>,
) -> Result<(), String> {
    if !matches!(kind(c), "XFMR" | "XFMR_CT")
        || !inputs.contains_key("xfmr_primary") && !inputs.contains_key("xfmr_secondary")
    {
        return Ok(());
    }
    let (old_p, old_s) = volts(c);
    let get = |key: &str, default: f64| {
        let v = if let Some(s) = inputs.get(key) {
            parse_si(s).ok_or_else(|| format!("{key}: RMS inválido"))?
        } else {
            default
        };
        (1e-6..=1e9)
            .contains(&v)
            .then_some(v)
            .ok_or_else(|| format!("{key}: fuera de rango (1 µV … 1 GV)"))
    };
    let p = get("xfmr_primary", old_p)?;
    let s = get("xfmr_secondary", old_s)?;
    c["value"] = json!(p);
    c["xfmr_ratio"] = json!(p / s);
    Ok(())
}
pub(super) fn fixed_model(kind: &str) -> bool {
    let model = catalog::model(kind);
    model["diode"].is_array() || model["FIXED_REGULATORS"].is_array()
}

fn gate(k: &str) -> bool {
    matches!(k, "AND" | "OR" | "XOR" | "NAND" | "NOR" | "NOT")
}
fn extra_gates() -> &'static [String; 30] {
    static KEYS: std::sync::LazyLock<[String; 30]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| format!("gate.{i}")));
    &KEYS
}
pub(super) fn edit_terminal(c: &mut Value, key: &str, text: &str) -> bool {
    let (field, index, minlen) = if let Some(i) = key
        .strip_prefix("timer.")
        .and_then(|x| x.parse::<usize>().ok())
        .filter(|&i| i < 8 && kind(c) == "IC555")
    {
        ("timer_nodes", i, 8)
    } else if let Some(i) = key
        .strip_prefix("gate.")
        .and_then(|x| x.parse::<usize>().ok())
        .filter(|&i| i < 30 && gate(kind(c)))
    {
        ("dig_input_nodes", i, i + 1)
    } else {
        return false;
    };
    if !c[field].is_array() {
        c[field] = json!([]);
    }
    let a = c[field].as_array_mut().unwrap();
    if a.len() < minlen {
        a.resize(minlen, json!(""));
    }
    a[index] = json!(text);
    true
}
impl Panel {
    pub(super) fn component_fields<'a>(
        &'a self,
        a: &App,
        c: &Value,
        d: &Value,
        mut fields: Column<'a, Msg>,
    ) -> Column<'a, Msg> {
        let t = |en, es| a.tr(en, es);
        let k = kind(c);
        let id = self.id;
        match k {
            "XFMR" | "XFMR_CT" => {
                let (p, s) = volts(c);
                fields = fields
                    .push(self.input("xfmr_primary", t("Primary (V RMS)", "Primario (V RMS)"), p))
                    .push(self.input(
                        "xfmr_secondary",
                        t(
                            "Secondary, end to end (V RMS)",
                            "Secundario, entre extremos (V RMS)",
                        ),
                        s,
                    ));
                if k == "XFMR_CT" {
                    // Use the live secondary field, not the old turns ratio.
                    let half = self
                        .inputs
                        .get("xfmr_secondary")
                        .map(|v| parse_si(v))
                        .unwrap_or(Some(s))
                        .filter(|v| (1e-6..=1e9).contains(v))
                        .map(|v| format!("{} V", v / 2.))
                        .unwrap_or_else(|| "—".into());
                    fields = fields.push(row![
                        text(t("Each half (V RMS)", "Cada mitad (V RMS)"))
                            .size(12)
                            .width(176),
                        text(half).size(13)
                    ]);
                }
                fields = fields.push(self.input(
                    "xfmr_imax",
                    t(
                        "Maximum primary current (A)",
                        "Corriente máxima del primario (A)",
                    ),
                    num(c, "xfmr_imax", 1.),
                ));
            }
            "RELAY" => {
                fields = fields.push(self.input(
                    "relay_activation_voltage",
                    t("Activation voltage (V)", "Voltaje de activación (V)"),
                    num(c, "relay_activation_voltage", 3.),
                ))
            }
            "SPDT3" => {
                let options = ["ON 1", "OFF", "ON 2"];
                let sel = match value(d) as i32 {
                    -1 => options[0],
                    1 => options[2],
                    _ => options[1],
                };
                fields = fields.push(
                    row![
                        text(t("Position", "Posición")).size(12).width(176),
                        pick_list(options, Some(sel), move |p| {
                            Msg::Panel(
                                id,
                                Event::Set(
                                    "value",
                                    json!(match p {
                                        "ON 1" => -1,
                                        "ON 2" => 1,
                                        _ => 0,
                                    }),
                                ),
                            )
                        })
                        .style(ui::selector)
                        .text_size(12)
                        .width(Fill)
                    ]
                    .align_y(Center),
                );
            }
            k if logic::converter(k) => {
                fields = fields
                    .push(self.input(
                        "dig_bits_adc",
                        t("Resolution (bits)", "Resolución (bits)"),
                        num(c, "dig_bits_adc", 8.),
                    ))
                    .push(self.input("dig_vref", "Vref (V)", num(c, "dig_vref", 3.3)))
                    .push(self.input(
                        "dig_analog_node",
                        t("MNA analog node", "Nodo analógico MNA"),
                        string(c, "dig_analog_node"),
                    ))
                    .push(self.input(
                        "dig_clk",
                        t("Clock net (optional)", "Red de reloj (opcional)"),
                        string(c, "dig_clk"),
                    ));
                if k == "COMPARATOR" {
                    fields = fields
                        .push(self.input("node1", "Y", string(c, "node1")))
                        .push(self.input("node2", "IN+", string(c, "node2")))
                        .push(self.input("node3", "IN−", string(c, "node3")))
                        .push(
                            text(t(
                                "IN+ > IN−. Resolution and Vref apply to ADC/DAC only.",
                                "IN+ > IN−. Resolución y Vref solo se aplican a ADC/DAC.",
                            ))
                            .size(12),
                        );
                } else {
                    fields = fields
                        .push(self.input(
                            "node1",
                            t("Analog pin", "Pin analógico"),
                            string(c, "node1"),
                        ))
                        .push(self.input("node2", "D0", string(c, "node2")))
                        .push(
                            text(format!(
                                "{}   {}_D0 … {}_D{}",
                                t("Bit nets", "Redes de bits"),
                                name(d),
                                name(d),
                                (num(d, "dig_bits_adc", 8.) as usize).saturating_sub(1)
                            ))
                            .size(12),
                        );
                }
            }
            "IC555" => {
                for (i, (key, label)) in TIMER.into_iter().enumerate() {
                    fields = fields.push(self.input(
                        key,
                        label,
                        c["timer_nodes"][i].as_str().unwrap_or(""),
                    ));
                }
            }
            k if gate(k) => {
                fields = fields.push(self.input(
                    "node1",
                    t("Output (Y)", "Salida (Y)"),
                    string(c, "node1"),
                ));
                let inputs = pins(d).len().saturating_sub(1);
                for i in 0..inputs {
                    let (key, initial) = match i {
                        0 => ("node2", string(c, "node2")),
                        1 => ("node3", string(c, "node3")),
                        _ => (
                            extra_gates()[i - 2].as_str(),
                            c["dig_input_nodes"][i - 2].as_str().unwrap_or(""),
                        ),
                    };
                    fields = fields.push(self.input(
                        key,
                        format!("{} {}", t("Input", "Entrada"), i + 1),
                        initial,
                    ));
                }
            }
            "DFF" | "JKFF" | "TFF" | "SRFF" | "MUX2" => {
                let labels: &[&str] = match k {
                    "DFF" => &["Q", "D", "CLK"],
                    "TFF" => &["Q", "T", "CLK"],
                    "JKFF" => &["Q", "J", "K"],
                    "SRFF" => &["Q", "S", "R"],
                    _ => &["Y", "I0", "I1", "SEL"],
                };
                for (&key, &label) in ["node1", "node2", "node3", "node4"].iter().zip(labels) {
                    fields = fields.push(self.input(key, label, string(c, key)));
                }
            }
            _ => (),
        }
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn form(c: Value) -> (Value, Panel) {
        let s = json!({"components":[c],"wires":[]});
        let p = Panel::new(window::Id::unique(), 0, 0, &parts(&s)[0]);
        (s, p)
    }
    #[test]
    fn converter_draft_preserves_nodes_and_checks_ranges() {
        for k in ["ADC_BRIDGE", "DAC_BRIDGE", "COMPARATOR"] {
            let (s, mut p) = form(catalog::create(&Value::Null, k, (0., 0.)));
            p.inputs.extend([
                ("dig_analog_node", " IN ".into()),
                ("dig_bits_adc", "12".into()),
                ("dig_vref", "2500m".into()),
                ("dig_clk", "SCLK".into()),
            ]);
            let d = p.draft(&s).unwrap();
            assert_eq!(d["dig_bits_adc"], 12);
            assert_eq!(d["dig_vref"], 2.5);
            assert_eq!(d["dig_analog_node"], "IN");
            assert_eq!(d["dig_clk"], "SCLK");
            assert_eq!(parts(&s)[0]["dig_bits_adc"], 8);
            for (key, bad) in [
                ("dig_bits_adc", "0"),
                ("dig_bits_adc", "25"),
                ("dig_bits_adc", "3.1"),
                ("dig_vref", "0.09"),
                ("dig_vref", "101"),
            ] {
                let old = p.inputs.insert(key, bad.into()).unwrap();
                assert!(p.draft(&s).is_err());
                p.inputs.insert(key, old);
            }
        }
    }
    #[test]
    fn fixed_models_and_vac_editor_use_the_same_parameters_as_the_qt_reference() {
        for k in ["1N4148", "BAT54", "7805", "7912"] {
            assert!(fixed_model(k), "{k}");
        }
        for k in ["D", "R", "PT100", "LED", "VAC"] {
            assert!(!fixed_model(k), "{k}");
        }
        let (s, mut p) = form(json!({"name":"V1","type":"VAC","value":120.}));
        assert!(sim::rms_mode(&p.draft(&s).unwrap()));
        p.choices.insert("ac_mode", json!("peak"));
        assert!(!sim::rms_mode(&p.draft(&s).unwrap()));
        p.inputs.insert("phase_deg", "360".into());
        assert_eq!(p.draft(&s).unwrap()["phase_deg"], 360.);
        p.inputs.insert("phase_deg", "360.01".into());
        assert!(p.draft(&s).is_err());
    }

    #[test]
    fn transformer_two_or_three_wire_secondary_is_end_to_end_not_per_half() {
        for k in ["XFMR", "XFMR_CT"] {
            let (s, mut p) =
                form(json!({"name":"T1","type":k,"value":120.,"xfmr_ratio":5.,"vendor":"keep"}));
            p.inputs.insert("xfmr_secondary", "12".into());
            p.inputs.insert("xfmr_imax", "250m".into());
            let d = p.draft(&s).unwrap();
            assert_eq!(d["xfmr_ratio"], 10.);
            assert_eq!(volts(&d), (120., 12.));
            assert_eq!(d["xfmr_imax"], 0.25);
            assert_eq!(d["vendor"], "keep");
            assert_eq!(s["components"][0]["xfmr_ratio"], 5.); // Cancel leaves original intact
            p.inputs.remove("xfmr_secondary");
            p.inputs.insert("xfmr_primary", "240".into());
            assert_eq!(volts(&p.draft(&s).unwrap()), (240., 24.));
            p.inputs.insert("xfmr_secondary", "0".into());
            assert!(p.draft(&s).is_err());
        }
    }
    #[test]
    fn editable_555_names_are_resolved_by_the_rust_net_extractor() {
        let (mut s, mut p) =
            form(json!({"name":"U1","type":"IC555","x":0,"y":0,"timer_nodes":["0","","","RESET"]}));
        s["components"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"R1","type":"R","x":400,"node1":"OUT"}));
        p.inputs.insert("timer.2", " OUT ".into());
        p.inputs.insert("timer.7", "VCC".into());
        let d = p.draft(&s).unwrap();
        assert_eq!(
            d["timer_nodes"],
            json!(["0", "", "OUT", "RESET", "", "", "", "VCC"])
        );
        s["components"][0] = d;
        let (_, nets) = extract(&s, false).unwrap();
        assert_eq!(nets[0][2], nets[1][0]);
        assert_eq!(nets[0][0], -1);
    }
    #[test]
    fn gate_extra_names_and_relay_threshold_use_the_original_keys() {
        let (s, mut p) =
            form(json!({"name":"U","type":"AND","dig_inputs":4,"dig_input_nodes":["","D"]}));
        p.inputs.insert("node2", " A ".into());
        p.inputs.insert("gate.0", " C ".into());
        let d = p.draft(&s).unwrap();
        assert_eq!(d["node2"], "A");
        assert_eq!(d["dig_input_nodes"], json!(["C", "D"]));
        let (s, mut p) = form(json!({"name":"K","type":"RELAY","value":70.}));
        p.inputs.insert("relay_activation_voltage", "2.5".into());
        assert_eq!(p.draft(&s).unwrap()["relay_activation_voltage"], 2.5);
        p.inputs.insert("relay_activation_voltage", "-1".into());
        assert_eq!(p.draft(&s).unwrap()["relay_activation_voltage"], 0.);
    }
}
