//! Borrowed top-level windows. No pointers into either process are stored in
//! a window property: the value is only a non-zero per-session generation.
use super::snapshot::{self, Monitor, Observed};
use nullshell::{config::Config, config::Store};
use nullshell_core::{Rect, Size, WindowId};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{HiDpi::GetSystemMetricsForDpi, WindowsAndMessaging::*},
    },
    core::{Error, HSTRING, PWSTR, Result, w},
};

pub fn foreground() -> HWND {
    // SAFETY: a borrowed snapshot, never owned by this process.
    unsafe { GetForegroundWindow() }
}

pub fn test_window(hwnd: HWND, pid: u32) -> bool {
    // SAFETY: CI can only opt in windows tagged by the fixture process.
    unsafe {
        let mut current = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut current)) != 0
            && current == pid
            && GetPropW(hwnd, w!("NullShell.TestFixture")).0 as usize == 1
    }
}

pub fn allowed(pid: u32, config: &Config) -> Result<bool> {
    // SAFETY: read the executable basename only, no remote memory access.
    // Close the handle before propagating the query result.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let query = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        CloseHandle(process)?;
        query?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = path.rsplit('\\').next().unwrap_or("").to_lowercase();
        Ok(!matches!(
            name.as_str(),
            "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "searchapp.exe"
                | "searchhost.exe"
                | "textinputhost.exe"
                | "lockapp.exe"
                | "gamebar.exe"
                | "gamebarftserver.exe"
                | "sihost.exe"
                | "systemsettings.exe"
                | "taskmgr.exe"
                | "nullshell.exe"
        ) && !config.exclude.contains(&name))
    }
}

pub struct Window {
    pub hwnd: HWND,
    pub id: WindowId,
    pid: u32,
    tid: u32,
    property: HSTRING,
    pub min: Size,
    pub state: Option<Observed>,
    pub floating: bool,
    pub blocked: bool,
    original: Option<WINDOWPLACEMENT>,
    plain: bool,
    pub(super) last_target: Option<Rect>,
}

fn minimum(hwnd: HWND, dpi: u32) -> Result<Size> {
    // SAFETY: a synchronous, bounded system message. Windows marshals
    // MINMAXINFO across processes. No pointer is passed asynchronously.
    unsafe {
        let mut info = MINMAXINFO::default();
        info.ptMinTrackSize.x = GetSystemMetricsForDpi(SM_CXMINTRACK, dpi);
        info.ptMinTrackSize.y = GetSystemMetricsForDpi(SM_CYMINTRACK, dpi);
        let ok = SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(std::ptr::from_mut(&mut info) as isize),
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            60,
            None,
        );
        if ok.0 == 0 {
            return Err(Error::from_thread());
        }
        Ok(Size {
            width: info.ptMinTrackSize.x.max(1) as u32,
            height: info.ptMinTrackSize.y.max(1) as u32,
        })
    }
}

fn owner(hwnd: HWND, pid: u32, tid: u32) -> bool {
    let mut current = 0;
    // SAFETY: identity queries do not retain a reference to the HWND.
    unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && GetWindowThreadProcessId(hwnd, Some(&mut current)) == tid
            && current == pid
    }
}

impl Window {
    pub fn claim(hwnd: HWND, id: WindowId, state: Observed, dpi: u32) -> Result<Self> {
        let min = minimum(hwnd, dpi)?;
        let property = HSTRING::from(format!("NullShell.BSP.{}", std::process::id()));
        // SAFETY: tag only verified, responsive windows. A new window that
        // reuses this HWND in the same process will not inherit our marker.
        unsafe {
            if !owner(hwnd, state.pid, state.tid) || !GetPropW(hwnd, &property).0.is_null() {
                return Err(Error::empty());
            }
            SetPropW(hwnd, &property, Some(HANDLE(id.0 as usize as *mut _)))?;
        }
        Ok(Self {
            hwnd,
            id,
            pid: state.pid,
            tid: state.tid,
            property,
            min,
            state: Some(state),
            floating: false,
            blocked: false,
            original: None,
            plain: false,
            last_target: None,
        })
    }

