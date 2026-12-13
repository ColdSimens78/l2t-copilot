//! Rust-ядро кокпита: Tauri-обёртка над l2t-core (CockpitCore).
//!
//! Граница по §6 proposal v0.3 + docs/ipc-contract.md v0.1: React зовёт
//! типизированные команды, ЯДРО — единственный владелец MCP-клиентов
//! (stdio). Серверы шины на WebSocket не переводятся. События (bus_log /
//! suggestion_updated / host_status) эмитятся после каждого вызова.
//!
//! Спайк-харнесс spike_report (UI-модуль) сохранён — WebKitGTK-спайк
//! продолжается параллельно основной работе.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use l2t_core::contract::{
    AcceptResult, AcceptanceStats, AdoptLoopParams, AdoptResult, AnalyzeLoopInput, ApplyMixInput,
    BusState, EngineState, ExportTrackInput, ExportTrackOutput, GeneratePartParams, HostStatus,
    GetChainsInput, ImportTrackInput, InsertBypassInput, InsertParamInput, InsertParamsInput,
    InsertPluginInput, InsertRemoveInput, InsertChains, LoopRef, ManifestRecord,
    MasterSuggestInput, MasterTarget, MixApplyResult, MixMuteInput, MixSuggestInput,
    MixSuggestions, PartVersion, RegenerateParams, RunSelfCheckInput, SelfCheckReport, Suggestion,
    SuggestionUpdated, XRayReport,
};
use l2t_core::CockpitCore;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalRect, PhysicalSize, State};
use tokio::sync::Mutex;

/// Спайк-харнесс: JS пишет результат проверки, Rust печатает `SPIKE key=value`
/// в stdout родительского процесса — программное доказательство для отчёта.
#[tauri::command]
fn spike_report(key: String, value: String) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "SPIKE {}={}", key, value);
    let _ = out.flush();
}

// ---------------------------------------------------------- события ------

/// Разослать накопленный журнал шины (правило «таймаут ≠ отказ»: UI
/// показывает ⏱ → inspect → ✓/✗, а не молчаливый ретрай).
fn emit_bus_log<R: tauri::Runtime>(app: &AppHandle<R>, core: &mut CockpitCore) {
    for entry in core.take_bus_log() {
        let _ = app.emit("bus_log", entry);
    }
}

fn emit_suggestion(app: &AppHandle, suggestion: &Suggestion) {
    let _ = app.emit(
        "suggestion_updated",
        SuggestionUpdated {
            part: suggestion.part,
            version: suggestion.version,
            suggestion: suggestion.clone(),
        },
    );
}

// ---------------------------------------------------------- команды ------

#[tauri::command]
async fn analyze_loop(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: AnalyzeLoopInput,
) -> Result<XRayReport, String> {
    let mut core = core.lock().await;
    // C5 (v0.2): дроп-зона может дать путь вне workspace — тогда копию
    // в staging/loops анализируем (правило шины №1).
    let report = if input.copy_into_workspace.unwrap_or(false) {
        core.analyze_loop_copied(std::path::Path::new(&input.path)).await
    } else {
        core.analyze_loop(std::path::Path::new(&input.path)).await
    }
    .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(report)
}

#[tauri::command]
async fn generate_part(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: GeneratePartParams,
) -> Result<Suggestion, String> {
    let mut core = core.lock().await;
    let suggestion = core
        .generate_part(input.tool, input.params)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    emit_suggestion(&app, &suggestion);
    Ok(suggestion)
}

#[tauri::command]
async fn regenerate(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: RegenerateParams,
) -> Result<Suggestion, String> {
    let mut core = core.lock().await;
    let suggestion = core
        .regenerate(input.part, input.params_diff)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    emit_suggestion(&app, &suggestion);
    Ok(suggestion)
}

#[tauri::command]
async fn accept_part(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: PartVersion,
) -> Result<AcceptResult, String> {
    let mut core = core.lock().await;
    let result = core
        .accept_part(input.part, input.version)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    // статус сменился на accepted — фронт обязан увидеть новую версию
    if let Some(s) = core.suggestion(input.part).cloned() {
        emit_suggestion(&app, &s);
    }
    Ok(result)
}

#[tauri::command]
async fn reject_part(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: PartVersion,
) -> Result<(), String> {
    let mut core = core.lock().await;
    core.reject_part(input.part, input.version).map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    if let Some(s) = core.suggestion(input.part).cloned() {
        emit_suggestion(&app, &s);
    }
    Ok(())
}

