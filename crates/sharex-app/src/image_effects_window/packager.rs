//! The Package preset window (`ImageEffectPackagerWindow`): the assets folder and the `.sxie` file for a preset, then
//! Create package (`ImageEffectPackager.Package`).

use crate::image_resizer_window::{row_label, section_heading, tool_panel};
use gpui::component::input::InputState;
use gpui::{
    div, prelude::FluentBuilder, px, relative, size, App, AppContext, Bounds, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use sharex_core::image_effects::ImageEffectPreset;
use sharex_l10n::{image_effects as s, tr};
use sharex_ui::{dialog, fields, hsla, Theme};
use std::path::{Path, PathBuf};

/// Opens the window for `preset` (`PackagePresetAsync`): the assets folder and package file start as
/// `<effects folder>/<name>` and `<effects folder>/<name>.sxie`.
pub fn show(preset: &ImageEffectPreset, effects_folder: PathBuf, cx: &mut App) {
    let json = sharex_image_effects::package::package_json(preset);
    let name = preset.name.clone();
    // Width 680, SizeToContent height, not resizable.
    let bounds = Bounds::centered(None, size(px(680.0), px(330.0)), cx);
    let title = SharedString::from(tr(s::ImageEffectPackagerWindow_Title));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| PackagerWindow::new(json, &name, effects_folder, window, cx))
    });
    if let Err(e) = opened {
        log::error!("opening the Package preset window failed: {e:#}");
    }
}

/// What Create package found wrong, or that it worked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageCheck {
    AssetsOutsideEffectsFolder,
    NoPackagePath,
    AlreadyExists,
    Ok,
}

/// `OnPackageClick`'s checks: the assets folder (if any) must be inside the effects folder, the package needs a path,
/// and an existing file needs Overwrite existing.
pub fn check(assets: &str, output: &str, effects_folder: &Path, overwrite: bool) -> PackageCheck {
    let folder = effects_folder.to_string_lossy();
    let prefix = format!("{}{}", folder.trim_end_matches(['/', '\\']), std::path::MAIN_SEPARATOR);
    if !assets.is_empty() && !assets.to_lowercase().starts_with(&prefix.to_lowercase()) {
        return PackageCheck::AssetsOutsideEffectsFolder;
    }
    if output.trim().is_empty() {
        return PackageCheck::NoPackagePath;
    }
    if Path::new(output).exists() && !overwrite {
        return PackageCheck::AlreadyExists;
    }
    PackageCheck::Ok
}

pub struct PackagerWindow {
    json: String,
    effects_folder: PathBuf,
    assets: Entity<InputState>,
    package: Entity<InputState>,
    overwrite: bool,
    status: String,
    focus: FocusHandle,
}

impl PackagerWindow {
    fn new(json: String, name: &str, effects_folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let assets_text = effects_folder.join(name).to_string_lossy().into_owned();
        let package_text = effects_folder.join(format!("{name}.sxie")).to_string_lossy().into_owned();
        Self {
            json,
            effects_folder,
            assets: cx.new(|cx| InputState::new(window, cx).default_value(assets_text)),
            package: cx.new(|cx| InputState::new(window, cx).default_value(package_text)),
            overwrite: false,
            status: String::new(),
            focus: cx.focus_handle(),
        }
    }

    fn browse_assets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr(s::ImageEffectPackagerWindow_Select_assets_folder).into()),
        });
        let state = self.assets.clone();
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = cx.update(|window, cx| state.update(cx, |s, cx| s.set_value(path.to_string_lossy().into_owned(), window, cx)));
            }
        })
        .detach();
    }

    fn browse_package(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = PathBuf::from(self.package.read(cx).value().to_string());
        let start = current.parent().map(Path::to_path_buf).unwrap_or_else(|| self.effects_folder.clone());
        let name = current.file_name().map(|n| n.to_string_lossy().into_owned());
        let receiver = cx.prompt_for_new_path(&start, name.as_deref());
        let state = self.package.clone();
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(mut path))) = receiver.await {
                // `DefaultExtension = "sxie"`.
                if path.extension().is_none() {
                    path.set_extension("sxie");
                }
                let _ = cx.update(|window, cx| state.update(cx, |s, cx| s.set_value(path.to_string_lossy().into_owned(), window, cx)));
            }
        })
        .detach();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let assets = self.assets.read(cx).value().trim().to_string();
        let output = self.package.read(cx).value().trim().to_string();
        self.status = match check(&assets, &output, &self.effects_folder, self.overwrite) {
            PackageCheck::AssetsOutsideEffectsFolder => tr(s::ImageEffectPackagerWindow_Assets_must_be_inside).to_string(),
            PackageCheck::NoPackagePath => tr(s::ImageEffectPackagerWindow_Choose_package_path).to_string(),
            PackageCheck::AlreadyExists => tr(s::ImageEffectPackagerWindow_Already_exists).to_string(),
            PackageCheck::Ok => {
                let assets_path = (!assets.is_empty()).then(|| PathBuf::from(&assets));
                match sharex_image_effects::package::package(Path::new(&output), &self.json, assets_path.as_deref()) {
                    Ok(()) => {
                        sharex_core::shell::show_in_explorer(Path::new(&output));
                        tr(s::ImageEffectPackagerWindow_Created_successfully).to_string()
                    }
                    Err(e) => e.to_string(),
                }
            }
        };
        cx.notify();
    }
}

