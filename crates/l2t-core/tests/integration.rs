//! Интеграционные тесты l2t-core: реальный stdio-транспорт + ipc-контракт.
//!
//! Правило: тесты не требуют webkit/tauri и не ломаются на машине без
//! слотов шины — мок-сервер поднимается из fixtures/, а живые серверы
//! (midi-gen, audio-analyzer) проверяются с skip, если бинаря нет.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use l2t_core::CockpitCore;
use l2t_core::bus::BusServer;
use l2t_core::config::{
    ServerConfig, resolve_audio_analyzer, resolve_midi_gen, resolve_soundcraft,
};
use l2t_core::contract::{
    APPLE_LUFS, InsertPluginInput, LoudnessSource, MasterSubject, MasterTarget, MasteringApplied,
    MasteringVerdict, MixProposalKind, Part, SPOTIFY_LUFS, SuggestionStatus,
};
use l2t_core::error::CoreError;
use serde_json::json;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn mock_config() -> Option<ServerConfig> {
    let py = which("python3")?;
    Some(ServerConfig {
        name: "mock",
        command: py,
        args: vec![fixture("mock_sleepy_server.py").display().to_string()],
        env: HashMap::new(),
    })
}

/// Мок движка с mix-формами (execute/inspect_session, состояние в памяти).
fn mock_mix_config() -> Option<ServerConfig> {
    let py = which("python3")?;
    Some(ServerConfig {
        name: "soundcraft",
        command: py,
        args: vec![fixture("mock_mix_server.py").display().to_string()],
        env: HashMap::new(),
    })
}

fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(bin))
        .find(|p| p.is_file())
}

fn args(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    v.as_object().cloned().expect("объект")
}

// ---------------------------------------------------------------- мок ----

#[tokio::test]
async fn timeout_triggers_auto_inspect_server_alive() {
    let Some(cfg) = mock_config() else {
        eprintln!("SKIP: python3 не найден");
        return;
    };
    let server = BusServer::connect(cfg)
        .await
        .expect("mock должен подняться");

    let ok = server
        .call_json("echo_ok", args(json!({})), Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(ok, json!({"ok": true}));

    // sleep_forever: per-call таймаут 500 мс → авто-инспект → сервер ЖИВ
    let err = server
        .call_json("sleep_forever", args(json!({})), Duration::from_millis(500))
        .await
        .expect_err("должен быть таймаут");
    match &err {
        CoreError::Timeout {
            server_alive: Some(true),
            tool,
            secs,
            ..
        } => {
            assert_eq!(tool, "sleep_forever");
            assert!(*secs < 5.0);
        }
        other => panic!("ожидался Timeout с живым инспектом, получили {other:?}"),
    }

    // после таймаута сервер продолжает отвечать (таймаут ≠ отказ)
    let ok = server
        .call_json("echo_ok", args(json!({})), Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(ok, json!({"ok": true}));
    server.shutdown().await;
}

#[tokio::test]
async fn tool_error_text_is_carried_through() {
    let Some(cfg) = mock_config() else {
        eprintln!("SKIP: python3 не найден");
        return;
    };
    let server = BusServer::connect(cfg).await.unwrap();
    let err = server
        .call_json("fail_tool", args(json!({})), Duration::from_secs(5))
        .await
        .expect_err("isError должен стать CoreError::Tool");
    match &err {
        CoreError::Tool { tool, message } => {
            assert_eq!(tool, "fail_tool");
            assert_eq!(message, "busted by mock");
        }
        other => panic!("ожидался Tool, получили {other:?}"),
    }
    server.shutdown().await;
}

// ------------------------------------------------------- живой midi-gen ----

#[tokio::test]
async fn generate_part_produces_contract_suggestion() {
    let cfg = resolve_midi_gen();
    if !cfg.command.is_file() {
        eprintln!("SKIP: midi-gen не найден ({})", cfg.command.display());
        return;
    }
    let broken_an = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = tempfile_staging("gen");
    let mut core = CockpitCore::connect_in(broken_an, cfg, staging.clone()).await;

    // v1: basic-бас в Am — PoC-паттерн A2 E3 A3 C3 по четвертям
    let s1 = core
        .generate_part(
            Part::Bass,
            json!({"bpm": 60, "key": "A minor", "style": "basic"}),
        )
        .await
        .expect("generate_part v1");
    assert_eq!(s1.version, 1);
    assert_eq!(s1.status, SuggestionStatus::Generated);
    assert_eq!(s1.source_tool, "midi-gen.generate_bassline");
    assert!(s1.confidence > 0.0);
    assert_eq!(
        s1.notes.iter().map(|n| n.note).collect::<Vec<_>>(),
        vec![45, 52, 57, 48]
    );
    assert_eq!(
        s1.notes.iter().map(|n| n.start).collect::<Vec<_>>(),
        vec![0, 480, 960, 1440]
    );
    assert_eq!(
        s1.notes.iter().map(|n| n.channel).collect::<Vec<_>>(),
        vec![0; 4]
    );
    let file1 = staging.join("bass_v1.mid");
    assert!(file1.is_file(), "стейджинг-артефакт по контракту");
    // C2 (v0.2): превью по конвенции — если fluidsynth+SF на месте
    if std::process::Command::new("fluidsynth")
        .arg("--version")
        .output()
        .is_ok()
        && l2t_core::preview::detect_soundfont().is_some()
    {
        assert!(
            staging.join("bass_v1.wav").is_file(),
            "превью-WAV по конвенции C2"
        );
    }

    // v2: regenerate с diff-параметром — стиль меняется, версия растёт
    let s2 = core
        .regenerate(Part::Bass, json!({"style": "octaves"}))
        .await
        .expect("regenerate v2");
    assert_eq!(s2.version, 2);
    assert_eq!(s2.notes[0].note, 45); // октавный баунс от того же корня
    assert_ne!(s2.notes.len(), s1.notes.len());
    assert!(staging.join("bass_v2.mid").is_file());

    // reject текущей версии → manifest + статус
    core.reject_part(Part::Bass, 2).expect("reject");
    assert_eq!(
        core.suggestion(Part::Bass).unwrap().status,
        SuggestionStatus::Rejected
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(staging.join("manifest.json")).unwrap()).unwrap();
    // ManifestRecord: полный снимок suggestion + решение
    assert_eq!(manifest.as_array().unwrap().len(), 2); // v1 + v2 обе в логе
    assert_eq!(manifest[1]["suggestion"]["part"], json!("bass"));
    assert_eq!(manifest[1]["suggestion"]["version"], json!(2));
    assert_eq!(manifest[1]["decision"], json!("rejected"));
    assert!(manifest[0]["decision"].is_null());

    // accept без хоста — честная bounded-ошибка, НЕ тихая заглушка
    let err = core.accept_part(Part::Bass, 2).await.unwrap_err();
    assert!(err.to_string().contains("движок SoundCraft не подключён"));

    // P-Mix groundwork без движка: bounded-ошибка и снимок down
    let err = core.mix_volume(None, Some(-3.0), None).await.unwrap_err();
    assert!(err.to_string().contains("не подключён"), "got: {err}");
    let snap = core.mix_snapshot().await;
    assert_eq!(snap["engine"], json!("down"));
    assert_eq!(snap["tracks"], json!([]));

    // журнал шины накопился (для события bus_log)
    let log = core.take_bus_log();
    assert!(
        log.iter()
            .any(|e| e.command == "generate_part" && e.status.is_ok())
    );
    core.shutdown().await;
}

#[tokio::test]
async fn drums_suggestion_keeps_gm_channel() {
    let cfg = resolve_midi_gen();
    if !cfg.command.is_file() {
        eprintln!("SKIP: midi-gen не найден");
        return;
    }
    let broken_an = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(broken_an, cfg, tempfile_staging("drums")).await;
    let s = core
        .generate_part(
            Part::Drums,
            json!({"bpm": 90, "bars": 4, "variation": true}),
        )
        .await
        .expect("generate_part drums");
    // GM drum channel 10 (0-indexed 9) обязан сохраниться в notes-контракте
    assert!(!s.notes.is_empty());
    assert!(s.notes.iter().all(|n| n.channel == 9));
    core.shutdown().await;
}

// -------------------------------------------------- живой audio-analyzer ----

/// Минимальный RIFF/WAVE PCM16 mono 44100 — синус 0.5 с заданной
/// амплитудой (12000 ≈ −9.5 LUFS, вдвое тише ≈ −15.5 LUFS).
fn write_sine_wav_amp(path: &Path, amplitude: f32) {
    let sr = 44100u32;
    let n = sr / 2;
    let mut data = Vec::with_capacity((n * 2) as usize);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let s = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * amplitude;
        data.extend_from_slice(&(s as i16).to_le_bytes());
    }
    write_pcm16_wav(path, &data);
}

fn write_sine_wav(path: &Path) {
    write_sine_wav_amp(path, 12000.0);
}

/// Пульс-синус (скважность 5%): пик высокий, RMS низкий — живой crest
/// ≈ 16 дБ («удары торчат»), фундамент live-сценария GLUE. Чистый синус
/// имеет crest ≈ 3 дБ — GLUE на нём честно НЕ рождается.
fn write_burst_wav(path: &Path) {
    let sr = 44100u32;
    let n = sr / 2;
    let mut data = Vec::with_capacity((n * 2) as usize);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let s = if i % 100 < 5 {
            (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 12000.0
        } else {
            0.0
        };
        data.extend_from_slice(&(s as i16).to_le_bytes());
    }
    write_pcm16_wav(path, &data);
}

fn write_pcm16_wav(path: &Path, data: &[u8]) {
    let sr = 44100u32;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data.len() as u32).to_le_bytes())
        .unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&sr.to_le_bytes()).unwrap();
    f.write_all(&(sr * 2).to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
    f.write_all(data).unwrap();
}

