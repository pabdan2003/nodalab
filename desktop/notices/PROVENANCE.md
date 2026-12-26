# Notice provenance for the macOS arm64 executable

[Español](PROVENANCE.es.md) · [Licenses and attribution](../LICENSES.md) · [Third-party notices](../../THIRD_PARTY_NOTICES.md)

This record distinguishes declared licenses, attribution notices and permission to redistribute. It covers only files identified in the local inventory. It grants no permission to publish the application, its repository or assets derived from other projects.

## Optional EDA project tools in build 39

The executable includes the Rust job controller. It runs the following programs as external processes from local installations. This list records the projects' origins and published licenses. NODALAB excludes their binaries, source code, headers and runtimes.

- [Icarus Verilog](https://github.com/steveicarus/iverilog) by Stephen Williams and contributors declares GPL-2.0. Optional compilation and simulation use `iverilog` and `vvp`.
- [Verilator](https://verilator.org/guide/latest/copyright.html) by Wilson Snyder and contributors documents a choice of LGPL 3 or Artistic License 2.0. Coverage also uses `verilator_coverage`.
- [Yosys](https://github.com/YosysHQ/yosys/blob/main/COPYING) by Claire Xenia Wolf and contributors uses the ISC license for its synthesis core.
- [GNU Make](https://www.gnu.org/software/make/) by the Free Software Foundation uses GPL 3 or later. The implementation project selects the executable or its local adapter.
- [OpenROAD](https://github.com/The-OpenROAD-Project/OpenROAD/blob/master/LICENSE) by The OpenROAD Authors uses the three-clause BSD license. [OpenROAD-flow-scripts](https://github.com/The-OpenROAD-Project/OpenROAD-flow-scripts#license) identifies the same license for its build and run scripts. Platforms, designs and supporting programs have their own terms.

## External Microelectronics verification in build 38

These references identify compatible software installed separately. The Rust installer neither downloads nor distributes these tools or their models.

- **KLayout**, Matthias Köfferlein and contributors. The [author specifies GPL-2.0 or later](https://www.klayout.de/license.html). NODALAB runs KLayout as a command-line process for DRC and LVS.
- **KPEX**, Martin Köhler and contributors. [Version 0.15.0 declares GPL-3.0 or later](https://raw.githubusercontent.com/iic-jku/kpex/v0.15.0/pyproject.toml). Extraction uses temporary working files.
- **IHP Open PDK**, IHP GmbH and contributors. The check targets [SG13G2 revision e73adb4](https://github.com/IHP-GmbH/IHP-Open-PDK/tree/e73adb4045731ddec21634146d536380057f6a26). Read the [top-level Apache-2.0 license](https://github.com/IHP-GmbH/IHP-Open-PDK/blob/e73adb4045731ddec21634146d536380057f6a26/LICENSE) alongside each model's individual notices.

## NODALAB CMOS simulation

The solver in `native/mask/cmos.rs` reuses the Level 1 channel in `native/mosfet.rs`. The `nodalab/assets/cmos-demo.spice` example was written for this test with two transistors and an explicit load. The project's MIT license covers both. The implementation includes no process library parameters or Verilog-A sources. The reference extracted netlist is a test fixture outside the executable.

The [PSP103 terms](https://raw.githubusercontent.com/IHP-GmbH/IHP-Open-PDK/e73adb4045731ddec21634146d536380057f6a26/ihp-sg13g2/libs.tech/verilog-a/psp103/releasenotesPSP103.8.2.txt) restrict charging for the model code. The optional development bridge builds separately. This project grants no additional license for external models.

## Metal on Apple Silicon since build 36

The accelerated package retains `iced_wgpu`, `wgpu` and `metal`. The bundled inventory compares executable artifacts with the graph of normal and build dependencies. Checks for the 14 historical versions remain active through [attribution-pins.json](attribution-pins.json) and [sources.json](sources.json).

- Pinning `rfd 0.15.2`, `softbuffer 0.4.6` and `objc2-encode 4.0.3` removes ten versions in the objc2 family and its dependencies from the graph. The check verifies the notice for objc2-encode as it does in the CPU build.
- Four local MIT implementations with limited scope replace the other four versions. [main-queue](../distribution/main-queue) calls the system's main queue. [apple-block](../distribution/apple-block) delegates Metal callbacks to `block2 0.5.1` with its own notice. [malloc-slice](../distribution/malloc-slice) frees native lists and [objc-catch](../distribution/objc-catch) transfers ownership of Objective-C exceptions. Package names preserve the interfaces existing consumers expect. The `+nodalab` suffix distinguishes the adapters from the originals. Their scope is limited to these specific uses.
- The packaging script checks local paths and licenses for the four adapters, identifies each in `local_implementation` and keeps notices for the other dependencies. Validation of this build leaves publication rights for models, logos and optional components outside the package unresolved.

## CPU distribution profile for macOS arm64

Build 35 preserves the 14 GPU build records. The CPU profile checks the actual dependency list independently against both Cargo reports and includes build dependencies.

- The CPU profile uses a local copy of `iced_tiny_skia 0.13.0` to correct translation, clipping and strokes on Retina displays. The inventory includes Iced's MIT notice and a reference to the patch.
- The profile excludes the WGPU backend and skips the versions of `block`, `malloc_buf` and `objc_exception` under review. Inactive references may still appear in the lockfile.
- File dialogs use `rfd 0.15.2` and window presentation uses `softbuffer 0.4.6`. These versions avoid the newer group of Apple bindings. The package includes notices for the dependencies in use, including Core Foundation and Core Graphics.
- The MIT text for [objc2-encode 4.0.3](https://raw.githubusercontent.com/madsmtm/objc2/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt) matches the local file identified in `sources.json` byte for byte. The check compares the Git revision and the notice's SHA-256 digest. This attribution applies only to that version.
- The local `dispatch 0.2.0+nodalab` package is an MIT-licensed NODALAB adapter. It implements the synchronous call to the main queue through the system API. The packaging script rejects the registry implementation of `dispatch` in this profile.

## Historical Metal profile through build 35

| Case | Verified evidence | Remaining review before distribution |
| --- | --- | --- |
| hexf-parse 0.2.1 | Cargo's original manifest and main source file match the [published commit](https://github.com/lifthrasiir/hexf/tree/4225763d744183d720f575ae96d04161b4d08ea0/parse) byte for byte. That revision declares CC0-1.0 and names Kang Seonghoon. The package includes the [official CC0 text](https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt) verified by its exact digest. | This provenance check is complete. The inventory records CC0 under its own identifier. |
| zune-core 0.5.4 / zune-jpeg 0.5.15 | The check pins the versions and revisions, verifies both crates' exact MIT notices and packages only the MIT option. The zune source credits stb_image contributions. The package includes [MIT alternative A](https://github.com/nothings/stb/blob/cf79a4819767b5c136712221be78c83e28c54a6a/stb_image.h#L7443-L7459) with additional credit to Fabian Giesen as indicated by zune. | The Huffman refill cited by zune matches `GET_BYTE` and `FILL_BIT_BUFFER_FAST` in `jdhuff.c`. The package includes the full applicable IJG notice and credits the group and rights holders for this code path. This closes the case for the arm64 binary inventory alone. Distribution of source trees or future binaries requires separate review. |
| Ten recent objc2 crates | Their five source revisions contain the same [upstream notice](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md). The manifests declare MIT or offer MIT as an option. None requires GPL. | Confirm complete credits and the provenance and terms of SDK-derived bindings before distribution. Upstream distinguishes its code license from material generated from the SDK. Linking system frameworks and excluding the SDK from the executable does not establish that provenance. |
| block 0.1.6, dispatch 0.2.0, objc_exception 0.1.2 | The recorded manifests declare MIT and credit Steven Sheldon. | An MIT text from the same project lineage is retained provisionally. Verify the complete rights holder and copyright notice for each version. This review implies no license change to GPL. |
| malloc_buf 0.0.6 | The [tagged manifest](https://github.com/SSheldon/malloc_buf/blob/a7811e5f4c6f9685dd57ad9bfe34e9bf6b0ba4f9/Cargo.toml) declares MIT. The main source file matches the package used. | The separate notice found in the repository appeared later than that tag. The exact notice for the tagged version still needs verification before distribution. |

The generated inventory records provenance and the license chosen for each OR expression. Unresolved attributions block publication. The initial candidate used an OFL font. The corrected candidate uses two original MIT-licensed NODALAB glyphs. The replacement was verified in the binary. See the [license guide](../LICENSES.md) and the local check's `inventory.json`.

## Additional checks on the historical cases

- **block 0.1.6.** The [release tag](https://github.com/SSheldon/rust-block/tree/47178790cfc9d4a8b092051d8b413b78bd31254a) matches Cargo's README and both Rust files. The previously cited revision `642ea4a4` changes `src/lib.rs`, so the inventory uses the release tag and checks all three digests. The [proposal to add LICENSE](https://github.com/SSheldon/rust-block/pull/14) remains unmerged and is excluded as a source of authorized notice text.
- **dispatch and objc_exception.** The local packages' `.cargo_vcs_info.json` files also identify their revisions. The [dispatch issue](https://github.com/SSheldon/rust-dispatch/issues/18) documents the missing notice. The [proposal to relicense objc_exception](https://github.com/SSheldon/rust-objc-exception/issues/2) leaves the pinned version's license unchanged.
- **malloc_buf.** The maintainer accepted the [notice pull request](https://github.com/SSheldon/malloc_buf/pull/3). However, `src/lib.rs` at [tag 0.0.6](https://github.com/SSheldon/malloc_buf/blob/a7811e5f4c6f9685dd57ad9bfe34e9bf6b0ba4f9/src/lib.rs) has SHA-256 `1130dacbe045a20c1ea1e65e00976f18eb7513da492b07d538e7b1b5c64b8842`. At the [revision that added the notice](https://github.com/SSheldon/malloc_buf/blob/d9a3e539642bd90e07df458d226b19cdfa606863/src/lib.rs) the digest is `b7d7e024791f77f33d9a95423b004b5751391e2c2d8fe3c90c989b5ae3a85cb5`. The review therefore distinguishes that later text from the original tag.
- **objc2 family (10).** The [maintainer's MIT text](https://github.com/madsmtm/objc2/blob/ee9a7ada2131f5944b8750428e265c15632f2a19/LICENSE-MIT.txt) is included as a supplement. It was absent from the older archives. The maintainer [confirms the manifest licenses](https://github.com/madsmtm/objc2/issues/826#issuecomment-6103078978) but [does not confirm that the notice covers all contributors](https://github.com/madsmtm/objc2/issues/826#issuecomment-6107377999). The historical notices and the pending bindings and SDK review remain in place.
- **JPEG.** The [pinned implementations of `has_zero` and `has_byte`](https://github.com/etemesi254/zune-image/blob/31d81fed7551c8ccea456d9d8e2b1fd8bebb6995/crates/zune-jpeg/src/bitstream.rs#L791-L801) derive from individual [Bit Twiddling Hacks](https://graphics.stanford.edu/~seander/bithacks.html#ZeroInWord) examples. The source page distinguishes the public domain snippets from the rights to their explanations. The package includes a note explaining this scope and omits the collection. These two snippets are independent of the Huffman refill documented below.
- **JPEG on Intel.** The file `unsafe_utils_avx2.rs` cites an external transcription. This module requires both x86 or x86_64 architecture and the `x86` Cargo feature. The audited host is arm64 and the manifest disables zune-jpeg's default features, enabling only `std`. This check grants no permission to distribute the AVX2 source file and covers no future Intel binaries.

## Huffman refill provenance and applicable license

- The [first `bitstream.rs`](https://github.com/etemesi254/zune-image/blob/7ff556d58ddedf6cfba5ae07370bb0664e995b4e/crates/zune-jpeg/src/bitstream.rs#L22-L30), dated October 25, 2022, already credits libjpeg-turbo. The [version pinned in Cargo](https://github.com/etemesi254/zune-image/blob/31d81fed7551c8ccea456d9d8e2b1fd8bebb6995/crates/zune-jpeg/src/bitstream.rs#L184-L298) retains the refill and the credit.
- The implementation in [libjpeg-turbo 2.1.4's `jdhuff.c`](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/jdhuff.c#L386-L427) predates that first Rust commit. It follows the same sequence of one-byte read-ahead and accumulator updates, FF/00 handling, rollback on a marker and unrolled refill. The review selected this tag as a verifiable historical reference for the algorithm and notices. The evidence does not establish that zune specified this exact tag. This code path is independent of the later four-byte check based on the Stanford snippets.
- The original file header refers to [README.ijg](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/README.ijg). The package includes that file in full and unmodified (SHA-256 `4b7b9f8c03bb8d60270dfd12684e70ab21e4abfd27e73905cd1a7c4cae6f5cdb`), the verbatim acknowledgment for binaries and the Lane, Commander and Räncker notices in `jdhuff.c` (source SHA-256 `1a22497bb18235ed467cd82ca5e25e8d1ef2aeb01f90860ac1a9f19505c50bcc`). The [project's distribution terms](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/LICENSE.md) place this code in the libjpeg API under IJG. The TurboJPEG API and SIMD code are separate.
- This conservative attribution covers the fragment in **this macOS arm64 binary**. The application neither installs nor links libjpeg-turbo as a package. IJG terms remain in effect. The review grants no SDK rights and does not certify redistribution of third-party source code.

The historical review left 14 attribution cases open. The accelerated package has excluded those original versions since build 36. The review involved no contact with maintainers and granted no distribution authorization.

## NormStroke 1.0 silkscreen asset

The original `font/NormStroke.svg` comes from [octycs/norm-stroke revision `e4f7be3ee482d3026f19b7afae88c1e0c193316a`](https://github.com/octycs/norm-stroke/tree/e4f7be3ee482d3026f19b7afae88c1e0c193316a). Its verified SHA-256 digest is `acc05c1a18fa3528ca4c70c0847d65b9a319dbafa38fa7f1a60436cd3d243fbc`. The README at that revision and the SVG metadata declare CC0-1.0. The asset derives from [K7's ISO3098.svg drawing](https://commons.wikimedia.org/wiki/File:ISO3098.svg#Summary), which its author dedicated to the public domain.

The package retains the [full notice](NormStroke-CC0.txt). The check verifies the audited SVG is embedded in the tested binary. The package excludes TTF and OTF versions, generation software and other third-party fonts. The inventory lists the asset separately from the Cargo graph. The application reads installed fonts from the system and saves only the chosen family name. The selected font file stays on the system.

## Build 34 review

The review compared 938 files from 14 packages published in the Cargo registry. It checked each archive's SHA-256 against `Cargo.lock` and compared its contents file by file with the build tree. The local `.cargo-ok` marker was the only exclusion. The twelve packages with Git metadata also match the pinned revisions. The other two are linked to the historical tags documented above.

The packaging script recalculates each package tree's fingerprint and rejects differences from `attribution-pins.json`. The application's `attribution-review.json` links revisions, declared authors, notice files and dependency scope. The review found no additional copyright notice in those trees. Attribution for the old versions and analysis of SDK-generated files remain open. Distribution checks remain active. The libraries used directly for CRC, compression and tessellation already appeared in the version 33 inventory.
