// SPDX-License-Identifier: MIT
//! FPC process selections and mechanical areas relative to the outline's top left.
//! Sources and scope in docs/pcb-flex.md.
use super::*;
use iced::widget::{column, horizontal_space, pick_list, row, text, text_input};
use pcb_properties::dialog_button;

#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Select(&'static str, String),
    Add,
    Remove(usize),
    Zone(usize, &'static str, String),
    Apply,
    Rigid,
}
fn event(a: Action) -> Msg {
    Msg::Physical(Event::Stack(StackAction::Flex(a)))
}

fn defaults() -> Value {
    json!({
        "layers":"2", "base":"Polyimide", "finished_mm":"0.12", "dielectric_mm":"0.025",
        "copper_um":"18", "inner_um":"18", "foil":"RA", "coverlay":"Yellow",
        "finish":"ENIG 1 uin", "silk":"White", "etest":"100%", "edge_connector":"No",
        "min_track_width_mm":"0.0889", "clearance_mm":"0.0889", "min_drill_mm":"0.3",
        "via_land_mm":"0.55", "opening_mm":"0.1", "opening_gap_mm":"0.15", "zones":[]
    })
}
fn label(en: bool, v: &'static str) -> &'static str {
    if en {
        return v;
    }
    match v {
        "Polyimide" => "Poliimida",
        "Yellow" => "Amarillo",
        "Black" => "Negro",
        "White" => "Blanco",
        "Transparent" => "Transparente",
        "None" => "Sin aplicar",
        "Yes" => "Sí",
        "Hard gold" => "Oro duro",
        "Immersion silver" => "Plata por inmersión",
        "Immersion tin" => "Estaño por inmersión",
        "ENIG + Selective Hard gold" => "ENIG + oro duro selectivo",
        "Bend" => "Doblez",
        "Top" => "Superior",
        "Bottom" => "Inferior",
        "Steel" => "Acero",
        "Aluminum" => "Aluminio",
        "Black FR4" => "FR4 negro",
        _ => v,
    }
}
fn options(en: bool, k: &str) -> Vec<&'static str> {
    choices(k).iter().map(|v| label(en, v)).collect()
}
fn value(en: bool, k: &str, v: &str) -> String {
    choices(k)
        .iter()
        .find(|s| label(en, s) == v)
        .copied()
        .unwrap_or_default()
        .into()
}
fn choices(key: &str) -> &'static [&'static str] {
    match key {
        "layers" => &["2", "4", "6", "8", "10", "12", "14", "16"],
        "base" => &["Polyimide", "PET", "SF230"],
        "foil" => &["RA", "ED"],
        "copper_um" => &["9", "12", "18", "35", "55", "70", "88"],
        "coverlay" => &["Yellow", "Black", "White", "Transparent", "None"],
        "inner_um" => &["12", "18", "35"],
        "etest" => &["100%", "No"],
        "edge_connector" => &["No", "Yes"],
        "finish" => &[
            "ENIG 1 uin",
            "ENIG 2 uin",
            "ENIG 3 uin",
            "OSP",
            "Hard gold",
            "Immersion silver",
            "Immersion tin",
            "ENIG + Selective Hard gold",
            "ENEPIG",
        ],
        "silk" => &["White", "Black", "None"],
        "kind" => &["Bend", "PI", "FR4", "Steel", "Aluminum", "Black FR4"],
        "side" => &["Top", "Bottom"],
        _ => &[],
    }
}
const KEYS: [&str; 18] = [
    "layers",
    "base",
    "finished_mm",
    "dielectric_mm",
    "copper_um",
    "foil",
    "coverlay",
    "finish",
    "silk",
    "edge_connector",
    "etest",
    "inner_um",
    "min_track_width_mm",
    "clearance_mm",
    "min_drill_mm",
    "via_land_mm",
    "opening_mm",
    "opening_gap_mm",
];
fn enabled(p: &Value, k: &str) -> bool {
    match k {
        "inner_um" => p["layers"] != "2",
        "opening_mm" | "opening_gap_mm" => p["coverlay"] != "None",
        _ => true,
    }
}
pub(super) fn number(v: &Value, key: &str) -> Result<f64, String> {
    string(v, key)
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|x| (0.0..=10000.).contains(x))
        .ok_or_else(|| format!("FPC · {key} (mm)"))
}
fn stack(p: &Value) -> Result<Value, String> {
    for k in KEYS.into_iter().filter(|k| enabled(p, k)) {
        if choices(k).is_empty() {
            let n = number(p, k)?;
            if n > 100. || (n < 0.001 && !matches!(k, "opening_mm" | "opening_gap_mm")) {
                return Err(format!("FPC · {k} (mm)"));
            }
        } else if !choices(k).contains(&string(p, k)) {
            return Err(format!("FPC · {k}"));
        }
    }
    let n = number(p, "layers")? as usize;
    let cu = number(p, "copper_um")? / 1000.;
    let inner = if n > 2 {
        number(p, "inner_um")? / 1000.
    } else {
        cu
    };
    let metal = 2. * cu + (n - 2) as f64 * inner;
    let total = number(p, "finished_mm")?;
    // The dielectric spacing excludes both outer films.
    let core = number(p, "dielectric_mm")?;
    if core * (n - 1) as f64 + metal > total + 1e-8 {
        return Err("FPC · Copper and dielectrics exceed total thickness / El cobre y los dieléctricos exceden el espesor final".into());
    }
    if number(p, "via_land_mm")? <= number(p, "min_drill_mm")? {
        return Err(
            "FPC · Via diameter must exceed drill / El diámetro de vía debe superar el taladro"
                .into(),
        );
    }
    let mut s = stackup::defaults(n, &Value::Null);
    for i in 0..2 * n - 1 {
        if i % 2 == 1 {
            s[i]["material"] = p["base"].clone();
            if !string(p, "er").trim().is_empty() {
                let er = number(p, "er")?;
                if !(1.0..=100.).contains(&er) {
                    return Err("εr · 1 – 100".into());
                }
                s[i]["relative_permittivity"] = json!(er);
            }
        }
        s[i]["thickness"] = json!(if i % 2 == 1 {
            core
        } else if i == 0 || i == 2 * n - 2 {
            cu
        } else {
            inner
        });
    }
    Ok(s)
}
pub(super) fn minimum(p: &Value, key: &str) -> f64 {
    if p.is_null() || !enabled(p, key) {
        return 0.;
    }
    number(p, key).unwrap_or(0.)
}
pub(super) fn area(z: &Value, [x, y, _, _]: [f64; 4]) -> Result<[f64; 4], String> {
    let l = x + number(z, "x_mm")?;
    let t = y + number(z, "y_mm")?;
    Ok([l, t, l + number(z, "w_mm")?, t + number(z, "h_mm")?])
}
fn overlaps([x, y, r, b]: [f64; 4], [a, c, u, v]: [f64; 4]) -> bool {
    x < u && y < v && a < r && c < b
}
pub(super) struct Bend {
    pub axis: usize,
    pub start: f64,
    pub radius: f64,
    pub angle: f64,
}
fn degrees(z: &Value) -> Result<f64, String> {
    match z.get("angle_deg") {
        None => Ok(0.),
        Some(_) => number(z, "angle_deg")
            .ok()
            .filter(|v| *v <= 180.)
            .ok_or_else(|| "FPC · Angle / Ángulo 0 – 180°".into()),
    }
}
pub(super) fn bends(p: &Value, bounds: [f64; 4]) -> Result<Vec<Bend>, String> {
    if list(p, "zones").len() > 128 {
        return Err("FPC · 128 zones max".into());
    }
    let mut result = Vec::new();
    for (i, z) in list(p, "zones")
        .iter()
        .enumerate()
        .filter(|(_, z)| z["kind"] == "Bend")
    {
        let angle = degrees(z)?.to_radians();
        if angle == 0. {
            continue;
        }
        let a = area(z, bounds)?;
        let spans =
            |k: usize| (a[k] - bounds[k]).abs() < 1e-7 && (a[k + 2] - bounds[k + 2]).abs() < 1e-7;
        let axis = match (spans(0), spans(1)) {
            (false, true) => 0,
            (true, false) => 1,
            (true, true) => usize::from(a[2] - a[0] < a[3] - a[1]),
            _ => {
                return Err(format!(
                    "FPC #{} · Extend bend across the board / Extiende el doblez de borde a borde",
                    i + 1
                ));
            }
        };
        let radius = number(z, "size_mm")? + number(p, "finished_mm")? / 2.;
        if radius <= 0. {
            return Err("FPC · Invalid radius / Radio inválido".into());
        }
        let arc = angle * radius;
        if arc > a[axis + 2] - a[axis] + 1e-8 {
            return Err(format!(
                "FPC #{} · Bend needs / El doblez necesita ≥ {:.3} mm",
                i + 1,
                arc
            ));
        }
        let start = (a[axis] + a[axis + 2] - arc) / 2.;
        result.push(Bend {
            axis,
            start,
            radius,
            angle: if z["side"] == "Bottom" { -angle } else { angle },
        });
    }
    result.sort_by(|a, b| a.start.total_cmp(&b.start));
    if result.windows(2).any(|w| {
        w[0].axis != w[1].axis || w[0].start + w[0].angle.abs() * w[0].radius > w[1].start + 1e-8
    }) {
        return Err("FPC · Overlapping bends / Dobleces superpuestos".into());
    }
    Ok(result)
}
fn validate(p: &Value, b: &Value) -> Result<(), String> {
    let bounds = pcb::outline(b)?;
    let [_, _, r, h] = bounds;
    let zones = p["zones"]
        .as_array()
        .filter(|a| a.len() <= 128)
        .ok_or("FPC · zones")?;
    let mut previous = vec![];
    for (i, z) in zones.iter().enumerate() {
        let a = area(z, bounds)?;
        let [l, t, u, v] = a;
        let k = string(z, "kind");
        let side = string(z, "side");
        let d = number(z, "size_mm")?;
        let range = if k == "Bend" {
            0.001..=10000.
        } else {
            0.001..=100.
        };
        if !choices("kind").contains(&k)
            || !choices("side").contains(&side)
            || !range.contains(&d)
            || u <= l
            || v <= t
            || u > r + 1e-8
            || v > h + 1e-8
        {
            return Err(format!(
                "FPC #{} · Check area and thickness/radius / Revisa área y espesor/radio ({range:?} mm)",
                i + 1
            ));
        }
        for &(other, bend, s) in &previous {
            if (bend || k == "Bend" || s == side) && overlaps(a, other) {
                return Err(format!("FPC #{} · Overlap / Solapamiento", i + 1));
            }
        }
        previous.push((a, k == "Bend", side));
    }
    bends(p, bounds)?;
    Ok(())
}
pub(super) fn check_via(
    p: &Value,
    bounds: [f64; 4],
    (x, y): Pt,
    diameter: f64,
) -> Result<(), String> {
    let d = diameter / 2.;
    for (i, z) in list(p, "zones").iter().enumerate() {
        if z["kind"] == "Bend" && overlaps(area(z, bounds)?, [x - d, y - d, x + d, y + d]) {
            return Err(format!("FPC #{} · Via in bend / Vía en doblez", i + 1));
        }
    }
    Ok(())
}
pub(super) fn check(b: &Value) -> Result<(), String> {
    let p = &b["flex"];
    if p.is_null() {
        return Ok(());
    }
    let expected = stack(p)?;
    if expected != b["stackup"] {
        return Err("FPC · Stack mismatch / Apilado incompatible".into());
    }
    validate(p, b)?;
    for t in list(b, "tracks") {
        if num(t, "width_mm", 0.25) < minimum(p, "min_track_width_mm") {
            return Err("FPC · Track width / Ancho de pista".into());
        }
    }
    for f in list(b, "footprints") {
        for pad in list(f, "pads") {
            let d = num(
                pad,
                "drill_mm",
                if pad["pad_type"] == "smd" { 0. } else { 1. },
            );
            if d > 0. && d < minimum(p, "min_drill_mm") {
                return Err(format!(
                    "FPC · Drill / Taladro · {}",
                    string(f, "reference")
                ));
            }
        }
    }
    let bounds = pcb::outline(b)?;
    for v in list(b, "vias") {
        check_via(p, bounds, pcb::mm(v), num(v, "diameter_mm", 0.7))?;
    }
    for (i, z) in list(p, "zones")
        .iter()
        .enumerate()
        .filter(|(_, z)| z["kind"] == "Bend")
    {
        let a = area(z, bounds)?;
        for f in list(b, "footprints") {
            for pad in list(f, "pads") {
                let s = Shape::new("", pcb::pad_outline(f, pad), WHITE, 0., true);
                if overlaps(a, s.bounds) {
                    return Err(format!(
                        "FPC #{} · Pad in bend / Pad en doblez · {}",
                        i + 1,
                        string(f, "reference")
                    ));
                }
            }
        }
    }
    Ok(())
}
pub(super) fn render(b: &Value, bounds: [f64; 4], out: &mut Vec<Shape>) -> Result<(), String> {
    for z in list(&b["flex"], "zones").iter().take(128) {
        let [x, y, r, h] = area(z, bounds)?;
        let (layer, c) = if z["kind"] == "Bend" {
            ("FPC.Bend", 0xffae35)
        } else if z["side"] == "Top" {
            ("FPC.Top", 0x29dbc8)
        } else {
            ("FPC.Bottom", 0xbf93ff)
        };
        out.push(Shape::new(layer, rect(x, y, r, h), rgb(c), 0.16, false));
    }
    Ok(())
}