fn tempfile_staging(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("l2t-core-it-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[tokio::test]
async fn analyze_loop_returns_xray_report_and_self_check() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!(
            "SKIP: audio-analyzer не найден ({})",
            an_cfg.command.display()
        );
        return;
    }
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, tempfile_staging("xray")).await;

    let wav = std::env::temp_dir().join("l2t-core-test-sine.wav");
    write_sine_wav(&wav);
    let xray = core.analyze_loop(&wav).await.expect("Loop X-Ray на синусе");
    // значения сверены с живым дампом на этом же файле
    assert_eq!(xray.key, "A minor");
    assert!((xray.key_confidence - 0.682).abs() < 0.01);
    assert!((xray.bpm - 120.0).abs() < 0.01);
    assert!((xray.lufs - -9.5).abs() < 0.1);
    assert!((xray.true_peak - -8.7).abs() < 0.1);
    assert!(xray.bands.contains_key("low_mid"));
    assert!(xray.onset_density.is_some());

    // Self-Check: баунс == тот же файл → ok (relative-key и ×2 учтены)
    let check = core.run_self_check(&wav).await.expect("Self-Check");
    assert!(check.key_match);
    assert!(check.tempo_match);
    assert_eq!(check.verdict, "ok");
    assert!((check.lufs_delta - 0.0).abs() < 0.05);

    // C5 (v0.2): копия в staging/loops и анализ копии
    let xray2 = core
        .analyze_loop_copied(&wav)
        .await
        .expect("analyze_loop_copied");
    assert!((xray2.bpm - xray.bpm).abs() < 0.01);
    let loops: Vec<_> = std::fs::read_dir(core.staging_dir().join("loops"))
        .expect("staging/loops существует")
        .filter_map(|e| e.ok())
        .collect();
    assert!(!loops.is_empty(), "копия лупа лежит в staging/loops");

    // контрактный get_bus_state: хоста нет — engine down, поля пустые
    let state = core.get_bus_state().await;
    assert_eq!(
        serde_json::to_value(&state).unwrap()["engine"],
        json!("down")
    );

    // а слоты шины видит и внутренний снимок get_mcp_slots
    let slots = core.get_mcp_slots().await;
    let an = slots["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slot"] == json!("audio-analyzer"))
        .unwrap();
    assert_eq!(an["alive"], json!(true));
    core.shutdown().await;
}

// ------------------------------------------------- P-Mix groundwork ----

/// Фасады mix_* строят точные формы команд движка (echo мока сверяет
/// фасад с движком), ошибки валидации bounded, журнал шины ведётся.
#[tokio::test]
async fn mix_facades_echo_engine_forms_on_mock() {
    let Some(cfg) = mock_mix_config() else {
        eprintln!("SKIP: python3 не найден");
        return;
    };
    let broken_an = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = tempfile_staging("mixmock");
    let mut core = CockpitCore::connect_in(broken_an, broken_midi, staging.clone()).await;
    core.attach_engine(cfg).await.expect("мок-движок");
    // громкость: абсолют и дельта; echo возвращает точную форму вызова
    let res = core
        .mix_volume(Some(&[1, 2]), Some(-3.5), None)
        .await
        .expect("mix_volume db");
    assert_eq!(res["echo"]["command"], json!("mix.volume"));
    assert_eq!(res["echo"]["params"], json!({"tracks": [1, 2], "db": -3.5}));
    assert_eq!(res["tracks"], json!(2));

    let res = core
        .mix_volume(None, None, Some(1.5))
        .await
        .expect("mix_volume delta");
    assert_eq!(
        res["echo"]["params"],
        json!({"delta_db": 1.5}),
        "без треков ключ tracks опущен"
    );

    // R8: дельта клампится до ±24 — echo движка показывает фактическую
    let res = core
        .mix_volume(None, None, Some(30.0))
        .await
        .expect("delta clamp up");
    assert_eq!(res["echo"]["params"], json!({"delta_db": 24.0}));
    let res = core
        .mix_volume(None, None, Some(-100.0))
        .await
        .expect("delta clamp down");
    assert_eq!(res["echo"]["params"], json!({"delta_db": -24.0}));

    // валидация: ровно одно из db/delta_db, диапазон db, диапазон pan
    let err = core
        .mix_volume(None, Some(-3.0), Some(1.0))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ровно одно"), "got: {err}");
    let err = core.mix_volume(None, Some(20.0), None).await.unwrap_err();
    assert!(err.to_string().contains("−144..12"), "got: {err}");
    let res = core.mix_pan(Some(&[2]), -0.3).await.expect("mix_pan");
    assert_eq!(res["echo"]["params"], json!({"tracks": [2], "pan": -0.3}));
    let err = core.mix_pan(None, 1.5).await.unwrap_err();
    assert!(err.to_string().contains("−1..1"), "got: {err}");

    let res = core.mix_mute(Some(&[1]), true).await.expect("mix_mute");
    assert_eq!(res["echo"]["params"], json!({"tracks": [1], "on": true}));
    assert_eq!(res["value"], json!(true));
    let res = core.mix_solo(None, false).await.expect("mix_solo");
    assert_eq!(res["echo"]["params"], json!({"on": false}));

    // v0.3: target "loop" без эталона X-Ray — bounded-ошибка до вызова движка
    let err = core
        .export_track(Some(&staging.join("loop-out.wav")), MasterTarget::Loop)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("нет эталона"), "got: {err}");

    // v0.3 (C8): mix_suggest без эталона X-Ray — bounded-ошибка
    let err = core
        .mix_suggest(std::path::Path::new(&staging.join("bounce.wav")))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("нет эталона"), "got: {err}");

    // движение зафиксировано в журнале шины (для события bus_log)
    let log = core.take_bus_log();
    for cmd in ["mix_volume", "mix_pan", "mix_mute", "mix_solo"] {
        assert!(
            log.iter().any(|e| e.command == cmd && e.status.is_ok()),
            "нет {cmd} в журнале шины"
        );
    }
    core.shutdown().await;
}

/// mix_snapshot и get_bus_state несут уровни треков; применённые
/// mix-команды видны в снимке (мок хранит состояние).
#[tokio::test]
async fn mix_snapshot_and_bus_state_carry_levels_on_mock() {
    let Some(cfg) = mock_mix_config() else {
        eprintln!("SKIP: python3 не найден");
        return;
    };
    let broken_an = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core =
        CockpitCore::connect_in(broken_an, broken_midi, tempfile_staging("mixsnap")).await;
    core.attach_engine(cfg).await.expect("мок-движок");

    core.mix_volume(Some(&[1]), Some(-9.5), None)
        .await
        .expect("volume");
    core.mix_mute(Some(&[2]), true).await.expect("mute");

    let snap = core.mix_snapshot().await;
    assert_eq!(snap["engine"], json!("up"));
    let tracks = snap["tracks"].as_array().unwrap();
    let bass = tracks.iter().find(|t| t["name"] == json!("Bass")).unwrap();
    assert_eq!(bass["volume_db"], json!(-9.5));
    assert_eq!(bass["pan"], json!([0.0]), "моно-пан — массив со значением");
    assert_eq!(bass["mute"], json!(false));
    let chords = tracks
        .iter()
        .find(|t| t["name"] == json!("Chords"))
        .unwrap();
    assert_eq!(chords["mute"], json!(true));
    assert_eq!(chords["solo"], json!(false));

    // get_bus_state: та же телеметрия в контрактной проекции треков
    let state = core.get_bus_state().await;
    let sv = serde_json::to_value(&state).unwrap();
    assert_eq!(sv["engine"], json!("up"));
    let master = sv["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["kind"] == json!("master"))
        .unwrap();
    assert_eq!(master["volume_db"], json!(0.0));
    assert_eq!(master["pan"], json!([-1.0, 1.0]), "стерео-пан — пара L/R");
    core.shutdown().await;
}

// --------------------------------- ратифицированный движок (этап 2) ----

/// Полный контур на ратифицированном standalone-движке (критерий этапа 2,
/// cargo-двойник оконного сценария): attach_engine → adopt_loop →
/// generate_part → accept_part (import) → bounce движка → run_self_check.
#[tokio::test]
async fn full_pipeline_on_ratified_engine() {
    let engine_cfg = resolve_soundcraft();
    if !engine_cfg.command.is_file() {
        eprintln!(
            "SKIP: soundcraft-cli не найден ({})",
            engine_cfg.command.display()
        );
        return;
    }
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!("SKIP: audio-analyzer не найден");
        return;
    }
    // движок живёт в песочнице staging (прод-семантика: staging внутри
    // automation-roots — правило №1); иначе движок честно отвергает
    // импорт из /tmp (проверено: "automation path rejected")
    let staging = tempfile_staging("engine");
    std::fs::create_dir_all(&staging).unwrap(); // roots должны существовать до старта движка
    let ws = staging.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_cfg.command,
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            ws.clone(),
            "--automation-write-root".into(),
            ws.clone(),
        ],
        env: HashMap::new(),
    };

    let mg_cfg = resolve_midi_gen();
    let mut core = CockpitCore::connect_in(an_cfg, mg_cfg, staging.clone()).await;
    core.attach_engine(engine_cfg)
        .await
        .expect("движок подключается");

    // adopt_loop: BPM+key маркер в сессию (критерий: {tempo, marker})
    let adopt = core
        .adopt_loop(90.0, "A minor", "examples/loop.wav")
        .await
        .expect("adopt_loop");
    assert_eq!(adopt.tempo, 90.0);
    assert_eq!(adopt.marker, "Key: A minor");

    // настоящий get_bus_state из движка (DAW-сессия, не слот-снимок)
    let state = core.get_bus_state().await;
    let sv = serde_json::to_value(&state).unwrap();
    assert_eq!(sv["engine"], json!("up"));
    assert_eq!(sv["tempo"], json!(90.0));
    assert_eq!(sv["key_marker"], json!("A minor"));
    assert!(sv["session_name"].is_string());

    // generate + accept: импорт партии в сессию движка
    let s = core
        .generate_part(
            Part::Bass,
            json!({"bpm": 90, "key": "A minor", "style": "syncopated"}),
        )
        .await
        .expect("generate bass");
    let acc = core
        .accept_part(Part::Bass, s.version)
        .await
        .expect("accept → import");
    assert!(!acc.imported_tracks.is_empty(), "имена треков из движка");
    assert_eq!(
        core.suggestion(Part::Bass).unwrap().status,
        SuggestionStatus::Accepted
    );
    // манифест: решение logged
    let records = l2t_core::staging::staging_read(&staging);
    assert_eq!(
        records.last().unwrap().decision,
        Some(SuggestionStatus::Accepted)
    );

    // bounce движком (та же операция, что зовёт accept-контур Self-Check)
    let bounce = staging.join("bounce_am90.wav");
    let engine = core.get_mcp_slots().await; // прогрев — снимок шины должен показать движок живым
    let _ = engine;
    // bounce движком через engine-слот ядра (ядро оркестрирует — правило №5)
    let bounce_res = core.bounce_engine(&bounce).await.expect("bounce движком");
    println!("bounce={}", bounce_res);
    assert!(bounce.is_file(), "bounce движка существует");

    // Self-Check: bounce vs X-Ray лупа (X-Ray от analyzer на bounce же —
    // эталон лупа устанавливаем analyze_loop-ом того же bounce: форма check)
    let xray_ref = core.analyze_loop(&bounce).await.expect("X-Ray bounce");
    assert!(!xray_ref.key.is_empty());
    let check = core.run_self_check(&bounce).await.expect("self check");
    assert_eq!(check.verdict, "ok"); // тот же файл — тривиально ok
    core.shutdown().await;
}

