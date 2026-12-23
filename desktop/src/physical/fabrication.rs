// SPDX-License-Identifier: MIT
//! Fabrication works in board coordinates until each output transform.
use super::*;
mod jobs;
use engine::{Drill, PlotPoint, PlotShape};
use std::fmt::Write;

const INVALID: &str = "Invalid PCB geometry / Geometría de PCB inválida";
const OUTSIDE: &str = "Geometry outside Edge.Cuts / Geometría fuera del contorno";
pub(super) fn layers(b: &Value) -> Result<Vec<&str>, String> {
    if b.get("stackup").is_none() {
        return Ok(vec!["F.Cu", "B.Cu"]);
    }
    nodalab_engine::validate_physical_pcb_stack(b["stackup"].to_string().as_bytes())
        .ok_or("Invalid stackup")?;
    Ok(list(b, "stackup")
        .iter()
        .step_by(2)
        .map(|l| string(l, "name"))
        .collect())
}

pub(super) fn via_geometry(
    b: &Value,
    layers: &[&str],
    v: &Value,
) -> Result<(Vec<usize>, Hole), String> {
    let n = layers.len();
    let index = |l: &str| {
        layers
            .iter()
            .position(|&name| name == l)
            .ok_or("Invalid via layer / Capa de vía inválida")
    };
    let mut ids = if v["layers"].is_null() {
        (0..n).collect::<Vec<_>>()
    } else {
        list(v, "layers")
            .iter()
            .map(|l| index(l.as_str().unwrap_or("")))
            .collect::<Result<Vec<_>, _>>()?
    };
    ids.sort_unstable();
    if ids.len() < 2 || !ids.windows(2).all(|p| p[0] + 1 == p[1]) {
        return Err("Invalid via span / Tramo de vía inválido".into());
    }
    let first = ids[0] + 1;
    let last = ids[ids.len() - 1] + 1;
    let through = first == 1 && last == n;
    let p = pcb::mm(v);
    let d = num(v, "drill_mm", 0.3);
    let land = num(v, "diameter_mm", 0.7);
    let net = string(v, "net");
    if d <= 0. || land <= 0. {
        return Err(INVALID.into());
    }
    let laser = v["technology"] == "laser";
    let entry = if v["copper_filled"] == true {
        index(string(v, "laser_entry"))? + 1
    } else {
        0
    };
    let in_pad = v["in_pad"] == true;
    if (in_pad && entry == 0) || (entry > 0 && (!laser || ![first, last].contains(&entry))) {
        return Err(INVALID.into());
    }
    if !b["flex"].is_null()
        && (laser || !through || land < flex::minimum(&b["flex"], "via_land_mm"))
    {
        return Err(
            "FPC · Check through via diameter / Revisa el diámetro de la vía pasante".into(),
        );
    }
    if laser {
        if through || last != first + 1 {
            return Err(
                "Microvía láser · selecciona dos capas adyacentes sin atravesar toda la placa"
                    .into(),
            );
        }
        let back = entry == last || (entry == 0 && last == n);
        let depth = num(&b["stackup"][2 * (first - 1) + 1], "thickness", 0.)
            + num(
                &b["stackup"][2 * (first - 1) + usize::from(back) * 2],
                "thickness",
                0.,
            );
        let check =
            engine::microvia(json!([2, d, land, depth]).to_string().as_bytes()).ok_or(INVALID)?;
        if check != "null" {
            return Err(serde_json::from_str(&check).unwrap_or(check));
        }
        if in_pad
            && !list(b, "footprints").iter().any(|fp| {
                fp["side"].as_str().unwrap_or("F.Cu") == layers[entry - 1]
                    && [1, n].contains(&entry)
                    && list(fp, "pads").iter().any(|pad| {
                        pad["pad_type"] == "smd"
                            && pad["net"] == net
                            && list(pad, "layers").iter().any(|l| l == "F.Cu")
                            && {
                                let shape =
                                    Shape::new("", pcb::pad_outline(fp, pad), WHITE, 0., true);
                                pcb::oval(p.0, p.1, land, land)
                                    .into_iter()
                                    .all(|q| shape.contains(q, 0.))
                            }
                    })
            })
        {
            return Err("Missing landing pad / Falta el pad de la microvía".into());
        }
    } else if v["technology"].as_str().unwrap_or("mechanical") != "mechanical"
        || d < via::rule(b, net, "min_drill_mm", 0.3)?
        || d >= land
    {
        return Err("Invalid via drill / Taladro de vía inválido".into());
    }
    Ok((
        ids,
        Hole {
            center: p,
            d,
            first,
            last,
            npth: false,
            filled: v["copper_filled"] == true,
            laser,
            entry,
            in_pad,
        },
    ))
}
pub(super) struct Hole {
    center: Pt,
    d: f64,
    first: usize,
    last: usize,
    npth: bool,
    filled: bool,
    laser: bool,
    entry: usize,
    in_pad: bool,
}
struct Plot {
    layer: String,
    width: f64,
    line: Vec<Pt>,
}
struct Board<'a> {
    bounds: [f64; 4],
    layers: Vec<&'a str>,
    plots: Vec<Plot>,
    holes: Vec<Hole>,
    test: Vec<Value>,
    obstacles: Vec<Value>,
    zones: Vec<Plot>,
    islands: Vec<(usize, Vec<Vec<Pt>>)>,
}
fn checked(b: [f64; 4], line: &[Pt], margin: f64) -> Result<(), String> {
    let [left, top, right, bottom] = b;
    if line.iter().any(|&(x, y)| {
        !(x - margin >= left - 1e-6
            && x + margin <= right + 1e-6
            && y - margin >= top - 1e-6
            && y + margin <= bottom + 1e-6)
    }) {
        return Err(OUTSIDE.into());
    }
    Ok(())
}
// Disjoint filled primitives preserve holes without subtracting copper from
// existing pads or tracks. The default tessellator uses the even-odd rule.
fn regions(rings: Vec<Vec<Pt>>) -> Result<Vec<Vec<Pt>>, String> {
    if rings.len() < 2 {
        return Ok(rings);
    }
    triangulate(rings)
}

