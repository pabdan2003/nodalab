//! Electrical data from the normalized model stored in a .csin file.
use super::*;

const VT: f64 = 0.02585;
const BAD: &str = "Parámetros del modelo SPICE guardado inválidos";

fn saved<'a>(c: &'a Value, key: &str) -> Result<Option<&'a Value>, &'static str> {
    let data = &c[key];
    if data.is_null() {
        Ok(None)
    } else if data["name"].as_str().is_some_and(|name| !name.is_empty()) {
        Ok(Some(data))
    } else {
        Err(BAD)
    }
}

fn numbers<const N: usize>(
    data: &Value,
    defaults: [(&str, f64); N],
) -> Result<[f64; N], &'static str> {
    let mut out = [0.; N];
    for ((key, default), slot) in defaults.into_iter().zip(&mut out) {
        *slot = match data.get(key) {
            None if default.is_finite() => default,
            Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or(BAD)?,
            None => return Err(BAD),
        };
        if key != "vto" && *slot < 0. {
            return Err(BAD);
        }
    }
    Ok(out)
}

pub(super) fn diode(c: &Value) -> Result<Option<[f64; 8]>, &'static str> {
    let Some(data) = saved(c, "spice_diode_model")? else {
        return Ok(None);
    };
    if kind(c) != "D" {
        return Err(BAD);
    }
    let [n, rs] = numbers(data, [("n", f64::NAN), ("rs", f64::NAN)])?;
    if n == 0. {
        return Err(BAD);
    }
    let is = if value(c) > 0. { value(c) } else { 1e-14 };
    let thermal = VT * n;
    Ok(Some([
        is,
        thermal,
        VT,
        2.,
        rs,
        0.,
        0.,
        thermal * (thermal / (SQRT_2 * is.max(1e-30))).ln(),
    ]))
}

pub(super) fn transistor(
    c: &Value,
    symbol: &str,
    pins: &[isize],
    add: &mut impl FnMut(isize, &[isize], &[f64]) -> Result<Option<usize>, &'static str>,
) -> Result<[f64; 3], &'static str> {
    let data = saved(c, "spice_transistor_model")?.unwrap_or(&Value::Null);
    let expected = symbol.strip_prefix("BJT_").unwrap_or(symbol);
    if !data.is_null() && data["kind"] != expected {
        return Err(BAD);
    }
    let sign = if matches!(expected, "PNP" | "PMOS") {
        -1.
    } else {
        1.
    };
    let [output, input, common] = [pins[0], pins[2], pins[1]];
    let v = value(c);
    let [kf, af, fc] = numbers(data, [("kf", 0.), ("af", 1.), ("fc", 0.5)])?;
    if fc >= 1. {
        return Err(BAD);
    }
    if matches!(expected, "NPN" | "PNP") {
        let [is, br, nf, nr, vaf, cje, cjc, vje, vjc, mje, mjc, tf] = numbers(
            data,
            [
                ("is", if data.is_null() { 1e-15 } else { 1e-16 }),
                ("br", 1.),
                ("nf", 1.),
                ("nr", 1.),
                ("vaf", 0.),
                ("cje", 0.),
                ("cjc", 0.),
                ("vje", 0.75),
                ("vjc", 0.75),
                ("mje", 0.33),
                ("mjc", 0.33),
                ("tf", 0.),
            ],
        )?;
        if [is, br, nf, nr, vje, vjc].contains(&0.) || mje > 1. || mjc > 1. {
            return Err(BAD);
        }
        add(
            8,
            &[output, input, common],
            &[sign, is, v, br, VT, nf, nr, vaf],
        )?;
        if input != common && (cje > 0. || tf > 0.) {
            add(
                19,
                &[input, common],
                &[cje, vje, mje, fc, sign, tf * is, VT * nf],
            )?;
        }
        if input != output && cjc > 0. {
            add(
                19,
                &[input, output],
                &[cjc, vjc, mjc, fc, sign, 0., VT * nr],
            )?;
        }
        return Ok([kf, af, 1.]);
    }
    let default_vto = if !data.is_null() {
        0.
    } else if kind(c) == "2N7002" {
        2.
    } else {
        sign
    };
    let [
        vto,
        lam,
        length,
        tox,
        width,
        cgso,
        cgdo,
        cgbo,
        cbd,
        pb,
        mj,
        level,
        theta,
        vmax,
        u0,
    ] = numbers(
        data,
        [
            ("vto", default_vto),
            ("lambda", 0.),
            ("l", 1e-4),
            ("tox", 1e-7),
            ("w", 1e-4),
            ("cgso", 0.),
            ("cgdo", 0.),
            ("cgbo", 0.),
            ("cbd", 0.),
            ("pb", 0.8),
            ("mj", 0.5),
            ("level", 1.),
            ("theta", 0.),
            ("vmax", 0.),
            ("u0", 600.),
        ],
    )?;
    if [length, tox, width, pb, u0].contains(&0.) || mj > 1. || !matches!(level, 1. | 3.) {
        return Err(BAD);
    }
    add(
        9,
        &[output, input, common],
        &[
            sign,
            sign * vto,
            v,
            lam,
            level,
            theta,
            length * vmax / (u0 * 1e-4),
        ],
    )?;
    for (other, cap) in [
        (common, cgso * width + cgbo * length),
        (output, cgdo * width),
    ] {
        if input != other && cap > 0. {
            add(3, &[input, other], &[cap])?;
        }
    }
    if common != output && cbd > 0. {
        add(19, &[common, output], &[cbd, pb, mj, fc, sign, 0., VT])?;
    }
    Ok([kf, af, length.powi(2) * (3.9 * 8.854_187_812_8e-12 / tox)])
}
