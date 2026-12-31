//! Rust-реализация ipc-контракта (docs/ipc-contract.md) — serde-типы
//! команд, событий и данных. Это зеркало контракта, НЕ источник: любое
//! изменение схемы = bump версии контракта + согласие мейнтейнера;
//! TS-сторона (ui/src/types/contract.ts) синхронизируется тем же коммитом.
//!
//! Формат нот — только core/midi_io (`{note, start, end, velocity,
//! channel}`, тики, каналы 0-indexed; см. notes.rs — порт load_notes).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------- данные ----

/// Нота в формате core/midi_io (§ Данные контракта, §5.1 proposal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub note: u8,
    pub start: u64,
    pub end: u64,
    pub velocity: u8,
    pub channel: u8,
}

/// Партия (§ команда generate_part: tool: 'bass'|'chords'|'drums').
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Bass,
    Chords,
    Drums,
}

impl Part {
    /// Инструмент midi-gen, обслуживающий партию.
    pub fn mcp_tool(self) -> &'static str {
        match self {
            Part::Bass => "generate_bassline",
            Part::Chords => "generate_chord_progression",
            Part::Drums => "generate_drum_pattern",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bass" => Some(Part::Bass),
            "chords" => Some(Part::Chords),
            "drums" => Some(Part::Drums),
            _ => None,
        }
    }
}

/// Жизненный цикл предложения (§5.2): generated → auditioned → accepted | rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionStatus {
    Generated,
    Auditioned,
    Accepted,
    Rejected,
}

/// Suggestion — «призрачные ноты» как контракт данных (§ Данные).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub version: u64,
    pub part: Part,
    pub notes: Vec<Note>,
    pub rationale: String,
    pub confidence: f64,
    pub source_tool: String,
    /// В точности параметры MCP-инструмента (регенерация = тот же вызов
    /// с другими params).
    pub params: Value,
    pub status: SuggestionStatus,
}

// --------------------------------------------------------------- команды ----

/// Выход `analyze_loop` (Loop X-Ray).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XRayReport {
    pub bpm: f64,
    pub bpm_confidence: f64,
    pub bpm_alt: Option<f64>,
    pub key: String,
    pub key_confidence: f64,
    pub key_relative: Option<String>,
    pub lufs: f64,
    pub true_peak: f64,
    /// Энергия по полосам (sub_bass..brilliance) из spectral_features.
    pub bands: BTreeMap<String, f64>,
    /// Прокси beats/сек из rhythm-отчёта (текстовый режим analyzer не отдаёт
    /// onset-density напрямую; None, если битов не найдено).
    pub onset_density: Option<f64>,
}

/// Выход `get_bus_state` (по daw.get_session; на этапе 1 хоста нет — engine down).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusState {
    pub tempo: Option<f64>,
    pub key_marker: Option<String>,
    /// Треки хоста (форма уточнится с DawBackend-хостом; пока пусто).
    pub tracks: Vec<Value>,
    pub engine: EngineState,
    /// Имя сессии хоста (C6, ipc-контракт v0.2). Ключ присутствует всегда:
    /// `null`, пока движок не подключён (TS-зеркало: `string | null`).
    #[serde(default)]
    pub session_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineState {
    Up,
    Waking,
    Down,
}

/// Выход `accept_part`: имена созданных движком треков (TS-зеркало v0.2:
/// `imported_tracks: string[]` — для тоста «импортировано в MIDI 1»).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptResult {
    pub imported_tracks: Vec<String>,
}

/// Выход `adopt_loop` (C1, ipc-контракт v0.2): tempo применён, key-маркер
/// создан по конвенции имени `Key: <тональность>` (kind движок
/// нормализует в "Marker", конвенция — в имени).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdoptResult {
    pub tempo: f64,
    /// Имя key-маркера сессии: `Key: <тональность>`.
    pub marker: String,
}

/// Выход `run_self_check`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfCheckReport {
    pub key_match: bool,
    pub tempo_match: bool,
    pub lufs_delta: f64,
    pub bands_delta: Value,
    pub verdict: String,
}

// ------------------------------------------------- Mastering Targets v0 ----

/// Цель громкости экспорта (v0.2.1): платформы либо исходный луп
/// (v0.3 reference-matching).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MasterTarget {
    /// Без цели: bounce уходит как есть.
    #[serde(rename = "none")]
    Bypass,
    #[serde(rename = "spotify")]
    Spotify,
    #[serde(rename = "apple")]
    Apple,
    /// Громкость исходного лупа (v0.3): «продолжение лупа на его уровне».
    /// Цель резолвится при экспорте из эталона X-Ray (analyze_loop лупа).
    #[serde(rename = "loop")]
    Loop,
}

/// Нормализация громкости Spotify, LUFS.
pub const SPOTIFY_LUFS: f64 = -14.0;
/// Нормализация громкости Apple Music (Sound Check), LUFS.
pub const APPLE_LUFS: f64 = -16.0;
/// Допуск вердикта `on_target`, LU.
pub const ON_TARGET_LU: f64 = 1.0;
/// Гейт EBU R128: тише этой громкости измеримой громкости нет.
pub const SILENCE_LUFS: f64 = -70.0;

impl MasterTarget {
    /// Имя цели на проводе (оно же — часть имени файла экспорта).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bypass => "none",
            Self::Spotify => "spotify",
            Self::Apple => "apple",
            Self::Loop => "loop",
        }
    }

    /// Платформенная цель, LUFS; `None` — константы нет (`none`, `loop`:
    /// для loop громкость резолвится в `export_track` из эталона X-Ray).
    pub fn target_lufs(self) -> Option<f64> {
        match self {
            Self::Bypass | Self::Loop => None,
            Self::Spotify => Some(SPOTIFY_LUFS),
            Self::Apple => Some(APPLE_LUFS),
        }
    }
}

