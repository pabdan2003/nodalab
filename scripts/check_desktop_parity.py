"""Check the recorded migration totals without requiring the retired UI."""
from pathlib import Path

REPORT = Path(__file__).resolve().parents[1] / "desktop" / "PARITY.md"

if __name__ == "__main__":
    report = REPORT.read_text(encoding="utf-8")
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