/// **Mastering Targets v0** (контракт v0.2.1): демо-сессия движка →
/// `export_track` с целью → normalize по пику → повторный замер analyzer.
/// Критерий: измеренная громкость в окне цели Spotify (|LUFS + 14| < 1.5),
/// показания движка и analyzer согласованы, пик на безопасном потолке;
/// сессия не меняется, эталон Self-Check не затирается замером экспорта.
#[tokio::test]
async fn export_track_hits_mastering_target_on_demo_session() {
    let engine_bin = resolve_soundcraft().command;
    let an_cfg = resolve_audio_analyzer();
    if !engine_bin.is_file() || !an_cfg.command.is_file() {
        eprintln!("SKIP: soundcraft-cli или audio-analyzer не найдены");
        return;
    }
    let ws = tempfile_staging("master");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin.clone(),
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots.clone(),
        ],
        env: HashMap::new(),
    };
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, ws.join("staging")).await;
    core.attach_engine(engine_cfg)
        .await
        .expect("движок подключается");

    // демо-сессия подгружается после initialize: ждём треки, иначе bounce пуст
    let mut tracks = 0;
    for _ in 0..100 {
        tracks = core.get_bus_state().await.tracks.len();
        if tracks > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(tracks > 0, "демо-сессия движка не загрузилась");
    let tracks_before = serde_json::to_value(core.get_bus_state().await).unwrap()["tracks"].clone();

    // эталон Self-Check — синус (−9.5 LUFS): замер экспорта его не подменяет
    let sine = ws.join("ref-sine.wav");
    write_sine_wav(&sine);
    let reference = core.analyze_loop(&sine).await.expect("X-Ray эталона");

    // цель Spotify: normalize по пику + независимый замер analyzer
    let export_dir = ws.join("export");
    let out = export_dir.join("spotify.wav");
    let res = core
        .export_track(Some(&out), MasterTarget::Spotify)
        .await
        .expect("export с целью");
    assert!(out.is_file(), "файл экспорта существует: {}", res.path);
    assert_eq!(res.target, MasterTarget::Spotify);
    assert_eq!(res.path, out.display().to_string());
    let m = res.mastering.as_ref().expect("блок mastering при цели");
    assert_eq!(
        (m.applied, m.measured_by),
        (MasteringApplied::Normalized, LoudnessSource::Analyzer)
    );
    assert_eq!(m.target_lufs, SPOTIFY_LUFS);
    // критерий: |LUFS − (−14)| < 1.5
    assert!(
        (m.achieved_lufs - SPOTIFY_LUFS).abs() < 1.5,
        "achieved {} LUFS — вне окна цели: {m:?}",
        m.achieved_lufs
    );
    // движок и analyzer меряют один файл согласованно; пик — на потолке
    assert!(
        (res.lufs - m.achieved_lufs).abs() < 0.5,
        "движок {} LUFS vs analyzer {}",
        res.lufs,
        m.achieved_lufs
    );
    assert!(
        (res.peak_db + 0.1).abs() < 0.05,
        "пик после normalize: {}",
        res.peak_db
    );
    assert!(
        (m.delta - (SPOTIFY_LUFS - m.achieved_lufs)).abs() < 0.02,
        "дельта: {}",
        m.delta
    );

    // цель Apple: запаса по пику хватает (+3.37 при запасе 4.25) — точный
    // гейн scratch-сессией сходится с целью, вердикт on_target
    let apple = export_dir.join("apple.wav");
    let res_apple = core
        .export_track(Some(&apple), MasterTarget::Apple)
        .await
        .expect("export apple (точный гейн)");
    assert!(apple.is_file());
    let m = res_apple
        .mastering
        .as_ref()
        .expect("блок mastering при цели");
    assert_eq!(
        (m.applied, m.measured_by),
        (MasteringApplied::Gain, LoudnessSource::Analyzer)
    );
    assert_eq!(m.target_lufs, APPLE_LUFS);
    assert_eq!(m.verdict, MasteringVerdict::OnTarget, "точный гейн: {m:?}");
    assert!(
        (m.achieved_lufs - APPLE_LUFS).abs() < 0.2,
        "achieved {} LUFS — точный гейн промахнулся: {m:?}",
        m.achieved_lufs
    );
    assert!(
        (res_apple.lufs - APPLE_LUFS).abs() < 0.3,
        "движок {} LUFS vs analyzer {}",
        res_apple.lufs,
        m.achieved_lufs
    );
    assert!(
        res_apple.peak_db < -0.1,
        "точный гейн не должен упираться в потолок: {}",
        res_apple.peak_db
    );

    // промежуточного сырого bounce не осталось
    let leftovers: Vec<String> = std::fs::read_dir(&export_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("l2t-raw"))
        .map(|e| e.path().display().to_string())
        .collect();
    assert!(
        leftovers.is_empty(),
        "остался промежуточный файл: {leftovers:?}"
    );

    // сессия движка не изменилась, эталон Self-Check жив (иначе дельта ≈ 0)
    let tracks_after = serde_json::to_value(core.get_bus_state().await).unwrap()["tracks"].clone();
    assert_eq!(tracks_before, tracks_after, "экспорт меняет сессию");
    let check = core
        .run_self_check(&out)
        .await
        .expect("Self-Check на экспорте");
    assert!(
        (check.lufs_delta - (res.lufs - reference.lufs)).abs() < 0.6,
        "lufs_delta {} — эталон подменён? (ожидалось ≈ {})",
        check.lufs_delta,
        res.lufs - reference.lufs
    );

    // без цели — bounce как есть, блока mastering нет
    let plain = export_dir.join("plain.wav");
    let res_plain = core
        .export_track(Some(&plain), MasterTarget::Bypass)
        .await
        .expect("export без цели");
    assert!(plain.is_file());
    assert_eq!(res_plain.target, MasterTarget::Bypass);
    assert!(res_plain.mastering.is_none());
    assert!(
        res_plain.lufs < res.lufs - 2.0,
        "сырой {} LUFS должен быть тише нормализованного {}",
        res_plain.lufs,
        res.lufs
    );

    // путь вне песочницы движка — bounded-ошибка, ничего не записано
    let outside = Path::new("/tmp/l2t-outside-root.wav");
    let err = core
        .export_track(Some(outside), MasterTarget::Spotify)
        .await
        .expect_err("путь вне automation-roots обязан отвергаться");
    assert!(
        err.to_string().contains("automation path rejected"),
        "текст: {err}"
    );
    assert!(!outside.exists());

    // v0.3 reference-matching: цель «loop» — громкость исходного лупа.
    // Тихий синус (−15.5 LUFS) достижим: +3.87 при запасе 4.25 — точный
    // гейн сходится с эталоном (критерий |bounce − loop| < 1.5)
    let quiet_loop = ws.join("quiet-loop.wav");
    write_sine_wav_amp(&quiet_loop, 6000.0);
    let loop_ref = core
        .analyze_loop(&quiet_loop)
        .await
        .expect("X-Ray тихого лупа");
    let loop_out = export_dir.join("loop-match.wav");
    let res_loop = core
        .export_track(Some(&loop_out), MasterTarget::Loop)
        .await
        .expect("export с target loop");
    assert!(loop_out.is_file());
    let m = res_loop
        .mastering
        .as_ref()
        .expect("блок mastering при цели");
    assert_eq!(
        (m.applied, m.measured_by, m.target_lufs),
        (
            MasteringApplied::Gain,
            LoudnessSource::Analyzer,
            loop_ref.lufs
        )
    );
    assert_eq!(m.verdict, MasteringVerdict::OnTarget, "точный мэтч: {m:?}");
    assert!(
        (m.achieved_lufs - loop_ref.lufs).abs() < 1.5,
        "критерий reference-matching: achieved {} vs loop {}",
        m.achieved_lufs,
        loop_ref.lufs
    );

    // clamp: громкий эталон (−9.5) требует +9.87 при запасе 4.25 — только
    // normalize-потолок и честный below_target
    let loud_loop = ws.join("loud-loop.wav");
    write_sine_wav(&loud_loop);
    core.analyze_loop(&loud_loop)
        .await
        .expect("X-Ray громкого лупа");
    let clamped = export_dir.join("loop-clamped.wav");
    let res_clamped = core
        .export_track(Some(&clamped), MasterTarget::Loop)
        .await
        .expect("export с target loop (clamp)");
    let m = res_clamped
        .mastering
        .as_ref()
        .expect("блок mastering при цели");
    assert_eq!(
        (m.applied, m.verdict),
        (MasteringApplied::Normalized, MasteringVerdict::BelowTarget),
        "запаса до громкости лупа не хватает: {m:?}"
    );
    assert!(
        (m.achieved_lufs + 15.12).abs() < 0.3,
        "normalize-потолок: {}",
        m.achieved_lufs
    );

    // пустая сессия: громкости нет — честный silent, без второй отрисовки
    let empty_engine = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    core.attach_engine(empty_engine)
        .await
        .expect("пустой движок");
    let empty = export_dir.join("empty.wav");
    let res_empty = core
        .export_track(Some(&empty), MasterTarget::Apple)
        .await
        .expect("export пустой сессии");
    assert!(empty.is_file());
    let m = res_empty
        .mastering
        .as_ref()
        .expect("блок mastering при цели");
    assert_eq!(
        (m.applied, m.verdict),
        (MasteringApplied::Untouched, MasteringVerdict::Silent)
    );
    core.shutdown().await;
}

