# OSS-разведка №16: Windows-дистрибуция — что нужно для «рабочий кокпит из коробки»

**Автор:** OSS Scout · **Дата:** 2026-12-13 · **Для:** Lead, Core (проектировать packaging), владелец · **Тема:** кент-тест «друг с Windows + FL Studio» — инсталлятор, ставящий РАБОЧИЙ кокпит без «поставь Python»
**Методика NOVERIFY:** SoundCraft v0.21.0 Windows-portable **скачан и распакован** (содержимое перечислено), audio-analyzer release-ассеты сняты API, PyPI-метаданные flmcp-studio проверены (wheel), loopMIDI-сайт жив (HTTP 200), Tauri/SmartScreen — общедокументированные механики. Все факты датированы.

---

## TL;DR

**Все движки имеют Windows-бинарники — главное препятствие не в них:** SoundCraft v0.21.0 portable содержит `soundcraft-cli.exe` (11.7 MB) из коробки (проверено распаковкой), audio-analyzer v1.0.0 даёт `x86_64-pc-windows-msvc.zip` (мы pinned на этом же релизе). Единственный блок «Python-двойника» — **midi-gen и flmcp-studio** (оба Python-wheels): решение — **один embedded-Python runtime в инсталляторе** (python-build-standalone), в который кладутся оба пакета + `.cmd`-обёртки как sidecar-точки входа (S–M), либо PyInstaller-сборка midi-gen в exe (M, с риском AV-ложняков). Подпись кода — единственный пункт «за деньги»: без неё SmartScreen покажет «More info → Run anyway» (для приватного кент-теста — приемлемо, предупредить кента).

---

## 1. SoundCraft (движок) — ✅ готово из релиза

| Факт | Источник |
|---|---|
| Latest = **v0.21.0** (наш pin v0.20.1 — апстрим ушёл на минор вперёд; для кент-теста можно остаться на 0.20.1 или поднять пин — решение Core/Lead при ребазе) | GitHub API releases/latest |
| **`soundcraft-0.21.0-windows-x64-portable.zip` (27.5 MB) содержит: `soundcraft-cli.exe` (11.7 MB) + `soundcraft.exe` (56 MB) + LICENSE-MIT/LICENSE-APACHE/NOTICE/ATTRIBUTION/portable.txt** — **распаковано и проверено** (`unzip -l`) | скачивание ассета |
| Плюс **`windows-x64.msi` (20.9 MB)** — штатный установщик; arm64 тоже есть | GitHub API |
| Лицензия dual MIT/Apache — бандлинг exe в наш инсталлятор license-clean (приложить NOTICE/ATTRIBUTION — уже в zip) | содержимое zip |

**Вердикт: S** — включить `soundcraft-cli.exe` из portable-zip (или установить MSI-тихо) в ресурсы инсталлятора; пин версии = пин скачанного файла. Сборка из исходников на Windows не нужна.

## 2. audio-analyzer-rs — ✅ готово из релиза (тот же, что мы pinned)

| Факт | Источник |
|---|---|
| Latest релиз **v1.0.0 (2026-03-13)** — тот же, что наш `~/bin`-пин; ассеты включают **`audio-analyzer-x86_64-pc-windows-msvc.zip` (3.18 MB)** и `win32-x64.mcpb` (2.2 MB) | GitHub API releases/latest |
| Апстрим по-прежнему тих (март 2026) — пин на v1.0.0 без изменений; sections.rs-паника обходит наши суб-инструменты на всех ОС | наша память №4 |

**Вердикт: S** — распаковать msvc-zip в ресурсы (то же дерево CLI+MCP-сервер, что на Linux).

## 3. midi-gen + flmcp-studio (Python-компоненты) — выбор пути поставки

Оба — Python: наш `l2t-midi-gen` (wheel, deps mido/mcp/httpx) и `flmcp-studio` (PyPI wheel; у кента нужен для FL-моста, тема №14). **Поправка Lead (2026-12-31, PyPI JSON API):** актуальная версия — **2.0.0**, `requires-python >=3.10`, License-Expression MIT; в индексе 14 релизов 0.4.0…2.0.0 — в первоначальной версии этого документа версия 0.4.0 была первым файлом индекса, а не актуальной. Апстрим бежит быстро (1.0.0 → 2.0.0 за 20 дней): в сборке **пин версии обязателен**, мажор проверяется спайком. Пути:

