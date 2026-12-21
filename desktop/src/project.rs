//! Resolve schematic hierarchy without modifying the document or its geometry.
//! Active components retain their indices for probes, plots and CSV export.
use super::{
    document::*,
    sim::{self, Analysis, Report},
};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

#[path = "project_plugin.rs"]
mod plugin_blocks;
pub use plugin_blocks::plugin_block;

pub fn directory() -> Option<PathBuf> {
    crate::preferences::folder().map(|p| p.join("subcircuits"))
}
pub fn library() -> BTreeMap<String, Value> {
    let mut entries = BTreeMap::new();
    let bundled: Value =
        serde_json::from_str(include_str!("../../subcircuits/LOGICA.sub.json")).unwrap();
    entries.insert(name(&bundled).to_owned(), bundled);
    for path in [
        PathBuf::from("subcircuits"),
        directory().unwrap_or_else(|| "subcircuits".into()),
    ] {
        let Ok(files) = std::fs::read_dir(path) else {
            continue;
        };
        for f in files.flatten() {
            if f.file_name().to_string_lossy().ends_with(".sub.json")
                && f.file_type().is_ok_and(|t| t.is_file())
                && f.metadata().is_ok_and(|m| m.len() <= 4_000_000)
                && let Ok(data) = std::fs::read(f.path())
                && let Ok(def) = serde_json::from_slice::<Value>(&data)
                && !name(&def).is_empty()
                && !parts(&def).is_empty()
            {
                entries.entry(name(&def).to_owned()).or_insert(def);
            }
        }
    }
    entries
}
fn label(c: &Value) -> Option<&str> {
    let key = string(c, "sheet_label").trim();
    (matches!(kind(c), "NET_LABEL_IN" | "NET_LABEL_OUT") && !key.is_empty()).then_some(key)
}
struct Network {
    components: Vec<Value>,
    connections: Vec<Vec<usize>>,
    groups: Groups,
    labels: HashMap<String, usize>,
}
impl Network {
    fn new() -> Self {
        Network {
            components: vec![],
            connections: vec![],
            groups: Groups(vec![0]),
            labels: HashMap::new(),
        }
    }

