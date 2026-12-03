//! macOS: the system accent color from AppKit, read as Avalonia's native `PlatformSettings::GetAccentColor` reads it
//! (`NSColor.controlAccentColor` in sRGB under the app's effective appearance), and read again on
//! `NSSystemColorsDidChangeNotification`, which AppKit posts when the user picks another accent. The light or dark
//! preference comes from GPUI's window appearance observers, as Avalonia's `effectiveAppearance` observer gives it.
//!
//! Compiled for macOS but not yet run on a Mac (#301, #1178). The pure conversion below is tested on every system.

use sharex_theme::Rgba8;

/// `PlatformColorValues.DefaultAccent`: what Avalonia reports when the native accent reads as 0, so the C# app follows
/// this color then.
const AVALONIA_DEFAULT_ACCENT: Rgba8 = Rgba8 { r: 0, g: 120, b: 215, a: 255 };

/// `PlatformSettings::to_argb`: each sRGB component, 0 to 1, scaled to 255 and truncated, alpha included. `None` when
/// the packed color is 0, which `NativePlatformSettings` (`color > 0`) treats as no accent.
///
/// A component out of 0..1 cannot come from a color converted to sRGB, and C++'s `static_cast<unsigned int>` of one is
/// undefined (a negative one is 0 on ARM64; one above 1 spills into the next byte). Here each one saturates to its byte
/// instead, and NaN is 0.
fn accent_from_components(r: f64, g: f64, b: f64, a: f64) -> Option<Rgba8> {
    let byte = |v: f64| (v * 255.0) as u8;
    let c = Rgba8 { r: byte(r), g: byte(g), b: byte(b), a: byte(a) };
    (c != Rgba8 { r: 0, g: 0, b: 0, a: 0 }).then_some(c)
}

/// What the system reports as its accent (`PlatformColorValues.AccentColor1`): the native one, or Avalonia's default.
fn reported_accent(native: Option<Rgba8>) -> Rgba8 {
    native.unwrap_or(AVALONIA_DEFAULT_ACCENT)
}

#[cfg(target_os = "macos")]
pub use imp::{system_accent_color, watch_system_colors, ColorWatch};

#[cfg(target_os = "macos")]
mod imp {
    use super::{accent_from_components, reported_accent};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
    use objc2::{available, MainThreadMarker};
    use objc2_app_kit::{NSApp, NSAppearance, NSColor, NSColorSpace, NSSystemColorsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
    use sharex_theme::Rgba8;
    use std::cell::Cell;
    use std::ptr::NonNull;
    use std::sync::Mutex;

    /// The accent as last read on the main thread, for a caller on another thread (AppKit's `NSApp` is main-thread
    /// only); `None` until it is read, or when it read as none.
    static LAST_READ: Mutex<Option<Rgba8>> = Mutex::new(None);

    /// `controlAccentColor` resolved under the app's effective appearance and converted to sRGB; `None` when it cannot
    /// be converted.
    fn read(mtm: MainThreadMarker) -> Option<Rgba8> {
        let appearance = NSApp(mtm).effectiveAppearance();
        let srgb = || NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace());
        let color = if available!(macos = 11.0) {
            let color = Cell::new(None);
            appearance.performAsCurrentDrawingAppearance(&RcBlock::new(|| color.set(srgb())));
            color.into_inner()
        } else {
            // macOS 10.15, before `performAsCurrentDrawingAppearance`: set the current appearance around the read
            // and put the previous one back, as Avalonia does there.
            #[allow(deprecated)]
            let previous = NSAppearance::currentAppearance();
            // SAFETY: on the main thread, as drawing code sets it; restored right after the read.
            #[allow(deprecated)]
            unsafe {
                NSAppearance::setCurrentAppearance(Some(&appearance))
            };
            let color = srgb();
            #[allow(deprecated)]
            unsafe {
                NSAppearance::setCurrentAppearance(previous.as_deref())
            };
            color
        };
        let color = color?;
        accent_from_components(color.redComponent(), color.greenComponent(), color.blueComponent(), color.alphaComponent())
    }

