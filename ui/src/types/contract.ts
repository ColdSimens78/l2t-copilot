/**
 * IPC-контракт: кокпит ↔ ядро — TS-зеркало docs/ipc-contract.md **v0.3**.
 * Единственное место типов между React-фронтом и Rust-ядром; Rust-сторона —
 * crates/l2t-core/src/contract.rs (serde). Ручная синхронизация до v1:
 * расхождение сторон = баг. Изменения схемы — только bump версии контракта
 * + согласие L2T team (предложение и вердикт — в журнале проекта).
 *
 * v0.2 (вердикты C1–C6): + adopt_loop (C1), конвенция превью-WAV (C2,
 * константа PREVIEW_WAV), analyze_loop.copy_into_workspace (C5),
 * BusState.session_name (C6); daw.render/cancel/транспорт — отложены (⏸).
 *
 * v0.2.1 (Mastering Targets v0): + export_track с целью громкости
 * (закрывает C3 — рендер идёт через export_track).
 *
 * v0.2.2 (точный гейн): mastering.applied + "gain" — цель достигается
 * служебной scratch-сессией движка, когда хватает запаса по пику; иначе
 * normalize-потолок и честная дистанция в delta.
 *
 * v0.3: C7 get_acceptance_stats (AcceptanceStats) и C8 mix-команды
 * ассистента (mix_snapshot/mix_mute из v0.2.2 + mix_suggest/apply_mix —
 * предложения баланса, применение по одной карточке; revert_mix — v1, в
 * контракте его нет); nullable BusState; BounceResult.
 *
 * v0.3.1 (R7): MixProposal.fingerprint — отпечаток состояния микса на
 * момент анализа; apply_mix сверяет его с живым снимком.
 *
 * v0.4 (C9–C11): import_audio / import_mid (свои дорожки — passthrough
 * движка, формы ответа разные); mix_suggest_session (карточки по живой
 * сессии: MixSource, summary = null, kind mute_check); LoopRef — эталон
 * лупа, переживший рестарт ядра.
 *
 * v0.4 (рабочая сессия из окна, ui-v04-spec §1): три чтения шелла для
 * «завтрашнего запуска» — loop_reference (запись LoopRef в окно),
 * get_manifest (записи staging/manifest.json целиком: снимок версии +
 * решение), session_info (ожидаемый путь сессии, файл на диске, сессия
 * открыта). Новых типов ядро не получало: первые две отдают готовые формы
 * ядра, третья — факт шелла.
 */

// ─── Данные ────────────────────────────────────────────────────────────────

/** Генераторы-каналы: единые UI-алиасы и tool-имена контракта. */
export type PartId = "bass" | "chords" | "drums";

/**
 * Нота — формат core/midi_io.load_notes (единственный: никаких pitch/len,
 * правило 3 контракта). Абсолютные тики (480 TPQ: доля = 480, такт 4/4 =
 * 1920); каналы 0-indexed, 9 = GM-ударные.
 */
export interface Note {
  /** MIDI-высота: 60 = C4. */
  note: number;
  /** Начало, тики. */
  start: number;
  /** Конец, тики (не длина). */
  end: number;
  /** 1–127. */
  velocity: number;
  /** 0–15. */
  channel: number;
}

/** Жизненный цикл предложения (§5.2 proposal). */
export type SuggestionStatus = "generated" | "auditioned" | "accepted" | "rejected";

/** Предложение партии — «призрачные ноты» (§5.1 proposal; пример v0.1). */
export interface Suggestion {
  /** Номер версии партии; регенерация = новая версия. */
  version: number;
  part: PartId;
  /** Вывод core/midi_io.load_notes без изменений. */
  notes: Note[];
  /** Одна строка человеку. */
  rationale: string;
  /** 0..1. */
  confidence: number;
  /** Происхождение обязательно: «midi-gen.generate_bassline v3». */
  source_tool: string;
  /** Параметры MCP-инструмента: регенерация = тот же вызов с другими params. */
  params: Record<string, unknown>;
  status: SuggestionStatus;
}

/** Loop X-Ray — выход analyze_loop. `bpm_alt`/`key_relative` могут быть null. */
export interface XRayReport {
  bpm: number;
  bpm_confidence: number;
  bpm_alt: number | null;
  key: string;
  key_confidence: number;
  key_relative: string | null;
  lufs: number;
  true_peak: number;
  bands: Record<string, number>;
  onset_density: number | null;
}

export type BusEngine = "up" | "waking" | "down";

/**
 * Снимок DAW-сессии — выход get_bus_state (v0.2: + session_name, C6).
 * Примечание 6 контракта: при engine: "down" поля tempo и key_marker
 * приходят null — сессии нет. key_marker — по конвенции имени «Key: <тональность>».
 */