pub(super) fn files(b: &Value, files: &mut Vec<(String, String)>) -> Result<(), String> {
    let p = &b["flex"];
    if p.is_null() {
        return Ok(());
    }
    check(b)?;
    let [x, y, _, bottom] = pcb::outline(b)?;
    let mut notes = String::from(
        "NODALAB FPC - confirm stack, bend radius and process with fabricator before release.\nFinished thickness excludes stiffeners. Mask files are coverlay openings.\n",
    );
    for key in KEYS.into_iter().filter(|k| enabled(p, k)) {
        let value = if choices(key).is_empty() {
            number(p, key)?.to_string()
        } else {
            string(p, key).to_owned()
        };
        notes += &format!("{key} = {value}\n");
    }
    notes += "Mechanical layers in Gerber coordinates (mm, lower left). Bend layers are reference only.\n";
    for (i, z) in list(p, "zones").iter().enumerate() {
        let [l, t, r, h] = area(z, [x, y, 0., bottom])?;
        let bend = z["kind"] == "Bend";
        let role = if bend { "Bend" } else { "Stiffener" };
        let name = format!("FPC-{}-{}-{}.gbr", i + 1, role, string(z, "side"));
        let vertices = rect(l, t, r, h)
            .into_iter()
            .map(|(u, v)| engine::PlotPoint {
                x: u - x,
                y: bottom - v,
            })
            .collect::<Vec<_>>();
        let shape = engine::PlotShape {
            offset: 0,
            count: vertices.len(),
            width_mm: 0.,
        };
        let data = engine::gerber(0, &[shape], &vertices)
            .ok_or("FPC Gerber")?
            .replace("Copper,L1,Top", &format!("Other,{role}"));
        notes += &format!(
            "{name} - {} {} = {} mm\n",
            string(z, "kind"),
            if bend { "radius" } else { "thickness" },
            number(z, "size_mm")?
        );
        if bend {
            notes += &format!(
                "Inner face = {}, angle = {} deg, radius measured on inside surface.\n",
                string(z, "side"),
                degrees(z)?
            );
        }
        files.push((name, data));
    }
    files.push(("FPC-order.txt".into(), notes));
    Ok(())
}

