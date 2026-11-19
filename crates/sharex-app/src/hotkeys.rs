//! Global hotkeys (`HotkeyManager`): registered with the system through `global-hotkey` (RegisterHotKey on
//! Windows, Carbon on macOS, X11 on Linux) and run as jobs.

use crate::state::AppState;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};
use sharex_core::HotkeyInfo;
use std::collections::HashMap;
use std::time::{Duration, Instant};

struct Hotkeys {
    manager: GlobalHotKeyManager,
    /// Registered hotkey ids and the index of their hotkey settings.
    registered: HashMap<u32, usize>,
    /// The registered hotkeys, to unregister them.
    active: Vec<HotKey>,
    /// Hotkeys that failed to register (taken by another application).
    failed: Vec<HotkeyInfo>,
    last_trigger: Option<(u32, Instant)>,
}

impl Global for Hotkeys {}

/// Maps a Windows Forms key code to a key code of `global-hotkey`.
fn code(key: i32) -> Option<Code> {
    use Code::*;
    Some(match key {
        8 => Backspace,
        9 => Tab,
        13 => Enter,
        19 => Pause,
        20 => CapsLock,
        27 => Escape,
        32 => Space,
        33 => PageUp,
        34 => PageDown,
        35 => End,
        36 => Home,
        37 => ArrowLeft,
        38 => ArrowUp,
        39 => ArrowRight,
        40 => ArrowDown,
        44 => PrintScreen,
        45 => Insert,
        46 => Delete,
        48 => Digit0,
        49 => Digit1,
        50 => Digit2,
        51 => Digit3,
        52 => Digit4,
        53 => Digit5,
        54 => Digit6,
        55 => Digit7,
        56 => Digit8,
        57 => Digit9,
        65 => KeyA,
        66 => KeyB,
        67 => KeyC,
        68 => KeyD,
        69 => KeyE,
        70 => KeyF,
        71 => KeyG,
        72 => KeyH,
        73 => KeyI,
        74 => KeyJ,
        75 => KeyK,
        76 => KeyL,
        77 => KeyM,
        78 => KeyN,
        79 => KeyO,
        80 => KeyP,
        81 => KeyQ,
        82 => KeyR,
        83 => KeyS,
        84 => KeyT,
        85 => KeyU,
        86 => KeyV,
        87 => KeyW,
        88 => KeyX,
        89 => KeyY,
        90 => KeyZ,
        96 => Numpad0,
        97 => Numpad1,
        98 => Numpad2,
        99 => Numpad3,
        100 => Numpad4,
        101 => Numpad5,
        102 => Numpad6,
        103 => Numpad7,
        104 => Numpad8,
        105 => Numpad9,
        106 => NumpadMultiply,
        107 => NumpadAdd,
        109 => NumpadSubtract,
        110 => NumpadDecimal,
        111 => NumpadDivide,
        112 => F1,
        113 => F2,
        114 => F3,
        115 => F4,
        116 => F5,
        117 => F6,
        118 => F7,
        119 => F8,
        120 => F9,
        121 => F10,
        122 => F11,
        123 => F12,
        124 => F13,
        125 => F14,
        126 => F15,
        127 => F16,
        128 => F17,
        129 => F18,
        130 => F19,
        131 => F20,
        132 => F21,
        133 => F22,
        134 => F23,
        135 => F24,
        144 => NumLock,
        145 => ScrollLock,
        173 => AudioVolumeMute,
        174 => AudioVolumeDown,
        175 => AudioVolumeUp,
        176 => MediaTrackNext,
        177 => MediaTrackPrevious,
        178 => MediaStop,
        179 => MediaPlayPause,
        186 => Semicolon,
        187 => Equal,
        188 => Comma,
        189 => Minus,
        190 => Period,
        191 => Slash,
        192 => Backquote,
        219 => BracketLeft,
        220 => Backslash,
        221 => BracketRight,
        222 => Quote,
        226 => IntlBackslash,
        _ => return None,
    })
}

fn to_hotkey(info: &HotkeyInfo) -> Option<HotKey> {
    if !info.is_valid() {
        return None;
    }
    let mut mods = Modifiers::empty();
    if info.hotkey.control() {
        mods |= Modifiers::CONTROL;
    }
    if info.hotkey.shift() {
        mods |= Modifiers::SHIFT;
    }
    if info.hotkey.alt() {
        mods |= Modifiers::ALT;
    }
    if info.win {
        mods |= Modifiers::SUPER;
    }
    Some(HotKey::new((!mods.is_empty()).then_some(mods), code(info.hotkey.key_code())?))
}