/// Что применено к bounce ради цели (`MasteringReport.applied`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MasteringApplied {
    /// Ничего: цели нет, тишина, цель уже достигнута либо громче некуда.
    #[serde(rename = "none")]
    Untouched,
    /// Peak-normalize движком до −0.1 dBFS: максимум громкости, когда
    /// запаса по пику до цели не хватает.
    #[serde(rename = "normalize")]
    Normalized,
    /// Точный гейн до цели (v0.2.2): служебная scratch-сессия движка,
    /// рабочая сессия не затрагивается.
    #[serde(rename = "gain")]
    Gain,
}

/// Вердикт по цели (`MasteringReport.verdict`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasteringVerdict {
    /// В пределах `ON_TARGET_LU`.
    OnTarget,
    /// Тише цели: пик уже на потолке, чистым гейном дальше нельзя — нужна
    /// компрессия или лимитер.
    BelowTarget,
    /// Громче цели: нужно ослабление, а офлайн-этап v0 умеет только
    /// нормализацию по пику.
    AboveTarget,
    /// Громкости нет (тише гейта EBU R128) — цель неприменима.
    Silent,
}

/// Кто измерил `MasteringReport.achieved_lufs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoudnessSource {
    Analyzer,
    Engine,
}

/// Отчёт о целевой громкости экспорта. С v0.2.2 цель достигается точно
/// (точный гейн), когда хватает запаса по пику; иначе — normalize-потолок
/// и честная дистанция в `delta`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MasteringReport {
    pub target_lufs: f64,
    pub applied: MasteringApplied,
    /// Громкость финального файла: повторный замер analyzer, а если его
    /// слот не жив — отчёт движка (см. `measured_by`).
    pub achieved_lufs: f64,
    /// `target_lufs − achieved_lufs`: больше нуля — тише цели, меньше — громче.
    pub delta: f64,
    pub verdict: MasteringVerdict,
    pub measured_by: LoudnessSource,
}

/// Выход `export_track`: отчёт движка о финальном файле и блок цели.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportTrackOutput {
    pub path: String,
    pub seconds: f64,
    pub lufs: f64,
    pub peak_db: f64,
    pub true_peak_db: f64,
    /// Цель экспорта; `none` — без мастеринга.
    pub target: MasterTarget,
    /// `None`, если `target` = `none` (ключ на проводе есть всегда).
    pub mastering: Option<MasteringReport>,
}

// Входы команд — имена полей 1:1 с TS-зеркалом (ui/src/types/contract.ts,
// `*Input`), snake_case. На проводе Tauri-адаптер передаёт вход одним
// объектом: `invoke("<command>", { input })` — команды принимают `input`.

/// Вход `analyze_loop`.
#[derive(Debug, Clone, Deserialize)]
pub struct AnalyzeLoopInput {
    pub path: String,
    /// v0.2 (C5): скопировать файл в workspace при drop извне песочницы.
    #[serde(default)]
    pub copy_into_workspace: Option<bool>,
}

/// Вход `generate_part`.
#[derive(Debug, Clone, Deserialize)]
pub struct GeneratePartParams {
    pub tool: Part,
    pub params: Value,
}

/// Вход `regenerate`.
#[derive(Debug, Clone, Deserialize)]
pub struct RegenerateParams {
    pub part: Part,
    pub params_diff: Value,
}

/// Вход `accept_part` / `reject_part`.
#[derive(Debug, Clone, Deserialize)]
pub struct PartVersion {
    pub part: Part,
    pub version: u64,
}

/// Вход `adopt_loop` (C1).
#[derive(Debug, Clone, Deserialize)]
pub struct AdoptLoopParams {
    pub bpm: f64,
    pub key: String,
    pub source: String,
}

/// Вход `run_self_check`.
#[derive(Debug, Clone, Deserialize)]
pub struct RunSelfCheckInput {
    pub bounce_path: String,
}

/// Вход `export_track` (v0.2.1).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ExportTrackInput {
    /// Путь WAV внутри workspace движка; по умолчанию ядро назначает
    /// `<export-dir>/l2t-export-<время>.wav`.
    #[serde(default)]
    pub output_path: Option<String>,
    /// Цель громкости; по умолчанию `none`.
    #[serde(default)]
    pub target: Option<MasterTarget>,
}

/// Вход `apply_mix` (v0.3): предложения целиком (round-trip из mix_suggest).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ApplyMixInput {
    #[serde(default)]
    pub proposals: Vec<MixProposal>,
}

/// Вход `mix_suggest` (v0.3).
#[derive(Debug, Clone, Deserialize)]
pub struct MixSuggestInput {
    pub bounce_path: String,
}

/// Вход `mix_mute` (v0.2.2, A/B-мутька панели): треки без массива — вся
/// сессия (семантика движка).
#[derive(Debug, Clone, Deserialize)]
pub struct MixMuteInput {
    #[serde(default)]
    pub tracks: Option<Vec<u64>>,
    pub on: bool,
}

/// Вход `import_audio` / `import_mid` (v0.4, C9): импорт СВОИХ дорожек
/// в сессию (passthrough движка; человек-import ≠ suggestion, staging-
/// записей не создаёт).
#[derive(Debug, Clone, Deserialize)]
pub struct ImportTrackInput {
    pub path: String,
}

// --------------------------------------- Master-словарь (C12, v0.4.x) ----

// Входы master-словаря (v0.4.x, C12): passthrough движковых mix.insert*
// поверх живой сессии. slot — числовой 0..9 (буквенные a..j и
// «instrument»-слот движка в v0 не покрываются). track — имя трека
// (движковые команды адресуют по имени, probe «Master 1»).

