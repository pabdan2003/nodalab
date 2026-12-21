# MOS transient simulation in NODALAB

## Built-in model

Rust desktop build 37 uses the project's [Level 1 channel](../native/mosfet.rs)
and [four-terminal transient solver](../native/mask/cmos.rs) under [MIT](../LICENSE).
The [inverter](../nodalab/assets/cmos-demo.spice) uses two transistors and an
explicit RC load. No downloads, subprocesses or foundry libraries are needed.
The app does not execute imported SPICE commands.

**Microelectronics → Verification → Generic CMOS inverter → Simulate** runs
the example. **Simulate PEX…** accepts one previously extracted ASCII subcircuit
with three RC ports or four ports including supply. Use positive R and C,
four-terminal M or X devices in D G S B order, W and L in SI units or with
SPICE suffixes. Optional AS, AD, PS and PD set junction geometry. Only M=1
and NG=1 are supported. SG13_LV_NMOS and SG13_LV_PMOS are input aliases
for generic NMOS and PMOS. No process parameters are read from those names.
Limits are 512 KiB, 128 node slots including fixed nodes, and 4096 elements.
The transient uses a DC operating point, Newton iteration and backward Euler.
The pulse spans two periods, with 500 steps per period and 1% edges. A
floating output or convergence failure produces an error.

The parameters are illustrative choices. At 27 °C the nominal threshold
magnitude is 0.4 V and the nominal N/P transconductance parameters are
200/90 µA/V². Threshold changes by −1 mV/°C and mobility scales with absolute
temperature to the power −1.5. Fast and slow perturbations change the
transconductance by ±15% and the threshold by ∓30 mV. FS means fast N, slow P.
TT_STAT uses deterministic bounded per-device perturbations. The circuit
includes body effect and fixed capacitances. These sweeps cannot predict
yield, leakage, breakdown, or foundry timing.

In one software comparison on the same extracted inverter (26 R, 67 C, two
MOS, TT, 1.2 V, 27 °C, 1 ns period, second cycle, 50% crossings), the built-in
fall/rise delays were 10.452/19.967 ps. External PSP103 produced 9.515/14.520 ps.
These are simulation results. Use independent process models for sign-off.

## Optional developer reference only

The following notices and source paths refer exclusively to the separate
reference runtime. The release packages exclude it. The
[PSP103 terms](https://raw.githubusercontent.com/IHP-GmbH/IHP-Open-PDK/e73adb4045731ddec21634146d536380057f6a26/ihp-sg13g2/libs.tech/verilog-a/psp103/releasenotesPSP103.8.2.txt)
restrict charging for the model code itself.

The separate ngspice executable runs in batch mode. Its input is generated from
validated R, C and MOS cards. The simulator, model data and OSDI modules keep
their own licenses. They are not covered by the NODALAB MIT license.

- PSP103 103.8.2 and JUNCAP 200.6.2 were developed by NXP Semiconductors,
  Delft University of Technology and CEA. We acknowledge their contribution.
  No charge is made for their code. Retain the copyright notices, disclaimer
  and conditions in `sources/psp103/releasenotesPSP103.8.2.txt` when
  redistributing. Do not charge for the model code itself. The corresponding
  Verilog-A sources are in `sources/psp103`. This is a separate component with
  a restriction on charging for its code.
- IHP PDK Authors provide the SG13G2 LV parameter libraries under Apache 2.0.
  See `sources/IHP-LICENSE.txt` and the original notices in `models`.
  [Pinned sources](https://github.com/IHP-GmbH/IHP-Open-PDK/tree/e73adb4045731ddec21634146d536380057f6a26/ihp-sg13g2/libs.tech).
- ngspice 47 includes components under different licenses. See
  `sources/COPYING`, `sources/AUTHORS` and the complete corresponding source
  archive `sources/ngspice-47.tar.gz`. To rebuild the CLI, unpack that archive,
  change to its top-level directory and run `sh /path/to/sources/build_ngspice.sh`.
  The executable is in `src`. You may replace it with a compatible rebuild.
- OpenVAF-Reloaded v24.0.2mob is a build tool, not shipped in the application.
  To regenerate the two modules, run `openvaf-r --target_cpu generic -D__NGSPICE__ -o psp/NAME.osdi sources/psp103/NAME.va`
  for NAME equal to psp103 and psp103_nqs. The packaging script also handles
  macOS signatures. See [compiler releases](https://github.com/OpenVAF/OpenVAF-Reloaded/releases/tag/v24.0.2mob).

For a local reference build only, `scripts/package_mos.py` stages third-party
sources, notices and modules separately. Keep that output out of installers.
Compiling the optional bridge via `python scripts/build_native.py --external-psp`
does not install any third-party tools. Use an independently installed toolchain
and explicitly request `backend="psp"` when calling `simulate_pex`. Rebuild with
the default options when finished. See [local setup](rtl-asic.md).

KLayout and KPEX are external layout tools. No permission to redistribute
them or a process kit is inferred from this project's license.