export interface BusState {
  tempo: number | null;
  key_marker: string | null;
  tracks: unknown[];
  engine: BusEngine;
  /** Имя открытой сессии хоста для TopBar; null, если движок не поднялся. */
  session_name: string | null;
}

/** Self-Check — выход run_self_check (relative-key и ×2/÷2 решает ядро). */
export interface SelfCheckReport {
  key_match: boolean;
  tempo_match: boolean;
  lufs_delta: number;
  bands_delta: Record<string, number>;
  verdict: "ok" | "fail";
}

// ─── Commands (UI → ядро) ──────────────────────────────────────────────────

export interface AnalyzeLoopInput {
  path: string;
  /** v0.2 (C5): скопировать файл в workspace при drop извне песочницы (правило 1). */
  copy_into_workspace?: boolean;
}
export interface GeneratePartInput {
  tool: PartId;
  params: Record<string, unknown>;
}
export interface RegenerateInput {
  part: PartId;
  params_diff: Record<string, unknown>;
}
export interface PartVersionInput {
  part: PartId;
  version: number;
}
export interface RunSelfCheckInput {
  bounce_path: string;
}
export interface AcceptPartOutput {
  imported_tracks: string[];
}

/** v0.2 (C1): «Применить к сессии» из Loop X-Ray — opt-in adoption (#1702). */
export interface AdoptLoopInput {
  bpm: number;
  key: string;
  source: string;
}
export interface AdoptLoopOutput {
  tempo: number;
  marker: string;
}

/**
 * v0.2.1: цель громкости экспорта. "none" — без мастеринга;
 * "spotify" −14 / "apple" −16 LUFS — платформенные константы; "loop" —
 * громкость исходного лупа (reference-matching): цель ядро резолвит сам
 * из эталона Loop X-Ray при экспорте.
 */
export type MasterTarget = "none" | "spotify" | "apple" | "loop";

/** v0.2.1: вход export_track — рендер микса движком в WAV. */
export interface ExportTrackInput {
  /** Внутри workspace движка; по умолчанию `<workspace>/export/l2t-export-<время>.wav`. */
  output_path?: string;
  /** По умолчанию "none". */
  target?: MasterTarget;
}

/**
 * v0.2.2: что применено к рендеру ради цели. "normalize" — пик −0.1 dBFS
 * (запаса по пику до цели не хватило); "gain" — точный гейн до цели
 * (служебная scratch-сессия движка).
 */
export type MasteringApplied = "none" | "normalize" | "gain";

/**
 * v0.2.1: on_target — в пределах ±1 LU; below_target — нужен лимитер;
 * above_target — нужно ослабление; silent — громкости нет.
 */
export type MasteringVerdict = "on_target" | "below_target" | "above_target" | "silent";

/** v0.2.1: кто измерил achieved_lufs — analyzer (повторный замер) или движок. */
export type LoudnessSource = "analyzer" | "engine";

/** v0.2.1: дистанция до цели — числа честные, цель не гарантирована. */
export interface MasteringReport {
  target_lufs: number;
  applied: MasteringApplied;
  achieved_lufs: number;
  /** target_lufs − achieved_lufs: > 0 — тише цели, < 0 — громче. */
  delta: number;
  verdict: MasteringVerdict;
  measured_by: LoudnessSource;
}

/** v0.2.1: выход export_track — отчёт движка о финальном файле и блок цели. */
export interface ExportTrackOutput {
  path: string;
  seconds: number;
  lufs: number;
  peak_db: number;
  true_peak_db: number;
  target: MasterTarget;
  /** null, если target = "none". */
  mastering: MasteringReport | null;
}

/**
 * v0.2 (C2, конвенция): превью-WAV лежит рядом с .mid — UI ищет файл по
 * этому правилу, рендерит сайдкар GM-синт (fluidsynth) на стороне ядра.
 */
export function previewWavPath(stagingDir: string, part: PartId, version: number): string {
  return `${stagingDir}/${part}_v${version}.wav`;
}

/** v0.2 (⏸ C3): optional-команда; до хост-клиента UI показывает инструкцию экспорта. */
export interface DawRenderInput {
  path: string;
  normalize: boolean;
}

/**
 * ВНЕ таблицы v0.2: рендер микса движком (file.bounce_mix) — форма ответа
 * контракт-теста движка, шесть полей. normalize движок не принимает.
 */
export interface BounceResult {
  path: string;
  bytes: number;
  seconds: number;
  lufs: number;
  peak_db: number;
  true_peak_db: number;
}

// ─── v0.3 · C8: AI Mix Assistant (ui-mix-assistant-v0; формы contract.rs) ───

