// SPDX-License-Identifier: MIT
//! Conductors use one bit per physical layer. A through pad or a via is one
//! connected object; a track on a different layer only joins through that span.
use super::*;

#[derive(Clone)]
pub(super) struct Object {
    pub(super) span: u16,
    pub(super) shape: Shape,
    pub(super) drill: f64,
}
pub(super) fn lands(w: &Workspace, layers: &[&str]) -> Result<Vec<Object>, String> {
    let bit = |layer: &str| {
        layers
            .iter()
            .position(|&l| l == layer)
            .map(|i| 1u16 << i)
            .ok_or_else(|| format!("Capa fuera del apilado: {layer}"))
    };
    let all = ((1u32 << layers.len()) - 1) as u16;
    let mut result = vec![];
    for (i, fp) in w.live_footprints() {
        let mut moved = fp.clone();
        let (x, y) = w.place_footprint(i, fp, (0., 0.));
        moved["x_mm"] = json!(x);
        moved["y_mm"] = json!(y);
        for pad in list(fp, "pads") {
            let npth = pad["pad_type"] == "npth";
            let drill = num(pad, "drill_mm", 0.);
            let mut span = 0u16;
            for l in list(pad, "layers") {
                span |= match (l.as_str(), fp["side"] == "B.Cu") {
                    (Some("F.Cu"), true) => bit("B.Cu")?,
                    (Some("B.Cu"), true) => 1,
                    (Some("*.Cu"), _) => all,
                    _ => bit(l.as_str().unwrap_or(""))?,
                }
            }
            if npth || (drill > 0. && (span == 0 || (span & 1 != 0 && span & bit("B.Cu")? != 0))) {
                span = all
            }
            if span == 0 {
                span = bit(fp["side"].as_str().unwrap_or("F.Cu"))?
            }
            let pts = if npth {
                let (x, y) = pcb::place(&moved, pcb::mm(pad));
                pcb::oval(x, y, drill, drill)
            } else {
                pcb::pad_outline(&moved, pad)
            };
            let mut shape = Shape::new("Pads", pts, WHITE, 0., true);
            shape.pad = !npth;
            if !npth {
                shape.net = string(pad, "net").into()
            }
            shape.label = format!("{}.{}", string(fp, "reference"), pad["number"]);
            result.push(Object { span, shape, drill });
        }
    }
    for (i, v) in w.vias_now().enumerate() {
        let mut span = 0;
        for l in list(v, "layers") {
            span |= bit(l.as_str().unwrap_or(""))?
        }
        if span == 0 {
            span = all
        }
        let [mut shape, _] = pcb::via_shapes(v);
        shape.label = format!("Via #{}", i + 1);
        result.push(Object {
            span,
            shape,
            drill: num(v, "drill_mm", 0.3),
        });
    }
    Ok(result)
}

pub(super) fn conductors(w: &Workspace, layers: &[&str]) -> Result<Vec<Object>, String> {
    let mut result = lands(w, layers)?;
    let bit = |layer: &str| {
        layers
            .iter()
            .position(|&l| l == layer)
            .map(|i| 1u16 << i)
            .ok_or_else(|| format!("Capa fuera del apilado: {layer}"))
    };
    for (i, t) in w.tracks_now().enumerate() {
        let mut shape = pcb::path(t, false)?;
        shape.label = format!("{} #{}", shape.layer, i + 1);
        result.push(Object {
            span: bit(&shape.layer)?,
            shape,
            drill: 0.,
        });
    }
    Ok(result)
}

