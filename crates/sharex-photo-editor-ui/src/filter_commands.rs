//! The Filter menu (`EditorCommands.Filter.cs`): a filter run on the active pixel layer with its parameter dialog and
//! live preview, or added to a smart object as a smart filter; Last Filter; Convert for Smart Filters.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Context, Window};
use sharex_l10n::{photo_editor as s, tr};
use sharex_photo_editor::imaging::filters::{self, FilterContext, FilterDefinition, FilterValues};
use sharex_photo_editor::imaging::smart_filters;
use sharex_photo_editor::layer::LayerContent;

use crate::form::FormView;
use crate::window::PhotoEditorWindow;

/// The filter a Filter menu command runs (`filter.{Category}.{Name}`).
pub(crate) fn filter_for_id(id: &str) -> Option<&'static FilterDefinition> {
    let rest = id.strip_prefix("filter.")?;
    filters::all().iter().find(|f| rest.len() == f.category.len() + 1 + f.name.len() && rest.starts_with(f.category) && rest[f.category.len()..].strip_prefix('.') == Some(f.name))
}

/// What Last Filter runs again (`RepeatLastFilter`): the filter and the values it ran with.
#[derive(Clone)]
pub(crate) enum LastFilter {
    Filter(&'static FilterDefinition, FilterValues),
}

/// A value of `values` by key (`values[key]`), 0 when it has none.
pub(crate) fn value(values: &FilterValues, key: &str) -> f32 {
    values.iter().find(|(k, _)| k == key).map_or(0.0, |(_, v)| *v)
}

/// Sets `values[key]`, keeping the key's place, or adding it at the end.
pub(crate) fn set_value(values: &mut FilterValues, key: &str, v: f32) {
    match values.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = v,
        None => values.push((key.to_string(), v)),
    }
}

/// `Environment.TickCount`: the filter's random seed, milliseconds wrapped into an `i32`.
fn tick_count() -> i32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64 as i32)
}

/// The preview's filter: the definition run with a copy of the values (`Make()`).
fn make(filter: &'static FilterDefinition, values: &FilterValues, context: FilterContext) -> crate::preview_session::Filter {
    let snapshot = values.clone();
    Arc::new(move |input: &tiny_skia::Pixmap| filter.apply(input, &snapshot, &context))
}

/// The number format of a parameter's box: one decimal for steps under 1 (`p.Step < 1 ? "0.0" : "0"`).
fn number_format(step: f32) -> &'static str {
    if step < 1.0 { "0.0" } else { "0" }
}

