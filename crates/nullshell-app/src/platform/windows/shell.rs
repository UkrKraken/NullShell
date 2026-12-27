use nullshell::{config::Store, strings as s};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::*,
        System::Com::CoTaskMemFree,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Result, w},
};

pub const TRAY: u32 = WM_APP + 1;

pub fn store() -> Result<Store> {
    // SAFETY: SHGetKnownFolderPath allocates a NUL-terminated string with
    // the COM task allocator. Copy before freeing, including on conversion error.
    unsafe {
        let ptr = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None)?;
        let path = ptr.to_hstring();
        CoTaskMemFree(Some(ptr.0.cast()));
        Ok(Store {
            directory: PathBuf::from(path.to_os_string()).join("NullShell"),
        })
    }
}

pub fn folder(hwnd: HWND, store: &Store) -> bool {
    // SAFETY: only the known application directory, never config text or commands.
    unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            &HSTRING::from(store.directory.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}

pub struct Icon(pub HICON);
impl Icon {
    pub fn create(instance: HINSTANCE) -> Result<Self> {
        // One 32x32 AND mask (word-aligned rows) and one bottom-up BGRA bitmap.
        let mut mask = [0xffu8; 128];
        let mut pixels = [0u32; 1024];
        for y in 0..32 {
            for x in 0..32 {
                let left = (2..15).contains(&x) && (2..30).contains(&y);
                let top = (18..30).contains(&x) && (2..14).contains(&y);
                let bottom = (18..30).contains(&x) && (17..30).contains(&y);
                if left || top || bottom {
                    let index = (31 - y) * 32 + x;
                    mask[index / 8] &= !(0x80 >> (index % 8));
                    pixels[index] = if top { 0xffe6e9f2 } else { 0xffa5a8e8 };
                }
            }
        }
        // SAFETY: CreateIcon copies both buffers and returns an owned icon.
        unsafe {
            CreateIcon(
                Some(instance),
                32,
                32,
                1,
                32,
                mask.as_ptr(),
                pixels.as_ptr().cast(),
            )
            .map(Self)
        }
    }

    pub fn notify(&self, hwnd: HWND, op: NOTIFY_ICON_MESSAGE, active: bool) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: self.0,
            ..Default::default()
        };
        let tip = if active { s::TRAY_ON } else { s::TRAY_OFF };
        for (dest, unit) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dest = unit;
        }
        // SAFETY: Shell copies this structure. Icon outlives NIM_DELETE.
        unsafe { Shell_NotifyIconW(op, &data).as_bool() }
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: unique owner of the non-shared icon created above.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

pub fn menu(
    hwnd: HWND,
    multiple: bool,
    keyboard: bool,
    active: bool,
    config: &nullshell::config::Config,
    hide: bool,
) -> Result<()> {
    // SAFETY: owned popup stays alive throughout the nested menu loop and
    // is destroyed on all paths. No application borrow is held across it.
    unsafe {
        let handle = CreatePopupMenu()?;
        let result = (|| {
            let toggle = if active { s::PAUSE } else { s::ENABLE };
            AppendMenuW(handle, MF_STRING, 9, &HSTRING::from(toggle))?;
            AppendMenuW(handle, MF_SEPARATOR, 0, None)?;
            if active {
                let groups: &[(&str, &[(usize, &str)])] = &[
                    (
                        "Режим раскладки",
                        &[
                            (131, "BSP"),
                            (132, "Master + Stack"),
                            (133, "Сетка"),
                            (134, "Спираль"),
                            (135, "Monocle"),
                            (136, "Свободный"),
                        ],
                    ),
                    (
                        "Управление окнами",
                        &[
                            (116, "Слева и справа"),
                            (117, "Сверху и снизу"),
                            (112, "Следующее справа"),
                            (113, "Следующее снизу"),
                            (111, "Свободное окно"),
                            (114, "Увеличить"),
                            (115, "Уменьшить"),
                            (126, "Выровнять"),
                            (127, "Повернуть"),
                            (128, "Отразить"),
                            (129, "Закрепить / открепить"),
                            (130, "Отменить"),
                            (143, "Рамка и заголовок"),
                        ],
                    ),
                    (
                        "Профили",
                        &[
                            (137, "Сохранить 1"),
                            (138, "Сохранить 2"),
                            (139, "Сохранить 3"),
                            (140, "Загрузить 1"),
                            (141, "Загрузить 2"),
                            (142, "Загрузить 3"),
                        ],
                    ),
                ];
                for &(title, items) in groups {
                    let sub = CreatePopupMenu()?;
                    if let Err(e) =
                        AppendMenuW(handle, MF_POPUP, sub.0 as usize, &HSTRING::from(title))
                    {
                        let _ = DestroyMenu(sub);
                        return Err(e);
                    }
                    for &(id, name) in items {
                        if id == 143 && !config.controls.decorations_toggle {
                            continue;
                        }
                        let key = config
                            .bindings
                            .iter()
                            .find(|b| b.id as usize == id)
                            .map_or("", |b| b.label.as_str());
                        AppendMenuW(
                            sub,
                            MF_STRING,
                            id + 99,
                            &HSTRING::from(format!("{name}\t{key}")),
                        )?;
                    }
                }
                AppendMenuW(handle, MF_SEPARATOR, 0, None)?;
            }
            for (index, label) in s::MENU.iter().enumerate() {
                if index == 0 && hide {
                    AppendMenuW(handle, MF_STRING, 10, &HSTRING::from(s::HIDE))?;
                    continue;
                }
                if index == 3 && !multiple {
                    continue;
                }
                if index == 4 || index == 7 {
                    AppendMenuW(handle, MF_SEPARATOR, 0, None)?;
                }
                AppendMenuW(handle, MF_STRING, index + 1, &HSTRING::from(*label))?;
            }
            let mut pos = POINT::default();
            if keyboard {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                pos.x = rect.left + 32;
                pos.y = rect.top + 48;
            } else {
                GetCursorPos(&mut pos)?;
            }
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(handle, TPM_RIGHTBUTTON, pos.x, pos.y, None, hwnd, None);
            PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0))
        })();
        DestroyMenu(handle)?;
        result
    }
}

pub fn alert(owner: Option<HWND>, text: &str) {
    // SAFETY: both strings are NUL-terminated and outlive the modal call.
    unsafe {
        MessageBoxW(
            owner,
            &HSTRING::from(text),
            w!("NullShell"),
            MB_OK | MB_ICONWARNING,
        );
    }
}

pub fn confirm(hwnd: HWND, text: &str) -> bool {
    // SAFETY: synchronous dialog; cancel/no is the default.
    unsafe {
        MessageBoxW(
            Some(hwnd),
            &HSTRING::from(text),
            w!("NullShell"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
    }
}