// ------------------------------------------------------------- R1 ----

/// Self-Check не подменяет эталон лупа: analyze_loop → run_self_check(b1)
/// → run_self_check(b2), и lufs_delta обязано быть b2.lufs − loop.lufs
/// (до фикса второй Self-Check сравнивал b2 с b1).
#[tokio::test]
async fn self_check_keeps_loop_reference() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!("SKIP: audio-analyzer не найден");
        return;
    }
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, tempfile_staging("r1")).await;

    let loop_file = std::env::temp_dir().join("l2t-r1-loop.wav");
    write_sine_wav_amp(&loop_file, 6000.0); // ≈ −15.5 LUFS
    let loop_ref = core.analyze_loop(&loop_file).await.expect("эталон лупа");

    let b1 = std::env::temp_dir().join("l2t-r1-b1.wav");
    write_sine_wav(&b1); // ≈ −9.5 LUFS
    core.run_self_check(&b1).await.expect("self-check b1");

    let b2 = std::env::temp_dir().join("l2t-r1-b2.wav");
    write_sine_wav_amp(&b2, 3000.0); // ≈ −21.5 LUFS
    let check2 = core.run_self_check(&b2).await.expect("self-check b2");

    let b2_report = core.analyze_report(&b2, "probe").await.expect("отчёт b2");
    let expected = b2_report.lufs - loop_ref.lufs;
    assert!(
        (check2.lufs_delta - expected).abs() < 0.1,
        "lufs_delta {} != b2.lufs − loop.lufs ({expected}) — эталон подменён",
        check2.lufs_delta
    );
    core.shutdown().await;
}

/// R5: bounce вне workspace анализируется по КОПИИ из staging/loops
/// (правило №1 шины живёт в ядре; мок остаётся верным).
#[tokio::test]
async fn self_check_copies_outside_workspace_bounce() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!("SKIP: audio-analyzer не найден");
        return;
    }
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = tempfile_staging("r5");
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, staging.clone()).await;

    let loop_file = std::env::temp_dir().join("l2t-r5-loop.wav");
    write_sine_wav(&loop_file);
    core.analyze_loop(&loop_file).await.expect("эталон лупа");

    // bounce вне workspace: staging живёт в /tmp (родитель = /tmp), поэтому
    // файл кладём в /var/tmp — он не начинается с workspace-пути
    let outside = std::path::PathBuf::from("/var/tmp/l2t-r5-outside-bounce.wav");
    write_sine_wav(&outside);
    let check = core
        .run_self_check(&outside)
        .await
        .expect("self-check на копии");
    assert_eq!(check.verdict, "ok", "тот же сигнал — тривиально ok");

    // копия появилась в staging/loops, а оригинал остался на месте
    let copies: Vec<String> = std::fs::read_dir(staging.join("loops"))
        .expect("staging/loops существует")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        copies.iter().any(|f| f.contains("l2t-r5-outside-bounce")),
        "копии bounce в staging/loops: {copies:?}"
    );
    assert!(outside.is_file(), "оригинал не перемещается");
    core.shutdown().await;
}

/// R6: engine down — mix_suggest падает ДО анализа bounce: журнал шины
/// не содержит analyzer-вызовов с командой mix_suggest.
#[tokio::test]
async fn mix_suggest_checks_engine_before_analysis() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!("SKIP: audio-analyzer не найден");
        return;
    }
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, tempfile_staging("r6")).await;

    let loop_file = std::env::temp_dir().join("l2t-r6-loop.wav");
    write_sine_wav(&loop_file);
    core.analyze_loop(&loop_file).await.expect("эталон лупа");
    core.take_bus_log(); // журнал очищен — дальше только mix_suggest

    let bounce = std::env::temp_dir().join("l2t-r6-bounce.wav");
    write_sine_wav(&bounce);
    let err = core.mix_suggest(&bounce).await.unwrap_err();
    assert!(err.to_string().contains("движок"), "got: {err}");

    let log = core.take_bus_log();
    assert!(
        !log.iter().any(|e| e.command == "mix_suggest"),
        "анализатор зря вызывался до engine-чека"
    );
    core.shutdown().await;
}

// ------------------------------------------ Acceptance + Mix (v0.3) ----

fn mk_sug(version: u64, part: Part) -> l2t_core::contract::Suggestion {
    l2t_core::contract::Suggestion {
        version,
        part,
        notes: vec![],
        rationale: "тест статистики".into(),
        confidence: 1.0,
        source_tool: "midi-gen.generate_bassline".into(),
        params: json!({"bpm": 90}),
        status: SuggestionStatus::Generated,
    }
}

