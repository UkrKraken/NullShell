//! Read-only observations. Live operations require a separate identity check.
use nullshell::{config::Store, preview::Display};
use nullshell_core::Rect;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{HiDpi::GetDpiForSystem, Shell::GetScaleFactorForMonitor, WindowsAndMessaging::*},
    },
    core::{BOOL, Error, Result},
};

pub struct Monitor {
    handle: HMONITOR,
    pub display: Display,
    bounds: RECT,
    primary: bool,
}
pub struct Observed {
    pub pid: u32,
    pub tid: u32,
    pub screen: usize,
    pub placement: WINDOWPLACEMENT,
    pub frame: RECT,
    pub outer: RECT,
}

pub fn capture(store: &Store) -> Result<Vec<Display>> {
    let monitors = monitors()?;
    let mut displays: Vec<_> = monitors.iter().map(|m| m.display).collect();
    let mut errors = 0;
    for hwnd in windows()? {
        match inspect(hwnd, &monitors) {
            Ok(Some(obs)) => displays[obs.screen].count += 1,
            Ok(None) => {}
            Err(_) => errors += 1,
        }
    }
    if errors != 0 {
        store.log("window.query_failed.count", errors);
    }
    Ok(displays)
}

pub fn monitors() -> Result<Vec<Monitor>> {
    let mut screens: Vec<Monitor> = vec![];
    // SAFETY: synchronous callback, exclusive access to this live stack vector.
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(monitor),
            LPARAM(std::ptr::from_mut(&mut screens) as isize),
        )
        .ok()?;
    }
    if screens.is_empty() {
        return Err(Error::empty());
    }
    screens.sort_by_key(|m| (!m.primary, m.bounds.left, m.bounds.top));
    Ok(screens)
}

pub fn windows() -> Result<Vec<HWND>> {
    let mut handles = Vec::new();
    // SAFETY: EnumWindows finishes before the vector leaves this scope.
    unsafe {
        EnumWindows(
            Some(window),
            LPARAM(std::ptr::from_mut(&mut handles) as isize),
        )?;
    }
    Ok(handles)
}

unsafe extern "system" fn monitor(handle: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
    // SAFETY: caller is EnumDisplayMonitors in capture. The monitor is
    // borrowed. The initialized MONITORINFO buffer is valid for the call.
    unsafe {
        let scan = &mut *(param.0 as *mut Vec<Monitor>);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(handle, &mut info).as_bool() {
            let r = info.rcWork;
            let dpi = GetScaleFactorForMonitor(handle)
                .ok()
                .filter(|s| s.0 > 0)
                .map_or_else(|| GetDpiForSystem(), |s| (96 * s.0 as u32 + 50) / 100);
            scan.push(Monitor {
                handle,
                bounds: info.rcMonitor,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                display: Display {
                    area: Rect::new(r.left, r.top, r.right, r.bottom),
                    dpi,
                    count: 0,
                },
            });
        }
    }
    BOOL(1)
}

unsafe extern "system" fn window(hwnd: HWND, param: LPARAM) -> BOOL {
    // SAFETY: exclusive pointer supplied by windows(), borrowed for the callback.
    unsafe {
        (&mut *(param.0 as *mut Vec<HWND>)).push(hwnd);
    }
    BOOL(1)
}

// DWM can report the entire non-client area even with a window region.
// Use the same visible edge for tiling, focus borders and hit testing.
fn visible(hwnd: HWND, mut frame: RECT, outer: RECT) -> RECT {
    if let Some(cut) = super::chrome::clipped_top(hwnd) {
        frame.top = outer.top.saturating_add(cut);
    }
    frame
}

pub fn fullscreen(hwnd: HWND, screens: &[Monitor], managed: Option<Rect>) -> bool {
    // SAFETY: queries only, and never dereference the window handle.
    unsafe {
        let mut r = RECT::default();
        let h = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut outer = RECT::default();
        if GetWindowRect(hwnd, &mut outer).is_err() {
            return false;
        }
        // Without a taskbar, a Monocle target can exactly fill rcMonitor.
        // Only exempt our own verified target with matching window identity.
        if let Some(expected) = managed
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                std::ptr::from_mut(&mut r).cast(),
                size_of::<RECT>() as u32,
            )
            .is_ok()
            && super::native::near(visible(hwnd, r, outer), expected)
        {
            return false;
        }
        hwnd != GetShellWindow()
            && !IsIconic(hwnd).as_bool()
            && !IsZoomed(hwnd).as_bool()
            && screens
                .iter()
                .any(|m| m.handle == h && covers(outer, m.bounds))
    }
}

fn covers(r: RECT, b: RECT) -> bool {
    r.left <= b.left && r.top <= b.top && r.right >= b.right && r.bottom >= b.bottom
}

pub fn inspect(hwnd: HWND, screens: &[Monitor]) -> Result<Option<Observed>> {
    inspect_target(hwnd, screens, None)
}

pub fn inspect_target(
    hwnd: HWND,
    screens: &[Monitor],
    managed: Option<Rect>,
) -> Result<Option<Observed>> {
    // SAFETY: only read-only queries on the borrowed top-level window.
    // All output buffers are sized for the requested Win32 structures.
    unsafe {
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if tid == 0
            || pid == std::process::id()
            || pid == 0
            || hwnd == GetShellWindow()
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
            || GetWindow(hwnd, GW_OWNER).is_ok()
        {
            return Ok(None);
        }
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD)
            || ((!style.contains(WS_THICKFRAME) || !style.contains(WS_CAPTION))
                && !super::chrome::stripped(hwnd))
            || style.contains(WS_DISABLED)
            || ex.0 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST).0 != 0
            || GetWindowTextLengthW(hwnd) == 0
        {
            return Ok(None);
        }
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        if len == 0 {
            return Err(Error::from_thread());
        }
        if matches!(
            String::from_utf16_lossy(&buf[..len as usize]).as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "#32768"
                | "#32770"
                | "Windows.UI.Core.CoreWindow"
        ) {
            return Ok(None);
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            size_of::<u32>() as u32,
        )?;
        if cloaked != 0 {
            return Ok(None);
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(hwnd, &mut placement)?;
        if placement.showCmd != SW_SHOWNORMAL.0 as u32 {
            return Ok(None);
        }
        let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let Some(screen) = screens.iter().position(|m| m.handle == handle) else {
            return Ok(None);
        };
        let mut r = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut r).cast(),
            size_of::<RECT>() as u32,
        )?;
        let mut outer = RECT::default();
        GetWindowRect(hwnd, &mut outer)?;
        let r = visible(hwnd, r, outer);
        let b = screens[screen].bounds;
        if r.right <= r.left
            || r.bottom <= r.top
            || (covers(r, b) && !managed.is_some_and(|t| super::native::near(r, t)))
        {
            return Ok(None);
        }
        let mut now = 0;
        if IsWindow(Some(hwnd)).as_bool()
            && GetWindowThreadProcessId(hwnd, Some(&mut now)) == tid
            && pid == now
        {
            return Ok(Some(Observed {
                pid,
                tid,
                screen,
                placement,
                frame: r,
                outer,
            }));
        }
        Ok(None)
    }
}