    fn allocate(&mut self) -> usize {
        let n = self.groups.0.len();
        self.groups.0.push(n);
        n
    }
    fn insert(&mut self, c: &Value, ns: Vec<usize>, prefix: &str) -> Result<(), String> {
        if self.components.len() >= 5000
            || self.groups.0.len() > 8192
            || ns.is_empty()
            || ns.len() > 128
        {
            return Err(format!(
                "Red o número de pines fuera de rango en {}",
                name(c)
            ));
        }
        let mut copy = c.clone();
        if !prefix.is_empty() {
            copy["name"] = json!(format!("{prefix}{}", name(c)));
        }
        self.components.push(copy);
        self.connections.push(ns);
        Ok(())
    }
    fn append_sheet(&mut self, s: &Value, prefix: &str) -> Result<(), String> {
        let (count, nets) = extract(s, false)?;
        let ids = (0..count).map(|_| self.allocate()).collect::<Vec<_>>();
        for (c, p) in parts(s).iter().zip(nets) {
            let ns = p
                .into_iter()
                .map(|n| if n < 0 { 0 } else { ids[n as usize] })
                .collect::<Vec<_>>();
            if let Some(key) = label(c)
                && let Some(prev) = self.labels.insert(key.into(), ns[0])
            {
                self.groups.union(prev, ns[0]);
            }
            self.insert(c, ns, prefix)?;
        }
        Ok(())
    }
    fn expand<'a>(
        &mut self,
        index: usize,
        library: &impl Fn() -> &'a BTreeMap<String, Value>,
        path: &mut Vec<String>,
    ) -> Result<(), String> {
        let c = &self.components[index];
        let key = string(c, "subckt_name");
        let snapshot = plugin_blocks::snapshot(c)?;
        if path.len() >= 16 || (snapshot.is_none() && path.iter().any(|s| s == key)) {
            return Err(format!("Subcircuito recursivo o demasiado profundo: {key}"));
        }
        // Package instances are self-contained. Never resolve their name in the
        // local library, even after uninstall or on a machine with a namesake.
        let definition = match snapshot {
            Some(v) => Cow::Owned(v.clone()),
            None => Cow::Borrowed(
                library()
                    .get(key)
                    .ok_or_else(|| format!("Falta la definición de {key} (.sub.json)"))?,
            ),
        };
        let def: &Value = &definition;
        let ports = list(def, "ports");
        if ports.is_empty() || ports.len() != self.connections[index].len() {
            return Err(format!("Pines incompatibles en {}", name(c)));
        }
        let mut local = HashMap::from([("0", 0usize)]);
        for (j, p) in ports.iter().enumerate() {
            let net = string(&def["port_nets"], name(p));
            if net.is_empty() {
                return Err(format!("{key}: falta el puerto {}", name(p)));
            }
            let id = self.connections[index][j];
            if let Some(old) = local.insert(net, id) {
                self.groups.union(old, id);
            }
        }
        let prefix = format!("{}/", name(c));
        path.push(key.to_owned());
        for part in parts(def) {
            if kind(part).is_empty() || name(part).is_empty() {
                return Err(format!("{prefix}componente inválido"));
            }
            let mut ns = vec![];
            for i in 1..=pins(part).len() {
                let id = format!("{}__p{i}", name(part));
                let net = string(&def["internal_nets"], &id);
                if net.is_empty() {
                    return Err(format!("{prefix}falta la conexión de {id}"));
                }
                ns.push(*local.entry(net).or_insert_with(|| self.allocate()));
            }
            let child = self.components.len();
            self.insert(part, ns, &prefix)?;
            if kind(part) == "SUBCKT" {
                self.expand(child, library, path)?;
            }
        }
        path.pop();
        Ok(())
    }
    fn finish(mut self) -> Value {
        let gnd = self.groups.root(0);
        let mut ids = HashMap::from([(gnd, -1isize)]);
        let connections = self
            .connections
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|n| {
                        let next = ids.len() as isize - 1;
                        *ids.entry(self.groups.root(n)).or_insert(next)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        // A compiled sheet has no wire array. parse() requires it on disk.
        json!({"components":self.components,"connections":connections})
    }
}
pub fn prepare(doc: &Value, idx: usize) -> Result<Cow<'_, Value>, String> {
    let active = sheet(doc, idx);
    if !parts(active)
        .iter()
        .any(|c| kind(c) == "SUBCKT" || label(c).is_some())
    {
        return Ok(Cow::Borrowed(active));
    }
    let mut net = Network::new();
    net.append_sheet(active, "")?;
    let mut used = HashSet::from([idx]);
    loop {
        let prev = used.len();
        for (j, s) in list(doc, "sheets").iter().enumerate() {
            if !used.contains(&j)
                && parts(s)
                    .iter()
                    .filter_map(label)
                    .any(|l| net.labels.contains_key(l))
            {
                net.append_sheet(s, &format!("S{}/", j + 1))?;
                used.insert(j);
            }
        }
        if prev == used.len() {
            break;
        }
    }
    let lib = std::cell::OnceCell::new();
    for i in 0..net.components.len() {
        if kind(&net.components[i]) == "SUBCKT" {
            net.expand(i, &|| lib.get_or_init(library), &mut vec![])?;
        }
    }
    Ok(Cow::Owned(net.finish()))
}
pub fn automatic(doc: &Value, i: usize) -> Analysis {
    prepare(doc, i).map_or(Analysis::Dc, |s| sim::automatic(&s))
}
pub fn run(doc: &Value, i: usize, mode: Analysis) -> Result<Report, String> {
    sim::run(prepare(doc, i)?.as_ref(), mode)
}

fn validate_name(key: &str) -> Result<(), String> {
    if key.trim().is_empty()
        || key.trim() != key
        || key.len() > 96
        || !key
            .chars()
            .all(|c| c.is_alphanumeric() || " _-".contains(c))
    {
        return Err("Usa letras, números, espacios, guion o guion bajo".into());
    }
    Ok(())
}

