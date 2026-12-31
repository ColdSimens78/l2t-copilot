//! Типизированные команды-фасады = Rust-реализация ipc-контракта v0.1
//! (docs/ipc-contract.md). Фронтенд зовёт эти методы через Tauri IPC;
//! ядро транслирует их в вызовы инструментов шины. Контракт шины (7 правил
//! README) живёт здесь в одном месте.
//!
//! Этап 1 реализует: analyze_loop / generate_part / regenerate /
//! reject_part / get_bus_state (engine: down) / run_self_check.
//! `accept_part` требует DAW-хоста (DawBackend — следующий этап) и честно
//! отвечает bounded-ошибкой, а не тихой заглушкой.
//!
//! Стейджинг (контракт § «Файлы стейджинга»): staging/<part>_v<N>.mid +
//! staging/manifest.json (лог решений — Acceptance Rate §5.3).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::bus::{BusServer, DEFAULT_CALL_TIMEOUT};
use crate::config::{ServerConfig, resolve_audio_analyzer, resolve_midi_gen};
use crate::contract::{
    APPLE_LUFS, AcceptResult, AdoptResult, BusLog, BusLogStatus, BusState, EngineState,
    ExportTrackOutput, InsertChains, InsertSlot, LoudnessSource, MasterSubject, MasterTarget,
    MasteringApplied, MasteringReport, MasteringVerdict, MixApplied, MixApplyResult, MixCurrent,
    MixFailed, MixMetrics, MixProposal, MixProposalKind, MixProposed, MixSource, MixSuggestions,
    MixSummary, MixTarget, ON_TARGET_LU, Part, ProposalGrade, SILENCE_LUFS, SPOTIFY_LUFS,
    SelfCheckReport, Suggestion, SuggestionStatus, XRayReport,
};
use crate::error::{CoreError, CoreResult};
use crate::notes;
use crate::staging;
use crate::{analyzer_parse as ap, keys};

/// Ядро кокпита: единственный владелец MCP-клиентов шины.
pub struct CockpitCore {
    audio_analyzer: Option<BusServer>,
    midi_gen: Option<BusServer>,
    /// Слот «Движок» (SoundCraft standalone, ратифицирован владельцем).
    /// Опционален: без бинаря кокпит живёт — engine: down.
    engine: Option<BusServer>,
    /// Конфиг слота движка — для служебных процессов (точный гейн экспорта
    /// v0.2.2 поднимает второй движок с теми же roots).
    engine_config: Option<ServerConfig>,
    call_timeout: Duration,
    staging_dir: PathBuf,
    /// Текущее (последнее) предложение по каждой партии.
    suggestions: HashMap<Part, Suggestion>,
    /// Последний проанализированный луп — эталон run_self_check.
    last_loop_xray: Option<XRayReport>,
    /// Рабочая сессия пользователя (файл .scraft в automation-roots).
    /// None = сессия не открыта (автосейв пропускается).
    session_path: Option<PathBuf>,
    /// Журнал шины (источник Tauri-события bus_log).
    bus_log: VecDeque<BusLog>,
}

impl CockpitCore {
    /// Прод-подключение кокпита: analyzer + midi-gen + ратифицированный
    /// движок (roots на workspace владельца) + staging ВНУТРИ workspace
    /// (правило №1: песочница движка должна покрывать стейджинг — иначе
    /// импорт партий отвергается, факт e2e). Битые слоты не убивают ядро.
    pub async fn connect() -> Self {
        let ws = crate::config::resolve_soundcraft_workspace();
        // roots движка должны существовать до его старта (факт спайка)
        let _ = std::fs::create_dir_all(&ws);
        let mut core = Self::connect_in(
            resolve_audio_analyzer(),
            resolve_midi_gen(),
            ws.join("staging"),
        )
        .await;
        if crate::config::resolve_soundcraft().command.is_file() {
            if let Err(e) = core
                .attach_engine(crate::config::resolve_soundcraft())
                .await
            {
                eprintln!("[engine] не поднялся: {e}");
            } else {
                let session = crate::config::resolve_session_path(&ws);
                if let Err(e) = core.session_open_or_create(&session).await {
                    eprintln!("[engine] рабочая сессия не открылась: {e}");
                }
            }
        }
        core
    }

    /// Все зависимости — явными аргументами (тесты и будущий Tauri-слой).
    pub async fn connect_in(
        audio_analyzer: ServerConfig,
        midi_gen: ServerConfig,
        staging_dir: PathBuf,
    ) -> Self {
        let audio_analyzer = BusServer::connect(audio_analyzer).await.ok();
        let midi_gen = BusServer::connect(midi_gen).await.ok();
        let mut core = Self {
            audio_analyzer,
            midi_gen,
            engine: None,
            engine_config: None,
            call_timeout: DEFAULT_CALL_TIMEOUT,
            staging_dir,
            suggestions: HashMap::new(),
            last_loop_xray: None,
            session_path: None,
            bus_log: VecDeque::new(),
        };
        // R14: suggestions восстанавливаются из манифеста стейджинга —
        // нумерация версий продолжается с манифеста, regenerate/accept/
        // reject работают сразу после рестарта кокпита.
        core.restore_suggestions();
        core
    }

    /// Подключить слот «Движок» (SoundCraft standalone). Битый движок не
    /// убивает ядро — get_bus_state останется Down.
    pub async fn attach_engine(&mut self, config: ServerConfig) -> CoreResult<()> {
        let server = BusServer::connect(config.clone()).await?;
        self.engine = Some(server);
        self.engine_config = Some(config);
        Ok(())
    }

    /// Подключён ли слот движка (для host_status при старте кокпита).
    pub fn has_engine(&self) -> bool {
        self.engine.is_some()
    }

    // ------------------------------------------------------ analyze_loop ----

    /// **Loop X-Ray** (контрактная команда): анализ лупа → `XRayReport`.
    /// Композит из суб-инструментов analyzer (обход upstream-паники
    /// sections.rs, issue #3) + нормализация текстовых отчётов. Результат
    /// запоминается как эталон Self-Check; путь лупа пишется в staging
    /// (C11: эталон переживает рестарт — UI показывает «переанализировать»).
    pub async fn analyze_loop(&mut self, path: &Path) -> CoreResult<XRayReport> {
        let report = self.analyze_report(path, "analyze_loop").await?;
        self.last_loop_xray = Some(report.clone());
        // C11: best-effort — анализ уже удался, сбой записи эталона его
        // не отменяет (паттерн автосейва)
        if let Err(e) = staging::loop_ref_write(&self.staging_dir, &path.display().to_string()) {
            eprintln!("[analyze_loop] loop_ref не записан: {e}");
        }
        Ok(report)
    }

    /// Чистый анализ файла: тот же XRayReport и журнал шины, но БЕЗ записи
    /// эталона (R1: `analyze_loop` — единственный писатель `last_loop_xray`;
    /// Self-Check и прочие измерения баунса обязаны эталон не подменять,
    /// иначе второй Self-Check сравнивает баунс с предыдущим баунсом).
    pub async fn analyze_report(&mut self, path: &Path, command: &str) -> CoreResult<XRayReport> {
        let rhythm = self.analyzer_text(path, "rhythm_analysis", command).await?;
        let info = self.analyzer_text(path, "audio_info", command).await?;
        let spectral = self
            .analyzer_text(path, "spectral_features", command)
            .await?;
        let harmonic = self
            .analyzer_text(path, "harmonic_analysis", command)
            .await?;
        let (key, key_confidence) = ap::key_of(&harmonic)?;
        let (bpm, bpm_confidence) = ap::tempo_of(&rhythm)?;
        let (lufs, true_peak) = ap::loudness_of(&spectral)?;
        Ok(XRayReport {
            bpm,
            bpm_confidence,
            // текстовый режим analyzer альтернативный темп не отдаёт
            bpm_alt: None,
            key,
            key_confidence,
            // relative-key определяет Self-Check (keys_match), не анализатор
            key_relative: None,
            lufs,
            true_peak,
            bands: ap::bands_of(&spectral)?,
            // beats/сек — прокси (текстовый режим onset-density не отдаёт)
            onset_density: ap::onset_density_of(&rhythm, &info),
        })
    }

