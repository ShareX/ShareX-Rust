//! Printing one page on Windows, as `PrintHelper.Print` does with `PrintDocument`: the system's print dialog
//! (`PrintDlgEx`, as `WindowsPrintDialog` shows it) or the default printer, the "Default printer override" when it names
//! a printer, and the rendered page drawn over the whole sheet with `StretchDIBits` (`WindowsPrintInterop.DrawImage`).

use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Graphics::Gdi::{
    CreateDCW, DeleteDC, GetDeviceCaps, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, LOGPIXELSX, LOGPIXELSY,
    PHYSICALHEIGHT, PHYSICALWIDTH, SRCCOPY,
};
use windows_sys::Win32::Graphics::Printing::{ClosePrinter, GetDefaultPrinterW, OpenPrinterW, PRINTER_HANDLE};
use windows_sys::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::UI::Controls::Dialogs::{
    PrintDlgExW, PD_NOCURRENTPAGE, PD_NOPAGENUMS, PD_NOSELECTION, PD_RESULT_PRINT, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW,
    START_PAGE_GENERAL,
};

/// Whether this system prints.
pub const AVAILABLE: bool = true;

/// How a print went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrintOutcome {
    /// The page went to the printer; false when the print dialog was cancelled.
    pub printed: bool,
    /// The "Default printer override" names no printer, so the printer chosen otherwise was used.
    pub invalid_override: bool,
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
}

/// Whether a printer of this name is installed (`PrinterSettings.IsValid`).
fn printer_exists(name: &str) -> bool {
    let name = wide(name);
    let mut handle: PRINTER_HANDLE = unsafe { std::mem::zeroed() };
    unsafe {
        if OpenPrinterW(name.as_ptr(), &mut handle, std::ptr::null()) != 0 {
            ClosePrinter(handle);
            true
        } else {
            false
        }
    }
}

fn default_printer() -> Option<String> {
    let mut len = 0u32;
    unsafe {
        GetDefaultPrinterW(std::ptr::null_mut(), &mut len);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if GetDefaultPrinterW(buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn printer_dc(name: &str) -> HDC {
    let driver = wide("WINSPOOL");
    let device = wide(name);
    unsafe { CreateDCW(driver.as_ptr(), device.as_ptr(), std::ptr::null(), std::ptr::null()) }
}

/// `WindowsPrintDialog.Show`: the printer, copies and page setup the user picks, as a device context; `None` when
/// cancelled.
fn dialog_dc(owner: isize) -> Result<Option<HDC>, String> {
    let mut data: PRINTDLGEXW = unsafe { std::mem::zeroed() };
    data.lStructSize = std::mem::size_of::<PRINTDLGEXW>() as u32;
    data.hwndOwner = owner as _;
    data.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOCURRENTPAGE;
    data.nMinPage = 1;
    data.nMaxPage = 9999;
    data.nCopies = 1;
    data.nStartPage = START_PAGE_GENERAL;
    let hr = unsafe { PrintDlgExW(&mut data) };
    unsafe {
        if !data.hDevMode.is_null() {
            GlobalFree(data.hDevMode);
        }
        if !data.hDevNames.is_null() {
            GlobalFree(data.hDevNames);
        }
    }
    if hr < 0 {
        return Err(format!("the print dialog failed (0x{hr:08X})"));
    }
    if data.dwResultAction != PD_RESULT_PRINT {
        if !data.hDC.is_null() {
            unsafe { DeleteDC(data.hDC) };
        }
        return Ok(None);
    }
    Ok((!data.hDC.is_null()).then_some(data.hDC))
}

/// Prints one page: `render` gets the sheet's size in hundredths of an inch (`PageBounds`) and returns the page at any
/// size, which is stretched over the whole sheet.
pub fn print_page(owner: isize, show_dialog: bool, printer_override: &str, render: &dyn Fn((u32, u32)) -> image::RgbaImage) -> Result<PrintOutcome, String> {
    // The print dialog's property sheets need COM on this thread.
    let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let mut outcome = PrintOutcome::default();
    let mut dc = if show_dialog {
        match dialog_dc(owner)? {
            Some(dc) => dc,
            None => return Ok(outcome),
        }
    } else {
        std::ptr::null_mut()
    };
    // `TryDefaultPrinterOverride`: the override replaces the printer, also the one picked in the dialog.
    let override_name = printer_override.trim();
    if !override_name.is_empty() {
        if printer_exists(override_name) {
            if !dc.is_null() {
                unsafe { DeleteDC(dc) };
            }
            dc = printer_dc(override_name);
        } else {
            outcome.invalid_override = true;
        }
    }
    if dc.is_null() {
        let name = default_printer().ok_or_else(|| "no printer is installed".to_string())?;
        dc = printer_dc(&name);
    }
    if dc.is_null() {
        return Err("the printer could not be opened".into());
    }
    let result = draw_page(dc, render);
    unsafe { DeleteDC(dc) };
    result?;
    outcome.printed = true;
    Ok(outcome)
}

fn draw_page(dc: HDC, render: &dyn Fn((u32, u32)) -> image::RgbaImage) -> Result<(), String> {
    let (width, height, dpi_x, dpi_y) = unsafe {
        (GetDeviceCaps(dc, PHYSICALWIDTH as i32), GetDeviceCaps(dc, PHYSICALHEIGHT as i32), GetDeviceCaps(dc, LOGPIXELSX as i32), GetDeviceCaps(dc, LOGPIXELSY as i32))
    };
    if width <= 0 || height <= 0 || dpi_x <= 0 || dpi_y <= 0 {
        return Err("the printer reported no page size".into());
    }
    // `PageBounds` in hundredths of an inch.
    let page = ((width * 100 / dpi_x) as u32, (height * 100 / dpi_y) as u32);
    let image = render(page);
    let (w, h) = (image.width(), image.height());
    // BGRA rows, top to bottom (a negative height).
    let mut bgra = image.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { std::mem::zeroed() }
    };
    let name = wide("document");
    let doc = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: name.as_ptr(), lpszOutput: std::ptr::null(), lpszDatatype: std::ptr::null(), fwType: 0 };
    unsafe {
        if StartDocW(dc, &doc) <= 0 {
            return Err("the print job could not start".into());
        }
        if StartPage(dc) <= 0 {
            EndDoc(dc);
            return Err("the page could not start".into());
        }
        // `PageBounds` scaled by the printer's resolution over the whole sheet, from the printable area's corner.
        let drawn = StretchDIBits(dc, 0, 0, width, height, 0, 0, w as i32, h as i32, bgra.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
        EndPage(dc);
        EndDoc(dc);
        if drawn <= 0 {
            return Err("The image could not be drawn on the printer page (StretchDIBits failed).".into());
        }
    }
    Ok(())
}

/// The default printer's sheet in hundredths of an inch (`DefaultPageSettings.Bounds`), for the preview.
pub fn default_page_size() -> Option<(u32, u32)> {
    let name = default_printer()?;
    let dc = printer_dc(&name);
    if dc.is_null() {
        return None;
    }
    unsafe {
        let (w, h, dx, dy) = (GetDeviceCaps(dc, PHYSICALWIDTH as i32), GetDeviceCaps(dc, PHYSICALHEIGHT as i32), GetDeviceCaps(dc, LOGPIXELSX as i32), GetDeviceCaps(dc, LOGPIXELSY as i32));
        DeleteDC(dc);
        (w > 0 && h > 0 && dx > 0 && dy > 0).then(|| ((w * 100 / dx) as u32, (h * 100 / dy) as u32))
    }
}
