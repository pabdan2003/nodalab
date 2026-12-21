# Iced Tiny-Skia for the Apple Silicon CPU build

The base is [iced_tiny_skia 0.13.0](https://github.com/iced-rs/iced/tree/9458967963411b04dd8d41aa06b6349fbeb7a1f6/tiny_skia).
Cargo archive SHA-256 `c625d368284fcc43b0b36b176f76eff1abebe7959dd58bd8ce6897d641962a50`.
The included [MIT license](LICENSE) is from the same revision.

The CPU profile scales translations with the display pixel ratio, transforms
canvas clipping and redraw rectangles into window coordinates, and includes
stroke thickness when testing for visible horizontal and vertical paths.
The standard Metal build continues to use the registry version.