/// Вставить плагин в свободный слот. params — ручки плагина; значения
/// только числовые (движок отвергает не-числа — проверяется ядром).
#[derive(Debug, Clone, Deserialize)]
pub struct InsertPluginInput {
    pub track: String,
    pub plugin: String,
    #[serde(default)]
    pub slot: Option<u8>,
    #[serde(default)]
    pub params: Option<BTreeMap<String, Value>>,
}

/// Убрать плагин из слота.
#[derive(Debug, Clone, Deserialize)]
pub struct InsertRemoveInput {
    pub track: String,
    pub slot: u8,
}

/// Bypass-тумблер слота (A/B-прослушивание вставки).
#[derive(Debug, Clone, Deserialize)]
pub struct InsertBypassInput {
    pub track: String,
    pub slot: u8,
    pub on: bool,
}

/// Правка одной ручки слота.
#[derive(Debug, Clone, Deserialize)]
pub struct InsertParamInput {
    pub track: String,
    pub slot: u8,
    pub param: String,
    pub value: f64,
}

/// Правка пачки ручек слота (значения только числовые).
#[derive(Debug, Clone, Deserialize)]
pub struct InsertParamsInput {
    pub track: String,
    pub slot: u8,
    pub params: BTreeMap<String, Value>,
}

/// Вход get_chains: цепь вставок трека (track — имя трека).
#[derive(Debug, Clone, Deserialize)]
pub struct GetChainsInput {
    pub track: String,
}

/// Слот цепи — verbatim из session.inspect (ключи движка: slot, plugin,
/// bypass, params; урок C3 — формы движка не искажаем). params — словарь
/// ручек плагина (самоописание, №8 §2) — источник pre-state для откатов.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsertSlot {
    pub slot: Value,
    pub plugin: String,
    pub bypass: bool,
    pub params: Value,
}

/// Выход get_chains: цепь вставок трека.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsertChains {
    pub track: String,
    pub slots: Vec<InsertSlot>,
}

/// Эталон лупа после рестарта ядра (v0.4, C11): analyze_loop пишет
/// staging/loop_ref.json, новый CockpitCore на том же staging читает —
/// S2/S6/[Микс] показывают «эталон: <луп> [переанализировать]».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopRef {
    /// Путь к проанализированному лупу (для копий C5 — путь копии в
    /// workspace: переанализ работает без доступа к оригиналу).
    pub loop_path: String,
    /// Unix-ms записи.
    pub ts: u64,
}

// ------------------------------------------------- Acceptance (C7, v0.3) ----

/// Статистика Acceptance Rate по партии (v0.3, C7; R3 — rejected для
/// самосогласованности: decided = accepted + rejected, pending = total −
/// decided).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartStats {
    pub part: Part,
    /// Всего suggestion-инстансов партии в манифесте.
    pub total: u64,
    /// Из них принятых.
    pub accepted: u64,
    /// Из них отклонённых.
    pub rejected: u64,
}

/// Агрегаты Acceptance Rate (v0.3, C7). Пустой манифест — нули без ошибки
/// (панель показывает empty-состояние). rate — по решённым записям
/// (accepted / (accepted + rejected), консистентно со staging::acceptance_rate);
/// `None`, когда решённых нет. `manifest_ok: false` — файл манифеста есть,
/// но не парсится (R4: битая история — error-состояние панели, не empty).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceStats {
    pub total: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub rate: Option<f64>,
    pub manifest_ok: bool,
    pub per_part: Vec<PartStats>,
}

// ------------------------------------------------------- Mix (C8, v0.3) ----

/// Тип предложения микса (v0.3, C8; словарь ui-mix-assistant-v0 §2;
/// v0.4 C10 добавляет mute_check — диагностика живой сессии).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MixProposalKind {
    /// Гейн-баланс: громкость трека к LUFS-балансу с лупом (по bounce)
    /// или к медиане разброса треков (по сессии).
    GainBalance,
    /// Разворот стерео: трек в центре при скученности в mid-полосе.
    PanSplit,
    /// Ссылка на P-Master экспорт с целью (не применяется через apply_mix).
    MasterTarget,
    /// Диагностика фазы (без применения).
    PhaseCheck,
    /// Диагностика живой сессии (v0.4, C10): трек заглушен / активен solo
    /// (без применения — проверить руками в SoundCraft).
    MuteCheck,
    /// Потолок пика (мастеринг, спека ui-mastering-v0 §5, RULE): TP > −1 dBTP
    /// — maximizer ceiling −1.0 (правка существующего слота или вставка).
    CeilingLimit,
    /// Тональный шейп (мастеринг §4, GUESS 0.45–0.6): bands_delta микса
    /// к лупу — полка eq_7band на самый большой разрыв.
    TonalShape,
    /// Суб/полка лупа (мастеринг §3, GUESS 0.35–0.5): суб-бас против
    /// медианы остальных полос собственного спектра — cut low_shelf.
    ShelfSub,
    /// Склейка динамики (мастеринг §3/§4, GUESS 0.4–0.5): высокий crest —
    /// compressor ratio 2:1, mix 40%.
    GlueCompress,
}

/// Источник предложений (v0.4, C10): анализ bounce-файла или живая
/// сессия (без bounce — LUFS/MASTER-карточки не рождаются).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MixSource {
    /// По bounce-файлу (v0.3 путь, mix_suggest).
    #[default]
    #[serde(rename = "bounce")]
    Bounce,
    /// По живой сессии (v0.4, mix_suggest_session) — бейдж «по сессии».
    #[serde(rename = "session")]
    Session,
    /// По мастер-замеру (v0.4.x, master_suggest): analyzer на субъекте
    /// (луп дорожкой / bounce мастера) + цепи движка — бейдж вкладки [Master].
    #[serde(rename = "master")]
    Master,
}

