# Документация

Индекс `docs/`. Документы делятся на три типа: **управляют кодом**
(спеки и контракты — их нарушение = баг), **описывают продукт**
(PRD, методология) и **исторические отчёты** (зафиксированные прогоны
и разведки; не обновляются, ценность — в датированных фактах).

**Терминология:** в исторических отчётах встречаются ранние имена ролей
(Кодер, Разведчик, Папа). С 2026-12-03 действует номенклатура v2:
**Core Engineer** (Rust-ядро), **GUI Engineer** (кокпит), **OSS Scout**,
**UX Architect**, **Lead** (архитектура, ревью, релизы).

## Продукт и методология

| Документ | Что внутри |
|---|---|
| [prd-l2t-v0.2.md](prd-l2t-v0.2.md) | PRD: видение, ЦА по фазам, метрика Acceptance Rate, риски, Pro-путь |
| [ai-development.md](ai-development.md) | методология агентной разработки: роли, конвейер, цифры, скрины |

## Контракты и спецификации — управляют кодом

| Документ | Что внутри | Статус |
|---|---|---|
| [ipc-contract.md](ipc-contract.md) | типы кокпит↔ядро — единственное место определения | факт: v0.3 |
| [dawbackend-spec.md](dawbackend-spec.md) | контракт адаптеров DAW (deep-интеграция) | Wave 2 |
| [ui-screens-v0.md](ui-screens-v0.md) | поэкранная интеракция S0–S7, каталог ошибок | реализовано v0.3 |
| [ui-mix-assistant-v0.md](ui-mix-assistant-v0.md) | панель Микс: карточки предложений, undo-культура | реализовано v0.3 |
| [ui-acceptance-rate-v0.md](ui-acceptance-rate-v0.md) | панель Статистика: pull-семантика C7 | реализовано v0.3 |
| [ui-architecture-proposal.md](ui-architecture-proposal.md) | архитектура AI-нативного интерфейса (слои, паттерны) | принят |
| [ui-v04-spec-draft.md](ui-v04-spec-draft.md) | v0.4: рабочая сессия из окна + P-Mix UI | проект, принят к исполнению |
| [ableton-bridge-plan.md](ableton-bridge-plan.md) | план Ableton Bridge (deep-слот) | Wave 2 |
| [frontend-env-setup.md](frontend-env-setup.md) | как поднять окружение: Debian 13 → Tauri v2 + React | актуальный |

## Исторические отчёты — зафиксированные прогоны

| Документ | Что внутри |
|---|---|
| [engine-spike-report.md](engine-spike-report.md) | спайк SoundCraft v0.20.1 headless-CLI (основание выбора движка) |
| [frontend-spike-report.md](frontend-spike-report.md) | WebKitGTK-спайк недели 1 (манифест окон, политика без мерцания) |
| [e2e-report.md](e2e-report.md) | E2E полного контура из окна + «Save WAV» (этап 2) |

## OSS-разведка — 11 отчётов (исторические)

| Документ | Тема | Вердикт |
|---|---|---|
| [oss-recon-engines.md](oss-recon-engines.md) | №7 headless-путь к аудио-движкам | SoundCraft standalone ratified |
| [oss-recon-ui.md](oss-recon-ui.md) | UI-библиотеки и «конфетки» | выбор стека кокпита |
| [oss-recon-soundfonts.md](oss-recon-soundfonts.md) | №2 soundfonts для превью-рендера | отложено |
| [oss-recon-telegram.md](oss-recon-telegram.md) | №3 Telegram-доставка | отклонено владельцем |
| [oss-recon-upstream-watch.md](oss-recon-upstream-watch.md) | №4 апстрим-патруль SoundCraft + analyzer | watch-список |
| [oss-recon-mcp.md](oss-recon-mcp.md) | №9 каталог MCP-серверов | 0/7 install |
| [oss-recon-mcp-2.md](oss-recon-mcp-2.md) | №11 второй список MCP | 0/7 install; находка: audial-mcp |
| [oss-recon-mcp-security.md](oss-recon-mcp-security.md) | №10 секьюрити-верификация MCP | правило NOVERIFY=reject |
| [oss-recon-mcp-directories.md](oss-recon-mcp-directories.md) | №13 каталоги MCP (M8ven/Agensi) | верификация аутрича |
| [oss-recon-mix-commands.md](oss-recon-mix-commands.md) | №8 каталог mix/мастеринг-команд движка | базис P-пути |
| [oss-recon-competitors.md](oss-recon-competitors.md) | №12 конкурентный патруль | audial-mcp = SaaS-сигнал |
