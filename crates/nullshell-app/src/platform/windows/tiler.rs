use super::{
    border::Border,
    chrome,
    events::{self, Hooks, Pending},
    hint::{self, Hint},
    keys::{Action, Keys},
    mouse::{self, Drag, Input, Kind, Mouse},
    native::{self, Window},
    snapshot::{self, Monitor},
};
use nullshell::{
    config::{Config, Store, pixels},
    layout::{Edit, Layout, Mode, drop_edit},
    strings as s,
};
use nullshell_core::{Axis, Direction, Rect, WindowId};
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};

/// Only exists between explicit opt-in and pause. No serialized "enabled"
/// state: the next process always starts with a passive tray.
pub struct Session {
    hooks: Option<Hooks>,
    owner: HWND,
    mouse: Option<Mouse>,
    hint: Option<Hint>,
    drag: Option<Drag>,
    hover: Option<WindowId>,
    last_active: Option<HWND>,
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
        let mut keys = Keys::register(owner, store, &config);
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
        let mouse = if config.controls.mouse || config.controls.focus_follows_mouse {
            Mouse::new(owner, &config.controls)
                .map_err(|e| {
                    store.log("mouse.unavailable", e.code().0);
                    keys.unavailable.push("Жесты мыши Windows".into());
                })
                .ok()
        } else {
            None
        };
        let hint = if config.controls.hints {
            Hint::new(owner)
                .map_err(|e| store.log("hint.unavailable", e.code().0))
                .ok()
        } else {
            None
        };
        let mut session = Self {
            owner,
            mouse,
            hint,
            drag: None,
            hover: None,
            last_active: None,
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

    pub fn conflicts(&self) -> &[String] {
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
            let managed = self
                .windows
                .iter()
                .find(|w| w.hwnd == hwnd && w.valid())
                .and_then(|w| w.last_target);
            let mut state = match snapshot::inspect_target(hwnd, &self.screens, managed) {
                Ok(state) => state,
                Err(e) => {
                    self.store.log("window.query_failed", e.code().0);
                    None
                }
            };
            if let Some(w) = self.windows.iter_mut().find(|w| w.hwnd == hwnd) {
                let manual = pending.dragged.contains(&hwnd)
                    && !w
                        .state
                        .as_ref()
                        .is_some_and(|s| self.layouts[s.screen].mode() == Mode::Floating);
                if manual || state.is_none() {
                    let was_marked = chrome::marked(hwnd);
                    w.reset_chrome();
                    if manual && was_marked {
                        state = snapshot::inspect(hwnd, &self.screens).ok().flatten();
                    }
                }
                let before = w.active_screen();
                let moved = w.state.as_ref().map(|s| s.outer) != state.as_ref().map(|s| s.outer);
                w.observe(state, manual);
                dirty |= before != w.active_screen() || (moved && before.is_some());
                continue;
            }
            let Some(mut state) = state else {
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
            // Restore our property left by an interrupted opt-in frame toggle.
            if chrome::marked(hwnd) {
                if !chrome::restore(hwnd) {
                    continue;
                }
                let Ok(Some(restored)) = snapshot::inspect(hwnd, &self.screens) else {
                    continue;
                };
                state = restored;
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
        let fg = native::foreground();
        let managed = self
            .windows
            .iter()
            .find(|w| w.hwnd == fg && w.valid())
            .and_then(|w| w.last_target);
        let paused = snapshot::fullscreen(fg, &self.screens, managed);
        if !paused && (dirty || self.suspended) {
            self.reflow();
        }
        if paused && !self.suspended {
            self.cancel();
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
                if layout.mode() == Mode::Floating {
                    for w in self
                        .windows
                        .iter_mut()
                        .filter(|w| w.active_screen() == Some(screen))
                    {
                        w.restore(&self.screens, &self.store);
                    }
                } else {
                    targets.extend(layout.tiles().iter().map(|t| (t.id, t.rect)));
                }
            }
            if !native::apply(&mut self.windows, &targets, &self.screens, &self.store) {
                break;
            }
        }
    }

    fn frame(&mut self) {
        let fg = native::foreground();
        if self
            .windows
            .iter()
            .any(|w| w.hwnd == fg && w.state.is_some())
        {
            self.last_active = Some(fg);
        }
        if let Some(mouse) = &self.mouse {
            let targets = self
                .windows
                .iter()
                .filter(|w| !w.blocked && !self.suspended)
                .filter_map(|w| {
                    let s = w.state.as_ref()?;
                    let r = s.frame;
                    let tiled = !w.floating
                        && !matches!(
                            self.layouts[s.screen].mode(),
                            Mode::Floating | Mode::Monocle
                        );
                    Some(mouse::Target {
                        hwnd: w.hwnd,
                        id: w.id,
                        screen: s.screen,
                        tiled,
                        rect: Rect::new(r.left, r.top, r.right, r.bottom),
                    })
                })
                .collect();
            mouse.targets(targets);
        }
        let Some(border) = self.border.as_mut() else {
            return;
        };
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

    fn show(&self, screen: usize, label: &str, shade: Option<Rect>, timed: bool) {
        let display = self.screens[screen].display;
        if let Some(h) = &self.hint {
            h.show(display.area, display.dpi, label, shade, timed);
        }
    }
    pub fn menu_action(&mut self, action: Action) {
        if let Some(hwnd) = self.last_active {
            self.act(action, hwnd)
        }
    }
    pub fn act(&mut self, action: Action, hwnd: HWND) {
        self.cancel();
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
        let Some(state) = &w.state else { return };
        let screen = state.screen;
        let layout = &mut self.layouts[screen];
        let id = w.id;
        let mut label = String::new();
        let mut shade = None;
        let ok = match action {
            Action::Pause => return,
            Action::Float => {
                if layout.pinned(id) || layout.mode() == Mode::Floating {
                    false
                } else {
                    w.floating = !w.floating;
                    if w.floating {
                        w.restore(&self.screens, &self.store);
                        label = "Свободное окно".into();
                    }
                    true
                }
            }
            Action::View(mode) => {
                let ok = layout.edit(Edit::Mode(mode));
                label = format!("{:?}", layout.mode());
                ok
            }
            Action::Undo => layout.undo(),
            _ if w.floating => false,
            Action::Decorations => {
                let changed = self.config.controls.decorations_toggle
                    && layout.mode() != Mode::Floating
                    && w.toggle_chrome();
                if changed && let Some(frame) = &mut self.border {
                    let _ = frame.update(None);
                }
                changed
            }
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
                layout.edit(Edit::Swap(id, to))
            }
            Action::Grow(delta) => layout.edit(Edit::Grow(id, delta)),
            Action::Edge(side, sign) => {
                let step = pixels(
                    self.config.controls.edge_step,
                    self.screens[screen].display.dpi,
                ) as i32;
                layout.edit(Edit::Edge(id, side, sign * step))
            }
            Action::Split(axis) => {
                if layout.pinned(id) || matches!(layout.mode(), Mode::Floating | Mode::Monocle) {
                    false
                } else {
                    self.next_split = Some((id, axis));
                    let vertical = axis == Axis::Vertical;
                    label = if vertical {
                        "Следующее окно справа"
                    } else {
                        "Следующее окно снизу"
                    }
                    .into();
                    shade = layout.tile(id).map(|mut r| {
                        if vertical {
                            r.left += (self.config.ratio.get() * f64::from(r.width())) as i32;
                        } else {
                            r.top += (self.config.ratio.get() * f64::from(r.height())) as i32;
                        }
                        r
                    });
                    true
                }
            }
            Action::Orient(axis) => {
                self.next_split = None;
                label = if axis == Axis::Vertical {
                    "Слева и справа"
                } else {
                    "Сверху и снизу"
                }
                .into();
                layout.edit(Edit::Orient(id, axis))
            }
            Action::Lock => {
                let ok = layout.edit(Edit::Lock(id));
                label = if layout.pinned(id) {
                    "Окно закреплено"
                } else {
                    "Закрепление снято"
                }
                .into();
                ok
            }
            Action::Balance => layout.edit(Edit::Balance),
            Action::Rotate => layout.edit(Edit::Rotate),
            Action::Mirror => layout.edit(Edit::Mirror),
            Action::Save(slot) => {
                label = format!("Профиль {slot} сохранён");
                self.store.save_profile(slot, &layout.save()).is_ok()
            }
            Action::Load(slot) => {
                label = format!("Профиль {slot} загружен");
                self.store
                    .profile(slot)
                    .is_some_and(|text| layout.load(&text))
            }
        };
        if ok {
            self.reflow();
            self.frame();
            if !label.is_empty() {
                self.show(screen, &label, shade, true);
            }
        } else {
            let why = match action {
                Action::Decorations => "Не удалось отделить заголовок окна",
                Action::Load(_) => "Проверьте профиль, число и размеры окон",
                Action::Save(_) => "Не удалось записать профиль",
                Action::Undo => "Нет изменений для отмены",
                Action::Edge(..) | Action::Grow(_) => "Граница экрана, минимум или закрепление",
                Action::Orient(_) if layout.tiles().len() == 1 => "Для разделения нужны два окна",
                _ => "Действие недоступно в этой раскладке",
            };
            self.show(screen, why, None, true);
        }
    }

    fn timer_stop(&self, id: usize) {
        // SAFETY: this UI thread owns all gesture timers.
        unsafe {
            let _ = KillTimer(Some(self.owner), id);
        }
    }
    fn cancel(&mut self) {
        self.drag = None;
        self.hover = None;
        self.timer_stop(mouse::CANCEL);
        self.timer_stop(mouse::HOVER);
        if let Some(h) = &self.hint {
            h.hide();
        }
    }
    pub fn timer(&mut self, id: usize) {
        match id {
            hint::TIMEOUT => {
                if let Some(h) = &self.hint {
                    h.hide();
                }
            }
            mouse::CANCEL => {
                if mouse::escape() || self.drag.is_none() {
                    self.cancel()
                }
            }
            mouse::HOVER => {
                self.timer_stop(id);
                if self.drag.is_none()
                    && !self.suspended
                    && let Some(target) = self.hover.take()
                    && let Some(w) = self
                        .windows
                        .iter()
                        .find(|w| w.id == target && w.state.is_some())
                    && mouse::cursor().is_some_and(|p| mouse::under(p) == w.hwnd)
                    && native::foreground() != w.hwnd
                {
                    w.focus(&self.store);
                }
            }
            _ => {}
        }
    }

    pub fn input(&mut self) {
        let Some(mouse) = &self.mouse else { return };
        let events = mouse.take();
        for event in events {
            if self.suspended {
                continue;
            }
            match event {
                Input::Hover(id) => {
                    self.hover = id;
                    self.timer_stop(mouse::HOVER);
                    if id.is_some() {
                        // SAFETY: short one-shot dwell, stopped in timer().
                        unsafe {
                            SetTimer(Some(self.owner), mouse::HOVER, 180, None);
                        }
                    }
                }
                Input::Start(drag) => {
                    self.cancel();
                    self.drain();
                    if self.suspended {
                        continue;
                    }
                    if let Some(w) = self.windows.iter().find(|w| w.id == drag.id && w.valid()) {
                        w.focus(&self.store);
                        self.drag = Some(drag);
                        // SAFETY: poll only Esc during an actual gesture.
                        if unsafe { SetTimer(Some(self.owner), mouse::CANCEL, 20, None) } == 0 {
                            self.cancel();
                        }
                    }
                }
                Input::Double(id) => {
                    self.cancel();
                    if let Some(w) = self.windows.iter().find(|w| w.id == id) {
                        let hwnd = w.hwnd;
                        w.focus(&self.store);
                        self.act(Action::View(Mode::Monocle), hwnd);
                    }
                }
                Input::Motion(p) | Input::Release(p) => {
                    let Some(drag) = self.drag else { continue };
                    let release = matches!(event, Input::Release(_));
                    if mouse::escape() {
                        self.cancel();
                        continue;
                    }
                    if release {
                        self.cancel();
                        self.drain();
                    }
                    if !self.suspended {
                        self.gesture(drag, p, release);
                    }
                }
            }
        }
    }

    fn gesture(&mut self, drag: Drag, p: POINT, release: bool) {
        let Some(w) = self
            .windows
            .iter_mut()
            .find(|w| w.id == drag.id && !w.blocked && w.valid())
        else {
            return;
        };
        let Some(state) = &w.state else { return };
        let screen = state.screen;
        let layout = &mut self.layouts[screen];
        let id = w.id;
        let dx = p.x - drag.start.x;
        let dy = p.y - drag.start.y;
        let mut label = "Переместите в центр или к краю";
        let mut target = None;
        if dx.abs().max(dy.abs()) < 3 {
            if let Some(h) = &self.hint {
                h.hide();
            }
            return;
        }
        if w.floating || layout.mode() == Mode::Floating {
            let a = self.screens[screen].display.area;
            let r = state.outer;
            let rect = match drag.kind {
                Kind::Move => {
                    let width = r.right - r.left;
                    let height = r.bottom - r.top;
                    let left = (r.left + dx)
                        .clamp(a.left - width + 32, (a.right - 32).max(a.left - width + 32));
                    let top = (r.top + dy).clamp(a.top, (a.bottom - 32).max(a.top));
                    Rect::new(left, top, left + width, top + height)
                }
                _ => Rect::new(
                    r.left,
                    r.top,
                    (r.right + dx)
                        .min(a.right)
                        .max(r.left.saturating_add_unsigned(w.min.width)),
                    (r.bottom + dy)
                        .min(a.bottom)
                        .max(r.top.saturating_add_unsigned(w.min.height)),
                ),
            };
            label = "Свободное окно";
            target = Some(rect);
            if release {
                w.free_position(rect);
            }
        } else if !layout.pinned(id) && layout.mode() != Mode::Monocle {
            let edit = match drag.kind {
                Kind::Move => layout
                    .tiles()
                    .iter()
                    .find_map(|&t| drop_edit(id, t, p.x, p.y)),
                Kind::Resize | Kind::Gap(_) => {
                    let Some(r) = layout.tile(id) else { return };
                    let edge = match drag.kind {
                        Kind::Gap(side) => side,
                        _ => {
                            let mut side = if dx.abs() >= dy.abs() {
                                if drag.start.x.abs_diff(r.left) < drag.start.x.abs_diff(r.right) {
                                    Direction::Left
                                } else {
                                    Direction::Right
                                }
                            } else if drag.start.y.abs_diff(r.top) < drag.start.y.abs_diff(r.bottom)
                            {
                                Direction::Up
                            } else {
                                Direction::Down
                            };
                            if layout.neighbor(id, side).is_none() {
                                side = match side {
                                    Direction::Left => Direction::Right,
                                    Direction::Right => Direction::Left,
                                    Direction::Up => Direction::Down,
                                    Direction::Down => Direction::Up,
                                };
                            }
                            side
                        }
                    };
                    let delta = if edge.axis() == Axis::Vertical {
                        dx
                    } else {
                        dy
                    };
                    Some(Edit::Edge(
                        id,
                        edge,
                        if edge.leading() { -delta } else { delta },
                    ))
                }
            };
            if let Some(edit) = edit {
                if release {
                    if layout.edit(edit) {
                        self.reflow();
                        self.frame();
                    }
                    return;
                }
                target = layout.preview(edit, id);
                label = match edit {
                    _ if target.is_none() => "Перемещение недоступно",
                    Edit::Swap(..) => "Обмен",
                    Edit::Edge(..) => "Размер",
                    _ => "Разделение",
                };
            }
        } else {
            label = "Закрепление или Monocle"
        }
        if !release {
            self.show(screen, label, target, false);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.mouse.take();
        self.cancel();
        self.hint.take();
        self.hooks.take();
        self.border.take();
        for w in &mut self.windows {
            w.restore(&self.screens, &self.store);
        }
    }
}
