// SPDX-License-Identifier: MIT
//! Optional data-only schematic libraries. No interpreter, executable entry points,
//! URI resolution, or dependency fetching.
use crate::project;
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

pub const SUFFIX: &str = ".nodalab-library.json";
const MAX_BYTES: u64 = 512 * 1024;
const MAX_FILES: usize = 32;
const MAX_COMPONENTS: usize = 32;

#[derive(Clone)]
pub struct Component {
    key: String,
    library_name: Arc<str>,
    display_name: String,
    definition: Arc<Value>,
}
impl Component {
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn display_name(&self) -> &str {
        &self.display_name
    }
    pub fn library_name(&self) -> &str {
        &self.library_name
    }
    pub fn definition(&self) -> &Value {
        &self.definition
    }
}
struct Manifest {
    id: String,
    name: Arc<str>,
    components: Vec<Component>,
}
#[derive(Default)]
pub struct Inventory {
    pub components: Vec<Component>,
    pub labels: Vec<String>,
    pub problems: Vec<String>,
}

fn id(v: &Value) -> Result<&str, String> {
    v.as_str()
        .filter(|s| {
            (1..=40).contains(&s.len())
                && s.as_bytes()[0].is_ascii_lowercase()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !s.ends_with('-')
        })
        .ok_or_else(|| "Identificador inválido: usa letras a–z, números y guiones".into())
}
fn title(v: &Value, field: &str) -> Result<String, String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| (1..=54).contains(&s.chars().count()) && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| format!("{field}: nombre inválido (máximo 54 caracteres)"))
}
fn only_keys(value: &Value, names: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|m| m.keys().all(|key| names.contains(&key.as_str())))
}

