# NODALAB architecture

The desktop and simulation engine are separate Rust crates. [desktop/Cargo.toml](../desktop/Cargo.toml) links `nodalab_engine` from [native/](../native/) directly. The desktop calls the in-process Rust API in [native/desktop.rs](../native/desktop.rs). The engine also exposes a C ABI for other clients.

```mermaid
flowchart TD
  UI["Iced application · windows, tabs and commands"]
  UI --> S["Schematic · .csin"]
  UI --> P["PCB · .kpcb"]
  UI --> G["Microelectronics · GDSII"]
  S -->|Footprints and nets| P
  S --> L["Live worker or requested analysis"]
  L --> E["Circuit solver"]
  E --> I["Probes, meters and oscilloscope"]
  H["Serial acquisition"] --> I
  P --> V["STEP models and 3D assembly"]
  P --> F["Routing, DRC and fabrication exports"]
  G --> C["Cell hierarchy and geometry"]
  C --> J["External process verification and extraction"]
  J -->|Supported flat netlist| M["Built-in CMOS / RC simulation"]
```

## Application and documents

[main.rs](../desktop/src/main.rs) connects application events to the editors. [tabs.rs](../desktop/src/tabs.rs) and [workspaces.rs](../desktop/src/workspaces.rs) manage navigation. The [document](../desktop/src/document.rs) and [project](../desktop/src/project.rs) modules handle schematic data. The [physical editor](../desktop/src/physical/) owns board and mask editing. Platform integration, including macOS menus, is isolated in [mac.rs](../desktop/src/mac.rs) and [mac.m](../desktop/src/mac.m).

## From a schematic to a reading

1. The editor stores components, terminals, wires and labels. Matching net labels connect sheets. Custom subcircuit definitions are separate `.sub.json` files. Include them when sharing projects.
2. [sim.rs](../desktop/src/sim.rs) adapts the circuit for analysis. [sensors.rs](../desktop/src/sensors.rs) handles physical inputs. The user can supply a fixed value or a time profile. Self-heating models distinguish ambient temperature from the temperature rise under load.
3. [live.rs](../desktop/src/live.rs) uses one solver per running sheet. The UI requests a new block after accepting the previous one. This prevents a slow renderer from accumulating stale captures. Opening a document normally leaves simulation stopped.
4. Instruments display calculated samples or data from the selected hardware source. [acquisition.rs](../desktop/src/acquisition.rs) and the [firmware protocol](../firmware/README.md) cover external acquisition. Serial tests with simulated frames cannot establish ADC accuracy or hardware timing.

### Engine

| Domain | Implementation | Responsibility |
| --- | --- | --- |
| Analog | [netlist](../native/netlist.rs), [stamps](../native/stamp.rs), [DC](../native/dc.rs), [AC](../native/ac.rs), [transient](../native/transient.rs) | Modified nodal analysis solves for node voltages and branch currents. Nonlinear devices require iteration. AC uses complex values and transient analysis tracks state over time. |
| Digital | [digital.rs](../native/digital.rs) | Logic states, events and propagation delays |
| Mixed signal | [mixed.rs](../native/mixed.rs), [desktop simulation](../desktop/src/sim.rs) | Conversion between logic levels and analog quantities |
| Interchange | [SPICE editor](../desktop/src/spice_exchange.rs), [engine parser](../native/desktop_spice.rs) | Translate supported devices and models. Check warnings before relying on imported parameters. |

Use SI units at the solver boundary. A voltage probe reads relative to ground. Positive pin current enters the component at that terminal.

## PCB geometry and manufacturing

The schematic supplies connectivity. Board placement, copper layers, vias, mechanical zones and design rules belong to the board. [Routing](../native/pcb_routing.rs), [differential pairs](../native/pcb_pair.rs) and [stackup calculations](../native/pcb_stack.rs) support editing. Run [DRC](../desktop/src/physical/drc.rs) after geometry changes.

The [3D viewer](../desktop/src/physical/viewer3d.rs) combines board geometry with [STEP meshes](../native/pcb_step_mesh.rs). [Flex zones](pcb-flex.md) define bends and stiffeners. Folding changes assembly coordinates while components remain rigid. It does not calculate mechanical stress. [Fabrication](../desktop/src/physical/fabrication.rs) exports flat artwork and drill data.

## Microelectronics and EDA jobs

[Mask editing](../desktop/src/physical/mask_editor.rs) operates on GDSII geometry and references. Instances share a cell definition. Importing a cell copies its dependencies into the target library and requires matching database units. [Layout writing](../native/layout_write.rs) serializes edits.

[EDA exchange](../native/eda_exchange.rs) and [job tracking](../native/eda_jobs.rs) support hierarchy inspection, RTL workflows and external jobs. The [RTL and ASIC guide](rtl-asic.md) lists process-specific tools and data for DRC, LVS and extraction. The [built-in CMOS model](mos-runtime.md) can simulate a supported flat netlist offline. Drawing a material layer does not provide calibrated device parameters.

## Build and verification

Run the commands in the [English](../README.md#testing-and-packaging) or [Spanish](README.es.md#pruebas-y-empaquetado) guide. The [desktop workflow](../.github/workflows/rust-desktop.yml) checks formatting, tests, platform adapters, packaging and dependency notices. The [distribution guide](../THIRD_PARTY_NOTICES.md) explains how to inspect the build-specific inventory.
