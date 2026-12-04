//! The Settings form of the Destination settings window's Instances tab (issue #80, slice 2): one row per
//! field from [`crate::destination_form::form_fields`], in the legacy page builder's style
//! (`DestinationSettingsPageBuilder.EditorRow` / `CreateEditor`). The model decides which fields exist and
//! what an edit writes ([`crate::destination_form`]); this file only holds the controls.

use crate::destination_form::{
    FieldKind, FormField, RawInput, apply_form, form_fields, raw_input_of, secret_edited,
};
use crate::destination_ftp_view as ftp;
use crate::destination_s3_view as s3;
use gpui::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui::{
    App, AppContext, Context, Entity, FontWeight, ParentElement, SharedString, Styled,
    Subscription, Window, div, px,
};
use serde_json::Value;
use sharex_theme::Palette;
use sharex_ui::fields::{by_value, input, text_box_for};
use sharex_ui::form::check_box;
use sharex_ui::hsla;

/// The control behind one row.
pub(crate) enum RowControl {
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
    /// Set when the form is the Amazon S3 page: the defaults seeded into members the stored settings lack.
    s3_seeded: Option<Vec<(String, Value)>>,
    /// Set when the form is the FTP page: the form is built over the instance's one account, and this holds what the
    /// Apply path needs to put the edited account back.
    ftp: Option<FtpPage>,
    _subs: Vec<Subscription>,
}

/// What the FTP page keeps of the stored settings.
struct FtpPage {
    /// The defaults seeded into account members the stored account lacks.
    seeded: Vec<(String, Value)>,
    /// The stored settings (`FTPAccountList` of one, and anything beside it); the form edits the account inside.
    outer: Value,
}

impl SettingsForm {
    /// Builds the controls for `settings` of an instance of `uploader`. A sealed credential shows as its marker text
    /// in a masked box. An Amazon S3 instance gets the S3 page's layout over the same fields.
    pub(crate) fn build<V: 'static>(
        settings: &Value,
        uploader: &str,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let mut base = settings.clone();
        let mut s3_seeded = None;
        let mut order: Vec<&str> = Vec::new();
        let mut ftp_page = None;
        if ftp::is_ftp(uploader)
            && let Some((flat, added)) = ftp::flatten(settings)
        {
            let keys = ftp::page_keys();
            if ftp::layout_supported(&form_fields(&flat, &keys).0) {
                base = flat;
                ftp_page = Some(FtpPage { seeded: added, outer: settings.clone() });
                order = keys;
            }
        }
        if s3::is_s3(uploader) {
            let (seeded, added) = s3::seed(settings);
            let keys = s3::page_keys();
            if s3::layout_supported(&form_fields(&seeded, &keys).0) {
                base = seeded;
                s3_seeded = Some(added);
                order = keys;
            }
        }
        let (fields, unsupported) = form_fields(&base, &order);
        let controls: Vec<RowControl> = fields
            .iter()
            .map(|field| match raw_input_of(field) {
                RawInput::Bool(on) => RowControl::Check(on),
                RawInput::Lines(text) => RowControl::Lines(
                    cx.new(|cx| sharex_ui::scroll_bar::text_area(TextareaState::new(window, cx).default_value(text))),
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
        // The S3 page's Multipart Concurrency box is a `NumericUpDown`; its other boxes are `TextBox`es.
        if s3_seeded.is_some() {
            for (field, control) in fields.iter().zip(&controls) {
                if let (true, RowControl::Text(state)) = (field.key == "MultipartConcurrency", control) {
                    sharex_ui::text_undo::number_box(state, cx);
                }
            }
        }
        // The S3 and FTP pages' URL previews and enable rules read the boxes, so typing redraws the window.
        let mut subs = Vec::new();
        if s3_seeded.is_some() || ftp_page.is_some() {
            for control in &controls {
                if let RowControl::Text(state) = control {
                    subs.push(cx.subscribe(state, |_: &mut V, _, e: &InputEvent, cx| {
                        if matches!(e, InputEvent::Change) {
                            cx.notify();
                        }
                    }));
                }
            }
        }
        Self {
            base,
            fields,
            controls,
            unsupported,
            s3_seeded,
            ftp: ftp_page,
            _subs: subs,
        }
    }

    /// Whether the form is drawn as the Amazon S3 page.
    pub(crate) fn is_s3_page(&self) -> bool {
        self.s3_seeded.is_some()
    }

    /// Whether the form is drawn as the FTP page.
    pub(crate) fn is_ftp_page(&self) -> bool {
        self.ftp.is_some()
    }

    pub(crate) fn index_of(&self, key: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.key == key)
    }

    pub(crate) fn field_at(&self, index: usize) -> Option<&FormField> {
        self.fields.get(index)
    }

    pub(crate) fn control_at(&self, index: usize) -> &RowControl {
        &self.controls[index]
    }

    pub(crate) fn field_keys(&self) -> impl Iterator<Item = &str> {
        self.fields.iter().map(|f| f.key.as_str())
    }

    pub(crate) fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// What the controls hold now, parallel to the fields.
    pub(crate) fn raw_inputs(&self, cx: &App) -> Vec<RawInput> {
        let mut raw: Vec<RawInput> = self
            .controls
            .iter()
            .map(|c| match c {
                RowControl::Text(s) => RawInput::Text(s.read(cx).value().to_string()),
                RowControl::Lines(s) => RawInput::Lines(s.read(cx).value().to_string()),
                RowControl::Check(on) => RawInput::Bool(*on),
            })
            .collect();
        if self.s3_seeded.is_some() {
            s3::normalize_raw(&self.fields, &mut raw);
        }
        raw
    }

    /// The settings object with the form's edits applied; the value the Apply path stores.
    pub(crate) fn edited_settings(&self, cx: &App) -> Result<Value, String> {
        let mut settings = apply_form(&self.base, &self.fields, &self.raw_inputs(cx))?;
        if let Some(added) = &self.s3_seeded {
            s3::strip_seeded(&mut settings, added);
        }
        if let Some(page) = &self.ftp {
            s3::strip_seeded(&mut settings, &page.seeded);
            return Ok(ftp::wrap(&page.outer, settings));
        }
        Ok(settings)
    }

    /// A hash of what the controls hold now (in memory only), to tell whether anything was edited since it was taken.
    pub(crate) fn edit_stamp(&self, cx: &App) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for input in self.raw_inputs(cx) {
            match input {
                RawInput::Text(t) => (0u8, t).hash(&mut h),
                RawInput::Lines(t) => (1u8, t).hash(&mut h),
                RawInput::Bool(b) => (2u8, b).hash(&mut h),
            }
        }
        h.finish()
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
                RowControl::Check(on) => div().flex().child(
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
                    text_box_for(&gpui::Focusable::focus_handle(state, cx), true, p)
                        .min_h(px(32.0))
                        .h(px(32.0))
                        .px(px(8.0))
                        .flex_1()
                        // Named after the row's label (D034).
                        .child(div().flex_1().child(sharex_ui::text_menu::input(sharex_ui::a11y::text_input(input(state), field.label.clone()), state))),
                ),
                RowControl::Lines(state) => labeled(
                    &field.label,
                    p,
                    text_box_for(&gpui::Focusable::focus_handle(state, cx), true, p)
                        .flex_1()
                        .min_h(px(72.0))
                        .p(px(6.0))
                        .items_start()
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .child(sharex_ui::text_menu::textarea(Textarea::new(state).appearance(false).aria_label(field.label.clone()), state)),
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
