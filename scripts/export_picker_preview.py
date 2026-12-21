"""Regenerate portable preview framing from the original Qt component picker.

Run with the development Qt environment; the Rust application only embeds JSON.
"""
import json
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
os.environ.setdefault("QT_MAC_DISABLE_FOREGROUND_APPLICATION_TRANSFORM", "1")

from PyQt6.QtWidgets import QApplication
from nodalab.ui.dialogs.component_picker_dialog import ComponentPickerDialog
from nodalab.ui.items.component_item import ComponentItem
from nodalab.ui.style import COLORS


def export():
    app = QApplication.instance() or QApplication([])
    directory = ROOT / "desktop" / "src"
    categories = json.loads((directory / "picker.json").read_text(encoding="utf-8"))
    codes = dict.fromkeys(row[0] for rows in categories.values() for row in rows)
    codes["PORT"] = None  # Exposed by the Rust subcircuit shortcut.
    codes.update(dict.fromkeys(("ADC_BRIDGE", "DAC_BRIDGE", "COMPARATOR")))
    dialog = ComponentPickerDialog(
        "Preview bounds", [(kind, kind, "") for kind in sorted(codes)], ComponentItem, COLORS
    )
    rows = []
    for index, kind in enumerate(sorted(codes)):
        dialog._update_preview(index)
        item, = dialog.preview_scene.items()
        fields = [item.name, item.value, item.unit, list(item.boundingRect().getRect())]
        if kind == "Z":
            fields.append({"z_mode": item.z_mode, "z_real": item.z_real, "z_imag": item.z_imag})
        rows.append(f"  {json.dumps(kind)}: {json.dumps(fields, ensure_ascii=False)}")
    output = directory / "picker-preview.json"
    output.write_text("{\n" + ",\n".join(rows) + "\n}\n", encoding="utf-8")
    print(f"{len(rows)} picker previews → {output.relative_to(ROOT)}")


if __name__ == "__main__":
    export()