/// Контрактная команда: состояние DAW-хоста. Этап 1 — engine: down
/// (host_status эмитится и при старте: Screen 0 «Разбудить движок»).
#[tauri::command]
async fn get_bus_state(core: State<'_, Mutex<CockpitCore>>) -> Result<BusState, String> {
    Ok(core.lock().await.get_bus_state().await)
}

/// Снимок MCP-слотов шины (AI Dock / инспектор / Screen 0) — вне
/// ipc-контракта v0.1, внутренняя команда ядра.
#[tauri::command]
async fn get_mcp_slots(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let slots = core.get_mcp_slots().await;
    emit_bus_log(&app, &mut core);
    Ok(slots)
}

#[tauri::command]
async fn run_self_check(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: RunSelfCheckInput,
) -> Result<SelfCheckReport, String> {
    let mut core = core.lock().await;
    let report = core
        .run_self_check(std::path::Path::new(&input.bounce_path))
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(report)
}

/// Превью-рендер .mid → .wav сайдкаром FluidSynth (C2, конвенция
/// staging/<part>_v<N>.wav). Вне таблицы команд v0.2 — форс-рендер для
/// аудиции; generate_part уже рендерит автоматически.
#[tauri::command]
async fn render_preview(mid_path: String) -> Result<String, String> {
    l2t_core::preview::render_preview(std::path::Path::new(&mid_path))
        .await
        .map(|p| p.display().to_string())
        .map_err(|e| e.to_string())
}

