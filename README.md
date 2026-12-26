<p align="center">
  <img src="docs/img/nodalab-banner.png" alt="NODALAB · Schematics, circuit simulation and PCB layout" width="100%">
</p>

<p align="center">
  <a href="https://github.com/pabdan2003/nodalab/releases/latest"><img src="https://img.shields.io/github/v/release/pabdan2003/nodalab" alt="Latest release"></a>
  <a href="https://github.com/pabdan2003/nodalab/releases"><img src="https://img.shields.io/github/downloads/pabdan2003/nodalab/total" alt="Total downloads"></a>
  <a href="https://github.com/pabdan2003/nodalab/actions/workflows/rust-desktop.yml"><img src="https://github.com/pabdan2003/nodalab/actions/workflows/rust-desktop.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/pabdan2003/nodalab" alt="MIT license"></a>
  <a href="desktop/Cargo.toml"><img src="https://img.shields.io/badge/rust-stable-orange" alt="Rust stable"></a>
</p>

# NODALAB

NODALAB is an open-source **EDA (electronic design automation)** application for drawing schematics, simulating analog, digital, and mixed-signal circuits, laying out PCBs, and editing integrated circuit masks in GDSII.

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#features">Features</a> ·
  <a href="#downloads">Downloads</a> ·
  <a href="docs/README.es.md">Documentación en español</a>
</p>

The desktop uses Rust and Iced. Open a circuit, start live simulation and adjust a sensor while watching the oscilloscope. Use the same workspace to move from a schematic to a PCB.

### From signal to silicon · 1:31

https://github.com/user-attachments/assets/2e9f31d8-7485-4bc8-b21d-0a5dc1eec6ff

