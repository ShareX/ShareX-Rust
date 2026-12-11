//! Helpers shared by the effect groups' tests.

use super::Value;
use image::RgbaImage;

/// Runs effect `id` on `src` with its default values, `values` set over them.
pub(crate) fn run(id: &str, src: &RgbaImage, values: &[(&str, Value)]) -> RgbaImage {
    let d = super::find(id).unwrap_or_else(|| panic!("no {id}"));
    let mut v = d.defaults();
    for (k, value) in values {
        assert!(v.index_of(k).is_some(), "{id} has no {k}");
        v.set_key(k, value.clone());
    }
    d.apply(src, &v)
}
