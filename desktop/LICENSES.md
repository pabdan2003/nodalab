# Licenses for the NODALAB Rust desktop

[Español](LICENCIAS.md) · [Third-party notices](../THIRD_PARTY_NOTICES.md)

## NMOS and PMOS since build 37

NODALAB's four-terminal transient solver and inverter demo use original MIT-licensed code and data. The application includes the project notice in `NODALAB.txt`. It runs without external models or simulators. Transistor labels in imported netlists specify polarity without loading process libraries. The calculated response is a generic approximation.

The package excludes PSP103, JUNCAP, ngspice, OSDI and the PDK. The build check rejects the `external-psp` development feature, verifies the demo's SHA-256 digest and looks for traces of the former loader. The inventory records the result in `embedded_cmos`. Distributions retain the licenses and credits for the components they use. This check covers the identified macOS arm64 artifacts.

## EDA interchange and RTL since build 39

The jobs panel, digital sample viewer and group selection are original NODALAB code under MIT. These features added no Cargo dependencies. The application includes the GDSII inspector, VCD reader, native RTL logs and power grid calculations. Optional workflows use separately installed programs. The application's `PROVENANCE.md` identifies those tools and the sources of their notices. The inventory lists exclusions separately from files included in the package.

Sample projects and test results stay outside the application bundle. Before redistributing a design, review permissions for its HDL sources, cells, platforms and data separately.

## Optional verification since build 38

The editor, local checks, report reader and generic transient simulation run inside NODALAB. Users can enable external verification to run process-specific rules. NODALAB exchanges GDSII, CDL, LYRDB and SPICE files with tools the user installs separately. The package excludes external executables, their libraries, rule decks, PDK models and extraction results. Before signing, the packaging script checks the application files and inspects direct dynamic dependencies.

See the [external tool references](notices/PROVENANCE.md). The inventory's `external_tools_excluded` field records Microelectronics exclusions separately from compiled dependencies. Including any of those components in a future distribution requires a separate review of the relevant licenses.

## Two macOS builds for Apple Silicon

Build 39's standard profile uses Iced, wgpu and Metal. On Apple Silicon, comparing Cargo artifacts against the build and runtime dependency graph produced **228 records in the automated inventory**. Manual review found incomplete notices for `read-fonts 0.22.7` and `faer 0.24.4`. Release 0.1.11 includes the complete texts. The Apple Silicon packaging process uses the same supplement. See the [notice index](../THIRD_PARTY_NOTICES.md).

The 14 cases from build 35 remain on record for the original versions. This package includes none of those 14 versions. The check covers the `aarch64-apple-darwin` application. Other platforms, external tools, user models and the previous application have separate review scopes.

To build the accelerated package with mandatory notice checks, choose a new destination.

```sh
NODALAB_RUST_APP_PATH="dist/metal/NODALAB.app" sh scripts/build_rust_macos.sh --check-release
```

To build the CPU variant, run the following from the project root with a new destination.

```sh
NODALAB_RUST_APP_PATH="dist/distribution/NODALAB.app" sh scripts/build_rust_macos.sh --distribution
```

The packaging script checks that Cargo's build artifacts match the runtime and build dependency graph from `cargo tree`. It checks the executable, notices and adapters for each profile. The standard profile requires the Metal dependencies. The CPU profile requires the software renderer marker. Missing items stop packaging before the application is created.

The inventory and notice texts are in `Contents/Resources/Licenses`. The executable's SHA-256 digest in the inventory was computed before local signing. A local development signature provides neither a Developer ID signature nor Apple notarization.

The attribution check is a technical safeguard. It cannot establish distribution rights for every repository file or for third-party projects opened by users. Keep the notices and licenses with every copy of the application.

## Components in the standard Metal profile

NODALAB prefers **MIT for its own code**. Third-party works retain their own licenses. The project prefers MIT, BSD and Apache for third-party libraries. The Rust distribution has no mandatory GPL, LGPL, AGPL or other reciprocal dependency. Local tests can compare results with separately installed tools without copying them into the product.

