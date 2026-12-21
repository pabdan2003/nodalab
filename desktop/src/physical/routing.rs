// SPDX-License-Identifier: MIT
//! Batch edits are planned against live board coordinates, never against the file on disk.
use super::*;
use drc::{Item, Kind, Rules, layer};
const BLOCKED: &str = "Ruta bloqueada por cobre, taladros, borde o exclusiones";
const GRID: &str = "BGA · se requieren filas y columnas con paso mínimo de 0.1 mm";

fn csv_row(row: &str) -> Result<Vec<String>, String> {
    let mut fields = vec![];
    let mut field = String::new();
    let mut chars = row.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(field.trim().to_owned());
                field.clear()
            }
            _ => field.push(c),
        }
    }
    if quoted {
        return Err("CSV · comillas sin cerrar".into());
    }
    fields.push(field.trim().to_owned());
    Ok(fields)
}
fn grid(pads: &[Value]) -> Result<[(f64, f64, f64); 2], String> {
    let mut result = [(0., 0., 0.); 2];
    for (i, key) in ["x_mm", "y_mm"].iter().enumerate() {
        let mut xs = pads.iter().map(|p| num(p, key, 0.)).collect::<Vec<_>>();
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        let pitch = xs
            .windows(2)
            .map(|w| w[1] - w[0])
            .reduce(f64::min)
            .ok_or(GRID)?;
        if pitch < 0.1 - 1e-8 {
            return Err(GRID.into());
        }
        result[i] = (xs[0], xs[xs.len() - 1], pitch)
    }
    Ok(result)
}
fn footprint(csv: &str, reference: &str, d: f64, (x, y): Pt, back: bool) -> Result<Value, String> {
    if reference.trim().is_empty() || d <= 0. || csv.len() > 1024 * 1024 {
        return Err("Referencia, diámetro o tamaño de CSV inválido".into());
    }
    let mut rows = csv
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty());
    let head = csv_row(rows.next().ok_or("CSV vacío")?)?;
    let col = |key: &str| {
        head.iter()
            .position(|s| s == key)
            .ok_or("CSV · ball,x_mm,y_mm,net")
    };
    let columns = [col("ball")?, col("x_mm")?, col("y_mm")?, col("net")?];
    let mut labels = HashSet::new();
    let mut pads = vec![];
    for row in rows {
        let fields = csv_row(row)?;
        if fields.len() != head.len() || pads.len() >= 512 {
            return Err("Fila CSV inválida o más de 512 bolas".into());
        }
        let [id, x, y, n] = columns.map(|i| fields[i].as_str());
        let label = id.to_ascii_uppercase();
        let coord = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.abs() <= 10000.)
                .ok_or("Coordenada BGA inválida")
        };
        let p = (coord(x)?, coord(y)?);
        if !(1..=4).contains(&label.len())
            || !label.bytes().all(|c| c.is_ascii_alphanumeric())
            || !labels.insert(label.clone())
            || pads.iter().any(|a| pcb::mm(a) == p)
        {
            return Err(format!("Bola BGA inválida o repetida · {label}"));
        }
        pads.push(json!({"number":pads.len()+1,"label":label,"x_mm":p.0,"y_mm":p.1,"width_mm":d,"height_mm":d,"net":if n.is_empty(){"?"}else{n},"shape":"circle","drill_mm":0.,"pad_type":"smd","layers":["F.Cu"]}))
    }
    let [(l, r, _), (t, b, _)] = grid(&pads)?;
    for p in &mut pads {
        let (u, v) = pcb::mm(p);
        p["x_mm"] = json!(u - (l + r) / 2.);
        p["y_mm"] = json!(v - (t + b) / 2.)
    }
    Ok(
        json!({"reference":reference.trim(),"component_type":"BGA","footprint_name":"BGA","value":"","angle":0.,"x_mm":x,"y_mm":y,"side":if back{"B.Cu"}else{"F.Cu"},"width_mm":r-l+d+0.6,"height_mm":b-t+d+0.6,"pads":pads}),
    )
}
pub(super) struct ViaSpec<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub laser: bool,
    pub filled: bool,
    pub in_pad: bool,
    pub drill: f64,
    pub land: f64,
}
impl ViaSpec<'_> {
    fn stages(&self, names: &[&str], net: &str, p: Pt) -> Result<Vec<Value>, String> {
        let a = layer(names, self.from)?;
        let b = layer(names, self.to)?;
        if a == b || matches!(net.trim(), "" | "?") || self.drill <= 0. || self.land <= self.drill {
            return Err("Revisa la red, diámetro, taladro y capas de la vía".into());
        }
        if self.in_pad && !self.filled || self.filled && !self.laser {
            return Err("Via-in-pad requiere microvías láser rellenas".into());
        }
        let steps: Vec<[usize; 2]> = if self.filled {
            let raw = engine::stacked_laser(json!([names.len(), a, b]).to_string().as_bytes())
                .ok_or("Selecciona entrada exterior y destino interno")?;
            serde_json::from_str(&raw).map_err(|_| "Pila inválida")?
        } else {
            vec![[a, b]]
        };
        Ok(steps.into_iter().map(|[i,j]|json!({"net":net.trim(),"x_mm":p.0,"y_mm":p.1,"diameter_mm":self.land,"drill_mm":self.drill,
            "layers":&names[i.min(j)..=i.max(j)],"technology":if self.laser{"laser"}else{"mechanical"},
            "copper_filled":self.filled,"laser_entry":if self.filled{names[i]}else{""},"in_pad":self.in_pad && i==a})).collect())
    }
}

