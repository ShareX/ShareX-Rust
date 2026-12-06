//! Localized names of enum values (`EnumExtensions.GetLocalizedDescription`): `{Type}_{Value}` in the
//! HelpersLib catalog, falling back to the value's name.

use crate::enums::*;
use crate::settings::task::{RegionCaptureAction, RegionCaptureMagnifierScrollAction};

fn describe(type_name: &str, value: &'static str) -> &'static str {
    sharex_l10n::enum_description(type_name, value, value)
}

pub fn hotkey_type_description(v: HotkeyType) -> &'static str {
    describe("HotkeyType", v.name())
}

pub fn after_capture_task_description(v: AfterCaptureTasks) -> &'static str {
    describe("AfterCaptureTasks", AfterCaptureTasks::name_of(v))
}

pub fn after_upload_task_description(v: AfterUploadTasks) -> &'static str {
    describe("AfterUploadTasks", AfterUploadTasks::name_of(v))
}

pub fn region_capture_action_description(v: RegionCaptureAction) -> &'static str {
    describe("RegionCaptureAction", v.name())
}

pub fn magnifier_scroll_action_description(v: RegionCaptureMagnifierScrollAction) -> &'static str {
    describe("RegionCaptureMagnifierScrollAction", v.name())
}

/// Any named enum, given its C# type name.
pub fn enum_description(type_name: &str, value: &'static str) -> &'static str {
    describe(type_name, value)
}

/// `text` as a sentence of its own, its first letter upper case: an error's message (written as a clause, `not
/// available on this platform`) after a translated sentence that ends with a full stop.
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clause_after_a_full_stop_starts_a_sentence() {
        assert_eq!(sentence("not available on this platform"), "Not available on this platform");
        assert_eq!(sentence("Already upper"), "Already upper");
        assert_eq!(sentence("éclair"), "Éclair");
        assert_eq!(sentence(""), "");
    }
}