/// «Save WAV» из окна (принцип владельца: трек уходит напрямую из
/// приложения): bounce движка в путь экспорта (default: workspace/export,
/// env L2T_EXPORT_DIR). С целью громкости — Mastering Targets v0
/// (контракт v0.2.1): normalize по пику + честный отчёт о дистанции до цели.
#[tauri::command]
async fn export_track(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: ExportTrackInput,
) -> Result<ExportTrackOutput, String> {
    let mut core = core.lock().await;
    let result = core
        .export_track(
            input.output_path.as_deref().map(std::path::Path::new),
            input.target.unwrap_or(MasterTarget::Bypass),
        )
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// adopt_loop (C1, контракт v0.2): BPM+key лупа → сессия движка
/// (event.tempo + key-маркер «Key: <тоналность>»).
#[tauri::command]
async fn adopt_loop(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    input: AdoptLoopParams,
) -> Result<AdoptResult, String> {
    let mut core = core.lock().await;
    let result = core
        .adopt_loop(input.bpm, &input.key, &input.source)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Bounce сессии движком (правило №5: ядро оркестрирует). Вне таблицы
/// v0.2 (daw.render — optional с хост-клиентом); путь внутри roots.
#[tauri::command]
async fn bounce(
    app: AppHandle,
    core: State<'_, Mutex<CockpitCore>>,
    path: String,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core.bounce_engine(std::path::Path::new(&path)).await.map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

pub mod commands {
    use super::*;

// v0.3-команды шелла: Acceptance Rate (C7) + AI Mix Assistant (C8).
// Отдельный модуль: `pub fn` + `#[tauri::command]` в корне lib.rs
// конфликтует макро-неймспейсом (E0255), здесь — scopes разные.
// pub — для шелл-теста (tests/commands.rs вызывает их напрямую).

/// Снимок уровней микса (v0.3, C8 — сводка панели [Микс], read-only).
#[tauri::command]
pub async fn mix_snapshot(core: State<'_, Mutex<CockpitCore>>) -> Result<Value, String> {
    Ok(core.lock().await.mix_snapshot().await)
}

/// Предложения микса (v0.3, C8): анализ bounce + snapshot + эвристика v0.
#[tauri::command]
pub async fn mix_suggest<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: MixSuggestInput,
) -> Result<MixSuggestions, String> {
    let mut core = core.lock().await;
    let result = core
        .mix_suggest(std::path::Path::new(&input.bounce_path))
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Предложения по живой сессии (v0.4, C10): карточки из снимка микса и
/// эталона лупа — без bounce и без LUFS.
#[tauri::command]
pub async fn mix_suggest_session<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
) -> Result<MixSuggestions, String> {
    let mut core = core.lock().await;
    let result = core.mix_suggest_session().await.map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Предложения мастера (v0.4.x, спека ui-mastering-v0): RULE/GUESS-карточки
/// цепи по замеру субъекта (луп дорожкой / bounce мастера), занятость
/// слотов — через C12 chains; применяется через apply_mix (§2 apply-культура).
#[tauri::command]
pub async fn master_suggest<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: MasterSuggestInput,
) -> Result<MixSuggestions, String> {
    let mut core = core.lock().await;
    let result = core
        .master_suggest(input.subject, input.target, input.track.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Применить предложения микса (v0.3, C8): каждое — один mix_*-вызов.
#[tauri::command]
pub async fn apply_mix<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: ApplyMixInput,
) -> Result<MixApplyResult, String> {
    let mut core = core.lock().await;
    let result = core.apply_mix(&input.proposals).await;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// A/B-мутька трека (панель Микс, §4: прямая команда — кнопка = команда).
#[tauri::command]
pub async fn mix_mute<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: MixMuteInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .mix_mute(input.tracks.as_deref(), input.on)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Статистика Acceptance Rate (v0.3, C7) из манифеста стейджинга.
#[tauri::command]
pub async fn get_acceptance_stats(
    core: State<'_, Mutex<CockpitCore>>,
) -> Result<AcceptanceStats, String> {
    Ok(core.lock().await.get_acceptance_stats())
}

// v0.4 · рабочая сессия из окна (ui-v04-spec §1): чтения «завтрашнего
// запуска». Аргументов нет, движка не трогают; формы — готовые типы ядра.

/// История каналов — записи staging/manifest.json целиком: снимок версии
/// партии и решение по ней. Отсутствующий или битый файл — пустой список
/// (как в ядре: манифест — лог, повреждение не блокирует интерфейс).
#[tauri::command]
pub async fn get_manifest(
    core: State<'_, Mutex<CockpitCore>>,
) -> Result<Vec<ManifestRecord>, String> {
    let dir = core.lock().await.staging_dir().to_path_buf();
    Ok(l2t_core::staging::staging_read(&dir))
}

/// Эталон лупа, переживший рестарт (C11): staging/loop_ref.json. Сам X-Ray
/// в ядре волатилен — окно предлагает «переанализировать» по этому пути.
/// None — записи нет: интерфейс честно говорит, что эталон не хранится.
#[tauri::command]
pub async fn loop_reference(
    core: State<'_, Mutex<CockpitCore>>,
) -> Result<Option<LoopRef>, String> {
    Ok(core.lock().await.loop_reference())
}

/// Где лежит рабочая сессия окна и что с ней сделал старт ядра — только
/// факты шелла. `exists` — файл на диске, виден и при спящем движке: отсюда
/// окно узнаёт «сессия уже опознана» на прогреве. `opened` — ядро держит её
/// открытой; движок поднят, а opened = false — файл не открылся: автосейма
/// нет, новый поверх старого не пишется.
#[derive(Debug, serde::Serialize)]
pub struct SessionInfo {
    pub path: String,
    pub exists: bool,
    pub opened: bool,
}

#[tauri::command]
pub async fn session_info(core: State<'_, Mutex<CockpitCore>>) -> Result<SessionInfo, String> {
    let path = l2t_core::resolve_session_path(&l2t_core::resolve_soundcraft_workspace());
    let opened = core.lock().await.session_path().is_some();
    Ok(SessionInfo {
        path: path.display().to_string(),
        exists: path.is_file(),
        opened,
    })
}

/// Импорт своего аудио-файла дорожкой (v0.4, C9): passthrough
/// file.import_audio; файл вне workspace ядро копирует в staging/imports.
#[tauri::command]
pub async fn import_audio<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: ImportTrackInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .import_audio(std::path::Path::new(&input.path))
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Импорт своего MIDI-файла дорожкой (v0.4, C9): passthrough
/// file.import_midi; чужой .mid может нести темп — темп-карта сессии
/// перезаписывается им (upstream #1702).
#[tauri::command]
pub async fn import_mid<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: ImportTrackInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .import_mid(std::path::Path::new(&input.path))
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Вставить плагин в свободный слот (v0.4.x, C12): занятый слот —
/// bounded-ошибка (движок молча заменяет — правка через insert_params).
#[tauri::command]
pub async fn insert_plugin<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: InsertPluginInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .insert_plugin(&input.track, &input.plugin, input.slot, input.params.as_ref())
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Убрать плагин из слота (v0.4.x, C12).
#[tauri::command]
pub async fn insert_remove<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: InsertRemoveInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .insert_remove(&input.track, input.slot)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Bypass-тумблер слота (v0.4.x, C12).
#[tauri::command]
pub async fn insert_bypass<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: InsertBypassInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .insert_bypass(&input.track, input.slot, input.on)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Правка одной ручки слота (v0.4.x, C12).
#[tauri::command]
pub async fn insert_param<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: InsertParamInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .insert_param(&input.track, input.slot, &input.param, input.value)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Правка пачки ручек слота (v0.4.x, C12).
#[tauri::command]
pub async fn insert_params<R: tauri::Runtime>(
    app: AppHandle<R>,
    core: State<'_, Mutex<CockpitCore>>,
    input: InsertParamsInput,
) -> Result<Value, String> {
    let mut core = core.lock().await;
    let result = core
        .insert_params(&input.track, input.slot, &input.params)
        .await
        .map_err(|e| e.to_string())?;
    emit_bus_log(&app, &mut core);
    Ok(result)
}

/// Цепь вставок трека (v0.4.x, C12) — verbatim-слоты из inspect.
#[tauri::command]
pub async fn get_chains(
    core: State<'_, Mutex<CockpitCore>>,
    input: GetChainsInput,
) -> Result<InsertChains, String> {
    core.lock()
        .await
        .get_chains(&input.track)
        .await
        .map_err(|e| e.to_string())
}

}

// ------------------------------------------------------------- e2e ------

/// E2E-самопроверка «команда из webview» (этап 1, финал): после загрузки
/// страницы (при L2T_E2E=1) инъектим JS, который из КОНТЕКСТА ВЕБВЬЮ зовёт
/// те же invoke-команды, что и React: analyze_loop (examples/, CC0) →
/// generate_part → render_preview. Результаты — через spike_report в
/// stdout ядра (SPIKE-строки) — доказательство цепочки webview → l2t-core
/// → живой midi-gen → .mid → fluidsynth → .wav.
static E2E_DONE: AtomicBool = AtomicBool::new(false);

fn e2e_js() -> Option<String> {
    // CC0-лупы OSS-разведки; берём первый найденный FLAC
    let examples = home_examples_dir();
    let mut flacs: Vec<PathBuf> = std::fs::read_dir(&examples)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "flac"))
        .collect();
    flacs.sort();
    // fixture e2e по отчёту: emotional_piano (рубато — проверка округления bpm)
    let loop_wav = match flacs.iter().find(|p| p.to_string_lossy().contains("emotional_piano")) {
        Some(p) => p.clone(),
        None => flacs.into_iter().next()?,
    };
    let loop_path = loop_wav.display().to_string().replace('\'', "");
    Some(format!(
        r#"(async () => {{
  const t = window.__TAURI__;
  if (!t) return;
  // Tauri v2: invoke живёт в core (v1 — топ-уровень); поддержим оба
  const invoke = (t.core && t.core.invoke) ? t.core.invoke : t.invoke;
  const say = (k, v) => invoke('spike_report', {{ key: k, value: String(v) }}).catch(() => {{}});
  try {{
    const xray = await invoke('analyze_loop', {{ input: {{ path: '{loop_path}' }} }});
    await say('e2e_loop_path', '{loop_path}');
    await say('e2e_xray', JSON.stringify({{ bpm: xray.bpm, key: xray.key, key_conf: xray.key_confidence }}));
    // Полный контур этапа 2 (критерий): adopt → bus → generate → preview
    // → accept → bounce → self-check
    const adopt = await invoke('adopt_loop', {{ input: {{ bpm: xray.bpm, key: xray.key, source: 'e2e-loop' }} }});
    await say('e2e_adopt', JSON.stringify(adopt));
    const st = await invoke('get_bus_state');
    await say('e2e_bus', JSON.stringify({{ engine: st.engine, tempo: st.tempo, key: st.key_marker, tracks: st.tracks.length, session: st.session_name }}));
    const s = await invoke('generate_part', {{ input: {{ tool: 'bass', params: {{ bpm: Math.round(xray.bpm), key: xray.key, style: 'syncopated' }} }} }});
    const mid = s.params.output_path;
    await say('e2e_bass', JSON.stringify({{ version: s.version, notes: s.notes.length, mid }}));
    const wav = await invoke('render_preview', {{ midPath: mid }});
    await say('e2e_preview', wav);
    const acc = await invoke('accept_part', {{ input: {{ part: 'bass', version: s.version }} }});
    await say('e2e_accept', JSON.stringify(acc));
    // verify в session.inspect: треки/клипы сессии после accept
    const insp = await invoke('get_bus_state');
    await say('e2e_inspect', JSON.stringify(insp.tracks.map(t => ({{ name: t.name, kind: t.kind, clips: (t.clips || []).map(c => c.notes) }}))));
    // «Save WAV»: экспорт сессии движком (default: workspace/export)
    const exp = await invoke('export_track', {{ input: {{}} }});
    await say('e2e_export', JSON.stringify(exp));
    // Mastering Targets v0: цель Spotify −14 LUFS (normalize движком + замер analyzer)
    const mastered = await invoke('export_track', {{ input: {{ target: 'spotify' }} }});
    await say('e2e_mastering', JSON.stringify(mastered.mastering));
    // Self-Check на ЭКСПОРТЕ (файл в workspace — правило 1 соблюдено)
    const check = await invoke('run_self_check', {{ input: {{ bounce_path: exp.path }} }});
    await say('e2e_selfcheck', JSON.stringify(check));
    await say('e2e_done', 'ok');
  }} catch (e) {{
    await say('e2e_error', (e && e.message) ? e.message : String(e));
  }}
}})();"#,
        loop_path = loop_path,
    ))
}

