// SPDX-License-Identifier: MIT
use super::*;
use std::env;
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Bench,
    Asic,
    Synth,
    Physical,
    Power,
}
impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Bench,
        Self::Asic,
        Self::Synth,
        Self::Physical,
        Self::Power,
    ];
    pub fn label(self, en: bool) -> &'static str {
        let (a, b) = match self {
            Self::Bench => ("SystemVerilog testbench", "Banco SystemVerilog"),
            Self::Asic => ("ASIC verification", "Verificación ASIC"),
            Self::Synth => ("RTL synthesis", "Síntesis RTL"),
            Self::Physical => ("Placement and routing", "Colocación y enrutado"),
            Self::Power => ("Power grid", "Red de alimentación"),
        };
        if en { a } else { b }
    }
    fn code(self) -> (u8, &'static str) {
        match self {
            Self::Bench => (0, "testbench"),
            Self::Asic => (1, "asic"),
            Self::Synth => (2, "synthesis"),
            Self::Physical => (3, "physical"),
            Self::Power => (4, "power"),
        }
    }
}
pub(super) struct Project {
    pub kind: Kind,
    pub path: PathBuf,
    pub config: Value,
}
fn resolve(base: &Path, value: &Value) -> Result<PathBuf, String> {
    let raw = value
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Expected file path")?;
    if let Some(rest) = raw.strip_prefix("~/") {
        Ok(PathBuf::from(env::var_os("HOME").ok_or("HOME")?).join(rest))
    } else {
        Ok(base.join(raw))
    }
}
fn tool(name: &str) -> Result<PathBuf, String> {
    let mut dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.is_absolute())
        .collect::<Vec<_>>();
    if let Some(home) = env::var_os("HOME") {
        let dir = PathBuf::from(home).join(".nodalab");
        dirs.extend(
            [
                "bin",
                "eda/icarus/bin",
                "eda/verilator/bin",
                "eda/yosys/bin",
                "eda/kpex/bin",
                "eda/make/bin",
                "eda/klayout-console",
            ]
            .map(|sub| dir.join(sub)),
        );
    }
    dirs.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Applications/klayout.app/Contents/MacOS",
        ]
        .map(PathBuf::from),
    );
    for exe in ["gmake", name] {
        if exe == "gmake" && name != "make" {
            continue;
        }
        for dir in &dirs {
            let file = dir.join(exe);
            if file.is_file() {
                return Ok(file);
            }
            #[cfg(windows)]
            if file.with_extension("exe").is_file() {
                return Ok(file.with_extension("exe"));
            }
        }
    }
    Err(format!("Missing tool · {name} · JSON / PATH"))
}
impl Project {
    pub fn load(kind: Kind, path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let dir = path.parent().ok_or("Project directory")?;
        let mut config: Value = serde_json::from_str(&verification::read(&path, 1 << 20)?)
            .map_err(|e| e.to_string())?;
        let fields = config
            .as_object_mut()
            .ok_or("Project must be a JSON object")?;
        fields.remove("work");
        if kind == Kind::Bench && fields.get("backend").and_then(Value::as_str) != Some("verilator")
        {
            fields.remove("verilator");
            fields.remove("verilator_coverage");
        }
        if matches!(kind, Kind::Bench | Kind::Synth) {
            for key in ["sources", "includes"] {
                if let Some(values) = fields.get_mut(key) {
                    for value in values
                        .as_array_mut()
                        .ok_or_else(|| format!("{key}: expected array"))?
                    {
                        *value = json!(resolve(dir, value)?);
                    }
                }
            }
        }
        let (paths, tools): (&[&str], &[&str]) = match kind {
            Kind::Bench => {
                config
                    .as_object_mut()
                    .unwrap()
                    .entry("timeout")
                    .or_insert(json!(30));
                if config["backend"] == "verilator" {
                    (&[], &["verilator", "verilator_coverage"])
                } else {
                    (&[], &["iverilog", "vvp"])
                }
            }
            Kind::Synth => (&["liberty"], &["yosys"]),
            Kind::Physical => (&["orfs", "design_config"], &["make"]),
            Kind::Power => (&["extracted_spice"], &[]),
            Kind::Asic => {
                let tools: &[&str] = match config["stage"].as_str() {
                    Some("pex") if config["pex_lvsdb"].is_string() => &["kpex"],
                    Some("pex" | "all") => &["klayout", "kpex"],
                    _ => &["klayout"],
                };
                (&["pdk", "layout", "schematic", "pex_lvsdb"], tools)
            }
        };
        for &name in paths {
            if !config[name].is_null() {
                config[name] = json!(resolve(dir, &config[name])?);
            }
        }
        for &name in tools {
            let program = if config[name].is_null() {
                tool(name)?
            } else {
                resolve(dir, &config[name])?
            };
            if !program.is_file() {
                return Err(format!("{name} · {}", program.display()));
            }
            config[name] = json!(program);
        }
        Ok(Self { kind, path, config })
    }
    pub fn prepare(&self, out: &Path) -> Result<(PathBuf, u8, String), String> {
        let (code, tag) = self.kind.code();
        let out = out.canonicalize().map_err(|e| e.to_string())?;
        let folder = tempfile::Builder::new()
            .prefix(&format!("nodalab-{tag}-"))
            .tempdir_in(out)
            .map_err(|e| e.to_string())?
            .keep();
        let mut config = self.config.clone();
        config["work"] = json!(folder);
        Ok((folder, code, config.to_string()))
    }
}
