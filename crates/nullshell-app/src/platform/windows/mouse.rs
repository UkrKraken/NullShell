//! WH_MOUSE_LL is active only for the opted-in tiling session. The callback
//! does hit testing on cached geometries and queues work on the UI thread.
//! No keyboard hook, injection, input logging or remote process code.
use nullshell::config::Controls;
use nullshell_core::{Direction, Rect, WindowId};
use std::{cell::RefCell, collections::VecDeque};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::Result,
};

pub const READY: u32 = WM_APP + 92;
pub const CANCEL: usize = 49;
pub const HOVER: usize = 50;

#[derive(Clone, Copy)]
pub struct Target {
    pub hwnd: HWND,
    pub id: WindowId,
    pub rect: Rect,
    pub tiled: bool,
    pub screen: usize,
}
#[derive(Clone, Copy)]
pub enum Kind {
    Move,
    Resize,
    Gap(Direction),
}
#[derive(Clone, Copy)]
pub struct Drag {
    pub id: WindowId,
    pub kind: Kind,
    pub start: POINT,
}
#[derive(Clone, Copy)]
pub enum Input {
    Start(Drag),
    Motion(POINT),
    Release(POINT),
    Double(WindowId),
    Hover(Option<WindowId>),
}

#[derive(Default)]
struct State {
    owner: HWND,
    options: Controls,
    windows: Vec<Target>,
    events: VecDeque<Input>,
    up: Option<u32>,
    last: Option<(WindowId, u32, POINT)>,
    hover: Option<WindowId>,
    sent: bool,
}
thread_local! {static STATE:RefCell<State>=RefCell::default();}

pub struct Mouse(HHOOK);
impl Mouse {
    pub fn new(owner: HWND, options: &Controls) -> Result<Self> {
        // SAFETY: WH_MOUSE_LL runs in our process on this thread. No DLL is
        // injected. Remove the hook on this thread at session end.
        let hook = unsafe {
            SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(proc),
                Some(HINSTANCE(GetModuleHandleW(None)?.0)),
                0,
            )?
        };
        STATE.with_borrow_mut(|s| {
            s.owner = owner;
            s.options = options.clone();
        });
        Ok(Self(hook))
    }
    pub fn targets(&self, targets: Vec<Target>) {
        STATE.with_borrow_mut(|s| s.windows = targets);
    }
    pub fn take(&self) -> VecDeque<Input> {
        STATE.with_borrow_mut(|s| {
            s.sent = false;
            std::mem::take(&mut s.events)
        })
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        // SAFETY: thread-local ownership from new.
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
        STATE.with_borrow_mut(|s| *s = State::default());
    }
}

pub fn under(p: POINT) -> HWND {
    // SAFETY: transient handle, never retained as proof of identity.
    unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) }
}
fn pressed(key: VIRTUAL_KEY) -> bool {
    // SAFETY: only the current gesture modifiers/buttons are queried.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}
pub fn escape() -> bool {
    pressed(VK_ESCAPE)
}
pub fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    // SAFETY: the destination is live for the synchronous query.
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    Some(p)
}

impl State {
    fn post(&mut self, event: Input) -> bool {
        if self.owner.is_invalid() {
            return false;
        }
        // SAFETY: signal only, no user data or pointers in posted messages.
        if !self.sent
            && unsafe { PostMessageW(Some(self.owner), READY, WPARAM(0), LPARAM(0)) }.is_err()
        {
            return false;
        }
        self.sent = true;
        if let (Input::Motion(p), Some(Input::Motion(last))) = (event, self.events.back_mut()) {
            *last = p;
            return true;
        }
        if self.events.len() >= 64 {
            self.events.clear();
            self.up = None;
            return false;
        }
        self.events.push_back(event);
        true
    }
    fn gap(&self, p: POINT, root: HWND) -> Option<Drag> {
        for a in self.windows.iter().filter(|a| a.tiled) {
            let r = a.rect;
            let right = p.x >= r.right && (r.top..r.bottom).contains(&p.y);
            let bottom = p.y >= r.bottom && (r.left..r.right).contains(&p.x);
            if !(right || bottom) {
                continue;
            }
            for b in self
                .windows
                .iter()
                .filter(|b| b.tiled && b.screen == a.screen && a.id != b.id)
            {
                let t = b.rect;
                let side = if right && p.x < t.left && (t.top..t.bottom).contains(&p.y) {
                    Direction::Right
                } else if bottom && p.y < t.top && (t.left..t.right).contains(&p.x) {
                    Direction::Down
                } else {
                    continue;
                };
                // No intervening tile or unrelated window may be under the pointer.
                if self.windows.iter().any(|w| {
                    (w.rect.left..w.rect.right).contains(&p.x)
                        && (w.rect.top..w.rect.bottom).contains(&p.y)
                }) {
                    return None;
                }
                if root != a.hwnd && root != b.hwnd && !desktop(root) {
                    continue;
                }
                if self.windows.iter().any(|w| {
                    w.tiled
                        && w.screen == a.screen
                        && match side {
                            Direction::Right => {
                                w.rect.right > r.right
                                    && w.rect.right <= p.x
                                    && (w.rect.top..w.rect.bottom).contains(&p.y)
                            }
                            _ => {
                                w.rect.bottom > r.bottom
                                    && w.rect.bottom <= p.y
                                    && (w.rect.left..w.rect.right).contains(&p.x)
                            }
                        }
                }) {
                    continue;
                }
                return Some(Drag {
                    id: a.id,
                    kind: Kind::Gap(side),
                    start: p,
                });
            }
        }
        None
    }