fn run_e2e_once(webview: &tauri::Webview) {
    if !cfg!(debug_assertions) || std::env::var_os("L2T_E2E").is_none_or(|v| v != "1") {
        return;
    }
    println!("SPIKE e2e_page_load=seen");
    let _ = std::io::stdout().flush();
    if E2E_DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    match e2e_js() {
        Some(js) => {
            let _ = std::fs::write("/tmp/l2t-e2e.js", &js);
            println!("SPIKE e2e_js_len={}", js.len());
            if let Err(e) = webview.eval(&js) {
                println!("SPIKE e2e_error=eval: {e}");
            }
        }
        None => println!("SPIKE e2e_error=нет примера для анализа"),
    }
    let _ = std::io::stdout().flush();
}

// ------------------------------------------------------------- окно ------

/// Усечение по событиям окна — только первые две секунды после первого события
/// и не больше трёх изменений размера: дальше размер окна — дело владельца.
static FIT_STARTED: OnceLock<Instant> = OnceLock::new();
static FIT_RESIZES: AtomicU8 = AtomicU8::new(0);
const FIT_WINDOW: Duration = Duration::from_secs(2);
const FIT_MAX_RESIZES: u8 = 3;

/// Окно не больше рабочей области экрана (экран минус панели и Dock): стартовые
/// 1180×900 не влезают в 1366×768 или в экран 13" ноутбука — нижняя строка (AI
/// Dock) уходила бы за край. Усечение — только в меньшую сторону. Возвращает,
/// изменила ли проверка размер окна.
///
/// `precise = false` — при старте, до первого события окна: рамку окна (заголовок
/// ОС) Tauri тогда ещё не знает, усекается сама клиентская область. `precise =
/// true` — по событию окна: в рабочую область укладывается окно целиком, с
/// рамкой, и возвращается в неё, если вылезло краем.
fn fit_window_to_work_area(window: &tauri::Window, precise: bool) -> bool {
    if window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
        return false;
    }
    // окно ещё не показано — тогда Tauri отдаёт основной монитор
    let Some(monitor) = window.current_monitor().ok().flatten() else {
        return false;
    };
    let area = monitor.work_area();
    let Ok(inner) = window.inner_size() else {
        return false;
    };
    let frame = match (precise, window.outer_size()) {
        (true, Ok(outer)) => (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        ),
        _ => (0, 0),
    };
    let outer = (
        inner.width.saturating_add(frame.0).min(area.size.width),
        inner.height.saturating_add(frame.1).min(area.size.height),
    );
    let size = PhysicalSize::new(
        outer.0.saturating_sub(frame.0),
        outer.1.saturating_sub(frame.1),
    );
    let resized = size != inner;
    if resized {
        let _ = window.set_size(size);
    }
    if !precise {
        return resized;
    }
    // окно, центрированное по большему размеру, торчало бы верхним краем
    if let Ok(position) = window.outer_position() {
        let (x, y) = inside_area((position.x, position.y), outer, area);
        if (x, y) != (position.x, position.y) {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
    }
    resized
}

