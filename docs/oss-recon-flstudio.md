# OSS-разведка №14: FL Studio deep-интеграция — «узнать, найти, изучить»

**Автор:** OSS Scout · **Дата:** 2026-12-11 · **Для:** Lead + владелец · **Тема:** «кокпит спокойно видит FL Studio и наоборот… перенос лупов/MIDI-дорожек без потерь настроек и качества» — механизм «придумать или заимствовать»
**Методика:** NOVERIFY — всё из источников: официальный changelog Image-Line, официальные API-stubs FL, исходники и доки geezoria/FLStudioMCP (README/ARCHITECTURE/LIMITATIONS/FL_API_2026 прочитаны), PyFLP README/API, GitHub API. Кода не пишем — вердикт по архитектуре.

---

## TL;DR — рекомендация

**Механизм уже решён сообществом — не переизобретать.** Существует живой MIT-проект [geezoria/FLStudioMCP](https://github.com/geezoria/FLStudioMCP) (18★, push 2026-12-10, FL 2024–2026, 253 capabilities), решающий ровно нашу задачу: **двусторонее управление FL через MCP**. Наш кокпит — уже MCP-клиент → подключение его как ещё одного stdio-сервера + тонкий DawBackend-fl-адаптер = путь **S-трудозатрат** с license-clean заимствованием (MIT, атрибуция). Критическое знание из их документации: **granularity «без потерь» ограничена самим FL API** (playlist clip-level недоступен, piano-roll — только через отдельный скрипт с hotkey-триггером), но каналы/микс/паттерны/плагины/рендер/`.flp`-чтение покрываются полно. CLAP — не механизм сопряжения (плагин не получает control-surface хоста) — остаётся будущим путём для P-плагинов. **Платформенный факт для планирования:** FL — Windows/macOS только; кокпит должен быть собран под ту же машину, где живёт FL (Tauri cross-platform это умеет).

---

## 1. Поверхности расширения FL Studio 2024–2026: что реально доступно

**Единственная официальная поверхность управления из кода — MIDI Remote Scripting** (Python внутри FL; второй путь — piano-roll scripts). Официальные API-stubs: [il-group.github.io/FL-Studio-API-Stubs](https://il-group.github.io/FL-Studio-API-Stubs/) — **заморожены на API 37 (v37.0.1), репо marked unmaintained 2026-05-13**; фактически в FL 2026 (26.1.4) API-версия **45**, встроенный Python **3.12.1** (доки FLStudioMCP FL_API_2026.md, свереные с WhatsNew и FLEngine_x64.dll).

### Что даёт скрипт (по LIMITATIONS FLStudioMCP — «all limits come from FL's public Python API»)

| Область | Доступно | Провал API |
|---|---|---|
| **Channel rack** | ✅ name/volume/pan/color/mute/solo/route-to-mixer/step-grid; плагины: загрузка и параметры (README: «loading effects by name», plugin params) | ⚠️ `setChannelPitch` semitones **broken** в API (ходят через cents); ⚠️ solo toggle-only; ⚠️ grid не-текущего паттерна = jump-and-restore |
| **Patterns** | ✅ create/rename/list/color/clone/by-name; `setPatternLength` — FL 26.1+ | ❌ `deletePattern` **не существует** (soft-delete); ⚠️ FL может показать Confirm-dialog — скрипт блокируется до ответа пользователя |
| **Mixer** | ✅ vol/pan/mute/solo/inserts/FX-слоты по имени/plugin params/**live peak metering** | — |
| **Piano roll** | ✅ «the only API that adds/removes notes» = `flpianoroll`, но **существует только внутри piano-roll scripts** → мост стадирует запрос и триггерит скрипт через FL-хоткей | грязновато, но работает (задокументировано) |
| **Playlist** | ✅ track vol/pan/mute/solo/name/color; markers через `arrangement.addAutoTimeMarker` (⚠️ чтение маркеров — имена без позиций) | ❌ **clip-level accessors НЕ существуют** (place pattern / delete clip / list clips) — «перенос дорожек в playlist скриптом» упирается в API |
| **Transport/undo/render** | ✅ transport, undo, CLI-render, **BS.1770 loudness-отчёт** | — |
| **Проект-файл** | ✅ offline `.flp` reading/inspection + **`.fst`/`.flp` plugin-state mining** («harvest real binary synth states») — близко к «настройки 1:1» для каналов с инструментами | запись `.flp` из API не показана (только сохранение сессии штатными средствами) |

### Песочница и стабильность (FL_API_2026.md)

**FL 2025+ гоняет controller-скрипты в sandboxed sub-interpreter:** `threading` → RuntimeError, `_socket` unusable (никаких TCP/UDP-серверов), `os.remove/replace/stat/mkdir` ненадёжны, **plain `open()` работает**. Отсюда — архитектура всех живых мостов: **JSON-файлы как транспорт** + MIDI-wake. API-дрейф реальный: новые функции добавляются каждую версию (таблица в FL_API_2026), stubs отстают — **верифицировать нужно на конкретной сборке FL** (`general.getVersion()`, `meta.introspect`).

## 2. geezoria/FLStudioMCP — живой разбор (MIT — паттерн можно брать с атрибуцией)

| | Факт |
|---|---|
| Лицензия/статус | 🟢 MIT, 18★, создан 2026-04-22, **push 2026-12-10** (вчера) — активно развивается; CHANGELOG 55 KB |
| Покрытие | **253 capabilities** (compact-режим 14 tools ~7.3k токенов — «92.4% smaller schema footprint»; toolsets core 48 / lean 63 / mix 77 / all 253), MCP tool-annotations, JSON-Schema enums, 8 resources, 8 prompts |
| **Мост (как устроен)** | `AI app ──stdio──► flmcp server ──writes──► mcp_command.json` → FL device-script (`device_FLStudioMCP.py`, 126 KB) читает в `OnMidiMsg`/`OnIdle`, исполняет FL API **на главном потоке FL**, пишет `mcp_response.json`; опционально `pipeline_status`-стиль heartbeat ≈1 c |
| **MIDI wake** | CC 119 / channel 16 в `fLMCP` loopMIDI (Win) / CoreMIDI virtual / IAC (mac) → `OnMidiMsg` немедленно; **round-trip ≈40 мс** (измерено на FL 2026); **FL 2026 вообще не вызывает `OnIdle` — wake-порт ОБЯЗАТЕЛЕН** |
| Piano roll | staging `fLMCP_request.json` → Tools-menu скрипт → `flpianoroll` → `fLMCP_state.json` |
| Платформы | Windows 10/11 полн. (registry-автоассайн, WASAPI loopback); macOS почти полн. (reg.xml, CoreAudio Process Tap 14.2+); **Linux — нет** (FL сам не нативен) |
| Эксклюзивные фичи | live mix-diagnosis с точными fix-вызовами; **решатель EQ2+Limiter-кривых** (`mixer_fit_eq2_master`); **Patch Mining** бинарных `.fst`/`.flp` состояний + «Git-for-Beats» транзакции (copy-on-write, diff, rollback под `.flmcp/versions/`); offline `.flp`; 4-stem separation; voice-to-MIDI |
| Качество | FLBench **50/50** offline-тестов; «helpful error rather than silently failing» на всех ❌-лимитах; независимый проект («not affiliated with Image-Line») |

**Можно ли заимствовать**: да, MIT. Два уровня заимствования: (a) **использовать как есть** — flmcp это готовый MCP-сервер, наш кокпит подключает его как второй stdio-сервер (как audio-analyzer/midi-gen), DawBackend-fl-адаптер = тонкая обёртка их 14-компактного каталога в наш DawBackend-словарь; (b) **форкнуть/перенять механику** (file-transport + CC-119-wake + piano-roll staging) в наш код — если захотим свой адаптер без зависимости. Паттерн задокументирован до уровня переноса (ARCHITECTURE.md).

## 3. CLAP-путь: подтверждён живьём, но НЕ решает сопряжение

- **FL CLAP-хост: подтверждён официально** — «Plugin Support – **Preliminary** CLever Audio Plugin (CLAP) plugin standard supported» в changelog **FL Studio 2024.1** (Image-Line forum, 2024-03-29; «preliminary» остаётся в формулировке; 2024.1.2 — известный кворк с подсветкой новых CLAP в plugin manager). Т.е. нумерация «21.2» из вводной = эпоха переименования на годовые версии.
- **nih-plug (Rust, MIT/Apache, 3058★)** экспортирует CLAP — license-clean (наше правило). Конкретных кейсов «nih-plug-плагин в FL» в открытом поиске не нашёл — но CLAP-стандарт хост-агностичен; «preliminary» у FL = тестировать на спайке.
- **Архитектурная цена плагин-кокпита: не решает задачу.** CLAP-плагин получает аудио-хостинг (process/events/state), но **НЕ control-surface хоста**: из плагина нельзя управлять playlist/mixer/channels FL — «двусторонее видение» через плагин ограничено «нашим окном внутри FL» без владения проектом. Трудозатраты L (перенос UI в CLAP-шную модель + компиляция под Win/mac), выигрыш — только бренд-присутствие в FL.
- **Где CLAP реально наш путь:** наши **nih-plug-инструменты (P-Timbre/P-генераторы) как CLAP-плагины в FL и SoundCraft одновременно** — это PRD V2, не сопряжение.

## 4. Альтернативы

| Механизм | Факты | Вердикт |
|---|---|---|
| **`.flp` парсинг/генерация** | [PyFLP](https://github.com/demberto/PyFLP) — 🔴 **GPL-3.0**, 231★, push 2026-02-16 — «unofficial parser for FL Studio project and preset files» (чтение; запись/генерация — не заявлена в README, проверять при потребности); FLStudioMCP делает offline-`flp` + **.fst/.flp patch-mining** своим кодом (MIT — можно перенимать) | Чтение проекта офлайн — **полезное дополнение** (Loop X-Ray по чужому проекту, diff-патчей); генерация `.flp` — сомнительна (полузакрытый формат + GPL-путь). Как внешний процесс GPL ок |
| **OSC** | в FL **нет родного OSC** — только через те же MIDI Remote Script мосты (т.е. это надстройка над п.2, не альтернатива) | ❌ как отдельный механизм |
| **MIDI clock/sync** | FL умеет slave/sync по MIDI — синхронизирует транспорт/темп, но не переносит данные | ✅ как дополнение к мосту (синхрон плейбека превью с FL-транспортом — позже) |
| **Drag&drop .mid/.wav** | уже работает (позиционирование v2.2) | ✅ остаётся универсальным fallback |
| **VST/AAX-написание на C++** | VST3-биндинги GPLv3 — наш запрет (аудит №1); AAX — Pro Tools only, закрытый SDK | ❌ против лицензионного гейта; CLAP (п.3) — наш путь вместо этого |

## 5. Вердикт-таблица: три архитектуры

| Критерий | **A. FLStudioMCP как DawBackend-fl** (использовать/форк MIT) | **B. CLAP-плагин кокпита** (nih-plug) | **C. `.flp`-файловый пайплайн** (PyFLP-стиль) |
|---|---|---|---|
| Двусторонее видение | ✅ full (inspect/live API → кокпит; команды → FL) | ⚠️ только «наш UI в FL-окне», control-surface нет | ⚠️ офлайн-обмен файлами, без live |
| Потери настроек | мин. для каналов/микс/паттернов/параметров; ❌ playlist clip-level (API FL); patch-state через .fst-mining | аудио-ок, проект не трогаем | чтение ок; запись/генерация .flp — не подтверждена |
| Качество переноса MIDI | native piano-roll через staging+hotkey (работает, чуть грязно) | — | через .mid drag&drop — чисто |
| Трудозатраты | **S** (подключить сервер) → **M** (DawBackend-fl-адаптер поверх) | **L** | **M–L** |
| Лицензия | 🟢 MIT (атрибуция при форке) | 🟢 MIT/Apache (nih-plug) | 🔴 PyFLP GPL-3.0 — только внешний процесс |
| Риски | API-дрейф FL (stubs unmaintained) → пин версий FL, тесты на сборке; wake-обязателен на FL 2026; Windows/mac только | «preliminary» CLAP у FL; UI-перенос дорогой | полузакрытый формат; запись непроверена |
| Зависимость | сторонний активный проект (18★) — но MIT + переносимая механика | свой код | свой код |

### Рекомендация Scout'а

1. **Стратегия: вариант A, ступенчато.** (i) Спайк: подключить flmcp к кокпиту как второй stdio-MCP (как midi-gen) на машине с FL — проверить S3-каналы/S5-playlist/рендер против нашего DawBackend-словаря; (ii) DawBackend-fl-адаптер поверх их компакт-каталога (с атрибуцией FLStudioMCP в THIRD_PARTY_NOTICES/README); (iii) недостающее (если их 253 не покроют) — заимствовать механику file-transport+CC-119-wake в свой код (MIT позволяет, документация переноса готова).
2. **«Без потерь настроек» — реалистичная планка**: каналы с инструментами/параметрами и микс-состояние — да (включая .fst-mining); **playlist clip-level — не даёт сам FL API** (обход: паттерн→drag&drop .mid или наш .mid-import на канал). Это ограничение Image-Line, не нашего моста — фиксировать в ожиданиях пользователя.
3. **Платформа**: FL живёт на Windows/macOS — кокпит для этого сценария собирать туда же (Tauri умеет); на Linux-машине владельца FL-контур — через другой компьютер/VM, file-transport локален, сетевой слой — только если FL и кокпит разнесены (вне спайка).
4. **CLAP — не для сопряжения**: в PRD V2 как способ поставки наших инструментов (nih-plug) в FL и SoundCraft одним бинарем; спайк «nih-plug CLAP в FL» отложить до P-Timbre.
5. **MIDI clock** —later-улучшение синхрона превью с FL-транспортом; **PyFLP (GPL, процесс)** — офлайн-чтение чужих проектов для X-Ray-диффов, если спросят.

## Источники (все 2026-12-11)

- geezoria/FLStudioMCP: README (полный, incl. Architecture/Platform support), docs/LIMITATIONS.md (per-area limits), docs/FL_API_2026.md (sandbox 2025+, API 37→45, unmaintained stubs), GitHub API (MIT, 18★, push 2026-12-10); официальные stubs: il-group.github.io/FL-Studio-API-Stubs
- CLAP: Image-Line forum changelog FL 2024.1 Beta 3 («Preliminary CLAP… supported») + 2024.1.2 thread (plugin manager кворк)
- PyFLP: GitHub API (GPL-3.0, 231★, push 2026-02-16) + README (parser)
- nih-plug: GitHub (3058★) — контекст из аудита №1 (CLAP export license-clean)
- Наше: docs/dawbackend-spec.md, docs/ableton-bridge-plan.md, позиционирование v2.2, темы №1/№11 (FLStudioMCP в watch), PRD P-Timbre