    /// The system accent color: `controlAccentColor` in sRGB, or Avalonia's default accent when it reads as none.
    /// Off the main thread, the color as last read on it.
    pub fn system_accent_color() -> Option<Rgba8> {
        let native = match MainThreadMarker::new() {
            Some(mtm) => {
                let native = read(mtm);
                *LAST_READ.lock().unwrap_or_else(|e| e.into_inner()) = native;
                native
            }
            None => *LAST_READ.lock().unwrap_or_else(|e| e.into_inner()),
        };
        Some(reported_accent(native))
    }

    /// Keeps the notification observer alive; dropping it removes the observer.
    pub struct ColorWatch {
        observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    }

    impl Drop for ColorWatch {
        fn drop(&mut self) {
            // SAFETY: the token `addObserverForName:object:queue:usingBlock:` returned, which is what it takes.
            let observer: &AnyObject = (*self.observer).as_ref();
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
        }
    }

    /// Calls `on_change`, on the main thread, each time AppKit reports that the system colors changed
    /// (`NSSystemColorsDidChangeNotification`), the accent included.
    pub fn watch_system_colors(on_change: impl Fn() + Send + 'static) -> Option<ColorWatch> {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| on_change());
        // SAFETY: the name is AppKit's own constant, no object filters it, the main queue runs the block on the main
        // thread, and the block is `Send` because `on_change` is.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSSystemColorsDidChangeNotification),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &block,
            )
        };
        Some(ColorWatch { observer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_scale_to_bytes_by_truncation() {
        assert_eq!(accent_from_components(0.0, 0.5, 1.0, 1.0), Some(Rgba8 { r: 0, g: 127, b: 255, a: 255 }));
        // macOS's default blue accent, #007AFF in sRGB.
        let blue = accent_from_components(0.0, 122.0 / 255.0, 1.0, 1.0);
        assert_eq!(blue, Some(Rgba8 { r: 0, g: 122, b: 255, a: 255 }));
        // 0.999 * 255 = 254.7, truncated.
        assert_eq!(accent_from_components(0.999, 0.999, 0.999, 1.0), Some(Rgba8 { r: 254, g: 254, b: 254, a: 255 }));
        // Alpha is kept, as `Color.FromUInt32` keeps it.
        assert_eq!(accent_from_components(1.0, 0.0, 0.0, 0.5), Some(Rgba8 { r: 255, g: 0, b: 0, a: 127 }));
    }

    #[test]
    fn a_packed_zero_means_no_accent() {
        assert_eq!(accent_from_components(0.0, 0.0, 0.0, 0.0), None);
        // Under 1/255 truncates to 0 too.
        assert_eq!(accent_from_components(0.003, 0.0, 0.001, 0.0), None);
        // Black that is opaque is an accent.
        assert_eq!(accent_from_components(0.0, 0.0, 0.0, 1.0), Some(Rgba8 { r: 0, g: 0, b: 0, a: 255 }));
        // A transparent color that is not black is one too (`color > 0`); the theme then keeps the configured accent.
        assert_eq!(accent_from_components(0.0, 0.0, 1.0, 0.0), Some(Rgba8 { r: 0, g: 0, b: 255, a: 0 }));
    }

    #[test]
    fn out_of_range_components_saturate() {
        assert_eq!(accent_from_components(-0.5, 1.5, 2.0, 1.0), Some(Rgba8 { r: 0, g: 255, b: 255, a: 255 }));
        assert_eq!(accent_from_components(f64::NEG_INFINITY, f64::INFINITY, 0.5, 1.0), Some(Rgba8 { r: 0, g: 255, b: 127, a: 255 }));
        assert_eq!(accent_from_components(f64::NAN, 0.5, 0.5, 1.0), Some(Rgba8 { r: 0, g: 127, b: 127, a: 255 }));
        assert_eq!(accent_from_components(f64::NAN, f64::NAN, f64::NAN, f64::NAN), None);
    }

    #[test]
    fn no_native_accent_reports_avalonias_default() {
        assert_eq!(reported_accent(None), Rgba8::rgb(0x0078D7));
        assert_eq!(reported_accent(Some(Rgba8::rgb(0x007AFF))), Rgba8::rgb(0x007AFF));
    }
}