    /// C5 (ipc-контракт v0.2): analyze_loop с `copy_into_workspace` —
    /// дроп-зона отдаёт путь вне workspace, а правило шины №1 требует,
    /// чтобы всё живое в staging. Копируем в `staging/loops/` и анализируем
    /// копию (X-Ray-эталон Self-Check привязывается к ней же).
    pub async fn analyze_loop_copied(&mut self, path: &Path) -> CoreResult<XRayReport> {
        self.ensure_staging()?;
        let loops = self.staging_dir.join("loops");
        std::fs::create_dir_all(&loops).map_err(|e| CoreError::Tool {
            tool: "staging".into(),
            message: format!("не создал {}: {e}", loops.display()),
        })?;
        let stem = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "loop.wav".into());
        let dest = loops.join(format!("{}_{}", now_ms(), stem));
        std::fs::copy(path, &dest).map_err(|e| CoreError::Tool {
            tool: "analyze_loop".into(),
            message: format!("не скопировал {} в workspace: {e}", path.display()),
        })?;
        self.analyze_loop(&dest).await
    }

    /// **adopt_loop** (C1, ipc-контракт v0.2): применить BPM и тональность
    /// лупа к сессии движка — `event.tempo {bpm}` + key-маркер по конвенции
    /// имени `Key: <тональность>` (kind движок нормализует в "Marker",
    /// конвенция — в имени; факт спайка). Вызывается ДО generate/accept:
    /// клипы считаются по текущей темп-карте сессии.
    pub async fn adopt_loop(
        &mut self,
        bpm: f64,
        key: &str,
        source: &str,
    ) -> CoreResult<AdoptResult> {
        if !(20.0..=300.0).contains(&bpm) {
            return Err(CoreError::Tool {
                tool: "event.tempo".into(),
                message: format!("bpm должен быть 20..300, получил {bpm}"),
            });
        }
        let (pc, mode) = keys::parse_key(key).map_err(|e| CoreError::Tool {
            tool: "adopt_loop".into(),
            message: e,
        })?;
        let key = format!("{} {}", crate::keys::PC_NAMES[pc as usize], mode.as_str());
        const NOT_UP: &str = "движок SoundCraft не подключён (см. get_mcp_slots / Screen 0)";

        let (ms, _) = call_logged(
            &mut self.bus_log,
            self.engine.as_ref().ok_or_else(|| CoreError::Tool {
                tool: "daw".into(),
                message: NOT_UP.into(),
            })?,
            "execute",
            "adopt_loop",
            json!({"command": "event.tempo", "params": {"bpm": bpm}}),
            self.call_timeout,
        )
        .await?;
        let marker = format!("Key: {key}");
        // повторный adopt не копит дубли: старые key-маркеры стираем
        delete_stale_key_markers(
            &mut self.bus_log,
            self.engine.as_ref().ok_or_else(|| CoreError::Tool {
                tool: "daw".into(),
                message: NOT_UP.into(),
            })?,
            &marker,
            self.call_timeout,
        )
        .await;
        let (_, marker_res) = call_logged(
            &mut self.bus_log,
            self.engine.as_ref().ok_or_else(|| CoreError::Tool {
                tool: "daw".into(),
                message: NOT_UP.into(),
            })?,
            "execute",
            "adopt_loop",
            json!({"command": "markers.add",
                   "params": {"name": marker, "at": 0, "kind": "key"}}),
            self.call_timeout,
        )
        .await?;
        // автосейв: adoption — изменение сессии пользователя, файл должен
        // быть актуален сразу (падение процесса не теряет adopt)
        if let Err(e) = self.session_save().await {
            eprintln!("[adopt_loop] автосейв не удался (изменение живо в памяти движка): {e}");
        }
        println!(
            "[adopt_loop] {key} @ {bpm} BPM от {source:?}: {} мс, маркер {marker} ({marker_res})",
            ms.as_millis()
        );
        Ok(AdoptResult { tempo: bpm, marker })
    }

    /// Вызов суб-инструмента analyzer с журналированием; текст отчёта.
    /// `command` — команда кокпита, из-за которой идёт вызов (журнал шины).
    async fn analyzer_text(
        &mut self,
        path: &Path,
        tool: &str,
        command: &str,
    ) -> CoreResult<String> {
        let server = self
            .audio_analyzer
            .as_ref()
            .ok_or_else(|| unavailable("audio-analyzer"))?;
        let mut args = Map::new();
        args.insert("path".into(), json!(path.display().to_string()));
        let (_, v) = call_logged(
            &mut self.bus_log,
            server,
            tool,
            command,
            Value::Object(args),
            self.call_timeout,
        )
        .await?;
        // текстовый режим: call_json отдал {"raw": "..."} — разворачиваем
        let text = v
            .as_object()
            .and_then(|o| o.get("raw"))
            .and_then(Value::as_str)
            .or_else(|| v.as_str())
            .ok_or_else(|| CoreError::EmptyResponse {
                tool: tool.into(),
                structured: Some(v.clone()),
            })?;
        Ok(text.to_string())
    }

    /// Громкость файла по analyzer — повторная проверка экспорта с целью.
    /// Не касается `last_loop_xray`: эталон Self-Check остаётся лупом, а не
    /// экспортом. `None` — слот analyzer не жив либо отчёт не читается
    /// (ошибка остаётся в журнале шины).
    async fn measure_lufs(&mut self, path: &Path) -> Option<f64> {
        let spectral = self
            .analyzer_text(path, "spectral_features", "export_track")
            .await
            .ok()?;
        let lufs = ap::loudness_of(&spectral).ok()?.0;
        lufs.is_finite().then_some(lufs)
    }

    // ---------------------------------------------------- generate_part ----

    /// **AI Layering** (контрактная команда): сгенерировать партию →
    /// `Suggestion`. `output_path` ядро назначает само по контракту
    /// стейджинга (staging/<part>_v<N>.mid), независимо от params.
    pub async fn generate_part(&mut self, tool: Part, params: Value) -> CoreResult<Suggestion> {
        let version = self.suggestions.get(&tool).map_or(1, |s| s.version + 1);
        let mut eff: Map<String, Value> =
            params.as_object().cloned().ok_or_else(|| CoreError::Tool {
                tool: tool.mcp_tool().into(),
                message: "params должен быть JSON-объектом".into(),
            })?;
        self.ensure_staging()?;
        // bpm из X-Ray бывает дробным (рубато: 139.7) — генераторы принимают
        // целые: ядро нормализует (контракт-тест примечание №7 в ipc-contract)
        if let Some(bpm) = eff.get("bpm").and_then(Value::as_f64) {
            eff.insert("bpm".into(), json!(bpm.round() as i64));
        }
        let file = self
            .staging_dir
            .join(format!("{}_v{version}.mid", part_str(tool)));
        eff.insert("output_path".into(), json!(file.display().to_string()));

        let server = self
            .midi_gen
            .as_ref()
            .ok_or_else(|| unavailable("midi-gen"))?;
        let (_, res) = call_logged(
            &mut self.bus_log,
            server,
            tool.mcp_tool(),
            "generate_part",
            Value::Object(eff.clone()),
            self.call_timeout,
        )
        .await?;
        let envelope = notes::load_notes(&file)?;
        let suggestion = Suggestion {
            version,
            part: tool,
            notes: envelope.notes,
            rationale: rationale_of(&res, tool),
            // midi-gen v3 — детерминированные рукописные паттерны: уверенность
            // алгоритма 1.0; для вероятностных генераторов значение придёт
            // от них самих
            confidence: 1.0,
            source_tool: format!("midi-gen.{}", tool.mcp_tool()),
            params: Value::Object(eff),
            status: SuggestionStatus::Generated,
        };
        self.suggestions.insert(tool, suggestion.clone());
        // §5.3: полный снимок suggestion → manifest (decision: None = generated)
        staging::staging_append(&self.staging_dir, &suggestion)?;
        // C2 (v0.2): превью по конвенции staging/<part>_v<N>.wav — рендерим
        // сразу после генерации (best-effort: нет fluidsynth/soundfont —
        // партия валидна, UI просто не найдёт wav и покажет «нет превью»).
        if let Err(e) = crate::preview::render_preview(&file).await {
            eprintln!("[preview] {} ({})", e, file.display());
        }
        Ok(suggestion)
    }

    /// Контрактная команда: новая версия с изменёнными параметрами.
    /// `params_diff` накладывается на params предыдущей версии (§7.1
    /// proposal: регенерация = тот же вызов с другими params).
    pub async fn regenerate(&mut self, part: Part, params_diff: Value) -> CoreResult<Suggestion> {
        let last = self
            .suggestions
            .get(&part)
            .cloned()
            .ok_or_else(|| CoreError::Tool {
                tool: part.mcp_tool().into(),
                message: "нет предыдущей версии — сначала generate_part".into(),
            })?;
        let mut merged = last.params.as_object().cloned().unwrap_or_default();
        if let Some(diff) = params_diff.as_object() {
            for (k, v) in diff {
                merged.insert(k.clone(), v.clone());
            }
        }
        // версию пути предыдущей итерации ядро назначит само заново
        merged.remove("output_path");
        self.generate_part(part, Value::Object(merged)).await
    }

    // --------------------------------------------------- accept / reject ----

    /// Контрактная команда: импортировать партию в сессию движка
    /// (`file.import_midi` на staging-артефакт) + запись решения в
    /// manifest. Порядок контура: adopt_loop ДО accept — клип считается
    /// по текущей темп-карте сессии (факт спайка: length в сэмплах).
    pub async fn accept_part(&mut self, part: Part, version: u64) -> CoreResult<AcceptResult> {
        let current = self.suggestions.get(&part).ok_or_else(|| CoreError::Tool {
            tool: "daw.import_midi".into(),
            message: format!("нет предложения для партии {}", part_str(part)),
        })?;
        if current.version != version {
            return Err(CoreError::Tool {
                tool: "daw.import_midi".into(),
                message: format!("версия {version} не текущая (текущая {})", current.version),
            });
        }
        // идемпотентность: повторный Accept той же версии не плодит дубль-трек
        // (пользователь может кликнуть дважды; import_midi каждый раз создаёт
        // новый трек — факт спайка)
        if current.status == SuggestionStatus::Accepted {
            return Err(CoreError::Tool {
                tool: "daw.import_midi".into(),
                message: format!(
                    "партия {} v{version} уже принята в сессию; для новой версии жми Regenerate",
                    part_str(part)
                ),
            });
        }
        let mid = self
            .staging_dir
            .join(format!("{}_v{version}.mid", part_str(part)));
        if !mid.is_file() {
            return Err(CoreError::Tool {
                tool: "daw.import_midi".into(),
                message: format!("нет стейджинг-артефакта {}", mid.display()),
            });
        }
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "daw.import_midi".into(),
            message: "движок SoundCraft не подключён (см. get_mcp_slots / Screen 0)".into(),
        })?;
        let (ms, res) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "accept_part",
            json!({"command": "file.import_midi",
                   "params": {"path": mid.display().to_string()}}),
            self.call_timeout,
        )
        .await?;
        let ids: Vec<u64> = res
            .get("tracks")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
            .unwrap_or_default();
        // имена треков (TS-зеркало: imported_tracks: string[] — тост UI)
        let (_, insp) = call_logged(
            &mut self.bus_log,
            engine,
            "inspect_session",
            "accept_part",
            json!({"detail": "full"}),
            self.call_timeout,
        )
        .await?;
        let names: Vec<String> = insp
            .get("tracks")
            .and_then(Value::as_array)
            .map(|tracks| {
                tracks
                    .iter()
                    .filter(|t| {
                        t.get("id")
                            .and_then(Value::as_u64)
                            .map(|id| ids.contains(&id))
                            .unwrap_or(false)
                    })
                    .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        self.suggestions.get_mut(&part).unwrap().status = SuggestionStatus::Accepted;
        staging::staging_log_decision(
            &self.staging_dir,
            part,
            version,
            SuggestionStatus::Accepted,
        )?;
        println!(
            "[accept] {part:?} v{version}: {} мс, треки {names:?}",
            ms.as_millis()
        );
        // автосейв: партия уже в сессии движка — файл должен это помнить.
        // Best-effort: контрактный ответ (импортировано) уже истинен; неудача
        // сохранения не откатывает его (следующий автосейв догонит).
        if let Err(e) = self.session_save().await {
            eprintln!("[accept] автосейв не удался (партия жива в памяти движка): {e}");
        }
        Ok(AcceptResult {
            imported_tracks: names,
        })
    }

    /// Контрактная команда: пометить версию отклонённой + запись в manifest
    /// (manifest-only: материализации нет).
    pub fn reject_part(&mut self, part: Part, version: u64) -> CoreResult<()> {
        let Some(s) = self.suggestions.get_mut(&part) else {
            return Err(CoreError::Tool {
                tool: part.mcp_tool().into(),
                message: format!("нет предложения для партии {}", part_str(part)),
            });
        };
        if s.version != version {
            return Err(CoreError::Tool {
                tool: part.mcp_tool().into(),
                message: format!("версия {version} не текущая (текущая {})", s.version),
            });
        }
        s.status = SuggestionStatus::Rejected;
        staging::staging_log_decision(
            &self.staging_dir,
            part,
            version,
            SuggestionStatus::Rejected,
        )?;
        Ok(())
    }

    // ----------------------------------------------- get_bus_state и пр. ----

    /// Контрактная команда: состояние DAW-сессии из движка (inspect full).
    /// Движок не подключён → engine: down, поля пустые (Screen 0).
    pub async fn get_bus_state(&mut self) -> BusState {
        let Some(engine) = self.engine.as_ref() else {
            return BusState {
                tempo: None,
                key_marker: None,
                tracks: vec![],
                engine: EngineState::Down,
                session_name: None,
            };
        };
        let Ok((_, v)) = call_logged(
            &mut self.bus_log,
            engine,
            "inspect_session",
            "get_bus_state",
            json!({"detail": "full"}),
            self.call_timeout,
        )
        .await
        else {
            return BusState {
                tempo: None,
                key_marker: None,
                tracks: vec![],
                engine: EngineState::Down,
                session_name: None,
            };
        };
        // tempo = МАССИВ событий темп-карты [{bpm, tick}] — берём последнее
        let tempo = v
            .get("tempo")
            .and_then(Value::as_array)
            .and_then(|a| a.last())
            .and_then(|e| e.get("bpm"))
            .and_then(Value::as_f64);
        // key-маркер — конвенция имени "Key: <тональность>" (adopt_loop)
        let key_marker = v.get("markers").and_then(Value::as_array).and_then(|ms| {
            ms.iter().rev().find_map(|m| {
                m.get("name")
                    .and_then(Value::as_str)
                    .filter(|n| n.starts_with("Key: "))
                    .map(|n| n["Key: ".len()..].trim().to_string())
            })
        });
        // компактная проекция треков (TS tracks: unknown[]) — с v0.2.2
        // несёт уровни микса для AI Mix Assistant (P-Mix groundwork)
        let tracks: Vec<Value> = v
            .get("tracks")
            .and_then(Value::as_array)
            .map(|ts| {
                ts.iter()
                    .map(|t| {
                        json!({
                            "id": t.get("id"),
                            "name": t.get("name"),
                            "kind": t.get("kind"),
                            "instrument": t.get("instrument"),
                            "volume_db": t.get("volume_db"),
                            "pan": t.get("pan"),
                            "mute": t.get("mute"),
                            "solo": t.get("solo"),
                            "clips": t.get("clips").and_then(Value::as_array).map(|cs| {
                                cs.iter().map(|c| json!({
                                    "start": c.get("start"),
                                    "end": c.get("end"),
                                    "notes": c.get("notes"),
                                })).collect::<Vec<_>>()
                            }).unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        BusState {
            tempo,
            key_marker,
            tracks,
            engine: EngineState::Up,
            session_name: v.get("name").and_then(Value::as_str).map(str::to_string),
        }
    }

    /// R5/C9 (правило №1 шины): файл вне workspace копируется в
    /// `staging/<subdir>/` (метка времени в имени — повторы не
    /// перетирают), внутри workspace возвращается как есть. Workspace
    /// выводится из расположения staging (в проде staging лежит внутри
    /// workspace — правило №1 того и требует).
    fn copy_into_workspace(&self, path: &Path, subdir: &str, tool: &str) -> CoreResult<PathBuf> {
        let in_workspace = self
            .staging_dir
            .parent()
            .map(|ws| path.starts_with(ws))
            .unwrap_or(false);
        if in_workspace {
            return Ok(path.to_path_buf());
        }
        self.ensure_staging()?;
        let dir = self.staging_dir.join(subdir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Tool {
            tool: tool.into(),
            message: format!("не создал {}: {e}", dir.display()),
        })?;
        let stem = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        let dest = dir.join(format!("{}_{}", now_ms(), stem));
        std::fs::copy(path, &dest).map_err(|e| CoreError::Tool {
            tool: tool.into(),
            message: format!(
                "файл вне workspace ({}) — копия в staging не удалась: {e}",
                path.display()
            ),
        })?;
        Ok(dest)
    }

    /// R5 (правило №1 шины для анализа bounce): см. copy_into_workspace.
    fn bounce_for_analysis(&self, path: &Path) -> CoreResult<PathBuf> {
        self.copy_into_workspace(path, "loops", "self_check")
    }

    /// Контрактная команда **Self-Check** (PRD §4): сравнить баунс с
    /// последним проанализированным лупом. Relative-key equivalence —
    /// правило №7 (A minor ≡ C major); темп допускает ×2/÷2 hat-lock
    /// (урок full-track v3: hat-секта на 60 BPM детектится как 120).
    /// Bounce вне workspace копируется в staging (R5, правило №1).
    pub async fn run_self_check(&mut self, bounce_path: &Path) -> CoreResult<SelfCheckReport> {
        let loop_xray = self.last_loop_xray.clone().ok_or_else(|| CoreError::Tool {
            tool: "run_self_check".into(),
            message: "нет эталона — сначала analyze_loop(loop.wav)".into(),
        })?;
        let bounce_file = self.bounce_for_analysis(bounce_path)?;
        // R1: чистый анализ баунса — эталон лупа не подменяется
        let bounce = self.analyze_report(&bounce_file, "run_self_check").await?;
        let key_match = keys::keys_match(&loop_xray.key, &bounce.key);
        let tempo_match = tempo_match(loop_xray.bpm, bounce.bpm);
        let lufs_delta = round2(bounce.lufs - loop_xray.lufs);
        let mut bands_delta = Map::new();
        for (name, v) in &bounce.bands {
            if let Some(base) = loop_xray.bands.get(name) {
                bands_delta.insert(name.clone(), json!(round2(v - base)));
            }
        }
        Ok(SelfCheckReport {
            key_match,
            tempo_match,
            lufs_delta,
            bands_delta: Value::Object(bands_delta),
            verdict: if key_match && tempo_match {
                "ok"
            } else {
                "fail"
            }
            .into(),
        })
    }

    /// **Эталон лупа после рестарта** (v0.4, C11): последний
    /// проанализированный луп из staging (`loop_ref.json`). `None` —
    /// луп ещё не анализировали (или запись битая): UI показывает
    /// empty-состояние «эталон сессии окна не хранится».
    pub fn loop_reference(&self) -> Option<crate::contract::LoopRef> {
        staging::loop_ref_read(&self.staging_dir)
    }

    /// Быстрая проверка живости слотов (Screen 0 «Разбудить движок»).
    /// ВНЕ ipc-контракта: снимок MCP-слотов шины для AI Dock/инспектора.
    pub async fn get_mcp_slots(&self) -> Value {
        let mut servers = Vec::new();
        for (slot, server) in [
            ("audio-analyzer", &self.audio_analyzer),
            ("midi-gen", &self.midi_gen),
        ] {
            let entry = match server {
                Some(s) => match s.tool_names().await {
                    Ok(tools) => json!({"slot": slot, "alive": true, "tools": tools}),
                    Err(e) => json!({"slot": slot, "alive": false, "error": e.to_string()}),
                },
                None => json!({"slot": slot, "alive": false,
                               "error": "не подключён (бинарь не найден или initialize не прошёл)"}),
            };
            servers.push(entry);
        }
        json!({"servers": servers})
    }

    // ------------------------------------------ Acceptance Rate (C7) ----

    /// **Статистика Acceptance Rate** (v0.3, C7): агрегаты манифеста
    /// стейджинга. Пустой манифест — нули и `rate: None`, без ошибки
    /// (панель показывает empty-состояние); rate — по решённым записям,
    /// консистентно со staging::acceptance_rate. Битый манифест отличим
    /// от пустого: `manifest_ok: false` (R4 — error-состояние панели).
    pub fn get_acceptance_stats(&self) -> crate::contract::AcceptanceStats {
        let (records, manifest_ok) = staging::staging_read_checked(&self.staging_dir);
        let accepted = records
            .iter()
            .filter(|r| r.decision == Some(SuggestionStatus::Accepted))
            .count() as u64;
        let rejected = records
            .iter()
            .filter(|r| r.decision == Some(SuggestionStatus::Rejected))
            .count() as u64;
        let decided = accepted + rejected;
        let rate = if decided == 0 {
            None
        } else {
            Some(round4(accepted as f64 / decided as f64))
        };
        let per_part = [Part::Bass, Part::Chords, Part::Drums]
            .into_iter()
            .map(|part| {
                let total = records.iter().filter(|r| r.suggestion.part == part).count() as u64;
                let accepted = records
                    .iter()
                    .filter(|r| {
                        r.suggestion.part == part && r.decision == Some(SuggestionStatus::Accepted)
                    })
                    .count() as u64;
                let rejected = records
                    .iter()
                    .filter(|r| {
                        r.suggestion.part == part && r.decision == Some(SuggestionStatus::Rejected)
                    })
                    .count() as u64;
                crate::contract::PartStats {
                    part,
                    total,
                    accepted,
                    rejected,
                }
            })
            .collect();
        crate::contract::AcceptanceStats {
            total: records.len() as u64,
            accepted,
            rejected,
            rate,
            manifest_ok,
            per_part,
        }
    }

    // --------------------------------- v0.4: свои дорожки (C9) ----

    /// **Импорт своих дорожек** (v0.4, C9): passthrough движковых
    /// `file.import_audio`/`file.import_midi` — свои .wav/.mid становятся
    /// дорожками сессии. Файл вне workspace копируется в
    /// `staging/imports/` (правило №1). Человек-import ≠ suggestion:
    /// staging-записей манифеста не создаёт, C7-статистику не трогает.
    /// Внимание: чужой .mid может нести темп — темп-карта сессии
    /// перезаписывается им (upstream #1702; наши партии чисты).
    pub async fn import_audio(&mut self, path: &Path) -> CoreResult<Value> {
        self.import_track(path, "file.import_audio", "import_audio")
            .await
    }

    /// **Импорт своих MIDI-дорожек** (v0.4, C9) — см. import_audio.
    pub async fn import_mid(&mut self, path: &Path) -> CoreResult<Value> {
        self.import_track(path, "file.import_midi", "import_mid")
            .await
    }

    async fn import_track(
        &mut self,
        path: &Path,
        engine_cmd: &str,
        facade_cmd: &str,
    ) -> CoreResult<Value> {
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: facade_cmd.into(),
            message: "движок SoundCraft не подключён (см. get_mcp_slots / Screen 0)".into(),
        })?;
        let file = self.copy_into_workspace(path, "imports", facade_cmd)?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            facade_cmd,
            json!({"command": engine_cmd,
                   "params": {"path": file.display().to_string()}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    // ---------------------------------------- Master-словарь (C12) ----

    /// **Вставить плагин в свободный слот** (v0.4.x, C12): passthrough
    /// `mix.insert`. Занятый слот — bounded-ошибка: движок молча ЗАМЕНЯЕТ
    /// плагин в занятом слоте (проба v0.20.1), различение «вставить vs
    /// править» остаётся в ядре (спека master §2). Ответ движка
    /// `{plugin, slot, track}` → контракт `{slot, params_applied}`.
    pub async fn insert_plugin(
        &mut self,
        track: &str,
        plugin: &str,
        slot: Option<u8>,
        params: Option<&std::collections::BTreeMap<String, Value>>,
    ) -> CoreResult<Value> {
        validate_plugin(plugin)?;
        if let Some(slot) = slot {
            insert_slot_bounded(slot)?;
        }
        let chains = self.chains_of(track, "insert_plugin").await?;
        if let Some(slot) = slot
            && chains.iter().any(|s| s.slot == json!(slot))
        {
            return Err(CoreError::Tool {
                tool: "insert_plugin".into(),
                message: format!(
                    "слот {slot} на {track:?} занят — для правки параметров используйте insert_params"
                ),
            });
        }
        let engine = self
            .engine
            .as_ref()
            .ok_or_else(|| engine_off("insert_plugin"))?;
        let mut plugin_params = json!({"track": track, "plugin": plugin});
        if let Some(slot) = slot {
            plugin_params["slot"] = json!(slot);
        }
        if let Some(params) = params {
            plugin_params["params"] = json!(params);
        }
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "insert_plugin",
            json!({"command": "mix.insert", "params": plugin_params}),
            self.call_timeout,
        )
        .await?;
        let slot_out = v.get("slot").cloned().unwrap_or(Value::Null);
        Ok(json!({
            "slot": slot_out,
            "params_applied": params.map(|m| json!(m)).unwrap_or(json!({})),
        }))
    }

    /// **Убрать плагин из слота** (v0.4.x, C12): passthrough
    /// `mix.insert_remove` (пустой слот — bounded-ошибка движка).
    pub async fn insert_remove(&mut self, track: &str, slot: u8) -> CoreResult<Value> {
        insert_slot_bounded(slot)?;
        let engine = self
            .engine
            .as_ref()
            .ok_or_else(|| engine_off("insert_remove"))?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "insert_remove",
            json!({"command": "mix.insert_remove",
                   "params": {"track": track, "slot": slot}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// **Bypass-тумблер слота** (v0.4.x, C12): A/B-прослушивание вставки.
    pub async fn insert_bypass(&mut self, track: &str, slot: u8, on: bool) -> CoreResult<Value> {
        insert_slot_bounded(slot)?;
        let engine = self
            .engine
            .as_ref()
            .ok_or_else(|| engine_off("insert_bypass"))?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "insert_bypass",
            json!({"command": "mix.insert_bypass",
                   "params": {"track": track, "slot": slot, "on": on}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// **Правка одной ручки слота** (v0.4.x, C12): passthrough
    /// `mix.insert_param`; пустой слот — bounded-ошибка движка.
    pub async fn insert_param(
        &mut self,
        track: &str,
        slot: u8,
        param: &str,
        value: f64,
    ) -> CoreResult<Value> {
        insert_slot_bounded(slot)?;
        let engine = self
            .engine
            .as_ref()
            .ok_or_else(|| engine_off("insert_param"))?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "insert_param",
            json!({"command": "mix.insert_param",
                   "params": {"track": track, "slot": slot, "param": param, "value": value}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// **Правка пачки ручек слота** (v0.4.x, C12): значения только
    /// числовые — движок отвергает не-числа, ядро проверяет раньше.
    pub async fn insert_params(
        &mut self,
        track: &str,
        slot: u8,
        params: &std::collections::BTreeMap<String, Value>,
    ) -> CoreResult<Value> {
        insert_slot_bounded(slot)?;
        params_numeric("insert_params", params)?;
        let engine = self
            .engine
            .as_ref()
            .ok_or_else(|| engine_off("insert_params"))?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "insert_params",
            json!({"command": "mix.insert_params",
                   "params": {"track": track, "slot": slot, "params": params}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// Цепь вставок трека из inspect (внутреннее для get_chains и
    /// occupancy-чека insert_plugin). Движок не жив — bounded.
    async fn chains_of(&mut self, track: &str, command: &str) -> CoreResult<Vec<InsertSlot>> {
        let engine = self.engine.as_ref().ok_or_else(|| engine_off(command))?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "inspect_session",
            command,
            json!({"detail": "full"}),
            self.call_timeout,
        )
        .await?;
        let t = v
            .get("tracks")
            .and_then(Value::as_array)
            .and_then(|ts| {
                ts.iter()
                    .find(|t| t.get("name").and_then(Value::as_str) == Some(track))
            })
            .ok_or_else(|| CoreError::Tool {
                tool: command.into(),
                message: format!("трек {track:?} не найден в сессии"),
            })?;
        Ok(t.get("inserts")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|s| InsertSlot {
                        slot: s.get("slot").cloned().unwrap_or(Value::Null),
                        plugin: s.get("plugin").and_then(Value::as_str).unwrap_or("").into(),
                        bypass: s.get("bypass").and_then(Value::as_bool).unwrap_or(false),
                        params: s.get("params").cloned().unwrap_or(Value::Null),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// **Цепь вставок трека** (v0.4.x, C12): verbatim-слоты из
    /// `session.inspect {full}` — источник pre-state для UI-журнала
    /// откатов (спека master §2: хранить дословно, урок C3).
    pub async fn get_chains(&mut self, track: &str) -> CoreResult<InsertChains> {
        let slots = self.chains_of(track, "get_chains").await?;
        Ok(InsertChains {
            track: track.into(),
            slots,
        })
    }

    /// **Предложения по живой сессии** (v0.4, C10): карточки из
    /// **Предложения микса** (v0.3, C8): композит штатных шагов — анализ
    /// bounce (LUFS + полосы, БЕЗ подмены эталона Self-Check) +
    /// `mix_snapshot` + эвристика v0 (`plan_mix_proposals`). Без эталона
    /// лупа — bounded-ошибка (тот же контракт, что export_track/loop).
    /// Эвристика честно скромная: confidence 0.5..0.75, человек решает.
    pub async fn mix_suggest(&mut self, bounce_path: &Path) -> CoreResult<MixSuggestions> {
        let loop_xray = self.last_loop_xray.clone().ok_or_else(|| CoreError::Tool {
            tool: "mix_suggest".into(),
            message: "нет эталона лупа — сначала analyze_loop(loop.wav)".into(),
        })?;
        // R6: движок проверяется ДО дорогого анализа баунса — engine down
        // отдаёт bounded-ошибку за миллисекунды, не за сотни
        let snapshot = self.mix_snapshot().await;
        if snapshot.get("engine") != Some(&json!("up")) {
            return Err(CoreError::Tool {
                tool: "mix_suggest".into(),
                message: "движок SoundCraft не подключён — снимок микса недоступен".into(),
            });
        }
        let bounce_file = self.bounce_for_analysis(bounce_path)?;
        let spectral = self
            .analyzer_text(&bounce_file, "spectral_features", "mix_suggest")
            .await?;
        let (bounce_lufs, bounce_true_peak) = ap::loudness_of(&spectral)?;
        let bounce_bands = ap::bands_of(&spectral)?;
        let tracks = tracks_from_snapshot(&snapshot);
        // R12: энергии полос — линейные (~1e-4); разница «в дБ» = 10·log10
        let mid_delta = bounce_bands
            .get("mid")
            .zip(loop_xray.bands.get("mid"))
            .map(|(b, l)| band_delta_db(*b, *l))
            .unwrap_or(0.0);
        // R7: отпечаток уровневого состояния, на котором считались
        // предложения, — apply_mix сверит с живым
        let fingerprint = mix_fingerprint(&snapshot);

        let stamp = now_ms();
        let suggestions = plan_mix_proposals(
            loop_xray.lufs,
            bounce_lufs,
            bounce_true_peak,
            mid_delta,
            &tracks,
        )
        .into_iter()
        .enumerate()
        .map(|(i, s)| MixProposal {
            id: format!("mix-{stamp}-{i}"),
            target: MixTarget {
                track_id: s.track_id,
                track_name: s.track_name,
            },
            kind: s.kind,
            current: MixCurrent {
                volume_db: s.current_volume_db,
                pan: s.current_pan,
            },
            proposed: MixProposed {
                delta_db: s.delta_db,
                pan: s.pan,
                plugin_params: None,
            },
            delta_display: s.delta_display,
            rationale: s.rationale,
            metrics: MixMetrics {
                lufs_delta: s.lufs_delta,
                band_delta: s.band_delta,
                true_peak: s.true_peak,
            },
            confidence: s.confidence,
            source: "l2t-core: mix_snapshot + analyzer compare".into(),
            fingerprint: Some(fingerprint.clone()),
            mode: MixSource::Bounce,
            grade: s.grade,
            slot: s.slot,
            plugin: s.plugin.clone(),
            subject: s.subject,
        })
        .collect();
        let mut targets = std::collections::BTreeMap::new();
        targets.insert("spotify".into(), round2(SPOTIFY_LUFS - bounce_lufs));
        targets.insert("apple".into(), round2(APPLE_LUFS - bounce_lufs));
        targets.insert("loop".into(), round2(loop_xray.lufs - bounce_lufs));
        Ok(MixSuggestions {
            mode: MixSource::Bounce,
            summary: Some(MixSummary {
                bounce_lufs: round2(bounce_lufs),
                loop_lufs: round2(loop_xray.lufs),
                targets,
            }),
            suggestions,
        })
    }

    /// **Предложения по живой сессии** (v0.4, C10): карточки из
    /// `mix_snapshot` — без bounce и без LUFS (его нет без bounce, и
    /// формулы не врут о данных: абсолютных MASTER/LUFS-карточек не
    /// рождается). Только относительное: разброс громкостей треков,
    /// скученность центра, mute/solo-диагностика. Предусловия: эталон
    /// лупа жив (C11 — иначе bounded) и движок поднят. Отпечаток R7
    /// ставится так же — устаревание защищено в обоих источниках.
    pub async fn mix_suggest_session(&mut self) -> CoreResult<MixSuggestions> {
        if self.loop_reference().is_none() {
            return Err(CoreError::Tool {
                tool: "mix_suggest_session".into(),
                message: "эталон сессии окна не хранится — переанализируй луп".into(),
            });
        }
        let snapshot = self.mix_snapshot().await;
        if snapshot.get("engine") != Some(&json!("up")) {
            return Err(CoreError::Tool {
                tool: "mix_suggest_session".into(),
                message: "движок SoundCraft не подключён — снимок микса недоступен".into(),
            });
        }
        let tracks = tracks_from_snapshot(&snapshot);
        let fingerprint = mix_fingerprint(&snapshot);
        let stamp = now_ms();
        let suggestions = plan_session_proposals(&tracks)
            .into_iter()
            .enumerate()
            .map(|(i, s)| MixProposal {
                id: format!("session-{stamp}-{i}"),
                target: MixTarget {
                    track_id: s.track_id,
                    track_name: s.track_name,
                },
                kind: s.kind,
                current: MixCurrent {
                    volume_db: s.current_volume_db,
                    pan: s.current_pan,
                },
                proposed: MixProposed {
                    delta_db: s.delta_db,
                    pan: s.pan,
                    plugin_params: None,
                },
                delta_display: s.delta_display,
                rationale: s.rationale,
                metrics: MixMetrics {
                    lufs_delta: None,
                    band_delta: None,
                    true_peak: None,
                },
                confidence: s.confidence,
                source: "l2t-core: живая сессия (mix_snapshot, по сессии)".into(),
                fingerprint: Some(fingerprint.clone()),
                mode: MixSource::Session,
                grade: s.grade,
                slot: s.slot,
                plugin: s.plugin.clone(),
                subject: s.subject,
            })
            .collect();
        Ok(MixSuggestions {
            mode: MixSource::Session,
            summary: None,
            suggestions,
        })
    }

    // ------------------------ Master-карточки (v0.4.x, спека master) ----

    /// **Предложения мастера** (спека ui-mastering-v0 §3/§4/§5): карточки
    /// цепи по замеру субъекта. Честность по построению: RULE-карточки —
    /// арифметика LUFS/TP (conf не рисуется — 1.0 как маркер), GUESS —
    /// суждения из соотношений спектра/динамики (conf 0.35–0.6). Субъект
    /// loop_track — метрики из файла эталона (C11; луп обязан быть
    /// дорожкой), master — bounce сессии. Занятость слотов учитывается
    /// через C12 chains: модуль уже в цепи — карточка правки его ручек
    /// (pre-state UI снимает при примене, §2), нет — вставка.
    pub async fn master_suggest(
        &mut self,
        subject: MasterSubject,
        target: Option<MasterTarget>,
        track_hint: Option<&str>,
    ) -> CoreResult<MixSuggestions> {
        let snapshot = self.mix_snapshot().await;
        if snapshot.get("engine") != Some(&json!("up")) {
            return Err(CoreError::Tool {
                tool: "master_suggest".into(),
                message: "движок SoundCraft не подключён — снимок микса недоступен".into(),
            });
        }
        let tracks = tracks_from_snapshot(&snapshot);
        let fingerprint = mix_fingerprint(&snapshot);

        // Метрики субъекта — один spectral-замер analyzer (LUFS/TP/полосы/
        // crest); эталон Self-Check не трогаем (R1).
        let (subject_track, metrics) = match subject {
            MasterSubject::LoopTrack => {
                let reference = self.loop_reference().ok_or_else(|| CoreError::Tool {
                    tool: "master_suggest".into(),
                    message: "эталон сессии окна не хранится — переанализируй луп".into(),
                })?;
                let path = std::path::PathBuf::from(&reference.loop_path);
                let track = resolve_loop_track(track_hint, &tracks, &path)?;
                let spectral = self
                    .analyzer_text(&path, "spectral_features", "master_suggest")
                    .await?;
                (track, master_metrics(&spectral)?)
            }
            MasterSubject::Master => {
                // bounce мастера во временный файл workspace (правило №1),
                // замер — и файл сразу стираем: карточки несут цифры
                self.ensure_staging()?;
                let bounce = self
                    .staging_dir
                    .join(format!("master-bounce-{}.wav", now_ms()));
                let engine = self
                    .engine
                    .as_ref()
                    .ok_or_else(|| engine_off("master_suggest"))?;
                let bounced =
                    bounce_to(&mut self.bus_log, engine, &bounce, false, self.call_timeout).await;
                let measured = match bounced {
                    Ok(_) => self
                        .analyzer_text(&bounce, "spectral_features", "master_suggest")
                        .await
                        .and_then(|s| master_metrics(&s)),
                    Err(e) => Err(e),
                };
                let _ = std::fs::remove_file(&bounce);
                let metrics = measured?;
                let master = tracks
                    .iter()
                    .find(|t| t.kind == "master")
                    .cloned()
                    .ok_or_else(|| CoreError::Tool {
                        tool: "master_suggest".into(),
                        message: "в сессии нет мастер-шины — собери проект: прими партии в Rack"
                            .into(),
                    })?;
                (master, metrics)
            }
        };
        // Полосы эталона — основание TONAL (спека §4.3): живой эталон X-Ray,
        // если есть; нет — TONAL не рождается (данные управляют UI, §0.6),
        // остальные карточки от эталона не зависят.
        let loop_bands = self.last_loop_xray.as_ref().map(|x| x.bands.clone());

        // Цель RULE-гейна: платформа либо эталон лупа (спека §3/§4)
        let goal_lufs = match (subject, target) {
            (_, None | Some(MasterTarget::Bypass)) => None,
            (_, Some(MasterTarget::Spotify)) => Some(SPOTIFY_LUFS),
            (_, Some(MasterTarget::Apple)) => Some(APPLE_LUFS),
            // луп сам себе цель — дельта нулевая, GAIN честно молчит
            (MasterSubject::LoopTrack, Some(MasterTarget::Loop)) => Some(metrics.lufs),
            (MasterSubject::Master, Some(MasterTarget::Loop)) => Some(
                self.last_loop_xray
                    .as_ref()
                    .map(|x| x.lufs)
                    .ok_or_else(|| CoreError::Tool {
                        tool: "master_suggest".into(),
                        message: "цель loop: нет эталона лупа — сначала analyze_loop(loop.wav)"
                            .into(),
                    })?,
            ),
        };
        let chains = self
            .chains_of(&subject_track.name, "master_suggest")
            .await?;
        let stamp = now_ms();
        let suggestions = plan_master_cards(
            subject,
            goal_lufs,
            &subject_track,
            &metrics,
            loop_bands.as_ref(),
            &chains,
        )
        .into_iter()
        .enumerate()
        .map(|(i, s)| MixProposal {
            id: format!("master-{stamp}-{i}"),
            target: MixTarget {
                track_id: s.track_id,
                track_name: s.track_name.clone(),
            },
            kind: s.kind,
            current: MixCurrent {
                volume_db: s.current_volume_db,
                pan: s.current_pan,
            },
            proposed: MixProposed {
                delta_db: s.delta_db,
                pan: s.pan,
                plugin_params: s.plugin_params.clone(),
            },
            delta_display: s.delta_display,
            rationale: s.rationale,
            metrics: MixMetrics {
                lufs_delta: s.lufs_delta,
                band_delta: s.band_delta,
                true_peak: s.true_peak,
            },
            confidence: s.confidence,
            source: "l2t-core: мастер-замер (analyzer + цепи движка)".into(),
            fingerprint: Some(fingerprint.clone()),
            mode: MixSource::Master,
            grade: s.grade,
            slot: s.slot,
            plugin: s.plugin.clone(),
            subject: s.subject,
        })
        .collect();
        Ok(MixSuggestions {
            mode: MixSource::Master,
            summary: None,
            suggestions,
        })
    }

    /// **Применить предложения** (v0.3, C8): каждое — ровно один mix_*-вызов
    /// через фасады ядра (спека §0.5). master_target/phase_check не
    /// применяются (первый — ссылка на P-Master экспорт); неудача одного
    /// предложения не мешает остальным — честный {applied, failed}.
    pub async fn apply_mix(&mut self, proposals: &[MixProposal]) -> MixApplyResult {
        let mut out = MixApplyResult {
            applied: Vec::new(),
            failed: Vec::new(),
        };
        // R7 (v0.3.1): защита от устаревания — предложения считались на
        // снимке mix_suggest; если микс менялся после (ручные гейны/mute,
        // импорт), применять их к устаревшей картине нельзя. Живой
        // отпечаток — один inspect на батч; движок не жив → сверка
        // невозможна, дальше честные per-item ошибки mix_*.
        let live_fp = if proposals.iter().any(|p| p.fingerprint.is_some()) {
            let snapshot = self.mix_snapshot().await;
            if snapshot.get("engine") == Some(&json!("up")) {
                Some(mix_fingerprint(&snapshot))
            } else {
                None
            }
        } else {
            None
        };
        for p in proposals {
            if let (Some(expected), Some(actual)) = (p.fingerprint.as_deref(), live_fp.as_deref())
                && expected != actual
            {
                out.failed.push(MixFailed {
                    id: p.id.clone(),
                    error: "снимок устарел — микс менялся после mix_suggest; \
                            запустите mix_suggest заново"
                        .into(),
                });
                continue;
            }
            let attempt = match p.kind {
                MixProposalKind::GainBalance => match p.proposed.delta_db {
                    Some(db) => self
                        .mix_volume(Some(&[p.target.track_id]), None, Some(db))
                        .await
                        .map(|result| {
                            (
                                "mix.volume".to_string(),
                                json!({"tracks": [p.target.track_id], "delta_db": db}),
                                result,
                            )
                        }),
                    None => Err(bounded_apply(&p.id, "gain_balance без delta_db")),
                },
                MixProposalKind::PanSplit => match p.proposed.pan {
                    Some(pan) => {
                        self.mix_pan(Some(&[p.target.track_id]), pan)
                            .await
                            .map(|result| {
                                (
                                    "mix.pan".to_string(),
                                    json!({"tracks": [p.target.track_id], "pan": pan}),
                                    result,
                                )
                            })
                    }
                    None => Err(bounded_apply(&p.id, "pan_split без pan")),
                },
                // Мастер-карточки (спека master §0.2/§2) — ровно одна
                // слот-операция: занятый слот — правка ручек (insert_params,
                // pre-state UI снимает при примене), свободный/без слота —
                // вставка (движок сам выберет свободный слот).
                kind @ (MixProposalKind::CeilingLimit
                | MixProposalKind::TonalShape
                | MixProposalKind::ShelfSub
                | MixProposalKind::GlueCompress) => {
                    match (p.plugin.as_deref(), p.proposed.plugin_params.as_ref()) {
                        (Some(plugin), Some(params)) => {
                            let track = p.target.track_name.clone();
                            match p.slot {
                                Some(slot) => self
                                    .insert_params(&track, slot, params)
                                    .await
                                    .map(|v| {
                                        (
                                            "mix.insert_params".to_string(),
                                            json!({"track": track, "slot": slot, "params": params}),
                                            v,
                                        )
                                    }),
                                None => self
                                    .insert_plugin(&track, plugin, None, Some(params))
                                    .await
                                    .map(|v| {
                                        (
                                            "mix.insert".to_string(),
                                            json!({"track": track, "plugin": plugin, "params": params}),
                                            v,
                                        )
                                    }),
                            }
                        }
                        (plugin, has_params) => Err(bounded_apply(
                            &p.id,
                            &format!(
                                "слотовая карточка {} без модуля цепи или ручек \
                                 (plugin: {plugin:?}, plugin_params заданы: {})",
                                serde_json::to_value(kind).unwrap_or_default(),
                                has_params.is_some()
                            ),
                        )),
                    }
                }
                kind => Err(bounded_apply(
                    &p.id,
                    &format!(
                        "{} не применяется через apply_mix (карточка-ссылка/диагностика)",
                        serde_json::to_value(kind).unwrap_or_default()
                    ),
                )),
            };
            match attempt {
                Ok((command, params, result)) => out.applied.push(MixApplied {
                    id: p.id.clone(),
                    command,
                    params,
                    result,
                }),
                Err(e) => out.failed.push(MixFailed {
                    id: p.id.clone(),
                    error: e.to_string(),
                }),
            }
        }
        out
    }

    pub async fn health(&self) -> Value {
        json!({"ok": self.audio_analyzer.is_some() || self.midi_gen.is_some()})
    }

    // --------------------------------------------- P-Mix groundwork v0 ----

    /// Служебный вызов mix-команды движка. Методы вне ipc-контракта
    /// (кандидаты v0.3 — см. docs/ipc-contract.md): Фронтенд подключит их
    /// после bump; ответы движка проходят насквозь (passthrough), ошибки
    /// bounded, журнал шины пишет вызовы как mix_volume/mix_pan/…
    async fn mix_command(
        &mut self,
        facade_cmd: &str,
        engine_cmd: &str,
        params: Value,
    ) -> CoreResult<Value> {
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "mix_assistant".into(),
            message: "движок SoundCraft не подключён (см. get_mcp_slots / Screen 0)".into(),
        })?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            facade_cmd,
            json!({"command": engine_cmd, "params": params}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// Граница относительного гейна (R8): apply_mix принимает proposals от
    /// UI без разбора — граница стоит копейки и защищает движок от бешеной
    /// дельты. Значение клампится, а не отвергается: фасад низкоуровневый.
    pub const MIX_DELTA_DB_LIMIT: f64 = 24.0;

    /// **Громкость треков** (P-Mix groundwork): абсолют `db` (−144..12)
    /// или относительный `delta_db` (кламп |дельта| ≤ 24, R8) — ровно одно
    /// из двух. Треки — id из `mix_snapshot`/`get_bus_state`; без `tracks`
    /// — семантика движка (все/выделенные).
    pub async fn mix_volume(
        &mut self,
        tracks: Option<&[u64]>,
        db: Option<f64>,
        delta_db: Option<f64>,
    ) -> CoreResult<Value> {
        match (db, delta_db) {
            (Some(db), None) => {
                if !(-144.0..=12.0).contains(&db) {
                    return Err(CoreError::Tool {
                        tool: "mix_volume".into(),
                        message: format!("db должен быть −144..12, получил {db}"),
                    });
                }
                self.mix_command(
                    "mix_volume",
                    "mix.volume",
                    mix_gain_params(tracks, "db", db),
                )
                .await
            }
            (None, Some(delta_db)) => {
                let delta_db = delta_db.clamp(-Self::MIX_DELTA_DB_LIMIT, Self::MIX_DELTA_DB_LIMIT);
                self.mix_command(
                    "mix_volume",
                    "mix.volume",
                    mix_gain_params(tracks, "delta_db", delta_db),
                )
                .await
            }
            _ => Err(CoreError::Tool {
                tool: "mix_volume".into(),
                message: "ровно одно из db / delta_db".into(),
            }),
        }
    }

    /// **Панорама треков** (P-Mix groundwork): −1..1.
    pub async fn mix_pan(&mut self, tracks: Option<&[u64]>, pan: f64) -> CoreResult<Value> {
        if !(-1.0..=1.0).contains(&pan) {
            return Err(CoreError::Tool {
                tool: "mix_pan".into(),
                message: format!("pan должен быть −1..1, получил {pan}"),
            });
        }
        self.mix_command("mix_pan", "mix.pan", mix_gain_params(tracks, "pan", pan))
            .await
    }

    /// **Mute треков** (P-Mix groundwork): A/B-проверки, диагностика
    /// маскировки.
    pub async fn mix_mute(&mut self, tracks: Option<&[u64]>, on: bool) -> CoreResult<Value> {
        self.mix_command("mix_mute", "mix.mute", mix_switch_params(tracks, on))
            .await
    }

    /// **Solo треков** (P-Mix groundwork): послушать партию отдельно.
    pub async fn mix_solo(&mut self, tracks: Option<&[u64]>, on: bool) -> CoreResult<Value> {
        self.mix_command("mix_solo", "mix.solo", mix_switch_params(tracks, on))
            .await
    }

    /// **Снимок уровней микса** (P-Mix groundwork, вне ipc-контракта):
    /// `session.inspect` → по треку {id, name, kind, volume_db, pan, mute,
    /// solo}. Движок не подключён/не отвечает → engine: down, tracks: [].
    pub async fn mix_snapshot(&mut self) -> Value {
        let Some(engine) = self.engine.as_ref() else {
            return json!({"engine": "down", "tracks": []});
        };
        let Ok((_, v)) = call_logged(
            &mut self.bus_log,
            engine,
            "inspect_session",
            "mix_snapshot",
            json!({"detail": "summary"}),
            self.call_timeout,
        )
        .await
        else {
            return json!({"engine": "down", "tracks": []});
        };
        let tracks: Vec<Value> = v
            .get("tracks")
            .and_then(Value::as_array)
            .map(|ts| ts.iter().map(mix_track_level).collect())
            .unwrap_or_default();
        json!({"engine": "up", "tracks": tracks})
    }

    /// **Рабочая сессия пользователя** (зазор №1 спайка, ратифицировано):
    /// если файл существует — `open_session`, иначе — `new_session` (имя =
    /// стем файла: open всегда берёт стем, факт спайка) + немедленный
    /// `save_session`, чтобы файл существовал с первого запуска. Путь
    /// запоминается — автосейв после adopt/accept пишет в него.
    pub async fn session_open_or_create(&mut self, path: &Path) -> CoreResult<Value> {
        if path
            .extension()
            .is_none_or(|e| e != "scraft" && e != "scraftz")
        {
            return Err(CoreError::Tool {
                tool: "session".into(),
                message: format!(
                    "ожидал .scraft/.scraftz, получил {}: расширение сессии обязательно",
                    path.display()
                ),
            });
        }
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "session".into(),
            message: "движок SoundCraft не подключён".into(),
        })?;
        let v = if path.is_file() {
            let (_, v) = call_logged(
                &mut self.bus_log,
                engine,
                "open_session",
                "session_open",
                json!({"path": path.display().to_string()}),
                self.call_timeout,
            )
            .await?;
            println!("[session] открыта {}: {}", path.display(), v);
            v
        } else {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "cockpit".into());
            let (_, _) = call_logged(
                &mut self.bus_log,
                engine,
                "new_session",
                "session_new",
                json!({"name": stem, "sample_rate": 44100, "template": "blank"}),
                self.call_timeout,
            )
            .await?;
            let (_, sv) = call_logged(
                &mut self.bus_log,
                engine,
                "save_session",
                "session_save",
                json!({"path": path.display().to_string()}),
                self.call_timeout,
            )
            .await?;
            println!("[session] создана {} ({sv})", path.display());
            json!({"created": true, "name": stem, "path": path.display().to_string()})
        };
        self.session_path = Some(path.to_path_buf());
        Ok(v)
    }

    /// Сохранить рабочую сессию (без сессии — no-op с пометкой).
    pub async fn session_save(&mut self) -> CoreResult<Value> {
        let Some(path) = self.session_path.clone() else {
            return Ok(json!({"saved": false, "reason": "рабочая сессия не открыта"}));
        };
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "save_session".into(),
            message: "движок SoundCraft не подключён".into(),
        })?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "save_session",
            "session_save",
            json!({"path": path.display().to_string()}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// Путь рабочей сессии (для Tauri-слоя и отчётов).
    pub fn session_path(&self) -> Option<&Path> {
        self.session_path.as_deref()
    }

    /// **Экспорт трека из окна** («Save WAV», принцип владельца: трек уходит
    /// напрямую из приложения): bounce сессии движком в путь экспорта.
    /// Default: `<export-dir>/l2t-export-<время>.wav`, где export-dir =
    /// env L2T_EXPORT_DIR или `<workspace>/export` (внутри automation-roots —
    /// правило №1). С целью громкости (Mastering Targets, контракт v0.2.2)
    /// к отчёту движка добавляется блок `mastering`: платформенная цель
    /// (spotify/apple) либо громкость исходного лупа (v0.3 reference-
    /// matching, эталон X-Ray от analyze_loop); при достаточном запасе
    /// по пику цель достигается точным гейном — см. `export_mastered`.
    /// Сессию движка экспорт не меняет.
    pub async fn export_track(
        &mut self,
        output_path: Option<&Path>,
        target: MasterTarget,
    ) -> CoreResult<ExportTrackOutput> {
        let path = match output_path {
            Some(p) => p.to_path_buf(),
            None => {
                let dir = crate::config::resolve_export_dir();
                create_dir(&dir, "export_track")?;
                let stamp = now_ms();
                dir.join(match target {
                    MasterTarget::Bypass => format!("l2t-export-{stamp}.wav"),
                    _ => format!("l2t-export-{}-{stamp}.wav", target.as_str()),
                })
            }
        };
        if let Some(parent) = path.parent() {
            create_dir(parent, "export_track")?;
        }
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "export_track".into(),
            message: "движок SoundCraft не подключён".into(),
        })?;
        // Цель громкости: платформенные константы либо эталон лупа
        // (v0.3 reference-matching — эталон X-Ray уже ставит analyze_loop).
        let target_lufs = match target {
            MasterTarget::Bypass => None,
            MasterTarget::Loop => Some(self.last_loop_xray.as_ref().map(|x| x.lufs).ok_or_else(
                || CoreError::Tool {
                    tool: "export_track".into(),
                    message: "нет эталона лупа — сначала analyze_loop(loop.wav)".into(),
                },
            )?),
            t => t.target_lufs(),
        };
        let engine_config = self.engine_config.clone();
        let (report, mastered) = match target_lufs {
            None => (
                bounce_to(&mut self.bus_log, engine, &path, false, self.call_timeout).await?,
                None,
            ),
            Some(target_lufs) => {
                let (report, applied, silent) = export_mastered(
                    &mut self.bus_log,
                    engine,
                    engine_config.as_ref(),
                    &path,
                    target_lufs,
                    self.call_timeout,
                )
                .await?;
                (report, Some((applied, silent)))
            }
        };
        // повторная проверка анализатором: вердикт — по независимому замеру
        let mastering = match (target_lufs, mastered) {
            (Some(target_lufs), Some((applied, silent))) => {
                let (achieved_lufs, measured_by) = match self.measure_lufs(&path).await {
                    Some(lufs) => (lufs, LoudnessSource::Analyzer),
                    None => (report.lufs, LoudnessSource::Engine),
                };
                Some(mastering_report(
                    target_lufs,
                    applied,
                    achieved_lufs,
                    silent,
                    measured_by,
                ))
            }
            _ => None,
        };
        let output = ExportTrackOutput {
            path: path.display().to_string(),
            seconds: report.seconds,
            lufs: report.lufs,
            peak_db: report.peak_db,
            true_peak_db: report.true_peak_db,
            target,
            mastering,
        };
        println!(
            "[export] {} ({:.2} с): {:.2} LUFS, пик {:.2} dBFS{}",
            path.display(),
            output.seconds,
            output.lufs,
            output.peak_db,
            output
                .mastering
                .as_ref()
                .map(|m| format!(
                    ", mastering {}",
                    serde_json::to_string(m).unwrap_or_default()
                ))
                .unwrap_or_default()
        );
        Ok(output)
    }

    /// Bounce сессии движком (`file.bounce_mix`) — правило №5: ядро
    /// оркестрирует, не синтезирует. Путь — внутри automation-roots.
    pub async fn bounce_engine(&mut self, path: &Path) -> CoreResult<Value> {
        let engine = self.engine.as_ref().ok_or_else(|| CoreError::Tool {
            tool: "file.bounce_mix".into(),
            message: "движок SoundCraft не подключён".into(),
        })?;
        let (_, v) = call_logged(
            &mut self.bus_log,
            engine,
            "execute",
            "bounce_engine",
            json!({"command": "file.bounce_mix",
                   "params": {"path": path.display().to_string(), "format": "wav"}}),
            self.call_timeout,
        )
        .await?;
        Ok(v)
    }

    /// Превью-партии: оффлайн-рендер staging-.mid в WAV сайдкаром FluidSynth
    /// (правило №5: ядро не синтезирует, только оркестрирует; фронт
    /// проигрывает готовый WAV). Не входит в ipc-контракт v0.1 — внутренний
    /// метод ядра для двухступенчатой аудиции (§10.2).
    pub async fn render_preview(&self, mid_path: &Path) -> CoreResult<PathBuf> {
        crate::preview::render_preview(mid_path).await
    }

    /// Забрать накопленный журнал шины (источник Tauri-события bus_log).
    pub fn take_bus_log(&mut self) -> Vec<BusLog> {
        self.bus_log.drain(..).collect()
    }

    pub fn staging_dir(&self) -> &Path {
        &self.staging_dir
    }

    /// Грейсфулл-шатдаун всех серверов шины.
    pub async fn shutdown(self) {
        if let Some(s) = self.audio_analyzer {
            s.shutdown().await;
        }
        if let Some(s) = self.midi_gen {
            s.shutdown().await;
        }
    }

    /// Текущее предложение партии (источник события suggestion_updated).
    pub fn suggestion(&self, part: Part) -> Option<&Suggestion> {
        self.suggestions.get(&part)
    }

    // ------------------------------------------------------- внутреннее ----

    /// R14: восстановить suggestions из манифеста стейджинга — по каждой
    /// партии последняя версия со статусом из решения (accepted/rejected/
    /// без решения → generated). Нумерация продолжается с манифеста:
    /// generate_part после рестарта даёт версию N+1, regenerate/accept/
    /// reject работают без «нет предложения».
    fn restore_suggestions(&mut self) {
        let records = staging::staging_read(&self.staging_dir);
        for part in [Part::Bass, Part::Chords, Part::Drums] {
            if let Some(record) = records
                .iter()
                .filter(|r| r.suggestion.part == part)
                .max_by_key(|r| r.suggestion.version)
            {
                let mut suggestion = record.suggestion.clone();
                suggestion.status = match record.decision {
                    Some(SuggestionStatus::Accepted) => SuggestionStatus::Accepted,
                    Some(SuggestionStatus::Rejected) => SuggestionStatus::Rejected,
                    _ => SuggestionStatus::Generated,
                };
                self.suggestions.insert(part, suggestion);
            }
        }
    }

    fn ensure_staging(&self) -> CoreResult<()> {
        std::fs::create_dir_all(&self.staging_dir).map_err(|e| CoreError::Tool {
            tool: "staging".into(),
            message: format!("не создал {}: {e}", self.staging_dir.display()),
        })
    }
}

/// Стереть прежние key-маркеры (конвенция «Key: …») перед добавлением
/// нового: повторный adopt_loop не копит дубли. Ошибки отдельных удалений
/// не фатальны (маркер мог исчезнуть). Свободная функция: log и engine —
/// разные поля фасада (disjoint borrows).
async fn delete_stale_key_markers(
    log: &mut VecDeque<BusLog>,
    engine: &BusServer,
    keep: &str,
    timeout: Duration,
) {
    let Ok((_, insp)) = call_logged(
        log,
        engine,
        "inspect_session",
        "adopt_loop",
        json!({"detail": "full"}),
        timeout,
    )
    .await
    else {
        return;
    };
    let stale: Vec<u64> = insp
        .get("markers")
        .and_then(Value::as_array)
        .map(|ms| {
            ms.iter()
                .filter_map(|m| {
                    let id = m.get("id").and_then(Value::as_u64)?;
                    let name = m.get("name").and_then(Value::as_str)?;
                    (name.starts_with("Key: ") && name != keep).then_some(id)
                })
                .collect()
        })
        .unwrap_or_default();
    for id in stale {
        let _ = call_logged(
            log,
            engine,
            "execute",
            "adopt_loop",
            json!({"command": "markers.delete", "params": {"id": id}}),
            timeout,
        )
        .await;
    }
}

/// Потолок пика нормализации движка (`file.bounce_mix {normalize}`), dBFS.
const PEAK_CEILING_DBFS: f64 = -0.1;

/// Отчёт движка о bounce (`file.bounce_mix`) — форма контракт-теста движка.
#[derive(Debug, Clone, PartialEq)]
struct BounceReport {
    seconds: f64,
    lufs: f64,
    peak_db: f64,
    true_peak_db: f64,
}

/// Bounce сессии движком в `path`. Сессию не меняет: экспорт читает её,
/// а не редактирует.
async fn bounce_to(
    log: &mut VecDeque<BusLog>,
    engine: &BusServer,
    path: &Path,
    normalize: bool,
    timeout: Duration,
) -> CoreResult<BounceReport> {
    let (_, v) = call_logged(
        log, engine, "execute", "export_track",
        json!({"command": "file.bounce_mix",
               "params": {"path": path.display().to_string(), "format": "wav", "normalize": normalize}}),
        timeout,
    )
    .await?;
    bounce_report(&v)
}

/// Разбор отчёта движка: пропавшее или нечисловое поле — bounded-ошибка,
/// никаких выдуманных значений.
fn bounce_report(v: &Value) -> CoreResult<BounceReport> {
    let number = |key: &str| {
        v.get(key)
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite())
            .ok_or_else(|| CoreError::Tool {
                tool: "file.bounce_mix".into(),
                message: format!("в отчёте bounce нет числа «{key}»: {v}"),
            })
    };
    Ok(BounceReport {
        seconds: number("seconds")?,
        lufs: number("lufs")?,
        peak_db: number("peak_db")?,
        true_peak_db: number("true_peak_db")?,
    })
}

/// Экспорт с целью громкости (Mastering Targets, v0.2.2). Контур: сырой
/// bounce в соседний временный файл → решение (`plan_mastering`) → файл
/// как есть, normalize-потолок по пику либо точный гейн scratch-сессией.
/// Возвращает отчёт о финальном файле, применённый шаг и признак тишины.
async fn export_mastered(
    log: &mut VecDeque<BusLog>,
    engine: &BusServer,
    engine_config: Option<&ServerConfig>,
    path: &Path,
    target_lufs: f64,
    timeout: Duration,
) -> CoreResult<(BounceReport, MasteringApplied, bool)> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "l2t-export".into());
    let raw = path.with_file_name(format!(".{stem}.l2t-raw-{}.wav", now_ms()));
    let outcome = async {
        let first = bounce_to(log, engine, &raw, false, timeout).await?;
        let silent = first.lufs <= SILENCE_LUFS;
        match plan_mastering(first.lufs, first.peak_db, target_lufs) {
            MasteringPlan::Untouched => {
                std::fs::rename(&raw, path).map_err(|e| CoreError::Tool {
                    tool: "export_track".into(),
                    message: format!("не перенёс {} в {}: {e}", raw.display(), path.display()),
                })?;
                Ok((first, MasteringApplied::Untouched, silent))
            }
            MasteringPlan::Normalize => {
                let report = bounce_to(log, engine, path, true, timeout).await?;
                Ok((report, MasteringApplied::Normalized, silent))
            }
            MasteringPlan::Gain(gain_db) => {
                let gained = match engine_config {
                    Some(cfg) => scratch_gain(log, engine, cfg, &raw, path, gain_db, timeout).await,
                    None => Err(CoreError::Tool {
                        tool: "export_track".into(),
                        message: "нет конфига движка для служебной scratch-сессии".into(),
                    }),
                };
                match gained {
                    Ok(report) => Ok((report, MasteringApplied::Gain, silent)),
                    // точный гейн — лучшая попытка: без него честно отдаём
                    // сырой bounce (контрактный ответ остаётся истинным)
                    Err(e) => {
                        eprintln!("[export] точный гейн не удался ({e}); экспорт без обработки");
                        std::fs::rename(&raw, path).map_err(|err| CoreError::Tool {
                            tool: "export_track".into(),
                            message: format!(
                                "не перенёс {} в {}: {err}",
                                raw.display(),
                                path.display()
                            ),
                        })?;
                        Ok((first, MasteringApplied::Untouched, silent))
                    }
                }
            }
        }
    }
    .await;
    // сырой bounce — промежуточный файл; после rename его уже нет
    let _ = std::fs::remove_file(&raw);
    outcome
}

/// Точный гейн до цели (v0.2.2, рецепт из разведки): второй процесс
/// движка с теми же roots поднимает служебную scratch-сессию, импортирует
/// сырой bounce, применяет `mix.volume delta_db` на импортированном треке
/// и рендерит финальный файл. Рабочую сессию пользователя не трогает;
/// scratch-сессия живёт в памяти и не сохраняется.
async fn scratch_gain(
    log: &mut VecDeque<BusLog>,
    engine: &BusServer,
    engine_config: &ServerConfig,
    src: &Path,
    dst: &Path,
    gain_db: f64,
    timeout: Duration,
) -> CoreResult<BounceReport> {
    // частота сессии — из рабочей сессии, чтобы импорт лёг без ресемплинга
    let (_, insp) = call_logged(
        log,
        engine,
        "inspect_session",
        "export_track",
        json!({"detail": "summary"}),
        timeout,
    )
    .await?;
    let sample_rate = insp
        .get("sample_rate")
        .and_then(Value::as_i64)
        .unwrap_or(48_000);
    let scratch = BusServer::connect(engine_config.clone()).await?;
    let outcome = async {
        let name = format!("l2t-gain-{}", now_ms());
        call_logged(
            log,
            &scratch,
            "new_session",
            "export_track",
            json!({"name": name, "sample_rate": sample_rate, "template": "blank"}),
            timeout,
        )
        .await?;
        let (_, imported) = call_logged(
            log,
            &scratch,
            "import_audio",
            "export_track",
            json!({"path": src.display().to_string()}),
            timeout,
        )
        .await?;
        let track = imported
            .get("imported")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|e| e.get("track"))
            .and_then(Value::as_u64)
            .ok_or_else(|| CoreError::Tool {
                tool: "export_track".into(),
                message: format!("в ответе import_audio нет трека: {imported}"),
            })?;
        call_logged(
            log,
            &scratch,
            "execute",
            "export_track",
            json!({"command": "mix.volume",
                   "params": {"tracks": [track], "delta_db": round2(gain_db)}}),
            timeout,
        )
        .await?;
        bounce_to(log, &scratch, dst, false, timeout).await
    }
    .await;
    scratch.shutdown().await;
    outcome
}

/// Решение по цели для bounce с измерениями `lufs`/`peak`. Громкость
/// линейно следует чистому гейну (сверено на демо-сессии движка), запас
/// громкости ограничен потолком пика, поэтому решение известно до рендера:
/// хватает запаса — точный гейн до цели; не хватает — normalize-потолок.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MasteringPlan {
    /// Файл остаётся как есть.
    Untouched,
    /// Peak-normalize движком (максимум громкости, ниже цели).
    Normalize,
    /// Точный гейн, дБ (положительный — подъём, отрицательный — ослабление).
    Gain(f64),
}

fn plan_mastering(lufs: f64, peak: f64, target_lufs: f64) -> MasteringPlan {
    // тише гейта EBU R128 громкости нет
    if lufs <= SILENCE_LUFS {
        return MasteringPlan::Untouched;
    }
    let needed = target_lufs - lufs;
    // цель уже достигнута
    if needed.abs() < 0.05 {
        return MasteringPlan::Untouched;
    }
    // пики выше безопасного потолка снимаются всегда, цель ни при чём
    if peak > PEAK_CEILING_DBFS {
        return MasteringPlan::Normalize;
    }
    let headroom = PEAK_CEILING_DBFS - peak;
    if needed > 0.0 {
        if headroom < 0.05 {
            // пик уже на потолке — громче некуда
            MasteringPlan::Untouched
        } else if needed > headroom {
            // запаса до цели не хватает: максимум громкости, дальше лимитер
            MasteringPlan::Normalize
        } else {
            MasteringPlan::Gain(needed)
        }
    } else {
        // ослабление до цели — без ограничений
        MasteringPlan::Gain(needed)
    }
}

/// Отчёт по цели из измерений финального файла.
fn mastering_report(
    target_lufs: f64,
    applied: MasteringApplied,
    achieved_lufs: f64,
    silent: bool,
    measured_by: LoudnessSource,
) -> MasteringReport {
    let achieved_lufs = round2(achieved_lufs);
    let delta = round2(target_lufs - achieved_lufs);
    let verdict = if silent {
        MasteringVerdict::Silent
    } else if delta.abs() <= ON_TARGET_LU {
        MasteringVerdict::OnTarget
    } else if delta > 0.0 {
        MasteringVerdict::BelowTarget
    } else {
        MasteringVerdict::AboveTarget
    };
    MasteringReport {
        target_lufs,
        applied,
        achieved_lufs,
        delta,
        verdict,
        measured_by,
    }
}

fn create_dir(dir: &Path, tool: &str) -> CoreResult<()> {
    std::fs::create_dir_all(dir).map_err(|e| CoreError::Tool {
        tool: tool.into(),
        message: format!("не создал {}: {e}", dir.display()),
    })
}

// ------------------------------------------------- Mix Assistant (C8) ----

/// Уровни одного трека из снимка (планировщику достаточно плоского вида).
#[derive(Debug, Clone)]
struct TrackLevel {
    id: u64,
    name: String,
    kind: String,
    volume_db: Option<f64>,
    /// Пан в моно-семантике: первый элемент массива snapshot'а.
    pan: Option<f64>,
    mute: bool,
    solo: bool,
}

/// Эффективный пан из массива движка (R11): моно `[v]` — само значение;
/// стерео `[L, R]` — середина пары, поэтому симметричный `[-1, 1]` (стерео
/// без смещения) читается как ЦЕНТР, а не «жёстко влево» по первому
/// элементу — иначе pan-split недостижим на стерео-треках.
fn effective_pan(arr: &[Value]) -> Option<f64> {
    match arr {
        [only] => only.as_f64(),
        [l, r, ..] => Some((l.as_f64()? + r.as_f64()?) / 2.0),
        _ => None,
    }
}

/// Разница энергий полосы «в дБ» (R12): энергии линейные (~1e-4), поэтому
/// `10·log10(bounce/reference)`; нулевая полоса с любой стороны — дельта
/// не определена, сигнала нет (0.0).
fn band_delta_db(bounce: f64, reference: f64) -> f64 {
    if bounce > 0.0 && reference > 0.0 {
        round2(10.0 * (bounce / reference).log10())
    } else {
        0.0
    }
}

/// Каталог встроенных плагинов движка 0.20.1 (разведка №8 §2, 29 шт).
/// Дрейф версий ловится движком: неизвестный id всё равно вернёт
/// bounded-ошибку; каталог здесь — ранняя честная валидация.
pub const PLUGIN_CATALOG: &[&str] = &[
    "eq_1band",
    "eq_7band",
    "compressor",
    "expander_gate",
    "de_esser",
    "maximizer",
    "channel_strip",
    "room_reverb",
    "plate_reverb",
    "auto_pan",
    "chorus",
    "flanger",
    "phaser",
    "ring_mod",
    "saturator",
    "lofi",
    "rectifier",
    "subharmonic",
    "pitch_shifter",
    "time_shift",
    "gain",
    "trim",
    "invert",
    "dc_offset_removal",
    "signal_generator",
    "dither",
    "subtractive_synth",
    "drum_synth",
    "sampler",
];

/// Слот числовой 0..9 (буквенные a..j и instrument-слот движка в v0 не
/// покрываются контрактом).
fn insert_slot_bounded(slot: u8) -> CoreResult<()> {
    if slot > 9 {
        return Err(CoreError::Tool {
            tool: "insert".into(),
            message: format!("слот должен быть 0..9, получил {slot}"),
        });
    }
    Ok(())
}

/// Значения params — только числа: движок отвергает не-числа, ядро
/// проверяет раньше с внятным текстом.
fn params_numeric(
    tool: &str,
    params: &std::collections::BTreeMap<String, serde_json::Value>,
) -> CoreResult<()> {
    for (k, v) in params {
        if v.as_f64().is_none() {
            return Err(CoreError::Tool {
                tool: tool.into(),
                message: format!("параметр {k:?} должен быть числом (движок отвергает не-числа)"),
            });
        }
    }
    Ok(())
}

fn validate_plugin(plugin: &str) -> CoreResult<()> {
    if !PLUGIN_CATALOG.contains(&plugin) {
        return Err(CoreError::Tool {
            tool: "insert_plugin".into(),
            message: format!(
                "плагин {plugin:?} не в каталоге движка ({} встроенных, см. PLUGIN_CATALOG)",
                PLUGIN_CATALOG.len()
            ),
        });
    }
    Ok(())
}

fn engine_off(tool: &str) -> CoreError {
    CoreError::Tool {
        tool: tool.into(),
        message: "движок SoundCraft не подключён (см. get_mcp_slots / Screen 0)".into(),
    }
}

/// Отпечаток уровневого состояния микса (v0.3.1, R7 — защита apply_mix
/// от устаревания): детерминированный хеш проекции tracks — id, имя,
/// тип, громкость, пан (семантика effective_pan), mute, solo — по
/// возрастанию id. Любое изменение уровней/мутов/состава треков (ручные
/// гейны, mute, импорт) меняет отпечаток; порядок треков — нет. Хеш
/// сессионный (DefaultHasher, std): достаточно — предложения волатильны
/// в рамках сессии кокпита (спека §6).
fn mix_fingerprint(snapshot: &Value) -> String {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut tracks: Vec<&Value> = snapshot
        .get("tracks")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    tracks.sort_by_key(|t| t.get("id").and_then(Value::as_u64).unwrap_or(0));
    hasher.write_u64(tracks.len() as u64);
    for t in tracks {
        hasher.write_u64(t.get("id").and_then(Value::as_u64).unwrap_or(0));
        for key in ["name", "kind"] {
            let v = t.get(key).and_then(Value::as_str).unwrap_or("");
            hasher.write(v.as_bytes());
            hasher.write_u8(0xFF); // разделитель строк
        }
        // числа: 0 = поля нет, 1 = значение (биты), 2 = ноль (и −0.0 —
        // тот же код, чтобы движковый −0.0 не рожал ложный «устарел»)
        for value in [
            t.get("volume_db").and_then(Value::as_f64),
            t.get("pan")
                .and_then(Value::as_array)
                .and_then(|a| effective_pan(a)),
        ] {
            match value {
                Some(v) if v != 0.0 => {
                    hasher.write_u8(1);
                    hasher.write_u64(v.to_bits());
                }
                Some(_) => hasher.write_u8(2),
                None => hasher.write_u8(0),
            }
        }
        hasher.write_u8(t.get("mute").and_then(Value::as_bool).unwrap_or(false) as u8);
        hasher.write_u8(t.get("solo").and_then(Value::as_bool).unwrap_or(false) as u8);
    }
    format!("{:016x}", hasher.finish())
}

/// Разбор проекции mix_snapshot в типы планировщика; битый элемент —
/// пропускается (снимок движка может меняться между вызовами).
fn tracks_from_snapshot(snapshot: &Value) -> Vec<TrackLevel> {
    snapshot
        .get("tracks")
        .and_then(Value::as_array)
        .map(|ts| {
            ts.iter()
                .filter_map(|t| {
                    Some(TrackLevel {
                        id: t.get("id")?.as_u64()?,
                        name: t.get("name")?.as_str()?.to_string(),
                        kind: t.get("kind")?.as_str()?.to_string(),
                        volume_db: t.get("volume_db").and_then(Value::as_f64),
                        pan: t
                            .get("pan")
                            .and_then(Value::as_array)
                            .and_then(|a| effective_pan(a)),
                        mute: t.get("mute").and_then(Value::as_bool).unwrap_or(false),
                        solo: t.get("solo").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Семя предложения — всё, кроме id (его назначает mix_suggest/master_suggest).
#[derive(Debug, Clone, PartialEq)]
struct MixSeed {
    kind: MixProposalKind,
    track_id: u64,
    track_name: String,
    current_volume_db: Option<f64>,
    current_pan: Option<f64>,
    delta_db: Option<f64>,
    pan: Option<f64>,
    delta_display: String,
    rationale: String,
    lufs_delta: Option<f64>,
    band_delta: Option<f64>,
    true_peak: Option<f64>,
    confidence: f64,
    /// Сорт честности (мастеринг §5): миксовые карточки — суждения.
    grade: ProposalGrade,
    /// Слот правки (мастеринг): Some(n) — insert_params, None — вставка.
    slot: Option<u8>,
    /// Модуль цепи (мастеринг): maximizer / eq_7band / compressor.
    plugin: Option<String>,
    /// Ручки модуля (мастеринг): правило insert_params — только числа.
    plugin_params: Option<std::collections::BTreeMap<String, Value>>,
    /// Субъект карточки (мастеринг): loop_track / master.
    subject: Option<MasterSubject>,
}

/// Эвристика живой сессии (v0.4, C10 — детерминированная, без LUFS:
/// LUFS есть только у bounce, и формулы не врут о данных):
/// 1) разброс громкостей нет-мастер треков ≥ 6 дБ — гейн-предложение
///    аутлаеру (дальше всех от медианы) в сторону медианы;
/// 2) в центре ≥ 2 нет-мастер треков — pan_split громчейшему
///    (сторона по чётности id, как в bounce-ветке);
/// 3) mute/solo-диагностика — факт из снимка, высокий confidence:
///    заглушенный трек / активный solo (слышна только эта партия).
fn plan_session_proposals(tracks: &[TrackLevel]) -> Vec<MixSeed> {
    let mut seeds = Vec::new();
    let non_master: Vec<&TrackLevel> = tracks.iter().filter(|t| t.kind != "master").collect();

    // 1) разброс громкостей (медиана по слышимым громкостям)
    let mut vols: Vec<f64> = non_master.iter().filter_map(|t| t.volume_db).collect();
    vols.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if vols.len() >= 2 {
        let spread = round2(vols[vols.len() - 1] - vols[0]);
        let median = vols[(vols.len() - 1) / 2];
        if spread >= 6.0 {
            let outlier =
                non_master
                    .iter()
                    .fold(None::<&TrackLevel>, |acc, t| match (acc, t.volume_db) {
                        (None, Some(_)) => Some(t),
                        (Some(best), Some(v)) => {
                            let db = best.volume_db.unwrap_or(0.0);
                            if (db - median).abs() < (v - median).abs() {
                                Some(t)
                            } else {
                                acc
                            }
                        }
                        _ => acc,
                    });
            if let Some(t) = outlier {
                let v = t.volume_db.unwrap_or(median);
                let delta = round2(median - v);
                if delta.abs() >= 0.5 {
                    seeds.push(MixSeed {
                        kind: MixProposalKind::GainBalance,
                        track_id: t.id,
                        track_name: t.name.clone(),
                        current_volume_db: t.volume_db,
                        current_pan: t.pan,
                        delta_db: Some(delta),
                        pan: None,
                        delta_display: format!("{delta:+.1} дБ"),
                        rationale: format!(
                            "разброс громкостей {spread:.1} дБ по {} трекам: {} дальше всех от медианы {median:.1} дБ",
                            vols.len(),
                            t.name
                        ),
                        lufs_delta: None,
                        band_delta: None,
                        true_peak: None,
                        confidence: round2(
                            (0.5 + 0.05 * spread.min(5.0)).min(0.75),
                        ),
                        grade: ProposalGrade::Guess,
                        slot: None,
                        plugin: None,
                        plugin_params: None,
                        subject: None,
                    });
                }
            }
        }
    }

    // 2) скученность центра: ≥ 2 центральных нет-мастер треков
    let center: Vec<&TrackLevel> = non_master
        .iter()
        .copied()
        .filter(|t| t.pan.map(|p| p.abs() < 0.05).unwrap_or(false))
        .collect();
    if center.len() >= 2 {
        let loudest = center
            .iter()
            .fold(None::<&TrackLevel>, |acc, t| match (acc, t.volume_db) {
                (None, _) => Some(t),
                (Some(best), Some(v)) => match best.volume_db {
                    Some(a) if a >= v => acc,
                    _ => Some(t),
                },
                _ => acc,
            });
        if let Some(t) = loudest {
            let pan = if t.id % 2 == 0 { 0.4 } else { -0.4 };
            let side = if pan < 0.0 { "L" } else { "R" };
            seeds.push(MixSeed {
                kind: MixProposalKind::PanSplit,
                track_id: t.id,
                track_name: t.name.clone(),
                current_volume_db: t.volume_db,
                current_pan: t.pan,
                delta_db: None,
                pan: Some(pan),
                delta_display: format!("центр → {side} {:.1}", pan.abs()),
                rationale: format!(
                    "центр скучен: {} треков без пана в живой сессии",
                    center.len()
                ),
                lufs_delta: None,
                band_delta: None,
                true_peak: None,
                confidence: 0.5,
                grade: ProposalGrade::Guess,
                slot: None,
                plugin: None,
                plugin_params: None,
                subject: None,
            });
        }
    }

    // 3) mute/solo-диагностика: факт из снимка (confidence высокий)
    for t in &non_master {
        if t.mute {
            seeds.push(MixSeed {
                kind: MixProposalKind::MuteCheck,
                track_id: t.id,
                track_name: t.name.clone(),
                current_volume_db: t.volume_db,
                current_pan: t.pan,
                delta_db: None,
                pan: None,
                delta_display: "заглушён".into(),
                rationale: "трек заглушен в живой сессии — проверь, задумано ли".into(),
                lufs_delta: None,
                band_delta: None,
                true_peak: None,
                confidence: 0.9,
                grade: ProposalGrade::Guess,
                slot: None,
                plugin: None,
                plugin_params: None,
                subject: None,
            });
        }
        if t.solo {
            seeds.push(MixSeed {
                kind: MixProposalKind::MuteCheck,
                track_id: t.id,
                track_name: t.name.clone(),
                current_volume_db: t.volume_db,
                current_pan: t.pan,
                delta_db: None,
                pan: None,
                delta_display: "solo".into(),
                rationale: "solo активен — слышна только эта партия".into(),
                lufs_delta: None,
                band_delta: None,
                true_peak: None,
                confidence: 0.9,
                grade: ProposalGrade::Guess,
                slot: None,
                plugin: None,
                plugin_params: None,
                subject: None,
            });
        }
    }
    seeds
}

/// Эвристика v0 (детерминированная, честно скромная):
/// 1) гейн-баланс мастера по LUFS-разнице «луп − микс» (порог 0.5 дБ),
///    confidence = 0.5 + 0.05·|дельта|, потолок 0.75; подъём ограничен
///    запасом по пику (R2): гейн дальше — лимитер, в rationale честно;
/// 2) разворот стерео — когда в центре ≥2 нет-мастер треков и mid-полоса
///    микса на ≥3 дБ громче лупа; кандидат — громчейший из центральных,
///    сторона по чётности id (детерминизм без рандома), confidence 0.5.
fn plan_mix_proposals(
    loop_lufs: f64,
    bounce_lufs: f64,
    bounce_true_peak: f64,
    mid_delta: f64,
    tracks: &[TrackLevel],
) -> Vec<MixSeed> {
    let mut seeds = Vec::new();
    let delta = round2(loop_lufs - bounce_lufs);
    if delta.abs() >= 0.5
        && let Some(master) = tracks.iter().find(|t| t.kind == "master")
    {
        let dir = if delta > 0.0 {
            "тише"
        } else {
            "громче"
        };
        // R2: подъём ограничен запасом по пику (потолок −0.1 dBTP) —
        // дальше нужен лимитер, не гейн; пишем это в rationale честно.
        let headroom = PEAK_CEILING_DBFS - bounce_true_peak;
        let mut note = String::new();
        let mut effective = delta;
        if delta > 0.0 && delta > headroom {
            // R13: без хвостового разделителя — rationale однострочный
            note = format!("запас по пику {headroom:.1} дБ — нужен лимитер, не гейн");
            effective = headroom.max(0.0);
        }
        let effective = round2(effective);
        if effective.abs() >= 0.05 {
            let base = format!(
                "микс на {:.1} дБ {dir} лупа (LUFS {bounce_lufs:.1} против {loop_lufs:.1})",
                delta.abs()
            );
            let rationale = if note.is_empty() {
                base
            } else {
                format!("{base}; {note}")
            };
            seeds.push(MixSeed {
                kind: MixProposalKind::GainBalance,
                track_id: master.id,
                track_name: master.name.clone(),
                current_volume_db: master.volume_db,
                current_pan: master.pan,
                delta_db: Some(effective),
                pan: None,
                delta_display: format!("{effective:+.1} дБ"),
                rationale,
                lufs_delta: Some(delta),
                band_delta: None,
                true_peak: Some(bounce_true_peak),
                confidence: round2((0.5 + 0.05 * delta.abs().min(5.0)).min(0.75)),
                grade: ProposalGrade::Guess,
                slot: None,
                plugin: None,
                plugin_params: None,
                subject: None,
            });
        }
    }
    let center: Vec<&TrackLevel> = tracks
        .iter()
        .filter(|t| t.kind != "master" && t.pan.map(|p| p.abs() < 0.05).unwrap_or(false))
        .collect();
    if center.len() >= 2 && mid_delta >= 3.0 {
        let loudest = center.iter().fold(None::<&TrackLevel>, |acc, t| match acc {
            None => Some(t),
            Some(best) => match (best.volume_db, t.volume_db) {
                (Some(a), Some(b)) if a < b => Some(t),
                _ => acc,
            },
        });
        if let Some(t) = loudest {
            let pan = if t.id % 2 == 0 { 0.4 } else { -0.4 };
            let side = if pan < 0.0 { "L" } else { "R" };
            seeds.push(MixSeed {
                kind: MixProposalKind::PanSplit,
                track_id: t.id,
                track_name: t.name.clone(),
                current_volume_db: t.volume_db,
                current_pan: t.pan,
                delta_db: None,
                pan: Some(pan),
                delta_display: format!("центр → {side} {:.1}", pan.abs()),
                rationale: format!(
                    "центр скучен: {} треков без пана, Δ mid {mid_delta:+.1} дБ против лупа",
                    center.len()
                ),
                lufs_delta: None,
                band_delta: Some(round2(mid_delta)),
                true_peak: None,
                confidence: 0.5,
                grade: ProposalGrade::Guess,
                slot: None,
                plugin: None,
                plugin_params: None,
                subject: None,
            });
        }
    }
    seeds
}

// -------------------------- Master-карточки: планер (спека master §5) ----

/// Границы честности мастера (спека ui-mastering-v0 §5).
/// RULE: пик выше потолка −1.0 dBTP — арифметика, не вкус.
const MASTER_CEILING_DBTP: f64 = -1.0;
/// Потолок, который ставим максимайзеру (спека §3: «ceiling −1.0»).
const MASTER_CEILING_VALUE: f64 = -1.0;
/// GUESS TONAL: полоса отличается от лупа на ≥ 3 дБ (спека §4.3: «+4.4 dB
/// разрыв»); conf 0.45–0.6.
const TONAL_GAP_DB: f64 = 3.0;
/// GUESS SHELF/SUB: суб-бас громче медианы остальных полос на ≥ 3 дБ
/// (спека §3: «в 2.3× медианы остальных»); conf 0.35–0.5.
const SHELF_SUB_GAP_DB: f64 = 3.0;
/// GUESS GLUE: crest ≥ 12 дБ — удары торчат над телом; conf 0.4–0.5.
const GLUE_CREST_DB: f64 = 12.0;

/// Замер субъекта мастеринга из spectral-отчёта analyzer: LUFS/TP, полосы,
/// crest/lra (основание GLUE). Пропавший crest/lra — не ошибка: GLUE тогда
/// не рождается (данные управляют UI, спека §0.6).
struct MasterMetrics {
    lufs: f64,
    true_peak: f64,
    crest: Option<f64>,
    lra: Option<f64>,
    bands: std::collections::BTreeMap<String, f64>,
}

fn master_metrics(spectral: &str) -> CoreResult<MasterMetrics> {
    let (lufs, true_peak) = ap::loudness_of(spectral)?;
    Ok(MasterMetrics {
        lufs,
        true_peak,
        crest: ap::crest_of(spectral).ok(),
        lra: ap::loudness_range_of(spectral).ok(),
        bands: ap::bands_of(spectral)?,
    })
}

/// Трек-субъект сценария 1 (спека §3): луп обязан быть дорожкой. Явное имя
/// из входа приоритетно; без него — резолв по имени файла эталона (drop-
/// развилка называет трек файлом). Нет — bounded с подсказкой спеки.
fn resolve_loop_track(
    hint: Option<&str>,
    tracks: &[TrackLevel],
    loop_path: &Path,
) -> CoreResult<TrackLevel> {
    let non_master: Vec<&TrackLevel> = tracks.iter().filter(|t| t.kind != "master").collect();
    if let Some(hint) = hint {
        return non_master
            .iter()
            .find(|t| t.name == hint)
            .map(|t| (*t).clone())
            .ok_or_else(|| CoreError::Tool {
                tool: "master_suggest".into(),
                message: format!("трек {hint:?} не найден в сессии — луп добавлен дорожкой?"),
            });
    }
    let stem = loop_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    non_master
        .iter()
        .find(|t| !stem.is_empty() && t.name.to_lowercase().contains(&stem))
        .map(|t| (*t).clone())
        .ok_or_else(|| CoreError::Tool {
            tool: "master_suggest".into(),
            message: "луп не добавлен дорожкой — добавь луп дорожкой (drop-развилка), \
                      чтобы цепь могла его обрабатывать"
                .into(),
        })
}

/// Полоса анализатора → ручка полки eq_7band (разведка №8 §2: ручки
/// low_shelf_{freq,gain,q} …). Неизвестная полоса → None: карточка не
/// рождается, командуем только существующими ручками.
fn shelf_knob_for_band(band: &str) -> Option<&'static str> {
    match band {
        "sub_bass" | "bass" => Some("low_shelf_gain"),
        "low_mid" => Some("low_mid_gain"),
        "mid" => Some("mid_gain"),
        "upper_mid" => Some("high_mid_gain"),
        "presence" | "brilliance" => Some("high_shelf_gain"),
        _ => None,
    }
}

/// Занятость слота модулем (спека §2.4: занятый слот — не блокер, а
/// карточка правки): числовой слот 0..9 с этим плагином. Буквенные слоты
/// движка (a..j) контрактом не покрываются — правку не предлагаем.
fn occupied_numeric_slot(chains: &[InsertSlot], plugin: &str) -> Option<u8> {
    chains
        .iter()
        .find(|s| s.plugin == plugin && s.slot.as_u64().is_some_and(|n| n <= 9))
        .and_then(|s| s.slot.as_u64().map(|n| n as u8))
}

/// Разрыв «суб-бас против медианы остальных полос» в дБ (спека §3:
/// нормированный профиль собственного спектра). Нули/нехватка полос —
/// None: сравнивать нечего, карточка не рождается.
fn sub_median_gap_db(bands: &std::collections::BTreeMap<String, f64>) -> Option<f64> {
    let sub = bands.get("sub_bass").copied()?;
    let mut others: Vec<f64> = bands
        .iter()
        .filter(|(name, _)| name.as_str() != "sub_bass")
        .map(|(_, v)| *v)
        .collect();
    if others.is_empty() || sub <= 0.0 {
        return None;
    }
    others.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = others[others.len() / 2];
    if median <= 0.0 {
        return None;
    }
    Some(round2(10.0 * (sub / median).log10()))
}

/// Медиана чисел; чётная длина — середина двух средних. Пусто — None.
fn median_of(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    })
}

/// Планер мастер-карточек (спека ui-mastering-v0 §5 — таблица рождения):
/// чистая функция над замером субъекта и цепями движка. Порядок = сигнальный
/// порядок цепи: GAIN → CEILING → полка → GLUE. HPF-мусор отдельной карточкой
/// не рождается (§5: вторая карточка на тот же факт = шум).
fn plan_master_cards(
    subject: MasterSubject,
    goal_lufs: Option<f64>,
    track: &TrackLevel,
    m: &MasterMetrics,
    loop_bands: Option<&std::collections::BTreeMap<String, f64>>,
    chains: &[InsertSlot],
) -> Vec<MixSeed> {
    let mut seeds = Vec::new();
    let subject_word = match subject {
        MasterSubject::LoopTrack => "луп",
        MasterSubject::Master => "микс",
    };

    // Гейн карточки GAIN — нужен секции CEILING: подъём гейна поднимает и
    // пик, потолок проверяется на проекции.
    let mut gain_effective = 0.0f64;

    // 1) GAIN (RULE): громкость до цели платформы/лупа; подъём ограничен
    // запасом по пику (R2), дожим выше цели не предлагаем (спека §8).
    if let Some(goal) = goal_lufs {
        let delta = round2(goal - m.lufs);
        if delta.abs() >= 0.5 {
            let headroom = PEAK_CEILING_DBFS - m.true_peak;
            let mut note = String::new();
            let mut effective = delta;
            if delta > 0.0 && delta > headroom {
                note = if round2(m.true_peak + headroom.max(0.0)) > MASTER_CEILING_DBTP {
                    "запас по пику мал — гейн ограничен; пик после подъёма выше \
                     потолка −1.0 — нужен лимитер (карточка ceiling)"
                        .into()
                } else {
                    "запас по пику мал — гейн ограничен, дальше лимитер/ceiling".into()
                };
                effective = headroom.max(0.0);
            }
            let effective = round2(effective);
            if effective.abs() >= 0.05 {
                gain_effective = effective;
                let dir = if delta > 0.0 {
                    "тише"
                } else {
                    "громче"
                };
                let mut rationale = format!(
                    "{subject_word} на {:.1} дБ {dir} цели ({:.1} против {:.1} LUFS)",
                    delta.abs(),
                    m.lufs,
                    goal
                );
                if !note.is_empty() {
                    rationale.push_str("; ");
                    rationale.push_str(&note);
                }
                seeds.push(MixSeed {
                    kind: MixProposalKind::GainBalance,
                    track_id: track.id,
                    track_name: track.name.clone(),
                    current_volume_db: track.volume_db,
                    current_pan: track.pan,
                    delta_db: Some(effective),
                    pan: None,
                    delta_display: format!("{effective:+.1} дБ"),
                    rationale,
                    lufs_delta: Some(delta),
                    band_delta: None,
                    true_peak: Some(round2(m.true_peak)),
                    // RULE: это арифметика — conf не рисуется (спека §5),
                    // 1.0 остаётся маркером «считано, не угадано»
                    confidence: 1.0,
                    grade: ProposalGrade::Rule,
                    slot: None,
                    plugin: None,
                    plugin_params: None,
                    subject: Some(subject),
                });
            }
        }
    }

    // 2) CEILING (RULE): пик после карточки GAIN (проекция TP + гейн —
    // ограниченный запасом подъём иначе оставил бы −0.1 dBFS без лимитера)
    // выше −1.0 dBTP — maximizer ceiling −1.0; модуль уже в цепи — карточка
    // правки его ручки (спека §2.4, rationale честно называет предмет),
    // нет — вставка.
    let projected_tp = round2(m.true_peak + gain_effective);
    if projected_tp > MASTER_CEILING_DBTP {
        let slot = occupied_numeric_slot(chains, "maximizer");
        let peak_word = if gain_effective > 0.0 {
            "пик после подъёма гейна"
        } else {
            "пик"
        };
        let rationale = match slot {
            Some(slot) => format!(
                "{peak_word} {projected_tp:.1} выше потолка −1.0: на {} стоит maximizer \
                 (слот {slot}) — предлагаю его ceiling, а не второй лимитер",
                track.name
            ),
            None => format!(
                "{peak_word} {projected_tp:.1} выше потолка −1.0: вставить maximizer с ceiling \
                 {MASTER_CEILING_VALUE:.1} (запас по пику)"
            ),
        };
        let mut params = std::collections::BTreeMap::new();
        params.insert("ceiling".to_string(), json!(MASTER_CEILING_VALUE));
        seeds.push(MixSeed {
            kind: MixProposalKind::CeilingLimit,
            track_id: track.id,
            track_name: track.name.clone(),
            current_volume_db: track.volume_db,
            current_pan: track.pan,
            delta_db: None,
            pan: None,
            delta_display: "потолок → −1.0 dBTP".into(),
            rationale,
            lufs_delta: None,
            band_delta: None,
            true_peak: Some(round2(m.true_peak)),
            confidence: 1.0,
            grade: ProposalGrade::Rule,
            slot,
            plugin: Some("maximizer".into()),
            plugin_params: Some(params),
            subject: Some(subject),
        });
    }

    // 3) полка: TONAL (мастер, GUESS 0.45–0.6 — разрыв к лупу) либо
    // SHELF/SUB (луп, GUESS 0.35–0.5 — суб против медианы своих полос)
    match subject {
        MasterSubject::Master => {
            if let Some(loop_bands) = loop_bands {
                // разрывы микса к лупу по общим полосам: gap = 10·log10(микс/луп)
                let gaps: Vec<(&str, f64)> = m
                    .bands
                    .iter()
                    .filter_map(|(name, v)| {
                        loop_bands
                            .get(name)
                            .map(|l| (name.as_str(), band_delta_db(*v, *l)))
                    })
                    .collect();
                // Громкость — не тональность: микс, в целом громче лупа,
                // «громче лупа» в каждой полосе примерно на одну величину —
                // это факт для GAIN, а не для полки. Основание карточки —
                // отклонение полосы от типичного сдвига уровня (медианы
                // разрывов; менее трёх общих полос — сам разрыв).
                let typical = if gaps.len() >= 3 {
                    median_of(gaps.iter().map(|g| g.1).collect())
                } else {
                    None
                };
                let mut shapes: Vec<(&str, f64, f64)> = gaps
                    .iter()
                    .map(|(band, gap)| (*band, *gap, round2(gap - typical.unwrap_or(0.0))))
                    .collect();
                shapes.sort_by(|a, b| {
                    b.2.abs()
                        .partial_cmp(&a.2.abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                if let Some((band, gap, shape_gap)) = shapes.first()
                    && shape_gap.abs() >= TONAL_GAP_DB
                    && let Some(knob) = shelf_knob_for_band(band)
                {
                    // Четверть разрыва, кламп ±3 дБ: суждение подаёт
                    // направление, A/B решает. Знак — к лупу: полоса микса
                    // громче лупа (shape_gap > 0) — срез; миксу не хватает
                    // (shape_gap < 0) — подъём (спека §4.3: «миксу не хватает
                    // суб-баса относительно лупа (+4.4 dB разрыв): low_shelf
                    // +1.0 dB»).
                    let knob_delta = round2(-shape_gap * 0.25).clamp(-3.0, 3.0);
                    if knob_delta.abs() >= 0.5 {
                        let dir = if *shape_gap > 0.0 {
                            "громче"
                        } else {
                            "тише"
                        };
                        let slot = occupied_numeric_slot(chains, "eq_7band");
                        let mut params = std::collections::BTreeMap::new();
                        params.insert(knob.to_string(), json!(knob_delta));
                        let mut rationale =
                            format!("спектр к лупу: {band} {dir} на {:.1} дБ", shape_gap.abs());
                        if let Some(typical) = typical.filter(|t| t.abs() >= 0.5) {
                            rationale.push_str(&format!(
                                " (к лупу {gap:+.1} дБ при типичном сдвиге уровня \
                                 {typical:+.1})"
                            ));
                        }
                        rationale.push_str(&format!(" — полка {knob} {knob_delta:+.1} дБ"));
                        seeds.push(MixSeed {
                            kind: MixProposalKind::TonalShape,
                            track_id: track.id,
                            track_name: track.name.clone(),
                            current_volume_db: track.volume_db,
                            current_pan: track.pan,
                            delta_db: None,
                            pan: None,
                            delta_display: format!("{knob} {knob_delta:+.1} дБ"),
                            rationale,
                            lufs_delta: None,
                            band_delta: Some(*shape_gap),
                            true_peak: None,
                            confidence: round2((0.45 + shape_gap.abs() * 0.02).min(0.6)),
                            grade: ProposalGrade::Guess,
                            slot,
                            plugin: Some("eq_7band".into()),
                            plugin_params: Some(params),
                            subject: Some(subject),
                        });
                    }
                }
            }
        }
        MasterSubject::LoopTrack => {
            if let Some(gap) = sub_median_gap_db(&m.bands)
                && gap >= SHELF_SUB_GAP_DB
            {
                // cut: суб перекачан относительно тела (спека §3: «low_shelf
                // −1.5 dB — суб перекачан»); 40 % разрыва, кламп −3..−0.5
                let knob_delta = round2(-gap * 0.4).clamp(-3.0, -0.5);
                let slot = occupied_numeric_slot(chains, "eq_7band");
                let mut params = std::collections::BTreeMap::new();
                params.insert("low_shelf_gain".to_string(), json!(knob_delta));
                seeds.push(MixSeed {
                    kind: MixProposalKind::ShelfSub,
                    track_id: track.id,
                    track_name: track.name.clone(),
                    current_volume_db: track.volume_db,
                    current_pan: track.pan,
                    delta_db: None,
                    pan: None,
                    delta_display: format!("low_shelf {knob_delta:+.1} дБ"),
                    rationale: format!(
                        "из твоего же лупа: суб-бас на {gap:.1} дБ громче медианы \
                         остальных полос — полка low_shelf {knob_delta:+.1} дБ"
                    ),
                    lufs_delta: None,
                    band_delta: Some(gap),
                    true_peak: None,
                    confidence: round2((0.35 + gap * 0.03).min(0.5)),
                    grade: ProposalGrade::Guess,
                    slot,
                    plugin: Some("eq_7band".into()),
                    plugin_params: Some(params),
                    subject: Some(subject),
                });
            }
        }
    }

    // 4) GLUE (GUESS 0.4–0.5): высокий crest — компрессор 2:1 mix 40 %
    if let Some(crest) = m.crest.filter(|c| *c >= GLUE_CREST_DB) {
        let slot = occupied_numeric_slot(chains, "compressor");
        let mut params = std::collections::BTreeMap::new();
        params.insert("ratio".to_string(), json!(2.0));
        params.insert("mix".to_string(), json!(0.4));
        let mut rationale = format!(
            "crest {crest:.1} дБ — удары торчат над телом: compressor ratio 2:1, \
             mix 40% — склеить динамику"
        );
        if let Some(lra) = m.lra {
            rationale.push_str(&format!("; разброс громкости {lra:.1} LU"));
        }
        seeds.push(MixSeed {
            kind: MixProposalKind::GlueCompress,
            track_id: track.id,
            track_name: track.name.clone(),
            current_volume_db: track.volume_db,
            current_pan: track.pan,
            delta_db: None,
            pan: None,
            delta_display: "ratio 2:1, mix 40%".into(),
            rationale,
            lufs_delta: None,
            band_delta: None,
            true_peak: None,
            confidence: round2((0.4 + (crest - GLUE_CREST_DB) * 0.02).min(0.5)),
            grade: ProposalGrade::Guess,
            slot,
            plugin: Some("compressor".into()),
            plugin_params: Some(params),
            subject: Some(subject),
        });
    }
    seeds
}

fn bounded_apply(id: &str, message: &str) -> CoreError {
    CoreError::Tool {
        tool: "apply_mix".into(),
        message: format!("{id}: {message}"),
    }
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

/// Параметры mix-команды с числовым полем (`db`/`delta_db`/`pan`); ключ
/// `tracks` опускается, когда треки не выбраны (семантика движка).
fn mix_gain_params(tracks: Option<&[u64]>, key: &str, value: f64) -> Value {
    let mut params = Map::new();
    if let Some(tracks) = tracks {
        params.insert("tracks".into(), json!(tracks));
    }
    params.insert(key.into(), json!(value));
    Value::Object(params)
}

/// Параметры mix.mute / mix.solo: `{tracks?, on}`.
fn mix_switch_params(tracks: Option<&[u64]>, on: bool) -> Value {
    let mut params = Map::new();
    if let Some(tracks) = tracks {
        params.insert("tracks".into(), json!(tracks));
    }
    params.insert("on".into(), json!(on));
    Value::Object(params)
}

/// Проекция уровней одного трека из inspect (mix_snapshot и get_bus_state).
fn mix_track_level(t: &Value) -> Value {
    json!({
        "id": t.get("id"),
        "name": t.get("name"),
        "kind": t.get("kind"),
        "volume_db": t.get("volume_db"),
        "pan": t.get("pan"),
        "mute": t.get("mute"),
        "solo": t.get("solo"),
    })
}

/// Вызов с журналированием (событие bus_log: ts/tool/command/status/ms).
/// Свободная функция: журнал и сервер — разные поля фасада, так borrow-
/// checker пускает одновременный `&mut bus_log` и `&server`.
async fn call_logged(
    log: &mut VecDeque<BusLog>,
    server: &BusServer,
    tool: &str,
    command: &str,
    args: Value,
    timeout: Duration,
) -> CoreResult<(Duration, Value)> {
    let started = std::time::Instant::now();
    let res = server
        .call_json(tool, args.as_object().cloned().unwrap_or_default(), timeout)
        .await;
    let ms = started.elapsed();
    let status = match &res {
        Ok(_) => BusLogStatus::Ok,
        Err(CoreError::Timeout { .. }) => BusLogStatus::Timeout,
        Err(_) => BusLogStatus::Error,
    };
    log.push_back(BusLog {
        ts: now_ms(),
        tool: tool.into(),
        command: command.into(),
        status,
        ms: ms.as_millis() as u64,
    });
    res.map(|v| (ms, v))
}

fn part_str(part: Part) -> &'static str {
    match part {
        Part::Bass => "bass",
        Part::Chords => "chords",
        Part::Drums => "drums",
    }
}

fn rationale_of(res: &Value, part: Part) -> String {
    let key = res.get("key").and_then(Value::as_str).unwrap_or("?");
    let bpm = res.get("bpm").cloned().unwrap_or(json!("?"));
    match part {
        Part::Bass => {
            let style = res.get("style").and_then(Value::as_str).unwrap_or("basic");
            format!("{style} бас в {key} @ {bpm} BPM (midi-gen v3, детерминированный)")
        }
        Part::Chords => {
            let motion = res.get("max_voice_motion").cloned().unwrap_or(json!("?"));
            format!("voiceled прогрессия в {key} @ {bpm} BPM, движение голосов ≤ {motion} пт")
        }
        Part::Drums => {
            let hits = res.get("hits").cloned().unwrap_or(json!("?"));
            format!("базовый бит @ {bpm} BPM, {hits} ударов (GM канал 10)")
        }
    }
}

/// ±1 BPM или классический ×2/÷2 hat-lock.
fn tempo_match(a: f64, b: f64) -> bool {
    if (a - b).abs() <= 1.0 {
        return true;
    }
    let ratio = b / a;
    (ratio - 2.0).abs() <= 0.06 || (ratio - 0.5).abs() <= 0.03
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn unavailable(slot: &str) -> CoreError {
    CoreError::Tool {
        tool: slot.into(),
        message: "сервер слота не подключён (см. get_mcp_slots)".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{APPLE_LUFS, SPOTIFY_LUFS};

    /// Демо-сессия движка v0.20.1: сырой bounce −19.37 LUFS при пике −4.35
    /// (запас до потолка 4.25 дБ), с normalize −15.12 при пике −0.1.
    const DEMO_RAW: (f64, f64) = (-19.37, -4.35);

    /// Spotify −14 требует +5.37 при запасе 4.25 — только normalize-потолок;
    /// Apple −16 требует +3.37 — запаса хватает, и план даёт точный гейн.
    #[test]
    fn plan_normalizes_when_headroom_is_short_and_gains_exactly_otherwise() {
        assert_eq!(
            plan_mastering(DEMO_RAW.0, DEMO_RAW.1, SPOTIFY_LUFS),
            MasteringPlan::Normalize
        );
        match plan_mastering(DEMO_RAW.0, DEMO_RAW.1, APPLE_LUFS) {
            MasteringPlan::Gain(gain) => {
                assert!((gain - 3.37).abs() < 0.01, "точный гейн до Apple: {gain}")
            }
            other => panic!("ожидался точный гейн, получили {other:?}"),
        }
    }

    /// Громкий материал ослабляется до цели точно: гейну вниз ограничений нет.
    #[test]
    fn plan_attenuates_loud_material_to_exact_target() {
        // −14.5 LUFS при пике −1: до Apple −16 не хватает −1.5
        assert_eq!(
            plan_mastering(-14.5, -1.0, APPLE_LUFS),
            MasteringPlan::Gain(-1.5)
        );
    }

    /// Тишина, достигнутая цель и пик на потолке (громче некуда) — файл
    /// остаётся как есть; пики выше потолка нормализуются всегда.
    #[test]
    fn plan_skips_silence_on_target_and_ceiling_cases() {
        assert_eq!(
            plan_mastering(-144.0, -144.0, SPOTIFY_LUFS),
            MasteringPlan::Untouched
        );
        assert_eq!(
            plan_mastering(-14.02, -2.0, SPOTIFY_LUFS),
            MasteringPlan::Untouched,
            "цель достигнута в допуске — рендер не нужен"
        );
        assert_eq!(
            plan_mastering(-15.1, -0.1, SPOTIFY_LUFS),
            MasteringPlan::Untouched,
            "пик на потолке: громче некуда, pointless-рендер не нужен"
        );
        assert_eq!(
            plan_mastering(-20.0, 0.5, APPLE_LUFS),
            MasteringPlan::Normalize,
            "пик выше −0.1 dBFS снимается независимо от цели"
        );
    }

    /// Вердикт следует знаку дельты и допуску; тишина перекрывает всё.
    #[test]
    fn verdict_follows_delta_sign_and_tolerance() {
        let report = |achieved, silent| {
            mastering_report(
                SPOTIFY_LUFS,
                MasteringApplied::Normalized,
                achieved,
                silent,
                LoudnessSource::Analyzer,
            )
        };
        let m = report(-15.1, false);
        assert_eq!(
            (m.achieved_lufs, m.delta, m.verdict),
            (-15.1, 1.1, MasteringVerdict::BelowTarget)
        );
        assert_eq!(report(-14.6, false).verdict, MasteringVerdict::OnTarget);
        // 1.12 LU — уже за допуском 1.0
        assert_eq!(report(-15.12, false).verdict, MasteringVerdict::BelowTarget);
        let loud = report(-12.4, false);
        assert_eq!(
            (loud.delta, loud.verdict),
            (-1.6, MasteringVerdict::AboveTarget)
        );
        assert_eq!(report(-70.0, true).verdict, MasteringVerdict::Silent);
    }

    /// Отчёт движка читается по форме контракт-теста; пропавшее поле —
    /// bounded-ошибка с именем поля.
    #[test]
    fn bounce_report_requires_finite_numbers() {
        let v = json!({
            "bytes": 16095306,
            "lufs": -15.12350845336914,
            "path": "/ws/n.wav",
            "peak_db": -0.10000041872262955,
            "seconds": 55.884,
            "true_peak_db": -0.0775223821401596
        });
        let r = bounce_report(&v).unwrap();
        assert_eq!(r.seconds, 55.884);
        assert_eq!(r.lufs, -15.12350845336914);
        assert_eq!(r.peak_db, -0.10000041872262955);
        assert_eq!(r.true_peak_db, -0.0775223821401596);

        let mut broken = v.clone();
        broken.as_object_mut().unwrap().remove("lufs");
        let err = bounce_report(&broken).unwrap_err().to_string();
        assert!(err.contains("«lufs»"), "текст: {err}");
    }

    /// C12: каталог-валидация, границы слота, числовые params.
    #[test]
    fn c12_insert_validators_bounded() {
        assert!(validate_plugin("eq_7band").is_ok());
        assert!(validate_plugin("maximizer").is_ok());
        let err = validate_plugin("not_a_plugin").unwrap_err();
        assert!(err.to_string().contains("не в каталоге"), "got: {err}");
        assert_eq!(PLUGIN_CATALOG.len(), 29, "разведка №8 §2: 29 встроенных");

        assert!(insert_slot_bounded(0).is_ok());
        assert!(insert_slot_bounded(9).is_ok());
        let err = insert_slot_bounded(10).unwrap_err();
        assert!(err.to_string().contains("0..9"), "got: {err}");

        let mut params = std::collections::BTreeMap::new();
        params.insert("hpf_freq".to_string(), json!(40.0));
        assert!(params_numeric("insert_params", &params).is_ok());
        params.insert("hpf_on".to_string(), json!(true));
        let err = params_numeric("insert_params", &params).unwrap_err();
        assert!(
            err.to_string().contains("должен быть числом"),
            "движок отвергает не-числа — ядро ловит раньше: {err}"
        );
    }

    fn tl(id: u64, name: &str, kind: &str, volume_db: Option<f64>, pan: Option<f64>) -> TrackLevel {
        TrackLevel {
            id,
            name: name.into(),
            kind: kind.into(),
            volume_db,
            pan,
            mute: false,
            solo: false,
        }
    }

    fn tl_muted(id: u64, name: &str, kind: &str, volume_db: Option<f64>) -> TrackLevel {
        let mut t = tl(id, name, kind, volume_db, Some(0.0));
        t.mute = true;
        t
    }

    fn tl_solo(id: u64, name: &str, kind: &str, volume_db: Option<f64>) -> TrackLevel {
        let mut t = tl(id, name, kind, volume_db, Some(0.0));
        t.solo = true;
        t
    }

    /// C10 (по сессии): разброс громкостей ≥ 6 дБ — гейн-предложение
    /// аутлаеру в сторону медианы; LUFS/MASTER-карточек не рождается
    /// (данных нет — формулы не врут).
    #[test]
    fn session_plan_gain_from_spread_toward_median() {
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-2.0), Some(0.0)),
            tl(12, "Keys", "instrument", Some(-11.0), Some(0.0)),
            tl(15, "Pad", "audio", Some(-6.0), None),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let seeds = plan_session_proposals(&tracks);
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("гейн-предложение аутлаеру");
        // медиана громкостей [−11, −6, −2] = −6; аутлаер Keys (5 дБ от медианы)
        assert_eq!(g.track_id, 12);
        assert_eq!(g.delta_db, Some(5.0), "к медиане");
        assert!(g.confidence >= 0.5 && g.confidence <= 0.75);
        // честная граница: LUFS/MASTER не рождаются без bounce
        assert!(
            seeds
                .iter()
                .all(|s| s.kind != MixProposalKind::MasterTarget)
        );
        assert_eq!(g.lufs_delta, None, "LUFS-метрик по сессии нет");
    }

    /// C10: скученность центра ≥ 2 — pan_split громчейшему центральному
    /// (сторона по чётности id), без band-порога — по сессии скученность
    /// видна прямо по снимку.
    #[test]
    fn session_plan_pan_split_on_center_crowd() {
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-3.0), Some(0.0)),
            tl(15, "Pad", "audio", Some(-4.0), Some(0.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let seeds = plan_session_proposals(&tracks);
        let p = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::PanSplit)
            .expect("pan_split по сессии");
        assert_eq!(p.track_id, 7);
        assert_eq!(p.pan, Some(-0.4));
    }

    /// C10: mute/solo-диагностика — карточка на каждый аномальный трек,
    /// высокий confidence (факт из снимка, не эвристика).
    #[test]
    fn session_plan_flags_muted_and_solo_tracks() {
        let tracks = vec![
            tl_muted(9, "Hats", "audio", Some(-8.0)),
            tl_solo(12, "Keys", "instrument", Some(-6.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let seeds = plan_session_proposals(&tracks);
        let muted: Vec<&MixSeed> = seeds
            .iter()
            .filter(|s| s.delta_display == "заглушён")
            .collect();
        assert_eq!(muted.len(), 1);
        assert_eq!(muted[0].track_id, 9);
        assert_eq!(muted[0].kind, MixProposalKind::MuteCheck);
        assert_eq!(muted[0].confidence, 0.9, "факт снимка — не эвристика");
        let solo: Vec<&MixSeed> = seeds.iter().filter(|s| s.delta_display == "solo").collect();
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].track_id, 12);
    }

    /// C10: сбалансированная сессия без аномалий — честное «пусто».
    #[test]
    fn session_plan_empty_when_balanced_and_clean() {
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-5.0), Some(-0.3)),
            tl(12, "Keys", "instrument", Some(-6.0), Some(0.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        assert!(plan_session_proposals(&tracks).is_empty());
    }

    /// R7: отпечаток детерминирован, не зависит от порядка треков и
    /// меняется от любого изменения уровней/мутов/состава.
    #[test]
    fn mix_fingerprint_tracks_levels_and_composition() {
        let track = |id: i64, vol: f64, mute: bool| {
            json!({"id": id, "name": "Bass", "kind": "instrument",
                   "volume_db": vol, "pan": [0.0], "mute": mute, "solo": false})
        };
        let snap =
            json!({"engine": "up", "tracks": [track(7, -5.0, false), track(28, 0.0, false)]});
        let base = mix_fingerprint(&snap);
        assert_eq!(base, mix_fingerprint(&snap), "детерминизм");

        // порядок треков не влияет (сортировка по id)
        let reordered = json!({"engine": "up", "tracks":
            [track(28, 0.0, false), track(7, -5.0, false)]});
        assert_eq!(base, mix_fingerprint(&reordered), "порядок не в счёте");

        // чувствительность: громкость, мут, пан, состав
        let loud =
            json!({"engine": "up", "tracks": [track(7, -2.0, false), track(28, 0.0, false)]});
        let muted =
            json!({"engine": "up", "tracks": [track(7, -5.0, true), track(28, 0.0, false)]});
        let panned = json!({"engine": "up", "tracks": [
            json!({"id": 7, "name": "Bass", "kind": "instrument",
                   "volume_db": -5.0, "pan": [-0.4], "mute": false, "solo": false}),
            track(28, 0.0, false)]});
        let extra = json!({"engine": "up", "tracks":
            [track(7, -5.0, false), track(28, 0.0, false), track(9, -6.0, false)]});
        for (what, snap2) in [
            ("громкость", loud),
            ("мут", muted),
            ("пан", panned),
            ("состав", extra),
        ] {
            assert_ne!(
                base,
                mix_fingerprint(&snap2),
                "{what} должен менять отпечаток"
            );
        }
        // −0.0 и 0.0 — один отпечаток (движковый −0.0 не рожает ложный «устарел»)
        let neg_zero = json!({"engine": "up", "tracks": [
            json!({"id": 7, "name": "Bass", "kind": "instrument",
                   "volume_db": -5.0, "pan": [-0.0], "mute": false, "solo": false}),
            track(28, 0.0, false)]});
        assert_eq!(base, mix_fingerprint(&neg_zero), "−0.0 ≡ 0.0");
    }

    /// R11: симметричный стерео-пан [-1, 1] — центр, а не «жёстко влево»
    /// по первому элементу; pan_split достижим и на стерео-треках.
    #[test]
    fn snapshot_symmetric_stereo_pan_reads_centered() {
        let snap = json!({"engine": "up", "tracks": [
            {"id": 15, "name": "Pad", "kind": "audio", "volume_db": -4.0, "pan": [-1.0, 1.0]},
            {"id": 7, "name": "Bass", "kind": "instrument", "volume_db": -3.0, "pan": [0.0]},
        ]});
        let tracks = tracks_from_snapshot(&snap);
        let pad = tracks.iter().find(|t| t.id == 15).unwrap();
        assert_eq!(pad.pan, Some(0.0), "симметричный стерео — центр");
        let seeds = plan_mix_proposals(-15.5, -15.5, -4.35, 3.5, &tracks);
        let p = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::PanSplit)
            .expect("pan_split достижим на стерео-треках");
        // громчейший из центральных — Bass (−3 дБ); id 7 нечётный → влево
        assert_eq!(p.track_id, 7);
        assert_eq!(p.pan, Some(-0.4));
    }

    /// R12: разница энергий полос «в дБ» — логарифм, не линейная разность
    /// (полосы ~1e-4: линейная разность 9e-4 «пахнет» +900, в дБ это +9.5);
    /// нулевая полоса с любой стороны — сигнала нет.
    #[test]
    fn band_delta_db_is_logarithmic() {
        assert_eq!(band_delta_db(1e-3, 1e-4), 10.0);
        assert_eq!(band_delta_db(1e-4, 1e-3), -10.0);
        assert_eq!(band_delta_db(5e-4, 5e-4), 0.0);
        assert_eq!(band_delta_db(0.0, 1e-4), 0.0, "нет энергии — сигнала нет");
        assert_eq!(band_delta_db(1e-4, 0.0), 0.0);
        // связка с планировщиком: линейные энергии 3e-3 против 3e-4 —
        // ровно ×10 = +10 дБ, выше порога 3 дБ, pan_split срабатывает
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-3.0), Some(0.0)),
            tl(12, "Keys", "instrument", Some(-6.0), Some(0.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let delta = band_delta_db(3e-3, 3e-4);
        assert_eq!(delta, 10.0);
        let seeds = plan_mix_proposals(-15.5, -15.5, -4.35, delta, &tracks);
        let p = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::PanSplit)
            .expect("pan_split");
        assert_eq!(
            p.band_delta,
            Some(10.0),
            "в метриках — дБ, не линейные энергии"
        );
    }

    /// v0.3: гейн-баланс на мастере по LUFS-разнице, конфиденс в честных
    /// рамках; тихий микс (|дельта| < 0.5 дБ) — предложений нет.
    #[test]
    fn plan_gain_balance_on_master_by_lufs_delta() {
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-5.0), Some(0.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let seeds = plan_mix_proposals(-15.5, -19.37, -4.35, 0.0, &tracks);
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("гейн-предложение на мастере");
        assert_eq!(g.track_id, 28);
        assert_eq!(g.delta_db, Some(3.87));
        assert!(
            (0.5..=0.75).contains(&g.confidence),
            "честный confidence: {}",
            g.confidence
        );
        assert_eq!(g.true_peak, Some(-4.35));
        assert!(seeds.iter().all(|s| s.kind != MixProposalKind::PanSplit));
        // микс уже в балансе — честный no-suggestions
        assert!(plan_mix_proposals(-15.5, -15.3, -4.35, 0.0, &tracks).is_empty());
    }

    /// R2: дельта больше запаса по пику режется до запаса, rationale
    /// честно называет лимитер; при нуле запаса гейна предложение не
    /// порождается вовсе.
    #[test]
    fn plan_clamps_gain_to_peak_headroom() {
        let tracks = vec![tl(28, "Master 1", "master", Some(0.0), None)];
        // луп −12, микс −19.37 при пике −4.35: нужно +7.37, запас 4.25
        let seeds = plan_mix_proposals(-12.0, -19.37, -4.35, 0.0, &tracks);
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("гейн-предложение с клампом");
        assert_eq!(g.delta_db, Some(4.25), "дельта срезана запасом пика");
        assert!(
            g.rationale.contains("лимитер"),
            "rationale: {}",
            g.rationale
        );
        assert!(
            !g.rationale.ends_with("; "),
            "R13: rationale без хвостового разделителя: {:?}",
            g.rationale
        );
        assert_eq!(
            g.lufs_delta,
            Some(7.37),
            "полная дельта остаётся в метриках"
        );
        // запаса нет (пик на потолке) — гейна не предложить, пусто честно
        assert!(plan_mix_proposals(-12.0, -19.37, -0.1, 0.0, &tracks).is_empty());
        // ослабление вниз клампу не подлежит
        let loud = plan_mix_proposals(-18.0, -15.37, -4.35, 0.0, &tracks);
        let g = loud
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("ослабление");
        assert_eq!(g.delta_db, Some(-2.63));
        assert!(!g.rationale.contains("лимитер"));
    }

    /// v0.3: пан-разворот — громчейший из центральных (не мастер), сторона
    /// по чётности id; без скученности предложений нет.
    #[test]
    fn plan_pan_split_on_loudest_center_when_crowded() {
        let tracks = vec![
            tl(7, "Bass", "instrument", Some(-3.0), Some(0.0)),
            tl(12, "Keys", "instrument", Some(-6.0), Some(0.0)),
            tl(28, "Master 1", "master", Some(0.0), None),
        ];
        let seeds = plan_mix_proposals(-15.5, -15.5, -4.35, 3.5, &tracks);
        let p = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::PanSplit)
            .expect("пан-предложение при скученности");
        assert_eq!(p.track_id, 7, "громчейший из центральных");
        assert_eq!(p.pan, Some(-0.4), "нечётный id — влево");
        assert!(p.current_pan == Some(0.0));
        // скученности нет (один центральный / дельта mid мала) — пусто
        let single_center = vec![tl(7, "Bass", "instrument", Some(-3.0), Some(0.0))];
        assert!(plan_mix_proposals(-15.5, -15.5, -4.35, 5.0, &single_center).is_empty());
        assert!(plan_mix_proposals(-15.5, -15.5, -4.35, 1.0, &tracks).is_empty());
    }

    // ------------------ Master-карточки: планер (спека master §5) ----

    fn mm(lufs: f64, true_peak: f64, crest: Option<f64>, bands: &[(&str, f64)]) -> MasterMetrics {
        MasterMetrics {
            lufs,
            true_peak,
            crest,
            lra: None,
            bands: bands.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        }
    }

    use std::collections::BTreeMap;

    fn slot_at(slot: serde_json::Value, plugin: &str) -> InsertSlot {
        InsertSlot {
            slot,
            plugin: plugin.into(),
            bypass: false,
            params: Value::Null,
        }
    }

    /// GAIN — RULE-карточка: арифметика до цели, conf не рисуется (1.0
    /// как маркер); без цели и в балансе карточки нет (спека §3/§5).
    #[test]
    fn plan_master_gain_rule_to_platform_target() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        let m = mm(-18.5, -6.0, None, &[("mid", 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &m,
            None,
            &[],
        );
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("GAIN до цели платформы");
        assert_eq!(g.delta_db, Some(4.5));
        assert_eq!(g.grade, ProposalGrade::Rule, "RULE: арифметика, не вкус");
        assert_eq!(g.confidence, 1.0, "conf не рисуется — маркер арифметики");
        assert_eq!(g.subject, Some(MasterSubject::Master));
        assert!(
            g.rationale.contains("микс"),
            "субъект-слово: {}",
            g.rationale
        );
        // цели нет — GAIN не рождается
        assert!(
            plan_master_cards(MasterSubject::Master, None, &track, &m, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::GainBalance)
        );
        // в цели (|дельта| < 0.5) — карточки нет, честный no-cards
        let on_target = mm(-14.2, -6.0, None, &[("mid", 1e-4)]);
        assert!(
            plan_master_cards(
                MasterSubject::Master,
                Some(SPOTIFY_LUFS),
                &track,
                &on_target,
                None,
                &[]
            )
            .iter()
            .all(|s| s.kind != MixProposalKind::GainBalance)
        );
    }

    /// R2-наследие: подъём срезан запасом пика с честной пометкой,
    /// ослабление вниз клампу не подлежит (спека §8: дожим не предлагаем).
    #[test]
    fn plan_master_gain_clamps_to_headroom_and_attenuates() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        // цель −14, материал −19.5 при пике −0.6: нужно +5.5, запас 0.5
        let m = mm(-19.5, -0.6, None, &[("mid", 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &m,
            None,
            &[],
        );
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("гейн с клампом");
        assert_eq!(g.delta_db, Some(0.5), "срезано запасом пика");
        assert!(g.rationale.contains("лимитер"), "{}", g.rationale);
        assert_eq!(g.lufs_delta, Some(5.5), "полная дельта в метриках");
        // громче цели — вниз без клампа
        let loud = mm(-12.0, -6.0, None, &[("mid", 1e-4)]);
        let g = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &loud,
            None,
            &[],
        )
        .into_iter()
        .find(|s| s.kind == MixProposalKind::GainBalance)
        .expect("ослабление до цели");
        assert_eq!(g.delta_db, Some(-2.0));
        assert!(!g.rationale.contains("лимитер"));
    }

    /// Потолок проверяется на пик ПОСЛЕ карточки GAIN: запас пика (−0.1)
    /// выше потолка мастера (−1.0), поэтому ограниченный гейном подъём
    /// оставил бы материал без лимитера, если CEILING смотреть по старому
    /// пику. Запаса хватает — карточки нет.
    #[test]
    fn plan_ceiling_looks_at_peak_after_gain() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        // цель −14, материал −19 при пике −2.0 (под потолком): нужно +5,
        // запас 1.9 → гейн +1.9 поднимает пик до −0.1 — выше потолка −1.0
        let m = mm(-19.0, -2.0, None, &[("mid", 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &m,
            None,
            &[],
        );
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GainBalance)
            .expect("гейн, срезанный запасом");
        assert_eq!(g.delta_db, Some(1.9));
        assert!(g.rationale.contains("лимитер"), "{}", g.rationale);
        let c = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::CeilingLimit)
            .expect("CEILING на проекции пика, а не по старому пику");
        assert!(
            c.rationale.contains("пик после подъёма гейна -0.1"),
            "{}",
            c.rationale
        );
        assert_eq!(c.true_peak, Some(-2.0), "в метриках — измеренный пик");
        assert!(
            seeds
                .iter()
                .position(|s| s.kind == MixProposalKind::GainBalance)
                < seeds
                    .iter()
                    .position(|s| s.kind == MixProposalKind::CeilingLimit),
            "сигнальный порядок: GAIN → CEILING"
        );
        // запаса хватает (пик уходит в −3.0) — потолок не нарушен, карточки нет
        let roomy = mm(-19.0, -8.0, None, &[("mid", 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &roomy,
            None,
            &[],
        );
        assert_eq!(seeds[0].delta_db, Some(5.0), "подъём целиком, без клампа");
        assert!(
            seeds
                .iter()
                .all(|s| s.kind != MixProposalKind::CeilingLimit)
        );
    }

    /// CEILING — RULE по TP-арифметике: занятый слот максимайзером =
    /// карточка правки (slot Some), свободно = вставка (slot None);
    /// пик в запасе — карточки нет (спека §2.4/§5).
    #[test]
    fn plan_ceiling_rule_edit_vs_insert() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        let m = mm(-14.0, -0.3, None, &[("mid", 1e-4)]);
        // нет максимайзера — вставка
        let seeds = plan_master_cards(MasterSubject::Master, None, &track, &m, None, &[]);
        let c = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::CeilingLimit)
            .expect("CEILING при TP > −1.0");
        assert_eq!(c.slot, None, "свободно — движок выберет слот");
        assert_eq!(c.plugin.as_deref(), Some("maximizer"));
        assert_eq!(
            c.plugin_params.as_ref().unwrap().get("ceiling"),
            Some(&serde_json::json!(-1.0))
        );
        assert!(c.rationale.contains("вставить maximizer"));
        // демо-максимайзер в слоте 0 — правка существующего
        let chains = vec![slot_at(serde_json::json!(0), "maximizer")];
        let c = plan_master_cards(MasterSubject::Master, None, &track, &m, None, &chains)
            .into_iter()
            .find(|s| s.kind == MixProposalKind::CeilingLimit)
            .expect("CEILING-правка");
        assert_eq!(c.slot, Some(0));
        assert!(
            c.rationale.contains("стоит maximizer") && c.rationale.contains("не второй лимитер"),
            "спека §2.4 — rationale называет предмет: {}",
            c.rationale
        );
        // пик в запасе — RULE не рождается
        let quiet_peak = mm(-14.0, -2.4, None, &[("mid", 1e-4)]);
        assert!(
            plan_master_cards(
                MasterSubject::Master,
                None,
                &track,
                &quiet_peak,
                None,
                &chains
            )
            .iter()
            .all(|s| s.kind != MixProposalKind::CeilingLimit)
        );
        // максимайзер в буквенном слоте — контракту не покрыт: вставка
        let letter_chain = vec![slot_at(serde_json::json!("a"), "maximizer")];
        let c = plan_master_cards(MasterSubject::Master, None, &track, &m, None, &letter_chain)
            .into_iter()
            .find(|s| s.kind == MixProposalKind::CeilingLimit)
            .expect("CEILING при буквенном слоте");
        assert_eq!(c.slot, None, "буквенный слот не правим — вставка");
    }

    /// TONAL (мастер, GUESS 0.45–0.6): самый большой разрыв к лупу → полка
    /// eq_7band; без эталона — карточки нет; неизвестная полоса — ручки не
    /// выдумываем (спека §4.3/§5/§0.6).
    #[test]
    fn plan_tonal_shape_from_bands_delta() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        let m = mm(-14.0, -4.0, None, &[("sub_bass", 1e-3), ("mid", 1e-4)]);
        let loop_bands =
            BTreeMap::from([("sub_bass".to_string(), 1e-4), ("mid".to_string(), 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            None,
            &track,
            &m,
            Some(&loop_bands),
            &[],
        );
        let t = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::TonalShape)
            .expect("TONAL по разрыву к лупу");
        // Знак — к лупу (спека §4.3): суб микса на +10 дБ громче лупа →
        // срез, четверть разрыва = −2.5, а не подъём перекачанной полосы.
        assert_eq!(
            t.plugin_params.as_ref().unwrap().get("low_shelf_gain"),
            Some(&serde_json::json!(-2.5)),
            "полоса микса громче лупа → low_shelf вниз"
        );
        assert_eq!(t.band_delta, Some(10.0));
        assert!(
            t.rationale.contains("sub_bass громче на 10.0 дБ"),
            "{}",
            t.rationale
        );
        assert!(
            (0.45..=0.6).contains(&t.confidence),
            "GUESS-диапазон спеки: {}",
            t.confidence
        );
        assert_eq!(t.grade, ProposalGrade::Guess);
        assert_eq!(t.plugin.as_deref(), Some("eq_7band"));
        assert_eq!(t.subject, Some(MasterSubject::Master));
        // Пример спеки §4.3 дословно: миксу не хватает суб-баса (+4.4 дБ
        // разрыва) → low_shelf +1.1 дБ
        let lacking = mm(
            -14.0,
            -4.0,
            None,
            &[("sub_bass", 10f64.powf(-4.4 / 10.0) * 1e-4), ("mid", 1e-4)],
        );
        let spec = plan_master_cards(
            MasterSubject::Master,
            None,
            &track,
            &lacking,
            Some(&loop_bands),
            &[],
        );
        let t = spec
            .iter()
            .find(|s| s.kind == MixProposalKind::TonalShape)
            .expect("TONAL: миксу не хватает суб-баса");
        assert_eq!(
            t.plugin_params.as_ref().unwrap().get("low_shelf_gain"),
            Some(&serde_json::json!(1.1)),
            "недостающая полоса → подъём"
        );
        // Громкость — не тональность: микс в целом на +20 дБ громче лупа во
        // всех общих полосах → форма спектра та же, карточки нет (факт для GAIN)
        let loud = mm(
            -14.0,
            -4.0,
            None,
            &[
                ("sub_bass", 1e-2),
                ("bass", 1e-2),
                ("mid", 1e-2),
                ("highs", 1e-2),
            ],
        );
        let loud_loop = BTreeMap::from([
            ("sub_bass".to_string(), 1e-4),
            ("bass".to_string(), 1e-4),
            ("mid".to_string(), 1e-4),
            ("highs".to_string(), 1e-4),
        ]);
        assert!(
            plan_master_cards(
                MasterSubject::Master,
                None,
                &track,
                &loud,
                Some(&loud_loop),
                &[]
            )
            .iter()
            .all(|s| s.kind != MixProposalKind::TonalShape)
        );
        // Форма при ровном сдвиге уровня: все полосы +20, одна +30 → срез
        // ровно этой полосы на четверть её отклонения
        let shaped = mm(
            -14.0,
            -4.0,
            None,
            &[
                ("sub_bass", 1e-1),
                ("bass", 1e-2),
                ("mid", 1e-2),
                ("highs", 1e-2),
            ],
        );
        let t = plan_master_cards(
            MasterSubject::Master,
            None,
            &track,
            &shaped,
            Some(&loud_loop),
            &[],
        )
        .into_iter()
        .find(|s| s.kind == MixProposalKind::TonalShape)
        .expect("TONAL: одна полоса выше типичного сдвига");
        assert_eq!(
            t.plugin_params.as_ref().unwrap().get("low_shelf_gain"),
            Some(&serde_json::json!(-2.5))
        );
        assert_eq!(t.band_delta, Some(10.0));
        // занятый слот eq — правка существующего
        let chains = vec![slot_at(serde_json::json!(5), "eq_7band")];
        let t = plan_master_cards(
            MasterSubject::Master,
            None,
            &track,
            &m,
            Some(&loop_bands),
            &chains,
        )
        .into_iter()
        .find(|s| s.kind == MixProposalKind::TonalShape)
        .expect("TONAL при занятом eq");
        assert_eq!(t.slot, Some(5));
        // разрывы < 3 дБ — суждения нет
        let quiet = mm(-14.0, -4.0, None, &[("sub_bass", 1.1e-4), ("mid", 1e-4)]);
        assert!(
            plan_master_cards(
                MasterSubject::Master,
                None,
                &track,
                &quiet,
                Some(&loop_bands),
                &[],
            )
            .iter()
            .all(|s| s.kind != MixProposalKind::TonalShape)
        );
        // эталона нет — TONAL не рождается (graceful, §0.6)
        assert!(
            plan_master_cards(MasterSubject::Master, None, &track, &m, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::TonalShape)
        );
        // разрыв в полосе без ручки eq — карточку не выдумываем
        let odd = mm(-14.0, -4.0, None, &[("мусорная_полоса", 1e-2)]);
        let odd_loop = BTreeMap::from([("мусорная_полоса".to_string(), 1e-4)]);
        assert!(
            plan_master_cards(
                MasterSubject::Master,
                None,
                &track,
                &odd,
                Some(&odd_loop),
                &[],
            )
            .iter()
            .all(|s| s.kind != MixProposalKind::TonalShape)
        );
    }

    /// SHELF/SUB (луп, GUESS 0.35–0.5): суб против медианы СВОИХ полос,
    /// cut; на мастере не рождается (там TONAL — спека §3 vs §4).
    #[test]
    fn plan_shelf_sub_from_internal_profile() {
        let track = tl(9, "loop_am90", "audio", Some(0.0), None);
        let m = mm(
            -9.5,
            -8.7,
            None,
            &[("sub_bass", 1e-2), ("bass", 1e-3), ("mid", 1e-3)],
        );
        let seeds = plan_master_cards(MasterSubject::LoopTrack, None, &track, &m, None, &[]);
        let s = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::ShelfSub)
            .expect("SHELF/SUB при перекачанном субе");
        // разрыв +10 дБ → cut −4.0, кламп −3.0
        assert_eq!(
            s.plugin_params.as_ref().unwrap().get("low_shelf_gain"),
            Some(&serde_json::json!(-3.0))
        );
        assert!(s.rationale.contains("из твоего же лупа"), "{}", s.rationale);
        assert!(
            (0.35..=0.5).contains(&s.confidence),
            "GUESS-диапазон: {}",
            s.confidence
        );
        assert_eq!(s.subject, Some(MasterSubject::LoopTrack));
        // суб в норме (разрыв < 3 дБ) — карточки нет
        let balanced = mm(
            -9.5,
            -8.7,
            None,
            &[("sub_bass", 1e-3), ("bass", 1e-3), ("mid", 1e-3)],
        );
        assert!(
            plan_master_cards(MasterSubject::LoopTrack, None, &track, &balanced, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::ShelfSub)
        );
        // один суб-бас без остальных полос — сравнивать не с чем
        let lonely = mm(-9.5, -8.7, None, &[("sub_bass", 1e-2)]);
        assert!(
            plan_master_cards(MasterSubject::LoopTrack, None, &track, &lonely, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::ShelfSub)
        );
        // на мастере этот планер ветки нет — TONAL/SHELF из профиля не рождаются
        assert!(
            plan_master_cards(MasterSubject::Master, None, &track, &m, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::ShelfSub)
        );
    }

    /// GLUE (GUESS 0.4–0.5): crest ≥ 12 → compressor ratio 2:1 mix 40%;
    /// компрессор уже в цепи — правка его ручек; нет crest — карточки нет.
    #[test]
    fn plan_glue_from_crest() {
        let track = tl(9, "loop_am90", "audio", Some(0.0), None);
        let m = mm(-9.5, -8.7, Some(16.2), &[("mid", 1e-4)]);
        let seeds = plan_master_cards(MasterSubject::LoopTrack, None, &track, &m, None, &[]);
        let g = seeds
            .iter()
            .find(|s| s.kind == MixProposalKind::GlueCompress)
            .expect("GLUE при высоком crest");
        let params = g.plugin_params.as_ref().unwrap();
        assert_eq!(params.get("ratio"), Some(&serde_json::json!(2.0)));
        assert_eq!(params.get("mix"), Some(&serde_json::json!(0.4)));
        assert!(
            (0.4..=0.5).contains(&g.confidence),
            "GUESS-диапазон: {}",
            g.confidence
        );
        assert!(g.rationale.contains("crest"), "{}", g.rationale);
        // компрессор в слоте 3 — правка
        let chains = vec![slot_at(serde_json::json!(3), "compressor")];
        let g = plan_master_cards(MasterSubject::LoopTrack, None, &track, &m, None, &chains)
            .into_iter()
            .find(|s| s.kind == MixProposalKind::GlueCompress)
            .expect("GLUE-правка существующего");
        assert_eq!(g.slot, Some(3));
        // динамика в норме / crest не измерен — карточки нет
        let tight = mm(-9.5, -8.7, Some(9.0), &[("mid", 1e-4)]);
        assert!(
            plan_master_cards(MasterSubject::LoopTrack, None, &track, &tight, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::GlueCompress)
        );
        let no_crest = mm(-9.5, -8.7, None, &[("mid", 1e-4)]);
        assert!(
            plan_master_cards(MasterSubject::LoopTrack, None, &track, &no_crest, None, &[])
                .iter()
                .all(|s| s.kind != MixProposalKind::GlueCompress)
        );
    }

    /// Порядок карточек = сигнальный порядок цепи: GAIN → CEILING → полка →
    /// GLUE (спека §2.5); каждая несёт сорт и субъекта.
    #[test]
    fn plan_master_cards_order_is_signal_chain() {
        let track = tl(28, "Master 1", "master", Some(0.0), None);
        let m = mm(-18.5, -0.3, Some(14.0), &[("sub_bass", 1e-3)]);
        let loop_bands = BTreeMap::from([("sub_bass".to_string(), 1e-4)]);
        let seeds = plan_master_cards(
            MasterSubject::Master,
            Some(SPOTIFY_LUFS),
            &track,
            &m,
            Some(&loop_bands),
            &[],
        );
        let kinds: Vec<MixProposalKind> = seeds.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                MixProposalKind::GainBalance,
                MixProposalKind::CeilingLimit,
                MixProposalKind::TonalShape,
                MixProposalKind::GlueCompress,
            ],
            "сигнальный порядок: {:?}",
            kinds
        );
        assert!(
            seeds
                .iter()
                .all(|s| s.subject == Some(MasterSubject::Master))
        );
        // сорта не перемешаны: RULE — GAIN/CEILING, GUESS — полка/GLUE
        assert_eq!(seeds[0].grade, ProposalGrade::Rule);
        assert_eq!(seeds[1].grade, ProposalGrade::Rule);
        assert_eq!(seeds[2].grade, ProposalGrade::Guess);
        assert_eq!(seeds[3].grade, ProposalGrade::Guess);
    }
}
