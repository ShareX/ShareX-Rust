//! macOS: the Accessibility permission hotkeys on media keys need (#17). `global-hotkey` registers ordinary hotkeys
//! with Carbon's `RegisterEventHotKey`, which needs no permission, but media keys (play, volume, ...) through a
//! `CGEventTap`, which macOS only lets an app create once the user has allowed it under Privacy & Security >
//! Accessibility. When such a hotkey fails to register, `AXIsProcessTrustedWithOptions` with
//! `kAXTrustedCheckOptionPrompt` makes macOS show its own prompt, which opens that settings page. It asks once a run.
//!
//! Compiled for macOS but not yet run on a Mac (#1178).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2_foundation::{NSDictionary, NSNumber, NSString};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// A `CFStringRef`, toll-free bridged to `NSString`.
    static kAXTrustedCheckOptionPrompt: &'static NSString;
    /// Takes a `CFDictionaryRef`, toll-free bridged to `NSDictionary`.
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
}

/// Shows macOS's Accessibility prompt for ShareX, the first time it is asked in this run and only while ShareX is
/// not allowed yet. Returns whether ShareX is allowed.
pub fn request_hotkey_permission() -> bool {
    static ASKED: AtomicBool = AtomicBool::new(false);
    let prompt = !ASKED.swap(true, Ordering::Relaxed);
    let yes = NSNumber::new_bool(prompt);
    // SAFETY: the key is a constant the framework exports; the dictionary lives across the call.
    let options = NSDictionary::from_slices(&[unsafe { kAXTrustedCheckOptionPrompt }], &[&*yes]);
    let trusted = unsafe { AXIsProcessTrustedWithOptions((&*options as *const NSDictionary<NSString, NSNumber>).cast()) } != 0;
    if !trusted && prompt {
        log::info!("hotkeys on media keys need the Accessibility permission: macOS was asked to show its prompt");
    }
    trusted
}