/// C7: агрегаты манифеста; пустой манифест — нули и rate: null без ошибки.
#[tokio::test]
async fn acceptance_stats_aggregate_and_empty() {
    let broken = |name| ServerConfig {
        name,
        command: PathBuf::from("/nonexistent/binary"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = std::env::temp_dir().join("l2t-acc-stats");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).unwrap();
    let core = CockpitCore::connect_in(
        broken("audio-analyzer"),
        broken("midi-gen"),
        staging.clone(),
    )
    .await;

    let s0 = core.get_acceptance_stats();
    assert_eq!(s0.total, 0);
    assert_eq!(s0.accepted, 0);
    assert!(s0.rate.is_none(), "решений нет — rate честно null");
    assert_eq!(s0.per_part.len(), 3);

    // 2 accepted + 1 rejected + 1 без решения
    l2t_core::staging::staging_append(&staging, &mk_sug(1, Part::Bass)).unwrap();
    l2t_core::staging::staging_append(&staging, &mk_sug(1, Part::Chords)).unwrap();
    l2t_core::staging::staging_append(&staging, &mk_sug(1, Part::Drums)).unwrap();
    l2t_core::staging::staging_append(&staging, &mk_sug(2, Part::Bass)).unwrap();
    l2t_core::staging::staging_log_decision(&staging, Part::Bass, 1, SuggestionStatus::Accepted)
        .unwrap();
    l2t_core::staging::staging_log_decision(&staging, Part::Chords, 1, SuggestionStatus::Accepted)
        .unwrap();
    l2t_core::staging::staging_log_decision(&staging, Part::Drums, 1, SuggestionStatus::Rejected)
        .unwrap();

    let s = core.get_acceptance_stats();
    assert!(s.manifest_ok, "пустой манифест — легальное пусто (R4)");
    assert_eq!(s.total, 4);
    assert_eq!(s.accepted, 2);
    assert_eq!(
        s.rejected, 1,
        "R3: rejected самосогласован (decided = acc + rej)"
    );
    assert_eq!(s.rate, Some(0.6667), "2 из 3 решённых");
    let bass = s.per_part.iter().find(|p| p.part == Part::Bass).unwrap();
    assert_eq!((bass.total, bass.accepted, bass.rejected), (2, 1, 0));
    let drums = s.per_part.iter().find(|p| p.part == Part::Drums).unwrap();
    assert_eq!((drums.total, drums.accepted, drums.rejected), (1, 0, 1));

    // R4: битый манифест отличим от пустого — manifest_ok: false
    std::fs::write(staging.join("manifest.json"), b"{broken").unwrap();
    let broken_stats = core.get_acceptance_stats();
    assert!(
        !broken_stats.manifest_ok,
        "битый манифест — error-состояние панели"
    );
    assert_eq!(broken_stats.total, 0);
    core.shutdown().await;
}

/// C8: mix_suggest (анализ bounce + снимок) → гейн-предложение мастеру,
/// apply_mix двигает громкость мастера на дельту; master_target честно
/// не применяется.
#[tokio::test]
async fn mix_suggest_and_apply_on_standalone_engine() {
    let engine_bin = resolve_soundcraft().command;
    let an_cfg = resolve_audio_analyzer();
    if !engine_bin.is_file() || !an_cfg.command.is_file() {
        eprintln!("SKIP: soundcraft-cli или audio-analyzer не найдены");
        return;
    }
    let ws = tempfile_staging("mixsug");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, ws.join("staging")).await;
    core.attach_engine(engine_cfg).await.expect("движок");
    for _ in 0..100 {
        if !core.get_bus_state().await.tracks.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        !core.get_bus_state().await.tracks.is_empty(),
        "демо не загрузилась"
    );

    // эталон — тихий синус (−15.5 LUFS); демо тише его на ~3.9 дБ
    let quiet = ws.join("quiet-loop.wav");
    write_sine_wav_amp(&quiet, 6000.0);
    let loop_ref = core.analyze_loop(&quiet).await.expect("X-Ray эталона");

    let raw = ws.join("mix-raw.wav");
    core.bounce_engine(&raw).await.expect("bounce демо");
    let sug = core.mix_suggest(&raw).await.expect("mix_suggest");
    let summary = sug.summary.as_ref().expect("bounce-режим несёт сводку");
    assert!(
        (summary.loop_lufs - loop_ref.lufs).abs() < 0.3,
        "loop_lufs из эталона: {}",
        summary.loop_lufs
    );
    assert!(
        (summary.bounce_lufs + 19.37).abs() < 0.3,
        "bounce LUFS: {}",
        summary.bounce_lufs
    );
    assert!(summary.targets.contains_key("loop"));
    let gain = sug
        .suggestions
        .iter()
        .find(|p| p.kind == MixProposalKind::GainBalance)
        .expect("гейн-предложение мастеру");
    assert_eq!(gain.target.track_name, "Master 1");
    assert!(
        (gain.proposed.delta_db.expect("delta_db") - 3.87).abs() < 0.3,
        "дельта к громкости лупа: {gain:?}"
    );
    assert!((0.5..=0.75).contains(&gain.confidence), "честный conf");
    let mut ids: Vec<String> = sug.suggestions.iter().map(|p| p.id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), sug.suggestions.len(), "id уникальны");

    // master_target — карточка-ссылка: apply честно отказывает ПО ТИПУ
    // (отпечаток ещё свежий; R7-отказ «устарел» после применений —
    // отдельный тест apply_mix_rejects_stale_proposals)
    let mut link = gain.clone();
    link.id = "mix-link".into();
    link.kind = MixProposalKind::MasterTarget;
    let res2 = core.apply_mix(std::slice::from_ref(&link)).await;
    assert!(res2.applied.is_empty());
    assert_eq!(res2.failed.len(), 1);
    assert!(
        res2.failed[0].error.contains("не применяется"),
        "{:?}",
        res2.failed
    );

    // apply: громкость мастера вырастает ровно на дельту
    let res = core.apply_mix(std::slice::from_ref(gain)).await;
    assert!(res.failed.is_empty(), "failed: {:?}", res.failed);
    assert_eq!(res.applied.len(), 1);
    assert_eq!(res.applied[0].command, "mix.volume");
    let snap = core.mix_snapshot().await;
    let master = snap["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == json!("Master 1"))
        .unwrap();
    let vol = master["volume_db"].as_f64().unwrap();
    assert!(
        (vol - gain.proposed.delta_db.unwrap()).abs() < 0.02,
        "volume после apply: {vol}"
    );
    core.shutdown().await;
}

/// R7: suggest → ручное изменение микса → apply старых предложений —
/// bounded-отказ «снимок устарел»; предложение без fingerprint (старый
/// клиент) применяется как раньше; повторный suggest снимает свежий
/// отпечаток и apply снова зелёный.
#[tokio::test]
async fn apply_mix_rejects_stale_proposals() {
    let engine_bin = resolve_soundcraft().command;
    let an_cfg = resolve_audio_analyzer();
    if !engine_bin.is_file() || !an_cfg.command.is_file() {
        eprintln!("SKIP: soundcraft-cli или audio-analyzer не найдены");
        return;
    }
    let ws = tempfile_staging("stale");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(an_cfg, broken_midi, ws.join("staging")).await;
    core.attach_engine(engine_cfg).await.expect("движок");
    for _ in 0..100 {
        if !core.get_bus_state().await.tracks.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let quiet = ws.join("quiet-loop.wav");
    write_sine_wav_amp(&quiet, 6000.0);
    core.analyze_loop(&quiet).await.expect("эталон лупа");
    let raw = ws.join("mix-raw.wav");
    core.bounce_engine(&raw).await.expect("bounce демо");

    let sug = core.mix_suggest(&raw).await.expect("mix_suggest");
    let gain = sug
        .suggestions
        .iter()
        .find(|p| p.kind == MixProposalKind::GainBalance)
        .expect("гейн-предложение")
        .clone();
    assert!(
        gain.fingerprint.is_some(),
        "suggest обязан ставить отпечаток (R7)"
    );

    // ручное изменение микса после suggest (имитация рук в SoundCraft)
    core.mix_volume(Some(&[gain.target.track_id]), None, Some(0.5))
        .await
        .expect("ручной гейн");

    let stale = core.apply_mix(std::slice::from_ref(&gain)).await;
    assert!(stale.applied.is_empty(), "устаревшее не применяется");
    assert_eq!(stale.failed.len(), 1);
    assert!(
        stale.failed[0].error.contains("устарел"),
        "текст отказа: {:?}",
        stale.failed
    );

    // back-compat: предложение без fingerprint (старый клиент) — без сверки
    let mut legacy = gain.clone();
    legacy.fingerprint = None;
    let res = core.apply_mix(std::slice::from_ref(&legacy)).await;
    assert!(res.failed.is_empty(), "fp: None применяется как раньше");
    assert_eq!(res.applied.len(), 1);

    // повторный suggest снимает свежий отпечаток — apply снова зелёный
    let sug2 = core.mix_suggest(&raw).await.expect("повторный suggest");
    if let Some(p) = sug2
        .suggestions
        .iter()
        .find(|p| p.kind == MixProposalKind::GainBalance)
    {
        let res2 = core.apply_mix(std::slice::from_ref(p)).await;
        assert!(
            res2.failed.is_empty(),
            "свежее применяется: {:?}",
            res2.failed
        );
    }
    core.shutdown().await;
}

/// R14: после рестарта suggestions восстанавливаются из манифеста —
/// нумерация продолжается (generate даёт v3 после v1/v2), regenerate
/// работает без предварительного generate, статусы решений сохраняются.
#[tokio::test]
async fn suggestions_restore_and_version_continuation() {
    let mg_cfg = resolve_midi_gen();
    if !mg_cfg.command.is_file() {
        eprintln!("SKIP: midi-gen не найден");
        return;
    }
    let broken_an = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = tempfile_staging("r14");
    // подготовка манифеста: bass v1 accepted + chords v1 rejected;
    // params bass — полная форма генератора (regenerate восстанавливает
    // параметры из последней записи)
    let mut bass_v1 = mk_sug(1, Part::Bass);
    bass_v1.params = json!({"bpm": 90, "key": "A minor", "style": "syncopated"});
    l2t_core::staging::staging_append(&staging, &bass_v1).unwrap();
    l2t_core::staging::staging_log_decision(&staging, Part::Bass, 1, SuggestionStatus::Accepted)
        .unwrap();
    l2t_core::staging::staging_append(&staging, &mk_sug(1, Part::Chords)).unwrap();
    l2t_core::staging::staging_log_decision(&staging, Part::Chords, 1, SuggestionStatus::Rejected)
        .unwrap();

    // «рестарт»: новое ядро на том же staging
    let mut core =
        CockpitCore::connect_in(broken_an.clone(), mg_cfg.clone(), staging.clone()).await;
    let restored = core.suggestion(Part::Bass).expect("bass восстановлен");
    assert_eq!(
        (restored.version, restored.status),
        (1, SuggestionStatus::Accepted)
    );
    let chords = core.suggestion(Part::Chords).expect("chords восстановлен");
    assert_eq!(chords.status, SuggestionStatus::Rejected);

    // regenerate БЕЗ предварительного generate — работает (версия 2)
    let s2 = core
        .regenerate(Part::Bass, json!({"style": "octaves"}))
        .await
        .expect("regenerate после рестарта");
    assert_eq!(s2.version, 2, "нумерация продолжается с манифеста");
    assert!(staging.join("bass_v2.mid").is_file(), "артефакт v2");

    // generate продолжает: v3
    let s3 = core
        .generate_part(Part::Bass, json!({"bpm": 90, "key": "A minor"}))
        .await
        .expect("generate после рестарта");
    assert_eq!(s3.version, 3);

    // restore не подменяет решение: accept на не-текущей версии — bounded
    let err = core.accept_part(Part::Bass, 1).await.unwrap_err();
    assert!(
        !err.to_string().contains("нет предложения"),
        "предложение восстановлено: {err}"
    );
    core.shutdown().await;
}

/// C11: эталон лупа переживает рестарт ядра — analyze_loop пишет
/// loop_ref в staging, новый CockpitCore на том же staging читает его;
/// до первого analyze_loop — None (честный empty-state).
#[tokio::test]
async fn loop_reference_persists_across_core_restart() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!("SKIP: audio-analyzer не найден");
        return;
    }
    let broken_midi = ServerConfig {
        name: "midi-gen",
        command: PathBuf::from("/nonexistent/l2t-midi-gen"),
        args: vec![],
        env: HashMap::new(),
    };
    let staging = tempfile_staging("c11");
    let mut core =
        CockpitCore::connect_in(an_cfg.clone(), broken_midi.clone(), staging.clone()).await;

    // до анализа — эталона нет
    assert!(core.loop_reference().is_none(), "свежее ядро без эталона");

    let loop_file = std::env::temp_dir().join("l2t-c11-loop.wav");
    write_sine_wav_amp(&loop_file, 6000.0);
    core.analyze_loop(&loop_file).await.expect("анализ лупа");
    let ref1 = core.loop_reference().expect("эталон после analyze_loop");
    assert_eq!(ref1.loop_path, loop_file.display().to_string());
    core.shutdown().await;

    // «рестарт»: новый CockpitCore на том же staging видит эталон
    let core2 = CockpitCore::connect_in(an_cfg, broken_midi, staging).await;
    let ref2 = core2.loop_reference().expect("эталон пережил рестарт");
    assert_eq!(ref2.loop_path, ref1.loop_path);
    core2.shutdown().await;
}

