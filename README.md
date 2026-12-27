# NullShell

Нативный прототип предпросмотра BSP для Windows 10 22H2 x64. Двоичное дерево делит рабочую область монитора между плитками. Вы можете попробовать обмен и отмену внутри окна NullShell. Программа не меняет положение, видимость или фокус других приложений по раскладке.

**Статус** — [GitHub Actions](https://github.com/UkrKraken/NullShell/actions/runs/51988893542) собрал и запустил release-версию на Windows Server 2025. Проверка на Windows 10 ещё предстоит. [Результаты и ограничения](docs/TEST_REPORT.md).

[Тёмная тема](docs/previews/windows-dark.png) · [Светлая тема](docs/previews/windows-light.png) · [Настройки](config/default.toml) · [Восстановление](docs/RECOVERY.md)

![Окно NullShell в режиме F6 на Windows Server 2025](docs/previews/windows-dark.png)

## Запуск без установки

1. Открой [GitHub Releases](https://github.com/UkrKraken/NullShell/releases) и скачай **NullShell-windows-x64.zip** из нужной версии Preview.
2. Распакуй архив и запусти **NullShell.exe**. Нажми F6 для просмотра примера. Закрыть программу можно через Alt+F4.
3. При желании сравни результат `Get-FileHash .\NullShell-windows-x64.zip` с файлом `.sha256` из той же версии.

GitHub Actions автоматически загружает Rust и зависимости Cargo при сборке. Код Rust и среда выполнения MSVC включены в EXE. Приложение использует системные библиотеки Windows и работает офлайн. При первом запуске оно создаёт настройки в профиле пользователя. Файл default.toml в архиве служит примером.

## Самостоятельная сборка на Windows

Нужны стабильный Rust с Cargo, rustfmt, Clippy и целью x86_64-pc-windows-msvc, инструменты MSVC для C++ x64 и Windows SDK. Скрипты ничего не устанавливают. Из корня репозитория в Developer PowerShell выполните

```powershell
.\scripts\build.ps1
.\target\x86_64-pc-windows-msvc\release\nullshell.exe
```

Если скрипты PowerShell недоступны, используйте Cargo напрямую

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\nullshell.exe
```

При первом запуске создаётся `%LOCALAPPDATA%\NullShell\config.toml`. Меню открывает папку настроек и позволяет перечитать файл. Сброс требует подтверждения. Чтобы остановить приложение, закройте его окно или выберите «Выход» в меню трея. Восстанавливать окна других приложений не требуется.

## Управление в окне предпросмотра

| Действие | Управление |
| --- | --- |
| Обновить число подходящих окон | F5 или «Обновить» |
| Три синтетические плитки на области 1920 × 1040 | F6 или «Пример» |
| Перейти к следующему дисплею при наличии нескольких | F7 или «Экран» |
| Выбрать две плитки для обмена | Мышь или стрелки и Enter |
| Снять выделение или отменить последний обмен | Esc |
| Открыть меню | F10, кнопка «Меню» или правый клик по значку в трее |
| Восстановить окно предпросмотра | Левый клик по значку в трее |

Номера плиток действуют до обновления. Программа не читает текст заголовков, не делает снимков экрана и не регистрирует глобальных клавиш. Окна не отслеживаются непрерывно.

## Проверка без Windows

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets --target x86_64-pc-windows-msvc
cargo run --quiet --locked --example preview > preview.svg
```

Для предпоследней команды нужна стандартная библиотека Rust под MSVC. Последняя команда создаёт иллюстрацию на основе кода интерфейса. Светлый вариант доступен с `-- light` перед перенаправлением вывода.

[Архитектура](docs/PROJECT.md) · [Прогресс](docs/PROGRESS.md) · [План](docs/TASKS.md) · [Изменения](docs/CHANGELOG.md) · [Производительность](docs/PERFORMANCE.md)

Оригинальный код и значок — [MIT](LICENSE). [Лицензии зависимостей](THIRD_PARTY_NOTICES.md).
