// SPDX-License-Identifier: MIT
//! Native, declarative electrical blocks. A placed instance carries its own
//! bounded, passive-only definition; meshes and solver state aren't serialized.
use super::{Value, json, kind, list, name, parts, string};
use std::collections::HashSet;

fn fields(obj: &Value, keys: &[&str]) -> bool {
    obj.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.as_bytes()[0].is_ascii_lowercase()
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn validate(def: &Value) -> Result<(), String> {
    if !fields(
        def,
        &["name", "ports", "components", "internal_nets", "port_nets"],
    ) {
        return Err(
            "El bloque debe declarar solo name, ports, components, internal_nets y port_nets"
                .into(),
        );
    }
    super::validate_name(name(def))?;
    let ports = list(def, "ports");
    let cs = parts(def);
    let inner = def["internal_nets"]
        .as_object()
        .ok_or("internal_nets debe ser un objeto")?;
    let outer = def["port_nets"]
        .as_object()
        .ok_or("port_nets debe ser un objeto")?;
    if !(1..=32).contains(&ports.len())
        || !(1..=64).contains(&cs.len())
        || inner.len() != cs.len() * 2
        || outer.len() != ports.len()
    {
        return Err(
            "Se necesitan 1–32 puertos, 1–64 elementos y exactamente una red por pin".into(),
        );
    }
    let mut refs = HashSet::new();
    let mut nets = HashSet::new();
    for c in cs {
        if !fields(c, &["name", "type", "value"])
            || !matches!(kind(c), "R" | "C" | "L")
            || !c["value"]
                .as_f64()
                .is_some_and(|n| n.is_finite() && n > 0. && (1. / n).is_finite())
            || !symbol(name(c))
            || !refs.insert(name(c).to_ascii_lowercase())
        {
            return Err("Solo se admiten R, C y L con referencia única y valor numérico positivo en unidades SI".into());
        }
        for i in 1..=2 {
            let key = format!("{}__p{i}", name(c));
            let net = inner.get(&key).and_then(Value::as_str).unwrap_or("");
            // "0" has a special meaning in the legacy block expander. A plug-in
            // must expose its reference via a pin; never ground its host implicitly.
            if !symbol(net) || net == "0" {
                return Err(format!("Red local inválida o ausente: {key}"));
            }
            nets.insert(net);
        }
    }
    refs.clear();
    for p in ports {
        if !fields(p, &["name", "dir"])
            || !symbol(name(p))
            || !refs.insert(name(p).to_ascii_lowercase())
            || !matches!(string(p, "dir"), "in" | "out" | "bidir")
            || !outer
                .get(name(p))
                .and_then(Value::as_str)
                .is_some_and(|s| nets.contains(s))
        {
            return Err("Puerto duplicado, sin conexión o de dirección inválida".into());
        }
    }
    Ok(())
}

/// Convert a strictly data-only library component to the normal placement tool's block.
pub fn plugin_block(package_id: &str, component_id: &str, raw: &Value) -> Result<Value, String> {
    if !slug(package_id) || !slug(component_id) {
        return Err("Identificador de biblioteca o componente inválido".into());
    }
    validate(raw)?;
    let mut block = raw.clone();
    block["external_library"] =
        json!({"schema_version":1,"id":package_id,"component":component_id});
    Ok(block)
}

pub(super) fn embed(def: &Value, instance: &mut Value) {
    if let Some(origin) = def.get("external_library") {
        let mut raw = def.clone();
        raw.as_object_mut().unwrap().remove("external_library");
        instance["external_library"] = origin.clone();
        instance["block_snapshot"] = raw;
        instance["ic_label"] = json!(name(def));
    }
}

pub(super) fn snapshot(c: &Value) -> Result<Option<&Value>, String> {
    if c.get("external_library").is_none() && c.get("block_snapshot").is_none() {
        return Ok(None); // Unchanged resolution for pre-existing user blocks.
    }
    let origin = &c["external_library"];
    if !fields(origin, &["schema_version", "id", "component"])
        || origin["schema_version"].as_u64() != Some(1)
        || !slug(string(origin, "id"))
        || !slug(string(origin, "component"))
    {
        return Err("Origen de bloque externo inválido".into());
    }
    let def = &c["block_snapshot"];
    validate(def)?;
    if name(def) != string(c, "subckt_name") {
        return Err("La definición incorporada no concuerda con el bloque".into());
    }
    Ok(Some(def))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document, project, sim::Analysis};
    const EXAMPLE: &str = include_str!("../examples/passive-lab.nodalab-library.json");

    fn raw(i: usize) -> Value {
        serde_json::from_str::<Value>(EXAMPLE).unwrap()["components"][i]["block"].clone()
    }
    fn widget(pkg: &str, id: &str, def: &Value, pos: document::Pt) -> Value {
        project::instance(&Value::Null, &plugin_block(pkg, id, def).unwrap(), pos)
    }
    fn circuit(mut c: Value, source: &str) -> Value {
        for (i, n) in ["input", "out", "0"].iter().enumerate() {
            c[format!("node{}", i + 1)] = json!(n);
        }
        json!({"version":"2.1","sheets":[{"name":"Lab","components":[
          {"name":"V1","type":source,"x":0,"y":0,"value":6,"node1":"0","node2":"input","ac_mode":"rms"},c
        ],"wires":[]}]})
    }
    #[test]
    fn passive_divider_remains_electrical_after_save_with_no_library() {
        let block = widget("passive-lab", "divider", &raw(0), (220., 0.));
        assert_eq!(block["ic_label"], "Voltage divider");
        let doc = circuit(block, "V");
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("divider.csin");
        document::atomic_write(&path, &serde_json::to_vec(&doc).unwrap()).unwrap();
        let actual = document::parse(&std::fs::read(path).unwrap()).unwrap();
        let mut net = project::Network::new();
        net.append_sheet(document::sheet(&actual, 0), "").unwrap();
        net.expand(
            1,
            &|| panic!("embedded block reached the filesystem registry"),
            &mut vec![],
        )
        .unwrap();
        let report = project::run(&actual, 0, Analysis::Dc).unwrap();
        assert!((report.rows[0][1].volts[1] - 2.).abs() < 1e-8);
        // Different packages may use the same display name without sharing a definition.
        let mut alternate = raw(1);
        alternate["name"] = json!("Voltage divider");
        let mut rc = widget("other-lab", "other-topology", &alternate, (500., 0.));
        let mut mixed = actual;
        rc["name"] = json!("X2");
        rc["node1"] = json!("input");
        rc["node2"] = json!("out2");
        rc["node3"] = json!("0");
        document::sheet_mut(&mut mixed, 0)["components"]
            .as_array_mut()
            .unwrap()
            .push(rc);
        let report = project::run(&mixed, 0, Analysis::Dc).unwrap();
        assert!((report.rows[0][1].volts[1] - 2.).abs() < 1e-8);
        assert!((report.rows[0][2].volts[1] - 6.).abs() < 1e-8);
    }
    #[test]
    fn project_native_rc_at_its_cutoff() {
        let rc = widget("passive-lab", "rc-low-pass", &raw(1), (220., 0.));
        let doc = circuit(rc, "VAC");
        let expanded = project::prepare(&doc, 0).unwrap();
        assert_eq!(parts(&expanded).len(), 4);
        let r = project::run(&doc, 0, Analysis::Ac(1000. / std::f64::consts::TAU)).unwrap();
        let out = &r.rows[0][3]; // capacitor, native complex voltage vs reference
        assert!(
            (out.difference - 6. / std::f64::consts::SQRT_2).abs() < 1e-7,
            "{}",
            out.difference
        );
        assert!((out.phase_deg.unwrap() + 45.).abs() < 1e-7);
    }
    #[test]
    fn new_rl_network_is_not_hardcoded_to_the_examples() {
        let mut def = raw(1);
        def["name"] = json!("RL high-pass");
        def["components"][1] = json!({"name":"L1","type":"L","value":1});
        for n in [1, 2] {
            let nets = def["internal_nets"].as_object_mut().unwrap();
            let old = nets.remove(&format!("C1__p{n}")).unwrap();
            nets.insert(format!("L1__p{n}"), old);
        }
        let doc = circuit(widget("lab-coils", "high-pass", &def, (220., 0.)), "VAC");
        let r = project::run(&doc, 0, Analysis::Ac(1000. / std::f64::consts::TAU)).unwrap();
        assert!((r.rows[0][3].difference - 6. / std::f64::consts::SQRT_2).abs() < 1e-7);
        assert!((r.rows[0][3].phase_deg.unwrap() - 45.).abs() < 1e-7);
    }
    #[test]
    fn rejects_execution_unknown_fields_missing_pins_and_corrupt_snapshots() {
        let def = raw(0);
        for (ptr, bad) in [
            ("/components/0/type", json!("SUBCKT")),
            ("/components/0/type", json!("MCU")),
            ("/components/0/value", json!("model.py")),
            ("/components/0/value", json!(-1)),
            ("/components/0/name", json!("r2")),
            ("/ports/0/dir", json!("exec")),
            ("/ports/0/name", json!("out")),
            ("/port_nets/OUT", json!("missing")),
            ("/internal_nets/R1__p1", json!("0")),
        ] {
            let mut x = def.clone();
            *x.pointer_mut(ptr).unwrap() = bad;
            assert!(plugin_block("passive-lab", "test", &x).is_err(), "{ptr}");
        }
        let mut x = def.clone();
        x["file"] = json!("/etc/passwd");
        assert!(plugin_block("passive-lab", "test", &x).is_err());
        let mut x = def.clone();
        x["components"][0]["external_backend"] = json!("anything");
        assert!(plugin_block("passive-lab", "test", &x).is_err());
        assert!(plugin_block("../lab", "test", &def).is_err());
        let mut b = widget("passive-lab", "divider", &def, (220., 0.));
        b["block_snapshot"]["components"][0]["type"] = json!("MCU");
        assert!(project::prepare(&circuit(b.clone(), "V"), 0).is_err());
        b.as_object_mut().unwrap().remove("block_snapshot");
        assert!(project::prepare(&circuit(b, "V"), 0).is_err());
    }
}
