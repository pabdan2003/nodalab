//! Optional local integration. Validate edits on a copy before asking the user.
use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
mod oscillators;
mod transport;
pub(crate) use transport::Bridge;
#[derive(Debug, Clone)]
pub(crate) struct Call {
    data: Value,
    reply: std::sync::mpsc::SyncSender<Value>,
    active: Arc<AtomicBool>,
    deadline: Instant,
}
impl Call {
    fn valid(&self) -> bool {
        self.active.load(Ordering::Acquire) && Instant::now() < self.deadline
    }
}
fn confirm(text: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title("NODALAB · Torii")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}
fn pin(s: &Value, target: &str, n: &Value) -> Result<Pt, String> {
    let i = n
        .as_u64()
        .and_then(|v| v.checked_sub(1))
        .ok_or("Terminal inválido")?;
    parts(s)
        .iter()
        .find(|c| name(c) == target)
        .and_then(|c| pins(c).get(i as usize).copied())
        .ok_or("Terminal inexistente".into())
}
fn edited(original: &Value, edits: &Value) -> Result<(Value, String), String> {
    let mut s = original.clone();
    let mut notes = vec![];
    let mut x = parts(&s)
        .iter()
        .flat_map(pins)
        .map(|p| p.0)
        .fold(0., f64::max);
    for op in edits
        .as_array()
        .filter(|a| (1..=12).contains(&a.len()))
        .ok_or("Se requieren de 1 a 12 operaciones")?
    {
        let target = string(op, "target");
        if !(1..=24).contains(&target.len())
            || !target.as_bytes()[0].is_ascii_alphabetic()
            || !target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err("Nombre inválido".into());
        }
        let pos = parts(&s).iter().position(|c| name(c) == target);
        match string(op, "kind") {
            "add" | "set_value" => {
                let add = op["kind"] == "add";
                if add == pos.is_some() {
                    return Err("Referencia duplicada o inexistente".into());
                }
                let k = pos
                    .map_or_else(|| string(op, "type"), |i| kind(&parts(&s)[i]))
                    .to_owned();
                let v = op["value"]
                    .as_f64()
                    .filter(|v| v.abs() <= 1e9)
                    .ok_or("Valor inválido")?;
                if !(k == "V"
                    || k == "R" && v > 0.
                    || matches!(k.as_str(), "GND" | "LED") && add && v == 0.)
                {
                    return Err("Tipo o valor inválido".into());
                }
                if let Some(i) = pos {
                    s["components"][i]["value"] = json!(v)
                } else {
                    x += 200.;
                    let mut c = catalog::create(&s, &k, (x, 0.));
                    c["name"] = json!(target);
                    c["value"] = json!(v);
                    s["components"]
                        .as_array_mut()
                        .ok_or("Hoja inválida")?
                        .push(c);
                }
                notes.push(format!(
                    "{} {target} ({k}) = {v}",
                    if add { "Añadir" } else { "Cambiar" }
                ));
            }
            "connect" => {
                let other = string(op, "other");
                let a = pin(&s, target, &op["pin"])?;
                let b = pin(&s, other, &op["other_pin"])?;
                if target == other || a == b {
                    return Err("Conexión inválida".into());
                }
                s["wires"]
                    .as_array_mut()
                    .ok_or("Hoja inválida")?
                    .push(line(a, b));
                notes.push(format!(
                    "{target} p{} — {other} p{}",
                    op["pin"], op["other_pin"]
                ));
            }
            _ => return Err("Operación no válida".into()),
        }
    }
    extract(&s, false)?;
    Ok((s, notes.join("\n")))
}
fn template(action: &str) -> Result<Value, String> {
    let (label, data) = match action {
        "create_led" | "replace_with_led" => (
            "LED en serie",
            r#"[["V","V1",-300,0,5,"V",["GND","IN"]],["R","R1",-100,0,330,"Ω",["IN","AN"]],["LED","LED1",100,0,0,"A",["AN","GND"]],["GND","GND1",300,0,0,"",["GND"]]]"#,
        ),
        "create_rc_741" => (
            "Oscilador RC con LM741 y LED",
            include_str!("torii/rc_oscillator.json"),
        ),
        "create_555_astable" => (
            "NE555 astable con LED",
            include_str!("torii/555_astable.json"),
        ),
        _ => return Err("Acción no admitida".into()),
    };
    let mut s = json!({"name":label,"components":[],"wires":[]});
    for row in serde_json::from_str::<Vec<Value>>(data).map_err(|e| e.to_string())? {
        let k = row[0].as_str().unwrap();
        let mut c = catalog::create(&s, k, (row[2].as_f64().unwrap(), row[3].as_f64().unwrap()));
        c["name"] = row[1].clone();
        if action == "create_rc_741" && c["name"] == "C1" {
            c["oscillator_start"] = json!(sim::TORII_RC_STARTUP);
        }
        if !row[4].is_null() {
            c["value"] = row[4].clone();
        }
        let mut labels = row[6].clone();
        for (i, n) in labels.as_array_mut().unwrap().iter_mut().enumerate() {
            if n == "GND" {
                *n = json!("0")
            }
            c[format!("node{}", i + 1)] = n.clone();
        }
        if k == "IC555" {
            c["timer_nodes"] = labels
        }
        s["components"].as_array_mut().unwrap().push(c);
    }
    extract(&s, true)?;
    Ok(s)
}
fn dc(s: &Value) -> Result<Value, String> {
    if parts(s).is_empty()
        || parts(s).len() > 100
        || wires(s).len() > 300
        || parts(s)
            .iter()
            .any(|c| !matches!(kind(c), "R" | "V" | "LED" | "GND"))
    {
        return Err("CC admite hasta 100 componentes R, V, LED y GND y 300 cables".into());
    }
    let report = sim::run(s, Analysis::Dc)?;
    let mut volts = json!({"0":0.});
    let mut currents = json!({});
    for (key, (i, j)) in sim::sweep::nodes(s)? {
        let v = report.rows[0][i].volts[j];
        if !v.is_finite() {
            return Err("Resultado no finito".into());
        }
        volts[key] = json!(v);
    }
    for (c, r) in parts(s).iter().zip(report.rows[0].iter()) {
        if kind(c) == "R" {
            currents[name(c)] = json!(r.current);
        }
    }
    Ok(json!({"voltages":volts,"resistorCurrents":currents}))
}
impl App {
    pub(super) fn torii_toggle(&mut self, enable: bool) -> Task<Msg> {
        if !enable{ self.torii=None; mac::install(self); }
        else if self.torii.is_none() && confirm(self.tr("Allow local Torii to read the active schematic and simulate DC until disconnected? Edits require confirmation.","¿Permitir a Torii local leer la hoja activa y simular CC hasta desconectar? Cada edición requiere confirmación.")){
            let folder=std::env::var_os("NODALAB_PROFILE_DIR").map(|p|PathBuf::from(p).join("Torii")).or_else(||std::env::home_dir().map(|p|p.join("Library/Application Support/Torii/NODALAB")));
            if let Some(folder)=folder{
                match transport::start(folder){
                    Ok((bridge,task))=>{self.torii=Some(bridge);mac::install(self);return task}
                    Err(e)=>self.fail(e.to_string())
                }
            }
        }
        Task::none()
    }
    pub(super) fn torii_request(&mut self, call: Call) {
        let result = self
            .torii_action(&call)
            .unwrap_or_else(|e| json!({"error":e}));
        let _ = call.reply.send(result);
    }
    fn torii_action(&mut self, call: &Call) -> Result<Value, String> {
        if !call.valid()
            || self.torii.is_none()
            || self.home
            || self.preferences
            || self.physical.is_some()
            || self.pcb_setup.is_some()
            || self.dialog.is_some()
            || self.busy
        {
            return Err("Abre una hoja disponible".into());
        }
        let req = &call.data;
        let action = string(req, "action");
        let s = self.sheet();
        let mut hash = DefaultHasher::new();
        (&self.title, self.idx, self.revision, s.to_string()).hash(&mut hash);
        let revision = format!("{:064x}", hash.finish());
        if matches!(action, "edit" | "simulate_dc") && req["revision"] != revision {
            return Err("El esquema cambió. Vuelve a leerlo.".into());
        }
        if action == "simulate_dc" {
            return dc(s);
        }
        if action == "inspect" {
            let (_, net) = extract(s, false)?;
            let mut connections = json!({});
            let mut count = 0;
            let names: std::collections::HashMap<_, _> = sim::sweep::nodes(s)?
                .into_iter()
                .map(|(k, (i, j))| (net[i][j], k))
                .collect();
            for (c, ns) in parts(s).iter().zip(net) {
                for (j, n) in ns.into_iter().enumerate() {
                    if count < 100 {
                        connections[format!("{}__p{}", name(c), j + 1)] =
                            json!(names.get(&n).map_or("0", String::as_str));
                    }
                    count += 1
                }
            }
            let components=parts(s).iter().take(35).enumerate().map(|(i,c)|json!({"name":name(c),"type":kind(c),"value":c["value"].to_string().chars().take(100).collect::<String>(),"selected":self.marked(Selection::Part(i)),"pinCount":pins(c).len()})).collect::<Vec<_>>();
            return Ok(
                json!({"document":Path::new(&self.title).file_name().and_then(|n|n.to_str()),"revision":revision,"components":components,"wireCount":wires(s).len(),"connections":connections,"truncated":parts(s).len()>35||count>100}),
            );
        }
        if !self.panels.is_empty() || self.live.is_some() || self.sliding || self.anchor.is_some() {
            return Err("Termina la edición, cierra los instrumentos y detén la simulación".into());
        }
        let (next, text) = match action {
            "edit" => edited(s, &req["edits"])?,
            "clear_canvas" | "delete_selection" => {
                let mut next = s.clone();
                for (key, sel) in [
                    ("components", Selection::Part as fn(usize) -> Selection),
                    ("wires", Selection::Wire),
                ] {
                    if let Some(items) = next[key].as_array_mut() {
                        for i in (0..items.len()).rev() {
                            if action == "clear_canvas" || self.marked(sel(i)) {
                                items.remove(i);
                            }
                        }
                    }
                }
                let n = parts(s).len() + wires(s).len() - parts(&next).len() - wires(&next).len();
                (next, format!("Borrar {n} elementos de la hoja activa"))
            }
            _ => {
                let t = template(action)?;
                let text = format!(
                    "{} «{}»",
                    if action == "replace_with_led" {
                        "Reemplazar la hoja activa por"
                    } else {
                        "Crear hoja"
                    },
                    string(&t, "name")
                );
                (t, text)
            }
        };
        self.commit_torii_change(call, action, next, &text, confirm)
    }