struct Plan<'a> {
    board: &'a Value,
    names: Vec<&'a str>,
    rules: Rules,
    items: Vec<Item>,
    vias: Vec<Value>,
    tracks: Vec<Value>,
}
impl<'a> Plan<'a> {
    fn new(w: &Workspace, b: &'a Value) -> Result<Self, String> {
        let names = fabrication::layers(b)?;
        if !b["outline"].is_array() {
            return Err("Define Edge.Cuts".into());
        }
        let rules = Rules::new(b, &names)?;
        let items = drc::items(w, b, &names)?;
        Ok(Self {
            board: b,
            names,
            rules,
            items,
            vias: list(b, "vias").to_vec(),
            tracks: list(b, "tracks").to_vec(),
        })
    }
    fn batch(self) -> Result<Value, String> {
        if !list(self.board, "zones").is_empty() {
            let mut b = self.board.clone();
            b["vias"] = json!(self.vias);
            b["tracks"] = json!(self.tracks);
            fabrication::fills(&b)?;
        }
        Ok(json!({"routing_batch":{"tracks":self.tracks,"vias":self.vias}}))
    }
    fn append(
        &mut self,
        stages: Vec<Value>,
        tracks: Vec<Value>,
        dogbone: bool,
    ) -> Result<bool, String> {
        let mut extra = vec![];
        for (k, v) in stages.iter().enumerate() {
            let item = Item::via(self.board, &self.names, v, self.vias.len() + k)?;
            if !self.rules.accepts(&item, &self.items) || !self.rules.accepts(&item, &extra) {
                return Ok(false);
            }
            if dogbone
                && self.items.iter().any(|o| {
                    o.kind == Kind::Pad
                        && o.obj.span & item.obj.span != 0
                        && drc::touch(&o.obj.shape, &item.obj.shape, item.gap - 1e-8)
                })
            {
                return Ok(false);
            }
            extra.push(item)
        }
        for (k, t) in tracks.iter().enumerate() {
            let item = Item::track(self.board, &self.names, t, self.tracks.len() + k)?;
            if !self.rules.accepts(&item, &self.items) || !self.rules.accepts(&item, &extra) {
                return Ok(false);
            }
            extra.push(item)
        }
        self.vias.extend(stages);
        self.tracks.extend(tracks);
        self.items.extend(extra);
        Ok(true)
    }
    fn ball(
        &mut self,
        fp: &Value,
        pad: &Value,
        spec: &ViaSpec,
        width: f64,
        req: &Value,
    ) -> Result<bool, String> {
        let net = string(pad, "net");
        let candidates = engine::pcb_bga(req.to_string().as_bytes()).ok_or(GRID)?;
        let plans: Vec<Value> = serde_json::from_str(&candidates).map_err(|_| GRID)?;
        for candidate in plans {
            let path = |key: &str| -> Result<Vec<Pt>, String> {
                Ok(points(&candidate, key)?
                    .into_iter()
                    .map(|p| pcb::place(fp, p))
                    .collect())
            };
            let entry = path("entry")?;
            let exit = path("exit")?;
            let p = *entry.last().ok_or(GRID)?;
            let stages = spec.stages(&self.names, net, p)?;
            let trace = |layer: &str, pts: Vec<Pt>| json!({"net":net,"layer":layer,"width_mm":width,"points":pts});
            let mut tracks = vec![];
            if !spec.in_pad {
                tracks.push(trace(spec.from, entry))
            }
            tracks.push(trace(spec.to, exit));
            if self.append(stages, tracks, !spec.in_pad)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Workspace {
    pub(super) fn import_bga(
        &mut self,
        csv: &str,
        reference: &str,
        d: f64,
        p: Pt,
        back: bool,
    ) -> Result<(), String> {
        let fp = footprint(csv, reference, d, p, back)?;
        let b = self.effective_board()?;
        let n = list(&b, "footprints").len();
        if list(&b, "footprints")
            .iter()
            .any(|f| f["reference"] == fp["reference"])
        {
            return Err("Referencia duplicada".into());
        }
        let [l, t, r, bottom] = self.board_outline()?;
        let (dx, dy) = (
            num(&fp, "width_mm", 0.) / 2.,
            num(&fp, "height_mm", 0.) / 2.,
        );
        if p.0 - dx < l || p.0 + dx > r || p.1 - dy < t || p.1 + dy > bottom {
            return Err("BGA fuera de la placa".into());
        }
        self.commit_board_settings(json!({"output_connector":fp}))?;
        self.select_footprint_at(Some(n));
        self.status = reference.into();
        Ok(())
    }
    pub(super) fn insert_span(&mut self, spec: ViaSpec, net: &str, p: Pt) -> Result<(), String> {
        let b = self.effective_board()?;
        let mut plan = Plan::new(self, &b)?;
        let stages = spec.stages(&plan.names, net, p)?;
        if !plan.append(stages, vec![], false)? {
            return Err(BLOCKED.into());
        }
        self.commit_board_settings(plan.batch()?)?;
        self.status = format!("{net} · {} → {}", spec.from, spec.to);
        Ok(())
    }
    pub(super) fn escape(
        &mut self,
        destination: &str,
        width: f64,
        laser: bool,
        in_pad: bool,
        partial: bool,
    ) -> Result<(), String> {
        if width <= 0. || in_pad && !laser {
            return Err("Revisa el ancho o la opción láser".into());
        }
        let b = self.effective_board()?;
        let mut plan = Plan::new(self, &b)?;
        let [index] = self.footprint_selection().collect::<Vec<_>>()[..] else {
            return Err("Selecciona una huella BGA".into());
        };
        let fp = &b["footprints"][index];
        let side = fp["side"].as_str().unwrap_or("F.Cu");
        let mut pads = list(fp, "pads")
            .iter()
            .filter(|p| p["pad_type"] == "smd" && list(p, "layers").iter().any(|l| l == "F.Cu"))
            .cloned()
            .collect::<Vec<_>>();
        if pads.len() < 4 {
            return Err(GRID.into());
        }
        let [(l, r, px), (t, bottom, py)] = grid(&pads)?;
        let (dx, dy) = (num(fp, "width_mm", 0.) / 2., num(fp, "height_mm", 0.) / 2.);
        let bounds = [
            (l - px / 2.).min(-dx),
            (t - py / 2.).min(-dy),
            (r + px / 2.).max(dx),
            (bottom + py / 2.).max(dy),
        ];
        let edge = |p: &Value| {
            let (x, y) = pcb::mm(p);
            (x - bounds[0])
                .min(bounds[2] - x)
                .min(y - bounds[1])
                .min(bounds[3] - y)
        };
        pads.sort_by(|a, b| edge(a).total_cmp(&edge(b)));
        let mut failed = vec![];
        let mut done = 0;
        for pad in pads {
            let net = string(&pad, "net");
            if matches!(net, "" | "?") {
                continue;
            }
            let p = pcb::place(fp, pcb::mm(&pad));
            let active = if in_pad { destination } else { side };
            if plan.items.iter().any(|o| {
                matches!(o.kind, Kind::Track(_))
                    && o.obj.shape.net == net
                    && o.obj.shape.layer == active
                    && o.obj.shape.contains(p, o.obj.shape.width / 2.)
            }) && (!in_pad
                || plan.vias.iter().any(|v| {
                    v["in_pad"] == true && v["net"] == net && distance(p, pcb::mm(v)) < 1e-8
                }))
            {
                continue;
            }
            let width = width.max(via::rule(&b, net, "min_track_width_mm", 0.2)?);
            let drill = if laser {
                0.15
            } else {
                0.3f64.max(via::rule(&b, net, "min_drill_mm", 0.3)?)
            };
            let land = if in_pad {
                0.27f64.min(num(&pad, "width_mm", 0.).min(num(&pad, "height_mm", 0.)) - 0.002)
            } else if laser {
                0.30
            } else {
                drill + 0.4
            };
            let spec = ViaSpec {
                from: side,
                to: destination,
                laser,
                in_pad,
                filled: in_pad,
                drill,
                land,
            };
            let req = json!({"pad":pcb::mm(&pad),"bounds":bounds,"pitch":[px,py],"margin":px.max(py)/2.+width,"in_pad":in_pad});
            if plan.ball(fp, &pad, &spec, width, &req)? {
                done += 1
            } else {
                failed.push(format!("{} ({net})", string(&pad, "label")))
            }
        }
        let status = format!(
            "BGA · {done} escapes · {} pendientes {}",
            failed.len(),
            failed.join(", ")
        );
        if done == 0 || !partial && !failed.is_empty() {
            return Err(if failed.is_empty() {
                "Sin bolas pendientes con red".into()
            } else {
                format!("Sin aplicar · {status}")
            });
        }
        self.commit_board_settings(plan.batch()?)?;
        self.status = status;
        self.warning = !failed.is_empty();
        Ok(())
    }
}

// The original board is immutable during search. Each branch stores only changed
// objects; moves of a via and all its incident endpoints form a single branch.
#[derive(Clone)]
struct Move {
    index: usize,
    item: Item,
    raw: Value,
}
impl Plan<'_> {
    fn shifted(&self, i: usize, path: Vec<Pt>, reverse: usize) -> Option<Vec<Move>> {
        let item = &self.items[i];
        let mut changes = vec![];
        let mut trace = |index: usize, k: usize, pts: Vec<Pt>| -> Option<()> {
            let mut raw = self.tracks[k].clone();
            if raw["locked"] == true {
                return None;
            }
            raw["points"] = json!(pts);
            changes.push(Move {
                index,
                item: Item::track(self.board, &self.names, &raw, k).ok()?,
                raw,
            });
            Some(())
        };
        match item.kind {
            Kind::Track(k) => trace(i, k, path)?,
            Kind::Via(k) => {
                let mut raw = self.vias[k].clone();
                if raw["locked"] == true
                    || raw["copper_filled"] == true
                    || raw["technology"] == "laser"
                {
                    return None;
                }
                let p = pcb::mm(&raw);
                let new = path[0];
                for (j, other) in self.items.iter().enumerate() {
                    if i == j || !item.connected(other) {
                        continue;
                    }
                    let Kind::Track(n) = other.kind else {
                        return None;
                    };
                    let pts = &other.obj.shape.points;
                    let at = |q: &Pt| (distance(p, *q) < 1e-6).then_some(new);
                    let (start, end) = (at(pts.first()?), at(pts.last()?));
                    if start.is_none() && end.is_none() {
                        return None;
                    }
                    let result = engine::pcb_move_end(
                        json!({"path":pts,"start":start,"end":end})
                            .to_string()
                            .as_bytes(),
                    )?;
                    let options: Vec<Vec<Pt>> = serde_json::from_str(&result).ok()?;
                    trace(j, n, options.get(reverse)?.clone())?;
                }
                raw["x_mm"] = json!(new.0);
                raw["y_mm"] = json!(new.1);
                changes.push(Move {
                    index: i,
                    item: Item::via(self.board, &self.names, &raw, k).ok()?,
                    raw,
                })
            }
            _ => return None,
        }
        Some(changes)
    }
    fn push(&self, route: &Item, moves: &mut Vec<Move>, budget: &mut usize, depth: usize) -> bool {
        if depth > 10 || *budget == 0 {
            return false;
        }
        let mut obstacle = None;
        for m in moves.iter() {
            if self.rules.outside(&m.item)
                || self.rules.excluded(&m.item)
                || m.item.conflict(route).is_some()
            {
                return false;
            }
            for (i, old) in self.items.iter().enumerate() {
                if i == m.index {
                    continue;
                }
                let changed = moves.iter().find(|n| n.index == i);
                let other = changed.map_or(old, |n| &n.item);
                if self.items[m.index].connected(old) != m.item.connected(other) {
                    return false;
                }
                // Keep a micron of rounding headroom for displaced copper.
                let mut guard = m.item.gap.max(other.gap);
                guard += 0.001;
                if m.item.conflict(other).is_some()
                    || (m.item.obj.span & other.obj.span != 0
                        && m.item.obj.shape.net != other.obj.shape.net
                        && drc::touch(&m.item.obj.shape, &other.obj.shape, guard))
                {
                    if changed.is_some() || other.kind == Kind::Pad {
                        return false;
                    }
                    obstacle.get_or_insert(i);
                }
            }
        }
        for (i, other) in self.items.iter().enumerate() {
            if !moves.iter().any(|m| m.index == i) && route.conflict(other).is_some() {
                if other.kind == Kind::Pad {
                    return false;
                }
                obstacle = Some(i);
                break;
            }
        }
        let Some(i) = obstacle else { return true };
        let o = &self.items[i];
        let via = matches!(o.kind, Kind::Via(_));
        let path = if let Kind::Via(k) = o.kind {
            vec![pcb::mm(&self.vias[k])]
        } else {
            o.obj.shape.points.clone()
        };
        if path.len() > 256 {
            return false;
        }
        let Some(raw)=engine::pcb_shove(json!({"path":path,"route":route.obj.shape.points,"step":(o.gap/2.).max(0.1),"budget":3.}).to_string().as_bytes())else{return false};
        let Ok(options) = serde_json::from_str::<Vec<Value>>(&raw) else {
            return false;
        };
        for v in options {
            for reverse in 0..=usize::from(via) {
                if *budget == 0 {
                    return false;
                }
                *budget -= 1;
                let Some(changes) = points(&v, "path")
                    .ok()
                    .and_then(|p| self.shifted(i, p, reverse))
                else {
                    continue;
                };
                if changes
                    .iter()
                    .any(|c| moves.iter().any(|m| m.index == c.index))
                {
                    continue;
                }
                let n = moves.len();
                moves.extend(changes);
                if self.push(route, moves, budget, depth + 1) {
                    return true;
                }
                moves.truncate(n)
            }
        }
        false
    }
}
impl Workspace {
    pub(super) fn shove_route(&self, route: Value) -> Result<Value, String> {
        let b = self.effective_board()?;
        let mut plan = Plan::new(self, &b)?;
        let track = Item::track(&b, &plan.names, &route, plan.tracks.len())?;
        let mut moves = vec![];
        let mut budget = 4096;
        if plan.rules.outside(&track)
            || plan.rules.excluded(&track)
            || !plan.push(&track, &mut moves, &mut budget, 0)
        {
            return Err(BLOCKED.into());
        }
        let mut moved_nets = HashSet::new();
        for m in moves {
            moved_nets.insert(m.item.obj.shape.net);
            match m.item.kind {
                Kind::Via(i) => plan.vias[i] = m.raw,
                Kind::Track(i) => plan.tracks[i] = m.raw,
                _ => return Err(BLOCKED.into()),
            }
        }
        plan.tracks.push(route);
        let batch = plan.batch()?;
        if !list(&b, "zones").is_empty() {
            let mut after = b;
            after["tracks"] = batch["routing_batch"]["tracks"].clone();
            after["vias"] = batch["routing_batch"]["vias"].clone();
            let test =
                Workspace::from_bytes("trial.kpcb".into(), after.to_string().into_bytes(), false)?;
            let groups = |w: &Workspace| -> Result<_, String> {
                let mut g = vec![];
                electrical::connectivity(w, &mut g).ok_or(BLOCKED)?;
                g.retain(|(net, _)| moved_nets.contains(net));
                g.sort();
                Ok(g)
            };
            if groups(self)? != groups(&test)? || drc::check(&test).errors > 0 {
                return Err(BLOCKED.into());
            }
        }
        Ok(batch)
    }
}
impl Workspace {
    /// Try the normal direct paths first, then change layers for unresolved pairs.
    pub(super) fn auto_multilayer(&mut self) -> Result<(), String> {
        let b = self.effective_board()?;
        let mut plan = Plan::new(self, &b)?;
        let names = plan.names.clone();
        let mut layers = names.clone();
        layers.sort_by_key(|l| *l != self.track_layer);
        let width = parse_si(&self.track_width)
            .filter(|v| *v > 0.)
            .ok_or("Ancho inválido")?;
        let mut budget = 8192usize;
        let mut count = 0;
        'line: for &[a, c] in self.airwires.as_ref().ok_or("Conectividad sin resolver")? {
            let terminal = |p: Pt, name: &str| {
                self.terminal_at(p, name)
                    .filter(|(q, _)| distance(*q, p) < 1e-6)
                    .map(|(_, n)| n)
            };
            for &from in &layers {
                let Some(net) = terminal(a, from) else {
                    continue;
                };
                let width = width.max(via::rule(&b, &net, "min_track_width_mm", 0.2)?);
                let drill = 0.30f64.max(via::rule(&b, &net, "min_drill_mm", 0.30)?);
                let spec = ViaSpec {
                    from: names[0],
                    to: names[names.len() - 1],
                    laser: false,
                    filled: false,
                    in_pad: false,
                    drill,
                    land: drill + 0.40,
                };
                let trace = |name: &str, mut pts: Vec<Pt>| {
                    pts.dedup();
                    json!({"net":net,"layer":name,"width_mm":width,"points":pts})
                };
                if terminal(c, from).as_ref() == Some(&net) {
                    for path in
                        direct_paths(a, c, width + via::rule(&b, &net, "clearance_mm", 0.2)?)
                    {
                        if budget == 0 {
                            break 'line;
                        }
                        budget -= 1;
                        if plan.append(vec![], vec![trace(from, path)], false)? {
                            count += 1;
                            continue 'line;
                        }
                    }
                }
                for &to in layers.iter().filter(|&&to| to != from) {
                    let single = terminal(c, to).as_ref() == Some(&net);
                    if !single && terminal(c, from).as_ref() != Some(&net) {
                        continue;
                    }
                    let point = |t: f64| (a.0 + (c.0 - a.0) * t, a.1 + (c.1 - a.1) * t);
                    for fraction in [0.25, 0.15, 0.35, 0.10, 0.40] {
                        if budget == 0 {
                            break 'line;
                        }
                        budget -= 1;
                        let p = point(fraction);
                        let q = if single { c } else { point(1. - fraction) };
                        let mut stages = spec.stages(&names, &net, p)?;
                        let mut traces = vec![trace(from, vec![a, p]), trace(to, vec![p, q])];
                        if !single {
                            stages.extend(spec.stages(&names, &net, q)?);
                            traces.push(trace(from, vec![q, c]))
                        }
                        if plan.append(stages, traces, true)? {
                            count += 1;
                            continue 'line;
                        }
                    }
                }
            }
        }
        if count == 0 {
            return Err(BLOCKED.into());
        }
        self.commit_board_settings(plan.batch()?)?;
        self.status = format!(
            "{count} conexiones trazadas · {} pendientes",
            self.airwires
                .as_ref()
                .map_or_else(|| "—".into(), |v| v.len().to_string())
        );
        Ok(())
    }
}
pub(super) fn direct_paths(a: Pt, b: Pt, step: f64) -> Vec<Vec<Pt>> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let run = dx.abs().min(dy.abs());
    let mut paths = vec![
        vec![a, (a.0 + dx.signum() * run, a.1 + dy.signum() * run), b],
        vec![a, (b.0 - dx.signum() * run, b.1 - dy.signum() * run), b],
        vec![a, (a.0, b.1), b],
        vec![a, (b.0, a.1), b],
    ];
    for offset in [0., 1., -1., 2., -2., 4., -4., 8., -8.] {
        let x = (a.0 + b.0) / 2. + offset * step;
        let y = (a.1 + b.1) / 2. + offset * step;
        paths.push(vec![a, (x, a.1), (x, b.1), b]);
        paths.push(vec![a, (a.0, y), (b.0, y), b]);
    }
    paths
}

