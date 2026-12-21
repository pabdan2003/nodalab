<p align="center">
  <img src="docs/img/nodalab-banner.png" alt="NODALAB · Schematics, circuit simulation and PCB layout" width="100%">
</p>

<p align="center">
  <a href="https://github.com/pabdan2003/nodalab/releases/latest"><img src="https://img.shields.io/github/v/release/pabdan2003/nodalab" alt="Latest release"></a>
  <a href="https://github.com/pabdan2003/nodalab/releases"><img src="https://img.shields.io/github/downloads/pabdan2003/nodalab/total" alt="Total downloads"></a>
  <a href="https://github.com/pabdan2003/nodalab/actions/workflows/ci.yml"><img src="https://github.com/pabdan2003/nodalab/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/pabdan2003/nodalab" alt="MIT license"></a>
  <a href="native/Cargo.toml"><img src="https://img.shields.io/badge/rust-1.85%2B-orange" alt="Rust 1.85+"></a>
</p>

# NODALAB

NODALAB is an open-source **EDA (electronic design automation)** application for drawing schematics, simulating analog, digital, and mixed-signal circuits, laying out PCBs, and editing integrated circuit masks in GDSII.

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#features">Features</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="docs/README.es.md">Documentación en español</a>
</p>

The schematic editor integrates a multimeter, two-channel oscilloscope, and function generator. NODALAB uses Python and PyQt6 for the interface and Rust for analog, digital, and mixed-signal simulation.

![Rotating view of the 16-LED ring in NODALAB](docs/img/ring.gif)

**Inside the 3D viewer** · An 84 mm square board with 16 LEDs, 16 axial resistors and a two-pin terminal block. All 33 footprints use imported STEP models. The viewer shows mechanical geometry. LED brightness is simulated in the schematic.

---

## Features

### Simulation engine

- **DC analysis** — linear and nonlinear (Newton–Raphson), with source stepping for circuits containing diodes, LEDs, BJTs, MOSFETs, and op-amps.
- **AC analysis** — frequency sweeps with cached LU factorization at each frequency point.
- **Transient analysis** — adaptive time steps with LTE error control for linear and nonlinear analog circuits.
- **Digital engine** — event-driven binary simulation with propagation delays.
- **Mixed signal** — internal bridges couple shared analog and digital nodes during co-simulation.
- **Optional MCU simulation** — [RP2040 scripts and four AVR board profiles](docs/microcontroller-simulation.md).

### Microelectronics

**Try the CMOS inverter in the Rust desktop.** Open **Microelectronics → Verification → Generic CMOS inverter → Simulate**. Use **Simulate PEX…** for a flat, previously extracted RC or CMOS netlist. The built-in MIT-licensed Level 1 model runs offline. Its parameters are illustrative. Process-specific timing and extraction from GDS require separate tools and data. See [the model and its limits](docs/mos-runtime.md).