/**
 * Снимок микса — выход mix_snapshot: проекция session.inspect summary по
 * треку, ядро отдаёт поля движка насквозь. pan — массив формы inspect:
 * [v] моно, [L, R] стерео; null — движок значения не отдал.
 */
export interface MixSnapshotTrack {
  id: number;
  name: string;
  kind: string | null;
  volume_db: number | null;
  pan: number[] | null;
  mute: boolean;
  solo: boolean;
}

export interface MixSnapshot {
  engine: BusEngine;
  tracks: MixSnapshotTrack[];
}

/**
 * Карточка-предложение баланса — ровно одно действие одного трека (§0.5).
 * master_target, phase_check и mute_check — ссылка и диагностика: через
 * apply_mix они не применяются.
 */
export type MixProposalKind =
  | "gain_balance"
  | "pan_split"
  | "master_target"
  | "phase_check"
  /** Трек заглушен или в solo — проверка руками в движке (v0.4, по живой сессии). */
  | "mute_check";

/**
 * Источник карточек: анализ bounce-файла или живая сессия (v0.4). По
 * сессии LUFS нет — рождаются только относительные карточки.
 */
export type MixSource = "bounce" | "session";

export interface MixProposal {
  /** Ядро резолвит карточку в mix_*-вызов при apply_mix (echo формы). */
  id: string;
  target: { track_id: number; track_name: string };
  kind: MixProposalKind;
  /**
   * Значение из snapshot на момент анализа; для будущего отката (revert_mix,
   * v1). На проводе оба ключа всегда есть, «нет значения» — null (serde).
   */
  current: { volume_db: number | null; pan: number | null };
  /** Одно действие: дБ гейна (gain_balance) или целевой пан (pan_split); второй — null. */
  proposed: { delta_db: number | null; pan: number | null };
  /** Готовая строка для карточки: «+1.5 дБ», «центр → L 0.4». */
  delta_display: string;
  rationale: string;
  /**
   * Числа-доказательства. На проводе все три ключа всегда есть,
   * отсутствующее значение — null (serde). lufs_delta/band_delta здесь —
   * optional: потребитель панели проверяет `!== undefined`, поэтому null
   * живого ядра рисуется как «—» (форматтер null-безопасен); true_peak —
   * как на проводе.
   */
  metrics: { lufs_delta?: number; band_delta?: number; true_peak?: number | null };
  /** 0..1 (эвристика v0: 0.5..0.75 — честно скромная). */
  confidence: number;
  source: string;
  /**
   * Отпечаток состояния микса на момент анализа (R7): apply_mix сверяет его
   * с живым снимком и отказывает «снимок устарел». Карточка уходит в apply_mix
   * как есть — поле не пересобирать. null — отпечатка нет (карточка собрана
   * вне ядра, сверки не будет); на старом проводе поля нет.
   */
  fingerprint?: string | null;
  /** Откуда карточка — по bounce или по живой сессии. На старом проводе поля нет = bounce. */
  mode?: MixSource;
}

/** Вход mix_suggest: файл bounce внутри песочницы. */
export interface MixSuggestInput {
  bounce_path: string;
}

/** Сводка по громкости одного bounce-анализа: без bounce (карточки по сессии) её нет. */
export interface MixSummary {
  bounce_lufs: number;
  /** LUFS эталона лупа (mix_suggest без него даёт bounded-ошибку). */
  loop_lufs: number;
  /** Зазоры до целей: "spotify" → −14 − bounce и т.п. */
  targets: Record<string, number>;
}

/** Выход mix_suggest / mix_suggest_session: список карточек + сводка (только по bounce). */
export interface MixSuggestions {
  /** Источник списка карточек. На старом проводе поля нет = bounce. */
  mode?: MixSource;
  /** По сессии — null: LUFS нет без bounce, сводку панели не из чего собрать. */
  summary: MixSummary | null;
  suggestions: MixProposal[];
}

/** Вход apply_mix: карточки возвращаются целиком (echo) — по одной на вызов. */
export interface ApplyMixInput {
  proposals: MixProposal[];
}

/** Применённое предложение: ровно один mix_*-вызов ядра. */
export interface MixApplied {
  id: string;
  command: string;
  params: Record<string, unknown>;
  result: unknown;
}

/** Неудалось — одно предложение не мешает остальным. */
export interface MixFailed {
  id: string;
  error: string;
}

export interface MixApplyResult {
  applied: MixApplied[];
  failed: MixFailed[];
}

/** A/B-мутька (mix_mute, v0.2.2): треки без массива — вся сессия. */
export interface MixMuteInput {
  tracks?: number[];
  on: boolean;
}

