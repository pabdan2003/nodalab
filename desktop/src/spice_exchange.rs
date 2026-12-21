//! SPICE exchange for the active schematic; the separate simulation is never run implicitly.
use super::*;
use nodalab_engine::desktop_spice::{Deck, assignments};
use std::collections::{HashMap, HashSet};
mod models;
use models::Models;

type Exchange = (Vec<Value>, Vec<String>);

fn fields(line: &str) -> Vec<&str> {
    let (mut start, mut depth, mut quoted) = (0, 0u16, false);
    let mut out = Vec::new();
    for (i, ch) in line.char_indices() {
        match ch {
            '\'' => quoted = !quoted,
            '{' if !quoted => depth = depth.saturating_add(1),
            '}' if !quoted => depth = depth.saturating_sub(1),
            _ if ch.is_whitespace() && !quoted && depth == 0 => {
                if start < i {
                    out.push(&line[start..i]);
                }
                start = i + ch.len_utf8();
            }
            _ => {}
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}
fn node(raw: &str) -> String {
    if raw.eq_ignore_ascii_case("gnd") {
        "0".into()
    } else {
        raw.to_ascii_uppercase()
    }
}
fn component(
    deck: &mut Deck,
    f: &[&str],
    models: &Models,
    warnings: &mut Vec<String>,
) -> Result<Value, String> {
    let [id, first, second, rest @ ..] = f else {
        return Err("Missing terminals".into());
    };
    let mut labels = vec![node(first), node(second)];
    let field = |i| rest.get(i).copied().ok_or("Missing value or model");
    let upper = id.to_ascii_uppercase();
    let mut model = None;
    let mut phase = 0.;
    let mut bias = 0.;
    let dc_source = |deck: &mut Deck| match rest {
        [value] => deck.number(value),
        [dc, value] if dc.eq_ignore_ascii_case("dc") => deck.number(value),
        _ => Err("Only a DC value is supported for this source".into()),
    };
    let (kind, val) = match upper.as_bytes()[0] {
        passive @ (b'R' | b'C' | b'L') => {
            if rest.len() != 1 {
                return Err("Expected a single R, C or L value".into());
            }
            let value = deck.number(field(0)?)?;
            if value <= 0. {
                return Err("R, C and L values must be positive".into());
            }
            (
                match passive {
                    b'R' => "R",
                    b'C' => "C",
                    _ => "L",
                },
                value,
            )
        }
        b'I' => ("I", dc_source(deck)?),
        b'V' => {
            labels.swap(0, 1); // NODALAB uses negative, positive.
            if let Some(ac) = rest.iter().position(|s| s.eq_ignore_ascii_case("ac")) {
                bias = match &rest[..ac] {
                    [] => 0.,
                    [value] => deck.number(value)?,
                    [dc, value] if dc.eq_ignore_ascii_case("dc") => deck.number(value)?,
                    _ => return Err("Unsupported voltage-source bias or waveform".into()),
                };
                let magnitude = match &rest[ac + 1..] {
                    [value] => deck.number(value)?,
                    [value, angle] => {
                        phase = deck.number(angle)?;
                        deck.number(value)?
                    }
                    _ => return Err("Expected AC amplitude and optional phase".into()),
                };
                if magnitude < 0. {
                    return Err("AC amplitude must be nonnegative".into());
                }
                ("VAC", magnitude)
            } else {
                ("V", dc_source(deck)?)
            }
        }
        b'D' => {
            if rest.len() != 1 {
                return Err("Expected a diode model without instance options".into());
            }
            let key = field(0)?.to_ascii_uppercase();
            let ident = key.strip_prefix("D_NODALAB_").unwrap_or(&key);
            if let Some(entry) = models.diodes.get(&key) {
                let n = num(entry, "n", 1.);
                let rs = num(entry, "rs", 0.);
                let is = num(entry, "is", 1e-14);
                if n <= 0. || rs < 0. || is <= 0. {
                    return Err(format!("Invalid diode model {key}"));
                }
                model = Some(("spice_diode_model", json!({"name":key, "n":n, "rs":rs})));
                ("D", is)
            } else if catalog::model(ident)["diode"].is_array() {
                (
                    catalog::models().get_key_value(ident).unwrap().0.as_str(),
                    value(catalog::model(ident)),
                )
            } else {
                if key != "D_NODALAB" {
                    warnings.push(format!(
                        "{id}: unknown diode model {key}; using a generic diode"
                    ));
                }
                ("D", 0.)
            }
        }
        b'Q' | b'M' => {
            let mosfet = upper.starts_with('M');
            let source = field(0)?;
            if mosfet && !source.eq_ignore_ascii_case(field(1)?) {
                return Err("MOS bulk must connect to source".into());
            }
            let key_at = if mosfet { 2 } else { 1 };
            let key = field(key_at)?.to_ascii_uppercase();
            let Some(mut definition) = models.transistors.get(&key).cloned() else {
                return Err(format!("Unknown transistor model {key}"));
            };
            let kind = match string(&definition, "kind") {
                "NMOS" if mosfet => "NMOS",
                "PMOS" if mosfet => "PMOS",
                "NPN" if !mosfet => "BJT_NPN",
                "PNP" if !mosfet => "BJT_PNP",
                _ => return Err(format!("Incorrect family for model {key}")),
            };
            labels = vec![node(first), node(source), node(second)];
            if mosfet {
                let geometry = rest[key_at + 1..].join(" ");
                let (prefix, arguments) = assignments(&geometry, false)?;
                if !prefix.is_empty() {
                    return Err("Invalid MOS geometry".into());
                }
                for (parameter, expression) in arguments {
                    if !matches!(parameter.as_str(), "w" | "l") {
                        return Err(format!("Unsupported MOS instance parameter {parameter}"));
                    }
                    definition[&parameter] = json!(deck.number(&expression)?);
                }
                let w = num(&definition, "w", 100e-6);
                let l = num(&definition, "l", 100e-6);
                if w <= 0. || l <= 0. {
                    return Err("Invalid MOS geometry".into());
                }
                definition["w"] = json!(w);
                definition["l"] = json!(l);
            } else if rest.len() > key_at + 1 {
                return Err("Unsupported BJT instance parameters".into());
            }
            let val = if mosfet {
                num(&definition, "kp", 2e-5) * num(&definition, "w", 1.) / num(&definition, "l", 1.)
            } else {
                num(&definition, "bf", 100.)
            };
            if !(val.is_finite() && val > 0.) {
                return Err("Invalid transistor gain".into());
            }
            model = Some(("spice_transistor_model", definition));
            (kind, val)
        }
        _ => return Err("Unsupported statement ignored".into()),
    };
    let mut result = catalog::create(&Value::Null, kind, (0., 0.));
    result["name"] = json!(id);
    result["value"] = json!(val);
    for (index, label) in labels.into_iter().enumerate() {
        result[format!("node{}", index + 1)] = json!(label);
    }
    if kind == "VAC" {
        result["phase_deg"] = json!(phase);
        result["spice_dc_bias"] = json!(bias);
    }
    if let Some((key, model)) = model {
        result[key] = model;
    }
    Ok(result)
}
#[cfg(test)]
fn import(text: &str, path: Option<&Path>) -> Result<Exchange, String> {
    import_deck(Deck::read(text, path)?)
}
fn import_deck(mut deck: Deck) -> Result<Exchange, String> {
    let lines = std::mem::take(&mut deck.lines);
    let mut imported = Vec::new();
    let mut warnings = std::mem::take(&mut deck.warnings);
    let models = Models::load(&mut deck, &lines, &mut warnings);

    let mut seen = HashSet::new();
    let mut root_statement = false;
    for (location, line) in lines {
        if line.starts_with('.') {
            let directive = line
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(directive.as_str(), ".if" | ".elseif" | ".else" | ".endif") {
                return Err(format!(
                    "{location}: conditional SPICE statements are not supported"
                ));
            }
            if !matches!(
                directive.as_str(),
                ".model" | ".param" | ".op" | ".ac" | ".tran" | ".dc"
            ) {
                warnings.push(format!("{location}: ignored SPICE directive {directive}"));
            }
            continue;
        }
        let tokens = fields(&line);
        if !root_statement && location.starts_with("Line ") {
            root_statement = true;
            if tokens.len() < 3
                || !b"RCLVIDQM".contains(&tokens[0].as_bytes()[0].to_ascii_uppercase())
            {
                continue; // Many SPICE decks begin with a title after comments.
            }
        }
        match component(&mut deck, &tokens, &models, &mut warnings) {
            Ok(part) if seen.insert(name(&part).to_ascii_uppercase()) => {
                if imported.len() >= 1000 {
                    return Err("SPICE deck exceeds the schematic limit of 1000 symbols".into());
                }
                imported.push(part);
            }
            Ok(part) => warnings.push(format!("{location}: duplicate reference {}", name(&part))),
            Err(msg) => warnings.push(format!("{location}: {msg}")),
        }
    }
    if imported.is_empty() {
        return Err(format!(
            "No supported SPICE components. {}",
            warnings.first().map(String::as_str).unwrap_or_default()
        ));
    }
    let floor = imported.len().isqrt().max(1);
    let columns = floor + usize::from(floor * floor < imported.len());
    for (index, part) in imported.iter_mut().enumerate() {
        part["x"] = json!(140. * (index % columns) as f64);
        part["y"] = json!(100. * (index / columns) as f64);
    }
    Ok((imported, warnings))
}
fn export(sheet: &Value) -> Result<(String, Vec<String>), String> {
    let (_, nets) = extract(sheet, false)?;
    let mut aliases: HashMap<isize, String> = HashMap::new();
    let mut names = HashSet::from(["0".to_owned(), "GND".to_owned()]);
    let mut warnings = Vec::new();
    let mut ids = HashSet::new();
    // SPICE names are case-insensitive. The schematic graph is authoritative
    // even when two independent nets happen to have names differing only by case.
    for (part, pins) in parts(sheet).iter().zip(&nets) {
        for (index, &pin) in pins.iter().enumerate() {
            let raw = if matches!(kind(part), "NET_LABEL_IN" | "NET_LABEL_OUT") {
                string(part, "sheet_label")
            } else {
                string(part, &format!("node{}", index + 1))
            }
            .trim();
            if pin < 0
                || aliases.contains_key(&pin)
                || raw.is_empty()
                || !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                continue;
            }
            let mut alias = raw.to_owned();
            let renamed = names.contains(&alias.to_ascii_uppercase());
            while !names.insert(alias.to_ascii_uppercase()) {
                alias.push('_');
            }
            if renamed {
                warnings.push(format!(
                    "Net {raw} renamed to {alias} to keep separate nets separate in SPICE"
                ));
            }
            aliases.insert(pin, alias);
        }
    }
    let terminal = |pin| {
        if pin == -1 {
            return "0".to_owned();
        }
        if let Some(label) = aliases.get(&pin) {
            return label.to_owned();
        }
        let mut unique = format!("NODALAB_{pin}");
        while names.contains(&unique.to_ascii_uppercase()) {
            unique.push('_');
        }
        unique
    };
    let mut lines = vec!["* NODALAB netlist".into()];
    let mut model_lines = Vec::new();
    for (part, pins) in parts(sheet).iter().zip(&nets) {
        let k = kind(part);
        let label = name(part);
        if matches!(
            k,
            "GND" | "NODE" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "PORT"
        ) || (k == "SUBCKT" && sheet.get("connections").is_some())
        {
            continue;
        }
        let symbol = catalog::symbol(k);
        let mut model_statement = None;
        let mut val = value(part);
        let mut order = vec![0, 1];
        let body = if let Some(ohms) = sensors::ohms(part, val) {
            let unit = string(catalog::model(k), "unit");
            let label = label.replace(char::is_control, " ");
            lines.push(format!("* {label}: {val} {unit}; equivalent resistance"));
            if !string(&part["sensor_drive"], "mode").is_empty() {
                warnings.push(format!(
                    "{label}: exported at configured sensor setting only"
                ));
            }
            val = ohms;
            ('R', format!("{val:e}"))
        } else if matches!(k, "V" | "VAC") {
            order.swap(0, 1);
            let value = if k == "VAC" {
                let ac = if sim::rms_mode(part) {
                    val
                } else {
                    val / std::f64::consts::SQRT_2
                };
                format!(
                    "DC {:e} AC {ac:e} {:e}",
                    num(part, "fgen_offset", num(part, "spice_dc_bias", 0.)),
                    num(part, "phase_deg", 0.)
                )
            } else {
                format!("{val:e}")
            };
            ('V', value)
        } else if matches!(symbol, "R" | "C" | "L" | "I") {
            (symbol.as_bytes()[0] as char, format!("{val:e}"))
        } else if matches!(symbol, "D" | "LED") || catalog::model(k)["diode"].is_array() {
            let model = if catalog::model(k)["diode"].is_array() {
                format!("D_NODALAB_{k}")
            } else {
                format!("DIMP{}", model_lines.len() + 1)
            };
            let custom = &part["spice_diode_model"];
            let stock = &catalog::model(k)["diode"];
            let sw =
                |index: usize, default| stock.get(index).and_then(Value::as_f64).unwrap_or(default);
            let is = if custom.is_object() {
                val
            } else {
                sw(0, if k == "D" && val > 0. { val } else { 1e-14 })
            };
            let mut fields = format!(
                "IS={is:e} N={:e} RS={:e}",
                num(custom, "n", sw(1, 1.)),
                num(custom, "rs", sw(2, 0.))
            );
            let (v, i) = (sw(3, 0.), sw(4, 0.));
            if v > 0. && i > 0. {
                fields.push_str(&format!(" BV={:e} IBV={i:e}", v - i * sw(2, 0.)));
                warnings.push(format!(
                    "{label}: Zener export approximates measured breakdown"
                ));
            }
            if k == "LED" {
                warnings.push(format!(
                    "{label}: exported as a basic diode; LED color behavior is omitted"
                ));
            }
            model_statement = Some(format!(".model {model} D({fields})"));
            ('D', model)
        } else if part["spice_transistor_model"].is_object() {
            let Some((family, args, w, l)) = models::export_transistor(part) else {
                warnings.push(format!("{label}: invalid saved transistor model"));
                continue;
            };
            let mos = matches!(family, "NMOS" | "PMOS");
            let model = format!("NODALAB_T{}", model_lines.len() + 1);
            order = if mos { vec![0, 2, 1, 1] } else { vec![0, 2, 1] };
            model_statement = Some(format!(".model {model} {family}({})", args.join(" ")));
            if mos {
                ('M', format!("{model} W={w:e} L={l:e}"))
            } else {
                ('Q', model)
            }
        } else {
            warnings.push(format!("{label}: {k} is not exportable to basic SPICE"));
            continue;
        };
        let clean = label
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let mut ident = if clean.to_ascii_uppercase().starts_with(body.0) {
            clean
        } else {
            format!("{}{clean}", body.0)
        };
        if ident.len() == 1 {
            ident.push('1');
        }
        while !ids.insert(ident.to_ascii_uppercase()) {
            ident.push('_');
        }
        let nodes = order
            .iter()
            .filter_map(|&pin| pins.get(pin).copied().map(terminal))
            .collect::<Vec<_>>();
        if nodes.len() != order.len() {
            warnings.push(format!("{label}: missing a terminal"));
            continue;
        }
        lines.push(format!("{ident} {} {}", nodes.join(" "), body.1));
        if let Some(model) = model_statement
            && !model_lines.contains(&model)
        {
            model_lines.push(model);
        }
    }
    if ids.is_empty() {
        return Err(format!(
            "No supported SPICE components to export. {}",
            warnings.first().map(String::as_str).unwrap_or_default()
        ));
    }
    lines.extend(model_lines);
    lines.extend([".op".into(), ".end".into(), String::new()]);
    Ok((lines.join("\n"), warnings))
}
impl App {
    pub fn spice_exchange(&mut self, importing: bool) -> Result<(), String> {
        if importing {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("SPICE", &["cir", "net", "sp"])
                .pick_file()
            else {
                return Ok(());
            };
            let replaces =
                !crate::parts(self.sheet()).is_empty() || !wires(self.sheet()).is_empty();
            let prompt = if replaces {
                self.tr(
                    "Replace the active sheet with the imported netlist?",
                    "¿Reemplazar la hoja activa con el netlist importado?",
                )
            } else {
                self.tr(
                    "Import this incomplete SPICE netlist?",
                    "¿Importar este netlist SPICE incompleto?",
                )
            };
            let label = self.tr("Warnings", "Advertencias");
            let choose_title = self.tr(
                "Select the SPICE library folder",
                "Seleccionar carpeta de biblioteca SPICE",
            );
            let explain = self.tr(
                "This netlist references a file outside its folder. Select its library folder for this import only? NODALAB will read referenced files, not search the folder.",
                "Este netlist hace referencia a un archivo fuera de su carpeta. ¿Elegir la carpeta de esa biblioteca solo para esta importación? NODALAB leerá los archivos referenciados, sin buscar en la carpeta.",
            );
            let choose_library = |reason: &str| {
                let detail: String = reason
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(450)
                    .collect();
                let agreed = rfd::MessageDialog::new()
                    .set_title(choose_title)
                    .set_description(format!("{explain}\n\n{detail}"))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
                if !agreed {
                    return None;
                }
                rfd::FileDialog::new().set_title(choose_title).pick_folder()
            };
            let Some(warnings) = self.import_spice_path(&path, choose_library, |warnings| {
                let description = if warnings.is_empty() {
                    prompt.to_owned()
                } else {
                    format!(
                        "{prompt}\n\n{label} ({}):\n{}",
                        warnings.len(),
                        warnings
                            .iter()
                            .take(8)
                            .map(|w| w.chars().take(200).collect::<String>())
                            .collect::<Vec<_>>()
                            .join("\n")
                    )
                };
                rfd::MessageDialog::new()
                    .set_title("NODALAB")
                    .set_description(description)
                    .set_level(if warnings.is_empty() {
                        rfd::MessageLevel::Info
                    } else {
                        rfd::MessageLevel::Warning
                    })
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes
            })?
            else {
                return Ok(());
            };
            let caption = self.tr(
                "SPICE netlist imported into active sheet",
                "Netlist SPICE importado a la hoja activa",
            );
            if warnings.is_empty() {
                self.notice(caption);
            } else {
                self.notice(format!("{caption} · {} {}", warnings.len(), label));
            }
        } else {
            let Some(mut path) = rfd::FileDialog::new()
                .add_filter("SPICE", &["cir", "net", "sp"])
                .set_file_name("schematic.cir")
                .save_file()
            else {
                return Ok(());
            };
            if path.extension().is_none() {
                path.set_extension("cir");
                if path.exists() {
                    return Err(self
                        .tr(
                            "Choose a destination that does not exist",
                            "Elige un destino que no exista",
                        )
                        .into());
                }
            }
            let warnings = self.export_spice_path(&path)?;
            let caption = self.tr("SPICE netlist exported", "Netlist SPICE exportado");
            self.spice_notice(caption, warnings);
        }
        Ok(())
    }
    fn import_spice_path(
        &mut self,
        path: &Path,
        choose_library: impl FnOnce(&str) -> Option<PathBuf>,
        confirm: impl FnOnce(&[String]) -> bool,
    ) -> Result<Option<Vec<String>>, String> {
        let deck = match Deck::open_scoped(path, None) {
            Ok(deck) => deck,
            Err(error) if error.needs_library_root() => {
                let Some(folder) = choose_library(&error.to_string()) else {
                    return Ok(None);
                };
                Deck::open_scoped(path, Some(&folder)).map_err(|error| error.to_string())?
            }
            Err(error) => return Err(error.to_string()),
        };
        let (parts, warnings) = import_deck(deck)?;
        if (!crate::parts(self.sheet()).is_empty()
            || !wires(self.sheet()).is_empty()
            || !warnings.is_empty())
            && !confirm(&warnings)
        {
            return Ok(None);
        }
        self.checkpoint();
        self.edit()["components"] = json!(parts);
        self.edit()["wires"] = json!([]);
        self.edit().as_object_mut().unwrap().remove("connections");
        self.paused = true;
        self.reset();
        Ok(Some(warnings))
    }

    fn export_spice_path(&self, path: &Path) -> Result<Vec<String>, String> {
        // Export the active sheet and its instantiated blocks, not content
        // from other tabs that happens to share a project label.
        let expanded = project::prepare(self.sheet(), 0)?;
        let (data, warnings) = export(expanded.as_ref())?;
        atomic_write(path, data.as_bytes())?;
        Ok(warnings)
    }

    fn spice_notice(&mut self, caption: &str, warnings: Vec<String>) {
        self.notice(caption);
        if !warnings.is_empty() {
            let total = warnings.len();
            let detail = warnings.into_iter().take(8).collect::<Vec<_>>().join("\n");
            rfd::MessageDialog::new()
                .set_title(caption)
                .set_description(format!(
                    "{total} · {}\n\n{detail}",
                    self.tr("Warnings", "Advertencias")
                ))
                .set_level(rfd::MessageLevel::Warning)
                .show();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exchange_preserves_dc_voltage_order_and_spice_meg_and_milli() {
        let (parts, warnings) = import("* test\n.param RVAL=2meg\nV1 pos GND DC 10\nR1 POS out {RVAL/2}\nR2 out 0 1meg\nC1 out 0 1m\n.end\n",None).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(parts[0]["node1"], "0");
        assert_eq!(parts[0]["node2"], "POS");
        assert_eq!(value(&parts[1]), 1e6);
        assert_eq!(value(&parts[3]), 1e-3);
        let sheet = json!({"components":parts,"wires":[]});
        let r = sim::run(&sheet, Analysis::Dc).unwrap();
        assert!((r.rows[0][2].volts[0] - 5.).abs() < 0.001);
        let (out, w) = export(&sheet).unwrap();
        assert!(w.is_empty());
        assert_eq!(parts, import(&out, None).unwrap().0);
    }
    #[test]
    fn export_preserves_prefixed_diode_references() {
        let deck = "Diodes\n.model Db D\nD1 a 0 Db\nDD1 b 0 Db\nd2 c 0 Db\nD4 d 0 Db\n.end\n";
        let (mut parts, _) = import(deck, None).unwrap();
        parts[3]["name"] = json!("LED1");
        let (out, warnings) = export(&json!({"components":parts,"wires":[]})).unwrap();
        let names: Vec<_> = out
            .lines()
            .filter(|line| line.starts_with(['D', 'd']))
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert_eq!(names, ["D1", "DD1", "d2", "DLED1"]);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn spice_accepts_bare_and_default_diode_models_like_qt() {
        let deck = "* bare models\n.model Db D IS=2n N=1.8 RS=4\n.model Ddefault D\nD1 a 0 Db\nD2 b 0 Ddefault\n.end\n";
        let (parts, warnings) = import(deck, None).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            parts[0]["spice_diode_model"],
            json!({"name":"DB","n":1.8,"rs":4.})
        );
        assert_eq!(
            parts[1]["spice_diode_model"],
            json!({"name":"DDEFAULT","n":1.,"rs":0.})
        );
        assert!((value(&parts[0]) - 2e-9).abs() < 1e-22);
        assert_eq!(value(&parts[1]), 1e-14);
        let sheet = json!({"components":parts,"wires":[]});
        let (normalized, warnings) = export(&sheet).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (restored, warnings) = import(&normalized, None).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        for (before, after) in parts.iter().zip(&restored) {
            for k in ["name", "type", "node1", "node2", "value"] {
                assert_eq!(before[k], after[k], "{k}");
            }
            for k in ["n", "rs"] {
                assert_eq!(
                    before["spice_diode_model"][k], after["spice_diode_model"][k],
                    "{k}"
                );
            }
        }
    }

    #[test]
    fn reports_unsupported_direct_statements_and_preserves_diode_parameters() {
        let (parts, warnings) = import(
            "* test\n.model Dfoo D(IS=1e-12 N=1.3 RS=3)\nD1 a 0 Dfoo\nB1 y 0 V=3\n.end\n",
            None,
        )
        .unwrap();
        assert_eq!(parts[0]["spice_diode_model"]["n"], 1.3);
        assert_eq!(parts[0]["spice_diode_model"]["rs"], 3.);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Unsupported statement"));
    }
}

#[test]
fn included_rc_section_matches_analytic_bode_response() {
    use sim::sweep::{Request, nodes};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("main.cir");
    std::fs::write(
        dir.path().join("filter.lib"),
        ".lib pass\nR1 IN OUT 1k\n.endl pass\n.lib other\nR2 IN OUT 1k\n.endl other\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("load.inc"), "C1 OUT 0 159.154943n\n").unwrap();
    let deck = "* filter\nV1 IN 0 AC 1\n.lib filter.lib pass\n.include \"load.inc\"\n.end\n";
    let (parts, warnings) = import(deck, Some(&root)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(parts.len(), 3);
    let sheet = json!({"components":parts,"wires":[]});
    let out = nodes(&sheet).unwrap()["OUT"];
    let response = Request {
        ac: true,
        source: 0,
        out,
        reference: None,
        start: 10.,
        stop: 100000.,
        count: 101,
        log: true,
        kelvin: Some(300.),
        resistor: None,
        load: None,
    }
    .solve(sheet, &std::sync::atomic::AtomicBool::new(false))
    .unwrap();
    for row in response.points {
        let ratio = row[0] / 1000.;
        assert!(
            (row[1] + 10. * (1. + ratio * ratio).log10()).abs() < 1e-4,
            "{row:?}"
        );
        assert!((row[2] + ratio.atan().to_degrees()).abs() < 1e-4, "{row:?}");
    }
}

#[cfg(test)]
mod portability_tests;