| Путь | Как | Трудозатраты | Риски |
|---|---|---|---|
| **A. Embedded Python runtime (рекомендую)** | [python-build-standalone](https://github.com/astral-sh/python-build-standalone) (astral-sh, те же сборки, что у uv; Windows x64 выгрузка ~25–35 MB) кладётся в `resources/runtime/`; в инсталлятор входит наш wheel + `flmcp_studio` wheel (или pip-инсталляция при первом запуске); точка входа — `.cmd`/`.exe`-стаб (`runtime\python.exe -m mcp_servers.midi_gen.server` и `runtime\Scripts\flmcp.exe`) | **S–M** (одно повторяемое действие в CI: download runtime → venv/pip install → zip) | размер инсталлятора +~40 MB; предсказуемо, без компиляции, апгрейд = замена wheel'а |
| B. **PyInstaller onefile** для midi-gen (`midi-gen-server.exe`) | `pyinstaller --onefile server_entry.py`; для flmcp аналогично | **M** (фиксы hidden-imports для mcp SDK/anyio/pydantic; CI-Windows-сборка; тест) | старт 1–2 с (распаковка) — терпимо для long-running stdio; **известные AV-ложняки на onefile-заглушки** (буст-паттерн сообщества PyInstaller) — с подписью риск ниже |
| C. **Nuitka** | компиляция в нативный exe | **L** (дольше сборки, хитрый с mcp-SDK) | те же AV-вопросы; выигрыш против B минимален для нашего кейса |
| D. **uv у кента** (`winget install astral-sh.uv`, затем `uv tool install`) | требует сетевой шаг + сторонний инсталлер | **S** | нарушает «из коробки»; годится как dev-путь для нас, не для кента |

**Вердикт: путь A** — единый embedded-runtime покрывает midi-gen И flmcp одним механизмом; flmcp при этом доступен нашему кокпиту как `resources\...\flmcp.exe`-эквивалент (stdout-stdio MCP — совместимо с нашей шиной). Нюанс flmcp: `flmcp install`-режим (клиент-регистрация Claude/Cursor) кенту не нужен — кокпит сам спавнит сервер; нужен только **пререквизит FL-скриптов** (`device_FLStudioMCP.py` копирование + registry-автоассайн — их инсталлятор делает сам при `install`; на нашем кент-спайке прогнать их `install`/`doctor`).

## 4. Tauri sidecar + грабли Windows

| Механика | Факт |
|---|---|
| **externalBin** | `bundle.externalBin` в tauri.conf.json принимает внешние бинари; на Windows Tauri требует имя с суффиксом target-triple (`soundcraft-cli-x86_64-pc-windows-msvc.exe`) и кладёт их в ресурсы инсталлятора. Альтернатива, которую мы фактически уже используем (v0.3.1 спавнит движки из `~/bin`): в lib.rs спавнить `std::process::Command`/tokio от **абсолютного пути из `resource_dir()`** — PATH не нужен вообще; externalBin — чисто packaging-механика доставки файлов |
| Подпись / SmartScreen | **Без сертификата**: MSI/NSIS-инсталлятор при первом запуске получает «Windows protected your PC» (SmartScreen reputation) — кент жмёт «More info → Run anyway»; запуски exe-стабов дальше без пугалок. Defender обычно молчит; **сторонние AV дают ложняки на PyInstaller-onefile** (документированный паттерн) — с путём A (embedded-python) такой риск отсутствует |
| Подпись кода (если захотим убрать пугалку) | **Azure Trusted Signing** (~$9.99/мес, Microsoft-траст, принят у OSS-проектов как стандарт indie-подписи) — решение владельца, не блокер кент-теста |
| PATH | не задействуем (всё из resource_dir) |

## 5. FL-мост у кента (Windows-full, тема №14)

- flmcp на Windows — **полная поддержка**: `flmcp install` копирует FL-скрипты и делает **registry-автоассайн** контроллера сам; `flmcp doctor` диагностирует.
- **MIDI-wake на FL 2026 — обязателен** (OnIdle не вызывается): нужен **loopMIDI** (бесплатный драйвер Tobias Erichsen, tobias-erichsen.de — жив, HTTP 200 2026-12-13). Отдельный маленький установщик в чек-листе (или его MSI-тихая установка нашим инсталлятором).
- Файл-транспорт моста — локальные JSON в известной директории (`FLMCP_BRIDGE_DIR`-override при нужде); наш кокпит должен указать ту же директорию → конфиг-строка для Windows-пути.

---

## Чек-лист «Windows-инсталлятор ставит рабочий кокпит из коробки»

| # | Пункт | Трудозатраты | Зависит от |
|---|---|---|---|
| 1 | Взять `soundcraft-cli.exe` + `soundcraft.exe` из v0.21.0 (или 0.20.1-пин) portable-zip в ресурсы; решить вопрос поднятия пина | **S** | решение Core/Lead (0.20.1 vs 0.21.0) |
| 2 | Взять `audio-analyzer-x86_64-pc-windows-msvc` из v1.0.0 (наш текущий пин) в ресурсы | **S** | — |
| 3 | Embedded-Python runtime (python-build-standalone) + наши wheels (midi-gen) + flmcp_studio wheel; `.cmd`/стабы-точки входа | **S–M** | Core: CI-джоб в release-workflow |
| 4 | Спавн движков из `resource_dir()` на Windows (lib.rs пути — наш текущий паттерн `~/bin` → `resources`); smoke-тест spawn всех трёх на Win | **M** | Core (Rust-ядро) |
| 5 | CI: win-бандл уже зелёный с 0.3.0 — добавить шаги 1–3 в release-workflow (download/copy); не публиковать пока | **S** | Core |
| 6 | SmartScreen-инструкции кенту («More info → Run anyway») ИЛИ Azure Trusted Signing (~$9.99/мес) — решение владельца; путь A (§3) исключает PyInstaller-AV-ложняки | **S** (инструкции) / **M** (подпись) | владелец (деньги/комфорт) |
| 7 | FL-мост у кента: loopMIDI-драйвер (+тихая установка в инсталлятор при желании), прогон `flmcp install` + `doctor`, FL 2024+ любой edition с MIDI-scripting; **Windows-only сценарий** (FL не Linux) | **M** | кент-тест-скрипт; FL у кента уже есть |
| 8 | Тест-матрица: открывается ли кокпит, spawn движков, analyze→generate→bounce end-to-end, FL-loop при наличии FL у кента | **M** | после 1–5 |

**Итог:** без подписи инсталлятор остаётся «пугающим при первом запуске» (одно нажатие кента), но функционально полный; суммарно до кент-теста — ~3–5 дней инженерии (Core) при готовых движках. Все license-обязательства закрываются NOTICE/ATTRIBUTION-файлами (уже идут в SoundCraft zip; наши — DEPENDENCIES.md процедура).

## Источники (2026-12-13)

- SoundCraft releases/latest GitHub API (v0.21.0) + **скачанный** `soundcraft-0.21.0-windows-x64-portable.zip` (unzip -l: soundcraft-cli.exe 11.7 MB, soundcraft.exe 56 MB, LICENSE-*, NOTICE, ATTRIBUTION, portable.txt) + windows-x64.msi 20.9 MB
- JuzzyDee/audio-analyzer-rs releases API (v1.0.0: `audio-analyzer-x86_64-pc-windows-msvc.zip` 3.18 MB, `win32-x64.mcpb`)
- PyPI flmcp-studio: simple-index 2026-12-13; **версия уточнена 2026-12-31 по PyPI JSON API** (`/pypi/flmcp-studio/json`: 2.0.0, ≥3.10, MIT); tobias-erichsen.de/software/loopmidi.html (HTTP 200)
- Tauri externalBin/target-triple, SmartScreen-reputation и Azure Trusted Signing — общедокументированные механики (tauri.conf, MS docs); PyInstaller onefile AV-ложняки — известный паттерн сообщества
- Контекст: темы №14 (flmcp архитектура/платформы), №4/№7 (пины движков), CI win-бандлы зелёные с 0.3.0 (память проекта)
