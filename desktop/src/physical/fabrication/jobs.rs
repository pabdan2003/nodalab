// SPDX-License-Identifier: MIT
use super::*;
use std::collections::BTreeSet;
use std::io::Write as IoWrite;

impl Board<'_> {
    pub(super) fn cnc(&self) -> Result<Vec<u8>, String> {
        let [l, t, w, h] = self.bounds_rect();
        let mut drills = vec![];
        for d in &self.holes {
            if d.first != 1 || d.last != self.layers.len() {
                return Err("CNC requires through holes / CNC requiere taladros pasantes".into());
            }
            drills.push(Drill {
                center: PlotPoint {
                    x: d.center.0 - l,
                    y: self.bounds[3] - d.center.1,
                },
                diameter_mm: d.d,
            });
        }
        let svg = |content: String| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">{content}</svg>
"#
            )
        };
        let mut files = vec![];
        for (name, layer) in [("front-copper.svg", "F.Cu"), ("back-copper.svg", "B.Cu")] {
            let mut solid = vec![];
            let mut strokes = vec![];
            for s in self
                .plots
                .iter()
                .chain(&self.zones)
                .filter(|s| s.layer == layer)
            {
                if s.width == 0. {
                    solid.push(s.line.clone())
                } else {
                    strokes.push((s.line.as_slice(), s.width))
                }
            }
            let mut path = String::new();
            for ring in engine::copper_union(&solid, &strokes).ok_or(INVALID)? {
                for (i, [x, y]) in ring.into_iter().enumerate() {
                    write!(
                        path,
                        "{}{:.5} {:.5} ",
                        if i == 0 { "M" } else { "L" },
                        x - l,
                        y - t
                    )
                    .unwrap();
                }
                path += "Z ";
            }
            files.push((
                name.into(),
                svg(if path.is_empty() {
                    String::new()
                } else {
                    format!(r#"<path fill-rule="evenodd" d="{path}"/>"#)
                }),
            ));
        }
        files.push(("outline.svg".into(),svg(format!(r#"<rect x="0" y="0" width="{w}" height="{h}" fill="none" stroke="black" stroke-width="0.01"/>"#))));
        files.push((
            "drills.drl".into(),
            engine::excellon(&drills, 0).ok_or(INVALID)?,
        ));
        archive(files)
    }

    pub(super) fn odb(&mut self, b: &Value) -> Result<Vec<u8>, String> {
        self.silk(b)?;
        let [l, _, w, h] = self.bounds_rect();
        let n = self.layers.len();
        let pos = |(x, y): Pt| [x - l, self.bounds[3] - y];
        let project = |line: &[Pt]| line.iter().copied().map(pos).collect::<Vec<_>>();
        let mut nets = BTreeSet::new();
        for fp in list(b, "footprints") {
            for p in list(fp, "pads") {
                if p["pad_type"] != "npth" {
                    nets.insert(string(p, "net"));
                }
            }
        }
        for s in list(b, "tracks")
            .iter()
            .chain(list(b, "vias"))
            .chain(self.islands.iter().map(|(i, _)| &b["zones"][*i]))
        {
            nets.insert(string(s, "net"));
        }
        nets.remove("?");
        nets.insert("");
        let nets = nets.into_iter().collect::<Vec<_>>();
        let net_id = |s: &Value| nets.binary_search(&string(s, "net")).unwrap_or_default();
        let mut layers = BTreeMap::<String, Vec<Value>>::new();
        let names = (0..n)
            .map(|i| {
                if i == 0 {
                    "top".into()
                } else if i == n - 1 {
                    "bottom".into()
                } else {
                    format!("inner{i}")
                }
            })
            .collect::<Vec<_>>();
        for key in &names {
            layers.insert(key.clone(), vec![]);
        }
        for (src, key) in [
            ("F.Mask", "f.mask"),
            ("B.Mask", "b.mask"),
            ("F.Paste", "f.paste"),
            ("B.Paste", "b.paste"),
            ("F.SilkS", "f.silk"),
            ("B.SilkS", "b.silk"),
        ] {
            layers.insert(
                key.to_string(),
                self.plots
                    .iter()
                    .filter(|s| s.layer == src)
                    .map(|s| json!({"contours":[project(&s.line)],"width":s.width}))
                    .collect(),
            );
        }
        let mut subnets = BTreeMap::new();
        let mut components = vec![];
        let mut owners = vec![];
        let mut seq = 0;
        for (fi, fp) in list(b, "footprints").iter().enumerate() {
            let mut pins = vec![];
            let back = fp["side"] == "B.Cu";
            let angle = num(fp, "angle", 0.);
            for (pi, p) in list(fp, "pads").iter().enumerate() {
                let tag = format!("p:{fi}:{pi}");
                let plated = p["pad_type"] != "npth";
                let drill = num(p, "drill_mm", if p["pad_type"] == "smd" { 0. } else { 1. });
                let (x, y) = pcb::mm(p);
                let center = pos(pcb::place(fp, (x, y)));
                let (width, height) = (num(p, "width_mm", 2.), num(p, "height_mm", 2.));
                let shape = p["shape"].as_str().unwrap_or("circle");
                let mut ids = if p["layers"].is_null() {
                    vec![0, n - 1]
                } else {
                    list(p, "layers")
                        .iter()
                        .map(|s| self.index(s.as_str().unwrap_or("")))
                        .collect::<Result<Vec<_>, _>>()?
                };
                if back {
                    for i in &mut ids {
                        if *i == 0 || *i == n - 1 {
                            *i = n - 1 - *i
                        }
                    }
                }
                if drill > 0. && ids.contains(&0) && ids.contains(&(n - 1)) {
                    ids = (0..n).collect()
                }
                let number = if string(p, "label").is_empty() {
                    p["number"].to_string()
                } else {
                    string(p, "label").into()
                };
                pins.push(json!({"number":number,"absolute":center,"local":[x,-y],"width":width,"height":height,"drill":drill,"net":net_id(p),"shape":shape,"plated":plated,"side":if ids.len()>1{"B"}else if ids.contains(&(n-1)){"D"}else{"T"}}));
                if drill > 0. {
                    owners.push(tag.clone())
                }
                if !plated {
                    continue;
                }
                seq += 1;
                let feature = if matches!(shape, "rect" | "oval")
                    || (shape == "circle" && width == height)
                {
                    json!({"contours":[[center]],"width":0,"tag":tag,"flash":{"shape":shape,"width":width,"height":height,"angle":angle}})
                } else {
                    json!({"contours":[project(&pcb::pad_outline(fp,p))],"width":0,"tag":tag})
                };
                for i in ids {
                    layers.get_mut(&names[i]).unwrap().push(feature.clone());
                }
            }
            let package = if string(fp, "footprint_name").is_empty() {
                string(fp, "component_type")
            } else {
                string(fp, "footprint_name")
            };
            components.push(json!({"reference":string(fp,"reference"),"package":package,"value":string(fp,"value"),"position":pos(pcb::mm(fp)),"angle":angle,"back":back,"width":num(fp,"width_mm",0.),"height":num(fp,"height_mm",0.),"pins":pins}));
        }
        for t in list(b, "tracks") {
            let tag = format!("t:{seq}");
            seq += 1;
            subnets.insert(tag.clone(), net_id(t));
            let id = self.index(string(t, "layer"))?;
            layers.get_mut(&names[id]).unwrap().push(json!({"contours":[project(&points(t,"points")?)],"width":num(t,"width_mm",0.25),"tag":tag}));
        }
        for v in list(b, "vias") {
            let tag = format!("v:{seq}");
            seq += 1;
            subnets.insert(tag.clone(), net_id(v));
            let span = &self.holes[owners.len()];
            owners.push(tag.clone());
            let d = num(v, "diameter_mm", 0.7);
            for name in &names[span.first - 1..span.last] {
                layers.get_mut(name).unwrap().push(json!({"contours":[[pos(pcb::mm(v))]],"width":0,"tag":tag,"flash":{"shape":"circle","width":d,"height":d,"angle":0}}));
            }
        }
        for (i, rings) in &self.islands {
            let z = &b["zones"][*i];
            let tag = format!("z:{seq}");
            seq += 1;
            subnets.insert(tag.clone(), net_id(z));
            let id = self.index(string(z, "layer"))?;
            let contours = rings.iter().map(|r| project(r)).collect::<Vec<_>>();
            layers
                .get_mut(&names[id])
                .unwrap()
                .push(json!({"contours":contours,"width":0,"tag":tag}));
        }
        let mut spans = BTreeMap::new();
        let mut lasers = BTreeSet::new();
        let mut entries = BTreeMap::new();
        layers.insert("plated".into(), vec![]);
        layers.insert("non_plated".into(), vec![]);
        for (d, tag) in self.holes.iter().zip(owners) {
            let mut layer = if d.npth { "non_plated" } else { "plated" }.to_owned();
            if d.first != 1 || d.last != n {
                layer = format!(
                    "{}_l{}_l{}",
                    if d.laser { "laser" } else { "drill" },
                    d.first,
                    d.last
                );
                if d.entry != 0 {
                    layer += &format!("_e{}", d.entry);
                    entries.insert(layer.clone(), d.entry);
                }
                if d.laser {
                    lasers.insert(layer.clone());
                }
                spans.insert(layer.clone(), [d.first, d.last]);
            }
            layers.entry(layer).or_default().push(json!({"contours":[[pos(d.center)]],"width":d.d,"drill":true,"tag":tag,"filled_capped":d.entry>0,"in_pad":d.in_pad}));
        }
        let stack = b
            .get("stackup")
            .cloned()
            .unwrap_or_else(|| stackup::defaults(2, &Value::Null));
        let request = json!({"size":[w,h],"nets":nets,"stack":stack,"drill_spans":spans,"laser_drill_layers":lasers,"laser_entries":entries,"layers":layers,"components":components,"subnets":subnets});
        let files = engine::pcb_odb(request.to_string().as_bytes())
            .ok_or("Invalid ODB++ job / Trabajo ODB++ inválido")?;
        let mut files: BTreeMap<String, String> =
            serde_json::from_str(&files).map_err(|_| INVALID)?;
        let treatment = self.treatment();
        if !treatment.is_empty() {
            files.insert("nodalab/misc/laser-treatment.csv".into(), treatment);
        }
        pack(files)
    }
}

// The writer above returns fixed, short, relative ODB++ paths. Emit deterministic
// ustar headers (no filesystem owners, source paths, symlinks or timestamps).
fn pack(files: BTreeMap<String, String>) -> Result<Vec<u8>, String> {
    let mut tar = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut dirs = BTreeSet::new();
    for key in files.keys() {
        for (i, _) in key.match_indices('/') {
            dirs.insert(&key[..i]);
        }
    }
    let entries = dirs.into_iter().map(|k| (k, None)).chain(
        files
            .iter()
            .filter(|(k, _)| !k.ends_with('/'))
            .map(|(k, v)| (k.as_str(), Some(v.as_bytes()))),
    );
    for (name, data) in entries {
        if !name.starts_with("nodalab")
            || name.len() > 99
            || !name.is_ascii()
            || name.split('/').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(INVALID.into());
        }
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(if data.is_some() {
            b"0000644"
        } else {
            b"0000755"
        });
        header[108..115].fill(b'0');
        header[116..123].fill(b'0');
        let bytes = data.unwrap_or_default();
        if bytes.len() > u32::MAX as usize {
            return Err(INVALID.into());
        }
        header[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
        header[136..147].fill(b'0');
        header[148..156].fill(b' ');
        header[156] = if data.is_some() { b'0' } else { b'5' };
        header[257..265].copy_from_slice(b"ustar\x0000");
        let sum = header.iter().map(|&v| u32::from(v)).sum::<u32>();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        for chunk in [
            &header[..],
            bytes,
            &[0u8; 512][..(512 - bytes.len() % 512) % 512],
        ] {
            tar.write_all(chunk).map_err(|e| e.to_string())?;
        }
    }
    tar.write_all(&[0; 1024]).map_err(|e| e.to_string())?;
    tar.finish().map_err(|e| e.to_string())
}
