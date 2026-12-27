//! Temporary non-activating overlays. No capture of the desktop.
use nullshell_core::Rect;
use windows::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HSTRING, Result, w},
};

pub const TIMEOUT: usize = 48;
pub struct Hint {
    owner: HWND,
    panel: HWND,
    shade: HWND,
    instance: HINSTANCE,
}

impl Hint {
    pub fn new(owner: HWND) -> Result<Self> {
        // SAFETY: all three windows belong to the same UI thread. Both
        // overlays pass mouse events through and never activate.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: w!("NullShell.Hint"),
                lpfnWndProc: Some(paint),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let mut hint = Self {
                owner,
                instance,
                panel: HWND::default(),
                shade: HWND::default(),
            };
            let make = |alpha| -> Result<HWND> {
                let hwnd = CreateWindowExW(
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
                )?;
                if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
                Ok(hwnd)
            };
            hint.shade = make(78)?;
            hint.panel = make(240)?;
            Ok(hint)
        }
    }
    pub fn hide(&self) {
        // SAFETY: matching owned overlay HWNDs and timer.
        unsafe {
            let _ = KillTimer(Some(self.owner), TIMEOUT);
            let _ = ShowWindow(self.panel, SW_HIDE);
            let _ = ShowWindow(self.shade, SW_HIDE);
        }
    }
    pub fn show(&self, area: Rect, dpi: u32, text: &str, shade: Option<Rect>, timed: bool) {
        // SAFETY: SetWindowText copies the string synchronously. We only move
        // our own two temporary layered windows and preserve foreground focus.
        unsafe {
            let _ = KillTimer(Some(self.owner), TIMEOUT);
            let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE;
            if let Some(r) = shade {
                let _ = SetWindowPos(
                    self.shade,
                    Some(HWND_TOPMOST),
                    r.left,
                    r.top,
                    r.width() as i32,
                    r.height() as i32,
                    flags,
                );
            } else {
                let _ = ShowWindow(self.shade, SW_HIDE);
            }
            let width =
                ((text.chars().count() as i32 * 9 + 48) * dpi as i32 / 96).min(area.width() as i32);
            let _ = SetWindowTextW(self.panel, &HSTRING::from(text));
            let _ = SetWindowPos(
                self.panel,
                Some(HWND_TOPMOST),
                area.left + (area.width() as i32 - width) / 2,
                area.top + 16,
                width,
                36 * dpi as i32 / 96,
                flags,
            );
            let _ = InvalidateRect(Some(self.panel), None, false);
            if timed && SetTimer(Some(self.owner), TIMEOUT, 1200, None) == 0 {
                self.hide()
            }
        }
    }
}
impl Drop for Hint {
    fn drop(&mut self) {
        // SAFETY: dispose only successfully created windows before unregistering.
        unsafe {
            let _ = KillTimer(Some(self.owner), TIMEOUT);
            for hwnd in [self.panel, self.shade] {
                if !hwnd.is_invalid() {
                    let _ = DestroyWindow(hwnd);
                }
            }
            let _ = UnregisterClassW(w!("NullShell.Hint"), Some(self.instance));
        }
    }
}

unsafe extern "system" fn paint(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: DC and stock objects are borrowed only for the paint cycle.
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, &mut buf) as usize;
        let white = HBRUSH(GetStockObject(WHITE_BRUSH).0);
        let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
        FillRect(dc, &r, if len == 0 { white } else { black });
        if len > 0 {
            FrameRect(dc, &r, white);
            SetTextColor(dc, COLORREF(0xffffff));
            SetBkMode(dc, TRANSPARENT);
            let old = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
            DrawTextW(
                dc,
                &mut buf[..len],
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(dc, old);
        }
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}
