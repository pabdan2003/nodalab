// SPDX-License-Identifier: MIT
//! CMOS gates in 1 nm database units.
use super::mask_editor::{cell_new, gds, ident, instance};
use super::*;
use std::collections::BTreeSet;

fn stage(op: Stage) -> Result<Vec<Value>, String> {
    let nand = matches!(op, Nand);
    let inv = matches!(op, Inv);
    let columns: &[i64] = if inv { &[1600] } else { &[1600, 5600] };
    let mut shapes = vec![];
    for p in [false, true] {
        for &x in columns {
            let device = engine::transistor(p, 1000, 130, 1, [x, if p { 5000 } else { 1000 }])?;
            shapes.extend_from_slice(device.as_array().ok_or("MOS")?);
        }
    }
    let mut rect = |m: i64, a: i64, b: i64, c: i64, d: i64| {
        shapes.push(json!({"layer":[m,0],"xy":[[a,b],[c,b],[c,d],[a,d],[a,b]]}));
    };
    // Horizontal M1 rails and output. Only the series row has a private mid-node.
    for y in [300, 3800, 7300] {
        rect(8, 0, y - 150, if inv { 3600 } else { 7600 }, y + 150);
    }
    for &x in columns {
        let g = x + 565;
        for y in [2500, 6500] {
            rect(8, g - 180, y - 180, g + 180, y + 180);
            rect(19, g - 95, y - 95, g + 95, y + 95);
        }
        rect(10, g - 180, 2320, g + 180, 6680);
        // Body ties.
        rect(8, x - 940, 300, x - 660, 1100);
        rect(8, x - 940, 5900, x - 660, 7300);
        // Escape around the gate contact on the north side.
        rect(8, x + 800, 1360, x + 1540, 1640);
        rect(
            8,
            x + 1260,
            1500,
            x + 1540,
            if nand && x == 1600 { 3240 } else { 3800 },
        );
        rect(
            8,
            x + 790,
            if matches!(op, Nor) && x == 1600 {
                4360
            } else {
                3800
            },
            x + 1070,
            5100,
        );
        if !nand || x == 1600 {
            rect(8, x + 60, 300, x + 340, 1100);
        }
        if nand || x == 1600 {
            rect(8, x - 440, 5360, x + 300, 5640);
            rect(8, x - 440, 5500, x - 160, 7300);
        }
    }
    if nand {
        rect(8, 2860, 2960, 5440, 3240);
        rect(8, 5160, 1500, 5440, 3100);
        rect(8, 5160, 1360, 5900, 1640);
    } else if !inv {
        rect(8, 2390, 4360, 5940, 4640);
        rect(8, 5660, 4500, 5940, 5100);
    }
    Ok(shapes)
}

pub(super) const GATES: [&str; 7] = ["NAND2", "NOR2", "NOT", "AND2", "OR2", "XOR2", "XNOR2"];
#[derive(Clone, Copy)]
enum Stage {
    Inv,
    Nand,
    Nor,
}
use Stage::*;
type Net = &'static str;
type Step = (Stage, Net, Net, Net);
fn network(key: &str) -> Vec<Step> {
    match key {
        "NOT" => vec![(Inv, "A", "", "Y")],
        "NAND2" => vec![(Nand, "A", "B", "Y")],
        "NOR2" => vec![(Nor, "A", "B", "Y")],
        "AND2" | "OR2" => vec![
            (if key == "AND2" { Nand } else { Nor }, "A", "B", "Z"),
            (Inv, "Z", "", "Y"),
        ],
        "XOR2" | "XNOR2" => {
            // Four NANDs implement XOR. The dual network of NORs implements XNOR.
            let op = if key == "XOR2" { Nand } else { Nor };
            vec![
                (op, "A", "B", "Z"),
                (op, "A", "Z", "U"),
                (op, "Z", "B", "V"),
                (op, "U", "V", "Y"),
            ]
        }
        _ => unreachable!(),
    }
}