    fn process(&mut self, msg: u32, info: &MSLLHOOKSTRUCT) -> bool {
        let p = info.pt;
        if let Some(up) = self.up {
            // An actual drag must not turn a second quick drag into a double click.
            if let Some((_, _, origin)) = self.last
                && (p.x.abs_diff(origin.x) >= 3 || p.y.abs_diff(origin.y) >= 3)
            {
                self.last = None;
            }
            if msg == up {
                self.up = None;
                self.post(Input::Release(p));
                return true;
            }
            if msg == WM_MOUSEMOVE {
                self.post(Input::Motion(p));
                return false;
            }
            if !matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
                return false;
            }
            self.up = None;
        }
        if self.windows.is_empty() {
            return false;
        }
        if msg == WM_MOUSEMOVE {
            if self.options.focus_follows_mouse
                && !pressed(VK_LBUTTON)
                && !pressed(VK_RBUTTON)
                && !pressed(VK_MENU)
            {
                let root = under(p);
                let hover = self.windows.iter().find(|t| t.hwnd == root).map(|t| t.id);
                if hover != self.hover {
                    self.hover = hover;
                    self.post(Input::Hover(hover));
                }
            }
            return false;
        }
        if !self.options.mouse
            || !matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN)
            || pressed(VK_CONTROL)
            || pressed(VK_SHIFT)
        {
            return false;
        }
        let left = msg == WM_LBUTTONDOWN;
        let alt = pressed(VK_MENU);
        if !alt && !(left && self.options.drag_gaps) {
            return false;
        }
        let root = under(p);
        let mut double = false;
        let drag = if alt {
            let Some(t) = self.windows.iter().find(|t| t.hwnd == root) else {
                return false;
            };
            if left
                && self.options.double_click
                && let Some((id, time, q)) = self.last
            {
                // SAFETY: read the user's system double-click thresholds.
                double = id == t.id
                    && unsafe {
                        info.time.wrapping_sub(time) <= GetDoubleClickTime()
                            && p.x.abs_diff(q.x) <= GetSystemMetrics(SM_CXDOUBLECLK) as u32
                            && p.y.abs_diff(q.y) <= GetSystemMetrics(SM_CYDOUBLECLK) as u32
                    };
            }
            self.last = (left && !double).then_some((t.id, info.time, p));
            Drag {
                id: t.id,
                kind: if left { Kind::Move } else { Kind::Resize },
                start: p,
            }
        } else {
            let Some(d) = self.gap(p, root) else {
                return false;
            };
            d
        };
        if !self.post(if double {
            Input::Double(drag.id)
        } else {
            Input::Start(drag)
        }) {
            return false;
        }
        self.up = Some(if left { WM_LBUTTONUP } else { WM_RBUTTONUP });
        true
    }
}
fn desktop(hwnd: HWND) -> bool {
    // SAFETY: shell desktop host only. Never eat clicks over arbitrary popups.
    unsafe {
        if hwnd == GetShellWindow() {
            return true;
        }
        let mut buf = [0u16; 32];
        let count = GetClassNameW(hwnd, &mut buf);
        count == 7 && buf[..7] == "WorkerW".encode_utf16().collect::<Vec<_>>()
    }
}
unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: only HC_ACTION carries an MSLLHOOKSTRUCT; never retain the pointer.
    unsafe {
        if code == 0
            && lp.0 != 0
            && STATE.with(|cell| {
                cell.try_borrow_mut()
                    .is_ok_and(|mut s| s.process(wp.0 as u32, &*(lp.0 as *const MSLLHOOKSTRUCT)))
            })
        {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