| Layer | Selection and verification |
|---|---|
| Desktop and engine | `desktop/Cargo.toml`, `native/Cargo.toml` and `LICENSE` identify the project as MIT, © 2026 Pablo Alfaro. |
| UI and GPU | Iced 0.13.1 declares MIT. wgpu 0.19.x offers MIT or Apache-2.0. The project prefers MIT when available. **A library's code license does not automatically cover its fonts.** See the glyph review below. |
| Algebra, formats and geometry | faer 0.24.4 uses MIT. serde and serde_json offer MIT or Apache-2.0, with MIT selected. The shared engine uses clipper2-rust 1.2.0 under the permissive **BSL-1.0 (Boost)** license. |
| Transitive dependencies | The 228 records include four local adapters. The extended Cargo inventory on the reviewed machine listed 248 records including tests and inactive packages. Licenses include Apache-2.0, ISC, 0BSD, BSD-2-Clause, BSD-3-Clause, Zlib, CC0-1.0 and BSL-1.0. Some entries also require Unicode-3.0. `AND` requires compliance with **both** terms. `OR` allows a choice. Each package retains its license. `inventory.json` records the version, authors, original expression, selection, role in the graph and notices. |
| self_cell 1.3.0 | The manifest offers **Apache-2.0 OR GPL-2.0-only**. This build selects **Apache-2.0 only**. The earlier script copied both licenses. The current script retains the original declaration for traceability and ships the selected Apache notice. [Upstream license](https://docs.rs/crate/self_cell/1.3.0/source/LICENSE-APACHE). |
| Title block JPEGs | zune-jpeg 0.5.15 and zune-core 0.5.4 declare MIT, Apache-2.0 or zlib. The build selects **MIT** for both and retains their notice, the MIT alternative for stb_image and a separate note on the two Bit Twiddling Hacks snippets identified by zune. The Huffman refill adapted from libjpeg-turbo retains its permissive **IJG** notice and remains under those terms. The package excludes the libjpeg-turbo library. |
| macOS | The OS provides AppKit, Metal and other system libraries. `desktop/build.rs` compiles original Objective-C code using the SDK. Review SDK terms and objc2 notices before publication. The application requests Helvetica Neue from the system without bundling the font file. For printing and PDF export, Rust uses NODALAB's Objective-C bridge to the system's AppKit, PDFKit, CoreGraphics and CoreText frameworks. |

### Two control glyphs and how the replacement was verified

The first local executable (SHA-256 prefix `905fa92d`) contained the old 5,108-byte `Iced-Icons.ttf`, SHA-256 `89ce457409339061b0333d2ed374e4e3666a3c673304505963078d67b61efb77`. Its two glyphs match **Font Awesome** by Dave Gandy, licensed under the **SIL Open Font License 1.1**. Fontello assembled the font without granting an MIT license for those shapes. The OFL did not make the application GPL. The font fell outside the project's font policy. **The original executable was preserved unchanged, separately from the corrected candidate.**

[Original Iced code](https://docs.rs/iced_graphics/0.13.0/src/iced_graphics/text.rs.html) · [Fontello glyph catalog](https://github.com/fontello/awesome-uni.font/blob/29d4e3ff028fc850a21b5eaafde0a83f22f59cf1/config.yml) · [Font Awesome 4 license](https://fontawesome.com/v4/license/) · [Official OFL text](https://openfontlicense.org/open-font-license-official-text/)

The corrected candidate uses [a documented local copy of iced_graphics 0.13.0](vendor/iced_graphics-0.13.0/NODALAB-PATCH.md) with **its original MIT notice**. [Nodalab-Controls.ttf](vendor/iced_graphics-0.13.0/fonts/Nodalab-Controls.ttf) replaces the embedded font with two original six-vertex NODALAB designs under MIT. U+E800 is a downward chevron for drop-down lists and U+F00C is a narrow check mark for checkboxes. Preserving the private font family and code points keeps the Iced widgets unchanged.

The TTF is 1,292 bytes with SHA-256 `16972197b1602a729c6fdb1a85e9a13c08fac583c5829beb0b20d779bf45e6e7`. The [reproducible generator](../scripts/generate_rust_control_icons.py) is a development tool. The application neither ships nor runs it. The native copy also omits Fira Sans, an optional WASM asset upstream.

The Apple Silicon check searched the executable for the exact bytes of both fonts. It found the replacement and excluded the old font. The same check on the first executable found **the opposite result** and rejected it. Iced's Tiny-Skia backend rendered the actual `checkbox` and `pick_list` widgets into an offscreen buffer. Compare [enabled controls](notices/controls-present.png) with [reference controls](notices/controls-absent.png). The arrow changes 56 pixels in a 12 × 9 area. The selected checkbox displays the check mark as well as the usual background change. The test did not exercise a live window. The historical inventory below includes the exact digest of the tested binary. The packaging script adds the original control font's MIT notice separately.

### References, assets and external components

- **PCB silkscreen.** NormStroke 1.0 is a CC0-1.0 vector stroke asset outside the Cargo dependency graph. [The author's pinned revision](https://github.com/octycs/norm-stroke/blob/e4f7be3ee482d3026f19b7afae88c1e0c193316a/README.md#license) declares CC0 and traces the design to [K7's public domain drawing](https://commons.wikimedia.org/wiki/File:ISO3098.svg#Summary). The application embeds the audited original SVG (SHA-256 `acc05c1a18fa3528ca4c70c0847d65b9a319dbafa38fa7f1a60436cd3d243fbc`) and includes [NormStroke-CC0.txt](notices/NormStroke-CC0.txt). The check verifies the asset's bytes in the executable. Choosing a system font stores only its family name. Existing designs keep their original appearance.
- The small JSON catalog in `desktop/src/` contains neither model weights, a manufacturer PDK nor a copy of KiCad. The build embeds the `.csin` and LOGICA examples from the project tree. Before distribution, confirm authorship, provenance and trademark permissions for the included schematics, NODALAB icons, themes and logos. The repository's MIT license grants no trademark rights and leaves external notices in force.
- Python generates notices and runs optional RP2040 scripts through an external interpreter.
- The optional **simavr** helper (GPL upstream) runs as a user-installed process to check firmware echo. The Rust bundle excludes it. It carries its own license and requires a separate installation. MicroPython, imported SPICE models, ngspice, OpenVAF, PSP103, PDKs and ASIC tools such as KLayout and KPEX are separate components. Keep their binaries and data out of this candidate. For other distributions, see the [MOS runtime guide](../docs/mos-runtime.md). The existing configuration grants no rights to redistribute a third-party model.
- The [notice provenance record](notices/PROVENANCE.md) documents replacements and historical reviews. The application contains the current inventory. The [pre-JPEG inventory](notices/macOS-arm64.inventory.json) remains available as historical evidence.

### Reproducing the local check

Run these commands from the project root with the Cargo packages already available. Use a **new, empty directory** for the output.

```sh
cargo build --locked --offline --release --manifest-path desktop/Cargo.toml
BIN="${CARGO_TARGET_DIR:-desktop/target}/release/nodalab-desktop"
DEST="$(mktemp -d)"
python3 scripts/package_rust_notices.py --binary "$BIN" "$DEST/notices"
python3 scripts/package_rust_notices.py --binary "$BIN" --check-release "$DEST/check"
```

The first packaging command produces the inventory and notices for local review. The second returns a **nonzero exit code** while any blocker remains. Neither command publishes a release or modifies `/Applications`. Review `dependency_scope` and `inventory.json`, test the binary from the exact revision, and inspect `otool -L` and `Contents/Resources`. `Cargo.lock` spans additional platforms and `cargo metadata` includes build and test tools. Neither alone proves what a binary contains. This report covers no Windows, Linux or physical hardware certification.
