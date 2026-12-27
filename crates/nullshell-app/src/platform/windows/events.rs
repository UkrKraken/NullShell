//! Out-of-context callbacks only queue work. The owner drains once per burst.
use std::cell::RefCell;
use windows::Win32::{
    Foundation::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
use windows::core::{Error, Result};

pub const TIMER: usize = 42;
const LIMIT: usize = 256;
#[derive(Default)]
pub struct Pending {
    pub changed: Vec<HWND>,
    pub dragged: Vec<HWND>,
    pub rescan: bool,
}

#[derive(Default)]
struct Queue {
    owner: HWND,
    armed: bool,
    pending: Pending,
}

thread_local! { static QUEUE:RefCell<Queue>=RefCell::new(Queue::default()); }

unsafe extern "system" fn callback(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if hwnd.is_invalid() || object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    // SAFETY: these are read-only checks on an event HWND, which may already
    // have died. Destroy notifications are pruned using identity checks later.
    if event != EVENT_OBJECT_DESTROY && unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return;
    }
    QUEUE.with_borrow_mut(|q| {
        if q.owner.is_invalid() {
            return;
        }
        let p = &mut q.pending;
        if !p.changed.contains(&hwnd) {
            if p.changed.len() == LIMIT {
                p.rescan = true;
            } else {
                p.changed.push(hwnd);
            }
        }
        if matches!(event, EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND)
            && !p.dragged.contains(&hwnd)
            && p.dragged.len() < LIMIT
        {
            p.dragged.push(hwnd);
        }
        if !q.armed {
            // SAFETY: only the installing thread calls this callback. A single
            // timer bounds latency even if location changes never stop.
            unsafe {
                q.armed = SetTimer(Some(q.owner), TIMER, 55, None) != 0;
                if !q.armed {
                    q.armed =
                        PostMessageW(Some(q.owner), WM_TIMER, WPARAM(TIMER), LPARAM(0)).is_ok();
                }
            }
        }
    });
}

pub fn take() -> Pending {
    QUEUE.with_borrow_mut(|q| {
        if q.armed {
            // SAFETY: matching HWND and timer ID on the owning thread.
            unsafe {
                let _ = KillTimer(Some(q.owner), TIMER);
            }
            q.armed = false;
        }
        std::mem::take(&mut q.pending)
    })
}

pub struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    pub fn install(owner: HWND) -> Result<Self> {
        let mut hooks = Self(vec![]);
        QUEUE.with_borrow_mut(|q| q.owner = owner);
        for (start, end) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            // SAFETY: static callback in this process, no DLL or injection.
            let hook = unsafe {
                SetWinEventHook(
                    start,
                    end,
                    None,
                    Some(callback),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if hook.is_invalid() {
                return Err(Error::from_thread());
            }
            hooks.0.push(hook);
        }
        Ok(hooks)
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in self.0.drain(..) {
            // SAFETY: same thread and unique owned registration.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        take();
        QUEUE.with_borrow_mut(|q| *q = Queue::default());
    }
}
