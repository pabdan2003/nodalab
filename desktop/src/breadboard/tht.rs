// SPDX-License-Identifier: MIT
//! The installed app and the library exporter share a single STEP source.
//! Logical symbols without a matching package use a header adapter.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};
mod step;
use step::Part;
const METAL: u32 = 0xc3ccd5;
const BLACK: u32 = 0x303340;
const GOLD: u32 = 0xeeb556;
const WHITE: u32 = 0xf1eee4;
const TEAL: u32 = 0x126c63;
const GRID: f64 = 2.54;
pub(super) type Mesh = Arc<[physical::Tri]>;

pub(super) fn dual(k: &str, n: usize) -> bool {
    k == "IC555" && n == 8 || !k.is_empty() && n >= 8 && (boards::TYPES.contains(&k) || n > 12)
}
#[cfg(test)]
fn family(k: &str) -> &'static str {
    match k {
        "MB102" => "Power",
        "R" | "L" | "C" | "C_CERAMIC" | "C_ELECTROLYTIC" | "Z" | "POT" | "SHUNT" => "Passives",
        "IC555" | "TL082" | "LM741" | "TL081" | "LM321" | "OPAMP" => "IntegratedCircuits",
        "XFMR" | "XFMR_CT" | "BRIDGE" => "Power",
        "SPDT" | "SPST" | "SPDT3" | "DPDT" | "RELAY" | "KEYPAD4X4" => "Controls",
        "LDR" | "NTC" | "PTC" | "PTC_SWITCH" | "FSR" | "STRAIN" | "PT100" | "PT1000" | "LM35"
        | "TMP36" | "TMP37" | "NTCLE100E3103JB0" | "NTCLE100E3104JB0" => "Sensors",
        "V" | "I" | "VAC" | "GND" | "FGEN" | "PORT" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "OSC"
        | "MULTIMETER" => "Connections",
        "LAMP" | "LED" => "Optoelectronics",
        _ if boards::TYPES.contains(&k) => "DevelopmentBoards",
        _ => match catalog::symbol(k) {
            "D" => "Diodes",
            "REGULATOR" => "Regulators",
            "BJT_NPN" | "BJT_PNP" | "NMOS" | "PMOS" => "Transistors",
            _ => "Logic",
        },
    }
}
fn package(k: &str) -> &'static str {
    match k {
        "R" | "L" | "SHUNT" => "Axial",
        "C" | "C_ELECTROLYTIC" => "Radial",
        "C_CERAMIC" | "NTC" | "PTC" | "PTC_SWITCH" | "NTCLE100E3103JB0" | "NTCLE100E3104JB0" => {
            "Disc"
        }
        "FSR" | "LDR" => "Round",
        "LAMP" => "Lamp",
        "POT" => "Trimmer",
        "V" | "I" | "PORT" | "GND" | "VAC" | "FGEN" | "MULTIMETER" | "OSC" | "NET_LABEL_IN"
        | "NET_LABEL_OUT" => "Header",
        "SPST" | "SPDT" | "SPDT3" | "DPDT" => "Slide",
        "XFMR" | "XFMR_CT" => "Transformer",
        "RELAY" => "Relay",
        "BRIDGE" => "Inline",
        "KEYPAD4X4" => "Keypad",
        "IC555" => "DIP8",
        "LED" => "LED5",
        "MB102" => "DualRail",
        "2N3904" | "2N3906" | "BC547B" | "BC557B" | "BJT_NPN" | "BJT_PNP" | "LM35" | "TMP36"
        | "TMP37" => "TO92-Formed",
        "1N4148" => "DO35",
        "SS14" | "BAT54" | "2N7002" | "MMBT3904" | "MMBT3906" | "LM321" => "SMD-Adapter",
        _ if k.starts_with("BC8") => "SMD-Adapter",
        _ => match catalog::symbol(k) {
            "REGULATOR" => "TO220",
            "D" => "DO41",
            _ => "Adapter",
        },
    }
}
pub(super) fn filename(k: &str, n: usize) -> String {
    let pitch = if n == 2 {
        (sockets(2, 2, k)[1] - 2) / ROWS
    } else {
        1
    };
    format!(
        "{}_{}_{}P_P{:.2}_THT.stp",
        k,
        package(k),
        n,
        pitch as f64 * GRID
    )
}
fn adapter(p: &mut Part, k: &str, n: usize, w: f64) {
    let dev = boards::TYPES.contains(&k);
    let d = if dual(k, n) { 10.2 } else { 5.8 };
    let l = (w + 2.54).max(5.1);
    p.block(
        [0., 0., 1.1],
        [l, d, 1.05],
        if dev { 0x285bad } else { TEAL },
    );
    p.block(
        [0., 0., 2.15],
        [(l * 0.45).clamp(2., 8.), d * 0.52, 1.65],
        BLACK,
    );
    for s in [-1., 1.] {
        for i in -1..=1 {
            p.block(
                [i as f64 * l.min(8.) * 0.14, s * d * 0.31, 2.18],
                [0.43, 0.84, 0.32],
                METAL,
            )
        }
    }
    p.round([-l / 2. + 0.74, 1.65, 2.16], 0.35, 0.09, WHITE);
    if dev {
        p.block([-l / 2. + 2., 0., 2.17], [5.8, 6.4, 2.6], METAL);
        p.block([-l / 2. - 0.93, 0., 2.64], [0.15, 5.2, 1.58], BLACK);
        for j in 0..4 {
            p.block(
                [l / 2. - 3.2 - j as f64 * 2., 0., 2.18],
                [1., 1.9, 0.7],
                0xb6a080,
            )
        }
    }
}
fn component(k: &str, n: usize) -> Part {
    let mut p = Part::default();
    let row = if dual(k, n) { 7 } else { 4 };
    let pins = sockets(row, n, k);
    let mut sites = Vec::new();
    for &pin in &pins {
        let y = if pin % ROWS == 6 && row == 7 {
            3. * GRID
        } else {
            0.
        };
        sites.push([(pin / ROWS) as f64 * GRID, y]);
    }
    let mean = |i: usize| sites.iter().map(|p| p[i]).sum::<f64>() / n as f64;
    let (mx, my) = (mean(0), mean(1));
    let w = sites.iter().map(|p| p[0]).fold(0., f64::max);
    let axial = matches!(package(k), "DO35" | "DO41" | "Axial");
    for [x, y] in sites {
        let (x, y) = (x - mx, y - my);
        p.block(
            [x, y, -3.6],
            [0.48, 0.48, if axial { 5.45 } else { 5.9 }],
            METAL,
        );
        if axial {
            p.bar([x, 0., 1.75], [x.signum() * 1.7, 0., 1.75], 0.245, METAL);
        }
        if dual(k, n) {
            p.block([x, y * 0.875, 1.5], [0.53, 1.36, 0.55], METAL)
        }
    }
    let body = package(k);
    match k {
        "R" | "SHUNT" | "L" => {
            p.bar(
                [-3.16, 0., 1.75],
                [3.16, 0., 1.75],
                1.24,
                if k == "L" { 0x7ba98b } else { 0xe9bd83 },
            );
            let bands = if k == "L" {
                [0x774426, 0x382931, 0xca5f28, GOLD]
            } else {
                [0x89391c, 0x211e22, 0xd43729, GOLD]
            };
            for (x, c) in [-2.45, -1.35, -0.2, 1.99].into_iter().zip(bands) {
                p.bar([x, 0., 1.75], [x + 0.43, 0., 1.75], 1.27, c)
            }
        }
        "C" | "C_ELECTROLYTIC" => {
            p.round([0., 0., 0.38], 3.5, 0.6, BLACK);
            p.round([0., 0., 0.98], 3.58, 8.8, 0x205190);
            p.round([0., 0., 9.78], 3.22, 0.2, METAL);
            p.block([3.39, 0., 1.], [0.39, 1.52, 8.75], 0xaac6d6);
            for i in 0..4 {
                p.block([3.595, 0., 2.1 + i as f64 * 2.], [0.07, 0.95, 0.2], BLACK)
            }
            for size in [[4., 0.14, 0.06], [0.14, 4., 0.06]] {
                p.block([0., 0., 10.], size, 0x657588)
            }
        }
        "LED" | "LAMP" => {
            let c = if k == "LED" { 0xe5323d } else { 0xffd486 };
            p.round([0., 0., 0.48], 2.87, 0.9, 0x92302c);
            p.round([0., 0., 1.38], 2.48, 4.42, c);
            for i in 0..8 {
                let ring = |i: usize| {
                    let (sin, cos) = (i as f64 * 1.52 / 8.).sin_cos();
                    (5.8 + 2.48 * sin, 2.48 * cos)
                };
                p.frustum(ring(i), ring(i + 1), c);
            }
        }
        "C_CERAMIC" | "PTC" | "NTC" | "PTC_SWITCH" | "NTCLE100E3103JB0" | "NTCLE100E3104JB0" => {
            p.bar(
                [0., -1.19, 4.2],
                [0., 1.19, 4.2],
                3.72,
                if k == "C_CERAMIC" { 0xd07b30 } else { 0x3d6b93 },
            );
        }
        "LDR" | "FSR" => {
            p.round([0., 0., 0.7], 3.2, 1.4, 0x815235);
            p.round([0., 0., 2.1], 3., 0.3, 0xeeb975);
            for i in -2..=2 {
                p.block([i as f64 * 0.88, 0., 2.4], [0.37, 3.94, 0.1], 0x99502e)
            }
        }
        "IC555" => {
            p.block([0., 0., 0.93], [9.6, 6.42, 3.25], BLACK);
            p.block([0., 0., 4.18], [9.25, 6.06, 0.19], 0x3c414f);
            p.round([-3.62, -1.9, 4.37], 0.44, 0.07, 0xc2c3be);
            p.round([-4.26, 0., 4.37], 0.5, 0.07, 0x11151c);
        }
        "POT" => {
            p.block([0., 0., 0.7], [7.5, 5., 5.4], 0x1c78ac);
            p.round([0., 0., 6.1], 1.86, 1.35, GOLD);
            p.block([0., 0., 7.45], [2.8, 0.48, 0.04], BLACK);
        }
        "SPST" | "SPDT" | "SPDT3" | "DPDT" => {
            p.block([0., 0., 0.7], [w + 2., 5.4, 3.1], BLACK);
            p.block([0., 0., 3.8], [w + 2., 5.4, 0.53], METAL);
            p.block([0., 0., 4.33], [w * 0.84, 2.4, 0.14], 0x11161b);
            p.block([-w * 0.19, 0., 4.47], [2.1, 2., 2.41], 0xc74634);
        }
        "XFMR" | "XFMR_CT" => {
            p.block([0., 0., 1.], [w + 2., 9., 7.], BLACK);
            p.block([0., 0., 1.1], [w * 0.64, 9.3, 7.3], 0xbd6738);
            for j in -2..=2 {
                p.block([j as f64 * 0.65, 0., 8.4], [0.23, 9., 0.18], 0xee9b51)
            }
        }
        "RELAY" | "BRIDGE" => {
            p.block(
                [0., 0., 0.94],
                [w + 2.15, 5.5, 6.6],
                if k == "RELAY" { 0x216daa } else { BLACK },
            );
            p.round([-w / 2., -1.4, 7.54], 0.44, 0.1, WHITE)
        }
        "KEYPAD4X4" => {
            p.block([0., 0., 0.6], [w + 2., 10., 1.5], BLACK);
            for i in 0..4 {
                for j in 0..4 {
                    p.block(
                        [(i as f64 - 1.5) * 4.5, (j as f64 - 1.5) * 2.3, 2.1],
                        [4., 2., 0.82],
                        if j == 3 || i == 3 { 0xd55333 } else { 0x415674 },
                    )
                }
            }
        }
        _ if axial => {
            let r = if body == "DO35" { 0.94 } else { 1.35 };
            p.bar(
                [-2.62, 0., 1.75],
                [2.62, 0., 1.75],
                r,
                if body == "DO35" { 0xe18c52 } else { BLACK },
            );
            p.bar([-2.12, 0., 1.75], [-1.46, 0., 1.75], r + 0.02, WHITE);
        }
        _ if body == "TO220" => {
            p.block([0., 0., 2.], [9.95, 4.36, 8.56], BLACK);
            p.block([0., 1.7, 10.56], [9.95, 0.91, 6.1], METAL);
            p.bar([0., 1.19, 13.8], [0., 2.19, 13.8], 1.69, 0x343942);
        }
        _ if body == "TO92-Formed" => {
            p.block([0., 0., 2.], [5.9, 3.5, 4.98], BLACK);
            p.block([0., 0.95, 2.], [4.6, 2.52, 4.98], BLACK)
        }
        "V" | "I" | "GND" | "PORT" | "VAC" | "NET_LABEL_IN" | "NET_LABEL_OUT" | "OSC"
        | "MULTIMETER" | "FGEN" => {
            for i in 0..n {
                let x = if n == 1 {
                    0.
                } else {
                    w * i as f64 / (n - 1) as f64 - mx
                };
                p.block([x, 0., 0.5], [2.45, 2.5, 2.1], BLACK);
                p.block([x, 0., 2.6], [0.64, 0.64, 4.2], GOLD)
            }
        }
        _ => adapter(&mut p, k, n, w),
    }
    p
}
// Board centre at the origin. Jacks face left. Positive Y is the upper rail.
fn regulator(rails: [u8; 2]) -> Part {
    let mut p = Part::default();
    p.block([0., 0., 0.1], [24., 46.5, 1.45], 0x162631);
    for y in [-20.32, 20.32] {
        for x in [-5.08, -2.54, 0.] {
            p.block([x, y, 1.55], [2.5, 3., 1.74], BLACK);
            p.block([x, y, 3.29], [0.65, 0.65, 2.5], GOLD);
        }
        let x = match rails[usize::from(y < 0.)] {
            33 => -5.08,
            50 => 0.,
            _ => -2.54,
        };
        p.block([x, y, 3.29], [2.22, 2.85, 3.1], 0xffbf2c);
        p.block([x, y, 6.39], [1.13, 1.65, 0.15], 0xf9db84);
        for h in [y - 1.27, y + 1.27] {
            p.block([9.53, h, -3.4], [0.65, 0.65, 5.2], GOLD);
            p.round([9.53, h, 1.55], 0.83, 0.33, METAL)
        }
        let s = y.signum();
        p.block([3.4, 12.5 * s, 1.55], [5.5, 4., 1.74], BLACK);
        p.block([3.4, 15.05 * s, 1.55], [3.9, 1.1, 0.49], METAL);
        for x in [1.7, 3.4, 5.1] {
            p.block([x, 9.48 * s, 1.55], [0.87, 2.2, 0.45], METAL)
        }
        for x in [-8., -5.5, -3., -0.5] {
            p.round([x, 15.9 * s, 1.55], 0.72, 0.22, GOLD);
            p.round([x, 15.9 * s, 1.77], 0.35, 0.12, BLACK)
        }
        for x in [2.1, 8.2] {
            p.round([x, s * 5.96, 1.55], 2.25, 5.4, BLACK);
            p.round([x, s * 5.96, 6.95], 2.05, 0.3, METAL);
            p.block([x, s * 5.96, 7.25], [2.95, 0.24, 0.1], 0x788088);
        }
        for x in [1.65, 4.19, 6.73, 9.27] {
            p.block([x, 1.27 * s, 1.55], [2.47, 2.47, 2.], BLACK);
            p.block([x, 1.27 * s, 3.55], [0.62, 0.62, 4.74], GOLD);
        }
    }
    // Coaxial DC socket, sleeve, insulator and centre contact.
    p.block([-6., 8.2, 1.55], [11.4, 9., 10.], 0x252733);
    for (x, r, c) in [
        (-13.2, 4.5, BLACK),
        (-13.32, 3.6, METAL),
        (-13.45, 3.19, 0x090b11),
        (-13.53, 1., GOLD),
    ] {
        p.bar([x, 8.2, 6.55], [-11.7, 8.2, 6.55], r, c)
    }
    p.block([-6., -8.5, 1.55], [13.6, 12.6, 5.8], METAL);
    p.block([-12.88, -8.5, 2.08], [0.19, 11.7, 4.74], BLACK);
    p.block([-13., -8.5, 2.64], [0.32, 10.7, 1.6], WHITE);
    for j in 0..4 {
        p.block(
            [-13.2, -12.25 + 2.5 * j as f64, 4.24],
            [0.48, 0.78, 0.25],
            GOLD,
        )
    }
    for y in [-11.3, -5.7] {
        p.block([-8.6, y, 7.35], [2.1, 1.86, 0.1], BLACK)
    }
    p.block([-8.5, 0.77, 1.55], [5.44, 4.9, 3.6], BLACK);
    p.block([-8.5, 0.77, 5.15], [4., 3.8, 2.4], WHITE);
    p.round(
        [-3.1, 0., 1.55],
        1.27,
        3.95,
        if rails == [0; 2] { 0x346452 } else { 0x46ef78 },
    );
    p.round(
        [-3.1, 0., 5.5],
        0.86,
        0.25,
        if rails == [0; 2] { 0x509264 } else { 0x99ff9d },
    );
    p
}