/// Субъект мастеринга (спека ui-mastering-v0 §3/§4): трек лупа
/// (сценарий 1 — цепь на дорожке лупа) или Master-шина (сценарий 2 —
/// весь проект).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasterSubject {
    /// Сценарий 1: луп, добавленный дорожкой — цепь на треке лупа.
    #[serde(rename = "loop_track")]
    LoopTrack,
    /// Сценарий 2: Master-шина собранного проекта.
    #[serde(rename = "master")]
    Master,
}

/// Сорт честности карточки (спека master §0.1/§5): RULE — детерминированная
/// арифметика из измерений (conf не рисуется), GUESS — суждение из
/// соотношений материала (conf 0.35–0.6, rationale обязателен). Отсутствие
/// поля на проводе (старые карточки v0.3/v0.4) = суждение: карточки микса —
/// эвристики, «ПРАВИЛО» ставит только master_suggest явно.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalGrade {
    /// Арифметика из измерений: громкость до цели, потолок по пику.
    #[serde(rename = "rule")]
    Rule,
    /// Вкус машины по соотношениям материала — послушать A/B до решения.
    #[default]
    #[serde(rename = "guess")]
    Guess,
}

/// Вход master_suggest (спека master §3/§4): субъект + цель платформы для
/// RULE-гейна (без цели GAIN не рождается) + имя трека-субъекта (loop_track:
/// по умолчанию резолвится из эталона лупа; master — шина сессии).
#[derive(Debug, Clone, Deserialize)]
pub struct MasterSuggestInput {
    pub subject: MasterSubject,
    #[serde(default)]
    pub target: Option<MasterTarget>,
    #[serde(default)]
    pub track: Option<String>,
}

/// Целевой трек предложения.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixTarget {
    pub track_id: u64,
    pub track_name: String,
}

/// Текущие значения трека (mix_snapshot на момент анализа) — источник
/// обратной команды при revert (v1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixCurrent {
    pub volume_db: Option<f64>,
    pub pan: Option<f64>,
}

/// Предлагаемое изменение — ровно одно действие (спека §0.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixProposed {
    pub delta_db: Option<f64>,
    pub pan: Option<f64>,
    /// Ручки модуля цепи (мастеринг): `{"ceiling": -1.0}`, `{"ratio": 2.0,
    /// "mix": 0.4}`, `{"low_shelf_gain": …}` — только числа (правило
    /// insert_params, движок отвергает не-числа).
    #[serde(default)]
    pub plugin_params: Option<BTreeMap<String, Value>>,
}

/// Числа-доказательства (спека §0.2: «формула из метрик», не «поверь мне»).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixMetrics {
    pub lufs_delta: Option<f64>,
    pub band_delta: Option<f64>,
    /// True peak баунса (v0.3 R2): доказательство ограничения гейна
    /// запасом по пику.
    pub true_peak: Option<f64>,
}

/// Предложение микса — одна карточка панели AI Mix Assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixProposal {
    /// Ядро резолвит в mix_*-вызов при apply_mix.
    pub id: String,
    pub target: MixTarget,
    pub kind: MixProposalKind,
    pub current: MixCurrent,
    pub proposed: MixProposed,
    /// Человекочитаемая дельта («+3.9 дБ», «центр → R 0.4»).
    pub delta_display: String,
    pub rationale: String,
    pub metrics: MixMetrics,
    /// Эвристика v0 — честно скромная (0.5..0.75).
    pub confidence: f64,
    pub source: String,
    /// Отпечаток уровневого состояния микса на момент mix_suggest
    /// (v0.3.1, R7): apply_mix сверяет его с живым снимком и отказывает
    /// bounded-ошибкой «снимок устарел» при расхождении. `None` —
    /// предложение собрано вне ядра (старый клиент): применяется как
    /// есть, без сверки.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Источник карточки (v0.4, C10): bounce-анализ или живая сессия —
    /// бейдж панели. Отсутствие поля (старый провод) = bounce.
    #[serde(default)]
    pub mode: MixSource,
    /// Сорт честности (мастеринг, спека §5): rule — бейдж «ПРАВИЛО» без
    /// conf-полосы, guess — «СУЖДЕНИЕ» с conf. Отсутствие поля (старый
    /// провод) = суждение.
    #[serde(default)]
    pub grade: ProposalGrade,
    /// Слот цепи (мастеринг): Some(n) — правка существующего слота
    /// (apply = insert_params, pre-state UI снимает при примене, §2),
    /// None — вставка (apply = mix.insert, движок выберет свободный слот).
    #[serde(default)]
    pub slot: Option<u8>,
    /// Модуль цепи (мастеринг): "maximizer" / "eq_7band" / "compressor".
    #[serde(default)]
    pub plugin: Option<String>,
    /// Субъект карточки (мастеринг) — бейдж LOOP/PROJECT вкладки [Master].
    #[serde(default)]
    pub subject: Option<MasterSubject>,
}

/// Сводка микса на момент mix_suggest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixSummary {
    pub bounce_lufs: f64,
    pub loop_lufs: f64,
    /// Дистанции до известных целей (дБ; больше нуля — тише цели).
    pub targets: BTreeMap<String, f64>,
}

/// Выход mix_suggest / mix_suggest_session (v0.3, C8 + v0.4, C10).
/// `mode` — источник всего списка (бейдж «по bounce» / «по сессии»).
/// `summary` — Some только для bounce-режима: по сессии LUFS нет (его
/// не бывает без bounce), и формулы не врут о данных — панель рендерит
/// сводку из живого snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixSuggestions {
    #[serde(default)]
    pub mode: MixSource,
    pub summary: Option<MixSummary>,
    pub suggestions: Vec<MixProposal>,
}

