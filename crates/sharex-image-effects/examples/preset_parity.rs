//! Runs one preset effect on a PNG, for `scripts/preset-effects/check.sh`:
//! `preset_parity <Type> <in.png> <out.png> [Property=<JSON value> ...]`. A value that isn't JSON is a string.

use sharex_core::image_effects::{effect_def, PresetEffect};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let def = effect_def(&args[0]).unwrap_or_else(|| panic!("no effect {}", args[0]));
    let mut effect = PresetEffect::new(def);
    for a in &args[3..] {
        let (k, v) = a.split_once('=').expect("Property=value");
        let value = serde_json::from_str(v).unwrap_or_else(|_| serde_json::Value::String(v.into()));
        effect.set_raw(k, value);
    }
    let src = image::open(&args[1]).expect("read the input").to_rgba8();
    match sharex_image_effects::apply_effect(&effect, src) {
        Some(out) => out.save(&args[2]).expect("write the output"),
        None => {
            println!("NULL");
            std::process::exit(2);
        }
    }
}
