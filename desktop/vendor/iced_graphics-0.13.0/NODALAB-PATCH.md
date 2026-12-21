# Local Iced graphics patch

Source: `iced_graphics 0.13.0` from the Cargo registry. The crate archive's
SHA-256 is `ba25a18cfa6d5cc160aca7e1b34f73ccdff21680fa8702168c09739767b6c66f`.
The source revision is
[`9458967963411b04dd8d41aa06b6349fbeb7a1f6`](https://github.com/iced-rs/iced/tree/9458967963411b04dd8d41aa06b6349fbeb7a1f6/graphics).
The original Iced MIT license is in [LICENSE](LICENSE).

This native desktop patch changes the embedded control fonts and adds two
canvas helpers for selecting native system fonts. It replaces
the upstream icon font with two original Nodalab shapes (an open down
chevron and a narrow check). The two renderers still look up the private
family `Iced-Icons` and its usual code points U+E800 and U+F00C. The old
Iced/Font Awesome font is not included. The upstream optional WASM-only
Fira Sans asset is omitted; native text still uses system fonts. The
`fira-sans` feature name remains for dependency resolution and has no
effect in this desktop fork.

The canvas can list names already present in its system font database and draw
outlines with a borrowed family name. Existing callers retain the original
rendering path. No installed font file is included or copied.

`fonts/Nodalab-Controls.ttf` is MIT-licensed under the root Nodalab
[LICENSE](../../../LICENSE). Its source is
[`scripts/generate_rust_control_icons.py`](../../../scripts/generate_rust_control_icons.py).
FontTools is used only by that regeneration script, not by the
application or its build.