/// Применённое предложение: фактический вызов движка (инспектор шины видит
/// то же самое).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixApplied {
    pub id: String,
    pub command: String,
    pub params: Value,
    pub result: Value,
}

/// Неудача применения одного предложения (bounded; остальные применяются).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixFailed {
    pub id: String,
    pub error: String,
}

/// Выход apply_mix (v0.3, C8).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixApplyResult {
    pub applied: Vec<MixApplied>,
    pub failed: Vec<MixFailed>,
}

// --------------------------------------------------------------- события ----

/// `bus_log` — каждый вызов шины с таймингом (для AI Dock и инспектора).
#[derive(Debug, Clone, Serialize)]
pub struct BusLog {
    /// Unix-ms.
    pub ts: u64,
    pub tool: String,
    pub command: String,
    pub status: BusLogStatus,
    pub ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BusLogStatus {
    Ok,
    Timeout,
    Error,
}

impl BusLogStatus {
    pub fn is_ok(self) -> bool {
        matches!(self, BusLogStatus::Ok)
    }
}

/// `suggestion_updated`.
#[derive(Debug, Clone, Serialize)]
pub struct SuggestionUpdated {
    pub part: Part,
    pub version: u64,
    pub suggestion: Suggestion,
}

/// `host_status`.
#[derive(Debug, Clone, Serialize)]
pub struct HostStatus {
    pub engine: EngineState,
}

// ------------------------------------------------------------ manifest ------

/// Запись staging/manifest.json (§5.3 proposal, Acceptance Rate): полный
/// снимок suggestion-инстанса + решение (None = ещё не решено).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestRecord {
    pub suggestion: Suggestion,
    /// None = generated (ожидает решения); Some = решено.
    pub decision: Option<SuggestionStatus>,
    /// Unix-ms последнего изменения записи.
    pub ts: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сериализация Suggestion обязана совпадать с примером из контракта
    /// (§ Данные) — поле-в-поле, snake_case, статусы lowercase.
    #[test]
    fn suggestion_serializes_like_contract_example() {
        let s = Suggestion {
            version: 2,
            part: Part::Bass,
            notes: vec![Note {
                note: 45,
                start: 0,
                end: 240,
                velocity: 100,
                channel: 0,
            }],
            rationale: "синкопа на 1.5/3.5 с, корень Am".into(),
            confidence: 0.84,
            source_tool: "midi-gen.generate_bassline".into(),
            params: serde_json::json!({"bpm": 90, "key": "A minor"}),
            status: SuggestionStatus::Generated,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["version"], serde_json::json!(2));
        assert_eq!(v["part"], serde_json::json!("bass"));
        assert_eq!(v["status"], serde_json::json!("generated"));
        assert_eq!(v["notes"][0]["note"], serde_json::json!(45));
        assert_eq!(v["notes"][0]["end"], serde_json::json!(240));
    }

    #[test]
    fn part_tool_mapping() {
        assert_eq!(Part::parse("drums"), Some(Part::Drums));
        assert_eq!(Part::parse("pad"), None);
        assert_eq!(Part::Bass.mcp_tool(), "generate_bassline");
        assert_eq!(Part::Chords.mcp_tool(), "generate_chord_progression");
        assert_eq!(Part::Drums.mcp_tool(), "generate_drum_pattern");
    }

    #[test]
    fn bus_state_serializes_engine_lowercase() {
        let v = serde_json::to_value(BusState {
            tempo: None,
            key_marker: None,
            tracks: vec![],
            engine: EngineState::Down,
            session_name: None,
        })
        .unwrap();
        assert_eq!(v["engine"], serde_json::json!("down"));
        // C6 (v0.2): ключ session_name присутствует всегда — null без движка
        // (TS-зеркало: `session_name: string | null`)
        assert!(
            v.get("session_name").is_some(),
            "ключ session_name обязан быть"
        );
        assert!(v["session_name"].is_null());
    }