pub(super) fn airwires(w: &Workspace) -> Option<Vec<[Pt; 2]>> {
    connectivity(w, &mut vec![])
}
pub(super) fn connectivity(
    w: &Workspace,
    groups: &mut Vec<(String, Vec<usize>)>,
) -> Option<Vec<[Pt; 2]>> {
    let layers = fabrication::layers(w.board()).ok()?;
    let conductors = conductors(w, &layers).ok()?;
    let mut objects = Vec::new();
    for obj in &conductors {
        objects.push((obj.span, &obj.shape))
    }
    for s in w.pours.as_ref().ok()? {
        let layer = layers.iter().position(|&l| l == s.layer)?;
        objects.push((1u16 << layer, s))
    }
    let mut by_net = BTreeMap::<&str, Vec<(u16, &Shape)>>::new();
    for (span, s) in objects {
        if !matches!(s.net.as_str(), "" | "?") {
            by_net.entry(&s.net).or_default().push((span, s))
        }
    }
    let mut pending = vec![];
    let mut budget = 4_000_000usize;
    for (net, objects) in &by_net {
        let mut parent: Vec<_> = (0..objects.len()).collect();
        fn root(p: &mut [usize], mut n: usize) -> usize {
            while p[n] != n {
                p[n] = p[p[n]];
                n = p[n];
            }
            n
        }
        for (i, &(a_mask, a)) in objects.iter().enumerate() {
            budget = budget.checked_sub(i)?;
            for (j, &(b_mask, b)) in objects[..i].iter().enumerate() {
                if a_mask & b_mask == 0 {
                    continue;
                }
                let d = (a.width + b.width) * 0.5;
                if (0..2)
                    .any(|p| a.bounds[p] > b.bounds[p + 2] + d || b.bounds[p] > a.bounds[p + 2] + d)
                {
                    continue;
                }
                budget = budget.checked_sub(a.points.len().checked_mul(b.points.len())?)?;
                let cross =
                    |p: Pt, q: Pt, r: Pt| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
                if a.points.iter().any(|&p| b.contains(p, d))
                    || b.points.iter().any(|&p| a.contains(p, d))
                    || a.points.windows(2).any(|u| {
                        b.points.windows(2).any(|v| {
                            cross(u[0], u[1], v[0]) * cross(u[0], u[1], v[1]) < 0.
                                && cross(v[0], v[1], u[0]) * cross(v[0], v[1], u[1]) < 0.
                        })
                    })
                {
                    let l = root(&mut parent, i);
                    let r = root(&mut parent, j);
                    parent[r] = l;
                }
            }
        }
        let mut sets = BTreeMap::<usize, Vec<usize>>::new();
        for (i, (_, s)) in objects.iter().enumerate() {
            if s.pad {
                sets.entry(root(&mut parent, i)).or_default().push(i);
            }
        }
        for set in sets.into_values() {
            groups.push((net.to_string(), set))
        }
        let mut seen = HashSet::new();
        let mut first = None;
        for (i, (_, s)) in objects.iter().enumerate() {
            if s.pad && seen.insert(root(&mut parent, i)) {
                let [x, y, u, v] = s.bounds;
                let p = ((x + u) / 2., (y + v) / 2.);
                if let Some(start) = first {
                    pending.push([start, p]);
                } else {
                    first = Some(p);
                }
            }
        }
    }
    Some(pending)
}

impl Workspace {
    fn route_record(
        &self,
        net: &str,
        layer: &str,
        width: f64,
        mut path: Vec<Pt>,
        pending: &[Shape],
    ) -> Result<(Value, Shape), String> {
        path.dedup();
        let raw = json!({"points":path,"layer":layer,"net":net,"width_mm":width});
        let shape = pcb::path(&raw, false)?;
        self.validate_track(&shape, &shape)?;
        let gap = via::rule(self.board(), net, "clearance_mm", 0.2)?;
        for other in pending.iter().filter(|s| s.layer == layer && s.net != net) {
            let space = gap.max(via::rule(self.board(), &other.net, "clearance_mm", 0.2)?);
            if tracks::touches(&shape, other, space - 1e-8) {
                return Err("Insufficient clearance / Separación insuficiente".into());
            }
        }
        Ok((raw, shape))
    }
    fn add_routes(&mut self, records: Vec<Value>) -> Result<(), String> {
        if records.is_empty() {
            return Err("No clear route / No se encontró una ruta libre".into());
        }
        let count = records.len();
        self.commit_board_settings(json!({"routed_tracks":records}))?;
        self.status = format!(
            "+{count} tracks · {} pendientes",
            self.airwires
                .as_ref()
                .map_or_else(|| "—".to_owned(), |s| s.len().to_string())
        );
        Ok(())
    }

