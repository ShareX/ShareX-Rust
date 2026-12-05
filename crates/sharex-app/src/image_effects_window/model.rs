//! The presets and effects the Image effects window edits (`ImageEffectsViewModel`): the selected preset and effect
//! and the commands of the two panels' buttons, without a window.

use sharex_core::image_effects::{EffectDef, ImageEffectPreset, PresetEffect};
use sharex_l10n::{image_effects as s, tr};

/// The presets, the selected one and its selected effect. Nothing is selected after a preset moves: Avalonia's
/// `SelectionModel` takes `ObservableCollection.Move` as a remove and an add, so the combo box drops its selection and
/// the binding writes null into `SelectedPreset` (checked on the C# window, #1474). The list drops a moved effect's
/// selection the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectsModel {
    pub presets: Vec<ImageEffectPreset>,
    selected_preset: Option<usize>,
    selected_effect: Option<usize>,
}

/// The name the preset list shows (`ImageEffectPresetItemViewModel.DisplayName`).
pub fn preset_display_name(preset: &ImageEffectPreset) -> String {
    if preset.name.trim().is_empty() {
        tr(s::ImageEffectsWindow_Unnamed_preset).to_string()
    } else {
        preset.name.clone()
    }
}

impl EffectsModel {
    /// The window's presets (`ImageEffectsViewModel(..)`): an empty list gets one empty preset, and the selection is
    /// clamped into the list; the preset's first effect is selected.
    pub fn new(mut presets: Vec<ImageEffectPreset>, selected: i32) -> Self {
        if presets.is_empty() {
            presets.push(ImageEffectPreset::default());
        }
        let selected_preset = selected.clamp(0, presets.len() as i32 - 1) as usize;
        let mut model = Self { presets, selected_preset: None, selected_effect: None };
        model.select_preset(selected_preset);
        model
    }

    /// The selected preset's index, if one is selected.
    pub fn selected_preset(&self) -> Option<usize> {
        self.selected_preset
    }

    /// `SelectedPresetIndex`: the first preset's while none is selected.
    pub fn selected_preset_index(&self) -> usize {
        self.selected_preset.unwrap_or(0)
    }

    /// `HasSelectedPreset`: the commands of the selected preset and its effects are enabled only then.
    pub fn has_preset(&self) -> bool {
        self.selected_preset.is_some()
    }

    pub fn preset(&self) -> Option<&ImageEffectPreset> {
        self.presets.get(self.selected_preset?)
    }

    pub fn preset_mut(&mut self) -> Option<&mut ImageEffectPreset> {
        self.presets.get_mut(self.selected_preset?)
    }

    /// The selected preset's effects; none while no preset is selected (`Effects` is cleared).
    pub fn effects(&self) -> &[PresetEffect] {
        self.preset().map_or(&[], |p| p.effects.as_slice())
    }

    pub fn selected_effect_index(&self) -> Option<usize> {
        self.selected_effect
    }

    pub fn effect(&self) -> Option<&PresetEffect> {
        self.effects().get(self.selected_effect?)
    }

    pub fn effect_mut(&mut self) -> Option<&mut PresetEffect> {
        let i = self.selected_effect?;
        self.preset_mut()?.effects.get_mut(i)
    }

    /// `OnSelectedPresetChanged`: the preset's first effect is selected.
    pub fn select_preset(&mut self, index: usize) {
        if index < self.presets.len() {
            self.selected_preset = Some(index);
            self.selected_effect = (!self.effects().is_empty()).then_some(0);
        }
    }

    pub fn select_effect(&mut self, index: Option<usize>) {
        self.selected_effect = index.filter(|&i| i < self.effects().len());
    }

    /// `NewPresetCommand`: an empty preset at the end, selected.
    pub fn new_preset(&mut self) {
        self.presets.push(ImageEffectPreset::default());
        self.select_preset(self.presets.len() - 1);
    }

    /// `RemovePresetCommand`: the next preset takes the selection; removing the last one leaves a new empty preset.
    pub fn remove_preset(&mut self) {
        let Some(index) = self.selected_preset else { return };
        self.presets.remove(index);
        if self.presets.is_empty() {
            self.new_preset();
        } else {
            self.select_preset(index.min(self.presets.len() - 1));
        }
    }