/// C9: свои дорожки из окна — import_mid/import_audio принимают путь
/// ВНЕ workspace (правило №1: копия в staging/imports), движок добавляет
/// дорожки в пустую рабочую сессию; движок не жив — bounded-ошибка.
#[tokio::test]
async fn import_track_passthrough_copies_outside_files() {
    let engine_bin = resolve_soundcraft().command;
    if !engine_bin.is_file() {
        eprintln!("SKIP: soundcraft-cli не найден");
        return;
    }
    let example_mid = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/minor_piano_strings_title.mid");
    if !example_mid.is_file() {
        eprintln!("SKIP: examples/minor_piano_strings_title.mid не найден");
        return;
    }

    let ws = tempfile_staging("c9");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        // без --demo: пустая рабочая сессия — импорт создаёт первые треки
        args: vec![
            "mcp".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(
        ServerConfig {
            name: "audio-analyzer",
            command: PathBuf::from("/nonexistent/mcp-server"),
            args: vec![],
            env: HashMap::new(),
        },
        ServerConfig {
            name: "midi-gen",
            command: PathBuf::from("/nonexistent/l2t-midi-gen"),
            args: vec![],
            env: HashMap::new(),
        },
        ws.join("staging"),
    )
    .await;
    core.attach_engine(engine_cfg).await.expect("движок");
    assert!(
        core.get_bus_state().await.tracks.is_empty(),
        "пустая сессия"
    );

    // свои файлы ВНЕ workspace (staging.parent() = /tmp, /var/tmp — снаружи)
    let outside_dir = std::path::PathBuf::from("/var/tmp");
    let mid = outside_dir.join("l2t-c9-melody.mid");
    std::fs::copy(&example_mid, &mid).expect("копия .mid вне workspace");
    let wav = outside_dir.join("l2t-c9-tone.wav");
    write_sine_wav(&wav);

    // импорт MIDI: passthrough отдаёт tracks движка, дорожки появляются
    let res_mid = core.import_mid(&mid).await.expect("import_mid");
    assert!(
        !res_mid["tracks"]
            .as_array()
            .expect("tracks в ответе")
            .is_empty(),
        "форма движка (mid): {res_mid}"
    );
    // импорт AUDIO: у file.import_audio своя форма — imported[{track,…}]
    let res_wav = core.import_audio(&wav).await.expect("import_audio");
    assert!(
        !res_wav["imported"]
            .as_array()
            .expect("imported в ответе")
            .is_empty(),
        "форма движка (audio): {res_wav}"
    );

    // в сессии все импортированные дорожки (пример несёт 5 MIDI-треков
    // + 1 аудио); копии — в staging/imports
    let mid_tracks = res_mid["tracks"].as_array().unwrap().len();
    let state = core.get_bus_state().await;
    assert_eq!(
        state.tracks.len(),
        mid_tracks + 1,
        "mid ({mid_tracks}) + wav (1) в сессии"
    );
    let imports: Vec<String> = std::fs::read_dir(ws.join("staging").join("imports"))
        .expect("staging/imports")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(imports.len(), 2, "копии импортов: {imports:?}");
    assert!(mid.is_file() && wav.is_file(), "оригиналы не перемещаются");

    // битый путь: файла нет — bounded-ошибка копирования (детерминированная
    // на вне-workspace пути), движок не зовётся
    let missing = std::path::PathBuf::from("/var/tmp/l2t-c9-nonexistent.mid");
    let err = core.import_mid(&missing).await.unwrap_err();
    assert!(
        err.to_string().contains("копия в staging не удалась"),
        "got: {err}"
    );

    // движок не жив — bounded-ошибка (проверка на ядре без движка)
    let mut core2 = CockpitCore::connect_in(
        ServerConfig {
            name: "audio-analyzer",
            command: PathBuf::from("/nonexistent/mcp-server"),
            args: vec![],
            env: HashMap::new(),
        },
        ServerConfig {
            name: "midi-gen",
            command: PathBuf::from("/nonexistent/l2t-midi-gen"),
            args: vec![],
            env: HashMap::new(),
        },
        tempfile_staging("c9-noengine"),
    )
    .await;
    let err = core2.import_audio(&wav).await.unwrap_err();
    assert!(err.to_string().contains("движок"), "got: {err}");
    let err = core2.import_mid(&mid).await.unwrap_err();
    assert!(err.to_string().contains("движок"), "got: {err}");
    core2.shutdown().await;
    core.shutdown().await;
}

/// C10: mix_suggest_session без bounce — карточки из живого снимка:
/// mute трека отражается предложением сразу, эталон-нет → bounded.
#[tokio::test]
async fn mix_suggest_session_reflects_live_session() {
    let engine_bin = resolve_soundcraft().command;
    if !engine_bin.is_file() {
        eprintln!("SKIP: soundcraft-cli не найден");
        return;
    }
    let ws = tempfile_staging("c10");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let broken = ServerConfig {
        name: "audio-analyzer",
        command: PathBuf::from("/nonexistent/mcp-server"),
        args: vec![],
        env: HashMap::new(),
    };
    let example_mid = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/minor_piano_strings_title.mid");
    let mut core = CockpitCore::connect_in(broken.clone(), broken, ws.join("staging")).await;
    core.attach_engine(engine_cfg).await.expect("движок");

    // эталон-нет (анализатора нет, analyze_loop не звался) — bounded
    let err = core.mix_suggest_session().await.unwrap_err();
    assert!(
        err.to_string().contains("эталон сессии окна не хранится"),
        "got: {err}"
    );

    // C11: пишем loop_ref вручную (симуляция «луп анализировали вчера»)
    // — предусловие снято без bounce и без анализатора
    l2t_core::staging::loop_ref_write(&ws.join("staging"), "/ws/loop.wav").unwrap();
    let sug = core
        .mix_suggest_session()
        .await
        .expect("session suggestions");
    assert_eq!(sug.mode, l2t_core::contract::MixSource::Session);
    assert!(sug.summary.is_none(), "по сессии LUFS нет — сводки нет");
    assert!(sug.suggestions.is_empty(), "пустая сессия — пусто честно");

    // дорожки для диагностики — импорт своих файлов (C9, вне workspace)
    let outside_mid = std::path::PathBuf::from("/var/tmp/l2t-c10-melody.mid");
    std::fs::copy(&example_mid, &outside_mid).expect("копия .mid вне workspace");
    let imported = core.import_mid(&outside_mid).await.expect("import_mid");
    let track_id = imported["tracks"][0]
        .as_u64()
        .expect("tracks[0] в ответе движка");

    // mute трека отражается диагностикой без bounce
    core.mix_mute(Some(&[track_id]), true).await.expect("mute");
    let sug2 = core
        .mix_suggest_session()
        .await
        .expect("session после mute");
    assert!(
        sug2.suggestions
            .iter()
            .any(|p| p.kind == MixProposalKind::MuteCheck && p.target.track_id == track_id),
        "mute-диагностика: {sug2:?}"
    );
    // отпечаток R7 на карточках сессии
    assert!(
        sug2.suggestions.iter().all(|p| p.fingerprint.is_some()),
        "fp обязателен"
    );
    // снимем mute — диагностика уходит (без bounce, живой snapshot)
    core.mix_mute(Some(&[track_id]), false)
        .await
        .expect("unmute");
    let sug3 = core
        .mix_suggest_session()
        .await
        .expect("session после unmute");
    assert!(
        !sug3
            .suggestions
            .iter()
            .any(|p| p.target.track_id == track_id && p.delta_display == "заглушён"),
        "после unmute диагностика уходит: {sug3:?}"
    );
    core.shutdown().await;
}

/// C12: master-словарь на демо-сессии — get_chains видит maximizer
/// verbatim (pre-state), insert_plugin в свободный слот, занятый слот
/// bounded, insert_params правит ручки существующего, remove возвращает
/// пустоту, плагин вне каталога — bounded.
#[tokio::test]
async fn master_chains_and_inserts_on_demo_session() {
    let engine_bin = resolve_soundcraft().command;
    if !engine_bin.is_file() {
        eprintln!("SKIP: soundcraft-cli не найден");
        return;
    }
    let ws = tempfile_staging("c12");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(
        ServerConfig {
            name: "audio-analyzer",
            command: PathBuf::from("/nonexistent/mcp-server"),
            args: vec![],
            env: HashMap::new(),
        },
        ServerConfig {
            name: "midi-gen",
            command: PathBuf::from("/nonexistent/l2t-midi-gen"),
            args: vec![],
            env: HashMap::new(),
        },
        ws.join("staging"),
    )
    .await;
    core.attach_engine(engine_cfg).await.expect("движок");
    for _ in 0..100 {
        if !core.get_bus_state().await.tracks.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        !core.get_bus_state().await.tracks.is_empty(),
        "демо не загрузилась"
    );

    // pre-state: цепь мастера — maximizer в слоте 0, params дословно
    let chains = core.get_chains("Master 1").await.expect("get_chains");
    assert_eq!(chains.track, "Master 1");
    let maximizer = chains
        .slots
        .iter()
        .find(|s| s.plugin == "maximizer")
        .expect("демо-maximizer на мастере");
    assert_eq!(maximizer.slot, serde_json::json!(0));
    assert!(!maximizer.bypass);
    assert!(
        maximizer.params.get("ceiling").is_some(),
        "pre-state дословно: {}",
        maximizer.params
    );

    // плагин вне каталога — bounded до движка
    let mut p = InsertPluginInput {
        track: "Master 1".into(),
        plugin: "not_a_plugin".into(),
        slot: None,
        params: None,
    };
    let err = core
        .insert_plugin(&p.track, &p.plugin, p.slot, p.params.as_ref())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("не в каталоге"), "got: {err}");

    // слот вне 0..9 — bounded
    let err = core.insert_remove("Master 1", 42).await.unwrap_err();
    assert!(err.to_string().contains("0..9"), "got: {err}");

    // занятый слот 0 — bounded (движок молча заменил бы — ядро отказывает)
    p.plugin = "saturator".into();
    p.slot = Some(0);
    let err = core
        .insert_plugin(&p.track, &p.plugin, p.slot, p.params.as_ref())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("занят"), "got: {err}");

    // вставка в свободный слот: eq_7band с params, ответ {slot, params_applied}
    p.plugin = "eq_7band".into();
    p.slot = Some(5);
    let mut eq_params = std::collections::BTreeMap::new();
    eq_params.insert("hpf_freq".to_string(), serde_json::json!(40.0));
    p.params = Some(eq_params.clone());
    let res = core
        .insert_plugin(&p.track, &p.plugin, p.slot, p.params.as_ref())
        .await
        .expect("insert_plugin в свободный слот");
    assert_eq!(res["slot"], serde_json::json!(5));
    assert_eq!(res["params_applied"]["hpf_freq"], serde_json::json!(40.0));

    // chains видят вставку
    let chains = core
        .get_chains("Master 1")
        .await
        .expect("chains после insert");
    let eq = chains
        .slots
        .iter()
        .find(|s| s.slot == serde_json::json!(5))
        .expect("eq в цепи");
    assert_eq!(eq.plugin, "eq_7band");

    // правка существующего (занятый слот — легальный insert_params):
    // pre-state дословно отражается в chains
    let mut batch = std::collections::BTreeMap::new();
    batch.insert("threshold".to_string(), serde_json::json!(-3.0));
    let r = core
        .insert_params("Master 1", 0, &batch)
        .await
        .expect("insert_params");
    assert!(!r.to_string().is_empty());
    let chains = core
        .get_chains("Master 1")
        .await
        .expect("chains после правки");
    let max = chains
        .slots
        .iter()
        .find(|s| s.plugin == "maximizer")
        .unwrap();
    assert_eq!(
        max.params["threshold"],
        serde_json::json!(-3.0),
        "pre-state виден дословно"
    );

    // bypass-тумблер туда-обратно
    let r = core
        .insert_bypass("Master 1", 0, true)
        .await
        .expect("bypass");
    assert_eq!(r["bypass"], serde_json::json!(true));
    let r = core
        .insert_bypass("Master 1", 0, false)
        .await
        .expect("bypass off");
    assert_eq!(r["bypass"], serde_json::json!(false));

    // insert_param на пустой слот — bounded-ошибка движка («empty slot»)
    let err = core
        .insert_param("Master 1", 9, "threshold", -3.0)
        .await
        .unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("empty slot"),
        "got: {err}"
    );

    // remove возвращает слот в пустоту
    core.insert_remove("Master 1", 5)
        .await
        .expect("insert_remove");
    let chains = core
        .get_chains("Master 1")
        .await
        .expect("chains после remove");
    assert!(
        !chains.slots.iter().any(|s| s.slot == serde_json::json!(5)),
        "слот 5 после remove: {:?}",
        chains.slots
    );
    core.shutdown().await;
}