pub(super) fn reference(cell: &str, key: &str) -> String {
    let inputs = if key == "NOT" { "A" } else { "A B" };
    let mut cdl = format!(".SUBCKT {cell} Y {inputs} VDD VSS\n");
    for (i, (op, a, b, out)) in network(key).into_iter().enumerate() {
        for (p, rail, model, series) in [
            ("N", "VSS", "nmos", matches!(op, Nand)),
            ("P", "VDD", "pmos", matches!(op, Nor)),
        ] {
            let mid = format!("{p}{i}");
            let node = if series { &mid } else { out };
            cdl += &format!(
                "M{p}{i}A {node} {a} {rail} {rail} sg13_lv_{model} m=1 w=1u l=130n ng=1\n"
            );
            if !matches!(op, Inv) {
                let src = if series { &mid } else { rail };
                cdl += &format!(
                    "M{p}{i}B {out} {b} {src} {rail} sg13_lv_{model} m=1 w=1u l=130n ng=1\n"
                );
            }
        }
    }
    cdl + ".ENDS\n"
}

fn box_shape(layer: i64, datatype: i64, a: i64, b: i64, c: i64, d: i64) -> Value {
    json!({"layer":[layer,datatype],"xy":[[a,b],[c,b],[c,d],[a,d],[a,b]]})
}

// The reference dialog asks for template availability on every redraw.
pub(super) fn gate(key: &str) -> Result<&'static [Value], String> {
    use std::sync::LazyLock;
    static LIBRARY: LazyLock<BTreeMap<Net, Result<Vec<Value>, String>>> =
        LazyLock::new(|| GATES.into_iter().map(|k| (k, build_gate(k))).collect());
    LIBRARY
        .get(key)
        .ok_or("Unknown CMOS cell")?
        .as_deref()
        .map_err(Clone::clone)
}

fn build_gate(key: &str) -> Result<Vec<Value>, String> {
    let mut shapes = vec![];
    let mut taps = BTreeMap::<Net, Vec<(i64, i64)>>::new();
    let mut dx = 0;
    for (op, a, b, out) in network(key) {
        let width = if matches!(op, Inv) { 4000 } else { 8000 };
        let mut local = stage(op)?;
        for s in &mut local {
            for xy in s["xy"].as_array_mut().unwrap() {
                xy[0] = json!(xy[0].as_i64().unwrap() + dx);
            }
        }
        shapes.extend(local);
        if dx > 0 {
            for y in [300, 7300] {
                shapes.push(box_shape(8, 0, dx - 400, y - 150, dx, y + 150));
            }
        }
        taps.entry(a).or_default().push((dx + 2165, 6500));
        if !b.is_empty() {
            taps.entry(b).or_default().push((dx + 6165, 6500));
        }
        if out != "Y" {
            taps.entry(out).or_default().push((dx + width - 800, 3800));
        }
        dx += width;
    }
    // Each internal net occupies a separate M3 track. M2 risers cross
    // the other tracks without vias. External inputs remain accessible on M2.
    for (i, points) in taps.values().filter(|v| v.len() > 1).enumerate() {
        let y = 8400 + i as i64 * 900;
        let left = points.iter().map(|p| p.0).min().unwrap();
        let right = points.iter().map(|p| p.0).max().unwrap();
        shapes.push(box_shape(30, 0, left - 180, y - 180, right + 180, y + 180));
        for &(x, start) in points {
            if start == 3800 {
                shapes.push(box_shape(8, 0, x - 180, start - 180, x + 180, start + 180));
                shapes.push(box_shape(19, 0, x - 95, start - 95, x + 95, start + 95));
            }
            shapes.push(box_shape(10, 0, x - 180, start - 180, x + 180, y + 180));
            shapes.push(box_shape(29, 0, x - 95, y - 95, x + 95, y + 95));
        }
    }
    for (pin, m, x, y) in [
        ("A", 10, 2165, 3500),
        ("B", 10, 6165, 3500),
        ("Y", 8, dx - 600, 3800),
        ("VSS", 8, 200, 300),
        ("VDD", 8, 200, 7300),
    ] {
        if pin != "B" || key != "NOT" {
            shapes.push(json!({"layer":[m,25],"xy":[[x,y]],"label":pin}));
        }
    }
    Ok(shapes)
}