fn decode(data: &[u8]) -> Result<Manifest, String> {
    let doc = serde_json::from_slice::<Value>(data).map_err(|e| e.to_string())?;
    if doc["schema_version"].as_u64() != Some(1) {
        return Err("Versión no admitida de la biblioteca (se espera schema_version: 1)".into());
    }
    if !only_keys(&doc, &["schema_version", "id", "name", "components"]) {
        return Err("Campos de biblioteca no reconocidos".into());
    }
    let package = id(&doc["id"])?;
    let library_name = Arc::<str>::from(title(&doc["name"], "Biblioteca")?);
    let parts = doc["components"]
        .as_array()
        .filter(|entries| (1..=MAX_COMPONENTS).contains(&entries.len()))
        .ok_or("La biblioteca debe contener de 1 a 32 componentes")?;
    let mut components = Vec::<Component>::new();
    for item in parts {
        if !only_keys(item, &["id", "block"]) {
            return Err("Campos de componente no reconocidos".into());
        }
        let component = id(&item["id"])?;
        let key = format!("{package}/{component}");
        if components.iter().any(|c| c.key == key) {
            return Err(format!(
                "Identificador de componente duplicado: {component}"
            ));
        }
        let display_name = title(&item["block"]["name"], component)?;
        let definition = project::plugin_block(package, component, &item["block"])
            .map_err(|e| format!("{component}: {e}"))?;
        components.push(Component {
            key,
            library_name: library_name.clone(),
            display_name,
            definition: Arc::new(definition),
        });
    }
    Ok(Manifest {
        id: package.into(),
        name: library_name,
        components,
    })
}
fn read(path: &Path) -> Result<(Vec<u8>, Manifest), String> {
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Err("Elige un archivo normal .nodalab-library.json".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("La biblioteca supera 512 KiB".into());
    }
    let manifest = decode(&data)?;
    Ok((data, manifest))
}
fn is_manifest(name: &str) -> bool {
    name.ends_with(SUFFIX)
}
pub fn scan(folder: &Path) -> Inventory {
    let mut out = Inventory::default();
    let mut files = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            is_manifest(&name).then(|| (name, entry.path()))
        })
        .take(MAX_FILES + 1)
        .collect::<Vec<_>>();
    if files.len() > MAX_FILES {
        out.problems
            .push("Máximo de 32 bibliotecas de componentes por perfil".into());
        return out;
    }
    files.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    for (file, path) in files {
        match read(&path) {
            Ok((_, manifest)) if file == format!("{}{SUFFIX}", manifest.id) => {
                out.labels.push(format!(
                    "{} · {} componentes",
                    manifest.name,
                    manifest.components.len()
                ));
                out.components.extend(manifest.components);
            }
            Ok(_) => out.problems.push(format!(
                "{file}: el nombre del archivo no coincide con el ID"
            )),
            Err(e) => out.problems.push(format!("{file}: {e}")),
        }
    }
    out.components.sort_by_cached_key(|c| {
        (
            c.display_name.to_lowercase(),
            c.library_name.to_lowercase(),
            c.key.clone(),
        )
    });
    out
}
pub fn install(path: &Path, folder: &Path) -> Result<(), String> {
    if !path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(is_manifest)
    {
        return Err("Elige un archivo .nodalab-library.json".into());
    }
    let (data, manifest) = read(path)?;
    if fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.file_name().to_str().is_some_and(is_manifest))
        .take(MAX_FILES)
        .count()
        >= MAX_FILES
    {
        return Err("Máximo de 32 bibliotecas de componentes por perfil".into());
    }
    let save = || -> std::io::Result<()> {
        fs::create_dir_all(folder)?;
        let mut stage = tempfile::NamedTempFile::new_in(folder)?;
        stage.write_all(&data)?;
        stage
            .persist_noclobber(folder.join(format!("{}{SUFFIX}", manifest.id)))
            .map(|_| ())
            .map_err(|err| match err.error.kind() {
                std::io::ErrorKind::AlreadyExists => std::io::Error::new(
                    err.error.kind(),
                    format!("Ya existe la biblioteca {}", manifest.id),
                ),
                _ => err.error,
            })
    };
    save().map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) const TEST_LIBRARY: &str = include_str!("../examples/passive-lab.nodalab-library.json");

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn declarative_install_validates_schema_copies_atomically_and_does_not_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("download.nodalab-library.json");
        let profile = tmp.path().join("profile/libraries");
        fs::write(&source, TEST_LIBRARY).unwrap();
        install(&source, &profile).unwrap();
        let installed = profile.join("passive-lab.nodalab-library.json");
        assert_eq!(fs::read_to_string(&installed).unwrap(), TEST_LIBRARY);
        let loaded = scan(&profile);
        assert_eq!(loaded.components.len(), 2);
        assert!(loaded.problems.is_empty());
        assert!(install(&source, &profile).is_err());

        let original: Value = serde_json::from_str(TEST_LIBRARY).unwrap();
        for test in [
            ("id", serde_json::json!("../outside")),
            ("schema_version", serde_json::json!(2)),
            (
                "components",
                serde_json::json!([original["components"][0], original["components"][0]]),
            ),
            ("script", serde_json::json!("python:execute")),
        ] {
            let mut modified = original.clone();
            modified[test.0] = test.1;
            fs::write(&source, modified.to_string()).unwrap();
            assert!(
                install(&source, &profile).is_err(),
                "unexpectedly installed: {}",
                test.0
            );
        }
        fs::write(&source, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(install(&source, &profile).is_err());
        assert_eq!(fs::read_to_string(&installed).unwrap(), TEST_LIBRARY);

        fs::write(profile.join("other.nodalab-library.json"), TEST_LIBRARY).unwrap();
        fs::write(profile.join("invalid.nodalab-library.json"), "{}").unwrap();
        let warnings = scan(&profile);
        assert_eq!(warnings.problems.len(), 2);
        assert_eq!(warnings.components.len(), 2);
        fs::rename(&installed, tmp.path().join("removed.json")).unwrap();
        assert!(scan(&profile).components.is_empty());
    }
}