// ----------------------------------- Master-карточки (спека master) ----

/// Регресс мастеринга на живом движке (спека ui-mastering-v0 §3–§5):
/// каждый тип карточки рождается/не рождается по правилу, занятый слот
/// даёт карточку правки, применение — через apply-культуру apply_mix.
#[tokio::test]
async fn master_suggest_births_cards_per_rules_and_applies_via_slots() {
    let an_cfg = resolve_audio_analyzer();
    if !an_cfg.command.is_file() {
        eprintln!(
            "SKIP: audio-analyzer не найден ({})",
            an_cfg.command.display()
        );
        return;
    }
    let engine_bin = resolve_soundcraft().command;
    if !engine_bin.is_file() {
        eprintln!("SKIP: soundcraft-cli не найден");
        return;
    }
    let ws = tempfile_staging("master-cards");
    std::fs::create_dir_all(&ws).unwrap();
    let roots = ws.display().to_string();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--demo".into(),
            "--automation-read-root".into(),
            roots.clone(),
            "--automation-write-root".into(),
            roots,
        ],
        env: HashMap::new(),
    };
    let mut core = CockpitCore::connect_in(
        an_cfg,
        ServerConfig {
            name: "midi-gen",
            command: PathBuf::from("/nonexistent/l2t-midi-gen"),
            args: vec![],
            env: HashMap::new(),
        },
        ws.join("staging"),
    )
    .await;
    core.attach_engine(engine_cfg).await.expect("движок");
    for _ in 0..100 {
        if !core.get_bus_state().await.tracks.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        !core.get_bus_state().await.tracks.is_empty(),
        "демо не загрузилась"
    );

    // сценарий 1: луп проанализирован (эталон) и добавлен дорожкой (C9).
    // Файл — пульс-синус: crest ≈ 16 дБ (GLUE рождаётся), TP ≈ −8.7
    // (CEILING честно молчит), спектр 440 Гц без суба (SHELF молчит)
    let wav = std::path::PathBuf::from("/var/tmp/l2t-master-loop.wav");
    write_burst_wav(&wav);
    core.analyze_loop(&wav).await.expect("эталон лупа");
    let imported = core.import_audio(&wav).await.expect("луп дорожкой");
    assert!(
        !imported["imported"]
            .as_array()
            .expect("imported[]")
            .is_empty()
    );
    // движок называет трек по имени файла в imports ({ts}_{stem}) —
    // берём фактическое имя из снимка (резолв по стему, как в ядре)
    let track_name = {
        let snap = core.mix_snapshot().await;
        snap["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| {
                t["kind"].as_str() != Some("master")
                    && t["name"].as_str().unwrap_or("").contains("l2t-master-loop")
            })
            .and_then(|t| t["name"].as_str())
            .expect("луп дорожкой в сессии")
            .to_string()
    };

    // MASTER-карточки сценария 1: GAIN (RULE — пульс тише −14), GLUE
    // (GUESS по crest ≈ 16); CEILING честно молчит (TP −8.7 в запасе),
    // TONAL на loop_track не рождается (это ветка мастера), SHELF/SUB
    // не рождается (суб пульса не перекачан — медиане сравнивать не с чем)
    let sug = core
        .master_suggest(MasterSubject::LoopTrack, Some(MasterTarget::Spotify), None)
        .await
        .expect("master_suggest loop_track");
    use l2t_core::contract::MixProposalKind as K;
    assert_eq!(sug.mode, l2t_core::contract::MixSource::Master);
    assert!(
        sug.suggestions
            .iter()
            .all(|p| p.subject == Some(MasterSubject::LoopTrack)),
        "бейдж субъекта на всех карточках"
    );
    assert!(
        sug.suggestions.iter().all(|p| p.fingerprint.is_some()),
        "R7-отпечаток на всех карточках"
    );
    let gain = sug
        .suggestions
        .iter()
        .find(|p| p.kind == K::GainBalance)
        .expect("GAIN рождается: пульс тише цели Spotify");
    assert_eq!(
        gain.grade,
        l2t_core::contract::ProposalGrade::Rule,
        "гейн — RULE"
    );
    assert_eq!(gain.confidence, 1.0, "RULE: conf не рисуется");
    assert_eq!(
        gain.target.track_name, track_name,
        "субъект резолвится из эталона"
    );
    let glue = sug
        .suggestions
        .iter()
        .find(|p| p.kind == K::GlueCompress)
        .expect("GLUE рождается: crest пульса ≥ 12");
    assert_eq!(glue.grade, l2t_core::contract::ProposalGrade::Guess);
    assert!(
        (0.4..=0.5).contains(&glue.confidence),
        "GUESS-диапазон спеки: {}",
        glue.confidence
    );
    assert_eq!(glue.plugin.as_deref(), Some("compressor"));
    assert_eq!(glue.slot, None, "на треке лупа цепь пуста — вставка");
    assert!(
        sug.suggestions.iter().all(|p| p.kind != K::CeilingLimit),
        "CEILING не рождается: TP −8.7 в запасе"
    );
    assert!(
        sug.suggestions.iter().all(|p| p.kind != K::TonalShape),
        "TONAL — ветка мастера, на loop_track не рождается"
    );
    assert!(
        sug.suggestions.iter().all(|p| p.kind != K::ShelfSub),
        "SHELF/SUB не рождается: суб синуса не перекачан"
    );

    // применение по apply-культуре: GLUE — вставка (движок сам выберет
    // свободный слот), GAIN — mix.volume; после проверок цепь лупа
    // возвращается в пустоту (insert_remove — обратная команда спеки §2)
    let applied = core.apply_mix(std::slice::from_ref(glue)).await;
    assert_eq!(applied.failed.len(), 0, "GLUE применился: {:?}", applied);
    assert_eq!(applied.applied[0].command, "mix.insert");
    let chains = core.get_chains(&track_name).await.expect("chains лупа");
    let comp_slot = chains
        .slots
        .iter()
        .find(|s| s.plugin == "compressor")
        .expect("compressor в цепи лупа после apply")
        .slot
        .as_u64()
        .expect("числовой слот") as u8;
    let applied = core.apply_mix(std::slice::from_ref(gain)).await;
    assert_eq!(applied.failed.len(), 0, "GAIN применился: {:?}", applied);
    assert_eq!(applied.applied[0].command, "mix.volume");

    // цель loop = сам луп: дельта нулевая, GAIN честно молчит (no-cards
    // по правилу), остальные карточки живут
    let sug = core
        .master_suggest(MasterSubject::LoopTrack, Some(MasterTarget::Loop), None)
        .await
        .expect("master_suggest с целью loop");
    assert!(
        sug.suggestions.iter().all(|p| p.kind != K::GainBalance),
        "луп сам себе цель — GAIN не рождается"
    );
    assert!(sug.suggestions.iter().any(|p| p.kind == K::GlueCompress));

    // обратная команда вставки: слот вернулся в пустоту (спека §2)
    core.insert_remove(&track_name, comp_slot)
        .await
        .expect("compressor убран — цепь лупа как была");

    // сценарий 2: микс стал громким (+12 дБ) → TP мастера выше −1 →
    // CEILING рождается карточкой ПРАВКИ демо-максимайзера (спека §2.4)
    let track_id = {
        let snap = core.mix_snapshot().await;
        snap["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"].as_str() == Some(track_name.as_str()))
            .and_then(|t| t["id"].as_u64())
            .expect("трек лупа в снимке")
    };
    core.mix_volume(Some(&[track_id]), None, Some(12.0))
        .await
        .expect("подъём микса для сценария пика");
    let chains_before = core.get_chains("Master 1").await.expect("chains мастера");
    let maximizer_before = chains_before
        .slots
        .iter()
        .find(|s| s.plugin == "maximizer")
        .expect("демо-maximizer на мастере")
        .clone();
    let sug = core
        .master_suggest(MasterSubject::Master, Some(MasterTarget::Spotify), None)
        .await
        .expect("master_suggest master");
    assert!(
        sug.suggestions
            .iter()
            .all(|p| p.subject == Some(MasterSubject::Master)),
        "сценарий 2 — субъект Master"
    );
    let ceiling = sug
        .suggestions
        .iter()
        .find(|p| p.kind == K::CeilingLimit)
        .expect("CEILING рождается: TP микса выше −1 после +12 дБ");
    assert_eq!(ceiling.grade, l2t_core::contract::ProposalGrade::Rule);
    assert_eq!(
        ceiling.slot,
        maximizer_before.slot.as_u64().map(|n| n as u8),
        "правка существующего слота"
    );
    assert_eq!(ceiling.plugin.as_deref(), Some("maximizer"));
    assert!(
        ceiling.rationale.contains("стоит maximizer")
            && ceiling.rationale.contains("не второй лимитер"),
        "спека §2.4: {}",
        ceiling.rationale
    );
    for t in sug.suggestions.iter().filter(|p| p.kind == K::TonalShape) {
        assert_eq!(t.plugin.as_deref(), Some("eq_7band"));
        assert!(
            (0.45..=0.6).contains(&t.confidence),
            "TONAL conf-диапазон: {}",
            t.confidence
        );
        assert!(
            t.metrics.band_delta.unwrap_or(0.0).abs() >= 3.0,
            "TONAL рождается только при разрыве ≥ 3 дБ"
        );
    }
    // применяем CEILING-правку: insert_params на занятый слот, pre-state
    // восстанавливаем честно (урок C12: формы движка не искажаем)
    let pre_ceiling = maximizer_before.params.get("ceiling").cloned();
    let applied = core.apply_mix(std::slice::from_ref(ceiling)).await;
    assert_eq!(applied.failed.len(), 0, "CEILING применился: {:?}", applied);
    assert_eq!(applied.applied[0].command, "mix.insert_params");
    let chains = core
        .get_chains("Master 1")
        .await
        .expect("chains после правки");
    let max = chains
        .slots
        .iter()
        .find(|s| s.plugin == "maximizer")
        .unwrap();
    assert_eq!(
        max.params["ceiling"],
        serde_json::json!(-1.0),
        "ceiling применён"
    );
    if let Some(pre) = pre_ceiling {
        let mut restore = std::collections::BTreeMap::new();
        restore.insert("ceiling".to_string(), pre);
        core.insert_params("Master 1", 0, &restore)
            .await
            .expect("pre-state ceiling восстановлен");
    }
    // временный bounce мастера стёрт — файлов в staging не оставляем
    let leftovers: Vec<String> = std::fs::read_dir(core.staging_dir())
        .expect("staging")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("master-bounce-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "bounce-файлы не копятся: {leftovers:?}"
    );
    core.shutdown().await;
}