impl Render for PackagerWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let row = |label: &'static str, state: &Entity<InputState>, id: &'static str, browse: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(row_label(label, &p).w(px(110.0)).flex_none())
                .child(fields::text_box(&p).flex_1().min_w_0().child(sharex_ui::text_menu::input(sharex_ui::a11y::text_input(fields::input(state), label), state)))
                .child(
                    sharex_ui::a11y::name(dialog::button(id, &p), tr(s::ImageEffectPackagerWindow_Browse))
                        .child(tr(s::ImageEffectPackagerWindow_Browse))
                        .on_click(cx.listener(move |this, _, window, cx| browse(this, window, cx))),
                )
        };
        let overwrite = self.overwrite;
        let overwrite_label = tr(s::ImageEffectPackagerWindow_Overwrite_existing);
        div()
            .id("effects-packager")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(relative(theme.line_height))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
                // The Close button is `IsCancel`.
                if e.keystroke.key == "escape" {
                    window.remove_window();
                    cx.stop_propagation();
                }
            }))
            .child(
                tool_panel(&p)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(section_heading(tr(s::ImageEffectPackagerWindow_Package_preset), &p))
                    .child(row(tr(s::ImageEffectPackagerWindow_Assets_folder), &self.assets, "effects-packager-assets", Self::browse_assets, cx))
                    .child(row(tr(s::ImageEffectPackagerWindow_Package_file), &self.package, "effects-packager-file", Self::browse_package, cx))
                    .child(
                        div()
                            .min_h(px(30.0))
                            .flex()
                            .items_center()
                            .child(div().flex_1().font_weight(FontWeight::NORMAL).child(overwrite_label))
                            .child(
                                sharex_ui::a11y::switch(div().id("effects-packager-overwrite"), overwrite_label, overwrite)
                                    .cursor_pointer()
                                    .child(sharex_ui::form::switch_pill(overwrite, &p))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.overwrite = !this.overwrite;
                                        cx.notify();
                                    }))
                                    .map(|d| sharex_ui::focus::tab_stop(d, true, &p)),
                            ),
                    ),
            )
            .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.task_cancel_border)).child(self.status.clone()))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        sharex_ui::a11y::name(dialog::button("effects-packager-open", &p), tr(s::ImageEffectPackagerWindow_Open_effects_folder))
                            .child(tr(s::ImageEffectPackagerWindow_Open_effects_folder))
                            .on_click(cx.listener(|this, _, _, _| sharex_core::shell::open_path(&this.effects_folder))),
                    )
                    .child(div().flex_1())
                    .child(
                        sharex_ui::a11y::name(dialog::button("effects-packager-create", &p), tr(s::ImageEffectPackagerWindow_Create_package))
                            .child(tr(s::ImageEffectPackagerWindow_Create_package))
                            .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                    )
                    .child(
                        sharex_ui::a11y::name(dialog::button("effects-packager-close", &p), tr(s::ImageEffectPackagerWindow_Close))
                            .child(tr(s::ImageEffectPackagerWindow_Close))
                            .on_click(cx.listener(|_, _, window, _| window.remove_window())),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_package_checks_its_paths_first() {
        let dir = std::env::temp_dir().join(format!("sharex-packager-{}", std::process::id()));
        let effects = dir.join("ImageEffects");
        std::fs::create_dir_all(&effects).unwrap();
        let inside = effects.join("Frame").to_string_lossy().into_owned();
        let out = effects.join("Frame.sxie").to_string_lossy().into_owned();
        assert_eq!(check(&dir.join("Other").to_string_lossy(), &out, &effects, false), PackageCheck::AssetsOutsideEffectsFolder);
        // The effects folder itself is not inside it.
        assert_eq!(check(&effects.to_string_lossy(), &out, &effects, false), PackageCheck::AssetsOutsideEffectsFolder);
        assert_eq!(check(&inside, "  ", &effects, false), PackageCheck::NoPackagePath);
        assert_eq!(check("", &out, &effects, false), PackageCheck::Ok);
        std::fs::write(&out, b"x").unwrap();
        assert_eq!(check(&inside, &out, &effects, false), PackageCheck::AlreadyExists);
        assert_eq!(check(&inside, &out, &effects, true), PackageCheck::Ok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
