# CHANGELOG

Все заметные изменения L2T Copilot документируются в этом файле.
Формат: [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/),
версионирование — [SemVer](https://semver.org/lang/ru/).

## [0.2.0] — 2026-12-01

### Added
- **Кокпит: все экраны S0–S7 на живом IPC** — Loop X-Ray (конф-бары,
  гипотеза ×2, adopt), Channel Rack (chips, версии, accept/reject),
  призрачные ноты, Playlist (read-only проекция), Self-Check (светофор,
  relative-key), AI Dock, Bus Inspector.
- **Панель AI Mix Assistant** (контракт v0.3, C8): mix_snapshot-сводка без
  фейдеров + карточки-предложения {track, param, current, suggested,
  rationale, confidence}; apply по одной карточке; откат под флагом.
- **Панель Acceptance Rate** (контракт v0.3, C7): «Ты оставляешь N из M»,
  per-канал строки с лентой версий, приватность — всё локально из
  manifest.json.
- **Mastering Targets (P-Master)** — `export_track` с целью громкости
  (`spotify` −14 / `apple` −16 / `loop` — громкость исходного лупа):
  точный гейн через scratch-сессию движка при запасе по пику, иначе
  normalize-потолок −0.1 dBFS; честный отчёт {achieved_lufs, delta, verdict}.
- **Reference-matching** — normalize к громкости исходного лупа
  («продолжение лупа на его уровне»); нет эталона — bounded-ошибка.
- **melody generator** (midi-gen): lead-партия над аккордами —
  пентатоника лада с проходящими (регистр 60..76), 3 ритм-стиля
  (sparse/flow/syncopated), разрешение в тонику; детерминизм
  байт-в-байт. Инструменты шины — 4.
- **Rust-ядро v0.3 контракта**: get_acceptance_stats, mix_suggest,
  apply_mix (serde-типы + фасады; TS-зеркало синхронно).

### Changed
- **Адаптер с авто-детектом среды**: в Tauri-окне — живое ядро, в браузере
  — mock; «Connection refused» в дев-харнессе исчез.
- Голос всех текстов репозитория — мейнтейнерский, без личных данных
  (пути через HOME, автор коммитов — noreply-ник).

### Fixed
- revert-mix под флагом до появления revert_mix в Rust-ядре.
- tauri-build: явный пустой features (релиз-встраивание фронта).

## [0.3.1] — 2026-12-11

### Changed
- **Окно кокпита 1180×900** с отсечкой по рабочей области экрана
  (Self-Check отчёт и Rack помещаются целиком; проверено на масштабе
  GDK_SCALE=3 — окно не выходит за границы).
- **Шапки карточек Rack — одна строка во всех состояниях** (раньше
  переносились по-разному: 17 px в готовом, 41 px в принятом).
- **Иконки приведены к единому стилю Lucide** вместо смеси эмодзи и
  глифов.
- Кнопка X-Ray «Сгенерировать партии» переименована в «К каналам» —
  подпись теперь честна о действии (навигация, генерация — по кнопкам
  каналов).

### Fixed
- Ошибка анализа S1 больше не показывается трижды одновременно —
  зона броска + строка Dock, полоса X-Ray только при открытом X-Ray.
- **apply_mix отказывает устаревшим предложениям** (R7): каждое несёт
  отпечаток состояния микса на момент mix_suggest; если микс менялся —
  bounded-ошибка «снимок устарел — запустите mix_suggest заново» вместо
  тихого применения к устаревшей картине. Старый провод без отпечатка
  работает как раньше.
- Предсуществующий clippy-ворнинг шелла (test module в конце lib.rs).

### Security
- Из capabilities главного окна убраны права спайка
  (create-webview-window, webview-close, set-always-on-top, set-title) —
  минимальная поверхность.

### Added (контракт v0.4-провод, UI-зеркало)
- TS-контракт синхронизирован с ядром: fingerprint карточек, LoopRef,
  формы import_audio/import_mid, mix_suggest_session.

## [0.3.0] — 2026-12-07

### Added
- **S0-оверлей «Разбудить движок»**: появляется после короткой задержки,
  если движок не поднялся — что ждёт, что работает без него; при быстром
  «up» не мигает. Опрос движка при прогреве.
- **S7 Bus Inspector** — выдвижной журнал шины: время, команда, статус,
  длительность.
- **MCP tool-annotations** — все 9 инструментов шины получили
  readOnlyHint/destructiveHint/idempotentHint/openWorldHint
  (совместимость с каталогами, информативность для хостов).

### Fixed
- **R1–R13** (ревью-батч): Self-Check больше не подменяет эталон лупа
  (split analyze_report/analyze_loop), гейн мастера клэмпится по запасу
  true-peak, rejected/manifest_ok в статистике, bounce-копия в workspace
  для анализа, стерео-pan читается корректно, band-дельта в дБ,
  регистрация mix_*/stats-команд в шелле.

## [Unreleased]

### Added (v0.4, в работе)
- **Контракт v0.4-зазоры в ядре**: import_audio/import_mid (свои
  .wav/.mid дорожкой, копия в workspace), loop_reference (эталон лупа
  переживает рестарт), mix_suggest_session (карточки баланса по живой
  сессии — гейн-баланс, pan-split, mute/solo-диагностика; без LUFS —
  он появляется только с bounce).

### Planned
- **Рабочая сессия из окна**: сохранить проект → закрыть → открыть
  завтра; импорт своих материалов развилкой «анализ / дорожкой».
  Спека: [ui-v04-spec-draft.md](docs/ui-v04-spec-draft.md).
- **P-Mix UI** поверх живой сессии.
- **Дизайн-язык v1 «Умное железо»**: светлая индустриальная панель
  (TE-направление), ночной режим тоновой инверсией. Спека:
  [ui-design-language-v1.md](docs/ui-design-language-v1.md).
- **AI-мастеринг**: мастеринг брошенного лупа с подбором инструментала
  и мастеринг собранного трека целиком (приоритет владельца — выше
  интеграции с DAW).
- Кроссплатформенные бандлы Windows (NSIS/MSI) и macOS (WKWebView) —
  CI-матрица собирает с 0.3.0, публикация по готовности движков.

## [0.1.0] — 2026-11-22

MVP-милстоун: полный контур «анализ лупа → генерация партий → DAW →
рендер → Self-Check» верифицирован end-to-end; кокпит подключён к
standalone-движку из webview.

### Added
- **midi-gen MCP-сервер** (`src/mcp_servers/midi_gen`): `generate_bassline`
  (5 рукописных стилей: basic/octaves/syncopated/walking/sub),
  `generate_chord_progression` (minor i-VI-III-VII / major I-V-vi-IV,
  voiceled-голосоведение: движение голосов 4 против 7 у block),
  `generate_drum_pattern` (kick/snare/hat + вариации-филлы на 4-м такте);
  детерминированный вывод, контракт `embed_tempo=False` (сессия — источник
  истины темпа).
- **qwen_bridge MCP-сервер** (`src/mcp_servers/qwen_bridge`): слот «Мозг» —
  brain.chat/memory_search/forget/personas/vision_analyze поверх локального
  LLM-стека (OpenAI-совместимый :5000), bounded-ошибки, мок-тесты.
- **l2t-core** (`crates/l2t-core`): Rust-ядро — MCP-клиенты (rmcp 3.11 +
  tokio), типизированные фасады (analyze_loop-композит с обходом sections-
  паники апстрима), staging/manifest (инструментация Acceptance Rate),
  render_preview (fluidsynth-сайдкар + авто-детект soundfont), engine slot
  (SoundCraft standalone).
- **Кокпит** (`ui/`): Tauri v2 + React — CockpitApi (mock/tauri адаптеры),
  призрачные ноты (ghost piano roll), TopBar/AI Dock/toasts, S0–S7-каркас.
- **Контракт фронт↔ядро** (`docs/ipc-contract.md` v0.2): команды/события/
  данные; зазоры C1–C6 закрыты, T1 — v1.
- **core**: `keys.py` (relative-key equivalence для Self-Check),
  `midi_io.py` (единый формат нот {note, start, end, velocity, channel}).
- **Разведки** (`docs/oss-recon-*.md`): UI-библиотеки (audio-ui copy-in),
  движки (SoundCraft standalone — единственный permissive кандидат;
  рынок проверен), soundfonts (MuseScore_General/FluidR3 MIT), Telegram
  (aiogram MIT / python-telegram-bot GPL-3.0 — не брать), upstream-watch.
- **Спеки**: `ui-screens-v0.md` (S0–S7 + матрица «кнопка→контракт»),
  `ui-acceptance-rate-v0.md`, `ui-architecture-proposal.md` v0.4 («Кокпит
  над шиной»), `dawbackend-spec.md`, DECISION.md (форк-триггеры).
- **CI** (`.github/workflows/ci.yml`): pytest + cargo test на каждый push.
- **examples/**: 5 CC0-лупов + 1 MIDI (лицензии проверены по страницам OGA,
  BPM/тональность проставлены анализатором).
- **DEPENDENCIES.md**: лицензионный манифест (39 Py + 118 Rust крейтов,
  0 копилефт).

### Fixed
- **isError-текст на mcp SDK 2.x**: произвольные исключения теряли текст —
  `_bounded`-обёртка через `ToolError` (`mcp.server.mcpserver.exceptions`).
- **embed_tempo-контракт**: генераторы не вшивают set_tempo по умолчанию —
  импорт MIDI больше не перезаписывает темп-карту сессии молча (upstream
  issue storytold/soundcraft#1702, opt-in-часть).
- **Фантомные NoteOn-события** убраны из вывода генератора (пауза вместо
  фантома).

### Known issues
- audio-analyzer-rs: `full_analysis` паникует в sections-анализе на коротких
  файлах (upstream issue JuzzyDee/audio-analyzer-rs#3; обход — композит
  саб-тулов в ядре). Апстрим неактивен 8+ мес — бинари пинсятся.
- SoundCraft-плагин (ZCode) не содержит CLI-стека — кокпит использует
  standalone v0.20.1 (обе версии не смешиваются: правило один-движок-на-сессию).
