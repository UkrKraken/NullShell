use nullshell::config::Store;
use nullshell_core::{Axis, Direction};
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

#[derive(Clone, Copy)]
pub enum Action {
    Pause,
    Focus(Direction),
    Swap(Direction),
    Grow(f64),
    Float,
    Split(Axis),
}

pub struct Keys {
    owner: HWND,
    registered: Vec<(i32, Action)>,
    pub unavailable: Vec<&'static str>,
}
impl Keys {
    pub fn register(owner: HWND, store: &Store) -> Self {
        let mut keys = Self {
            owner,
            registered: vec![],
            unavailable: vec![],
        };
        let mut id = 100;
        let mut bind = |label, key: VIRTUAL_KEY, shift, action| {
            id += 1;
            let mut mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            if shift {
                mods |= MOD_SHIFT;
            }
            // SAFETY: owned window on the message thread. Do not intercept
            // occupied combinations. Only successful registrations are released.
            match unsafe { RegisterHotKey(Some(owner), id, mods, u32::from(key.0)) } {
                Ok(()) => keys.registered.push((id, action)),
                Err(e) => {
                    keys.unavailable.push(label);
                    store.log("hotkey.conflict", e.code().0);
                }
            }
        };
        bind("Ctrl+Alt+Shift+Esc", VK_ESCAPE, true, Action::Pause);
        bind("Ctrl+Alt+Shift+P", VK_P, true, Action::Pause);
        for (vk, dir, name, swap) in [
            (VK_H, Direction::Left, "Ctrl+Alt+H", "Ctrl+Alt+Shift+H"),
            (VK_J, Direction::Down, "Ctrl+Alt+J", "Ctrl+Alt+Shift+J"),
            (VK_K, Direction::Up, "Ctrl+Alt+K", "Ctrl+Alt+Shift+K"),
            (VK_L, Direction::Right, "Ctrl+Alt+L", "Ctrl+Alt+Shift+L"),
        ] {
            bind(name, vk, false, Action::Focus(dir));
            bind(swap, vk, true, Action::Swap(dir));
        }
        bind("Ctrl+Alt+Space", VK_SPACE, false, Action::Float);
        bind("Ctrl+Alt+V", VK_V, false, Action::Split(Axis::Vertical));
        bind("Ctrl+Alt+B", VK_B, false, Action::Split(Axis::Horizontal));
        bind("Ctrl+Alt+=", VK_OEM_PLUS, false, Action::Grow(0.05));
        bind("Ctrl+Alt+-", VK_OEM_MINUS, false, Action::Grow(-0.05));
        keys
    }
    pub fn get(&self, id: i32) -> Option<Action> {
        self.registered
            .iter()
            .find(|entry| entry.0 == id)
            .map(|entry| entry.1)
    }
    pub fn can_pause(&self) -> bool {
        self.registered
            .iter()
            .any(|(_, a)| matches!(a, Action::Pause))
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        for &(id, _) in &self.registered {
            // SAFETY: release exactly the IDs we acquired on this thread.
            unsafe {
                let _ = UnregisterHotKey(Some(self.owner), id);
            }
        }
    }
}