    pub fn valid(&self) -> bool {
        // SAFETY: compare opaque generation values, never dereference them.
        owner(self.hwnd, self.pid, self.tid)
            && unsafe { GetPropW(self.hwnd, &self.property).0 as usize == self.id.0 as usize }
    }

    pub fn active_screen(&self) -> Option<usize> {
        if self.blocked || self.floating {
            return None;
        }
        self.state.as_ref().map(|s| s.screen)
    }

    pub fn observe(&mut self, state: Option<Observed>, manual: bool) {
        if manual {
            self.floating = true;
            self.original = None;
        }
        if manual || state.is_none() {
            self.last_target = None;
        }
        self.state = state;
    }

    pub fn focus(&self, store: &Store) {
        // SAFETY: never bypass foreground activation restrictions.
        if self.valid() && !unsafe { SetForegroundWindow(self.hwnd) }.as_bool() {
            store.log("focus.denied", 0);
        }
    }

    pub fn toggle_chrome(&mut self) -> bool {
        if !self.valid() {
            return false;
        }
        let ok = chrome(self.hwnd, self.plain);
        if ok {
            self.plain = !self.plain;
            self.last_target = None;
        }
        ok
    }
    pub fn reset_chrome(&mut self) {
        if self.plain && self.valid() && chrome(self.hwnd, true) {
            self.plain = false;
            self.last_target = None;
        }
    }
    pub fn free_position(&mut self, r: Rect) -> bool {
        if !self.valid() {
            return false;
        }
        // SAFETY: move only a responsive, visible window explicitly dragged
        // by the user. Never raise it or change its show state.
        unsafe {
            if IsHungAppWindow(self.hwnd).as_bool()
                || !IsWindowVisible(self.hwnd).as_bool()
                || IsZoomed(self.hwnd).as_bool()
                || IsIconic(self.hwnd).as_bool()
            {
                return false;
            }
            let ok = SetWindowPos(
                self.hwnd,
                None,
                r.left,
                r.top,
                r.width() as i32,
                r.height() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            )
            .is_ok();
            if ok {
                self.original = None;
                self.last_target = None;
            }
            ok
        }
    }
    pub fn restore(&mut self, screens: &[Monitor], store: &Store) {
        let managed = self.last_target.take();
        self.reset_chrome();
        let Some(mut p) = self.original.take() else {
            return;
        };
        if !self.valid() {
            return;
        }
        // SAFETY: restore workspace coordinates to the same HWND generation
        // only. Never show hidden windows or tear an app out of fullscreen.
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool()
                || IsHungAppWindow(self.hwnd).as_bool()
                || snapshot::fullscreen(self.hwnd, screens, managed)
            {
                store.log("restore.skipped", 0);
                return;
            }
            p.showCmd = if IsIconic(self.hwnd).as_bool() {
                SW_SHOWMINNOACTIVE
            } else if IsZoomed(self.hwnd).as_bool() {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNOACTIVATE
            }
            .0 as u32;
            if let Err(e) = SetWindowPlacement(self.hwnd, &p) {
                store.log("restore.failed", e.code().0);
            }
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.reset_chrome();
        if self.valid() {
            // SAFETY: remove only our property, never close the foreign HWND.
            unsafe {
                let _ = RemovePropW(self.hwnd, &self.property);
            }
        }
    }
}

// DWM reports visible bounds, while DeferWindowPos takes the outer rectangle
// including invisible resize handles. Calculate all edges separately.
fn outer_target(s: &Observed, t: Rect) -> RECT {
    let (o, f) = (s.outer, s.frame);
    RECT {
        left: t.left.saturating_add(o.left.saturating_sub(f.left)),
        top: t.top.saturating_add(o.top.saturating_sub(f.top)),
        right: t.right.saturating_add(o.right.saturating_sub(f.right)),
        bottom: t.bottom.saturating_add(o.bottom.saturating_sub(f.bottom)),
    }
}

