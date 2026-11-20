//! The Task settings window (`TaskSettingsWindow`, pages from `TaskSettingsPageBuilder`), for the default task
//! settings or a hotkey's own. A hotkey's sections show the default values, disabled, until "Override" is checked.

use crate::state::AppState;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    div, prelude::FluentBuilder, px, App, AppContext, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use serde_json::Value;
use sharex_core::settings::{TaskRouteOverride, TaskSettings, UploaderFilter};
use sharex_core::*;
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr, Key};
use sharex_ui::controls::disabled_foreground;
use sharex_ui::flyout::{FlyoutEntry, Toggle};
use sharex_ui::form::{compact_button, text_box_frame};
use sharex_ui::settings::{Card, Page, Row};
use sharex_ui::{accent_gradient, hsla, Theme};
use sharex_uploaders::UploaderService;
use std::rc::Rc;

/// Which task settings the window edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Default,
    Hotkey(usize),
}

impl Target {
    fn raw(self, cx: &App) -> TaskSettings {
        let state = AppState::get(cx);
        match self {
            Target::Default => state.config.default_task_settings.clone(),
            Target::Hotkey(i) => state.hotkeys.hotkeys.get(i).map(|h| h.task_settings.clone()).unwrap_or_default(),
        }
    }

    /// The values shown: a hotkey's own sections, the defaults for the others.
    fn shown(self, cx: &App) -> TaskSettings {
        match self {
            Target::Default => self.raw(cx),
            Target::Hotkey(_) => AppState::get(cx).resolve(&self.raw(cx)),
        }
    }

    fn get(self, path: &str, cx: &App) -> Value {
        self.shown(cx).get_path(path)
    }

    fn update(self, cx: &mut App, f: impl FnOnce(&mut TaskSettings, &TaskSettings)) {
        let state = AppState::get_mut(cx);
        let defaults = state.config.default_task_settings.clone();
        match self {
            Target::Default => f(&mut state.config.default_task_settings, &defaults),
            Target::Hotkey(i) => {
                if let Some(h) = state.hotkeys.hotkeys.get_mut(i) {
                    f(&mut h.task_settings, &defaults)
                }
            }
        }
    }

    fn set(self, path: &'static str, value: Value, cx: &mut App) {
        self.update(cx, |t, defaults| {
            t.ensure_section(path, defaults);
            t.set_path(path, value);
        });
    }

    /// Whether a hotkey overrides a section (`UseDefault*` false); always true for the defaults.
    fn overrides(self, use_default_flag: &'static str, cx: &App) -> bool {
        self == Target::Default || !self.raw(cx).get_path(use_default_flag).as_bool().unwrap_or(true)
    }
}

fn s(key: Key) -> SharedString {
    tr(key).into()
}

struct Pages {
    t: Target,
}

impl Pages {
    fn check(&self, label: Key, path: &'static str, section: Option<&'static str>) -> Row {
        let t = self.t;
        let row = Row::check(tr(label), move |cx| t.get(path, cx).as_bool().unwrap_or(false), move |v, cx| t.set(path, Value::Bool(v), cx));
        match section {
            Some(flag) => row.enabled_when(move |cx| t.overrides(flag, cx)),
            None => row,
        }
    }

    fn number(&self, label: Key, path: &'static str, min: f64, max: f64) -> Row {
        let t = self.t;
        Row::number(tr(label), min, max, move |cx| t.get(path, cx).as_f64().unwrap_or(0.0), move |v, cx| {
            let value = if v.fract() == 0.0 { Value::from(v as i64) } else { Value::from(v) };
            t.set(path, value, cx)
        })
    }

    /// One half of a `"w, h"` size value.
    fn size_number(&self, label: Key, path: &'static str, width: bool, min: f64, max: f64) -> Row {
        let t = self.t;
        let part = move |cx: &App| -> (i64, i64) {
            let s = t.get(path, cx).as_str().unwrap_or_default().to_string();
            let mut it = s.split(',').map(|p| p.trim().parse::<i64>().unwrap_or(0));
            (it.next().unwrap_or(0), it.next().unwrap_or(0))
        };
        Row::number(tr(label), min, max, move |cx| { let (w, h) = part(cx); (if width { w } else { h }) as f64 }, move |v, cx| {
            let (w, h) = part(cx);
            let (w, h) = if width { (v as i64, h) } else { (w, v as i64) };
            t.set(path, Value::String(format!("{w}, {h}")), cx)
        })
    }

    fn text(&self, label: Key, path: &'static str) -> Row {
        let t = self.t;
        Row::text(tr(label), move |cx| t.get(path, cx).as_str().unwrap_or_default().to_string(), move |v, cx| t.set(path, Value::String(v), cx))
    }