    /// Входы команд обязаны читаться из того JSON, что шлёт Tauri-адаптер
    /// (ui/src/ipc/tauri-adapter.ts: `invoke(cmd, { input })`), а выходы —
    /// сериализоваться в форму TS-зеркала. Ловит расхождение сторон на
    /// уровне имён полей без запуска окна.
    #[test]
    fn inputs_match_ts_mirror() {
        let x: AnalyzeLoopInput =
            serde_json::from_value(serde_json::json!({"path": "/l.wav"})).unwrap();
        assert_eq!(x.path, "/l.wav");
        assert_eq!(x.copy_into_workspace, None, "C5-флаг опционален");
        let x: AnalyzeLoopInput = serde_json::from_value(
            serde_json::json!({"path": "/l.wav", "copy_into_workspace": true}),
        )
        .unwrap();
        assert_eq!(x.copy_into_workspace, Some(true));

        let x: GeneratePartParams =
            serde_json::from_value(serde_json::json!({"tool": "drums", "params": {"bpm": 90}}))
                .unwrap();
        assert_eq!(x.tool, Part::Drums);

        let x: RegenerateParams = serde_json::from_value(
            serde_json::json!({"part": "bass", "params_diff": {"style": "octaves"}}),
        )
        .unwrap();
        assert_eq!(x.part, Part::Bass);

        let x: PartVersion =
            serde_json::from_value(serde_json::json!({"part": "chords", "version": 2})).unwrap();
        assert_eq!((x.part, x.version), (Part::Chords, 2));

        let x: AdoptLoopParams = serde_json::from_value(serde_json::json!({
            "bpm": 94.5, "key": "D minor", "source": "x-ray"
        }))
        .unwrap();
        assert_eq!((x.bpm, x.key.as_str()), (94.5, "D minor"));

        let x: RunSelfCheckInput =
            serde_json::from_value(serde_json::json!({"bounce_path": "/b.wav"})).unwrap();
        assert_eq!(x.bounce_path, "/b.wav");

        let x: MixSuggestInput =
            serde_json::from_value(serde_json::json!({"bounce_path": "/b.wav"})).unwrap();
        assert_eq!(x.bounce_path, "/b.wav");

        // C12: дефолты опциональных полей insert_plugin; форма get_chains
        let x: InsertPluginInput =
            serde_json::from_value(serde_json::json!({"track": "Master 1", "plugin": "eq_7band"}))
                .unwrap();
        assert_eq!((x.slot, x.params), (None, None), "slot/params опциональны");
        let x: InsertPluginInput = serde_json::from_value(serde_json::json!({
            "track": "Master 1", "plugin": "eq_7band", "slot": 1,
            "params": {"hpf_freq": 40.0}
        }))
        .unwrap();
        assert_eq!(x.slot, Some(1));
        let x: GetChainsInput =
            serde_json::from_value(serde_json::json!({"track": "Master 1"})).unwrap();
        assert_eq!(x.track, "Master 1");

        let x: MixMuteInput =
            serde_json::from_value(serde_json::json!({"tracks": [9], "on": true})).unwrap();
        assert_eq!((x.tracks.as_deref(), x.on), (Some(&[9u64][..]), true));
        let x: MixMuteInput = serde_json::from_value(serde_json::json!({"on": false})).unwrap();
        assert_eq!(
            (x.tracks.as_deref(), x.on),
            (None, false),
            "без tracks — вся сессия"
        );

        let x: ImportTrackInput =
            serde_json::from_value(serde_json::json!({"path": "/l.wav"})).unwrap();
        assert_eq!(x.path, "/l.wav");

        let lr = LoopRef {
            loop_path: "/ws/loop.wav".into(),
            ts: 1733472000,
        };
        let v = serde_json::to_value(&lr).unwrap();
        assert_eq!(v["loop_path"], serde_json::json!("/ws/loop.wav"));
        let back: LoopRef = serde_json::from_value(v).unwrap();
        assert_eq!(back, lr);

        let x: ApplyMixInput = serde_json::from_value(serde_json::json!({"proposals": [
            {"id": "mix-1-0", "target": {"track_id": 28, "track_name": "Master 1"},
             "kind": "gain_balance", "current": {"volume_db": 0.0, "pan": null},
             "proposed": {"delta_db": 1.5, "pan": null}, "delta_display": "+1.5 дБ",
             "rationale": "микс тише лупа", "metrics": {"lufs_delta": 1.5, "band_delta": null},
             "confidence": 0.6, "source": "l2t-core"}
        ]}))
        .unwrap();
        assert_eq!(x.proposals.len(), 1);
        assert_eq!(x.proposals[0].kind, MixProposalKind::GainBalance);

        // пустой apply_mix валиден (нечего применять — не ошибка)
        let x: ApplyMixInput = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(x.proposals.is_empty());

        // неизвестная партия — ошибка десериализации, а не молчаливый bass
        assert!(
            serde_json::from_value::<PartVersion>(serde_json::json!({"part": "pad", "version": 1}))
                .is_err()
        );
    }