pub(super) fn triangulate(rings: Vec<Vec<Pt>>) -> Result<Vec<Vec<Pt>>, String> {
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers, math::point,
        path::Path,
    };
    let mut path = Path::builder();
    for ring in rings {
        let &(x, y) = ring.first().ok_or(INVALID)?;
        path.begin(point(x as f32, y as f32));
        for &(x, y) in &ring[1..] {
            path.line_to(point(x as f32, y as f32));
        }
        path.close();
    }
    let mut mesh: VertexBuffers<Pt, u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path.build(),
            &FillOptions::default(),
            &mut BuffersBuilder::new(&mut mesh, |v: FillVertex| {
                (v.position().x as f64, v.position().y as f64)
            }),
        )
        .map_err(|_| INVALID)?;
    Ok(mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| tri.iter().map(|&i| mesh.vertices[i as usize]).collect())
        .collect())
}
impl<'a> Board<'a> {
    fn index(&self, l: &str) -> Result<usize, String> {
        self.layers
            .iter()
            .position(|&k| l == k)
            .ok_or_else(|| format!("Invalid copper layer / Capa inválida: {l}"))
    }
    fn copper(
        &mut self,
        obj: &Value,
        ids: &[usize],
        line: Vec<Pt>,
        width: f64,
        zones: bool,
    ) -> Result<(), String> {
        if ids.is_empty() || line.len() < 2 || width < 0. {
            return Err(INVALID.into());
        }
        checked(self.bounds, &line, width / 2.)?;
        if zones {
            let contours = if width > 0. {
                json!(engine::track_contours(&line, width).ok_or(INVALID)?)
            } else {
                json!([line])
            };
            let mask = ids.iter().fold(0u16, |mask, i| mask | (1 << i));
            self.obstacles.push(json!({"layers":mask,"net":string(obj,"net"),"thermal":width==0.,"contours":contours}));
        }
        for &id in ids {
            let layer = self.layers[id];
            self.plots.push(Plot {
                layer: layer.into(),
                width,
                line: line.clone(),
            });
            if width == 0. && matches!(layer, "F.Cu" | "B.Cu") {
                for (kind, show) in [
                    ("Mask", obj["in_pad"] != true),
                    ("Paste", obj["pad_type"] == "smd"),
                ] {
                    if show {
                        self.plots.push(Plot {
                            layer: format!("{}.{kind}", &layer[..1]),
                            width,
                            line: line.clone(),
                        })
                    }
                }
            }
        }
        Ok(())
    }
    fn collect(b: &'a Value) -> Result<Self, String> {
        if !b["outline"].is_array() {
            return Err("Define the PCB outline / Define el contorno".into());
        }
        let bounds = pcb::outline(b)?;
        let [x, _, _, y] = bounds;
        let layers = layers(b)?;
        let n = layers.len();
        let all = (0..n).collect::<Vec<_>>();
        let zones = !list(b, "zones").is_empty();
        let mut board = Self {
            bounds,
            layers,
            plots: vec![],
            holes: vec![],
            test: vec![],
            obstacles: vec![],
            zones: vec![],
            islands: vec![],
        };
        for fp in list(b, "footprints") {
            for pad in list(fp, "pads") {
                let p = pcb::place(fp, pcb::mm(pad));
                let npth = pad["pad_type"] == "npth";
                let d = num(
                    pad,
                    "drill_mm",
                    if pad["pad_type"] == "smd" { 0. } else { 1. },
                );
                let w = num(pad, "width_mm", 2.);
                let h = num(pad, "height_mm", 2.);
                if d < 0. || (npth && d == 0.) || (!npth && d >= w.min(h)) {
                    return Err(INVALID.into());
                }
                if d > 0. {
                    checked(bounds, &[p], d / 2.)?;
                    board.holes.push(Hole {
                        center: p,
                        d,
                        first: 1,
                        last: n,
                        npth,
                        filled: false,
                        laser: false,
                        entry: 0,
                        in_pad: false,
                    });
                    if npth && zones {
                        board.obstacles.push(json!({"net":"?","layers":(1u32<<n)-1,"thermal":false,"contours":[pcb::oval(p.0,p.1,d,d)]}));
                    }
                }
                let mut ids = if pad["layers"].is_null() {
                    vec![0, n - 1]
                } else {
                    list(pad, "layers")
                        .iter()
                        .map(|l| board.index(l.as_str().unwrap_or("")))
                        .collect::<Result<Vec<_>, _>>()?
                };
                if fp["side"] == "B.Cu" {
                    for i in &mut ids {
                        if *i == 0 || *i == n - 1 {
                            *i = n - 1 - *i
                        }
                    }
                }
                if d > 0. && ids.contains(&0) && ids.contains(&(n - 1)) {
                    ids.clone_from(&all)
                }
                if !npth {
                    board.copper(pad, &ids, pcb::pad_outline(fp, pad), 0., zones)?;
                }
                let net = string(pad, "net");
                let access = if d > 0. {
                    0
                } else if ids.contains(&0) {
                    1
                } else {
                    n
                };
                let round =
                    npth || (pad["shape"].as_str().unwrap_or("circle") == "circle" && w == h);
                let pin = if string(pad, "label").is_empty() {
                    pad["number"].to_string()
                } else {
                    string(pad, "label").to_string()
                };
                board.test.push(json!({"net":if npth||matches!(net,"?"|""){"N/C"}else{net},"reference":string(fp,"reference"),"pin":pin,
                "position":[p.0-x,y-p.1],"size":[if npth{d}else{w},if round{0.}else{h}],"drill":d,"angle":-num(fp,"angle",0.),"access":access,"mask":if d>0.{0}else if access==1{2}else{1},"npth":npth,"via":false}));
            }
        }
        for track in list(b, "tracks") {
            let width = num(track, "width_mm", 0.25);
            if width <= 0. {
                return Err(INVALID.into());
            }
            board.copper(
                track,
                &[board.index(string(track, "layer"))?],
                points(track, "points")?,
                width,
                zones,
            )?;
        }
        for v in list(b, "vias") {
            let (ids, hole) = via_geometry(b, &board.layers, v)?;
            let Hole {
                center: p,
                d,
                first,
                last,
                ..
            } = hole;
            let through = first == 1 && last == n;
            let net = string(v, "net");
            let land = num(v, "diameter_mm", 0.7);
            let start = board.plots.len();
            board.copper(v, &ids, pcb::oval(p.0, p.1, land, land), 0., zones)?;
            if !b["flex"].is_null() {
                // Vias remain covered on both faces.
                let copper = board.plots.split_off(start);
                board.plots.extend(
                    copper
                        .into_iter()
                        .filter(|plot| !plot.layer.ends_with(".Mask")),
                );
            }
            board.holes.push(hole);
            let access = if through {
                0
            } else if first == 1 {
                1
            } else if last == n {
                n
            } else {
                0
            };
            board.test.push(json!({"net":if matches!(net,"?"|""){"N/C"}else{net},"reference":"VIA","pin":"","position":[p.0-x,y-p.1],"size":[land,0],"drill":d,"angle":0,"access":access,"mask":if through{0}else if first==1{2}else if access>0{1}else{3},"npth":false,"via":true,"span":(!through).then_some([first,last])}));
        }
        if zones {
            board.fill(b)?;
        }
        Ok(board)
    }
    fn fill(&mut self, b: &Value) -> Result<(), String> {
        let mut zones = list(b, "zones").to_vec();
        let mut clearance = BTreeMap::new();
        for c in zones.iter().chain(&self.obstacles) {
            let net = string(c, "net");
            clearance.insert(net.to_owned(), via::rule(b, net, "clearance_mm", 0.2)?);
        }
        for z in &mut zones {
            z["layer"] = json!(1u16 << self.index(string(z, "layer"))?);
            for (k, v) in [
                ("thermal", json!(true)),
                ("remove_islands", json!(false)),
                ("priority", json!(0)),
                ("keepout", json!(false)),
                ("gap", json!(0.25)),
                ("spoke_width", json!(0.35)),
            ] {
                if z[k].is_null() {
                    z[k] = v
                }
            }
            if (z["keepout"] != true && matches!(string(z, "net"), "" | "?"))
                || num(z, "gap", -1.) < 0.
                || num(z, "spoke_width", -1.) <= 0.
            {
                return Err(INVALID.into());
            }
        }
        let request = json!({"zones":zones,"outline":self.bounds_rect(),"copper":self.obstacles,"edge_clearance":num(&b["rules"],"edge_clearance_mm",0.25),"clearance":clearance});
        let islands = engine::pcb_fill(request.to_string().as_bytes())
            .ok_or("Invalid copper zone / Zona de cobre inválida")?;
        for island in serde_json::from_str::<Vec<Value>>(&islands).map_err(|_| INVALID)? {
            let zone = &b["zones"][island["zone"].as_u64().ok_or(INVALID)? as usize];
            let rings: Vec<Vec<Pt>> =
                serde_json::from_value(island["contours"].clone()).map_err(|_| INVALID)?;
            self.islands.push((
                island["zone"].as_u64().ok_or(INVALID)? as usize,
                rings.clone(),
            ));
            for line in regions(rings)? {
                self.zones.push(Plot {
                    layer: string(zone, "layer").into(),
                    line,
                    width: 0.,
                });
            }
        }
        Ok(())
    }
    fn bounds_rect(&self) -> [f64; 4] {
        let [l, t, r, b] = self.bounds;
        [l, t, r - l, b - t]
    }
    fn silk(&mut self, b: &Value) -> Result<(), String> {
        if b["flex"]["silk"] == "None" {
            return Ok(());
        }
        for fp in list(b, "footprints") {
            let mut shapes = vec![];
            pcb::append_footprint(&mut shapes, &mut vec![], fp, 0)?;
            for s in shapes
                .into_iter()
                .skip(1)
                .take(list(fp, "silkscreen").len())
            {
                if s.width <= 0. {
                    return Err(INVALID.into());
                }
                self.plots.push(Plot {
                    layer: s.layer,
                    line: s.points,
                    width: s.width,
                });
            }
        }
        for img in list(b, "silk_images") {
            for s in pcb::artwork(img)? {
                checked(self.bounds, &s.points, 0.)?;
                self.plots.push(Plot {
                    layer: s.layer,
                    line: s.points,
                    width: 0.,
                });
            }
        }
        for t in list(b, "texts") {
            let layer = t["layer"].as_str().unwrap_or("F.SilkS");
            if matches!(layer, "F.SilkS" | "B.SilkS") {
                for line in regions(pcb_text::contours(t, "Arial")?)? {
                    self.plots.push(Plot {
                        layer: layer.into(),
                        line,
                        width: 0.,
                    });
                }
            }
        }
        Ok(())
    }
    fn dxf(&self) -> Result<Vec<u8>, String> {
        let [l, _, w, h] = self.bounds_rect();
        let mut drills = BTreeMap::<String, Vec<[f64; 3]>>::from([
            ("PTH".into(), vec![]),
            ("NPTH".into(), vec![]),
        ]);
        for d in &self.holes {
            let mut key = if d.npth {
                "NPTH"
            } else if d.laser {
                "LASER"
            } else {
                "PTH"
            }
            .to_owned();
            if d.first != 1 || d.last != self.layers.len() {
                key += &format!("_L{}_L{}", d.first, d.last)
            }
            drills
                .entry(key)
                .or_default()
                .push([d.center.0 - l, self.bounds[3] - d.center.1, d.d])
        }
        for group in drills.values_mut() {
            group.sort_by(|a, b| {
                a[0].total_cmp(&b[0])
                    .then(b[1].total_cmp(&a[1]))
                    .then(a[2].total_cmp(&b[2]))
            });
            group.dedup();
        }
        Ok(
            engine::mechanical_dxf(json!({"size":[w,h],"drills":drills}).to_string().as_bytes())
                .ok_or(INVALID)?
                .into_bytes(),
        )
    }
    fn treatment(&self) -> String {
        let mut treatment = String::new();
        for h in &self.holes {
            let center = PlotPoint {
                x: h.center.0 - self.bounds[0],
                y: self.bounds[3] - h.center.1,
            };
            if h.entry > 0 {
                if treatment.is_empty() {
                    treatment.push_str("x_mm,y_mm,drill_mm,entry_layer,target_layer,fill,cap,ipc_4761_type,solderable_pad\n");
                }
                writeln!(
                    treatment,
                    "{:.6},{:.6},{:.6},{},{},copper,planarized copper,VII,{}",
                    center.x,
                    center.y,
                    h.d,
                    self.layers[h.entry - 1],
                    self.layers[h.first + h.last - h.entry - 1],
                    if h.in_pad { "yes" } else { "no" }
                )
                .unwrap();
            }
        }
        treatment
    }
    fn archive(&mut self, b: &Value) -> Result<Vec<u8>, String> {
        self.silk(b)?;
        let expansion = flex::minimum(&b["flex"], "opening_mm");
        if expansion > 0. {
            // The stroke extends half its width beyond the filled pad.
            let openings = self
                .plots
                .iter()
                .filter(|s| s.layer.ends_with(".Mask"))
                .map(|s| Plot {
                    layer: s.layer.clone(),
                    width: 2. * expansion,
                    line: s.line.clone(),
                })
                .collect::<Vec<_>>();
            self.plots.extend(openings);
        }
        let [l, t, r, y] = self.bounds;
        let n = self.layers.len();
        self.plots.push(Plot {
            layer: "Edge.Cuts".into(),
            width: 0.05,
            line: rect(l, t, r, y),
        });
        let mut files = Vec::new();
        let mut keys = vec![
            "F.Cu",
            "B.Cu",
            "Edge.Cuts",
            "F.Mask",
            "B.Mask",
            "F.Paste",
            "B.Paste",
            "F.SilkS",
            "B.SilkS",
        ];
        keys.extend_from_slice(&self.layers[1..n - 1]);
        if self.plots.iter().any(|p| !keys.contains(&p.layer.as_str())) {
            return Err(INVALID.into());
        }
        for (index, name) in keys.iter().enumerate() {
            if (name.ends_with(".Mask") && b["flex"]["coverlay"] == "None")
                || (name.ends_with(".SilkS") && b["flex"]["silk"] == "None")
            {
                continue;
            }
            let index = if index == 1 && n > 2 { 32 + n } else { index };
            let mut shapes = vec![];
            let mut vertices = vec![];
            for plot in self
                .plots
                .iter()
                .chain(&self.zones)
                .filter(|s| s.layer == *name)
            {
                shapes.push(PlotShape {
                    offset: vertices.len(),
                    count: plot.line.len(),
                    width_mm: plot.width,
                });
                vertices.extend(
                    plot.line
                        .iter()
                        .map(|&(x, v)| PlotPoint { x: x - l, y: y - v }),
                );
            }
            files.push((
                format!("{name}.gbr"),
                engine::gerber(index, &shapes, &vertices).ok_or(INVALID)?,
            ));
        }
        let mut groups = BTreeMap::<_, Vec<Drill>>::new();
        let treatment = self.treatment();
        for h in &self.holes {
            let center = PlotPoint {
                x: h.center.0 - l,
                y: y - h.center.1,
            };
            groups
                .entry((
                    if h.npth { 2 } else { 1 },
                    h.first,
                    h.last,
                    h.laser,
                    h.entry,
                ))
                .or_default()
                .push(Drill {
                    center,
                    diameter_mm: h.d,
                });
        }
        for ((plate, first, last, laser, entry), holes) in groups {
            let mut data = engine::excellon(&holes, plate).ok_or(INVALID)?;
            let name = if first == 1 && last == n {
                if plate == 1 { "PTH.drl" } else { "NPTH.drl" }.to_owned()
            } else {
                let kind = if first == 1 || last == n {
                    "Blind"
                } else {
                    "Buried"
                };
                let mut attr =
                    format!("M48\n; #@! TF.FileFunction,Plated,{first},{last},{kind},Drill\n");
                let mut name = format!("{}-L{first}-L{last}", if laser { "Laser" } else { kind });
                if laser {
                    attr += ";PROCESS=LASER\n";
                }
                if entry > 0 {
                    name += &format!("-entry-L{entry}");
                    attr += &format!(
                        ";ENTRY_LAYER=L{entry}\n;FILL=COPPER\n;CAP=COPPER\n;IPC4761=VII\n"
                    );
                }
                data = data.replacen("M48\n", &attr, 1);
                name + ".drl"
            };
            files.push((name, data));
        }
        if !treatment.is_empty() {
            files.push(("Laser-treatment.csv".into(), treatment))
        }
        flex::files(b, &mut files)?;
        archive(files)
    }
}

