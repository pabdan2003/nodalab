"""Refresh the Rust preview's portable snapshot from NODALAB's part library.

Only needed when updating the catalog. The preview does not run Python.
"""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from nodalab import analog_parts as parts
from nodalab.ui import component_metadata as meta
from nodalab.resistive_sensors import SENSORS, TIMING
from nodalab.pcb import (FOOTPRINT_LIBRARY, PcbBoard, PcbFootprint, PcbPad,
                          footprint_names_for_type, footprint_pin_map, physical_footprints)


def export():
    models = {}
    for key, part in parts.ANALOG_PARTS.items():
        data = dict(vars(part))
        for family in ("FIXED_REGULATORS", "OP_AMPS", "RTD_RESISTANCES",
                       "NTC_MODELS", "VOLTAGE_SENSORS", "TEMPERATURE_RANGES"):
            catalog = getattr(parts, family)
            if key in catalog:
                data[family] = catalog[key]
        if key in parts.DIODE_MODELS:
            diode = parts.DIODE_MODELS[key]
            data["diode"] = [diode.saturation_current, diode.ideality,
                             diode.series_resistance, diode.reverse_knee,
                             diode.breakdown[2] if diode.breakdown else 0.0]
        models[key] = data
    base = "R C L V I VAC POT D LED GND OPAMP BJT_NPN BJT_PNP NMOS PMOS BRIDGE LAMP TL082 XFMR IC555 SPST SPDT SPDT3 DPDT RELAY".split()
    names = {key: fp for key in sorted(set(models).union(base))
             if (fp := footprint_names_for_type(key))}
    packages = {}
    maps = {}
    for kind, options in names.items():
        maps[kind] = {}
        for package in options:
            spec = FOOTPRINT_LIBRARY[package]
            maps[kind][package] = footprint_pin_map(kind, spec)
            if package in packages:
                continue
            pads = [PcbPad(i, net=str(i), **vars(pad)) for i, pad in enumerate(spec.pads, 1)]
            pattern = PcbFootprint("", "", "", spec.name, 0, 0, 0,
                                   spec.width_mm, spec.height_mm, pads)
            packages[package] = PcbBoard(footprints=physical_footprints(pattern)).to_dict()["footprints"]
    geometry = dict(board=PcbBoard().to_dict(), packages=packages, maps=maps)
    nodes = {**meta.COMPONENT_NODE_LABELS, **meta.FOUR_PIN_NODE_LABELS,
             **meta.FIVE_PIN_NODE_LABELS, **meta.SIX_PIN_NODE_LABELS}
    sensor_fields = {}
    for kind, sensor in SENSORS.items():
        sensor_fields[kind] = {"value": vars(sensor.stimulus)}
        sensor_fields[kind].update({"cal." + k: vars(v) for k, v in sensor.parameters.items()})
    timing = {"drive." + k: vars(v) for k, v in TIMING.items()}
    labels = dict(nodes=nodes, values=meta.VALUE_LABELS, sensors=sensor_fields, timing=timing)
    for name, data in (("labels", labels), ("models", models), ("footprints", names), ("packages", geometry)):
        path = ROOT / "desktop" / "src" / (name + ".json")
        if name == "packages":
            body = ",\n".join(f"    {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}"
                                for k, v in packages.items())
            text = ('{\n  "board": ' + json.dumps(geometry['board']) + ',\n  "maps": '
                    + json.dumps(maps) + ',\n  "packages": {\n' + body + '\n  }\n}')
        else:
            text = json.dumps(data, indent=2, ensure_ascii=False)
        path.write_text(text + "\n", encoding="utf-8")


if __name__ == "__main__":
    export()