impl PhotoEditorWindow {
    /// `RunFilterAsync`: `preset` runs it again with those values and no dialog (Last Filter).
    pub(crate) fn run_filter(&mut self, filter: &'static FilterDefinition, preset: Option<FilterValues>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = window.window_handle().downcast::<PhotoEditorWindow>() else { return };
        let Some(i) = self.active else { return };
        let doc_id = self.docs[i].id;
        // `FilterTarget`: the active smart object, else the active layer if its pixels can be edited.
        let doc = &self.docs[i].doc;
        let smart = doc.active().filter(|l| matches!(l.content, LayerContent::SmartObject(_))).map(|l| l.id());
        let raster = match smart {
            Some(_) => None,
            None => match crate::doc_commands::editable_raster(doc, tr(s::EditorCommands_ActionRunFilter)) {
                Ok(layer) => Some(layer),
                Err(message) => return self.show_message(message, window, cx),
            },
        };
        let has_preset = preset.is_some();
        let values = Rc::new(RefCell::new(preset.unwrap_or_else(|| filter.defaults())));
        let context = FilterContext { foreground: self.foreground, background: self.background, seed: tick_count() };
        let name = filter.display_name().to_string();
        if !has_preset && !filter.parameters.is_empty() {
            // `new PreviewSession(w, raster, 96)` on a pixel layer; a smart object's dialog has no preview.
            if let Some(layer) = raster
                && !self.begin_preview(layer, 96)
            {
                return;
            }
            let session = raster.is_some();
            let preview_on = Rc::new(Cell::new(true));
            // `session?.Preview(Make())`, after the event: the dialog's form may be the one handling it.
            let preview: Rc<dyn Fn(&mut App)> = {
                let values = values.clone();
                Rc::new(move |cx| {
                    if !session {
                        return;
                    }
                    let filter = make(filter, &values.borrow(), context);
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, move |v, window, cx| v.preview(filter, window, cx));
                    });
                })
            };
            let (for_form, for_preview, for_on) = (values.clone(), preview.clone(), preview_on.clone());
            let for_close = values.clone();
            crate::dialogs::show(
                handle.into(),
                name.clone(),
                move |window, cx| {
                    FormView::build(window, cx, move |form, window, cx| {
                        for p in filter.parameters {
                            let label = format!("{}:", p.label());
                            let row = match p.options {
                                Some(options) => {
                                    let items = options.iter().map(|k| tr(*k).into()).collect();
                                    let chosen = Rc::new(Cell::new(value(&for_form.borrow(), p.key).max(0.0) as usize));
                                    let row = form.combo(label, items, chosen.clone());
                                    let (values, preview) = (for_form.clone(), for_preview.clone());
                                    form.on_change(row, move |_, _, cx| {
                                        set_value(&mut values.borrow_mut(), p.key, chosen.get() as f32);
                                        preview(cx);
                                    });
                                    row
                                }
                                None => {
                                    let cell = Rc::new(Cell::new(value(&for_form.borrow(), p.key) as f64));
                                    let row = form.slider_decimal(label, p.minimum as f64, p.maximum as f64, cell.clone(), p.step as f64, number_format(p.step), window, cx);
                                    let (values, preview) = (for_form.clone(), for_preview.clone());
                                    form.on_change(row, move |_, _, cx| {
                                        set_value(&mut values.borrow_mut(), p.key, cell.get() as f32);
                                        preview(cx);
                                    });
                                    row
                                }
                            };
                            let _ = row;
                        }
                        // `AddFull(form, preview)`: the Preview check in the form.
                        let row = form.check(tr(s::EditorCommands_Preview), for_on.clone());
                        let (on, preview) = (for_on.clone(), for_preview.clone());
                        form.on_change(row, move |_, _, cx| {
                            let enabled = on.get();
                            let _ = handle.update(cx, |v, _, _| {
                                if let Some(session) = v.preview_session.as_mut() {
                                    session.preview_enabled = enabled;
                                }
                            });
                            preview(cx);
                        });
                    })
                    .into()
                },
                480.0,
                None,
                move |ok, cx| {
                    let _ = handle.update(cx, |v, window, cx| {
                        if !ok {
                            if session {
                                v.cancel_preview(cx);
                            }
                            return;
                        }
                        let values = for_close.borrow().clone();
                        if session {
                            v.commit_preview(make(filter, &values, context), name, window, cx);
                        } else if let Some(layer) = smart {
                            v.add_smart_filter(doc_id, layer, filter, &values, context, cx);
                        }
                        v.last_filter = Some(LastFilter::Filter(filter, values));
                    });
                },
                cx,
            );
            // `session?.Preview(Make())`.
            preview(cx);
            return;
        }
        let values = values.borrow().clone();
        if let Some(layer) = smart {
            self.add_smart_filter(doc_id, layer, filter, &values, context, cx);
        } else if let Some(layer) = raster {
            // `new PreviewSession(w, raster, 96).CommitAsync(Make(), name)`.
            if !self.begin_preview(layer, 96) {
                return;
            }
            self.commit_preview(make(filter, &values, context), name, window, cx);
        }
        self.last_filter = Some(LastFilter::Filter(filter, values));
    }

    /// `AddSmartFilter`: the filter on smart object `layer` of document `doc_id`, recorded there.
    fn add_smart_filter(&mut self, doc_id: u64, layer: sharex_photo_editor::layer::LayerId, filter: &'static FilterDefinition, values: &FilterValues, context: FilterContext, cx: &mut Context<Self>) {
        let Some(entry) = self.docs.iter_mut().find(|e| e.id == doc_id) else { return };
        let doc = &mut entry.doc;
        let Some(LayerContent::SmartObject(smart)) = doc.find_layer_mut(layer).map(|l| &mut l.content) else { return };
        let smart_filter = smart_filters::create_filter(filter, values, &context, smart.filters.len());
        let history = tr(s::EditorCommands_SmartFilterHistory).replacen("{0}", &smart_filter.name, 1);
        smart.filters.push(smart_filter);
        doc.notify_structure_changed();
        doc.invalidate(None);
        doc.commit(&history);
        cx.notify();
    }

    /// Filter > Last Filter (`RepeatLastFilter`).
    pub(crate) fn repeat_last_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.last_filter.clone() {
            Some(LastFilter::Filter(filter, values)) => self.run_filter(filter, Some(values), window, cx),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filter_has_a_command_and_values_keep_their_place() {
        for f in filters::all() {
            let id = format!("filter.{}.{}", f.category, f.name);
            assert_eq!(filter_for_id(&id).map(|d| d.id()), Some(f.id()), "{id}");
        }
        assert!(filter_for_id("filter.last").is_none());
        assert!(filter_for_id("filter.convertSmart").is_none());
        let mut values: FilterValues = vec![("radius".into(), 2.0), ("amount".into(), 50.0)];
        set_value(&mut values, "radius", 4.5);
        set_value(&mut values, "seed", 1.0);
        assert_eq!(values, vec![("radius".to_string(), 4.5), ("amount".to_string(), 50.0), ("seed".to_string(), 1.0)]);
        assert_eq!(value(&values, "amount"), 50.0);
        assert_eq!(value(&values, "missing"), 0.0);
        assert_eq!((number_format(0.1), number_format(1.0)), ("0.0", "0"));
    }
}