// ─── v0.4 · C9: свои дорожки — import_audio / import_mid (passthrough движка) ───

/**
 * Вход import_audio / import_mid: путь к своему .wav / .mid. Импорт — не
 * предложение: записей в manifest не оставляет, Acceptance Rate не считает.
 * Файл вне workspace ядро копирует в staging/imports.
 */
export interface ImportTrackInput {
  path: string;
}

/** Один импортированный аудиофайл — форма движка file.import_audio. */
export interface ImportedAudio {
  track: number;
  clip: number;
  source: number;
  /** Длина файла в кадрах и число его каналов. */
  frames: number;
  channels: number;
}

/** Выход import_audio: по одному элементу на файл. */
export interface ImportAudioOutput {
  imported: ImportedAudio[];
}

/** Выход import_mid — форма движка file.import_midi: ids появившихся дорожек. */
export interface ImportMidOutput {
  tracks: number[];
}

/**
 * Эталон лупа после рестарта ядра (C11): staging/loop_ref.json — новое ядро
 * на том же staging помнит проанализированный луп. В окно отдаёт чтение
 * шелла loop_reference (v0.4): X-Ray при этом потерян — панель предлагает
 * «переанализировать» по loop_path.
 */
export interface LoopRef {
  loop_path: string;
  /** Unix-ms записи. */
  ts: number;
}

// ─── v0.4 · рабочая сессия из окна: чтения для «завтрашнего запуска» ───────

/**
 * Запись staging/manifest.json (ManifestRecord ядра): полный снимок версии
 * партии на момент записи + решение. decision: null = ещё не решено.
 * Пары (part, version) могут повторяться: пока нумерация ядра переживает
 * рестарт, каждая новая генерация той же версии дописывает ещё одну запись;
 * решённой считается последняя запись пары — так же решает и ядро.
 */
export interface ManifestRecord {
  suggestion: Suggestion;
  decision: SuggestionStatus | null;
  /** Unix-ms последнего изменения записи. */
  ts: number;
}

/**
 * Выход session_info (шелл, без ядра): где лежит сессия окна и поднялась ли
 * она. exists — файл cockpit.scraft есть на диске; узнаётся без движка,
 * отсюда состояние «сессия уже опознана, движок прогревается». opened —
 * ядро держит сессию открытой; false при поднятом движке значит, что файл
 * не открылся и автосейва нет.
 */
export interface SessionInfo {
  path: string;
  exists: boolean;
  opened: boolean;
}

// ─── v0.3 · C7: Acceptance Rate (формы contract.rs — минимальное ядро) ─────

/**
 * Статистика решений партии из manifest.json. total — все записи (включая
 * нерешённые); решённые = accepted + rejected.
 */
export interface PartStats {
  part: PartId;
  /** Всего suggestion-инстансов партии в манифесте. */
  total: number;
  /** Из них принятых. */
  accepted: number;
  /** Из них отклонённых. */
  rejected: number;
}

/**
 * Выход get_acceptance_stats (v0.3): общая метрика + разбивка по партиям.
 * rate = accepted / (accepted + rejected); null, когда решённых нет.
 * manifest_ok: false — файл манифеста есть, но не читается (битая история —
 * error-состояние панели, не empty; остальные поля тогда нули).
 */
export interface AcceptanceStats {
  total: number;
  accepted: number;
  rejected: number;
  rate: number | null;
  manifest_ok: boolean;
  per_part: PartStats[];
}

// ─── Events (ядро → UI) ────────────────────────────────────────────────────

export type BusLogStatus = "ok" | "timeout" | "error";

/** Строка инспектора шины (§4.4): таймаут ≠ отказ — ядро само делает inspect. */
export interface BusLogEvent {
  ts: number;
  tool: string;
  command: string;
  status: BusLogStatus;
  ms: number;
}

export interface SuggestionUpdatedEvent {
  part: PartId;
  version: number;
  suggestion: Suggestion;
}

export interface HostStatusEvent {
  engine: BusEngine;
}

// ─── UI-local (вНЕ контракта v0.3) ─────────────────────────────────────────

/**
 * Запись локального manifest-лога AI Dock (мок). Ядро пишет в
 * staging/manifest.json минимальную запись {part, version, decision, ts}
 * (ядро, 49df4a8); витринные поля mode/source_tool/params — из расширенного
 * предложения спеки (§5.3), reconciliation — за мейнтейнером. После
 * интеграции заменяется чтением manifest ядра.
 */
export interface AcceptanceEvent {
  ts: number;
  part: PartId;
  version: number;
  decision: "accepted" | "rejected";
  mode: "manual" | "agent" | "autopilot";
  source_tool: string;
  params: Record<string, unknown>;
}
