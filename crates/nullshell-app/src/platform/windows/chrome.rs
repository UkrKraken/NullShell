//! Reversible title treatment. Explorer owns a ribbon in its extended frame.
//! Removing WS_CAPTION there can leave transparent or unpainted pixels.
use nullshell::caption::{Measurements, Treatment};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, w},
};

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: class metadata only, synchronous write into our own stack array.
    let count = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..count as usize])
}

unsafe extern "system" fn ribbon_child(hwnd: HWND, param: LPARAM) -> BOOL {
    if matches!(
        class(hwnd).as_str(),
        "UIRibbonCommandBarDock" | "UIRibbonCommandBar"
    ) {
        // SAFETY: synchronous EnumChildWindows, param is the caller's live bool.
        unsafe { *(param.0 as *mut bool) = true };
        return BOOL(0);
    }
    BOOL(1)
}

fn treatment(hwnd: HWND) -> Treatment {
    // SAFETY: no retained buffers. All rectangle measurements are in physical
    // pixels on the per-monitor-aware UI thread.
    unsafe {
        let mut info = WINDOWINFO {
            cbSize: size_of::<WINDOWINFO>() as u32,
            ..Default::default()
        };
        if GetWindowInfo(hwnd, &mut info).is_err()
            || info.dwStyle.0 & MASK != MASK
            || info.dwExStyle.contains(WS_EX_LAYOUTRTL)
        {
            return Treatment::Preserve;
        }
        let name = class(hwnd);
        if name.starts_with("Chrome_WidgetWin_")
            || matches!(
                name.as_str(),
                "MozillaWindowClass"
                    | "CASCADIA_HOSTING_WINDOW_CLASS"
                    | "ApplicationFrameWindow"
                    | "WinUIDesktopWin32WindowClass"
            )
        {
            return Treatment::Preserve;
        }
        let explorer = matches!(name.as_str(), "CabinetWClass" | "ExploreWClass");
        let mut ribbon = false;
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(ribbon_child),
            LPARAM(std::ptr::from_mut(&mut ribbon) as isize),
        );
        let mut buttons = RECT::default();
        let mut title = TITLEBARINFO {
            cbSize: size_of::<TITLEBARINFO>() as u32,
            ..Default::default()
        };
        let top = info.rcWindow.top;
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            return Treatment::Preserve;
        }
        let metric = |metric| GetSystemMetricsForDpi(metric, dpi);
        let mut m = Measurements {
            explorer,
            ribbon,
            expected: metric(SM_CYCAPTION) + metric(SM_CYSIZEFRAME) + metric(SM_CXPADDEDBORDER),
            client_top: info.rcClient.top.saturating_sub(top),
            height: info.rcWindow.bottom.saturating_sub(top),
            ..Default::default()
        };
        if explorer && ribbon {
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_BUTTON_BOUNDS,
                std::ptr::from_mut(&mut buttons).cast(),
                size_of::<RECT>() as u32,
            )
            .is_ok()
                && buttons.right > buttons.left
                && buttons.bottom > buttons.top
            {
                m.buttons_bottom = buttons.bottom;
            }
            if GetTitleBarInfo(hwnd, &mut title).is_ok()
                && title.rcTitleBar.bottom > title.rcTitleBar.top
            {
                m.caption_bottom = title.rcTitleBar.bottom.saturating_sub(top);
            }
        }
        m.treatment()
    }
}

pub fn repaint(hwnd: HWND) {
    // SAFETY: invalidate only this top-level window and its own children.
    // Queue a paint instead of blocking on another application's UI thread.
    unsafe {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_FRAME | RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }
}

// A fixed far edge keeps the client visible if the manager exits unexpectedly
// and the window grows. The property also identifies our exact region on restart.
const FAR: i32 = 0x7fff;
const CLIP: windows::core::PCWSTR = w!("NullShell.RibbonClip.v1");
fn clip_value(hwnd: HWND) -> Option<i32> {
    // SAFETY: a positive, bounded integer, never dereferenced.
    let v = unsafe { GetPropW(hwnd, CLIP) }.0 as usize;
    (1..=640).contains(&v).then_some(v as i32)
}
fn owns_region(hwnd: HWND, cut: i32) -> bool {
    let mut bounds = RECT::default();
    // SAFETY: read only. Do not remove a region installed by the application.
    unsafe {
        GetWindowRgnBox(hwnd, &mut bounds) == SIMPLEREGION
            && bounds
                == RECT {
                    left: 0,
                    top: cut,
                    right: FAR,
                    bottom: FAR,
                }
    }
}
pub fn clipped_top(hwnd: HWND) -> Option<i32> {
    clip_value(hwnd).filter(|&n| owns_region(hwnd, n))
}

