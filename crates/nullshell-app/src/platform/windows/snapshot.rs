//! No window handles escape either enumeration.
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

struct Monitor {
    handle: HMONITOR,
    display: Display,
    bounds: RECT,
    primary: bool,
}
#[derive(Default)]
struct Scan {
    monitors: Vec<Monitor>,
    errors: i32,
}

pub fn capture(store: &Store) -> Result<Vec<Display>> {
    let mut scan = Scan::default();
    let param = LPARAM(std::ptr::from_mut(&mut scan) as isize);
    // SAFETY: both APIs call back synchronously on this thread. The stack
    // allocation stays alive and is only borrowed by one callback at a time.
    unsafe {
        EnumDisplayMonitors(None, None, Some(monitor), param).ok()?;
        if scan.monitors.is_empty() {
            return Err(Error::empty());
        }
        EnumWindows(Some(window), param)?;
    }
    if scan.errors > 0 {
        store.log("window.query_failed.count", scan.errors);
    }
    scan.monitors
        .sort_by_key(|m| (!m.primary, m.bounds.left, m.bounds.top));
    Ok(scan.monitors.into_iter().map(|m| m.display).collect())
}

unsafe extern "system" fn monitor(handle: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
    // SAFETY: caller is EnumDisplayMonitors in capture. The monitor is
    // borrowed. The initialized MONITORINFO buffer is valid for the call.
    unsafe {
        let scan = &mut *(param.0 as *mut Scan);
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
            scan.monitors.push(Monitor {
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
    // SAFETY: synchronous enumeration as above. No captured HWND is stored
    // or acted on. A disappearing window is skipped, never retried.
    let scan = unsafe { &mut *(param.0 as *mut Scan) };
    if inspect(hwnd, scan).is_err() {
        scan.errors += 1;
    }
    BOOL(1)
}

fn inspect(hwnd: HWND, scan: &mut Scan) -> Result<()> {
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
            return Ok(());
        }
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD)
            || !style.contains(WS_THICKFRAME)
            || ex.0 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST).0 != 0
            || GetWindowTextLengthW(hwnd) == 0
        {
            return Ok(());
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
            return Ok(());
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            size_of::<u32>() as u32,
        )?;
        if cloaked != 0 {
            return Ok(());
        }
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(hwnd, &mut placement)?;
        if placement.showCmd != SW_SHOWNORMAL.0 as u32 {
            return Ok(());
        }
        let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let Some(m) = scan.monitors.iter_mut().find(|m| m.handle == handle) else {
            return Ok(());
        };
        let mut r = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut r).cast(),
            size_of::<RECT>() as u32,
        )?;
        let b = m.bounds;
        if r.right <= r.left
            || r.bottom <= r.top
            || (r.left <= b.left && r.top <= b.top && r.right >= b.right && r.bottom >= b.bottom)
        {
            return Ok(());
        }
        let mut now = 0;
        if IsWindow(Some(hwnd)).as_bool()
            && GetWindowThreadProcessId(hwnd, Some(&mut now)) == tid
            && pid == now
        {
            m.display.count += 1;
        }
        Ok(())
    }
}
