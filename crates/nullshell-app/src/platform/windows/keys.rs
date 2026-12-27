pub use nullshell::bindings::Action;
use nullshell::config::{Config, Store};
use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};
pub struct Keys {
    owner: HWND,
    registered: Vec<(i32, Action)>,
    pub unavailable: Vec<String>,
}
impl Keys {
    pub fn register(owner: HWND, store: &Store, config: &Config) -> Self {
        let mut keys = Self {
            owner,
            registered: vec![],
            unavailable: vec![],
        };
        for b in &config.bindings {
            if b.action == Action::Decorations && !config.controls.decorations_toggle {
                continue;
            }
            let mods = HOT_KEY_MODIFIERS(b.flags) | MOD_NOREPEAT;
            // SAFETY: owner belongs to this thread. Only acquire free chords.
            match unsafe { RegisterHotKey(Some(owner), b.id, mods, b.vk) } {
                Ok(()) => keys.registered.push((b.id, b.action)),
                Err(e) => {
                    keys.unavailable.push(b.label.clone());
                    store.log("hotkey.conflict", e.code().0);
                }
            }
        }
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