    /// A combo box over an enum stored by name.
    fn combo(&self, label: Key, path: &'static str, type_name: &'static str, names: &'static [&'static str], section: Option<&'static str>) -> Row {
        let t = self.t;
        let options = names.iter().map(|n| SharedString::from(text::enum_description(type_name, n))).collect();
        let row = Row::combo(
            tr(label),
            options,
            move |cx| {
                let v = t.get(path, cx);
                v.as_str().and_then(|s| names.iter().position(|n| *n == s)).or_else(|| v.as_u64().map(|i| i as usize)).unwrap_or(0)
            },
            move |i, cx| t.set(path, Value::String(names[i].to_string()), cx),
        );
        match section {
            Some(flag) => row.enabled_when(move |cx| t.overrides(flag, cx)),
            None => row,
        }
    }

    /// The "Override ... settings" check box of a hotkey section (`OverrideCard`).
    fn override_card(&self, label: Key, use_default_flag: &'static str) -> Option<Card> {
        let t = self.t;
        (t != Target::Default).then(|| {
            Card::untitled(vec![Row::check(
                tr(label),
                move |cx| t.overrides(use_default_flag, cx),
                move |v, cx| {
                    t.update(cx, |task, defaults| {
                        task.set_path(use_default_flag, Value::Bool(!v));
                        if v {
                            // Starts from the default values (`SetDefaultSettings`).
                            let section = match use_default_flag {
                                "UseDefaultGeneralSettings" => "GeneralSettings",
                                "UseDefaultImageSettings" => "ImageSettings",
                                "UseDefaultCaptureSettings" => "CaptureSettings",
                                "UseDefaultUploadSettings" => "UploadSettings",
                                "UseDefaultToolsSettings" => "ToolsSettings",
                                "UseDefaultAdvancedSettings" => "AdvancedSettings",
                                "UseDefaultActions" => "ExternalPrograms",
                                _ => "",
                            };
                            task.ensure_section(section, defaults);
                        }
                    })
                },
            )])
        })
    }

    fn task_page(&self) -> Page {
        let t = self.t;
        let mut cards = Vec::new();
        if t != Target::Default {
            cards.push(Card::new(
                s(m::TaskSettingsWindow_Task),
                vec![
                    Row::menu(
                        Some(s(m::TaskSettingsWindow_TaskLabel)),
                        move |cx| crate::menus::job_icon(t.raw(cx).job),
                        move |cx| text::hotkey_type_description(t.raw(cx).job).into(),
                        250.0,
                        move |cx| {
                            let current = t.raw(cx).job;
                            HotkeyType::ALL
                                .iter()
                                .map(|job| {
                                    let job = *job;
                                    FlyoutEntry::item(text::hotkey_type_description(job), crate::menus::job_icon(job), move |cx| t.update(cx, |task, _| task.job = job))
                                        .toggle(Toggle::Radio(current == job))
                                })
                                .collect()
                        },
                    ),
                    self.text(m::TaskSettingsWindow_Description, "Description"),
                ],
            ));
        }
        let after_capture = Row::menu(
            None,
            |_| i::IMAGE_UPLOAD,
            move |cx| flags_text(t.shown(cx).after_capture_job.0, AfterCaptureTasks::ALL.iter().map(|(f, n)| (f.0, *n)).collect(), "AfterCaptureTasks"),
            300.0,
            move |cx| {
                let value = t.shown(cx).after_capture_job;
                AfterCaptureTasks::ALL
                    .iter()
                    .map(|(flag, _)| {
                        let flag = *flag;
                        FlyoutEntry::item(text::after_capture_task_description(flag), "", move |cx| t.update(cx, |task, _| task.after_capture_job.toggle(flag)))
                            .toggle(Toggle::CheckBox(value.contains(flag)))
                            .stays_open()
                    })
                    .collect()
            },
        )
        .enabled_when(move |cx| t.overrides("UseDefaultAfterCaptureJob", cx));
        let after_upload = Row::menu(
            None,
            |_| i::CLOUD_UPLOAD,
            move |cx| flags_text(t.shown(cx).after_upload_job.0, AfterUploadTasks::ALL.iter().map(|(f, n)| (f.0, *n)).collect(), "AfterUploadTasks"),
            300.0,
            move |cx| {
                let value = t.shown(cx).after_upload_job;
                AfterUploadTasks::ALL
                    .iter()
                    .map(|(flag, _)| {
                        let flag = *flag;
                        FlyoutEntry::item(text::after_upload_task_description(flag), "", move |cx| t.update(cx, |task, _| task.after_upload_job.toggle(flag)))
                            .toggle(Toggle::CheckBox(value.contains(flag)))
                            .stays_open()
                    })
                    .collect()
            },
        )
        .enabled_when(move |cx| t.overrides("UseDefaultAfterUploadJob", cx));
        let flag_check = |label: Key, flag: &'static str| {
            Row::check(tr(label), move |cx| t.overrides(flag, cx), move |v, cx| t.update(cx, |task, _| task.set_path(flag, Value::Bool(!v))))
        };
        if t == Target::Default {
            cards.push(Card::new(s(m::TaskSettingsWindow_AfterCaptureTasks), vec![after_capture]));
            cards.push(Card::new(s(m::TaskSettingsWindow_AfterUploadTasks), vec![after_upload]));
        } else {
            cards.push(Card::new(s(m::TaskSettingsWindow_AfterCaptureTasks), vec![flag_check(m::TaskSettingsWindow_OverrideAfterCaptureTasks, "UseDefaultAfterCaptureJob"), after_capture]));
            cards.push(Card::new(s(m::TaskSettingsWindow_AfterUploadTasks), vec![flag_check(m::TaskSettingsWindow_OverrideAfterUploadTasks, "UseDefaultAfterUploadJob"), after_upload]));
            cards.push(Card::new(
                s(m::TaskSettingsWindow_ScreenshotsFolder),
                vec![
                    Row::check(tr(m::TaskSettingsWindow_OverrideScreenshotsFolder), move |cx| t.raw(cx).override_screenshots_folder, move |v, cx| {
                        t.update(cx, |task, _| task.override_screenshots_folder = v)
                    }),
                    Row::Text {
                        label: None,
                        get: Rc::new(move |cx| t.raw(cx).screenshots_folder),
                        set: Rc::new(move |v, cx| t.update(cx, |task, _| task.screenshots_folder = v)),
                        password: false,
                    },
                ],
            ));
        }
        Page { id: "task", level: 0, icon: i::KEYBOARD, title: s(m::TaskSettingsWindow_Task), cards }
    }

    fn notifications_page(&self) -> Page {
        let g = Some("UseDefaultGeneralSettings");
        let mut cards: Vec<Card> = Vec::new();
        cards.push(Card::new(
            s(m::TaskSettingsWindow_Sounds),
            vec![
                self.check(m::TaskSettingsWindow_PlaySoundAfterCaptureIsMade, "GeneralSettings.PlaySoundAfterCapture", g),
                self.check(m::TaskSettingsWindow_PlaySoundAfterTaskIsCompleted, "GeneralSettings.PlaySoundAfterUpload", g),
                self.check(m::TaskSettingsWindow_PlaySoundAfterActionIsCompleted, "GeneralSettings.PlaySoundAfterAction", g),
            ],
        ));
        cards.push(Card::new(
            s(m::TaskSettingsWindow_ToastNotification),
            vec![
                self.check(m::TaskSettingsWindow_ShowToastNotificationAfterTaskIsCompleted, "GeneralSettings.ShowToastNotificationAfterTaskCompleted", g),
                self.number(m::TaskSettingsWindow_DurationSeconds, "GeneralSettings.ToastWindowDuration", 0.0, 60.0),
                self.number(m::TaskSettingsWindow_FadeDurationSeconds, "GeneralSettings.ToastWindowFadeDuration", 0.0, 10.0),
                self.combo(
                    m::TaskSettingsWindow_Placement,
                    "GeneralSettings.ToastWindowPlacement",
                    "ImageContentAlignment",
                    &["TopLeft", "TopCenter", "TopRight", "MiddleLeft", "MiddleCenter", "MiddleRight", "BottomLeft", "BottomCenter", "BottomRight"],
                    g,
                ),
                self.combo(m::TaskSettingsWindow_Monitor, "GeneralSettings.ToastWindowMonitor", "ToastWindowMonitor", &["ActiveMonitor", "PrimaryMonitor", "SpecificMonitor"], g),
                self.size_number(m::TaskSettingsWindow_Width, "GeneralSettings.ToastWindowSize", true, 100.0, 2000.0),
                self.size_number(m::TaskSettingsWindow_Height, "GeneralSettings.ToastWindowSize", false, 50.0, 2000.0),
                self.combo(m::TaskSettingsWindow_LeftClickAction, "GeneralSettings.ToastWindowLeftClickAction", "ToastClickAction", TOAST_ACTIONS, g),
                self.combo(m::TaskSettingsWindow_RightClickAction, "GeneralSettings.ToastWindowRightClickAction", "ToastClickAction", TOAST_ACTIONS, g),
                self.combo(m::TaskSettingsWindow_MiddleClickAction, "GeneralSettings.ToastWindowMiddleClickAction", "ToastClickAction", TOAST_ACTIONS, g),
                self.number(m::TaskSettingsWindow_NotificationButtonSize, "GeneralSettings.ToastWindowButtonSize", 16.0, 128.0),
                self.check(m::TaskSettingsWindow_AutomaticallyHideOnScreenCapture, "GeneralSettings.ToastWindowAutoHide", g),
                self.check(m::TaskSettingsWindow_DisableToastNotificationsOnFullscreen, "GeneralSettings.DisableNotificationsOnFullscreen", g),
            ],
        ));
        Page { id: "general-notifications", level: 0, icon: i::BELL, title: s(m::TaskSettingsWindow_Notifications), cards }
    }

    fn image_page(&self) -> Page {
        let g = Some("UseDefaultImageSettings");
        let mut cards: Vec<Card> = self.override_card(m::TaskSettingsWindow_OverrideImageSettings, "UseDefaultImageSettings").into_iter().collect();
        cards.push(Card::new(
            s(m::TaskSettingsWindow_ImageQuality),
            vec![
                self.combo(m::TaskSettingsWindow_ImageFormat, "ImageSettings.ImageFormat", "EImageFormat", &["PNG", "JPEG", "WEBP", "GIF", "BMP"], g),
                self.number(m::TaskSettingsWindow_JPEGQuality, "ImageSettings.ImageJPEGQuality", 0.0, 100.0),
                self.check(m::TaskSettingsWindow_WebPLossless, "ImageSettings.ImageWebPLossless", g),
                self.number(m::TaskSettingsWindow_WebPQuality, "ImageSettings.ImageWebPQuality", 0.0, 100.0),
                self.combo(m::TaskSettingsWindow_IfFileExists, "ImageSettings.FileExistAction", "FileExistAction", &["Ask", "Overwrite", "UniqueName", "Cancel"], g),
            ],
        ));
        cards.push(Card::new(
            s(m::TaskSettingsWindow_AutomaticJPEG),
            vec![
                self.check(m::TaskSettingsWindow_UseJPEGIfImageSizeIsBiggerThanTheSpecifiedSize, "ImageSettings.ImageAutoUseJPEG", g),
                self.number(m::TaskSettingsWindow_SizeLimitKB, "ImageSettings.ImageAutoUseJPEGSize", 0.0, i32::MAX as f64),
                self.check(m::TaskSettingsWindow_AdjustJPEGQualityAutomaticallyToKeepImageSizeNearTheSpecifiedSize, "ImageSettings.ImageAutoJPEGQuality", g),
            ],
        ));
        Page { id: "image", level: 0, icon: i::IMAGE, title: s(m::TaskSettingsWindow_Image), cards }
    }

    fn thumbnail_page(&self) -> Page {
        let g = Some("UseDefaultImageSettings");
        let t = self.t;
        Page {
            id: "image-thumbnail",
            level: 0,
            icon: i::IMAGES,
            title: s(m::TaskSettingsWindow_Thumbnail),
            cards: vec![Card::new(
                s(m::TaskSettingsWindow_Thumbnail),
                vec![
                    self.number(m::TaskSettingsWindow_Width, "ImageSettings.ThumbnailWidth", 0.0, 10000.0),
                    self.number(m::TaskSettingsWindow_Height, "ImageSettings.ThumbnailHeight", 0.0, 10000.0),
                    self.text(m::TaskSettingsWindow_ThumbnailName, "ImageSettings.ThumbnailName"),
                    Row::Custom(Rc::new(move |_, cx| {
                        let name = t.get("ImageSettings.ThumbnailName", cx).as_str().unwrap_or_default().to_string();
                        let p = sharex_ui::form::palette(cx);
                        gpui::IntoElement::into_any_element(sharex_ui::form::hint(format!("{}{name}.jpg", tr(m::TaskSettingsWindow_ImageNameSample)), &p))
                    })),
                    self.check(m::TaskSettingsWindow_CreateThumbnailOnlyIfImageIsBiggerThanThumbnailSize, "ImageSettings.ThumbnailCheckSize", g),
                ],
            )],
        }
    }

    fn capture_page(&self) -> Page {
        let g = Some("UseDefaultCaptureSettings");
        let mut cards: Vec<Card> = self.override_card(m::TaskSettingsWindow_OverrideCaptureSettings, "UseDefaultCaptureSettings").into_iter().collect();
        cards.push(Card::new(
            s(m::TaskSettingsWindow_Screenshots),
            vec![
                self.check(m::TaskSettingsWindow_ShowCursorInScreenshots, "CaptureSettings.ShowCursor", g),
                self.number(m::TaskSettingsWindow_ScreenshotDelaySeconds, "CaptureSettings.ScreenshotDelay", 0.0, 60.0),
                self.check(m::TaskSettingsWindow_CaptureWindowWithTransparency, "CaptureSettings.CaptureTransparent", g),
                self.check(m::TaskSettingsWindow_CaptureWindowWithShadow, "CaptureSettings.CaptureShadow", g),
                self.number(m::TaskSettingsWindow_ShadowOffset, "CaptureSettings.CaptureShadowOffset", 0.0, 1000.0),
                self.check(m::TaskSettingsWindow_CaptureClientAreaForWindowCaptures, "CaptureSettings.CaptureClientArea", g),
                self.check(m::TaskSettingsWindow_HideTaskbarWhenItIntersectsACapturedWindow, "CaptureSettings.CaptureAutoHideTaskbar", g),
                self.check(m::TaskSettingsWindow_AutomaticallyHideDesktopIcons, "CaptureSettings.CaptureAutoHideDesktopIcons", g),
                self.check(m::TaskSettingsWindow_HDRScreenshotColorCorrector, "CaptureSettings.HDRScreenshotColorCorrection", g),
            ],
        ));
        cards.push(Card::new(s(m::TaskSettingsWindow_PreconfiguredWindow), vec![self.text(m::TaskSettingsWindow_WindowTitle, "CaptureSettings.CaptureCustomWindow")]));
        Page { id: "capture", level: 0, icon: i::CAMERA, title: s(m::TaskSettingsWindow_Capture), cards }
    }

    fn region_page(&self) -> Page {
        let g = Some("UseDefaultCaptureSettings");
        const ACTIONS: &[&str] = &["None", "CancelCapture", "RemoveShapeCancelCapture", "RemoveShape", "SwapToolType", "CaptureFullscreen", "CaptureActiveMonitor", "CaptureLastRegion"];
        let r = |name: &str| -> &'static str { Box::leak(format!("CaptureSettings.RegionCaptureOptions.{name}").into_boxed_str()) };
        Page {
            id: "capture-region",
            level: 0,
            icon: i::CROP,
            title: s(m::TaskSettingsWindow_RegionCapture),
            cards: vec![
                Card::new(
                    s(m::TaskSettingsWindow_Selection),
                    vec![
                        self.check(m::TaskSettingsWindow_QuickCapture, r("QuickCapture"), g),
                        self.check(m::TaskSettingsWindow_MultiRegionMode, r("MultiRegionMode"), g),
                        self.check(m::TaskSettingsWindow_DetectWindowRegions, r("DetectWindows"), g),
                        self.check(m::TaskSettingsWindow_AlsoDetectControlsInsideWindows, r("DetectControls"), g),
                        self.check(m::TaskSettingsWindow_RestrictCaptureAndCursorToTheActiveMonitor, r("ActiveMonitorMode"), g),
                        self.number(m::TaskSettingsWindow_BackgroundDimStrengthPercent, r("BackgroundDimStrength"), 0.0, 100.0),
                        self.check(m::TaskSettingsWindow_DimHoveredWindowsAndControls, r("DimAllExceptSelection"), g),
                        self.check(m::TaskSettingsWindow_CompactRegionCaptureToolbar, r("CompactToolbar"), g),
                        self.check(m::TaskSettingsWindow_UseCustomToolbarButtonSize, r("UseCustomToolbarButtonSize"), g),
                        self.number(m::TaskSettingsWindow_ToolbarButtonSizePixels, r("ToolbarButtonSize"), 16.0, 96.0),
                    ],
                ),
                Card::new(
                    s(m::TaskSettingsWindow_MouseActions),
                    vec![
                        self.combo(m::TaskSettingsWindow_RightClick, r("RegionCaptureActionRightClick"), "RegionCaptureAction", ACTIONS, g),
                        self.combo(m::TaskSettingsWindow_MiddleClick, r("RegionCaptureActionMiddleClick"), "RegionCaptureAction", ACTIONS, g),
                        self.combo(m::TaskSettingsWindow_Mouse4Click, r("RegionCaptureActionX1Click"), "RegionCaptureAction", ACTIONS, g),
                        self.combo(m::TaskSettingsWindow_Mouse5Click, r("RegionCaptureActionX2Click"), "RegionCaptureAction", ACTIONS, g),
                        self.combo(m::TaskSettingsWindow_MouseWheel, r("MagnifierScrollAction"), "RegionCaptureMagnifierScrollAction", &["Resize", "Zoom"], g),
                    ],
                ),
                Card::new(
                    s(m::TaskSettingsWindow_InformationAndMagnifier),
                    vec![
                        self.check(m::TaskSettingsWindow_ShowPositionAndSizeInfo, r("ShowInfo"), g),
                        self.check(m::TaskSettingsWindow_UseCustomInfoText, r("UseCustomInfoText"), g),
                        self.text(m::TaskSettingsWindow_UseCustomInfoText, r("CustomInfoText")),
                        self.check(m::TaskSettingsWindow_ShowMagnifierNearCursor, r("ShowMagnifier"), g),
                        self.check(m::TaskSettingsWindow_UseSquareMagnifier, r("UseSquareMagnifier"), g),
                        self.number(m::TaskSettingsWindow_MagnifierSize, r("MagnifierSize"), 50.0, 500.0),
                        self.number(m::TaskSettingsWindow_MagnifierPixelCount, r("MagnifierPixelCount"), 3.0, 35.0),
                        self.check(m::TaskSettingsWindow_ShowCenterCrosshair, r("ShowCenterCrosshair"), g),
                        self.check(m::TaskSettingsWindow_ShowScreenWideCrosshair, r("ShowScreenCrosshair"), g),
                    ],
                ),
            ],
        }
    }

    fn file_naming_page(&self) -> Page {
        let g = Some("UseDefaultUploadSettings");
        let t = self.t;
        let mut cards: Vec<Card> = Vec::new();
        let preview = move |window: bool| {
            Row::Custom(Rc::new(move |_, cx| {
                let upload = t.shown(cx).upload();
                let pattern = if window {
                    &upload.name_format_pattern_active_window
                } else {
                    &upload.name_format_pattern
                };
                let mut parser = build_file_naming_preview_parser(&upload, AppState::get(cx).config.name_parser_auto_increment_number, window);
                let p = sharex_ui::form::palette(cx);
                gpui::IntoElement::into_any_element(sharex_ui::form::hint(format!("{} {}", tr(m::TaskSettingsWindow_Preview), parser.parse(pattern)), &p))
            }))
        };
        cards.push(Card::new(
            s(m::TaskSettingsWindow_NamePatterns),
            vec![
                self.text(m::TaskSettingsWindow_CaptureOrClipboardUpload, "UploadSettings.NameFormatPattern"),
                preview(false),
                self.text(m::TaskSettingsWindow_WindowCapture, "UploadSettings.NameFormatPatternActiveWindow"),
                preview(true),
                self.check(m::TaskSettingsWindow_UseNamePatternForFileUploads, "UploadSettings.FileUploadUseNamePattern", g),
                self.check(m::TaskSettingsWindow_ReplaceURLProblematicCharactersWithUnderscores, "UploadSettings.FileUploadReplaceProblematicCharacters", g),
                Row::number(tr(m::TaskSettingsWindow_AutoIncrementNumber), 0.0, i32::MAX as f64, |cx| AppState::get(cx).config.name_parser_auto_increment_number as f64, |v, cx| {
                    AppState::get_mut(cx).config.name_parser_auto_increment_number = v as i64
                }),
            ],
        ));
        let (tz_ids, tz_labels) = time_zone_options();
        let tz_ids_get = tz_ids.clone();
        let tz_ids_set = tz_ids;
        cards.push(Card::new(
            s(m::TaskSettingsWindow_TimeZone),
            vec![
                self.check(m::TaskSettingsWindow_UseCustomTimeZone, "UploadSettings.UseCustomTimeZone", g),
                Row::combo(
                    tr(m::TaskSettingsWindow_TimeZoneLabel),
                    tz_labels,
                    move |cx| time_zone_index(&tz_ids_get, &t.shown(cx).upload().custom_time_zone),
                    move |idx, cx| {
                        if let Some(id) = tz_ids_set.get(idx) {
                            t.update(cx, |task, defaults| {
                                task.ensure_section("UploadSettings", defaults);
                                task.upload_settings.get_or_insert_with(Default::default).custom_time_zone = name_parser::TimeZone::from_id(id);
                            });
                        }
                    },
                )
                .enabled_when(move |cx| t.overrides("UseDefaultUploadSettings", cx) && t.shown(cx).upload().use_custom_time_zone),
            ],
        ));
        cards.push(Card::new(
            s(m::TaskSettingsWindow_URLReplacement),
            vec![
                self.check(m::TaskSettingsWindow_ReplaceResultURLUsingARegularExpression, "UploadSettings.URLRegexReplace", g),
                self.text(m::TaskSettingsWindow_Pattern, "UploadSettings.URLRegexReplacePattern"),
                self.text(m::TaskSettingsWindow_Replacement, "UploadSettings.URLRegexReplaceReplacement"),
            ],
        ));
        Page { id: "upload-file-naming", level: 0, icon: i::FILE_EDIT, title: s(m::TaskSettingsWindow_FileNaming), cards }
    }

    fn clipboard_page(&self) -> Page {
        let g = Some("UseDefaultUploadSettings");
        Page {
            id: "upload-clipboard",
            level: 0,
            icon: i::CLIPBOARD,
            title: s(m::TaskSettingsWindow_ClipboardUpload),
            cards: vec![Card::new(
                s(m::TaskSettingsWindow_ClipboardContent),
                vec![
                    self.check(m::TaskSettingsWindow_IfClipboardContainsAFileURLDownloadAndUploadIt, "UploadSettings.ClipboardUploadURLContents", g),
                    self.check(m::TaskSettingsWindow_IfClipboardContainsAURLUseURLShortener, "UploadSettings.ClipboardUploadShortenURL", g),
                    self.check(m::TaskSettingsWindow_IfClipboardContainsAURLShareItUsingURLSharingService, "UploadSettings.ClipboardUploadShareURL", g),
                    self.check(m::TaskSettingsWindow_IfClipboardContainsAFolderPathIndexAndUploadIt, "UploadSettings.ClipboardUploadAutoIndexFolder", g),
                ],
            )],
        }
    }

    fn uploader_filters_page(&self, editor: &Entity<UploaderFiltersEditorState>) -> Page {
        let t = self.t;
        let services = sorted_uploader_services();
        let service_names: Vec<SharedString> = services.iter().map(|svc| SharedString::from(svc.service_name())).collect();

        let editor_list = editor.clone();
        let list_row = Row::Custom(Rc::new(move |_, cx| {
            let enabled = t.overrides("UseDefaultUploadSettings", cx);
            let filters = t.shown(cx).upload().uploader_filters;
            let selected = editor_list.read(cx).selected_row.filter(|&idx| idx < filters.len());
            let p = Theme::get(cx).palette.clone();
            let hover = hsla(p.control_background_hover);

            let mut list = div()
                .id("uploader-filters-list")
                .min_h(px(180.0))
                .max_h(px(260.0))
                .overflow_y_scroll()
                .p(px(4.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(hsla(p.border))
                .bg(hsla(if enabled { p.background_main } else { p.control_background_disabled }))
                .when(!enabled, |d| d.opacity(0.6))
                .flex()
                .flex_col()
                .gap(px(2.0));

            for (idx, filter) in filters.iter().enumerate() {
                let is_selected = selected == Some(idx);
                let title = filter_title(filter);
                let editor = editor_list.clone();
                list = list.child(
                    div()
                        .id(("uploader-filter-row", idx))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .text_color(hsla(if is_selected {
                            p.accent_foreground
                        } else if enabled {
                            p.text
                        } else {
                            disabled_foreground(&p)
                        }))
                        .when(is_selected, |d| d.bg(accent_gradient(&p)))
                        .when(!is_selected && enabled, |d| d.hover(move |s| s.bg(hover)))
                        .when(enabled, |d| {
                            d.cursor_pointer().on_click(move |_, window, cx| {
                                let filters = t.shown(cx).upload().uploader_filters;
                                let Some(filter) = filters.get(idx).cloned() else { return };
                                let ext_text = filter.get_extensions();
                                let input_opt = editor.update(cx, |ed, cx| {
                                    ed.selected_row = Some(idx);
                                    if let Some(svc_idx) = uploader_service_index(&ed.services, &filter.uploader) {
                                        ed.selected_service_idx = svc_idx;
                                    }
                                    ed.extensions_text = ext_text.clone();
                                    cx.notify();
                                    ed.extensions_input.clone()
                                });
                                if let Some(input) = input_opt {
                                    input.update(cx, |s, cx| s.set_value(ext_text, window, cx));
                                }
                                cx.refresh_windows();
                            })
                        })
                        .child(title),
                );
            }

            list.into_any_element()
        }));

        let editor_combo_get = editor.clone();
        let editor_combo_set = editor.clone();
        let uploader_row = Row::combo(
            tr(m::TaskSettingsWindow_Uploader),
            service_names,
            move |cx| editor_combo_get.read(cx).selected_service_idx,
            move |idx, cx| {
                editor_combo_set.update(cx, |ed, cx| {
                    ed.selected_service_idx = idx;
                    cx.notify();
                });
            },
        )
        .enabled_when(move |cx| t.overrides("UseDefaultUploadSettings", cx));

        let editor_ext = editor.clone();
        let extensions_row = Row::Custom(Rc::new(move |window, cx| {
            let enabled = t.overrides("UseDefaultUploadSettings", cx);
            let p = Theme::get(cx).palette.clone();
            let input_state = ensure_extensions_input(&editor_ext, window, cx);
            let label_fg = if enabled { p.text } else { disabled_foreground(&p) };
            let control = text_box_frame(enabled, &p)
                .min_w(px(300.0))
                .flex_1()
                .child(Input::new(&input_state).appearance(false).disabled(!enabled))
                .into_any_element();
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().w(px(210.0)).flex_none().font_weight(FontWeight::NORMAL).text_color(hsla(label_fg)).child(tr(m::TaskSettingsWindow_Extensions)))
                .child(div().flex_1().flex().child(control))
                .into_any_element()
        }));

        let hint_row = Row::hint(tr(m::TaskSettingsWindow_SeparateExtensionsWithCommasForExamplePngJpgJpeg));

        let editor_add = editor.clone();
        let editor_upd = editor.clone();
        let editor_rem = editor.clone();
        let buttons_row = Row::Custom(Rc::new(move |_, cx| {
            let enabled = t.overrides("UseDefaultUploadSettings", cx);
            let p = Theme::get(cx).palette.clone();
            let editor_add = editor_add.clone();
            let editor_upd = editor_upd.clone();
            let editor_rem = editor_rem.clone();

            div()
                .flex()
                .gap(px(8.0))
                .child(compact_button("filter-add", tr(m::TaskSettingsWindow_Add), enabled, &p, move |_, cx| {
                    let Some((service, extensions)) = read_editor_filter_inputs(&editor_add, cx) else { return };
                    let filter = build_uploader_filter(service, &extensions);
                    let mut added_idx = 0;
                    t.update(cx, |task, defaults| {
                        added_idx = add_uploader_filter(task, defaults, filter);
                    });
                    editor_add.update(cx, |ed, cx| {
                        ed.selected_row = Some(added_idx);
                        cx.notify();
                    });
                    crate::main_window::refresh(cx);
                    cx.refresh_windows();
                }))
                .child(compact_button("filter-update", tr(m::TaskSettingsWindow_Update), enabled, &p, move |_, cx| {
                    let Some(selected) = editor_upd.read(cx).selected_row else { return };
                    let Some((service, extensions)) = read_editor_filter_inputs(&editor_upd, cx) else { return };
                    let filter = build_uploader_filter(service, &extensions);
                    t.update(cx, |task, defaults| {
                        update_uploader_filter(task, defaults, selected, filter);
                    });
                    crate::main_window::refresh(cx);
                    cx.refresh_windows();
                }))
                .child(compact_button("filter-remove", tr(m::TaskSettingsWindow_Remove), enabled, &p, move |window, cx| {
                    let Some(selected) = editor_rem.read(cx).selected_row else { return };
                    let mut next_selection = None;
                    t.update(cx, |task, defaults| {
                        next_selection = remove_uploader_filter(task, defaults, selected);
                    });
                    let next_filter = next_selection.and_then(|i| t.shown(cx).upload().uploader_filters.get(i).cloned());
                    let input_to_sync = editor_rem.update(cx, |ed, cx| {
                        ed.selected_row = next_selection;
                        if let Some(ref f) = next_filter {
                            if let Some(svc_idx) = uploader_service_index(&ed.services, &f.uploader) {
                                ed.selected_service_idx = svc_idx;
                            }
                            ed.extensions_text = f.get_extensions();
                        }
                        cx.notify();
                        ed.extensions_input.clone()
                    });
                    if let (Some(f), Some(input)) = (next_filter, input_to_sync) {
                        input.update(cx, |s, cx| s.set_value(f.get_extensions(), window, cx));
                    }
                    crate::main_window::refresh(cx);
                    cx.refresh_windows();
                }))
                .into_any_element()
        }));

        Page {
            id: "upload-filters",
            level: 0,
            icon: i::FILTER,
            title: s(m::TaskSettingsWindow_UploaderFilters),
            cards: vec![Card::new(tr(m::TaskSettingsWindow_Filters), vec![list_row, uploader_row, extensions_row, hint_row, buttons_row])],
        }
    }

    fn advanced_page(&self) -> Page {
        let g = Some("UseDefaultAdvancedSettings");
        let mut cards: Vec<Card> = self.override_card(m::TaskSettingsWindow_OverrideAdvancedSettings, "UseDefaultAdvancedSettings").into_iter().collect();
        let bool_row = |name: &'static str| {
            let t = self.t;
            let path: &'static str = Box::leak(format!("AdvancedSettings.{name}").into_boxed_str());
            Row::check(name, move |cx| t.get(path, cx).as_bool().unwrap_or(false), move |v, cx| t.set(path, Value::Bool(v), cx)).enabled_when(move |cx| t.overrides(g.unwrap(), cx))
        };
        let text_row = |name: &'static str| {
            let t = self.t;
            let path: &'static str = Box::leak(format!("AdvancedSettings.{name}").into_boxed_str());
            Row::text(name, move |cx| t.get(path, cx).as_str().unwrap_or_default().to_string(), move |v, cx| t.set(path, Value::String(v), cx))
        };
        let number_row = |name: &'static str, min: f64, max: f64| {
            let t = self.t;
            let path: &'static str = Box::leak(format!("AdvancedSettings.{name}").into_boxed_str());
            Row::number(name, min, max, move |cx| t.get(path, cx).as_f64().unwrap_or(0.0), move |v, cx| t.set(path, Value::from(v as i64), cx))
        };
        cards.push(
            Card::untitled(vec![
                bool_row("ProcessImagesDuringFileUpload"),
                bool_row("ProcessImagesDuringClipboardUpload"),
                bool_row("ProcessImagesDuringExtensionUpload"),
                bool_row("UseAfterCaptureTasksDuringFileUpload"),
                bool_row("TextTaskSaveAsFile"),
                bool_row("AutoClearClipboard"),
                bool_row("RegionCaptureDisableAnnotation"),
                bool_row("EarlyCopyURL"),
                text_row("TextFileExtension"),
                text_row("TextFormat"),
                text_row("TextCustom"),
                bool_row("TextCustomEncodeInput"),
                bool_row("ResultForceHTTPS"),
                text_row("ClipboardContentFormat"),
                text_row("BalloonTipContentFormat"),
                text_row("OpenURLFormat"),
                number_row("AutoShortenURLLength", 0.0, 1000.0),
                bool_row("AutoCloseAfterUploadForm"),
                number_row("NamePatternMaxLength", 10.0, 1000.0),
                number_row("NamePatternMaxTitleLength", 10.0, 1000.0),
            ])
            .label_width(240.0),
        );
        Page { id: "advanced", level: 0, icon: i::SLIDERS, title: s(m::TaskSettingsWindow_Advanced), cards }
    }

    fn upload_routes_card(&self, cx: &App) -> Card {
        let t = self.t;
        let table = AppState::get(cx).routes.snapshot();
        let mut rows = vec![
            Row::hint(format!(
                "{} extension override(s), {} file type route(s), {} destination instance(s).",
                table.file_type_overrides.len(),
                table.routes.len(),
                table.instances.len()
            )),
            Row::button("Edit file extension & destination routes...", |_, cx| crate::destination_settings::open(cx)),
        ];
        if t != Target::Default && !table.routes.is_empty() {
            rows.push(Row::hint("Per-hotkey route overrides (choose 'Use default' to inherit the global route):"));
            for route in &table.routes {
                let ft_key = route.file_type.to_key();
                let ft_name = table.file_type_name(&route.file_type);
                let compat = table.compatible_instances_for(&route.file_type);
                let default_inst_name = table
                    .instance_by_id(&route.instance_id)
                    .map(|i| i.name.as_str())
                    .unwrap_or("default");
                let mut labels: Vec<SharedString> = Vec::with_capacity(compat.len() + 1);
                labels.push(SharedString::from(format!("Use default ({default_inst_name})")));
                let mut ids: Vec<Option<String>> = Vec::with_capacity(compat.len() + 1);
                ids.push(None);
                for inst in compat {
                    labels.push(SharedString::from(format!("{} [{}]", inst.name, inst.uploader)));
                    ids.push(Some(inst.id.clone()));
                }
                let key_get = ft_key.clone();
                let ids_get = ids.clone();
                let key_set = ft_key;
                let ids_set = ids;
                rows.push(Row::combo(
                    ft_name,
                    labels,
                    move |cx| {
                        let raw = t.raw(cx);
                        let cur = raw
                            .route_overrides
                            .iter()
                            .find(|o| o.file_type.eq_ignore_ascii_case(&key_get))
                            .and_then(|o| o.instance_id.as_deref());
                        match cur {
                            Some(id) => ids_get.iter().position(|cand| cand.as_deref() == Some(id)).unwrap_or(0),
                            None => 0,
                        }
                    },
                    move |idx, cx| {
                        let chosen = ids_set.get(idx).cloned().flatten();
                        let key = key_set.clone();
                        t.update(cx, |task, _| {
                            task.route_overrides.retain(|o| !o.file_type.eq_ignore_ascii_case(&key));
                            if let Some(inst_id) = chosen {
                                task.route_overrides.push(TaskRouteOverride { file_type: key, instance_id: Some(inst_id) });
                            }
                        });
                    },
                ));
            }
        }
        Card::new("File extension & destination routes", rows)
    }

    fn upload_page(&self, cx: &App) -> Page {
        let mut cards: Vec<Card> = self
            .override_card(m::TaskSettingsWindow_OverrideUploadSettings, "UseDefaultUploadSettings")
            .into_iter()
            .collect();
        cards.push(self.upload_routes_card(cx));
        Page { id: "upload", level: 0, icon: i::UPLOAD, title: s(m::TaskSettingsWindow_Upload), cards }
    }
}