fn clip(hwnd: HWND, cut: i32) -> bool {
    // SAFETY: never overwrite an existing window region. The system owns the
    // region after successful SetWindowRgn, even on subsequent restoration.
    unsafe {
        let mut prior = RECT::default();
        if GetWindowRgnBox(hwnd, &mut prior) != RGN_ERROR || !GetPropW(hwnd, CLIP).0.is_null() {
            return false;
        }
        let r = CreateRectRgn(0, cut, FAR, FAR);
        if r.is_invalid() {
            return false;
        }
        if SetPropW(hwnd, CLIP, Some(HANDLE(cut as usize as *mut _))).is_err() {
            let _ = DeleteObject(r.into());
            return false;
        }
        if SetWindowRgn(hwnd, Some(r), true) == 0 {
            let _ = DeleteObject(r.into());
            let _ = RemovePropW(hwnd, CLIP);
            return false;
        }
        if !owns_region(hwnd, cut) {
            let _ = RemovePropW(hwnd, CLIP);
            return false;
        }
        repaint(hwnd);
        true
    }
}

pub fn marked(hwnd: HWND) -> bool {
    stripped(hwnd) || clip_value(hwnd).is_some()
}

pub fn restore(hwnd: HWND) -> bool {
    // SAFETY: valid generation checked by the owner. Only remove a region
    // that still matches our marker. A replacement belongs to the application.
    unsafe {
        if IsHungAppWindow(hwnd).as_bool() {
            return false;
        }
        if let Some(cut) = clip_value(hwnd) {
            if owns_region(hwnd, cut) && SetWindowRgn(hwnd, None, true) == 0 {
                return false;
            }
            let _ = RemovePropW(hwnd, CLIP);
            repaint(hwnd);
        }
    }
    !stripped(hwnd) || standard(hwnd, true)
}

pub fn hide(hwnd: HWND) -> bool {
    // SAFETY: query only; style changes follow a per-window user command.
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() || marked(hwnd) {
        return false;
    }
    match treatment(hwnd) {
        Treatment::Standard => standard(hwnd, false),
        Treatment::Clip(cut) => clip(hwnd, cut),
        Treatment::Preserve => false,
    }
}
// The property belongs to the current HWND lifetime and survives a manager
// crash. Only the two original standard frame bits are ever restored.
const MASK: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;
pub fn stripped(hwnd: HWND) -> bool {
    // SAFETY: property values are opaque integers, never pointers.
    unsafe { GetPropW(hwnd, w!("NullShell.StandardFrame.v1")).0 as usize == MASK as usize }
}
fn standard(hwnd: HWND, restore: bool) -> bool {
    // SAFETY: caller checked HWND identity; no subclassing, only standard
    // non-client bits. Never write to an elevated or unresponsive window.
    unsafe {
        let prop = w!("NullShell.StandardFrame.v1");
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if style == 0 || IsHungAppWindow(hwnd).as_bool() {
            return false;
        }
        let next = if restore {
            if !stripped(hwnd) {
                return false;
            }
            style | MASK
        } else {
            if style & MASK != MASK
                || !GetPropW(hwnd, prop).0.is_null()
                || SetPropW(hwnd, prop, Some(HANDLE(MASK as usize as *mut _))).is_err()
            {
                return false;
            }
            style & !MASK
        };
        let flags = SWP_NOMOVE
            | SWP_NOSIZE
            | SWP_NOACTIVATE
            | SWP_NOZORDER
            | SWP_FRAMECHANGED
            | SWP_NOCOPYBITS;
        if SetWindowLongW(hwnd, GWL_STYLE, next as i32) == 0
            || SetWindowPos(hwnd, None, 0, 0, 0, 0, flags).is_err()
        {
            if !restore {
                SetWindowLongW(hwnd, GWL_STYLE, style as i32);
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
                if GetWindowLongW(hwnd, GWL_STYLE) as u32 & MASK == MASK {
                    let _ = RemovePropW(hwnd, prop);
                }
            }
            return false;
        }
        if restore {
            let _ = RemovePropW(hwnd, prop);
        }
        repaint(hwnd);
        true
    }
}
