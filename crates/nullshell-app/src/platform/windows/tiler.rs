use super::{
    border::Border,
    events::{self, Hooks, Pending},
    keys::{Action, Keys},
    native::{self, Window},
    snapshot::{self, Monitor},
};
use nullshell::{
    config::{Config, Store, pixels},
    layout::Layout,
    strings as s,
};
use nullshell_core::{Axis, WindowId};
use windows::Win32::Foundation::HWND;

/// Only exists between explicit opt-in and pause. No serialized "enabled"
/// state: the next process always starts with a passive tray.
pub struct Session {
    hooks: Option<Hooks>,
    keys: Keys,
    border: Option<Border>,
    screens: Vec<Monitor>,
    layouts: Vec<Layout>,
    windows: Vec<Window>,
    next_id: u64,
    next_split: Option<(WindowId, Axis)>,
    config: Config,
    store: Store,
    fixture: Option<u32>,
    suspended: bool,
}

impl Session {
    pub fn start(
        owner: HWND,
        config: Config,
        store: &Store,
        fixture: Option<u32>,
    ) -> Result<Self, String> {
        let keys = Keys::register(owner, store);
        if !keys.can_pause() {
            return Err(s::NO_PAUSE.into());
        }
        let hooks = Hooks::install(owner).map_err(|e| e.to_string())?;
        let screens = snapshot::monitors().map_err(|e| e.to_string())?;
        let layouts = screens
            .iter()
            .map(|m| Layout::new(m.display.area, config.gaps(m.display.dpi)))
            .collect();
        let initial = snapshot::windows().map_err(|e| e.to_string())?;
        let border = if config.border_width > 0 {
            Border::new(config.border_color)
                .map_err(|e| store.log("frame.unavailable", e.code().0))
                .ok()
        } else {
            None
        };
        let mut session = Self {
            hooks: Some(hooks),
            keys,
            border,
            screens,
            layouts,
            windows: vec![],
            next_id: 1,
            next_split: None,
            config,
            store: Store {
                directory: store.directory.clone(),
            },
            fixture,
            suspended: false,
        };
        session.sync(Pending {
            changed: initial.into_iter().rev().collect(),
            ..Pending::default()
        });
        Ok(session)
    }

    pub fn conflicts(&self) -> &[&'static str] {
        &self.keys.unavailable
    }
    pub fn binding(&self, id: i32) -> Option<Action> {
        self.keys.get(id)
    }

    pub fn drain(&mut self) {
        self.sync(events::take());
    }

    fn sync(&mut self, pending: Pending) {
        let mut dirty = false;
        self.windows.retain(|w| {
            let valid = w.valid();
            dirty |= !valid;
            valid
        });
        let handles = if pending.rescan {
            snapshot::windows().unwrap_or(pending.changed)
        } else {
            pending.changed
        };
        for hwnd in handles {
            if self
                .fixture
                .is_some_and(|pid| !native::test_window(hwnd, pid))
            {
                continue;
            }
            let state = match snapshot::inspect(hwnd, &self.screens) {
                Ok(state) => state,
                Err(e) => {
                    self.store.log("window.query_failed", e.code().0);
                    None
                }
            };
            if let Some(w) = self.windows.iter_mut().find(|w| w.hwnd == hwnd) {
                let manual = pending.dragged.contains(&hwnd);
                let before = w.active_screen();
                let moved = w.state.as_ref().map(|s| s.outer) != state.as_ref().map(|s| s.outer);
                w.observe(state, manual);
                dirty |= before != w.active_screen() || (moved && before.is_some());
                continue;
            }
            let Some(state) = state else {
                continue;
            };
            if pending.dragged.contains(&hwnd) {
                continue;
            }
            match native::allowed(state.pid, &self.config) {
                Ok(false) => continue,
                Err(e) => {
                    self.store.log("process.inaccessible", e.code().0);
                    continue;
                }
                Ok(true) => {}
            }
            let dpi = self.screens[state.screen].display.dpi;
            let id = WindowId(self.next_id);
            self.next_id += 1;
            match Window::claim(hwnd, id, state, dpi) {
                Ok(w) => {
                    self.windows.push(w);
                    dirty = true;
                }
                Err(e) => self.store.log("window.inaccessible", e.code().0),
            }
        }
        let paused = snapshot::fullscreen(native::foreground(), &self.screens);
        if !paused && (dirty || self.suspended) {
            self.reflow();
        }
        self.suspended = paused;
        self.frame();
    }

    fn reflow(&mut self) {
        // Each failed admission or geometry refusal removes at least one
        // window from the active set. Never retry a refused move in a loop.
        for _ in 0..=self.windows.len() {
            let mut targets = vec![];
            for (screen, layout) in self.layouts.iter_mut().enumerate() {
                layout.retain(|id| {
                    self.windows
                        .iter()
                        .any(|w| w.id == id && w.active_screen() == Some(screen))
                });
                for w in self
                    .windows
                    .iter_mut()
                    .filter(|w| w.active_screen() == Some(screen))
                {
                    if layout.tiles().iter().any(|t| t.id == w.id) {
                        continue;
                    }
                    let split = self
                        .next_split
                        .filter(|(key, _)| layout.tiles().iter().any(|t| t.id == *key));
                    if !layout.admit(w.id, w.min, &self.config, split) {
                        self.store.log("tile.not_enough_space", 0);
                        w.floating = true;
                        w.restore(&self.screens, &self.store);
                    } else if split.is_some() {
                        self.next_split = None;
                    }
                }
                targets.extend(layout.tiles().iter().map(|t| (t.id, t.rect)));
            }
            if !native::apply(&mut self.windows, &targets, &self.screens, &self.store) {
                break;
            }
        }
    }

    fn frame(&mut self) {
        let Some(border) = self.border.as_mut() else {
            return;
        };
        let fg = native::foreground();
        let frame = self
            .windows
            .iter()
            .find(|w| w.hwnd == fg && !self.suspended && w.active_screen().is_some() && w.valid())
            .and_then(|w| w.state.as_ref())
            .map(|s| {
                (
                    s.frame,
                    pixels(self.config.border_width, self.screens[s.screen].display.dpi) as i32,
                )
            });
        if let Err(e) = border.update(frame) {
            self.store.log("frame.failed", e.code().0);
        }
    }

    pub fn act(&mut self, action: Action, hwnd: HWND) {
        self.drain();
        if self.suspended {
            return;
        }
        let Some(w) = self
            .windows
            .iter_mut()
            .find(|w| w.hwnd == hwnd && w.valid() && !w.blocked)
        else {
            return;
        };
        let Some(state) = &w.state else {
            return;
        };
        let layout = &mut self.layouts[state.screen];
        let id = w.id;
        match action {
            Action::Float => {
                w.floating = !w.floating;
                if w.floating {
                    w.restore(&self.screens, &self.store);
                }
            }
            _ if w.floating => return,
            Action::Focus(direction) | Action::Swap(direction) => {
                let Some(to) = layout.neighbor(id, direction) else {
                    return;
                };
                if matches!(action, Action::Focus(_)) {
                    if let Some(target) = self.windows.iter().find(|other| other.id == to) {
                        target.focus(&self.store);
                    }
                    return;
                }
                layout.swap(id, to);
            }
            Action::Grow(delta) => layout.grow(id, delta),
            Action::Split(axis) => {
                self.next_split = Some((id, axis));
                return;
            }
            Action::Pause => return,
        }
        self.reflow();
        self.frame();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.hooks.take();
        self.border.take();
        for w in &mut self.windows {
            w.restore(&self.screens, &self.store);
        }
    }
}
