mod border;
mod chrome;
mod events;
mod hint;
mod keys;
mod mouse;
mod native;
mod render;
mod shell;
mod snapshot;
mod tiler;

use nullshell::{
    config::{Config, Store},
    preview::{Display, Preview},
    scene::{Hit, Scene, View},
    strings as s,
};
use std::cell::{Cell, OnceCell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::D2D_SIZE_U, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY},
            WindowsAndMessaging::*,
        },
    },
    core::{Error, HSTRING, Result, w},
};

struct Model {
    config: Config,
    displays: Vec<Display>,
    current: usize,
    preview: Preview,
    hover: Option<Hit>,
    scene: Scene,
    scale: f32,
}

impl Model {
    fn rebuild(&mut self, demo: bool) {
        let display = if demo {
            Display::example()
        } else {
            self.displays[self.current]
        };
        self.preview = Preview::new(display, demo, self.config.clone());
        self.hover = None;
    }

    fn draw(&mut self, pixels: D2D_SIZE_U, dpi: u32) {
        let w = pixels.width as f32;
        let h = pixels.height as f32;
        self.scale = (dpi as f32 / 96.).min(w / 530.).min(h / 350.);
        self.scene = Scene::build(
            View {
                preview: &self.preview,
                theme: self.config.theme,
                monitor: self.current,
                monitors: self.displays.len(),
                hover: self.hover,
            },
            w / self.scale,
            h / self.scale,
        );
    }

    fn hit(&self, pos: LPARAM) -> Option<Hit> {
        self.scene.hit(
            (pos.0 as i16) as f32 / self.scale,
            ((pos.0 >> 16) as i16) as f32 / self.scale,
        )
    }
}

struct App {
    model: RefCell<Model>,
    tiler: RefCell<Option<tiler::Session>>,
    tray: Cell<bool>,
    fixture: Option<u32>,
    store: Store,
    icon: shell::Icon,
    taskbar_created: u32,
    renderer: Cell<Option<render::Renderer>>,
    reported_failure: Cell<bool>,
}

// A single preview HWND belongs to this thread. No pointer into application
// memory is stored in the HWND. Modal calls must not hold mutable model borrows.
thread_local! { static APP:OnceCell<App>=const {OnceCell::new()}; }

impl App {
    fn active(&self) -> bool {
        self.tiler
            .try_borrow()
            .is_ok_and(|session| session.is_some())
    }

    fn pause(&self, hwnd: HWND) -> bool {
        let Ok(mut slot) = self.tiler.try_borrow_mut() else {
            return false;
        };
        let Some(session) = slot.take() else {
            return false;
        };
        drop(slot);
        drop(session);
        self.icon.notify(hwnd, NIM_MODIFY, false);
        true
    }

    fn enable(&self, hwnd: HWND) {
        if self.active() {
            return;
        }
        let cfg = self.model.borrow().config.clone();
        match tiler::Session::start(hwnd, cfg, &self.store, self.fixture) {
            Ok(session) => {
                let conflicts = session.conflicts().join(", ");
                self.tiler.replace(Some(session));
                self.icon.notify(hwnd, NIM_MODIFY, true);
                if !conflicts.is_empty() && self.fixture.is_none() {
                    shell::alert(Some(hwnd), &format!("{}\n{conflicts}", s::CONFLICTS));
                }
            }
            Err(e) => shell::alert(Some(hwnd), &e),
        }
    }