// Only import schematic data. Resolve every nested pin before publishing the block.
fn read_block(path: &std::path::Path, mut lib: BTreeMap<String, Value>) -> Result<Value, String> {
    use std::io::Read;
    if !path.is_file() {
        return Err("Selecciona un archivo .sub.json".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(4_000_001).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() > 4_000_000 {
        return Err("El bloque supera 4 MB".into());
    }
    let def = parse(&data)?;
    let key = name(&def);
    validate_name(key)?;
    if lib.contains_key(key) {
        return Err(format!("El bloque {key} ya existe"));
    }
    let ports = list(&def, "ports");
    let mut names = HashSet::new();
    if !(1..=128).contains(&ports.len())
        || ports.iter().any(|p| {
            name(p).trim().is_empty()
                || !names.insert(name(p))
                || !matches!(string(p, "dir"), "in" | "out" | "bidir")
        })
    {
        return Err("Puertos duplicados o inválidos".into());
    }
    names.clear();
    if def.get("sheets").is_some()
        || parts(&def).is_empty()
        || parts(&def).iter().any(|c| {
            !names.insert(name(c))
                || (kind(c) != "SUBCKT"
                    && !crate::catalog::GROUPS
                        .iter()
                        .any(|(_, g)| g.iter().any(|e| e.0 == kind(c))))
        })
    {
        return Err("Componentes vacíos, repetidos o no disponibles".into());
    }
    let block = instance(&Value::Null, &def, (0., 0.));
    let mut net = Network::new();
    net.append_sheet(&json!({"components":[block],"wires":[]}), "")?;
    lib.insert(key.to_string(), def.clone());
    net.expand(0, &|| &lib, &mut vec![])?;
    Ok(def)
}
pub fn import_block(path: &std::path::Path) -> Result<Value, String> {
    let def = read_block(path, library())?;
    save(&def)?;
    Ok(def)
}

pub fn definition(s: &Value, key: &str, selected: &[usize]) -> Result<Value, String> {
    validate_name(key)?;
    let (_, nets) = extract(s, false)?;
    let mut body = vec![];
    let mut internal = json!({});
    let mut exposed = BTreeMap::new();
    let mut external = HashSet::new();
    let mut used = HashSet::new();
    let mut names = HashSet::new();
    let net = |n: isize| {
        if n < 0 {
            "0".into()
        } else {
            format!("net_{n}")
        }
    };
    for (i, (c, p)) in parts(s).iter().zip(&nets).enumerate() {
        if !selected.is_empty() && !selected.contains(&i) {
            external.extend(p.iter().copied());
            continue;
        }
        let (port, dir) = match kind(c) {
            "NET_LABEL_IN" => (string(c, "sheet_label"), "in"),
            "NET_LABEL_OUT" => (string(c, "sheet_label"), "out"),
            "PORT" => (string(c, "port_name"), string(c, "port_dir")),
            _ => {
                if string(c, "subckt_name") == key {
                    return Err("No se puede incluir el propio bloque".into());
                }
                if !names.insert(name(c)) {
                    return Err("Referencia duplicada".into());
                }
                for (j, &n) in p.iter().enumerate() {
                    internal[format!("{}__p{}", name(c), j + 1)] = json!(net(n));
                    used.insert(n);
                }
                body.push(c);
                continue;
            }
        };
        if !port.trim().is_empty() && p[0] >= 0 {
            exposed
                .entry(p[0])
                .and_modify(|v: &mut (String, &str)| {
                    if v.1 != dir {
                        v.1 = "bidir"
                    }
                })
                .or_insert((port.trim().to_owned(), dir));
        }
    }
    for &n in external.intersection(&used).filter(|&&n| n >= 0) {
        exposed.entry(n).or_insert((format!("P{n}"), "bidir"));
    }
    let mut ports = vec![];
    let mut pin_list = vec![];
    let mut mapping = json!({});
    for (n, (port, dir)) in exposed {
        if !used.contains(&n) {
            continue;
        }
        if mapping.get(&port).is_some() {
            return Err(format!("Puerto duplicado: {port}"));
        }
        mapping[&port] = json!(net(n));
        ports.push(json!({"name":port,"dir":dir}));
        pin_list.push(json!({"name":port,"side":if dir=="out"{"right"}else{"left"}}));
    }
    if ports.is_empty() || ports.len() > 128 {
        return Err("Conecta de 1 a 128 puertos o etiquetas al circuito".into());
    }
    let lines = wires(s)
        .iter()
        .enumerate()
        .filter(|(j, _)| selected.is_empty() || selected.contains(&(parts(s).len() + j)))
        .map(|(_, w)| w)
        .collect::<Vec<_>>();
    Ok(
        json!({"name":key,"ports":ports,"components":body,"wires":lines,"internal_nets":internal,"port_nets":mapping,
        "appearance":{"label":key,"body_color":"","text_color":"","pins":pin_list}}),
    )
}
pub fn save(def: &Value) -> Result<PathBuf, String> {
    let dir = directory().ok_or("No se encontró la biblioteca de usuario")?;
    save_to(def, &dir)
}
fn save_to(def: &Value, dir: &std::path::Path) -> Result<PathBuf, String> {
    use std::io::Write;
    validate_name(name(def))?;
    let data = serde_json::to_vec_pretty(def).map_err(|e| e.to_string())?;
    if data.len() > 4_000_000 {
        return Err("El bloque supera 4 MB".into());
    }
    let path = dir.join(format!("{}.sub.json", name(def)));
    let save = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&data)?;
        temp.persist_noclobber(&path)?;
        Ok(())
    };
    save().map_err(|e| e.to_string())?;
    Ok(path)
}
pub fn instance(s: &Value, def: &Value, p: Pt) -> Value {
    let mut c = crate::catalog::create(s, "SUBCKT", p);
    let style = &def["appearance"];
    c["subckt_name"] = json!(name(def));
    for k in ["label", "body_color", "text_color"] {
        c[format!("ic_{k}")] = json!(string(style, k));
    }
    c["ic_pins"] = json!(
        list(def, "ports")
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let pin = &style["pins"][i];
                let side = pin["side"].as_str().unwrap_or(if p["dir"] == "out" {
                    "right"
                } else {
                    "left"
                });
                json!({"name":pin["name"].as_str().unwrap_or(name(p)),"side":side})
            })
            .collect::<Vec<_>>()
    );
    plugin_blocks::embed(def, &mut c);
    c
}