    fn commit_torii_change(
        &mut self,
        call: &Call,
        action: &str,
        next: Value,
        text: &str,
        ask: impl FnOnce(&str) -> bool,
    ) -> Result<Value, String> {
        if !ask(text) {
            return Ok(json!({"message":"Cancelado en NODALAB"}));
        }
        if !call.valid() {
            return Err("Solicitud vencida".into());
        }
        // Validate on the candidate sheet only: no partial edits on a failed solve.
        let measurement = oscillators::measure(action, &next).map_err(|reason| {
            let message = format!("No se creó la hoja: {reason}");
            self.fail(message.clone());
            message
        })?;
        if !call.valid() {
            return Err("Solicitud vencida".into());
        }
        if action.starts_with("create_") {
            self.append_sheet(next)
        } else {
            self.checkpoint();
            *self.edit() = next;
            self.select(None);
            self.refresh_simulation();
        }
        self.viewport = Viewport::fit(self.sheet());
        if let Some(m) = measurement {
            let message = format!(
                "Hoja creada. La simulación transitoria midió {:.2} Hz y un pico de {:.2} mA por el LED.",
                m.frequency_hz, m.peak_ma
            );
            self.notice(message.clone());
            return Ok(
                json!({"message":message,"simulation":{"analysis":"transient","frequencyHz":m.frequency_hz,"peakLedCurrentMa":m.peak_ma,"stopSeconds":m.stop_seconds}}),
            );
        }
        Ok(json!({"message":"Cambio aplicado en NODALAB"}))
    }
}
#[test]
fn atomic_edits_and_measured_dc() {
    let s = template("create_led").unwrap();
    let a = dc(&s).unwrap();
    assert_eq!(a["voltages"]["IN"], 5.);
    let edit = json!({"kind":"set_value","target":"R1","value":660});
    assert!(
        edited(
            &s,
            &json!([edit,{"kind":"connect","target":"LED1","pin":0}])
        )
        .is_err()
    );
    assert_eq!(s["components"][1]["value"], 330);
    let b = dc(&edited(&s, &json!([edit])).unwrap().0).unwrap();
    assert!(
        a["resistorCurrents"]["R1"].as_f64().unwrap()
            > b["resistorCurrents"]["R1"].as_f64().unwrap()
    );
    for k in ["create_rc_741", "create_555_astable"] {
        template(k).unwrap();
    }
}