/// **Рабочая сессия движка** (зазор №1, ратифицировано): create→tempo→
/// import→автосейв→reopen в НОВОМ движке→inspect показывает всё; идемпотентный
/// accept; сбой save на невозможном пути — bounded-ошибка.
#[tokio::test]
async fn working_session_lifecycle_and_persistence() {
    let an_cfg = resolve_audio_analyzer();
    let mg_cfg = resolve_midi_gen();

    let ws = std::env::temp_dir().join("l2t-lifecycle-ws");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let engine_cfg = ServerConfig {
        name: "soundcraft",
        command: resolve_soundcraft().command,
        args: vec![
            "mcp".into(),
            "--automation-read-root".into(),
            ws.display().to_string(),
            "--automation-write-root".into(),
            ws.display().to_string(),
        ],
        env: HashMap::new(),
    };
    if !engine_cfg.command.is_file() {
        eprintln!(
            "SKIP: soundcraft-cli не найден ({})",
            engine_cfg.command.display()
        );
        return;
    }

    let session = ws.join("cockpit.scraft");
    let staging = ws.join("staging");
    let mut core = CockpitCore::connect_in(an_cfg.clone(), mg_cfg.clone(), staging.clone()).await;
    core.attach_engine(engine_cfg.clone())
        .await
        .expect("движок поднялся");

    // 1) сессии нет → создаётся и сразу сохраняется
    core.session_open_or_create(&session)
        .await
        .expect("create+save");
    assert!(
        session.is_file(),
        "файл сессии существует с первого запуска"
    );
    assert_eq!(core.session_path(), Some(session.as_path()));

    // 2) adopt + accept: автосейв пишет изменения в файл
    core.adopt_loop(90.0, "A minor", "lifecycle-test")
        .await
        .expect("adopt");
    let s = core
        .generate_part(Part::Bass, json!({"bpm": 90, "key": "A minor"}))
        .await
        .expect("generate");
    let acc = core
        .accept_part(Part::Bass, s.version)
        .await
        .expect("accept→import");
    assert!(!acc.imported_tracks.is_empty());

    // 2b) P-Mix groundwork: живой mix_volume на рабочей сессии standalone-
    // движка — громкость импортированного трека сдвигается на дельту
    let track_id = {
        let state = core.get_bus_state().await;
        state
            .tracks
            .iter()
            .find_map(|t| t.get("id").and_then(serde_json::Value::as_u64))
            .expect("трек партии в сессии")
    };
    let vol_before = core.mix_snapshot().await["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(track_id))
        .and_then(|t| t["volume_db"].as_f64());
    let res = core
        .mix_volume(Some(&[track_id]), None, Some(1.5))
        .await
        .expect("живой mix_volume");
    assert!(res.get("tracks").is_some(), "форма ответа движка: {res}");
    let vol_after = core.mix_snapshot().await["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(track_id))
        .and_then(|t| t["volume_db"].as_f64())
        .expect("volume_db в снимке после mix_volume");
    if let Some(vb) = vol_before {
        assert!(
            (vol_after - vb - 1.5).abs() < 0.01,
            "volume_db {vb} → {vol_after}, ожидался сдвиг +1.5"
        );
    }

    // 3) идемпотентность: повторный Accept той же версии — bounded-ошибка
    let err = core.accept_part(Part::Bass, s.version).await.unwrap_err();
    assert!(err.to_string().contains("уже принята"), "got: {err}");

    // 4) сбой save на невозможном пути — bounded (каталог вместо файла)
    let blocked = ws.join("blocked");
    std::fs::create_dir_all(&blocked).unwrap();
    let err = core.session_open_or_create(&blocked).await.unwrap_err();
    assert!(!err.to_string().is_empty());
    // session_path мог перезаписаться неудачным вызовом? — нет: ошибка до присвоения
    assert_eq!(core.session_path(), Some(session.as_path()));
    core.shutdown().await;

    // 5) НОВЫЙ движок открывает СОХРАНЁННУЮ сессию — всё на месте
    let mut core2 = CockpitCore::connect_in(an_cfg, mg_cfg, ws.join("staging")).await;
    core2
        .attach_engine(engine_cfg)
        .await
        .expect("второй движок");
    core2
        .session_open_or_create(&session)
        .await
        .expect("reopen");
    let state = core2.get_bus_state().await;
    let sv = serde_json::to_value(&state).unwrap();
    assert_eq!(sv["engine"], json!("up"));
    assert_eq!(sv["tempo"], json!(90.0), "tempo пережил reopen");
    assert_eq!(
        sv["key_marker"],
        json!("A minor"),
        "key-маркер пережил reopen"
    );
    assert_eq!(sv["session_name"], json!("cockpit"));
    let tracks = sv["tracks"].as_array().unwrap();
    assert!(
        tracks.iter().any(|t| t["kind"] == json!("instrument")),
        "партия в сессии: {sv}"
    );
    core2.shutdown().await;
}