pub(super) struct Draft {
    pub settings: Value,
    pub error: Option<String>,
}
impl Draft {
    pub fn new(b: &Value) -> Self {
        Self {
            settings: b
                .get("flex")
                .filter(|p| p["zones"].is_array())
                .cloned()
                .unwrap_or_else(defaults),
            error: None,
        }
    }
    pub fn update(&mut self, a: Action, w: &mut Workspace) -> Result<bool, String> {
        self.error = None;
        let p = &mut self.settings;
        match a {
            Action::Select(k, v) => p[k] = json!(v),
            Action::Add => {
                let zones = p["zones"].as_array_mut().ok_or("FPC zones")?;
                if zones.len() >= 128 {
                    return Err("128 zones max".into());
                }
                let [x, y, r, b] = w.board_outline()?;
                let (width, height) = (r - x, b - y);
                let (u, v) = if width >= height {
                    (width.min(5.), height)
                } else {
                    (width, height.min(5.))
                };
                zones.push(json!({"kind":"Bend","side":"Top","x_mm":((width-u)/2.).to_string(),"y_mm":((height-v)/2.).to_string(),"w_mm":u.to_string(),"h_mm":v.to_string(),"size_mm":"2","angle_deg":"90"}));
            }
            Action::Remove(i) => {
                if i < list(p, "zones").len() {
                    p["zones"].as_array_mut().unwrap().remove(i);
                }
            }
            Action::Zone(i, k, v) if i < list(p, "zones").len() => {
                if k == "kind" {
                    if v == "Bend" {
                        p["zones"][i]["angle_deg"] = json!("90")
                    } else {
                        p["zones"][i].as_object_mut().unwrap().remove("angle_deg");
                    }
                    p["zones"][i]["size_mm"] = json!(if v == "Bend" { "2" } else { "0.2" });
                }
                p["zones"][i][k] = json!(v);
            }
            Action::Apply => {
                let s = stack(p)?;
                validate(p, &w.effective_board()?)?;
                if &w.board()["flex"] != p || w.board()["stackup"] != s {
                    w.commit_board_settings(json!({"physical_stack":s,"flex":p}))?;
                }
                return Ok(true);
            }
            _ => (),
        }
        Ok(false)
    }
    pub fn view<'a>(&'a self, base: Element<'a, Msg>, en: bool) -> Element<'a, Msg> {
        let tr = |a: &'static str, b: &'static str| if en { a } else { b };
        let p = &self.settings;
        let mut col = column![
            row![
                text(tr("Physical stackup", "Apilado físico")).size(17),
                horizontal_space(),
                dialog_button(tr("Rigid", "Rígida"), Some(event(Action::Rigid)), false),
                dialog_button("Flexible", Some(event(Action::Open)), true)
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center)
        ]
        .spacing(6)
        .padding([0, 12]);
        let labels = [
            tr("Copper layers", "Capas de cobre"),
            "Base",
            tr("Finished thickness (mm)", "Espesor final (mm)"),
            tr("Dielectric per gap (mm)", "Dieléctrico entre capas (mm)"),
            tr("Outer Cu (µm)", "Cu ext. (µm)"),
            tr(
                "Copper foil (rolled / deposited)",
                "Lámina (laminada / depositada)",
            ),
            "Coverlay",
            tr("Finish", "Acabado"),
            tr("Silkscreen", "Serigrafía"),
            tr("Edge connector", "Conector de borde"),
            tr("E-test", "Prueba eléctrica"),
            tr("Inner Cu (µm)", "Cu int. (µm)"),
            tr("Track (mm)", "Pista (mm)"),
            tr("Clearance (mm)", "Separación (mm)"),
            tr("Drill (mm)", "Taladro (mm)"),
            tr("Via Ø (mm)", "Ø vía (mm)"),
            tr("Expansion (mm)", "Expansión (mm)"),
            tr("Opening to copper (mm)", "Ventana a cobre (mm)"),
        ];
        for i in (0..KEYS.len()).step_by(3) {
            if i == 12 {
                col = col.push(
                    text(tr(
                        "Process limits · Stricter design rules remain active",
                        "Límites de fabricación · Se conservan las reglas más estrictas",
                    ))
                    .size(14),
                );
            }
            let mut line = row![].spacing(14);
            for i in i..i + 3 {
                let k = KEYS[i];
                if !enabled(p, k) {
                    line = line.push(iced::widget::Space::with_width(Fill));
                    continue;
                }
                let input: Element<'a, Msg> = if choices(k).is_empty() {
                    text_input("", string(p, k))
                        .on_input(move |v| event(Action::Select(k, v)))
                        .size(13)
                        .style(crate::ui::field_style)
                        .width(Fill)
                        .into()
                } else {
                    pick_list(
                        options(en, k),
                        choices(k)
                            .iter()
                            .copied()
                            .find(|&s| s == string(p, k))
                            .map(|s| label(en, s)),
                        move |v| event(Action::Select(k, value(en, k, v))),
                    )
                    .text_size(13)
                    .width(Fill)
                    .into()
                };
                line = line.push(
                    column![text(labels[i]).size(12), input]
                        .width(Fill)
                        .spacing(2),
                );
            }
            col = col.push(line);
        }