In **Select** mode, drag on empty space to select a group. Shift-click toggles individual items. Pan with two fingers on macOS or drag with the right mouse button. **EDA flow…** opens GDSII hierarchy inspection, VCD traces, RTL stepping and the [job monitor](docs/rtl-asic.md#flujo-eda-en-el-escritorio-rust). External toolchains are installed separately.

The Rust editor supports GDSII cell instances, named-terminal routing on Metal1–5 and clickable diagnostics. With a local SG13G2 setup, load an LVS reference, run DRC, LVS and PEX, then simulate the extracted circuit. See the [workflow and requirements](docs/rtl-asic.md#diseño-interactivo-en-microelectrónica).

Open **Microelectronics** with ⌘⇧I on macOS or Ctrl+Shift+I elsewhere. Pick **Material · Ge**, choose **1 nm**, then **Zoom to grid**. Draw a rectangle or a path and save the GDSII file. The cursor shows coordinates and displacement in nanometers. New files use a 1 nm database unit. Imported files keep their original resolution.

The 14 material layers include Si, Ge, SiGe, GaAs, GaN, SiC, InP, dielectrics and conductors. These layer numbers encode drawing intent only. They supply neither device physics nor foundry rules. The [RTL and ASIC workflow](docs/rtl-asic.md) covers hierarchy, MOS placement, live checks and external verification for SG13G2.

### Components available from the editor

Version 0.1.7 adds a force-sensitive resistor, a switching PTC and a current shunt. Search within a category by part number, voltage or footprint. Try `Zener 15 DO-41` to select a 1N4744A. Hover over a result to see its packages. See [model assumptions and pinouts](docs/component-library.md).

| Category | Components |
|---|---|
| Passive | Resistor, potentiometer, capacitor, inductor, generic impedance |
| Sources | DC voltage, AC voltage, current, function generator |
| Semiconductors | Diode, LED (color-specific Vf), NPN/PNP BJT, N/P MOSFET, ideal op-amp, dual TL082 |
| Named parts | 1N4001–1N4007, 34 Zeners from 3.3 to 75 V, BC846–848 and BC856–858 gain groups, 78xx regulators and 7912 |
| Sensors | LDR, NTC, linear PTC, strain gauge, PT100, PT1000, LM35, TMP36, TMP37 |
| Converters | Ideal and center-tapped transformers, diode bridge rectifier |
| Digital | AND, OR, NOT, NAND, NOR, XOR, DFF, JKFF, TFF, SRFF, binary counter, 2:1 MUX, NE555, logic state and clock |
| Mixed signal | Automatic internal CMOS-level bridges; ADC/DAC are not canvas components |

The engine API additionally exposes digital models such as XNOR, buffers,
registers, memories and standalone A/D bridge classes. They are not all wired
into the schematic editor.

### Dynamic sensors

Open [cyclic illumination](examples/light-cycle.csin) or the [self-heating PTC](examples/thermal-ptc.csin) and start simulation. Double-click R2 to change the stimulus, delay, target or time constant. The live panel reports the sensor state, resistance and dissipated power. Configurable NTC, linear and switching PTC, and shunt models support self-heating. DC, AC and basic SPICE export use the initial resistance. The [static divider](examples/light-divider.csin) remains available for comparison.

### Virtual instruments

- **Multimeter** — DC/AC voltage, current and resistance readings between two schematic pins.
- **Oscilloscope** — two differential channels with configurable time base and vertical scale; it can also read the optional serial hardware stream.
- **Function generator** — sine, square and triangle waveforms with amplitude, frequency and offset controls.

### PCB layout

Under **Board elements → Import silkscreen image…**, open a PNG, JPEG or BMP. Choose the side, width in mm and cell size. Adjust the threshold or invert the ink in the preview. Transparent pixels stay clear. Drag to place the image and use its properties to rotate or resize it. The `.kpcb` file stores the geometry. Check `F.SilkS.gbr` or `B.SilkS.gbr` after Gerber export. Bottom artwork is mirrored automatically. Check pad clearance and your manufacturer’s minimum line width.

Transfer a `.csin` schematic to a `.kpcb` board. Select footprints, route tracks, differential pairs and vias, check clearances and unconnected nets, then export the BOM. The library includes 65 footprint definitions. Resistors, capacitors and inductors now have 0402, 0603, 1206, 1210 and 1812 options. Verify the land pattern and pin order against the exact part before fabrication.

### Additional tools

- **Digital circuit analyzer** — truth tables, SOP/POS minimization and automatic construction of a gate circuit.
- **Resistor calculator** — color code ↔ value conversion and E12/E24/E96 series.
- **Power triangle** — P, Q, S, and power factor for AC analysis.
- **SPICE interchange** — import and export passives, independent sources, diodes and supported BJT/MOSFET models. Review parser warnings for unsupported parameters and expressions.
- **Themes** — support for customizable JSON themes. See [`themes/README.md`](themes/README.md) to create your own.

---

## 📦 Installation

A separate [Rust desktop preview](desktop/README.md) runs without Python or Qt. Try it with `cargo run --locked --manifest-path desktop/Cargo.toml` using current stable Rust. The preview supports a subset of schematic, PCB and GDSII workflows. The instructions below cover the full application.

**Source build requirements.** Python 3.10 or later and Cargo with Rust 1.85 or later on Windows, Linux, or macOS.

```bash
git clone https://github.com/pabdan2003/nodalab.git
cd NODALAB
python -m venv .venv
# Windows
.venv\Scripts\activate
# Linux/macOS
source .venv/bin/activate
pip install -r requirements.txt
python scripts/build_native.py
python main.py
```

### Touchscreen in Kubuntu

Turn on **View → Touch Mode** for a bottom toolbar with larger controls and a
collapsible inspector. NODALAB remembers the preference.

- Tap to select, place components, or mark wire and track points. In **Select**
  mode, drag to move an item and double-tap it for its usual action.
- Pinch to zoom and drag with two fingers to pan. Use **Pan** and **Zoom − / +**
  if the system delivers touch as mouse input.
- Choose **Select** to cancel an in-progress wire or track. On the PCB, tap a
  pad and a track point, then choose **Edit → Place Via** to continue on the
  opposite layer.
- Open **Inspector** to see properties, layers, or simulation results.

### macOS application

To create the distributable macOS application, install the optional build
tool and run:

```bash
python -m pip install ".[build,models3d]"
sh scripts/build_macos.sh
```

This produces `dist/NODALAB.app` and `dist/NODALAB-<version>-macOS.dmg`. The DMG
includes an **Applications** shortcut. Drag
**NODALAB.app** onto it to install. For each new release, build it with a
higher `version` in `pyproject.toml`. Replace the existing application in Applications to upgrade.
New installations store user preferences and custom themes in `~/.nodalab`.

With Xcode installed, the macOS build uses an Icon Composer icon with a blue gradient background and a transparent character layer.
Pass `--app-only` to build the app without creating a DMG.

Before distributing outside a small trusted group, sign and notarize the app
with an Apple Developer certificate; otherwise macOS will show a security
warning on first launch.

### Windows installer (testing)

On Windows x64, install [Inno Setup](https://jrsoftware.org/isinfo.php) and the
optional build tool, then run PowerShell:

```powershell
py -m pip install ".[build,models3d]"
.\scripts\build_windows.ps1
```

This produces `dist\NODALAB-<version>-Windows-x64-Setup.exe` with Start menu and
optional desktop shortcuts.

### Differential pairs and component models

- In the PCB toolbar, choose **Pair** and set the copper gap. Pick two source pads on different nets, add waypoints in free space, then pick the two destination pads in the same net order. The pair stays on the active copper layer. Backspace removes the last point and Esc cancels.
- Select a PCB footprint and choose **Edit → 3D model…** to attach a STEP or STP model. Adjust the XYZ offsets and rotations and open **3D View** to inspect the result. The tessellated model is stored with the project. Source installations can enable STEP import with `pip install ".[models3d]"`.

## Downloads

Build NODALAB using the platform instructions above. Downloadable builds are available from [GitHub Releases](https://github.com/pabdan2003/nodalab/releases) when published.

---

## Quick start

1. Start NODALAB with `python main.py`.
2. Choose a category and component, then click the canvas to place it.
3. Connect pins by clicking one pin and then another.
4. Double-click a component to edit its value.
5. Click **▶ SIMULATE**; NODALAB automatically detects DC, AC, digital, or mixed-signal mode.

## 🧪 Examples

Open any project in [`examples/`](examples/) with **File → Open**. They are
small, working circuits intended both for learning the editor and checking
that a release still behaves correctly.

| Area | Projects |
| --- | --- |
| Analog | LED DC, LED dimmer, BJT fixed bias, active filters, transformer, power factor |
| Digital | Logic gates, binary counter, MUX with clock, 555 astable |
| Editor and instruments | DC multimeter, sheets with net labels, reusable subcircuit |

### From incident light to a voltage reading

![A loaded 5 V divider with a photoresistor, four pin probes and a multimeter](docs/img/light-lab.png)

Open [the light divider](examples/light-divider.csin), start simulation and select **R2**. Move the slider from **10% to 100%**. In this example, full scale is 100 lx, so the input changes from 10 to 100 lx. The meter drops from about 2.50 V to 0.83 V. Set your own full scale or enter lux directly. New LDRs default to 1,000 lx at 100%.

Select a temperature sensor, force sensor or strain gauge to set °C, N or µε. With self-heating enabled, the temperature control sets ambient temperature. The model calculates the temperature rise from electrical power. Moving the control overrides a programmed profile. Clear **Manual override** to resume it. These are simulation inputs. A real reading requires a measurement.

Right-click a component and choose **Probes → Voltage** or **Current into pin**. Voltage is relative to ground. Current is positive into the selected pin and is available for supported branches, including resistors and sources. Repeat the action to remove a probe. The project saves the probe locations and recalculates readings when you run it.

### What gets through an RC filter?

![Two oscilloscope traces showing a square wave and capacitor voltage](docs/img/rc-transient.png)

A 400 Hz square wave (±1.5 V) drives 1 kΩ in series with 470 nF. Compare the yellow input edges with the cyan capacitor voltage at 1 ms per division. The time constant is 470 µs.

### Minimal example (Rust engine through the Python API)

This example calls NODALAB's Rust circuit solver through the `nodalab.engine` Python API.

```python
from nodalab.engine import Resistor, VoltageSource, MNASolver

solver = MNASolver()
circuit = [
    VoltageSource("V1", "in", "0", 10.0),
    Resistor("R1", "in", "out", 1000.0),
    Resistor("R2", "out", "0", 1000.0),
]
result = solver.solve_dc(circuit)
print(result["voltages"]["out"])  # 5.0 V
```

---

## 🗂️ Project structure

```
NODALAB/
├── main.py                  # Entrypoint (opens the main window)
├── nodalab/                  # Main package
│   ├── circuit_analyzer.py  # Simulation-mode classification and mixed-boundary detection
│   ├── spice.py             # Basic SPICE import/export
│   ├── theme_manager.py     # Theme loading and persistence
│   ├── engine/
│   │   ├── mna.py           # MNA solver (DC, AC, transient)
│   │   ├── components.py    # Analog component models
│   │   ├── digital_engine.py# Event-driven digital simulator
│   │   ├── bridges.py       # Analog ↔ digital converters
│   │   └── mixed_signal.py  # Mixed-signal simulation coordinator
│   └── ui/
│       ├── scene.py         # QGraphics scene and netlist construction
│       ├── items/           # ComponentItem, WireItem
│       ├── dialogs/         # Instruments and configuration dialogs
│       └── style.py         # Theme, fonts, and visual constants
├── themes/                  # JSON themes (data)
├── examples/                 # Ready-to-open .csin circuits
├── firmware/                # Protocol and firmware examples for a physical probe
├── docs/external-libraries.md # Optional backend installation
└── tests/                   # pytest suite (engine, editor, SPICE, and project I/O)
```

---

## ✅ Testing

```bash
pip install -r requirements-dev.txt
python scripts/build_native.py
pytest -v
```

Pushes to `main` and pull requests run the suite on Python 3.10, 3.11 and 3.12 through GitHub Actions (see `.github/workflows/ci.yml`).

---

## 🛣️ Roadmap

See the [changelog](CHANGELOG.md) for changes in the working version.

- [x] Migrate tests to `pytest` + GitHub Actions CI.
- [x] Bode plots (magnitude and phase) for the existing AC analysis.
- [ ] FFT in the oscilloscope.
- [x] Basic SPICE netlist import/export (R, C, L, V, I, D).
- [x] Reusable subcircuits (selection encapsulation).
- [x] Undo changes using snapshots.
- [x] Redo, duplicate, alignment/distribution, grid snap, and manual wire corners.
- [ ] Optional migration from snapshots to `QUndoStack`.

To save a reusable block, select its components and click **＋ Create Subckt**.
Nets shared with components outside the selection become bidirectional pins.
Include connected input/output Net Labels to name pins and set their directions.
Ground stays global. With no selection, the action packages the whole sheet
using its Net Labels. Place the saved block from **⊞ Subcircuits**.

---

## 🤝 Contributing

Contributions are welcome. Before opening a pull request:

1. Read [`docs/architecture.md`](docs/architecture.md) to understand the separation between engines and global conventions (signs, units, node names).
2. Run the existing tests and add the ones relevant to your change.
3. For engine changes, include a validation case against a known analytical solution.
4. For visual changes, attach before-and-after screenshots.

Quick package maps:

- [`nodalab/engine/README.md`](nodalab/engine/README.md) — purpose of each engine file.
- [`nodalab/ui/README.md`](nodalab/ui/README.md) — purpose of each UI file.
- [`themes/README.md`](themes/README.md) — JSON theme format and how to create one.
- [`firmware/README.md`](firmware/README.md) — binary protocol for the physical oscilloscope probe.

---

## 📄 License

NODALAB's original source is available under the [MIT License](LICENSE). See [Third-party notices](THIRD_PARTY_NOTICES.md) for dependency and asset attributions and the location of the notices shipped with the app.
The macOS and Windows builds packaged with GPL PyQt6 are distributed under
GPLv3 as combined applications. Their `Licenses` folder includes the terms and
source locations for the bundled PyQt6 and Qt versions. See
[publishing Qt builds](docs/qt-distribution.md) for the release steps.