// Fixed names, ASCII payloads, ZIP32 STORE and the DOS epoch. No extra runtime codec.
fn archive(files: Vec<(String, String)>) -> Result<Vec<u8>, String> {
    fn word(buf: &mut Vec<u8>, v: usize) -> Result<(), String> {
        buf.extend(
            u32::try_from(v)
                .map_err(|_| "ZIP32 overflow")?
                .to_le_bytes(),
        );
        Ok(())
    }
    let mut out = vec![];
    let mut dir = vec![];
    let count = u16::try_from(files.len()).map_err(|_| INVALID)?;
    for (name, data) in files {
        if name.contains(['/', '\\']) || !name.is_ascii() {
            return Err(INVALID.into());
        }
        let offset = out.len();
        let mut header = vec![20, 0, 0, 0, 0, 0, 0, 0, 33, 0];
        header.extend(crc32fast::hash(data.as_bytes()).to_le_bytes());
        word(&mut header, data.len())?;
        word(&mut header, data.len())?;
        header.extend(
            u16::try_from(name.len())
                .map_err(|_| INVALID)?
                .to_le_bytes(),
        );
        header.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&header);
        out.extend(name.as_bytes());
        out.extend(data.as_bytes());
        dir.extend(b"PK\x01\x02\x14\x00");
        dir.extend(header);
        dir.extend([0; 10]);
        word(&mut dir, offset)?;
        dir.extend(name.as_bytes());
    }
    let offset = out.len();
    out.extend(&dir);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    word(&mut out, dir.len())?;
    word(&mut out, offset)?;
    out.extend([0, 0]);
    Ok(out)
}
pub(super) fn export(b: &Value, kind: ExportFormat) -> Result<Vec<u8>, String> {
    let mut board = Board::collect(b)?;
    match kind {
        ExportFormat::Odb=>board.odb(b),
        ExportFormat::Cnc=>board.cnc(),
        ExportFormat::Gerber=>board.archive(b),
        ExportFormat::Dxf=>board.dxf(),
        ExportFormat::Ipc=>Ok(engine::pcb_ipc(json!(board.test).to_string().as_bytes()).ok_or("IPC-D-356A: invalid dimensions or identifiers / Dimensiones o identificadores inválidos")?.into_bytes()),
        _=>Err(INVALID.into())
    }
}