        col = col.push(
            row![
                text("εr").size(13),
                text_input(tr("Optional", "Opcional"), string(p, "er"))
                    .on_input(|v| event(Action::Select("er", v)))
                    .width(100)
                    .size(13)
                    .style(crate::ui::field_style),
                text(tr(
                    "Use the material data sheet for impedance calculations.",
                    "Para calcular impedancia, consulta la ficha del material."
                ))
                .size(12)
            ]
            .align_y(iced::Alignment::Center)
            .spacing(8),
        );
        if string(p, "base").starts_with("PET") {
            col = col.push(
                text(tr(
                    "PET · Verify soldering temperature restrictions.",
                    "PET · Verifica los límites de temperatura de soldadura.",
                ))
                .size(13),
            );
        }
        col = col.push(
            row![
                text(tr("Bends and stiffeners", "Dobleces y refuerzos")).size(16),
                horizontal_space(),
                dialog_button(tr("+ Area", "+ Área"), Some(event(Action::Add)), false)
            ]
            .align_y(iced::Alignment::Center),
        );
        col=col.push(text(tr("mm from top left · R = inner radius, t = stiffener thickness. Bend across the full board, 0–180°.","mm desde arriba a la izquierda · R interior, t del refuerzo. Doblez de borde a borde, 0–180°.")).size(12));
        col = col.push(
            row![
                text(tr("Type", "Tipo")).width(115),
                text(tr("Face", "Cara")).width(95),
                text("X").width(62),
                text("Y").width(62),
                text(tr("Width", "Ancho")).width(62),
                text(tr("Height", "Alto")).width(62),
                text("R / t").width(62),
                text(tr("Angle °", "Ángulo °")).width(62)
            ]
            .spacing(6),
        );
        for (i, z) in list(p, "zones").iter().enumerate() {
            let select = |k: &'static str, width: u16| {
                pick_list(
                    options(en, k),
                    choices(k)
                        .iter()
                        .copied()
                        .find(|&s| s == string(z, k))
                        .map(|s| label(en, s)),
                    move |v| event(Action::Zone(i, k, value(en, k, v))),
                )
                .text_size(13)
                .width(width)
            };
            let mut r = row![select("kind", 115), select("side", 95)].spacing(6);
            for k in ["x_mm", "y_mm", "w_mm", "h_mm", "size_mm"] {
                r = r.push(
                    text_input("", string(z, k))
                        .on_input(move |v| event(Action::Zone(i, k, v)))
                        .width(62)
                        .size(13)
                        .style(crate::ui::field_style),
                );
            }
            if z["kind"] == "Bend" {
                r = r.push(
                    text_input("0", string(z, "angle_deg"))
                        .on_input(move |v| event(Action::Zone(i, "angle_deg", v)))
                        .width(62)
                        .size(13)
                        .style(crate::ui::field_style),
                );
            } else {
                r = r.push(iced::widget::Space::with_width(62));
            }
            col = col.push(r.push(dialog_button("×", Some(event(Action::Remove(i))), false)));
        }
        if let Some(e) = &self.error {
            col = col.push(text(e).size(13).color(rgb(0xf48168)))
        }
        let buttons = row![].spacing(8);
        col = col.push(
            buttons
                .push(horizontal_space())
                .push(dialog_button(
                    tr("Cancel", "Cancelar"),
                    Some(Msg::Physical(Event::Esc)),
                    false,
                ))
                .push(dialog_button(
                    tr("Apply", "Aplicar"),
                    Some(event(Action::Apply)),
                    true,
                )),
        );
        pcb_properties::modal(base, col.into(), 760, 660)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Workspace {
        Workspace::from_bytes(
            "FPC.kpcb".into(),
            include_bytes!("../../../examples/FPC-4.kpcb").to_vec(),
            false,
        )
        .unwrap()
    }
    fn act(w: &mut Workspace, a: Action) {
        if matches!(a, Action::Open) {
            w.handle(Event::Stack(StackAction::Edit)).unwrap();
        }
        w.handle(Event::Stack(StackAction::Flex(a))).unwrap();
    }
    #[test]
    fn apply_undo_reopen_restore() {
        let mut w = Workspace::new_pcb().unwrap();
        let original = w.bytes().unwrap();
        act(&mut w, Action::Open);
        act(&mut w, Action::Select("finished_mm", "0.2".into()));
        act(&mut w, Action::Select("layers", "4".into()));
        act(&mut w, Action::Select("inner_um", "12".into()));
        act(&mut w, Action::Select("er", "3.4".into()));
        act(&mut w, Action::Add);
        act(&mut w, Action::Zone(0, "kind", "Aluminum".into()));
        act(&mut w, Action::Apply);
        assert_eq!(w.board()["stackup"][2]["thickness"], 0.012);
        assert_eq!(w.board()["stackup"][1]["relative_permittivity"], 3.4);
        check(w.board()).unwrap();
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.bytes().unwrap(), original);
        w.handle(Event::Redo).unwrap();
        let mut reopened =
            Workspace::from_bytes("flex.kpcb".into(), w.bytes().unwrap(), false).unwrap();
        assert_eq!(reopened.board()["flex"]["zones"][0]["kind"], "Aluminum");
        act(&mut reopened, Action::Open);
        act(&mut reopened, Action::Rigid);
        reopened.handle(Event::Stack(StackAction::Apply)).unwrap();
        assert!(reopened.board().get("flex").is_none());
        assert_eq!(reopened.board()["stackup"][1]["material"], "FR-4");
    }
    #[test]
    fn mechanical_gerbers_and_rules() {
        let w = sample();
        let mut b = w.effective_board().unwrap();
        let report = drc::check(&w);
        assert_eq!(report.errors, 0, "{}", report.text);
        w.assembly_viewer().unwrap();
        let zip = fabrication::export(&b, ExportFormat::Gerber).unwrap();
        let s = String::from_utf8_lossy(&zip);
        for part in [
            "FPC-order.txt",
            "FPC-1-Stiffener-Bottom.gbr",
            "FPC-2-Bend-Top.gbr",
            "FileFunction,Other,Stiffener",
            "X20000000Y10000000D02",
            "ADD11C,0.2",
        ] {
            assert!(s.contains(part), "{part}")
        }
        assert!(!s.contains("F.SilkS.gbr"));
        assert_eq!(via::rule(&b, "N1", "clearance_mm", 0.2).unwrap(), 0.2);
        b["rules"]["clearance_mm"] = json!(0.04);
        assert_eq!(via::rule(&b, "N1", "clearance_mm", 0.2).unwrap(), 0.0889);
        b["vias"] = json!([{"x_mm":25,"y_mm":5,"diameter_mm":0.7,"drill_mm":0.3}]);
        assert!(check(&b).unwrap_err().contains("Via"));
        assert!(fabrication::export(&b, ExportFormat::Gerber).is_err());
        b["vias"] = json!([]);
        b["flex"]["zones"][1]["x_mm"] = json!("45");
        assert!(check(&b).is_err());
        b["flex"]["zones"][1]["x_mm"] = json!("0");
        assert!(check(&b).unwrap_err().contains("Overlap"));
    }
    #[test]
    fn angle_survives_editor_history_and_gerber_notes() {
        let mut w = sample();
        act(&mut w, Action::Open);
        act(&mut w, Action::Zone(1, "angle_deg", "60,5".into()));
        act(&mut w, Action::Apply);
        let b = w.effective_board().unwrap();
        assert_eq!(degrees(&b["flex"]["zones"][1]).unwrap(), 60.5);
        let archive = fabrication::export(&b, ExportFormat::Gerber).unwrap();
        assert!(String::from_utf8_lossy(&archive).contains("angle = 60.5 deg"));
        let opened = Workspace::from_bytes("bend.kpcb".into(), w.bytes().unwrap(), false).unwrap();
        assert_eq!(opened.board()["flex"], b["flex"]);
        w.handle(Event::Undo).unwrap();
        assert_eq!(w.board()["flex"]["zones"][1]["angle_deg"], "90");
    }
    #[test]
    fn rejects_invalid_stacks_and_zone_materials() {
        let mut p = defaults();
        p["layers"] = json!("3");
        assert!(stack(&p).is_err());
        p["layers"] = json!("2");
        p["copper_um"] = json!("70");
        assert!(stack(&p).is_err());
        let mut b = sample().effective_board().unwrap();
        b["flex"]["zones"][0]["kind"] = json!("Unknown");
        assert!(check(&b).is_err());
        b["flex"]["zones"][0]["kind"] = json!("PI");
        b["flex"]["zones"][0]["size_mm"] = json!("0");
        assert!(check(&b).is_err());
    }
}
#[cfg(test)]
#[test]
fn bend_angle_requires_a_full_span_and_enough_material() {
    let mut p = defaults();
    let bounds = [1., 2., 51., 12.];
    p["zones"] = json!([{"kind":"Bend","side":"Top","x_mm":"20","y_mm":"0","w_mm":"5","h_mm":"10","size_mm":"3","angle_deg":"90"}]);
    assert_eq!(bends(&p, bounds).unwrap().len(), 1);
    for angle in ["-1", "180", "181", "NaN"] {
        p["zones"][0]["angle_deg"] = json!(angle);
        assert!(bends(&p, bounds).is_err());
    }
    p["zones"][0]["angle_deg"] = json!("45,5");
    p["zones"][0]["h_mm"] = json!("8");
    assert!(bends(&p, bounds).is_err());
}