[Watch in Full HD](https://github.com/pabdan2003/nodalab/releases/download/v0.1.11/NODALAB-Demo.mp4) · [English subtitles](https://github.com/pabdan2003/nodalab/releases/download/v0.1.11/NODALAB-Demo.en.srt)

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

### Schematics and analysis

Open [555 astable](examples/555-astable.csin) and press **⌘F** on macOS or **Ctrl+F** on Windows and Linux. Find parts by name, model or footprint. Try `NE555` or `0805 ceramic`. Press Enter to pick the first match. **On sheet** groups parts by configuration and shows their references and counts. Pick a part, click to place each copy and press Esc to finish.

Collapse the sidebar with its top arrow. **Instruments**, **Reference** and **Probes** each have their own icon. The Light theme uses a beige canvas in both schematic views.

![555 astable with the Light theme and component catalog](docs/img/catalogo-claro.png)

**Compare signals.** Open [the RC example](examples/probe-rc.csin). Choose **Probes** in the sidebar to place a voltage or current probe on a pin or wire. Choose **Plot probes** and select the signals to compare over time. **Freeze** holds the readings while the simulation continues.

![RC input voltage, output voltage and current over time](docs/img/graficas-sondas.png)

- Link sheets with matching net labels. Save a selection or an entire sheet as a reusable subcircuit. Share its custom `.sub.json` definitions alongside the project.
- Open [active filters](examples/active-filters.csin) and select a source and output in **Bode**. For a high-pass or band-pass filter, measure the −3 dB crossings relative to the maximum gain and include the passband in the sweep.
- Inspect live pin probes, export samples to CSV or capture serial data using the [hardware protocol](firmware/README.md). The oscilloscope supports Fourier analysis and UART, I²C and SPI decoding.
- Edit truth tables and Karnaugh maps, then generate a gate schematic. Use ideal 1–24 bit ADCs and DACs for mixed-signal experiments.

### Microelectronics

**Reusable cells.** Open the [four-instance GDSII example](examples/asic/mask-cells/CMOS-cells.gds). In **Geometry → Instance…**, choose a CMOS gate (**NOT**, **AND2**, **OR2**, **XOR2**, **XNOR2**, **NAND2** or **NOR2**). Open the cell to edit all instances of that definition. Return to TOP with the cell selector.

- **Create a cell** with **Cell from selection…**. The new instance replaces the selected geometry and references in place.
- **Import GDS…** copies the selected cell and its dependencies, renaming conflicts. The copy is independent of the source file.
- Both files must use the same database unit. Import supports unscaled individual references and rejects arrays, element properties and specially formatted text. CMOS templates require 1 nm per DBU.

The example gates are separate. Route A and B on Metal2 and Y, VDD and VSS on Metal1. NOT has only input A. Before editing, open the cell and choose **Verification → LVS reference… → CMOS template**.

Use compact cells for integration. The [SG13G2 GDSII and CDL examples](examples/asic/mask-cells/sg13g2/) include `_FILL` variants for checking density on isolated gates. Repeat verification after placing, routing and filling the complete layout.

**Try the CMOS inverter.** Open **Microelectronics → Verification → Generic CMOS inverter → Simulate**. Use **Simulate PEX…** for a flat, previously extracted RC or CMOS netlist. The built-in MIT-licensed Level 1 model runs offline. Its parameters are illustrative. Process-specific timing and extraction from GDS require separate tools and data. See [the model and its limits](docs/mos-runtime.md).

In **Select** mode, drag on empty space to select a group. Shift-click toggles individual items. Pan with two fingers on macOS or drag with the right mouse button. **EDA flow…** opens GDSII hierarchy inspection, VCD traces, RTL stepping and the [job monitor](docs/rtl-asic.md#flujo-eda-en-el-escritorio-rust). External toolchains are installed separately.

The editor supports GDSII cell instances, named-terminal routing on Metal1–5 and clickable diagnostics. With a local SG13G2 setup, load an LVS reference, run DRC, LVS and PEX, then simulate the extracted circuit. See the [workflow and requirements](docs/rtl-asic.md#diseño-interactivo-en-microelectrónica).

Open **Microelectronics** with ⌘⇧I on macOS or Ctrl+Shift+I elsewhere. Pick **Material · Ge**, choose **1 nm**, then **Zoom to grid**. Draw a rectangle or a path and save the GDSII file. The cursor shows coordinates and displacement in nanometers. New files use a 1 nm database unit. Imported files keep their original resolution.

The 14 material layers include Si, Ge, SiGe, GaAs, GaN, SiC, InP, dielectrics and conductors. These layer numbers encode drawing intent only. They supply neither device physics nor foundry rules. The [RTL and ASIC workflow](docs/rtl-asic.md) covers hierarchy, MOS placement, live checks and external verification for SG13G2.

### Components available from the editor

The library includes a force-sensitive resistor, a switching PTC and a current shunt. Search within a category by part number, voltage or footprint. Try `Zener 15 DO-41` to select a 1N4744A. Hover over a result to see its packages. See [model assumptions and pinouts](docs/component-library.md).

| Category | Components |
|---|---|
| Passive | Resistor, potentiometer, capacitor, inductor, generic impedance |
| Sources | DC voltage, AC voltage, current, function generator |
| Semiconductors | Diode, LED (color-specific Vf), NPN/PNP BJT, N/P MOSFET, ideal op-amp, dual TL082 |
| Named parts | 1N4001–1N4007, 34 Zeners from 3.3 to 75 V, BC846–848 and BC856–858 gain groups, 78xx regulators and 7912 |
| Sensors | LDR, NTC, linear PTC, strain gauge, PT100, PT1000, LM35, TMP36, TMP37 |
| Converters | Ideal and center-tapped transformers, diode bridge rectifier |
| Digital | AND, OR, NOT, NAND, NOR, XOR, DFF, JKFF, TFF, SRFF, binary counter, 2:1 MUX, NE555, logic state and clock |
| Mixed signal | CMOS bridges, comparator, ADC and DAC |

### Dynamic sensors

Open [cyclic illumination](examples/light-cycle.csin) or the [self-heating PTC](examples/thermal-ptc.csin) and start simulation. Double-click R2 to change the stimulus, delay, target or time constant. The live panel reports the sensor state, resistance and dissipated power. Configurable NTC, linear and switching PTC, and shunt models support self-heating. DC, AC and basic SPICE export use the initial resistance. The [static divider](examples/light-divider.csin) remains available for comparison.

### Protoboard 3D

Open [LED with resistor](examples/led-dc.csin) and switch between **Schematic** and **Protoboard 3D** on the same sheet. Click two free holes to add a jumper. Run the simulation and switch the MB102 rail between 3.3 V and 5 V to compare LED current. Save the circuit and placement together in the `.csin` file.

Add **Small** (30 columns) or **Large** (63 columns) boards in the right panel. Connect boards with jumpers, including power and ground. Use **30** or **63** to resize a board and **×** to remove an empty one. **Remove** disconnects the MB102. After **Mount**, select a voltage for each output.

The 3D view loads through-hole STEP models automatically. Parts without a direct breadboard package use labelled adapters. Use **STEP…** to embed your own model. On a Mac trackpad, pan with two fingers, pinch to zoom and twist to rotate. See the [breadboard guide and STEP export instructions in Spanish](docs/protoboard.md).

![Two breadboards connected to the same MB102 supply](docs/img/protoboard-multi.png)

### Virtual instruments

- **Multimeter** — DC/AC voltage, current and resistance readings between two schematic pins.
- **Oscilloscope** — two differential channels with configurable time base and vertical scale; it can also read the optional serial hardware stream.
- **Function generator** — sine, square and triangle waveforms with amplitude, frequency and offset controls.

### PCB layout

Open [FPC-4](examples/FPC-4.kpcb) and compare the flat board with a 90° bend in the 3D assembly view. Configure the flexible stackup, coverlay, stiffeners and bend radius in **Tools → Physical stackup**. See the [flex guide](docs/pcb-flex.md).

![Four-track flexible PCB folded in the 3D viewer](docs/img/pcb-flex-3d.png)

Bend zones must span the board and run parallel. Components remain rigid. The preview shows geometry only. Manufacturing files stay flat.

Import a BGA ball map from CSV and fan out with short tracks or via-in-pad. Configure blind, buried or laser vias, run DRC and review the Gerber and Excellon files before fabrication. Inspect imported STEP models in the 3D viewer.

Under **Board elements → Import silkscreen image…**, open a PNG, JPEG or BMP. Choose the side, width in mm and cell size. Adjust the threshold or invert the ink in the preview. Transparent pixels stay clear. Drag to place the image and use its properties to rotate or resize it. The `.kpcb` file stores the geometry. Check `F.SilkS.gbr` or `B.SilkS.gbr` after Gerber export. Bottom artwork is mirrored automatically. Check pad clearance and your manufacturer’s minimum line width.

Transfer a `.csin` schematic to a `.kpcb` board. Select footprints, route tracks, differential pairs and vias, check clearances and unconnected nets, then export the BOM. The library includes 65 footprint definitions. Resistors, capacitors and inductors now have 0402, 0603, 1206, 1210 and 1812 options. Verify the land pattern and pin order against the exact part before fabrication.

### Additional tools

- **Digital circuit analyzer** — truth tables, SOP/POS minimization and automatic construction of a gate circuit.
- **Resistor calculator** — color code ↔ value conversion and E12/E24/E96 series.
- **Power triangle** — P, Q, S, and power factor for AC analysis.
- **SPICE interchange** — import and export passives, independent sources, diodes and supported BJT/MOSFET models. Review parser warnings for unsupported parameters and expressions.

## Downloads

Choose a package for your platform from [GitHub Releases](https://github.com/pabdan2003/nodalab/releases/latest). This guide describes the source tree. Flexible boards and reusable CMOS cells may be newer than the published packages.

## Quick start

With current stable Rust and Cargo, run from the repository root.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml -- examples/light-divider.csin
```

Press **Simulate** to start. Double-click an instrument to open its controls. Use **W** to wire, **R** to rotate and **F** to fit the design.

## Examples

Open any project in [`examples/`](examples/) with **File → Open**. They are
small, working circuits intended both for learning the editor and checking
that a release still behaves correctly.

| Area | Projects |
| --- | --- |
| Analog | LED DC, LED dimmer, BJT fixed bias, active filters, transformer, power factor |
| Digital | Logic gates, binary counter, MUX with clock, 555 astable |
| Editor and instruments | [RC probe plot](examples/probe-rc.csin), DC multimeter, sheets with net labels, reusable subcircuit |
| Flexible PCB | [FPC-4](examples/FPC-4.kpcb) with a 90° bend |

### From incident light to a voltage reading

![A loaded 5 V divider with a photoresistor, four pin probes and a multimeter](docs/img/light-lab.png)

Open [the light divider](examples/light-divider.csin), start simulation and select **R2**. Move the slider from **10% to 100%**. In this example, full scale is 100 lx, so the input changes from 10 to 100 lx. The meter drops from about 2.50 V to 0.83 V. Set your own full scale or enter lux directly. New LDRs default to 1,000 lx at 100%.

Select a temperature sensor, force sensor or strain gauge to set °C, N or µε. With self-heating enabled, the temperature control sets ambient temperature. The model calculates the temperature rise from electrical power. Moving the control overrides a programmed profile. Clear **Manual override** to resume it. These are simulation inputs. A real reading requires a measurement.

Right-click a component and choose **Probes → Voltage** or **Current into pin**. Voltage is relative to ground. Current is positive into the selected pin and is available for supported branches, including resistors and sources. Repeat the action to remove a probe. The project saves the probe locations and recalculates readings when you run it.

### What gets through an RC filter?

![Two oscilloscope traces showing a square wave and capacitor voltage](docs/img/rc-transient.png)

A 400 Hz square wave (±1.5 V) drives 1 kΩ in series with 470 nF. Compare the yellow input edges with the cyan capacitor voltage at 1 ms per division. The time constant is 470 µs.

## Architecture

The [Iced desktop](desktop/src/) manages documents, instruments and editors. It links [nodalab_engine](native/) directly as a Rust library. The [architecture guide](docs/architecture.md) traces simulation, board fabrication and GDSII verification. See the [desktop guide](desktop/README.md) for shortcuts and hardware setup.

## Testing and packaging

```sh
cargo test --locked --manifest-path desktop/Cargo.toml
cargo test --locked --manifest-path native/Cargo.toml
```

On macOS, `sh scripts/build_rust_macos.sh --check-release` builds the Metal app and checks dependency notices. Packaging uses Apple developer tools and Python 3 to collect notices. Running the packaged desktop requires no Python installation.

## License

NODALAB’s original code is licensed under [MIT](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for dependency licenses and the package inventory.
