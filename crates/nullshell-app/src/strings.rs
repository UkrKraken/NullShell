//! Visible UI copy. Language selection is planned for the release phase.
pub const NAME: &str = "NullShell";
pub const TITLE: &str = "NullShell  ·  Предпросмотр";
pub const BADGE: &str = "Только просмотр";
pub const LINE: &str = "Строка";
pub const SCHEMA: &str = "Нужен schema_version = 1";
pub const GAP_ERROR: &str = "inner_gap и outer_gap должны быть от 0 до 256 DIP";
pub const RATIO_ERROR: &str = "split_ratio должен быть от 0.15 до 0.85";
pub const TOO_LARGE: &str = "Размер config.toml превышает 64 КиБ";
pub const UTF8: &str = "Сохраните config.toml в UTF-8";
pub const DEMO: &str = "Пример";
pub const MONITOR: &str = "Экран";
pub const COUNT: &str = "Окон";
pub const UNIT: &str = "пикс.";
pub const EMPTY: &str = "Нет подходящих окон  ·  F6 — пример";
pub const HINT: &str = "Выберите две плитки для обмена  ·  Esc — отмена";
pub const SELECT: &str = "Выберите вторую плитку  ·  Esc — снять выделение";
pub const STATIC: &str = "Окна на рабочем столе остаются на месте";
pub const LIMIT: &str = "Показаны первые 128 окон";
pub const SMALL: &str = "Некоторым окнам не хватает места";
pub const BUTTONS: [&str; 4] = ["Обновить   F5", "Пример   F6", "Экран   F7", "Меню   F10"];
pub const MENU: [&str; 8] = [
    "Показать предпросмотр",
    "Обновить список окон\tF5",
    "Пример из трёх окон\tF6",
    "Следующий экран\tF7",
    "Открыть папку настроек и логов",
    "Перечитать config.toml",
    "Сбросить настройки…",
    "Выход",
];
pub const CONFIRM: &str =
    "Сбросить настройки? Текущий config.toml заменит предыдущую копию config.toml.bak.";
pub const CONFIG_ERROR: &str = "Настройки не применены. Сохранены действующие параметры.";
pub const NO_WINDOWS: &str = "Не удалось получить снимок расположения окон.";
pub const NO_TRAY: &str = "Значок в трее недоступен. Используйте меню окна.";
pub const INSTANCE: &str = "NullShell уже запущен в этом сеансе.";
pub const FAILED: &str = "Не удалось запустить NullShell";
pub const FOLDER_ERROR: &str = "Не удалось открыть папку NullShell.";
pub const BORDER_WIDTH: &str = "border_width должен быть от 0 до 5 DIP";
pub const BORDER_COLOR: &str = "Укажите border_color в формате #RRGGBB";
pub const EXCLUDE_ERROR: &str = "В exclude нужны имена файлов .exe без пути";
pub const ENABLE: &str = "Включить тайлинг…";
pub const PAUSE: &str = "Пауза и восстановление окон";
pub const HIDE: &str = "Скрыть предпросмотр в трей";
pub const TEST_ONLY: &str = "Включить раскладку только для тестовых окон?";
pub const OPT_IN: &str = "NullShell переместит подходящие окна на всех мониторах и будет раскладывать новые. По умолчанию Alt + левая кнопка перемещает плитку, Alt + правая меняет размер. Жесты можно отключить в config.toml.\n\nДля паузы и возврата окон используйте меню в трее, Ctrl+Alt+Shift+Esc или Ctrl+Alt+Shift+P. Окна, которые вы перетащите вручную, останутся на выбранном месте.\n\nВключить тайлинг до паузы или выхода?";
pub const NO_PAUSE: &str = "Оба сочетания аварийной паузы заняты. Тайлинг не включён.";
pub const CONFLICTS: &str = "Эти комбинации заняты и отключены";
pub const PAUSED: &str = "Тайлинг остановлен. Включить его снова можно в меню трея.";
pub const TRAY_OFF: &str = "NullShell  ·  Тайлинг выключен";
pub const TRAY_ON: &str = "NullShell  ·  Тайлинг включён";