    /// `DuplicatePresetCommand`: a copy at the end, selected.
    pub fn duplicate_preset(&mut self) {
        let Some(copy) = self.preset().cloned() else { return };
        self.presets.push(copy);
        self.select_preset(self.presets.len() - 1);
    }

    /// `MovePresetUp` (-1) and `MovePresetDown` (1): the preset moves and nothing is selected any more (see
    /// [`EffectsModel`]). At either end nothing happens and the selection stays.
    pub fn move_preset(&mut self, direction: i32) {
        let Some(old) = self.selected_preset else { return };
        let new = old as i32 + direction;
        if new < 0 || new >= self.presets.len() as i32 {
            return;
        }
        self.presets.swap(old, new as usize);
        self.selected_preset = None;
        self.selected_effect = None;
    }

    /// `AddEffect`: a new effect of `def` after the selected one (at the end with none selected), selected.
    pub fn add_effect(&mut self, def: &EffectDef) {
        self.insert_effect(PresetEffect::new(def));
    }

    fn insert_effect(&mut self, effect: PresetEffect) {
        let index = self.selected_effect.map_or(self.effects().len(), |i| i + 1);
        let Some(preset) = self.preset_mut() else { return };
        preset.effects.insert(index, effect);
        self.selected_effect = Some(index);
    }

    /// `RemoveEffectCommand`: the next effect takes the selection.
    pub fn remove_effect(&mut self) {
        let Some(index) = self.selected_effect else { return };
        let Some(preset) = self.preset_mut() else { return };
        preset.effects.remove(index);
        let count = preset.effects.len();
        self.selected_effect = (count > 0).then(|| index.min(count - 1));
    }

    /// `DuplicateEffectCommand`: a copy after it, selected.
    pub fn duplicate_effect(&mut self) {
        if let Some(copy) = self.effect().cloned() {
            self.insert_effect(copy);
        }
    }

    /// `ClearEffectsCommand`.
    pub fn clear_effects(&mut self) {
        let Some(preset) = self.preset_mut() else { return };
        preset.effects.clear();
        self.selected_effect = None;
    }

    /// `MoveEffectUp` (-1) and `MoveEffectDown` (1): the effect moves and the list has no selection any more (see
    /// [`EffectsModel`]). At either end nothing happens and the selection stays.
    pub fn move_effect(&mut self, direction: i32) {
        let Some(old) = self.selected_effect else { return };
        let new = old as i32 + direction;
        let Some(preset) = self.preset_mut() else { return };
        if new < 0 || new >= preset.effects.len() as i32 {
            return;
        }
        preset.effects.swap(old, new as usize);
        self.selected_effect = None;
    }

