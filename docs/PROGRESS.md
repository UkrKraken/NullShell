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

## Состав изменений этапов 0–1

| Область | Файлы |
| --- | --- |
| Корень | README.md (обновлён), .gitignore, Cargo.toml, Cargo.lock, LICENSE, THIRD_PARTY_NOTICES.md |
| Ядро | crates/nullshell-core/Cargo.toml, src/lib.rs, src/geometry.rs, tests/bsp.rs |
| Приложение | crates/nullshell-app/Cargo.toml, src/lib.rs, src/main.rs, src/config.rs, src/preview.rs, src/scene.rs, src/strings.rs, examples/preview.rs |
| Win32 | crates/nullshell-app/src/platform/windows/{mod,render,shell,snapshot}.rs |
| Оформление и TOML | assets/icons/nullshell.svg, config/default.toml, docs/previews/{dark,light}.svg |
| Проверки | scripts/{build,smoke-test,measure,capture-preview}.ps1, .github/workflows/windows-preview.yml, docs/previews/windows-{dark,light}.png |
| Документация | docs/{PROJECT,PROGRESS,TASKS,CHANGELOG,TEST_REPORT,PERFORMANCE,RECOVERY}.md |

Для проверки создана ветка ci/windows-preview. Первая пробная сборка опубликована в GitHub Releases под тегом preview-4-1.

## Этап 2 — тайлинг, preview-5-1

В [исходниках сборки](https://github.com/UkrKraken/NullShell/commit/829a3ec42321053d312974cf70146687e8a65147) реализованы тайлинг с явным включением из трея, выбор соседнего окна, обмен, изменение пропорций, выбор следующего разделителя, плавающий режим и возврат доступных окон при паузе и выходе. Цвет, толщина рамки, отступы и исключения приложений настраиваются в TOML. По умолчанию рамка белая, ширина 1 DIP. Оформление самих программ остаётся штатным.

| Область | Добавленные и изменённые файлы |
| --- | --- |
| Ядро | crates/nullshell-core/{src/lib.rs,tests/bsp.rs} |
| Приложение | crates/nullshell-app/Cargo.toml, src/{lib,config,layout,strings}.rs, config/default.toml |
| Win32 | crates/nullshell-app/src/platform/windows/{mod,shell,snapshot,border,events,keys,native,tiler}.rs |
| Проверки | .github/workflows/windows-preview.yml, scripts/{capture-preview,smoke-test,test-tiling}.ps1 |
| Документация | README.md, docs/{PROJECT,PROGRESS,TASKS,CHANGELOG,TEST_REPORT,PERFORMANCE,RECOVERY}.md, docs/previews/tiling-windows.png |

Прошли 18 тестов Rust и [проверка на Windows Server 2025](https://github.com/UkrKraken/NullShell/actions/runs/52107084525). Сценарий проверил координаты трёх отдельных окон. Четвёртое контрольное окно сохранило исходные размеры и позицию. [Снимок](previews/tiling-windows.png) получен из опубликованной [сборки](https://github.com/UkrKraken/NullShell/releases/tag/preview-5-1). Проверка Windows 10 и замеры ресурсов остаются открытыми. Следующая часть — верхняя панель NullBar.

## Этап 2.1 — интерактивное управление

| Область | Добавленные и изменённые файлы |
| --- | --- |
| Дерево | crates/nullshell-core/src/{lib,edit}.rs |
| Поведение и настройки | config/default.toml, crates/nullshell-app/src/{bindings,config,layout,lib,strings}.rs |
| Приложение Windows | crates/nullshell-app/src/platform/windows/{hint,keys,mod,mouse,native,shell,snapshot,tiler}.rs |
| Автоматизация | scripts/test-tiling.ps1, .github/workflows/windows-preview.yml |
| Документация | README.md, docs/{PROJECT,PROGRESS,TASKS,CHANGELOG,TEST_REPORT,PERFORMANCE,RECOVERY}.md |

Локально проверены немедленное изменение оси, движение отдельных границ, профили, шесть режимов раскладки, отмена и предсказание позиции при переносе. Инструкция по запуску и полный список сочетаний доступны в [README](../README.md). Обычная работа начинается в трее с выключенным тайлингом. Выбор оформления других приложений остаётся экспериментальным. NullBar в эту итерацию не входит.

[Сборка preview-8-1](https://github.com/UkrKraken/NullShell/releases/tag/preview-8-1) прошла проверку Windows Server 2025 в [GitHub Actions](https://github.com/UkrKraken/NullShell/actions/runs/52111465659). Включены тесты синтетического ввода V/B и жестов мыши. Снимки из релиза сохранены в docs/previews/preview-8-1/{tiling,grid,master,frameless}.png. Подробности и оставшиеся проверки на Windows 10 собраны в [отчёте](TEST_REPORT.md).