/// Registers the hotkeys of the hotkey settings and starts listening for them.
pub fn init(cx: &mut App) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            log::error!("global hotkeys are unavailable: {e}");
            return;
        }
    };
    cx.set_global(Hotkeys { manager, registered: HashMap::new(), active: Vec::new(), failed: Vec::new(), last_trigger: None });
    register_all(cx);

    cx.spawn(async move |cx| {
        let receiver = GlobalHotKeyEvent::receiver();
        loop {
            cx.background_executor().timer(Duration::from_millis(30)).await;
            while let Ok(event) = receiver.try_recv() {
                if event.state != HotKeyState::Pressed {
                    continue;
                }
                let _ = cx.update(|cx| on_hotkey(event.id, cx));
            }
        }
    })
    .detach();
}

/// Registers every valid hotkey (`HotkeyManager.RegisterAllHotkeys`).
pub fn register_all(cx: &mut App) {
    let hotkeys: Vec<_> = AppState::get(cx).hotkeys.hotkeys.iter().map(|h| h.hotkey_info).collect();
    if !cx.has_global::<Hotkeys>() {
        return;
    }
    let state = cx.global_mut::<Hotkeys>();
    for hotkey in std::mem::take(&mut state.active) {
        let _ = state.manager.unregister(hotkey);
    }
    state.registered.clear();
    state.failed.clear();
    for (index, info) in hotkeys.iter().enumerate() {
        let Some(hotkey) = to_hotkey(info) else { continue };
        match state.manager.register(hotkey) {
            Ok(()) => {
                state.registered.insert(hotkey.id(), index);
                state.active.push(hotkey);
            }
            Err(e) => {
                log::warn!("hotkey {} could not be registered: {e}", info.display());
                state.failed.push(*info);
            }
        }
    }
}

/// Whether a hotkey is registered with the system (the check mark in the hotkey panel).
pub fn is_registered(info: &HotkeyInfo, cx: &App) -> bool {
    match cx.try_global::<Hotkeys>() {
        Some(state) => to_hotkey(info).is_some_and(|h| state.registered.contains_key(&h.id())),
        None => false,
    }
}

fn on_hotkey(id: u32, cx: &mut App) {
    let config = &AppState::get(cx).config;
    let repeat_limit = Duration::from_millis(config.hotkey_repeat_limit.max(200) as u64);
    if config.disable_hotkeys {
        // Only the hotkey that toggles hotkeys works while they are disabled.
        let index = cx.try_global::<Hotkeys>().and_then(|s| s.registered.get(&id).copied());
        let is_toggle = index
            .and_then(|i| AppState::get(cx).hotkeys.hotkeys.get(i))
            .is_some_and(|h| h.task_settings.job == sharex_core::HotkeyType::DisableHotkeys);
        if !is_toggle {
            return;
        }
    }
    if !cx.has_global::<Hotkeys>() {
        return;
    }
    let state = cx.global_mut::<Hotkeys>();
    let now = Instant::now();
    if let Some((last, at)) = state.last_trigger {
        if last == id && now.duration_since(at) < repeat_limit {
            return;
        }
    }
    state.last_trigger = Some((id, now));
    let Some(index) = state.registered.get(&id).copied() else { return };
    let Some(hotkey) = AppState::get(cx).hotkeys.hotkeys.get(index).cloned() else { return };
    crate::jobs::execute_job(hotkey.task_settings.job, Some(hotkey.task_settings), cx);
}

/// A hotkey's registration state (`HotkeyStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyStatus {
    Registered,
    Failed,
    NotConfigured,
}

pub fn status(info: &HotkeyInfo, cx: &App) -> HotkeyStatus {
    if !info.is_valid() {
        HotkeyStatus::NotConfigured
    } else if is_registered(info, cx) {
        HotkeyStatus::Registered
    } else {
        HotkeyStatus::Failed
    }
}

/// Unregisters every hotkey (while a hotkey is being recorded).
pub fn unregister_all(cx: &mut App) {
    if !cx.has_global::<Hotkeys>() {
        return;
    }
    let state = cx.global_mut::<Hotkeys>();
    for hotkey in std::mem::take(&mut state.active) {
        let _ = state.manager.unregister(hotkey);
    }
    state.registered.clear();
}