    /// `ImportPreset`: a preset from a package, added at the end and selected. A preset without effects is ignored.
    pub fn import_preset(&mut self, preset: ImageEffectPreset) -> bool {
        if preset.effects.is_empty() {
            return false;
        }
        self.presets.push(preset);
        self.select_preset(self.presets.len() - 1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_core::image_effects::effect_def;

    fn named(name: &str) -> ImageEffectPreset {
        ImageEffectPreset { name: name.into(), ..Default::default() }
    }

    fn effect_types(model: &EffectsModel) -> Vec<&str> {
        model.effects().iter().map(|e| e.type_name()).collect()
    }

    #[test]
    fn an_empty_list_gets_one_preset_and_the_selection_is_clamped() {
        let model = EffectsModel::new(Vec::new(), 3);
        assert_eq!(model.presets.len(), 1);
        assert_eq!(model.selected_preset_index(), 0);
        let model = EffectsModel::new(vec![named("a"), named("b")], 9);
        assert_eq!(model.selected_preset_index(), 1);
        let model = EffectsModel::new(vec![named("a")], -4);
        assert_eq!(model.selected_preset_index(), 0);
    }

    #[test]
    fn a_selected_preset_selects_its_first_effect() {
        let model = EffectsModel::new(sharex_core::image_effects::default_presets(), 0);
        assert_eq!(model.selected_effect_index(), Some(0));
        assert_eq!(model.effect().map(|e| e.type_name()), Some("Canvas"));
    }

    #[test]
    fn effects_are_added_after_the_selection_and_selected() {
        let mut model = EffectsModel::new(vec![named("a")], 0);
        assert_eq!(model.selected_effect_index(), None);
        model.add_effect(effect_def("Blur").unwrap());
        model.add_effect(effect_def("Sepia").unwrap());
        model.select_effect(Some(0));
        model.add_effect(effect_def("Inverse").unwrap());
        assert_eq!(effect_types(&model), ["Blur", "Inverse", "Sepia"]);
        assert_eq!(model.selected_effect_index(), Some(1));
        model.duplicate_effect();
        assert_eq!(effect_types(&model), ["Blur", "Inverse", "Inverse", "Sepia"]);
        assert_eq!(model.selected_effect_index(), Some(2));
    }

    #[test]
    fn removing_and_moving_effects_keeps_a_sensible_selection() {
        let mut model = EffectsModel::new(vec![named("a")], 0);
        for t in ["Blur", "Sepia", "Inverse"] {
            model.add_effect(effect_def(t).unwrap());
        }
        model.move_effect(-1);
        assert_eq!(effect_types(&model), ["Blur", "Inverse", "Sepia"]);
        // The moved effect is no longer selected, as in the C# list.
        assert_eq!(model.selected_effect_index(), None);
        model.move_effect(-1);
        assert_eq!(effect_types(&model), ["Blur", "Inverse", "Sepia"]);
        model.select_effect(Some(1));
        model.move_effect(-1);
        assert_eq!(effect_types(&model), ["Inverse", "Blur", "Sepia"]);
        // At the top nothing moves and the selection stays.
        model.select_effect(Some(0));
        model.move_effect(-1);
        assert_eq!(model.selected_effect_index(), Some(0));
        model.select_effect(Some(2));
        model.remove_effect();
        assert_eq!(model.selected_effect_index(), Some(1));
        model.clear_effects();
        assert_eq!(model.selected_effect_index(), None);
        model.remove_effect();
        assert!(model.effects().is_empty());
    }

    #[test]
    fn presets_are_added_duplicated_moved_and_removed() {
        let mut model = EffectsModel::new(vec![named("a"), named("b")], 0);
        model.duplicate_preset();
        assert_eq!(model.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["a", "b", "a"]);
        assert_eq!(model.selected_preset_index(), 2);
        // At the start nothing moves and the selection stays.
        model.select_preset(0);
        model.move_preset(-1);
        assert_eq!(model.selected_preset(), Some(0));
        model.select_preset(2);
        model.move_preset(-1);
        assert_eq!(model.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["a", "a", "b"]);
        // The moved preset is no longer selected, as in the C# combo box: its commands do nothing.
        assert_eq!((model.selected_preset(), model.selected_preset_index(), model.selected_effect_index()), (None, 0, None));
        assert!(!model.has_preset() && model.effects().is_empty());
        let before = model.clone();
        model.move_preset(1);
        model.remove_preset();
        model.duplicate_preset();
        model.add_effect(effect_def("Blur").unwrap());
        model.clear_effects();
        assert_eq!(model, before);
        model.select_preset(1);
        model.remove_preset();
        assert_eq!(model.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(model.selected_preset_index(), 1);
        model.remove_preset();
        model.remove_preset();
        // Removing the last one leaves a new empty preset.
        assert_eq!(model.presets.len(), 1);
        assert!(model.preset().is_some_and(|p| p.name.is_empty()));
        model.new_preset();
        assert_eq!(model.selected_preset_index(), 1);
    }

    #[test]
    fn imports_need_effects() {
        let mut model = EffectsModel::new(vec![named("a")], 0);
        assert!(!model.import_preset(named("empty")));
        assert!(model.import_preset(sharex_core::image_effects::default_presets().remove(0)));
        assert_eq!(model.selected_preset_index(), 1);
    }

    #[test]
    fn unnamed_presets_show_a_placeholder() {
        assert_eq!(preset_display_name(&named("  ")), tr(s::ImageEffectsWindow_Unnamed_preset));
        assert_eq!(preset_display_name(&named("Frame")), "Frame");
    }
}