#[test]
fn import_qt_block_resolves_connections_and_never_replaces_a_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("original.sub.json");
    let mut def: Value =
        serde_json::from_str(include_str!("../../subcircuits/LOGICA.sub.json")).unwrap();
    let read = |v: &Value| {
        std::fs::write(&path, v.to_string()).unwrap();
        read_block(&path, BTreeMap::new())
    };
    let parsed = read(&def).unwrap();
    assert!(read_block(&path, library()).is_err());
    let installed = save_to(&parsed, root.path()).unwrap();
    assert!(save_to(&parsed, root.path()).is_err());
    assert_eq!(read_block(&installed, BTreeMap::new()).unwrap(), def);
    for bad in ["../outside", "", " /", "sub/file"] {
        def["name"] = json!(bad);
        assert!(read(&def).is_err());
    }
    def["name"] = json!("Imported");
    let mut invalid = def.clone();
    invalid["internal_nets"] = json!({});
    assert!(read(&invalid).is_err());
    invalid = def.clone();
    invalid["ports"][1] = def["ports"][0].clone();
    assert!(read(&invalid).is_err());
    let nested = instance(&Value::Null, &def, (0., 0.));
    def["components"] = json!([nested]);
    def["internal_nets"] = json!({});
    for i in 1..=list(&def, "ports").len() {
        def["internal_nets"][format!("{}__p{i}", name(&nested))] = json!("0");
    }
    assert!(read(&def).unwrap_err().contains("recursivo"));
}