// The viewer uses the same clipped, priority-ordered islands as Gerber.
// Even a single contour can be concave, so never use a triangle fan for it.
#[derive(Default)]
pub(super) struct CopperLayer {
    pub name: String,
    pub pours: Vec<[Pt; 3]>,
    pub thickness: f64,
    pub features: Vec<(Vec<Pt>, f64)>,
    pub holes: Vec<(Pt, f64)>,
}
pub(super) fn copper_stack(b: &Value) -> Result<Vec<CopperLayer>, String> {
    let board = Board::collect(b)?;
    let mut stack: Vec<_> = board
        .layers
        .iter()
        .enumerate()
        .map(|(i, name)| CopperLayer {
            thickness: num(&b["stackup"][2 * i], "thickness", 0.035),
            name: name.to_string(),
            ..Default::default()
        })
        .collect();
    for (i, rings) in board.islands {
        let layer = string(&b["zones"][i], "layer");
        let dst = stack.iter_mut().find(|l| l.name == layer).ok_or(INVALID)?;
        for tri in triangulate(rings)? {
            dst.pours.push(tri.try_into().map_err(|_| INVALID)?);
        }
    }
    for plot in board.plots {
        if let Some(layer) = stack.iter_mut().find(|l| l.name == plot.layer) {
            layer.features.push((plot.line, plot.width));
        }
    }
    for hole in board.holes.into_iter().filter(|h| !h.filled) {
        for layer in &mut stack[hole.first - 1..hole.last] {
            layer.holes.push((hole.center, hole.d));
        }
    }
    Ok(stack)
}