const TOAST_ACTIONS: &[&str] = &[
    "CloseNotification",
    "AnnotateImage",
    "CopyImageToClipboard",
    "CopyFile",
    "CopyFilePath",
    "CopyUrl",
    "OpenFile",
    "OpenFolder",
    "OpenUrl",
    "Upload",
    "PinToScreen",
    "DeleteFile",
];

/// The selected tasks joined with commas, or the localized `None`.
fn flags_text(bits: u64, all: Vec<(u64, &'static str)>, type_name: &str) -> SharedString {
    let names: Vec<&str> = all.iter().filter(|(f, _)| *f & bits != 0).map(|(_, n)| text::enum_description(type_name, n)).collect();
    if names.is_empty() { text::enum_description(type_name, "None").into() } else { names.join(", ").into() }
}

fn time_zone_options() -> (Vec<String>, Vec<SharedString>) {
    static OPTIONS: std::sync::OnceLock<(Vec<String>, Vec<SharedString>)> = std::sync::OnceLock::new();
    OPTIONS
        .get_or_init(|| {
            let zones = name_parser::TimeZone::system_time_zones();
            let ids = zones.iter().map(|(id, _)| id.clone()).collect();
            let labels = zones.into_iter().map(|(_, label)| SharedString::from(label)).collect();
            (ids, labels)
        })
        .clone()
}

fn time_zone_index(ids: &[String], tz: &name_parser::TimeZone) -> usize {
    let target = tz.iana_id().unwrap_or_else(|| tz.id());
    ids.iter()
        .position(|id| id == target)
        .or_else(|| ids.iter().position(|id| id == "UTC"))
        .unwrap_or(0)
}

fn build_file_naming_preview_parser(upload: &sharex_core::settings::TaskSettingsUpload, auto_increment_number: i64, window: bool) -> name_parser::NameParser {
    let mut parser = name_parser::NameParser::new(name_parser::NameParserType::FileName);
    parser.auto_increment_number = auto_increment_number;
    parser.image_width = 1920;
    parser.image_height = 1080;
    parser.custom_time_zone = upload.use_custom_time_zone.then(|| upload.custom_time_zone.clone());
    parser.allow_file_read = false;
    if window {
        parser.window_text = Some(tr(m::TaskSettingsWindow_WindowTitle).to_string());
        parser.process_name = Some("ShareX".into());
    }
    parser
}


/// UI state for the Uploader filters page within a single task settings window.
struct UploaderFiltersEditorState {
    services: Vec<UploaderService>,
    selected_row: Option<usize>,
    selected_service_idx: usize,
    extensions_text: String,
    extensions_input: Option<Entity<InputState>>,
    _extensions_sub: Option<Subscription>,
}

impl UploaderFiltersEditorState {
    fn new() -> Self {
        Self {
            services: sorted_uploader_services(),
            selected_row: None,
            selected_service_idx: 0,
            extensions_text: String::new(),
            extensions_input: None,
            _extensions_sub: None,
        }
    }
}

fn ensure_extensions_input(editor: &Entity<UploaderFiltersEditorState>, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    if let Some(existing) = editor.read(cx).extensions_input.clone() {
        return existing;
    }
    let initial = editor.read(cx).extensions_text.clone();
    let input_state = cx.new(|cx| InputState::new(window, cx).default_value(initial));
    let editor_weak = editor.downgrade();
    let sub = cx.subscribe(&input_state, move |state, e: &InputEvent, cx| {
        if matches!(e, InputEvent::Change) {
            let val = state.read(cx).value().to_string();
            let _ = editor_weak.update(cx, |ed, _| {
                ed.extensions_text = val;
            });
        }
    });
    editor.update(cx, |ed, _| {
        ed.extensions_input = Some(input_state.clone());
        ed._extensions_sub = Some(sub);
    });
    input_state
}

fn read_editor_filter_inputs(editor: &Entity<UploaderFiltersEditorState>, cx: &App) -> Option<(UploaderService, String)> {
    let ed = editor.read(cx);
    let service = ed.services.get(ed.selected_service_idx).copied()?;
    let extensions = ed
        .extensions_input
        .as_ref()
        .map(|i| i.read(cx).value().to_string())
        .unwrap_or_else(|| ed.extensions_text.clone());
    Some((service, extensions))
}

/// Formats an [`UploaderFilter`] row label (`FilterTitle`).
fn filter_title(filter: &UploaderFilter) -> String {
    format!("{} \u{2014} {}", filter.uploader, filter.get_extensions())
}

/// All generic uploader services sorted by localized `service_name()`.
fn sorted_uploader_services() -> Vec<UploaderService> {
    let mut services = UploaderService::all();
    services.sort_by_key(|s| s.service_name());
    services
}

/// Finds a service index matching `identifier` case-insensitively (`ServiceIdentifier`).
fn uploader_service_index(services: &[UploaderService], identifier: &str) -> Option<usize> {
    services.iter().position(|s| s.identifier().eq_ignore_ascii_case(identifier))
}

fn build_uploader_filter(service: UploaderService, extensions: &str) -> UploaderFilter {
    let mut filter = UploaderFilter {
        uploader: service.identifier().to_string(),
        ..Default::default()
    };
    filter.set_extensions(extensions);
    filter
}

fn add_uploader_filter(task: &mut TaskSettings, defaults: &TaskSettings, filter: UploaderFilter) -> usize {
    task.ensure_section("UploadSettings", defaults);
    let filters = &mut task.upload_settings.get_or_insert_with(Default::default).uploader_filters;
    filters.push(filter);
    filters.len() - 1
}

fn update_uploader_filter(task: &mut TaskSettings, defaults: &TaskSettings, index: usize, filter: UploaderFilter) -> bool {
    task.ensure_section("UploadSettings", defaults);
    let filters = &mut task.upload_settings.get_or_insert_with(Default::default).uploader_filters;
    if let Some(slot) = filters.get_mut(index) {
        *slot = filter;
        true
    } else {
        false
    }
}

fn remove_uploader_filter(task: &mut TaskSettings, defaults: &TaskSettings, index: usize) -> Option<usize> {
    task.ensure_section("UploadSettings", defaults);
    let filters = &mut task.upload_settings.get_or_insert_with(Default::default).uploader_filters;
    if index >= filters.len() {
        return None;
    }
    filters.remove(index);
    if filters.is_empty() {
        None
    } else {
        Some(index.min(filters.len() - 1))
    }
}

fn pages(t: Target, filters_editor: &Entity<UploaderFiltersEditorState>, cx: &App) -> Vec<Page> {
    let p = Pages { t };
    let child = |mut page: Page| {
        page.level = 1;
        page
    };
    let parent = |id: &'static str, icon: &'static str, title: Key, card: Option<Card>| Page { id, level: 0, icon, title: s(title), cards: card.into_iter().collect() };
    let mut pages = Vec::new();
    if t != Target::Default {
        pages.push(p.task_page());
    }
    pages.push(parent("general", i::SETTINGS, m::TaskSettingsWindow_General, p.override_card(m::TaskSettingsWindow_OverrideGeneralSettings, "UseDefaultGeneralSettings")));
    pages.push(child(p.notifications_page()));
    pages.push(p.image_page());
    pages.push(child(p.thumbnail_page()));
    pages.push(p.capture_page());
    pages.push(child(p.region_page()));
    pages.push(p.upload_page(cx));
    pages.push(child(p.file_naming_page()));
    pages.push(child(p.clipboard_page()));
    pages.push(child(p.uploader_filters_page(filters_editor)));
    pages.push(p.advanced_page());
    for page in &mut pages {
        for card in &mut page.cards {
            if card.label_width == 190.0 {
                card.label_width = 210.0;
            }
        }
    }
    pages
}

fn open(t: Target, cx: &mut App) {
    let title = match t {
        Target::Default => tr(m::TaskSettingsWindow_ShareXTaskSettings).to_string(),
        Target::Hotkey(i) => {
            let name = AppState::get(cx).hotkeys.hotkeys.get(i).map(|h| h.task_settings.display_name()).unwrap_or_default();
            tr(m::TaskSettingsWindow_ShareXTaskSettingsFor0).replace("{0}", &name)
        }
    };
    let filters_editor = cx.new(|_| UploaderFiltersEditorState::new());
    match sharex_ui::settings::open_settings_window(&title, move |cx| pages(t, &filters_editor, cx), |cx| crate::main_window::refresh(cx), cx) {
        Ok(handle) => {
            let _ = handle.update(cx, |view, window, cx| {
                view.section_title_top = 1.0;
                window.on_window_should_close(cx, |_, cx| {
                    AppState::get_mut(cx).save();
                    cx.refresh_windows();
                    true
                });
            });
        }
        Err(e) => log::error!("{e:#}"),
    }
}

/// Opens the default task settings.
pub fn open_default(cx: &mut App) {
    open(Target::Default, cx);
}

/// Opens the task settings of the hotkey at `index`.
pub fn open_for_hotkey(index: usize, cx: &mut App) {
    open(Target::Hotkey(index), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    #[test]
    fn time_zone_index_resolves_iana_windows_and_fallback() {
        let (ids, labels) = time_zone_options();
        assert_eq!(ids.len(), labels.len());
        assert_eq!(ids[time_zone_index(&ids, &name_parser::TimeZone::utc())], "UTC");
        assert_eq!(ids[time_zone_index(&ids, &name_parser::TimeZone::from_id("Asia/Tokyo"))], "Asia/Tokyo");
        assert_eq!(ids[time_zone_index(&ids, &name_parser::TimeZone::from_id("W. Europe Standard Time"))], "Europe/Berlin");
        assert_eq!(ids[time_zone_index(&ids, &name_parser::TimeZone::from_id("Mars/Phobos"))], "UTC");
    }

    #[test]
    fn file_naming_preview_parser_wires_custom_time_zone() {
        let instant = chrono::Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap().with_timezone(&chrono::Local);
        let mut upload = sharex_core::settings::TaskSettingsUpload::default();
        upload.custom_time_zone = name_parser::TimeZone::from_id("Asia/Tokyo");
        upload.use_custom_time_zone = false;

        let p_off = build_file_naming_preview_parser(&upload, 5, false);
        assert_eq!(p_off.custom_time_zone, None);
        assert_eq!(p_off.window_text, None);
        assert_eq!(p_off.process_name, None);

        upload.use_custom_time_zone = true;
        let mut p_on = build_file_naming_preview_parser(&upload, 5, true);
        assert_eq!(p_on.custom_time_zone, Some(name_parser::TimeZone::from_id("Asia/Tokyo")));
        assert_eq!(p_on.process_name.as_deref(), Some("ShareX"));
        assert!(p_on.window_text.is_some());
        assert_eq!(p_on.parse_at("%pn_%y-%mo-%d_%h-%mi", instant), "ShareX_2026-07-15_21-00");
    }

    #[test]
    fn filter_title_formats_uploader_and_extensions() {
        let filter = UploaderFilter::new("Imgur", ["png", "jpg"]);
        assert_eq!(filter_title(&filter), "Imgur \u{2014} png, jpg");

        let empty = UploaderFilter::new("Dropbox", Vec::<String>::new());
        assert_eq!(filter_title(&empty), "Dropbox \u{2014} ");
    }

    #[test]
    fn sorted_uploader_services_matches_service_name_order_and_lookup() {
        let services = sorted_uploader_services();
        assert!(!services.is_empty());
        assert!(services.windows(2).all(|w| w[0].service_name() <= w[1].service_name()));
        assert!(!services.iter().any(|s| s.identifier() == "FileUploader"));

        let idx = uploader_service_index(&services, "imgur").expect("Imgur should exist");
        assert_eq!(services[idx].identifier(), "Imgur");
        assert_eq!(uploader_service_index(&services, "AMAZONS3").map(|i| services[i].identifier()), Some("AmazonS3"));
        assert_eq!(uploader_service_index(&services, "NonExistentService"), None);
    }

    #[test]
    fn add_update_and_remove_uploader_filters_on_task_settings() {
        let mut defaults = TaskSettings::default();
        defaults.upload_settings.as_mut().unwrap().uploader_filters.push(UploaderFilter::new("Dropbox", ["bin"]));
        let mut task = TaskSettings::for_job(HotkeyType::RectangleRegion);
        assert!(task.upload_settings.is_none());

        let imgur = build_uploader_filter(UploaderService::Image("Imgur"), " png , jpg , ");
        let idx0 = add_uploader_filter(&mut task, &defaults, imgur);
        assert_eq!(idx0, 1);

        let gist = build_uploader_filter(UploaderService::Text("Gist"), "txt, md");
        let idx1 = add_uploader_filter(&mut task, &defaults, gist);
        assert_eq!(idx1, 2);

        let filters = &task.upload_settings.as_ref().unwrap().uploader_filters;
        assert_eq!(filters.len(), 3);
        assert_eq!(filters[0].uploader, "Dropbox");
        assert_eq!(filters[1].uploader, "Imgur");
        assert_eq!(filters[1].extensions, vec!["png", "jpg"]);
        assert_eq!(filters[2].uploader, "Gist");
        assert_eq!(filters[2].extensions, vec!["txt", "md"]);

        let s3 = build_uploader_filter(UploaderService::File("AmazonS3"), "zip, tar.gz");
        assert!(update_uploader_filter(&mut task, &defaults, 2, s3.clone()));
        assert!(!update_uploader_filter(&mut task, &defaults, 5, s3));
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters[2].uploader, "AmazonS3");
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters[2].extensions, vec!["zip", "tar.gz"]);

        // Out-of-bounds remove leaves list unchanged and returns None.
        assert_eq!(remove_uploader_filter(&mut task, &defaults, 9), None);
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters.len(), 3);

        // Removing index 0 selects the next item at index 0.
        assert_eq!(remove_uploader_filter(&mut task, &defaults, 0), Some(0));
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters.len(), 2);
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters[0].uploader, "Imgur");

        // Removing the last item clamps selection to the new last index.
        assert_eq!(remove_uploader_filter(&mut task, &defaults, 1), Some(0));
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters.len(), 1);
        assert_eq!(task.upload_settings.as_ref().unwrap().uploader_filters[0].uploader, "Imgur");

        // Removing the final remaining item clears selection.
        assert_eq!(remove_uploader_filter(&mut task, &defaults, 0), None);
        assert!(task.upload_settings.as_ref().unwrap().uploader_filters.is_empty());
    }
}
