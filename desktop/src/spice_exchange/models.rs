//! Model fields shared in spirit with the Qt exchange. Keep unsupported
//! fields out of the saved simulation model without discarding known data.
use super::*;
use nodalab_engine::desktop_spice::assignments;

const BJT: &[(&str, f64)] = &[
    ("is", 1e-16),
    ("bf", 100.),
    ("br", 1.),
    ("nf", 1.),
    ("nr", 1.),
    ("vaf", 0.),
    ("kf", 0.),
    ("af", 1.),
    ("cje", 0.),
    ("cjc", 0.),
    ("vje", 0.75),
    ("vjc", 0.75),
    ("mje", 0.33),
    ("mjc", 0.33),
    ("fc", 0.5),
    ("tf", 0.),
];
const MOS: &[(&str, f64)] = &[
    ("vto", 0.),
    ("kp", 2e-5),
    ("lambda", 0.),
    ("kf", 0.),
    ("af", 1.),
    ("tox", 1e-7),
    ("cgso", 0.),
    ("cgdo", 0.),
    ("cgbo", 0.),
    ("cbd", 0.),
    ("pb", 0.8),
    ("mj", 0.5),
    ("fc", 0.5),
    ("level", 1.),
    ("theta", 0.),
    ("vmax", 0.),
    ("u0", 600.),
];
const DIODE: &[(&str, f64)] = &[("is", 1e-14), ("n", 1.), ("rs", 0.)];

fn defaults(family: &str) -> Option<&'static [(&'static str, f64)]> {
    match family {
        "D" => Some(DIODE),
        "NPN" | "PNP" => Some(BJT),
        "NMOS" | "PMOS" => Some(MOS),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Models {
    pub diodes: HashMap<String, Value>,
    pub transistors: HashMap<String, Value>,
}
impl Models {
    pub fn load(deck: &mut Deck, lines: &[(String, String)], warnings: &mut Vec<String>) -> Self {
        let mut loaded = Self::default();
        for (location, line) in lines {
            let Some((directive, declaration)) = line.trim().split_once(char::is_whitespace) else {
                continue;
            };
            if !directive.eq_ignore_ascii_case(".model") {
                continue;
            }
            let Some((label, decl)) = declaration.trim_start().split_once(char::is_whitespace)
            else {
                warnings.push(format!("{location}: missing device model family"));
                continue;
            };
            let name = label.to_ascii_uppercase();
            let declaration = decl.trim();
            let k = declaration
                .find(|c: char| c == '(' || c.is_whitespace())
                .unwrap_or(declaration.len());
            let family = declaration[..k].to_ascii_uppercase();
            if family == "D"
                && name
                    .strip_prefix("D_NODALAB_")
                    .is_some_and(|part| catalog::model(part)["diode"].is_array())
            {
                // Reserved catalog model names keep NODALAB's exact behavior.
                continue;
            }
            match read(deck, &name, &family, declaration[k..].trim()) {
                Ok((model, details)) => {
                    for reason in details {
                        warnings.push(format!("{location}: {name}: {reason}"));
                    }
                    let map = if family == "D" {
                        &mut loaded.diodes
                    } else {
                        &mut loaded.transistors
                    };
                    if map.insert(name.clone(), model).is_some() {
                        warnings.push(format!(
                            "{location}: duplicate device model {name}; using the last definition"
                        ));
                    }
                }
                Err(reason) => warnings.push(format!("{location}: {name}: {reason}")),
            }
        }
        loaded
    }
}

fn read(
    deck: &mut Deck,
    name: &str,
    family: &str,
    body: &str,
) -> Result<(Value, Vec<String>), String> {
    let wanted = defaults(family).ok_or_else(|| format!("unsupported model family {family}"))?;
    let body = if let Some(inner) = body.strip_prefix('(') {
        inner.strip_suffix(')').ok_or("unclosed device model")?
    } else {
        body
    };
    let (prefix, fields) = assignments(body, true)?;
    if !prefix.is_empty() {
        return Err("invalid device model parameter list".into());
    }
    let mut model = json!({"name":name, "kind":family});
    for &(key, value) in wanted {
        model[key] = json!(value);
    }
    let mut unknown = Vec::new();
    for (key, expression) in fields {
        if !wanted.iter().any(|(k, _)| k == &key) {
            if matches!(family, "NPN" | "PNP") && key == "level" {
                if deck.number(&expression)? != 1. {
                    return Err("only BJT model level 1 is supported".into());
                }
            } else {
                unknown.push(key.to_ascii_uppercase());
            }
            continue;
        }
        let value = deck.number(&expression)?;
        match key.as_str() {
            "level" if !matches!(value, 1. | 3.) => {
                return Err(format!("unsupported {family} model level {value}"));
            }
            "is" | "n" | "bf" | "br" | "nf" | "nr" | "kp" | "tox" | "vje" | "vjc" | "pb" | "u0"
                if value <= 0. =>
            {
                return Err(format!("{key} must be positive"));
            }
            "mje" | "mjc" | "mj" if !(0.0..=1.0).contains(&value) => {
                return Err(format!("{key} must be between 0 and 1"));
            }
            "fc" if !(0.0..1.0).contains(&value) => {
                return Err("fc must be at least 0 and below 1".into());
            }
            _ if key != "vto" && value < 0. => return Err(format!("{key} must be nonnegative")),
            _ => {}
        }
        model[&key] = json!(value);
    }
    let mut warnings = Vec::new();
    if !unknown.is_empty() {
        unknown.sort();
        warnings.push(format!(
            "unsupported {family} model fields: {}",
            unknown.join(", ")
        ));
    }
    if model["level"] == 3. && num(&model, "lambda", 0.) != 0. {
        warnings.push("MOS3 channel ignores LAMBDA".into());
    }
    if model["level"] == 1. && (num(&model, "theta", 0.) != 0. || num(&model, "vmax", 0.) != 0.) {
        warnings.push("THETA and VMAX require MOS level 3".into());
    }
    Ok((model, warnings))
}

/// Only forward known, finite parameters in a schematic's saved model.
pub(super) fn export_transistor(part: &Value) -> Option<(&str, Vec<String>, f64, f64)> {
    let model = part.get("spice_transistor_model")?;
    let kind = string(model, "kind");
    let accepted = defaults(kind)?;
    if kind == "D" || catalog::symbol(crate::kind(part)).trim_start_matches("BJT_") != kind {
        return None;
    }
    let mos = matches!(kind, "NMOS" | "PMOS");
    let width = num(model, "w", 100e-6);
    let length = num(model, "l", 100e-6);
    if mos && !(width > 0. && length > 0.) {
        return None;
    }
    let mut args = Vec::new();
    for &(key, default) in accepted {
        let value = match key {
            "kp" => crate::value(part) * length / width,
            "bf" => crate::value(part),
            _ => num(model, key, default),
        };
        if !value.is_finite() {
            return None;
        }
        args.push(format!("{}={value:e}", key.to_ascii_uppercase()));
    }
    Some((kind, args, width, length))
}
