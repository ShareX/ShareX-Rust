//! The Settings form of the Destination settings window's Instances tab (issue #80, slice 2): one row per
//! field from [`crate::destination_form::form_fields`], in the legacy page builder's style
//! (`DestinationSettingsPageBuilder.EditorRow` / `CreateEditor`). The model decides which fields exist and
//! what an edit writes ([`crate::destination_form`]); this file only holds the controls.

use crate::destination_form::{
    FieldKind, FormField, RawInput, apply_form, form_fields, raw_input_of, secret_edited,
};
use gpui::component::input::{InputState, Textarea, TextareaState};
use gpui::{
    App, AppContext, Context, Entity, FontWeight, ParentElement, SharedString, Styled, Window, div,
    px,
};
use serde_json::Value;
use sharex_theme::Palette;
use sharex_ui::fields::{by_value, input, text_box};
use sharex_ui::form::check_box;
use sharex_ui::hsla;

/// The control behind one row.
enum RowControl {
    /// A text, password or number box.
    Text(Entity<InputState>),
    /// A multi-line list editor, one item per line.
    Lines(Entity<TextareaState>),
    /// A check box and its current state.
    Check(bool),
}

/// The form for one instance's settings: the settings value it was built from, the fields and one control each.
pub(crate) struct SettingsForm {
    base: Value,
    fields: Vec<FormField>,
    controls: Vec<RowControl>,
    unsupported: Vec<String>,
}

impl SettingsForm {
    /// Builds the controls for `settings`. A sealed credential shows as its marker text in a masked box.
    pub(crate) fn build<V: 'static>(
        settings: &Value,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let (fields, unsupported) = form_fields(settings, &[]);
        let controls = fields
            .iter()
            .map(|field| match raw_input_of(field) {
                RawInput::Bool(on) => RowControl::Check(on),
                RawInput::Lines(text) => RowControl::Lines(
                    cx.new(|cx| TextareaState::new(window, cx).default_value(text)),
                ),
                RawInput::Text(text) => {
                    let masked = field.kind == FieldKind::Secret;
                    RowControl::Text(cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(text)
                            .masked(masked)
                    }))
                }
            })
            .collect();
        Self {
            base: settings.clone(),
            fields,
            controls,
            unsupported,
        }
    }

    /// What the controls hold now, parallel to the fields.
    pub(crate) fn raw_inputs(&self, cx: &App) -> Vec<RawInput> {
        self.controls
            .iter()
            .map(|c| match c {
                RowControl::Text(s) => RawInput::Text(s.read(cx).value().to_string()),
                RowControl::Lines(s) => RawInput::Lines(s.read(cx).value().to_string()),
                RowControl::Check(on) => RawInput::Bool(*on),
            })
            .collect()
    }

    /// The settings object with the form's edits applied; the value the Apply path stores.
    pub(crate) fn edited_settings(&self, cx: &App) -> Result<Value, String> {
        apply_form(&self.base, &self.fields, &self.raw_inputs(cx))
    }

    /// Whether a credential was typed into a secret box and not applied yet.
    pub(crate) fn has_unapplied_secret(&self, cx: &App) -> bool {
        secret_edited(&self.fields, &self.raw_inputs(cx))
    }

    pub(crate) fn set_check(&mut self, index: usize, on: bool) {
        if let Some(RowControl::Check(state)) = self.controls.get_mut(index) {
            *state = on;
        }
    }

    /// The card body: one row per field (label column 190px like the settings pages, control beside it),
    /// then a note naming the members only the JSON view can edit.
    pub(crate) fn render<V: 'static>(
        &self,
        p: &Palette,
        id_prefix: &str,
        cx: &mut Context<V>,
        on_check: fn(&mut V, usize, bool, &mut Context<V>),
    ) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.0));
        if self.fields.is_empty() {
            body = body.child(note(
                "This destination has no simple settings to show here.",
                p,
            ));
        }
        for (index, (field, control)) in self.fields.iter().zip(&self.controls).enumerate() {
            let row = match control {
                RowControl::Check(on) => div().child(
                    check_box(
                        SharedString::from(format!("{id_prefix}-check-{index}")),
                        field.label.clone(),
                        *on,
                        true,
                        p,
                        by_value(cx, move |this: &mut V, v: bool, _, cx| {
                            on_check(this, index, v, cx)
                        }),
                    )
                    .font_weight(FontWeight::NORMAL),
                ),
                RowControl::Text(state) => labeled(
                    &field.label,
                    p,
                    text_box(p)
                        .min_h(px(32.0))
                        .h(px(32.0))
                        .px(px(8.0))
                        .flex_1()
                        .child(div().flex_1().child(input(state))),
                ),
                RowControl::Lines(state) => labeled(
                    &field.label,
                    p,
                    text_box(p)
                        .flex_1()
                        .min_h(px(72.0))
                        .p(px(6.0))
                        .items_start()
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .child(Textarea::new(state).appearance(false)),
                        ),
                ),
            };
            body = body.child(row);
        }
        if !self.unsupported.is_empty() {
            body = body.child(note(
                format!(
                    "Not shown here, edit as JSON: {}",
                    self.unsupported.join(", ")
                ),
                p,
            ));
        }
        body
    }
}

fn labeled(label: &str, p: &Palette, control: gpui::Div) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(190.0))
                .flex_none()
                .font_weight(FontWeight::NORMAL)
                .text_color(hsla(p.text))
                .child(SharedString::from(label.to_string())),
        )
        .child(control)
}

fn note(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div()
        .text_size(px(12.0))
        .text_color(hsla(p.text_secondary))
        .child(text.into())
}
