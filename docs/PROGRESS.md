# Ход разработки

## Этап 0 — выполнен

В исходной ревизии f2b084a только README.md, рабочее дерево чистое,
AGENTS.md отсутствует. Созданы Cargo workspace из двух пакетов, .gitignore,
план и Cargo.lock. Зависимости загружены. Приложение на этом этапе ещё не запускалось.

## Этап 1 — проверен запуск на Windows Server 2025, открыта приёмка на Windows 10

- BSP, минимумы, отступы, ручная и автоматическая ось, обмен, resize, удаление, floating, отмена. Прошли 8 тестов ядра и 6 тестов прикладной модели.
- Реализованы нативная точка входа и единственное окно, трей, меню, анонимный подсчёт подходящих окон, пример на три плитки и предпросмотр по мониторам. Добавлены две палитры, Direct2D/DirectWrite и непрозрачный GDI.
- TOML с проверкой схемы, ручное перечитывание, кэш последней рабочей версии, сброс с подтверждением и копией. Диагностика локальная и ограниченная.
- После локальной проверки в Linux выполнена release-сборка MSVC в GitHub Actions. Приложение открыло пример F6 в двух темах и штатно завершило работу. В docs/previews сохранены снимки PNG с Windows и отдельные офлайн-макеты SVG.

## Состав изменений

| Область | Файлы |
| --- | --- |
| Корень | README.md (обновлён), .gitignore, Cargo.toml, Cargo.lock, LICENSE, THIRD_PARTY_NOTICES.md |
| Ядро | crates/nullshell-core/Cargo.toml, src/lib.rs, src/geometry.rs, tests/bsp.rs |
| Приложение | crates/nullshell-app/Cargo.toml, src/lib.rs, src/main.rs, src/config.rs, src/preview.rs, src/scene.rs, src/strings.rs, examples/preview.rs |
| Win32 | crates/nullshell-app/src/platform/windows/{mod,render,shell,snapshot}.rs |
| Оформление и TOML | assets/icons/nullshell.svg, config/default.toml, docs/previews/{dark,light}.svg |
| Проверки | scripts/{build,smoke-test,measure,capture-preview}.ps1, .github/workflows/windows-preview.yml, docs/previews/windows-{dark,light}.png |
| Документация | docs/{PROJECT,PROGRESS,TASKS,CHANGELOG,TEST_REPORT,PERFORMANCE,RECOVERY}.md |

Для проверки создана ветка ci/windows-preview. Ветка main не менялась. Пробная сборка опубликована в GitHub Releases под тегом preview-4-1. Этап 2 не начат.
