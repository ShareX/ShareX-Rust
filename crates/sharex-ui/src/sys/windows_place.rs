//! A display's work area, scale and window frame, for placing a window on it ([`crate::window_place`]).

use crate::window_place::DisplayMetrics;
use gpui::{Bounds, DisplayId, Pixels};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXMAXTRACK, SM_CYMAXTRACK, WS_OVERLAPPEDWINDOW};

/// The metrics of the monitor of `display`, whose work area GPUI reports as `visible`: GPUI's Windows backend gives a
/// display's work area in device pixels divided by that monitor's effective DPI scale, so the monitor is the one that
/// matches, and its display id is the monitor's handle, which is tried first (two monitors at different scales can
/// have the same scaled work area). The frame is what `AdjustWindowRectExForDpi` adds to a client area for a titled,
/// resizable window at that DPI, which is what GPUI's windows measure (`WindowBorderOffset`: 16x39 at 100%).
pub(crate) fn display_metrics(display: DisplayId, visible: Bounds<Pixels>) -> Option<DisplayMetrics> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
        unsafe { &mut *(data as *mut Vec<HMONITOR>) }.push(monitor);
        1
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut monitors as *mut Vec<HMONITOR> as LPARAM) };
    let own = u64::from(display) as usize;
    monitors.sort_by_key(|m| *m as usize != own);
    monitors.into_iter().find_map(|monitor| {
        let mut info: MONITORINFO = unsafe { zeroed() };
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return None;
        }
        let (mut dpi, mut dpi_y) = (0u32, 0u32);
        if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) } != 0 || dpi == 0 {
            return None;
        }
        let scale = dpi as f32 / 96.0;
        let work = info.rcWork;
        let area = (work.left, work.top, work.right - work.left, work.bottom - work.top);
        let near = |device: i32, logical: Pixels| (device as f32 / scale - f32::from(logical)).abs() < 0.5;
        let matches = near(area.0, visible.origin.x) && near(area.1, visible.origin.y) && near(area.2, visible.size.width) && near(area.3, visible.size.height);
        if !matches {
            return None;
        }
        let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if unsafe { AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, 0, 0, dpi) } == 0 {
            return None;
        }
        // At the system's DPI, which is what Windows cut the window to while it was created under the debug scale
        // override (which leaves it alone, as it does the frame). Not checked on a display really at another DPI, or
        // with monitors at different DPIs, where Windows may cut at the window's own DPI.
        let max_track = unsafe { (GetSystemMetrics(SM_CXMAXTRACK), GetSystemMetrics(SM_CYMAXTRACK)) };
        let max_track = if max_track.0 > 0 && max_track.1 > 0 { max_track } else { (i32::MAX, i32::MAX) };
        let own_title_bar_frame = frame.bottom + super::windows::own_title_bar_top_border(dpi);
        Some(DisplayMetrics { area, scale, frame: (frame.right - frame.left, frame.bottom - frame.top), own_title_bar_frame, max_track })
    })
}