    fn hotkey(&self, hwnd: HWND, id: i32) {
        let action = self
            .tiler
            .try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().and_then(|s| s.binding(id)));
        match action {
            Some(keys::Action::Pause) => {
                self.pause(hwnd);
            }
            Some(action) => {
                let fg = native::foreground();
                if let Ok(mut slot) = self.tiler.try_borrow_mut()
                    && let Some(session) = slot.as_mut()
                {
                    session.act(action, fg);
                }
            }
            None => {}
        }
    }

    fn refresh(&self, hwnd: HWND, keep_demo: bool) {
        match snapshot::capture(&self.store) {
            Ok(displays) => {
                let mut m = self.model.borrow_mut();
                m.current = m.current.min(displays.len() - 1);
                m.displays = displays;
                let demo = keep_demo && m.preview.demo;
                m.rebuild(demo);
                invalidate(hwnd);
            }
            Err(e) => {
                self.store.log("snapshot.failed", e.code().0);
                if !keep_demo {
                    shell::alert(Some(hwnd), s::NO_WINDOWS);
                }
            }
        }
    }

    fn command(&self, hwnd: HWND, id: usize) {
        match id {
            200..=242 => {
                if let Some((_, _, action)) = nullshell::bindings::COMMANDS.get(id - 200)
                    && !matches!(action, keys::Action::Pause)
                    && let Ok(mut slot) = self.tiler.try_borrow_mut()
                    && let Some(session) = slot.as_mut()
                {
                    session.menu_action(*action);
                }
            }
            1 => {
                // SAFETY: hwnd is our live preview; foreground policy is respected.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            2 => self.refresh(hwnd, false),
            3 => self.model.borrow_mut().rebuild(true),
            4 => {
                let mut m = self.model.borrow_mut();
                m.current = (m.current + 1) % m.displays.len();
                m.rebuild(false);
            }
            5 => {
                if !shell::folder(hwnd, &self.store) {
                    shell::alert(Some(hwnd), s::FOLDER_ERROR);
                }
            }
            6 | 7 => {
                if id == 7 {
                    if !shell::confirm(hwnd, s::CONFIRM) {
                        return;
                    }
                    if let Err(e) = self.store.reset() {
                        shell::alert(Some(hwnd), &e.to_string());
                        return;
                    }
                }
                match self.store.load() {
                    Ok(config) => {
                        if self.pause(hwnd) {
                            shell::alert(Some(hwnd), s::PAUSED);
                        }
                        let mut m = self.model.borrow_mut();
                        m.config = config;
                        let demo = m.preview.demo;
                        m.rebuild(demo);
                    }
                    Err(e) => shell::alert(Some(hwnd), &format!("{}\n{e}", s::CONFIG_ERROR)),
                }
            }
            9 => {
                if !self.pause(hwnd) && (self.fixture.is_some() || shell::confirm(hwnd, s::OPT_IN))
                {
                    self.enable(hwnd);
                }
            }
            10 if self.tray.get() => {
                // SAFETY: hide only our own preview when a tray icon exists.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.renderer.take();
                return;
            }
            8 => {
                // SAFETY: only the UI thread destroys its own top-level window.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
            _ => return,
        }
        invalidate(hwnd);
    }

    fn menu(&self, hwnd: HWND, keyboard: bool) {
        let multiple = self.model.borrow().displays.len() > 1;
        let config = self.model.borrow().config.clone();
        if let Err(e) = shell::menu(
            hwnd,
            multiple,
            keyboard,
            self.active(),
            &config,
            self.tray.get() && unsafe { IsWindowVisible(hwnd) }.as_bool(),
        ) {
            self.store.log("menu.failed", e.code().0);
        }
    }

    fn paint(&self, hwnd: HWND) {
        // SAFETY: WM_PAINT pair on the HWND's creating thread. The borrowed
        // paint DC is used only before EndPaint and never released separately.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect).is_ok() && rect.right > 0 && rect.bottom > 0 {
                let pixels = D2D_SIZE_U {
                    width: rect.right as u32,
                    height: rect.bottom as u32,
                };
                let dpi = GetDpiForWindow(hwnd).max(96);
                let (scene, scale) = {
                    let mut model = self.model.borrow_mut();
                    model.draw(pixels, dpi);
                    (std::mem::take(&mut model.scene), model.scale)
                };
                let result = self
                    .renderer
                    .take()
                    .map_or_else(|| render::Renderer::create(hwnd, pixels), Ok)
                    .and_then(|mut r| {
                        r.paint(&scene, pixels, scale)?;
                        Ok(r)
                    });
                match result {
                    Ok(r) => {
                        self.renderer.set(Some(r));
                        self.reported_failure.set(false);
                    }
                    Err(e) => {
                        // Drop all device-dependent resources; retry only on a new paint.
                        if !self.reported_failure.replace(true) {
                            self.store.log("graphics.fallback", e.code().0);
                        }
                        render::fallback(dc, &scene, scale);
                    }
                }
                self.model.borrow_mut().scene = scene;
            }
            let _ = EndPaint(hwnd, &ps);
        }
    }

    fn handle(&self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        const MOUSE_LEAVE: u32 = 0x02A3; // WM_MOUSELEAVE, winuser.h
        match msg {
            WM_PAINT => self.paint(hwnd),
            WM_PRINTCLIENT if w.0 != 0 => {
                // PrintWindow can request a GDI copy when the compositor
                // cannot supply the Direct2D surface. Only use the last
                // painted scene. The caller owns this DC for the message.
                if let Ok(model) = self.model.try_borrow() {
                    render::fallback(HDC(w.0 as *mut _), &model.scene, model.scale);
                }
            }
            WM_SIZE => invalidate(hwnd),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_TIMER if w.0 == events::TIMER => {
                if let Ok(mut slot) = self.tiler.try_borrow_mut()
                    && let Some(session) = slot.as_mut()
                {
                    session.drain();
                }
            }
            mouse::READY | WM_TIMER => {
                if let Ok(mut slot) = self.tiler.try_borrow_mut()
                    && let Some(session) = slot.as_mut()
                {
                    if msg == mouse::READY {
                        session.input();
                    } else {
                        session.timer(w.0);
                    }
                }
            }
            WM_HOTKEY => self.hotkey(hwnd, w.0 as i32),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE
                if msg == WM_DISPLAYCHANGE || w.0 == SPI_SETWORKAREA.0 as usize =>
            {
                let paused = self.pause(hwnd);
                self.refresh(hwnd, true);
                if paused {
                    shell::alert(Some(hwnd), s::PAUSED);
                }
            }
            WM_ENDSESSION if w.0 != 0 => {
                self.pause(hwnd);
            }
            WM_DPICHANGED => {
                // SAFETY: Windows provides the suggested RECT for this message
                // only. Apply it exclusively to our preview HWND.
                unsafe {
                    let r = *(l.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                invalidate(hwnd);
            }
            WM_GETMINMAXINFO => {
                // SAFETY: WM_GETMINMAXINFO owns a writable MINMAXINFO for the
                // duration of this call, never retained in application state.
                unsafe {
                    let info = &mut *(l.0 as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT { x: 550, y: 400 };
                }
            }
            WM_MOUSEMOVE | MOUSE_LEAVE => {
                let mut model = self.model.borrow_mut();
                let hit = if msg == MOUSE_LEAVE {
                    None
                } else {
                    model.hit(l)
                };
                if model.hover != hit {
                    model.hover = hit;
                    drop(model);
                    if hit.is_some() {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            ..Default::default()
                        };
                        // SAFETY: synchronous request for our own HWND.
                        unsafe {
                            let _ = TrackMouseEvent(&mut track);
                        }
                    }
                    invalidate(hwnd);
                }
            }
            WM_LBUTTONUP => {
                let hit = self.model.borrow().hit(l);
                match hit {
                    Some(Hit::Button(3)) => self.menu(hwnd, false),
                    Some(Hit::Button(id)) => self.command(hwnd, id + 2),
                    Some(Hit::Tile(id)) => {
                        self.model.borrow_mut().preview.select(id);
                        invalidate(hwnd);
                    }
                    None => {}
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = VIRTUAL_KEY(w.0 as u16);
                if msg == WM_SYSKEYDOWN && key != VK_F10 {
                    return None;
                }
                match key {
                    VK_F5 => self.command(hwnd, 2),
                    VK_F6 => self.command(hwnd, 3),
                    VK_F7 if self.model.borrow().displays.len() > 1 => self.command(hwnd, 4),
                    VK_F10 => self.menu(hwnd, true),
                    VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN => {
                        let mut m = self.model.borrow_mut();
                        m.hover = m.scene.step_tile(m.hover, matches!(key, VK_LEFT | VK_UP));
                        invalidate(hwnd);
                    }
                    VK_RETURN => {
                        let mut m = self.model.borrow_mut();
                        if let Some(Hit::Tile(id)) = m.hover {
                            m.preview.select(id);
                            invalidate(hwnd);
                        }
                    }
                    VK_ESCAPE => {
                        self.model.borrow_mut().preview.cancel();
                        invalidate(hwnd);
                    }
                    _ => return None,
                }
            }
            WM_COMMAND if l.0 == 0 => self.command(hwnd, w.0 & 0xffff),
            shell::TRAY => match l.0 as u32 {
                WM_LBUTTONUP => self.command(hwnd, 1),
                WM_RBUTTONUP => self.menu(hwnd, false),
                _ => {}
            },
            WM_DESTROY => {
                self.pause(hwnd);
                self.icon.notify(hwnd, NIM_DELETE, false);
                self.renderer.take();
                // SAFETY: this is the sole top-level window in the UI loop.
                unsafe {
                    PostQuitMessage(0);
                }
            }
            id if id != 0 && id == self.taskbar_created => {
                self.tray
                    .set(self.icon.notify(hwnd, NIM_ADD, self.active()));
                if !self.tray.get() {
                    self.command(hwnd, 1);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn invalidate(hwnd: HWND) {
    // SAFETY: enqueue paint only for our own window, without erasing.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    APP.with(|slot| slot.get().and_then(|app| app.handle(hwnd, msg, w, l)))
        // SAFETY: forward untouched arguments on the creating thread.
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}

fn session() -> Result<()> {
    let store = shell::store()?;
    let log = Store {
        directory: store.directory.clone(),
    };
    std::panic::set_hook(Box::new(move |_| log.log("panic", 0)));
    let (config, warning) = match store.initialize() {
        Ok(c) => (c, None),
        Err(e) => (store.fallback(), Some(e)),
    };
    let displays = snapshot::capture(&store)?;
    let preview = Preview::new(displays[0], false, config.clone());
    let model = Model {
        config,
        displays,
        current: 0,
        preview,
        hover: None,
        scene: Scene::default(),
        scale: 1.,
    };
    // SAFETY: class name and proc are static, instance is borrowed from the
    // executable. The icon lives until the class and HWND are gone. The
    // message buffer is dispatched only after successful GetMessageW.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let icon = shell::Icon::create(instance)?;
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: w!("NullShell.Preview.1"),
            lpfnWndProc: Some(proc),
            hIcon: icon.0,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        let dpi = GetDpiForSystem() as i32;
        let mut args = std::env::args_os().skip(1);
        let mode = args.next().unwrap_or_default();
        let fixture = if mode == "--test-windows" {
            Some(
                args.next()
                    .and_then(|id| id.to_str()?.parse::<u32>().ok())
                    .filter(|&n| n != 0)
                    .ok_or_else(Error::empty)?,
            )
        } else {
            None
        };
        let app = App {
            tiler: RefCell::new(None),
            tray: Cell::new(false),
            fixture,
            model: RefCell::new(model),
            store,
            icon,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            renderer: Cell::new(None),
            reported_failure: Cell::new(false),
        };
        APP.with(|slot| slot.set(app).map_err(|_| Error::empty()))?;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.lpszClassName,
            &HSTRING::from(s::TITLE),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            800 * dpi / 96,
            600 * dpi / 96,
            None,
            None,
            Some(instance),
            None,
        )?;
        let tray = APP.with(|slot| {
            slot.get().is_some_and(|a| {
                let ok = a.icon.notify(hwnd, NIM_ADD, false);
                a.tray.set(ok);
                ok
            })
        });
        if mode == "--preview" || !tray {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        if !tray && fixture.is_none() {
            shell::alert(Some(hwnd), s::NO_TRAY);
        }
        if let Some(e) = warning {
            shell::alert(Some(hwnd), &format!("{}\n{e}", s::CONFIG_ERROR));
        }
        if fixture.is_some() {
            APP.with(|slot| {
                if let Some(a) = slot.get() {
                    a.enable(hwnd);
                }
            });
        }
        let mut message = MSG::default();
        loop {
            match GetMessageW(&mut message, None, 0, 0).0 {
                -1 => {
                    let e = Error::from_thread();
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
                0 => break,
                _ => {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
        UnregisterClassW(class.lpszClassName, Some(instance))?;
    }
    Ok(())
}

fn start() -> Result<()> {
    // SAFETY: before window creation, UI thread only. A non-owning session
    // mutex is held by handle lifetime; every success path closes it once.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let mutex = CreateMutexW(None, false, w!("Local\\NullShell.Preview.1"))?;
        let result = if GetLastError() == ERROR_ALREADY_EXISTS {
            shell::alert(None, s::INSTANCE);
            Ok(())
        } else {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .and_then(|()| {
                    let result = session();
                    // WM_DESTROY released the renderer before leaving the STA.
                    CoUninitialize();
                    result
                })
        };
        CloseHandle(mutex)?;
        result
    }
}

pub fn run() -> std::process::ExitCode {
    match start() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            shell::alert(None, &format!("{}\n{e}", s::FAILED));
            std::process::ExitCode::FAILURE
        }
    }
}