// Standalone density coupon, outside the routing area. Never add dummy
// material to a compact cell placed inside another design.
fn fill(key: &str) -> Vec<Value> {
    let cols = match key {
        "XOR2" | "XNOR2" => 8,
        "AND2" | "OR2" => 4,
        _ => 2,
    };
    let mut fill = vec![];
    for col in 0..cols {
        for row in 0..9 {
            let (x, y) = (2000 + 4000 * col, 17000 + 4000 * row);
            let (layer, half) = if row % 3 == 2 { (5, 1600) } else { (1, 1750) };
            fill.push(box_shape(layer, 22, x - half, y - 1750, x + half, y + 1750));
            for m in [8, 10, 30, 50, 67] {
                fill.push(box_shape(m, 22, x - 1550, y - 1550, x + 1550, y + 1550));
            }
        }
    }
    for col in 0..cols / 2 {
        for row in 0..4 {
            let (x, y) = (4000 + 8000 * col, 19500 + 9000 * row);
            for m in [126, 134] {
                fill.push(box_shape(m, 22, x - 2500, y - 3000, x + 2500, y + 3000));
            }
        }
    }
    fill
}
// Record indices are scoped to one source structure. A copied record must be
// emitted as a new element. The writer only generates unscaled single SREFs.
fn copy_element(source: &Value, [x, y]: [i64; 2]) -> Result<Value, String> {
    if source["needs_original"] == true {
        return Err(
            "El elemento contiene propiedades o formato GDSII que no se pueden copiar".into(),
        );
    }
    if source.get("ref").is_some()
        && (list(source, "xy").len() != 1 || num(source, "scale", 1.) != 1.)
    {
        return Err("No se pueden copiar matrices o instancias escaladas".into());
    }
    let mut s = source.clone();
    s.as_object_mut().ok_or("GDSII")?.remove("original");
    for point in s["xy"].as_array_mut().ok_or("GDSII XY")? {
        for (i, offset) in [x, y].into_iter().enumerate() {
            let v = point[i].as_i64().ok_or("GDSII XY")? - offset;
            point[i] = json!(i32::try_from(v).map_err(|_| "GDSII XY overflow")?);
        }
    }
    Ok(s)
}

impl Workspace {
    pub(super) fn extract_cell(&mut self, key: &str) -> Result<(), String> {
        let selected = &self.editor.selected;
        let &first = selected
            .first()
            .ok_or("Selecciona la geometría de la celda")?;
        let [left, _, _, bottom] = self
            .selection_boxes()
            .into_values()
            .reduce(Self::union)
            .ok_or("Empty selection")?;
        let mut origin = gds((left, bottom));
        if (self.nm - 1.).abs() < 1e-8 {
            origin = origin.map(|v| v.div_euclid(5) * 5);
        }
        let local = self.local(&self.root)?;
        let shapes = selected
            .iter()
            .map(|&i| copy_element(&local[i], origin))
            .collect::<Result<Vec<_>, _>>()?;
        // Splice once even when grouping tens of thousands of polygons.
        let last = *selected.last().unwrap();
        let mut put = vec![instance(key, origin)];
        for i in first + 1..=last {
            if !selected.contains(&i) {
                put.push(local[i].clone());
            }
        }
        let ops = vec![
            cell_new(key, shapes),
            self.patch(&self.root, first, last - first + 1, put)?,
        ];
        self.commit_mask(ops, self.root.clone())?;
        self.editor.selected.insert(first);
        Ok(())
    }

    pub(crate) fn placement_choices(&self) -> Vec<String> {
        let mut cells = self.instance_candidates();
        if (self.nm - 1.).abs() < 1e-8 {
            for suffix in ["", "_FILL"] {
                for name in GATES {
                    let key = format!("{name}{suffix}");
                    if self.local(&key).is_err() {
                        cells.push(format!("CMOS · {key}"));
                    }
                }
            }
        }
        cells
    }
    fn start_placement(&mut self, target: String, definitions: Vec<Value>) {
        self.editor.clear();
        self.editor.target = target;
        self.editor.definitions = definitions;
        self.inspector = Inspector::Layers;
        self.mode = Mode::Instance;
        self.anchor = None;
        self.cache.clear();
    }
    pub(super) fn prepare_instance(&mut self, target: String) -> Result<(), String> {
        if let Some(key) = target.strip_prefix("CMOS · ") {
            let base = key.strip_suffix("_FILL").unwrap_or(key);
            if !GATES.contains(&base) {
                return Err("Unknown CMOS cell".into());
            }
            if (self.nm - 1.).abs() >= 1e-8 {
                return Err("DBU 1 nm".into());
            }
            let mut shapes = gate(base)?.to_vec();
            if base != key {
                shapes.extend(fill(base));
            }
            self.start_placement(key.into(), vec![cell_new(key, shapes)]);
        } else {
            self.local(&target)?;
            self.start_placement(target, vec![]);
        }
        Ok(())
    }