pub(super) fn fills(b: &Value) -> Result<Vec<Shape>, String> {
    let board = Board::collect(b)?;
    let mut shapes = vec![];
    for (i, rings) in board.islands {
        let z = &b["zones"][i];
        let layer = string(z, "layer");
        for mut line in regions(rings)? {
            if line.first() != line.last() {
                line.push(line[0]);
            }
            let mut shape = Shape::new(layer, line, pcb::color(layer), 0., true);
            shape.net = string(z, "net").into();
            shapes.push(shape)
        }
    }
    Ok(shapes)
}

// Vector PDF with one user unit per millimetre after the page transform.
// No screen zoom, DPI, font or printer-specific calibration is involved.
pub(super) fn transfer(
    b: &Value,
    layer: &str,
    mirror: bool,
    edge: bool,
) -> Result<Vec<u8>, String> {
    let board = Board::collect(b)?;
    let id = board.index(layer)? + 1;
    let [l, _, w, h] = board.bounds_rect();
    let scale = 72. / 25.4;
    let [pw, ph] = [(w + 20.) * scale, (h + 20.) * scale];
    let mut data = format!(
        "{scale:.10} 0 0 {scale:.10} {:.8} {:.8} cm\n0 0 {w:.6} {h:.6} re W n\n1 J 1 j\n",
        10. * scale,
        10. * scale
    );
    if mirror {
        writeln!(data, "-1 0 0 1 {w:.6} 0 cm").unwrap()
    }
    let mut draw = |line: &[Pt], width: f64| {
        for (i, &(x, y)) in line.iter().enumerate() {
            writeln!(
                data,
                "{:.6} {:.6} {}",
                x - l,
                board.bounds[3] - y,
                if i == 0 { "m" } else { "l" }
            )
            .unwrap()
        }
        if width > 0. {
            writeln!(data, "{width:.6} w S").unwrap()
        } else {
            data += "f\n"
        }
    };
    for s in board
        .plots
        .iter()
        .chain(&board.zones)
        .filter(|s| s.layer == layer)
    {
        draw(&s.line, s.width)
    }
    if edge {
        writeln!(data, "0.2 w 0.1 0.1 {:.6} {:.6} re S", w - 0.2, h - 0.2).unwrap()
    }
    data += "1 g\n";
    for hole in board.holes.iter().filter(|d| d.first <= id && id <= d.last) {
        for (i, (x, y)) in pcb::oval(hole.center.0, hole.center.1, hole.d, hole.d)
            .iter()
            .enumerate()
        {
            writeln!(
                data,
                "{:.6} {:.6} {}",
                x - l,
                board.bounds[3] - y,
                if i == 0 { "m" } else { "l" }
            )
            .unwrap()
        }
        data += "f\n"
    }
    let mut pdf = String::from("%PDF-1.4\n");
    let mut xref = String::from("xref\n0 5\n0000000000 65535 f \n");
    for (i,obj) in ["<< /Type /Catalog /Pages 2 0 R >>".to_string(),"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        format!("<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 {pw:.6} {ph:.6}] /Contents 4 0 R >>"),
        format!("<< /Length {} >>\nstream\n{data}endstream",data.len())].into_iter().enumerate(){
        writeln!(xref,"{:010} 00000 n ",pdf.len()).unwrap();
        writeln!(pdf,"{} 0 obj\n{obj}\nendobj",i+1).unwrap()
    }
    let offset = pdf.len();
    writeln!(
        pdf,
        "{xref}trailer\n<< /Root 1 0 R /Size 5 >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    Ok(pdf.into_bytes())
}