/// Позиция окна размером `outer`, целиком лежащего в рабочей области: окно за
/// её краем возвращается внутрь, внутри — не трогается.
fn inside_area(
    position: (i32, i32),
    outer: (u32, u32),
    area: &PhysicalRect<i32, u32>,
) -> (i32, i32) {
    let max_x = area.position.x + area.size.width.saturating_sub(outer.0) as i32;
    let max_y = area.position.y + area.size.height.saturating_sub(outer.1) as i32;
    (
        position.0.clamp(area.position.x, max_x),
        position.1.clamp(area.position.y, max_y),
    )
}

// ------------------------------------------------------------- вход ------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn home_examples_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE")) // Windows
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/opt/l2t"))
        .join("l2t-copilot/examples")
}

pub fn run() {
    tauri::Builder::default()
        .on_page_load(|webview, payload| {
            // страница (spike.html или React из devUrl) загрузилась — можно
            // звать invoke из контекста окна
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                run_e2e_once(webview);
            }
        })
        .on_window_event(|window, event| {
            // старт окна: оконная система сообщила реальные размер и позицию —
            // усечь окно по рабочей области целиком, с рамкой
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Moved(_)
            ) && FIT_STARTED.get_or_init(Instant::now).elapsed() < FIT_WINDOW
                && FIT_RESIZES.load(Ordering::SeqCst) < FIT_MAX_RESIZES
                && fit_window_to_work_area(window, true)
            {
                FIT_RESIZES.fetch_add(1, Ordering::SeqCst);
            }
        })
        .invoke_handler(tauri::generate_handler![
            spike_report,
            analyze_loop,
            generate_part,
            regenerate,
            accept_part,
            reject_part,
            get_bus_state,
            get_mcp_slots,
            run_self_check,
            render_preview,
            adopt_loop,
            bounce,
            export_track,
            commands::mix_snapshot,
            commands::mix_suggest,
            commands::mix_suggest_session,
            commands::master_suggest,
            commands::apply_mix,
            commands::mix_mute,
            commands::get_acceptance_stats,
            commands::import_audio,
            commands::import_mid,
            commands::insert_plugin,
            commands::insert_remove,
            commands::insert_bypass,
            commands::insert_param,
            commands::insert_params,
            commands::get_chains,
            commands::get_manifest,
            commands::loop_reference,
            commands::session_info
        ])
        .setup(|app| {
            // Окно — не больше рабочей области экрана: до показа, без скачка размера
            // (рабочая проверка — по первому событию окна, см. on_window_event).
            if let Some(window) = app.get_webview_window("main") {
                fit_window_to_work_area(&window.as_ref().window(), false);
            }
            // Поднять шину: analyzer + midi-gen + ратифицированный движок
            // (roots на workspace, staging внутри roots) — CockpitCore::connect().
            // Битый слот не убивает приложение — get_mcp_slots покажет его.
            let core = tauri::async_runtime::block_on(CockpitCore::connect());
            let engine_state = if core.has_engine() { EngineState::Up } else { EngineState::Down };
            app.manage(Mutex::new(core));
            let _ = app.handle().emit("host_status", HostStatus { engine: engine_state });
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}

// ------------------------------------------------------------ тесты ------

#[cfg(test)]
mod window_fit_tests {
    use super::inside_area;
    use tauri::{PhysicalPosition, PhysicalRect, PhysicalSize};

    fn area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
        PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(width, height),
        }
    }

    #[test]
    fn window_inside_the_work_area_stays_where_it_is() {
        // высота окна 699 оставляет ему не больше 29 px отступа сверху
        let inside = area(0, 0, 1366, 728);
        assert_eq!(inside_area((93, 12), (1180, 699), &inside), (93, 12));
    }

    #[test]
    fn window_centred_by_a_larger_height_is_pulled_back_inside() {
        // окно 1180×900 центрировано на экране 1366×768: верхний край на −116
        let inside = area(0, 0, 1366, 728);
        assert_eq!(inside_area((93, -116), (1180, 699), &inside), (93, 0));
    }

    #[test]
    fn window_below_the_work_area_is_pulled_up() {
        let inside = area(0, 0, 1366, 728);
        assert_eq!(inside_area((93, 728), (1180, 699), &inside), (93, 29));
    }

    #[test]
    fn second_monitor_offsets_are_respected() {
        let right = area(1920, 40, 1920, 1040);
        assert_eq!(inside_area((5000, 3000), (1180, 900), &right), (2660, 180));
    }
}