    pub(crate) fn library_names(&self) -> Vec<String> {
        let mut keys = list(&self.data, "cells")
            .iter()
            .map(|c| name(c).to_owned())
            .collect::<Vec<_>>();
        keys.sort_by_key(|k| k != &self.root);
        keys
    }
    pub(crate) fn import_cell(&mut self, library: &Self, key: &str) -> Result<(), String> {
        if !self.mask_editor_available()
            || !library.mask
            || (library.nm / self.nm - 1.).abs() > 1e-8
        {
            return Err("GDSII · Las unidades DBU deben coincidir".into());
        }
        let cells = list(&library.data, "cells")
            .iter()
            .map(|c| (name(c), list(c, "shapes")))
            .collect::<BTreeMap<_, _>>();
        let mut used = self.library_names().into_iter().collect::<BTreeSet<_>>();
        let mut names = BTreeMap::new();
        let mut stack = vec![key];
        while let Some(k) = stack.pop() {
            if names.contains_key(k) {
                continue;
            }
            if !ident(k) {
                return Err(format!("Nombre GDSII no compatible · {k}"));
            }
            let shapes = cells.get(k).ok_or("Unknown cell")?;
            let mut target = k.to_owned();
            let mut suffix = 1;
            while !used.insert(target.clone()) {
                let end = format!("_{suffix}");
                target = format!("{}{end}", &k[..k.len().min(32 - end.len())]);
                suffix += 1;
            }
            names.insert(k, target);
            stack.extend(shapes.iter().filter_map(|s| s["ref"].as_str()));
        }
        let mut ops = vec![];
        for (&k, target) in &names {
            let mut shapes = vec![];
            for s in cells[k] {
                let mut copy = copy_element(s, [0, 0])?;
                if let Some(child) = s["ref"].as_str() {
                    copy["ref"] = json!(names[child]);
                }
                shapes.push(copy);
            }
            ops.push(cell_new(target, shapes));
        }
        if layout::expand(&library.data, key)?.is_empty() {
            return Err("Celda vacía".into());
        }
        self.start_placement(names[key].clone(), ops);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MaskAction as A;

    // Evaluate each CDL as ideal switches. Resolve driven internal nets until
    // stable, rejecting floating outputs and shorts for every input vector.
    #[test]
    fn cmos_truth_tables() {
        for (key, table) in [
            ("NOT", "1100"),
            ("NAND2", "1110"),
            ("NOR2", "1000"),
            ("AND2", "0001"),
            ("OR2", "0111"),
            ("XOR2", "0110"),
            ("XNOR2", "1001"),
        ] {
            let cdl = reference(key, key);
            let devices = cdl
                .lines()
                .filter(|s| s.starts_with('M'))
                .map(|s| s.split_whitespace().collect::<Vec<_>>())
                .collect::<Vec<_>>();
            for (index, expected) in table.bytes().enumerate() {
                let mut levels = BTreeMap::from([
                    ("VDD", true),
                    ("VSS", false),
                    ("A", index >= 2),
                    ("B", index % 2 == 1),
                ]);
                loop {
                    let n = levels.len();
                    for mos in &devices {
                        let (d, g, s) = (mos[1], mos[2], mos[3]);
                        if levels.get(g) != Some(&(mos[5] == "sg13_lv_nmos")) {
                            continue;
                        }
                        for (from, to) in [(d, s), (s, d)] {
                            if let Some(&v) = levels.get(from) {
                                assert_eq!(
                                    *levels.entry(to).or_insert(v),
                                    v,
                                    "{key} {index} short"
                                );
                            }
                        }
                    }
                    if levels.len() == n {
                        break;
                    }
                }
                assert_eq!(levels.get("Y"), Some(&(expected == b'1')), "{key} {index}");
            }
        }
    }

    fn reopen(w: &Workspace) -> Workspace {
        Workspace::from_bytes("cells.gds".into(), w.bytes().unwrap(), true).unwrap()
    }

    #[test]
    fn extract_reopened_selection_preserves_location_history_and_shared_edits() {
        let mut w = Workspace::new_mask().unwrap();
        let metal =
            json!({"layer":[8,0],"xy":[[-500,100],[-100,100],[-100,500],[-500,500],[-500,100]]});
        w.append_mask(vec![
            metal.clone(),
            json!({"layer":[8,25],"xy":[[-300,200]],"label":"A"}),
        ])
        .unwrap();
        let mut w = reopen(&w);
        let before = w.bytes().unwrap();
        let points: Vec<_> = w.base.iter().map(|s| s.points.clone()).collect();
        w.editor_event(A::SelectAll).unwrap();
        assert!(w.editor_event(A::Extract("TOP".into())).is_err());
        assert_eq!(before, w.bytes().unwrap());
        w.editor_event(A::Extract("UNIT".into())).unwrap();
        assert_eq!(w.local("TOP").unwrap().len(), 1);
        assert_eq!(w.local("UNIT").unwrap()[1]["xy"], json!([[200, 100]]));
        assert_eq!(
            points,
            reopen(&w)
                .base
                .iter()
                .map(|s| s.points.clone())
                .collect::<Vec<_>>()
        );
        w.handle(Event::Undo).unwrap();
        assert_eq!(before, w.bytes().unwrap());
        w.handle(Event::Redo).unwrap();
        w.editor_event(A::Place("UNIT".into())).unwrap();
        w.click((1000., 0.)).unwrap();
        w.switch_cell("UNIT".into()).unwrap();
        w.append_mask(vec![metal]).unwrap();
        let copy = reopen(&w);
        assert_eq!(copy.root, "TOP");
        assert_eq!(copy.base.len(), 6);
        assert!(
            copy.local("TOP")
                .unwrap()
                .iter()
                .all(|s| s["ref"] == "UNIT")
        );
    }

    #[test]
    fn gates_cancel_place_import_and_rename_dependencies_atomically() {
        let mut w = Workspace::new_mask().unwrap();
        for cell in ["NAND2", "NOR2"] {
            let choice = format!("CMOS · {cell}");
            assert!(w.placement_choices().contains(&choice));
            w.editor_event(A::Place(choice.clone())).unwrap();
            w.handle(Event::Esc).unwrap();
            assert!(w.local(cell).is_err());
            w.editor_event(A::Place(choice)).unwrap();
            w.click((if cell == "NAND2" { 0. } else { 10000. }, 0.))
                .unwrap();
            let mut copy = reopen(&w);
            copy.switch_cell(cell.into()).unwrap();
            assert_eq!(copy.template().unwrap(), reference(cell, cell));
            assert_eq!(
                mask_route::islands(&copy.data, cell, 200).unwrap()["nets"],
                json!({})
            );
        }
        for (cell, x) in [("NAND2", 0.), ("NOR2", 10000.)] {
            w.editor_event(A::Place(cell.into())).unwrap();
            w.click((x, -10000.)).unwrap();
        }
        let library = reopen(&w);
        assert_eq!(library.local("TOP").unwrap().len(), 4);
        crate::tests::fixture("CMOS-cells.gds", &w.bytes().unwrap());
        let mut target = Workspace::new_mask().unwrap();
        target.editor_event(A::New("NAND2".into())).unwrap();
        target.switch_cell("TOP".into()).unwrap();
        let before = target.bytes().unwrap();
        target.import_cell(&library, "TOP").unwrap();
        assert_eq!(before, target.bytes().unwrap());
        target.click((100., 100.)).unwrap();
        let copy = reopen(&target);
        assert_eq!(copy.local("TOP").unwrap()[0]["ref"], "TOP_1");
        assert_eq!(copy.local("TOP_1").unwrap()[0]["ref"], "NAND2_1");
        assert!(copy.local("NAND2").unwrap().is_empty());
        assert_eq!(
            copy.local("NAND2_1").unwrap().len(),
            library.local("NAND2").unwrap().len()
        );
        target.handle(Event::Undo).unwrap();
        assert_eq!(before, target.bytes().unwrap());
        target.handle(Event::Redo).unwrap();
        assert_eq!(target.base.len(), library.base.len());
    }
}