    pub(super) fn autoroute(&mut self) -> Result<(), String> {
        let mut lines = self
            .airwires
            .clone()
            .ok_or("Connectivity unavailable / Conectividad no disponible")?;
        if lines.is_empty() {
            return Err("No pending connections / Sin conexiones pendientes".into());
        }
        lines.sort_by(|[a, b], [c, d]| distance(*a, *b).total_cmp(&distance(*c, *d)));
        let mut layers = fabrication::layers(self.board())?;
        layers.sort_by_key(|&l| l != self.track_layer);
        let width = parse_si(&self.track_width)
            .filter(|v| *v > 0.)
            .ok_or("Invalid width / Ancho inválido")?;
        let mut records = vec![];
        let mut pending = vec![];
        let mut attempts = 0;
        'next: for [a, b] in lines {
            for &layer in &layers {
                let Some((p, net)) = self.terminal_at(a, layer) else {
                    continue;
                };
                let Some((q, other)) = self.terminal_at(b, layer) else {
                    continue;
                };
                if net != other || distance(a, p) > 1e-6 || distance(b, q) > 1e-6 {
                    continue;
                }
                let w = width.max(via::rule(self.board(), &net, "min_track_width_mm", 0.2)?);
                let step = w + via::rule(self.board(), &net, "clearance_mm", 0.2)?;
                for path in super::routing::direct_paths(a, b, step) {
                    attempts += 1;
                    if attempts > 4096 {
                        break 'next;
                    }
                    if let Ok((raw, s)) = self.route_record(&net, layer, w, path, &pending) {
                        records.push(raw);
                        pending.push(s);
                        continue 'next;
                    }
                }
            }
        }
        self.add_routes(records)
    }

    pub(super) fn pair(
        &mut self,
        layer: &str,
        nets: [&str; 2],
        width: f64,
        gap: f64,
    ) -> Result<(), String> {
        if nets[0] == nets[1] || width <= 0. || gap <= 0. {
            return Err("Check nets, width and gap / Revisa redes, ancho y separación".into());
        }
        let mut start = [(0., 0.); 2];
        let mut finish = start;
        for (i, net) in nets.iter().enumerate() {
            let mut pins = vec![];
            for (index, fp) in self.live_footprints() {
                for pad in list(fp, "pads")
                    .iter()
                    .filter(|p| p["net"] == *net && p["pad_type"] != "npth")
                {
                    let p = self.place_footprint(index, fp, pcb::mm(pad));
                    if self.terminal_at(p, layer).is_some_and(|(_, n)| n == *net) {
                        pins.push(p)
                    }
                }
            }
            let [a, b] = pins.as_slice() else {
                return Err("Each net needs two pads on this layer / Cada red requiere dos pads en esta capa".into());
            };
            if gap < via::rule(self.board(), net, "clearance_mm", 0.2)? {
                return Err("Gap below minimum / Separación por debajo del mínimo".into());
            }
            if self.airwires.as_ref().is_none_or(|v| {
                !v.iter()
                    .any(|[p, q]| distance(*a, *p) < 1e-6 && distance(*b, *q) < 1e-6)
            }) {
                return Err("Check pending endpoints / Revisa las conexiones pendientes".into());
            }
            start[i] = *a;
            finish[i] = *b;
        }
        if distance(start[0], start[1]) > distance(start[0], finish[1]) {
            std::mem::swap(&mut start[1], &mut finish[1])
        }
        let req = json!({"start":start,"finish":finish,"waypoints":[],"pitch":width+gap});
        let reply =
            engine::pcb_pair(req.to_string().as_bytes()).ok_or("Invalid differential pair")?;
        let paths = serde_json::from_str::<Result<[Vec<Pt>; 2], String>>(&reply)
            .map_err(|e| e.to_string())??;
        let mut records = vec![];
        let mut pending = vec![];
        for (net, line) in nets.into_iter().zip(paths) {
            let (raw, s) = self.route_record(net, layer, width, line, &pending)?;
            if pending.iter().any(|t| tracks::touches(&s, t, gap - 1e-8)) {
                return Err("Pair gap / Separación del par insuficiente".into());
            }
            records.push(raw);
            pending.push(s);
        }
        self.add_routes(records)
    }
}