pub(super) fn near(frame: RECT, t: Rect) -> bool {
    frame.left.abs_diff(t.left) <= 2
        && frame.top.abs_diff(t.top) <= 2
        && frame.right.abs_diff(t.right) <= 2
        && frame.bottom.abs_diff(t.bottom) <= 2
}

pub fn apply(
    windows: &mut [Window],
    targets: &[(WindowId, Rect)],
    screens: &[Monitor],
    store: &Store,
) -> bool {
    let mut moves = vec![];
    let mut changed = false;
    for (index, win) in windows.iter_mut().enumerate() {
        let Some((_, target)) = targets.iter().find(|t| t.0 == win.id) else {
            continue;
        };
        if !win.valid() {
            continue;
        }
        let Ok(Some(now)) = snapshot::inspect_target(win.hwnd, screens, win.last_target) else {
            win.observe(None, false);
            changed = true;
            continue;
        };
        if near(now.frame, *target) {
            win.state = Some(now);
            continue;
        }
        // Never fight an application that enforces its own dimensions.
        if win.last_target == Some(*target) {
            win.observe(Some(now), true);
            store.log("tile.external_change", 0);
            changed = true;
            continue;
        }
        // SAFETY: skip hung windows before any synchronous positioning call.
        if unsafe { IsHungAppWindow(win.hwnd) }.as_bool() {
            win.blocked = true;
            store.log("tile.hung", 0);
            changed = true;
            continue;
        }
        let rect = outer_target(&now, *target);
        win.original.get_or_insert(now.placement);
        win.state = Some(now);
        moves.push((index, *target, rect));
    }
    if moves.is_empty() {
        return changed;
    }
    // SAFETY: batch contains only verified top-level windows on this desktop.
    // Each successful defer replaces the HDWP. A failed defer invalidates
    // the whole batch and must not be followed by EndDeferWindowPos.
    let result = (|| -> Result<()> {
        unsafe {
            let mut batch = BeginDeferWindowPos(moves.len() as i32)?;
            for &(idx, _, r) in &moves {
                let win = &windows[idx];
                if !win.valid()
                    || IsIconic(win.hwnd).as_bool()
                    || IsZoomed(win.hwnd).as_bool()
                    || !IsWindowVisible(win.hwnd).as_bool()
                {
                    continue;
                }
                batch = DeferWindowPos(
                    batch,
                    win.hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right.saturating_sub(r.left).max(1),
                    r.bottom.saturating_sub(r.top).max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                )?;
            }
            EndDeferWindowPos(batch)
        }
    })();
    if let Err(e) = result {
        store.log("tile.batch_failed", e.code().0);
    }
    for (idx, target, _) in moves {
        let win = &mut windows[idx];
        if !win.valid() {
            continue;
        }
        let state = snapshot::inspect_target(win.hwnd, screens, Some(target))
            .ok()
            .flatten();
        if state.as_ref().is_some_and(|s| near(s.frame, target)) {
            win.last_target = Some(target);
        } else if state.is_some() {
            win.blocked = true;
            win.restore(screens, store);
            store.log("tile.refused", 0);
            changed = true;
        } else {
            changed = true;
        }
        win.observe(state, false);
    }
    changed
}

// The property belongs to the current HWND lifetime and survives a manager
// crash. Only the two original standard frame bits are ever restored.
const MASK: u32 = WS_CAPTION.0 | WS_THICKFRAME.0;
pub fn stripped(hwnd: HWND) -> bool {
    // SAFETY: property values are opaque integers, never pointers.
    unsafe { GetPropW(hwnd, w!("NullShell.StandardFrame.v1")).0 as usize == MASK as usize }
}
pub fn chrome(hwnd: HWND, restore: bool) -> bool {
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
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED;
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
        true
    }
}
