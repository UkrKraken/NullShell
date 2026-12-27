//! One non-activating, click-through frame owned entirely by NullShell.
use windows::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, Result, w},
};

pub struct Border {
    hwnd: HWND,
    instance: HINSTANCE,
    shown: Option<(RECT, i32)>,
}

impl Border {
    pub fn new(rgb: u32) -> Result<Self> {
        // SAFETY: a process-local class owns the brush after registration.
        // On creation failure unregistering the class releases the brush.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let brush = CreateSolidBrush(COLORREF(rgb.swap_bytes() >> 8));
            if brush.is_invalid() {
                return Err(Error::from_thread());
            }
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: w!("NullShell.FocusFrame"),
                lpfnWndProc: Some(procedure),
                hbrBackground: brush,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                let e = Error::from_thread();
                let _ = DeleteObject(brush.into());
                return Err(e);
            }
            let hwnd = match CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                class.lpszClassName,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = UnregisterClassW(class.lpszClassName, Some(instance));
                    return Err(e);
                }
            };
            let border = Self {
                hwnd,
                instance,
                shown: None,
            };
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            Ok(border)
        }
    }

    pub fn update(&mut self, frame: Option<(RECT, i32)>) -> Result<()> {
        if self.shown == frame {
            return Ok(());
        }
        // SAFETY: only the small owned overlay is moved. On success the
        // system takes ownership of the ring. Never make it system-topmost.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            self.shown = None;
            let Some((r, t)) = frame else {
                return Ok(());
            };
            let w = r.right - r.left + 2 * t;
            let h = r.bottom - r.top + 2 * t;
            let ring = CreateRectRgn(0, 0, w, h);
            let hole = CreateRectRgn(t, t, w - t, h - t);
            let ok = !ring.is_invalid()
                && !hole.is_invalid()
                && CombineRgn(Some(ring), Some(ring), Some(hole), RGN_DIFF).0 != 0;
            let _ = DeleteObject(hole.into());
            if !ok || SetWindowRgn(self.hwnd, Some(ring), true) == 0 {
                let _ = DeleteObject(ring.into());
                return Err(Error::from_thread());
            }
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOP),
                r.left - t,
                r.top - t,
                w,
                h,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )?;
            self.shown = frame;
            Ok(())
        }
    }
}
impl Drop for Border {
    fn drop(&mut self) {
        // SAFETY: sole owner on the creating UI thread.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(w!("NullShell.FocusFrame"), Some(self.instance));
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: pass the original messages to the system default procedure.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