#[cfg(test)]
mod pcb35 {
    use super::*;
    use crate::tests::fixture;
    fn base(n: usize) -> Value {
        let mut b = Workspace::new_pcb().unwrap().effective_board().unwrap();
        b["outline"] = json!([0, 0, 30, 24]);
        b["stackup"] = stackup::defaults(n, &Value::Null);
        for i in 0..n - 1 {
            b["stackup"][i * 2 + 1]["thickness"] = json!(0.08)
        }
        b["rules"] = json!({"min_track_width_mm":0.075,"clearance_mm":0.075,"min_drill_mm":0.2,"edge_clearance_mm":0.2});
        b
    }
    fn open(b: Value) -> Workspace {
        Workspace::from_bytes(
            "route.kpcb".into(),
            json!({"board":b,"format":"nodalab-pcb","version":"1.0"})
                .to_string()
                .into_bytes(),
            false,
        )
        .unwrap()
    }
    fn csv(p: f64) -> String {
        let mut data = "ball,x_mm,y_mm,net\n".to_string();
        for i in 0..4 {
            for j in 0..4 {
                data += &format!(
                    "{}{},{},{},N{i}{j}\n",
                    (65u8 + i) as char,
                    j + 1,
                    p * j as f64,
                    p * i as f64
                )
            }
        }
        data
    }
    #[test]
    fn both_faces_stacks_and_dogbones() {
        for (name, back, stack, destination) in [
            ("front35", false, true, "In2.Cu"),
            ("back35", true, true, "In3.Cu"),
            ("dog35", false, false, "In1.Cu"),
        ] {
            let mut b = base(if stack { 6 } else { 4 });
            if !stack {
                b["rules"]["clearance_mm"] = json!(0.1);
                b["rules"]["min_track_width_mm"] = json!(0.1)
            }
            let mut w = open(b);
            w.import_bga(
                &csv(if stack { 0.50 } else { 0.8 }),
                "U1",
                if stack { 0.28 } else { 0.32 },
                (15., 12.),
                back,
            )
            .unwrap();
            let before = w.bytes().unwrap();
            w.escape(
                destination,
                if stack { 0.075 } else { 0.125 },
                true,
                stack,
                false,
            )
            .unwrap();
            let b = w.effective_board().unwrap();
            assert_eq!(list(&b, "vias").len(), if stack { 32 } else { 16 });
            assert_eq!(list(&b, "tracks").len(), if stack { 16 } else { 32 });
            let report = drc::check(&w);
            assert_eq!((report.errors, report.warnings), (0, 0), "{}", report.text);
            let escaped = &b["tracks"][if stack { 0 } else { 1 }];
            let tip = *points(escaped, "points").unwrap().last().unwrap();
            assert_eq!(
                w.terminal_at(tip, destination),
                Some((tip, string(escaped, "net").to_owned()))
            );
            let saved = w.bytes().unwrap();
            fixture(&format!("{name}.kpcb"), &saved);
            for (format, suffix) in [
                (ExportFormat::Gerber, "zip"),
                (ExportFormat::Odb, "tgz"),
                (ExportFormat::Ipc, "ipc"),
            ] {
                let bytes = fabrication::export(&b, format).unwrap();
                if suffix == "ipc" {
                    assert!(String::from_utf8_lossy(&bytes).contains("U1    -D4"))
                }
                fixture(&format!("{name}.{suffix}"), &bytes)
            }
            let mut restored =
                Workspace::from_bytes("reopened.kpcb".into(), saved.clone(), false).unwrap();
            assert!(!restored.board_check().1, "{}", restored.board_check().0);
            restored.select_footprint_at(Some(0));
            assert!(
                restored
                    .escape(destination, 0.125, true, stack, false)
                    .is_err()
            );
            assert_eq!(restored.bytes().unwrap(), saved);
            w.handle(Event::Undo).unwrap();
            assert_eq!(w.bytes().unwrap(), before);
            w.handle(Event::Redo).unwrap();
            assert_eq!(w.bytes().unwrap(), saved)
        }
    }
    #[test]
    fn csv_and_blocked_escape_are_transactional() {
        let mut b = base(4);
        b["zones"] = json!([{"points":[[1,1],[29,1],[29,23],[1,23]],"keepout":true,"layer":"In1.Cu","net":"?"}]);
        let mut w = open(b);
        assert!(
            w.import_bga(&(csv(0.8) + "A1,6,6,N33\n"), "U1", 0.32, (15., 12.), false)
                .is_err()
        );
        w.import_bga(&csv(0.8), "U1", 0.32, (15., 12.), false)
            .unwrap();
        let saved = w.bytes().unwrap();
        assert!(w.escape("In1.Cu", 0.125, true, false, false).is_err());
        assert_eq!(w.bytes().unwrap(), saved);
    }
    fn spec() -> ViaSpec<'static> {
        ViaSpec {
            from: "F.Cu",
            to: "In1.Cu",
            drill: 0.15,
            land: 0.30,
            filled: false,
            laser: true,
            in_pad: false,
        }
    }
    #[test]
    fn laser_depth_ring_span_landing_and_treatment() {
        let mut b = base(4);
        b["stackup"][1]["thickness"] = json!(0.20);
        let mut w = open(b);
        assert!(
            w.insert_span(spec(), "A", (4., 6.))
                .unwrap_err()
                .contains("depth")
        );
        let mut w = open(base(4));
        for bad in [
            ViaSpec {
                land: 0.2,
                ..spec()
            },
            ViaSpec {
                to: "In2.Cu",
                ..spec()
            },
            ViaSpec {
                filled: true,
                in_pad: true,
                ..spec()
            },
        ] {
            assert!(w.insert_span(bad, "A", (4., 6.)).is_err())
        }
        w.insert_span(spec(), "A", (4., 6.)).unwrap();
        assert!(!w.board_check().1, "{}", w.board_check().0);
        assert!(w.insert_span(spec(), "A", (4., 6.)).is_err());
        w.insert_span(
            ViaSpec {
                from: "In1.Cu",
                to: "In2.Cu",
                laser: false,
                land: 0.7,
                drill: 0.3,
                ..spec()
            },
            "B",
            (7., 7.),
        )
        .unwrap();
        assert!(!w.board_check().1);
    }
    fn trace(n: &str, y: f64) -> Value {
        json!({"net":n,"layer":"F.Cu","width_mm":0.25,"points":[[2.,y],[23.,y]]})
    }
    fn pad(n: &str, x: f64, y: f64, side: &str) -> Value {
        json!({"reference":format!("J{x}"),"side":side,"x_mm":x,"y_mm":y,"pads":[{"number":1,"width_mm":0.25,"height_mm":0.25,"net":n,"pad_type":"smd","layers":["F.Cu"]}]})
    }
    #[test]
    fn shove_multiple_traces_fixed_ends_and_undo() {
        let mut b = base(2);
        b["rules"]["clearance_mm"] = json!(0.2);
        b["tracks"] = json!([trace("B", 5.4), trace("C", 5.95)]);
        b["footprints"] = json!([
            pad("A", 4., 5., "F.Cu"),
            pad("A", 21., 5., "F.Cu"),
            pad("B", 2., 5.4, "F.Cu"),
            pad("B", 23., 5.4, "F.Cu"),
            pad("C", 2., 5.95, "F.Cu"),
            pad("C", 23., 5.95, "F.Cu")
        ]);
        let mut w = open(b.clone());
        let before = w.bytes().unwrap();
        w.handle(Event::Mode(Mode::Track)).unwrap();
        w.width = "0.25".into();
        w.layer = "F.Cu".into();
        w.click((4., 5.)).unwrap();
        assert!(w.click((21., 5.)).is_err());
        w.shove = true;
        w.click((21., 5.)).unwrap();
        let after = w.effective_board().unwrap();
        assert_eq!(list(&after, "tracks").len(), 3);
        for i in 0..2 {
            let pts = points(&after["tracks"][i], "points").unwrap();
            assert!(pts.len() > 2);
            assert_eq!(pts[0].0, 2.);
            assert_eq!(pts.last().unwrap().0, 23.)
        }
        assert!(!w.board_check().1, "{}", w.board_check().0);
        w.handle(Event::Undo).unwrap();
        assert_eq!(before, w.bytes().unwrap());
        b["tracks"][0]["locked"] = json!(true);
        assert!(
            open(b)
                .shove_route(
                    json!({"net":"A","layer":"F.Cu","width_mm":0.25,"points":[[4,5],[21,5]]})
                )
                .is_err()
        )
    }
    #[test]
    fn shove_via_preserves_both_layers() {
        let mut b = base(2);
        b["rules"]["clearance_mm"] = json!(0.2);
        b["vias"] = json!([{"x_mm":12,"y_mm":6.4,"net":"B","drill_mm":0.3,"diameter_mm":0.7,"layers":["F.Cu","B.Cu"]}]);
        b["tracks"] = json!([{"net":"B","layer":"F.Cu","width_mm":0.25,"points":[[12,11],[12,6.4]]},{"net":"B","layer":"B.Cu","width_mm":0.25,"points":[[12,6.4],[19,9]]}]);
        let mut w = open(b);
        let batch = w
            .shove_route(json!({"net":"A","layer":"F.Cu","width_mm":0.25,"points":[[4,6],[20,6]]}))
            .unwrap();
        w.commit_board_settings(batch).unwrap();
        let b = w.effective_board().unwrap();
        let p = pcb::mm(&b["vias"][0]);
        assert_ne!(p, (12., 6.4));
        assert_eq!(
            *points(&b["tracks"][0], "points").unwrap().last().unwrap(),
            p
        );
        assert_eq!(points(&b["tracks"][1], "points").unwrap()[0], p);
        assert_eq!(drc::check(&w).errors, 0)
    }
    #[test]
    fn multilayer_autoroute_connects_opposing_smd_pads() {
        let mut b = base(4);
        b["footprints"] = json!([pad("A", 5., 6., "F.Cu"), pad("A", 20., 8., "B.Cu")]);
        let mut w = open(b);
        assert_eq!(w.airwires.as_ref().unwrap().len(), 1);
        w.auto_multilayer().unwrap();
        assert_eq!(w.vias_now().count(), 1);
        assert!(!w.board_check().1, "{}", w.board_check().0);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.vias_now().count(), 0)
    }
    #[test]
    fn drc_holes_short_edge_gap_keepout_and_unrouted() {
        let mut b = base(4);
        b["tracks"] = json!([
            trace("A", 0.1),
            trace("B", 0.25),
            trace("C", 0.56),
            trace("D", 9.)
        ]);
        b["vias"] = json!([{"x_mm":6.0,"y_mm":6.0,"net":"B","drill_mm":0.1,"diameter_mm":0.3},{"x_mm":6.1,"y_mm":6.0,"net":"B","drill_mm":0.2,"diameter_mm":0.6}]);
        b["footprints"] = json!([pad("A", 5., 6., "F.Cu"), pad("A", 20., 8., "B.Cu")]);
        b["zones"] =
            json!([{"points":[[4,8],[5,8],[5,11],[4,11]],"keepout":true,"layer":"F.Cu","net":"?"}]);
        let mut w = open(b);
        w.event(Event::Check);
        assert!(w.error);
        for key in [
            "short",
            "clearance ·",
            "via-geometry",
            "drill-clearance",
            "edge",
            "keepout",
            "dangling",
        ] {
            assert!(w.status.contains(key), "{}", w.status)
        }
    }
    #[test]
    fn dialogs_apply_rules_csv_and_escape_without_editing_json() {
        let mut b = base(4);
        b["rules"]["nets"]["aux"] = json!({"min_track_width_mm":0.4});
        let mut w = open(b);
        let mut file = tempfile::NamedTempFile::new().unwrap();
        use std::io::Write;
        let data = csv(0.8);
        fixture("grid35.csv", data.as_bytes());
        file.write_all(data.as_bytes()).unwrap();
        use BoardAction::*;
        for a in [
            Open(BoardTool::Limits),
            Field(0, "0,1".into()),
            Field(1, "0.10".into()),
            Apply,
            Open(BoardTool::Bga),
            Field(4, file.path().display().to_string()),
            Apply,
            Open(BoardTool::Escape),
            Field(1, "0.125".into()),
            Apply,
        ] {
            w.event(Event::BoardTool(a));
            assert!(!w.error, "{}", w.status)
        }
        assert!(w.board_tool.is_none());
        let b = w.effective_board().unwrap();
        assert_eq!(b["rules"]["clearance_mm"], 0.1);
        assert_eq!(b["rules"]["nets"]["aux"]["min_track_width_mm"], 0.4);
        assert_eq!(list(&b, "tracks").len(), 32);
        let mut changed = b.clone();
        let mut next = b["stackup"].clone();
        next[1]["thickness"] = json!(0.30);
        assert!(stackup::apply(&mut changed, &next).is_err());
        assert_eq!(changed, b);
        assert!(!w.board_check().1, "{}", w.board_check().0)
    }
    #[test]
    fn keepouts_and_filled_planes_have_distinct_connectivity() {
        let mut b = base(2);
        b["footprints"] = json!([pad("VDD", 4., 4., "F.Cu"), pad("VDD", 22., 18., "F.Cu")]);
        let mut w = open(b);
        w.event(Event::Check);
        assert!(
            !w.error && w.warning && w.status.contains("unrouted · VDD"),
            "{}",
            w.status
        );
        for a in [
            BoardAction::Open(BoardTool::Zone),
            BoardAction::Field(1, "VDD".into()),
            BoardAction::Toggle(0, false),
            BoardAction::Apply,
        ] {
            w.event(Event::BoardTool(a))
        }
        assert!(!w.board_check().1, "{}", w.board_check().0);
        w.event(Event::Undo);
        assert!(w.board_check().1)
    }
    #[test]
    fn invalid_stack_interface_is_not_a_drill_exception() {
        let mut w = open(base(6));
        w.insert_span(
            ViaSpec {
                filled: true,
                to: "In2.Cu",
                ..spec()
            },
            "SIG",
            (8., 8.),
        )
        .unwrap();
        let mut b = w.effective_board().unwrap();
        assert_eq!(drc::check(&w).errors, 0);
        b["vias"][1]["laser_entry"] = json!("In2.Cu");
        let bad = open(b);
        let r = drc::check(&bad);
        assert!(
            r.errors > 0 && r.text.contains("drill-clearance"),
            "{}",
            r.text
        );
        fixture("conflict35.kpcb", &bad.bytes().unwrap());
    }
    #[test]
    fn partial_escape_requires_opt_in() {
        let mut b = base(6);
        b["zones"] = json!([{"points":[[14.1,11.1],[14.4,11.1],[14.4,11.4],[14.1,11.4]],"keepout":true,"layer":"In2.Cu","net":"?"}]);
        let mut w = open(b);
        w.import_bga(&csv(0.5), "U1", 0.28, (15., 12.), false)
            .unwrap();
        let before = w.bytes().unwrap();
        assert!(
            w.escape("In2.Cu", 0.075, true, true, false)
                .unwrap_err()
                .contains("A1")
        );
        assert_eq!(before, w.bytes().unwrap());
        w.escape("In2.Cu", 0.075, true, true, true).unwrap();
        assert!(w.status.contains("A1"));
        assert_eq!(w.vias_now().count(), 30);
        w.event(Event::Undo);
        assert_eq!(before, w.bytes().unwrap())
    }
}
