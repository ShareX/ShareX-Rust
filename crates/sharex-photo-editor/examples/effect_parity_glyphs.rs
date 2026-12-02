//! `sharex-imaging`'s `effect_parity` with the effects' text drawn as the app draws it: through the glyph pipeline
//! (`sharex_photo_editor::effect_text`), as SkiaSharp draws it. `scripts/effect-parity/check.sh` runs this one (its own name, as two examples called `effect_parity` would share one file).
//! Same commands as there.

#[path = "../../sharex-imaging/examples/effect_parity.rs"]
mod effect_parity;

fn main() {
    sharex_photo_editor::effect_text::install();
    effect_parity::main();
}
