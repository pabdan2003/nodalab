"""Inventory original desktop surfaces, including dialogs created in callbacks."""
import ast
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "nodalab" / "ui"
REPORT = ROOT / "desktop" / "PARITY.md"
BASES = {"QMainWindow", "QDialog", "QWidget", "QScrollArea", "QGraphicsView",
         "QPlainTextEdit", "QTabBar", "QLineEdit", "CanvasView", "MaskCanvas"}


def inventory():
    for file in [ROOT / "main.py", *sorted(UI.rglob("*.py"))]:
        tree = ast.parse(file.read_text(encoding="utf-8"))
        for obj in ast.walk(tree):
            if isinstance(obj, ast.ClassDef) and any(
                    isinstance(base, ast.Name) and base.id in BASES for base in obj.bases):
                yield obj.name, file, obj.lineno
            if isinstance(obj, ast.FunctionDef):
                for call in ast.walk(obj):
                    if (isinstance(call, ast.Call) and isinstance(call.func, ast.Name)
                            and call.func.id == "QDialog"):
                        yield obj.name, file, call.lineno


if __name__ == "__main__":
    report = REPORT.read_text(encoding="utf-8") if REPORT.exists() else ""
    surfaces = list(inventory())
    missing = [f"{name} ({path.name}#{line})" for name, path, line in surfaces
               if f"`{name}`" not in report]
    print(f"{len(surfaces)} Qt views, widgets and dialogs. {len(missing)} unlisted.")
    if missing:
        raise SystemExit("\n".join(missing))

    sections = {
        "Inicio y edición": "Esquemático, simulación e instrumentos",
        "Instrumentos y análisis": "Esquemático, simulación e instrumentos",
        "Placa de circuito impreso": "PCB",
        "Microelectrónica e intercambio": "Microelectrónica e intercambio",
    }
    states = ("Disponible", "Parcial", "Pendiente")
    counts = {area: [0, 0, 0] for area in sections.values()}
    area = None
    for line in report.splitlines():
        if line.startswith("## "):
            area = sections.get(line[3:].split(" · ")[0])
        elif area and line.startswith("| ") and not line.startswith(("| Referencia", "| ---")):
            state = line.split("|")[2].strip()
            if state not in states:
                raise SystemExit(f"Estado desconocido en {line}")
            counts[area][states.index(state)] += 1
    counts["Total"] = [sum(values) for values in zip(*counts.values())]
    print("Área | Disponibles | Parciales | Pendientes")
    for name, values in counts.items():
        row = f"| {name} | " + " | ".join(map(str, values)) + " |"
        print(row)
        if row not in report:
            raise SystemExit("Actualiza el resumen de flujos en desktop/PARITY.md")