    /// AdoptLoopOutput TS-зеркала: `{tempo: number, marker: string}`.
    #[test]
    fn adopt_result_serializes_tempo_and_marker() {
        let v = serde_json::to_value(AdoptResult {
            tempo: 94.0,
            marker: "Key: D minor".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"tempo": 94.0, "marker": "Key: D minor"})
        );
    }

    /// v0.2.1+: цели на проводе — те же строки, что в TS-зеркале, у
    /// платформ ровно одна LUFS-константа; у loop константы нет — громкость
    /// лупа резолвится при экспорте из эталона X-Ray.
    #[test]
    fn master_targets_roundtrip_with_lufs() {
        for (wire, lufs) in [
            ("none", None),
            ("spotify", Some(-14.0)),
            ("apple", Some(-16.0)),
            ("loop", None),
        ] {
            let t: MasterTarget = serde_json::from_value(serde_json::json!(wire)).unwrap();
            assert_eq!(serde_json::to_value(t).unwrap(), serde_json::json!(wire));
            assert_eq!(t.target_lufs(), lufs);
            assert_eq!(t.as_str(), wire);
        }
        // неизвестная цель — ошибка десериализации, а не молчаливый none
        assert!(serde_json::from_value::<MasterTarget>(serde_json::json!("tidal")).is_err());
    }

    /// v0.2.1: вход export_track читается и из пустого input (все поля
    /// опциональны), и из полной формы адаптера.
    #[test]
    fn export_track_input_defaults_and_full_form() {
        let x: ExportTrackInput = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!((x.output_path.clone(), x.target), (None, None));

        let x: ExportTrackInput = serde_json::from_value(serde_json::json!({
            "output_path": "/ws/export/track.wav", "target": "spotify"
        }))
        .unwrap();
        assert_eq!(x.output_path.as_deref(), Some("/ws/export/track.wav"));
        assert_eq!(x.target, Some(MasterTarget::Spotify));
    }

    /// v0.2.1: выход export_track — форма TS-зеркала `ExportTrackOutput`;
    /// без цели `mastering` = null, но ключ на проводе есть.
    #[test]
    fn export_track_output_serializes_like_ts_mirror() {
        let plain = ExportTrackOutput {
            path: "/ws/export/a.wav".into(),
            seconds: 55.884,
            lufs: -19.37,
            peak_db: -4.35,
            true_peak_db: -4.32,
            target: MasterTarget::Bypass,
            mastering: None,
        };
        let v = serde_json::to_value(&plain).unwrap();
        assert_eq!(
            v.as_object().map(|o| o.len()),
            Some(7),
            "путь + отчёт движка (4) + target + mastering: {v}"
        );
        assert_eq!(v["target"], serde_json::json!("none"));
        assert!(v.get("mastering").is_some() && v["mastering"].is_null());

        let mastered = ExportTrackOutput {
            target: MasterTarget::Spotify,
            mastering: Some(MasteringReport {
                target_lufs: SPOTIFY_LUFS,
                applied: MasteringApplied::Normalized,
                achieved_lufs: -15.1,
                delta: 1.1,
                verdict: MasteringVerdict::BelowTarget,
                measured_by: LoudnessSource::Analyzer,
            }),
            ..plain.clone()
        };
        let v = serde_json::to_value(&mastered).unwrap();
        assert_eq!(v["target"], serde_json::json!("spotify"));
        assert_eq!(
            v["mastering"],
            serde_json::json!({
                "target_lufs": -14.0,
                "applied": "normalize",
                "achieved_lufs": -15.1,
                "delta": 1.1,
                "verdict": "below_target",
                "measured_by": "analyzer",
            })
        );
    }

    /// v0.3 (C8): предложение микса сериализуется по словарю спеки
    /// (ui-mix-assistant-v0 §2) и читается обратно с провода (round-trip
    /// apply_mix).
    #[test]
    fn mix_proposal_serializes_like_spec_dictionary() {
        let p = MixProposal {
            id: "mix-1-0".into(),
            target: MixTarget {
                track_id: 28,
                track_name: "Master 1".into(),
            },
            kind: MixProposalKind::GainBalance,
            current: MixCurrent {
                volume_db: Some(0.0),
                pan: None,
            },
            proposed: MixProposed {
                delta_db: Some(1.5),
                pan: None,
                plugin_params: None,
            },
            delta_display: "+1.5 дБ".into(),
            rationale: "микс на 1.5 дБ тише лупа".into(),
            metrics: MixMetrics {
                lufs_delta: Some(1.5),
                band_delta: None,
                true_peak: Some(-4.35),
            },
            confidence: 0.6,
            source: "l2t-core: mix_snapshot + analyzer compare".into(),
            fingerprint: Some("0123abcd".into()),
            mode: MixSource::Bounce,
            grade: ProposalGrade::Guess,
            slot: None,
            plugin: None,
            subject: None,
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["id"], serde_json::json!("mix-1-0"));
        assert_eq!(v["kind"], serde_json::json!("gain_balance"));
        assert_eq!(v["target"]["track_id"], serde_json::json!(28));
        assert_eq!(v["proposed"]["delta_db"], serde_json::json!(1.5));
        assert_eq!(v["metrics"]["lufs_delta"], serde_json::json!(1.5));
        assert_eq!(v["metrics"]["true_peak"], serde_json::json!(-4.35));
        assert_eq!(v["fingerprint"], serde_json::json!("0123abcd"), "R7");
        assert_eq!(v["mode"], serde_json::json!("bounce"), "v0.4");
        assert_eq!(v["grade"], serde_json::json!("guess"), "v0.4.x мастеринг");
        let back: MixProposal = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);

        // обратная совместимость v0.3: провод без fingerprint/mode/grade и
        // слотовых полей (старый клиент) читается — сверки и бейджа не будет
        let legacy: MixProposal = serde_json::from_value(serde_json::json!({
            "id": "mix-legacy", "target": {"track_id": 7, "track_name": "Bass"},
            "kind": "pan_split", "current": {"volume_db": null, "pan": 0.0},
            "proposed": {"delta_db": null, "pan": -0.4}, "delta_display": "центр → L 0.4",
            "rationale": "центр скучен", "metrics": {"band_delta": 3.2},
            "confidence": 0.5, "source": "l2t-core"
        }))
        .unwrap();
        assert_eq!(
            legacy.fingerprint, None,
            "отсутствие fp — легально (serde default)"
        );
        assert_eq!(
            legacy.mode,
            MixSource::Bounce,
            "отсутствие mode — bounce по умолчанию"
        );
        assert_eq!(
            legacy.grade,
            ProposalGrade::Guess,
            "отсутствие grade — суждение: карточки микса — эвристики"
        );
        assert_eq!(legacy.slot, None);
        assert_eq!(legacy.plugin, None);
        assert_eq!(legacy.subject, None);
        assert_eq!(legacy.proposed.plugin_params, None);
    }

    /// v0.4.x (мастеринг): слотовая карточка несёт сорт честности, модуль
    /// цепи, слот и ручки — весь pre-state-потЕНциал до примена (спека §2/§5).
    #[test]
    fn master_card_carries_grade_slot_plugin_and_params() {
        let mut params = std::collections::BTreeMap::new();
        params.insert("ceiling".into(), serde_json::json!(-1.0));
        let p = MixProposal {
            id: "master-1-0".into(),
            target: MixTarget {
                track_id: 28,
                track_name: "Master 1".into(),
            },
            kind: MixProposalKind::CeilingLimit,
            current: MixCurrent {
                volume_db: None,
                pan: None,
            },
            proposed: MixProposed {
                delta_db: None,
                pan: None,
                plugin_params: Some(params.clone()),
            },
            delta_display: "потолок → −1.0 dBTP".into(),
            rationale: "пик −0.3 выше потолка −1.0: на Master 1 стоит maximizer —
                предлагаю его ceiling, а не второй лимитер"
                .into(),
            metrics: MixMetrics {
                lufs_delta: None,
                band_delta: None,
                true_peak: Some(-0.3),
            },
            // RULE: conf не рисуется — 1.0 как маркер «арифметика»
            confidence: 1.0,
            source: "l2t-core: мастер-замер (analyzer + движок)".into(),
            fingerprint: Some("0123abcd".into()),
            mode: MixSource::Master,
            grade: ProposalGrade::Rule,
            slot: Some(0),
            plugin: Some("maximizer".into()),
            subject: Some(MasterSubject::Master),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["kind"], serde_json::json!("ceiling_limit"));
        assert_eq!(v["grade"], serde_json::json!("rule"));
        assert_eq!(v["slot"], serde_json::json!(0));
        assert_eq!(v["plugin"], serde_json::json!("maximizer"));
        assert_eq!(v["subject"], serde_json::json!("master"));
        assert_eq!(v["mode"], serde_json::json!("master"));
        assert_eq!(
            v["proposed"]["plugin_params"]["ceiling"],
            serde_json::json!(-1.0)
        );
        let back: MixProposal = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);
    }

    /// v0.4.x (мастеринг): вход master_suggest — {subject, target?, track?};
    /// только субъект обязателен (цель и трек имеют честные дефолты).
    #[test]
    fn master_suggest_input_defaults_target_and_track() {
        let minimal: MasterSuggestInput =
            serde_json::from_value(serde_json::json!({"subject": "loop_track"})).unwrap();
        assert_eq!(minimal.subject, MasterSubject::LoopTrack);
        assert_eq!(minimal.target, None);
        assert_eq!(minimal.track, None);
        let full: MasterSuggestInput = serde_json::from_value(serde_json::json!({
            "subject": "master", "target": "spotify", "track": "Master 1"
        }))
        .unwrap();
        assert_eq!(full.subject, MasterSubject::Master);
        assert_eq!(full.target, Some(MasterTarget::Spotify));
        assert_eq!(full.track.as_deref(), Some("Master 1"));
        let bad = serde_json::from_value::<MasterSuggestInput>(serde_json::json!({
            "subject": "bass"
        }));
        assert!(bad.is_err(), "чужой субъект — ошибка формы, а не молчание");
    }

    /// v0.3 (C8): типы предложений на проводе — snake_case.
    #[test]
    fn mix_kinds_serialize_snake_case() {
        for (kind, wire) in [
            (MixProposalKind::GainBalance, "gain_balance"),
            (MixProposalKind::PanSplit, "pan_split"),
            (MixProposalKind::MasterTarget, "master_target"),
            (MixProposalKind::PhaseCheck, "phase_check"),
            (MixProposalKind::MuteCheck, "mute_check"),
            (MixProposalKind::CeilingLimit, "ceiling_limit"),
            (MixProposalKind::TonalShape, "tonal_shape"),
            (MixProposalKind::ShelfSub, "shelf_sub"),
            (MixProposalKind::GlueCompress, "glue_compress"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), serde_json::json!(wire));
        }
    }

    /// v0.4.x (мастеринг): сорт честности на проводе — rule/guess.
    #[test]
    fn proposal_grade_serializes_rule_guess() {
        assert_eq!(
            serde_json::to_value(ProposalGrade::Rule).unwrap(),
            serde_json::json!("rule")
        );
        assert_eq!(
            serde_json::to_value(ProposalGrade::Guess).unwrap(),
            serde_json::json!("guess")
        );
        let legacy: ProposalGrade = serde_json::from_value(serde_json::json!("guess")).unwrap();
        assert_eq!(legacy, ProposalGrade::Guess);
    }

    /// v0.4 (C10): MixSuggestions несёт источник списка; summary —
    /// nullable (по сессии LUFS нет, сводка рендерится из живого
    /// snapshot); bounce-форма провода не меняется.
    #[test]
    fn mix_suggestions_mode_and_nullable_summary() {
        let suggestions = |mode: MixSource, summary: Option<MixSummary>| {
            serde_json::to_value(MixSuggestions {
                mode,
                summary,
                suggestions: vec![],
            })
            .unwrap()
        };
        let session = suggestions(MixSource::Session, None);
        assert_eq!(session["mode"], serde_json::json!("session"));
        assert!(
            session["summary"].is_null(),
            "по сессии LUFS нет — сводки нет"
        );
        // bounce-форма провода не изменилась (старый клиент читает)
        let bounce = suggestions(
            MixSource::Bounce,
            Some(MixSummary {
                bounce_lufs: -15.5,
                loop_lufs: -15.5,
                targets: Default::default(),
            }),
        );
        assert_eq!(bounce["mode"], serde_json::json!("bounce"));
        assert_eq!(bounce["summary"]["bounce_lufs"], serde_json::json!(-15.5));
        // старый провод без mode читается как bounce (serde default)
        let legacy: MixSuggestions =
            serde_json::from_value(serde_json::json!({"summary": null, "suggestions": []}))
                .unwrap();
        assert_eq!(legacy.mode, MixSource::Bounce);
    }

    /// v0.3 (C7): rate — null, когда решённых записей нет (честный
    /// empty-state панели); rejected делает статистику самосогласованной
    /// (R3): decided = accepted + rejected, pending = total − decided.
    #[test]
    fn acceptance_stats_rate_null_without_decisions() {
        let s = AcceptanceStats {
            total: 2,
            accepted: 0,
            rejected: 1,
            rate: None,
            manifest_ok: true,
            per_part: vec![PartStats {
                part: Part::Bass,
                total: 2,
                accepted: 0,
                rejected: 1,
            }],
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["total"], serde_json::json!(2));
        assert_eq!(v["rejected"], serde_json::json!(1));
        assert_eq!(v["manifest_ok"], serde_json::json!(true), "R4");
        assert!(v["rate"].is_null());
        assert_eq!(v["per_part"][0]["part"], serde_json::json!("bass"));
        assert_eq!(v["per_part"][0]["rejected"], serde_json::json!(1));
    }
}