fn make(k: &str, n: usize) -> String {
    let p = if k == "MB102" {
        regulator([0; 2])
    } else {
        component(k, n)
    };
    p.finish(filename(k, n).trim_end_matches(".stp"))
}
fn parse(data: &str) -> Result<Mesh, String> {
    let m = nodalab_engine::pcb_step_mesh::parse_step(data.as_bytes())?;
    if !(1..=60_000).contains(&m.triangles.len()) {
        return Err("Invalid THT mesh".into());
    }
    Ok(m.triangles
        .into_iter()
        .map(|t| {
            let [a, b, c] = t.vertices;
            let [x, y, z] = std::array::from_fn(|i| {
                (b[(i + 1) % 3] - a[(i + 1) % 3]) * (c[(i + 2) % 3] - a[(i + 2) % 3])
                    - (c[(i + 1) % 3] - a[(i + 1) % 3]) * (b[(i + 2) % 3] - a[(i + 2) % 3])
            });
            let light = 0.73
                + 0.35
                    * ((-0.36 * x + 0.26 * y + 0.89 * z) / (x * x + y * y + z * z).sqrt()).max(0.);
            physical::Tri {
                p: [a, c, b].map(|[x, y, z]| [x, -y, z]),
                c: t.color
                    .unwrap_or([0.61; 3])
                    .map(|v| (255. * v as f64 * light) as u8),
                face: 0,
            }
        })
        .collect())
}
pub(super) fn model(k: &str, n: usize) -> Result<Mesh, String> {
    if !(1..=128).contains(&n)
        || !(k == "MB102"
            || boards::TYPES.contains(&k)
            || catalog::models().contains_key(k)
            || catalog::GROUPS.iter().flat_map(|g| g.1).any(|p| p.0 == k))
    {
        return Err("Unknown THT part".into());
    }
    cached(filename(k, n), || make(k, n))
}
pub(super) fn power(rails: [u8; 2]) -> Result<Mesh, String> {
    if rails == [0; 2] {
        return model("MB102", 4);
    }
    cached(format!("MB102-{rails:?}"), || {
        regulator(rails).finish("MB102")
    })
}
fn cached(key: String, generate: impl FnOnce() -> String) -> Result<Mesh, String> {
    static CACHE: LazyLock<Mutex<HashMap<String, Mesh>>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap();

    if let Some(m) = cache.get(&key) {
        return Ok(m.clone());
    }
    let mesh = parse(&generate())?;
    if cache.len() < 256 {
        cache.insert(key, mesh.clone());
    }
    Ok(mesh)
}
#[cfg(test)]
#[test]
fn breadboard_tht_catalog() {
    let kinds = catalog::GROUPS
        .iter()
        .flat_map(|g| g.1)
        .map(|p| p.0)
        .chain(catalog::models().keys().map(String::as_str))
        .chain(boards::TYPES)
        .chain(["MB102"])
        .collect::<std::collections::BTreeSet<_>>();
    let dir = std::env::var_os("NODALAB_STEP_EXPORT").map(std::path::PathBuf::from);
    let mut csv = String::from("component,package,contacts,file,triangles\n");
    for k in kinds {
        let n = if k == "MB102" {
            4
        } else if boards::TYPES.contains(&k) {
            pins(&boards::make(&empty(), k, (0., 0.))).len()
        } else {
            pins(&catalog::create(&empty(), k, (0., 0.))).len()
        };
        let file = format!("{}/{}", family(k), filename(k, n));
        let m = model(k, n).unwrap_or_else(|e| panic!("{k}: {e}"));
        assert!(m.iter().flat_map(|t| t.p).any(|p| p[2] < 0.));
        if k != "MB102" {
            // Verify contact locations on the imported solid, including the return row.
            let pins = sockets(if dual(k, n) { 7 } else { 4 }, n, k);
            let cols: Vec<_> = pins.iter().map(|p| (p / ROWS) as f64 * GRID).collect();
            let rows: Vec<_> = pins
                .iter()
                .map(|p| if p % ROWS == 6 { -3. * GRID } else { 0. })
                .collect();
            let mean = |a: &[f64]| a.iter().sum::<f64>() / n as f64;
            let (cx, cy) = (mean(&cols), mean(&rows));
            for (x, y) in cols.iter().zip(rows) {
                assert!(
                    m.iter().flat_map(|t| t.p).any(|[a, b, z]| z < 0.
                        && (a - x + cx).abs() < 0.26
                        && (b - y + cy).abs() < 0.26),
                    "{k} at {x},{y}"
                );
            }
        }
        if let Some(root) = &dir {
            let f = root.join(&file);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, make(k, n)).unwrap();
            assert_eq!(
                physical::import_step(&f).unwrap()["faces"]
                    .as_array()
                    .unwrap()
                    .len(),
                m.len()
            );
        }
        csv.push_str(&format!("{k},{},{n},{file},{}\n", package(k), m.len()));
    }
    if let Some(root) = dir {
        std::fs::write(root.join("catalog.csv"), csv).unwrap();
    }
}
