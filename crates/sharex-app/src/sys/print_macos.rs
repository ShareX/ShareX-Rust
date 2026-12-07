//! Printing one page on macOS with AppKit's `NSPrintOperation`, as `PrintHelper.Print` does on Windows: the system's
//! print panel when "Show print dialog" is on, or else the default printer; the "Default printer override" when it
//! names a printer; and the rendered page as an image over the whole sheet. The reference can't print here
//! (`PrintHelper.Print` throws `PlatformNotSupportedException` off Windows, D177).
//!
//! The page is rendered on the print thread; the print operation runs on the main thread, as AppKit's views and the
//! print panel need, and that thread waits in the panel the way Windows waits in its print dialog.

use objc2::rc::Retained;
use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView, NSPrintInfo, NSPrintOperation, NSPrinter, NSPrintingPaginationMode};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString};
use std::ffi::c_void;

/// Whether this system prints.
pub const AVAILABLE: bool = true;

/// How a print went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrintOutcome {
    /// The page went to the printer; false when the print panel was cancelled.
    pub printed: bool,
    /// The "Default printer override" names no printer, so the printer chosen otherwise was used.
    pub invalid_override: bool,
}

/// Points (1/72 inch) as hundredths of an inch.
fn hundredths(points: f64) -> u32 {
    (points * 100.0 / 72.0).round().max(1.0) as u32
}

/// A sheet in hundredths of an inch.
fn sheet(size: NSSize) -> (u32, u32) {
    (hundredths(size.width), hundredths(size.height))
}

/// The settings for one job, and whether the override named no printer. The override replaces the printer (the
/// print panel starts on it); without the panel, the default printer prints, and there must be one.
fn job_info(show_dialog: bool, printer_override: &str) -> Result<(Retained<NSPrintInfo>, bool), String> {
    let info = NSPrintInfo::new();
    let mut invalid_override = false;
    let mut printer: Option<Retained<NSPrinter>> = None;
    let override_name = printer_override.trim();
    if !override_name.is_empty() {
        printer = NSPrinter::printerWithName(&NSString::from_str(override_name));
        invalid_override = printer.is_none();
    }
    if printer.is_none() && !show_dialog {
        printer = Some(NSPrintInfo::defaultPrinter().ok_or_else(|| "no printer is installed".to_string())?);
    }
    if let Some(printer) = printer {
        info.setPrinter(&printer);
    }
    // The page fills the sheet: no margins, one sheet, centred where the printer can't print to the edge.
    info.setLeftMargin(0.0);
    info.setRightMargin(0.0);
    info.setTopMargin(0.0);
    info.setBottomMargin(0.0);
    info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
    info.setVerticalPagination(NSPrintingPaginationMode::Fit);
    info.setHorizontallyCentered(true);
    info.setVerticallyCentered(true);
    Ok((info, invalid_override))
}

unsafe extern "C" {
    /// The main dispatch queue (`dispatch_get_main_queue()`), which GPUI's main thread runs.
    static _dispatch_main_q: c_void;
    fn dispatch_sync_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// Runs `f` on the main thread and waits for it.
fn on_main<R: Send, F: FnOnce(MainThreadMarker) -> R + Send>(f: F) -> R {
    if let Some(mtm) = MainThreadMarker::new() {
        return f(mtm);
    }
    extern "C" fn run<R, F: FnOnce(MainThreadMarker) -> R>(context: *mut c_void) {
        // SAFETY: `context` is the slot below, alive until `dispatch_sync_f` returns; this runs on the main queue, so
        // on the main thread.
        let slot = unsafe { &mut *context.cast::<(Option<F>, Option<R>)>() };
        if let Some(f) = slot.0.take() {
            slot.1 = Some(f(unsafe { MainThreadMarker::new_unchecked() }));
        }
    }
    let mut slot: (Option<F>, Option<R>) = (Some(f), None);
    // SAFETY: the main queue lives as long as the process; `dispatch_sync_f` returns once `run` has.
    unsafe { dispatch_sync_f((&raw const _dispatch_main_q).cast(), (&raw mut slot).cast(), run::<R, F>) };
    slot.1.expect("the main queue ran the print job")
}

/// Prints one page: `render` gets the sheet's size in hundredths of an inch and returns the page at any size, which is
/// stretched over the whole sheet. `_owner` is not needed: the print panel is the app's own.
pub fn print_page(_owner: isize, show_dialog: bool, printer_override: &str, render: &dyn Fn((u32, u32)) -> image::RgbaImage) -> Result<PrintOutcome, String> {
    let override_name = printer_override.to_owned();
    let (page, invalid_override) = on_main(|_| job_info(show_dialog, &override_name).map(|(info, invalid)| (sheet(info.paperSize()), invalid)))?;
    // Opaque, so the image is three bytes a pixel.
    let rgb = image::DynamicImage::ImageRgba8(render(page)).to_rgb8();
    let mut encoded = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut encoded, image::ImageFormat::Bmp).map_err(|e| format!("the page could not be prepared for printing: {e}"))?;
    let encoded = encoded.into_inner();
    let printed = on_main(move |mtm| -> Result<bool, String> {
        let (info, _) = job_info(show_dialog, &override_name)?;
        let paper = info.paperSize();
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::from_vec(encoded)).ok_or_else(|| "the page could not be prepared for printing".to_string())?;
        let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), paper));
        view.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        view.setImage(Some(&image));
        let operation = NSPrintOperation::printOperationWithView_printInfo(&view, &info);
        operation.setShowsPrintPanel(show_dialog);
        operation.setShowsProgressPanel(true);
        // `PrintDocument.DocumentName`'s default.
        operation.setJobTitle(Some(&NSString::from_str("document")));
        Ok(operation.runOperation())
    })?;
    Ok(PrintOutcome { printed, invalid_override })
}

/// The default sheet in hundredths of an inch, for the preview: the default printer's paper, or the locale's (A4 or
/// US Letter) when there is no printer.
pub fn default_page_size() -> Option<(u32, u32)> {
    let size = NSPrintInfo::new().paperSize();
    (size.width > 0.0 && size.height > 0.0).then(|| sheet(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_hundredths_of_an_inch() {
        // A4 and US Letter.
        assert_eq!(sheet(NSSize::new(595.0, 842.0)), (826, 1169));
        assert_eq!(sheet(NSSize::new(612.0, 792.0)), (850, 1100));
        assert_eq!(hundredths(0.0), 1);
    }

    #[test]
    fn a_page_size_is_always_there() {
        let (w, h) = default_page_size().expect("a paper size");
        assert!(w > 500 && h > 500, "{w} x {h}");
    }
}
