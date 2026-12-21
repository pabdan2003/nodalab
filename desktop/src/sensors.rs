//! Physical inputs and first-order dynamics, in the units stored in .csin.
use super::document::*;
use serde_json::Value;

pub fn is_generic(k: &str) -> bool {
    matches!(
        k,
        "LDR" | "NTC" | "PTC" | "PTC_SWITCH" | "SHUNT" | "FSR" | "STRAIN"
    )
}
pub fn range(c: &Value) -> Option<(f64, f64)> {
    let limits = &crate::catalog::model(kind(c))["TEMPERATURE_RANGES"];
    if let Some(limits) = limits.as_array() {
        return Some((limits[0].as_f64()?, limits[1].as_f64()?));
    }
    Some(match kind(c) {
        "LDR" => (
            0.,
            num(c, "light_full_scale", 1000.)
                .max(value(c))
                .clamp(0.01, 1e6),
        ),
        "NTC" | "PTC" | "PTC_SWITCH" | "SHUNT" => (-40., 125.),
        "FSR" => (0., 1000.),
        "STRAIN" => (-10000., 10000.),
        _ => return None,
    })
}
pub fn ohms(c: &Value, x: f64) -> Option<f64> {
    let (lo, hi) = range(c)?;
    let x = x.clamp(lo, if kind(c) == "LDR" { 1e6 } else { hi });
    let model = crate::catalog::model(kind(c));
    if let Some(r) = model["RTD_RESISTANCES"].as_f64() {
        let cold = if x < 0. {
            -4.183e-12 * (x - 100.) * x.powi(3)
        } else {
            0.
        };
        return Some(r * (1. + 3.9083e-3 * x - 5.775e-7 * x * x + cold));
    }
    if let Some(ntc) = model["NTC_MODELS"].as_array() {
        return Some(
            ntc[0].as_f64()? * (ntc[1].as_f64()? * (1. / (273.15 + x) - 1. / 298.15)).exp(),
        );
    }
    let p = |k, d| num(&c["sensor_params"], k, d);
    Some(match kind(c) {
        "LDR" => {
            let dark = p("dark", 1e6);
            if x <= 1e-12 {
                dark
            } else {
                dark.min(p("r10", 1e4) * (x / 10.).powf(-p("gamma", 0.7)))
            }
        }
        "PTC_SWITCH" => {
            let cold = p("cold", 10.);
            let u = ((x - p("trip", 75.)) / p("span", 20.) + 0.5).clamp(0., 1.);
            cold * (p("hot", 1e4) / cold).max(1.).powf(u * u * (3. - 2. * u))
        }
        "PTC" => p("r25", 1e4) * (1. + p("alpha", 3850.) * 1e-6 * (x - 25.)),
        "SHUNT" => p("milliohms", 10.) * 1e-3 * (1. + p("alpha", 50.) * 1e-6 * (x - 25.)),
        "NTC" => p("r25", 1e4) * (p("beta", 3950.) * (1. / (273.15 + x) - 1. / 298.15)).exp(),
        "STRAIN" => p("r0", 350.) * (1. + p("gf", 2.) * 1e-6 * x),
        "FSR" => {
            let limit = p("open", 1e7);
            if x <= 1e-12 {
                limit
            } else {
                limit.min(p("r1", 1e4) * x.powf(-p("exponent", 0.8)))
            }
        }
        _ => return None,
    })
}
pub fn thermal(c: &Value) -> bool {
    matches!(kind(c), "SHUNT" | "PTC" | "NTC" | "PTC_SWITCH")
}
pub fn heating(c: &Value) -> bool {
    thermal(c)
        && c["sensor_drive"]["heating"]
            .as_bool()
            .unwrap_or(kind(c) == "PTC_SWITCH")
}
pub fn advance(c: &Value, mut x: f64, watts: f64, t: f64, dt: f64) -> f64 {
    let p = &c["sensor_drive"];
    let delay = num(p, "delay", 0.);
    let stimulus = |s: f64| {
        let start = value(c);
        if s <= delay || p["manual"] == true {
            return start;
        }
        let f = (s - delay) / num(p, "duration", 1.).max(1e-6);
        let scale = match string(p, "mode") {
            "step" => 1.,
            "ramp" => f.min(1.),
            "cycle" => 0.5 - 0.5 * (std::f64::consts::TAU * f).cos(),
            _ => 0.,
        };
        start + (num(p, "target", start) - start) * scale
    };
    if !heating(c) && p["lag"] != true {
        return stimulus(t);
    }
    let split = delay.clamp(t - dt, t);
    let rise = if heating(c) {
        watts * num(p, "theta", 100.)
    } else {
        0.
    };
    for (a, b) in [(t - dt, split), (split, t)] {
        if b > a {
            x += (stimulus((a + b) / 2.) + rise - x)
                * -((a - b) / num(p, "tau", 0.1).max(1e-6)).exp_m1();
        }
    }
    x
}
