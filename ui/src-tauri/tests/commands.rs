//! Шелл-тесты v0.3: команды из панели [Микс] и [Статистика] вызываются
//! через Tauri-рантайм (mock-приложение), а не только как методы ядра.
//! Пров:
//! - generate_handler[...] компилируется с зарегистрированными командами
//!   (регистрация — compile-time, вызов — runtime);
//! - формы входов совпадают с адаптером ({ input: ... }, пустой вызов без
//!   аргументов для mix_snapshot / get_acceptance_stats);
//! - bounded-ошибки ядра проходят сквозь шелл текстом, а не паникой.
//!
//! Ядро — без живых слотов (engine down, analyzer down): каждой команде
//! достаточно bounded-поведения.

use std::path::PathBuf;

use l2t_core::contract::{
    AcceptanceStats, ApplyMixInput, GetChainsInput, ImportTrackInput, InsertBypassInput,
    InsertParamInput, InsertParamsInput, InsertPluginInput, InsertRemoveInput, MasterSubject,
    MasterSuggestInput, MixApplyResult, MixMuteInput, MixProposal, MixProposalKind, MixSource,
    MixSuggestInput, MixTarget, ProposalGrade,
};
use app_lib::commands;
use l2t_core::CockpitCore;
use serde_json::json;
use tauri::Manager;
use tokio::sync::Mutex;

fn broken(name: &'static str) -> l2t_core::config::ServerConfig {
    l2t_core::config::ServerConfig {
        name,
        command: PathBuf::from("/nonexistent/binary"),
        args: vec![],
        env: std::collections::HashMap::new(),
    }
}

fn dummy_proposal(id: &str, kind: MixProposalKind) -> MixProposal {
    MixProposal {
        id: id.into(),
        target: MixTarget { track_id: 28, track_name: "Master 1".into() },
        kind,
        current: l2t_core::contract::MixCurrent { volume_db: Some(0.0), pan: None },
        proposed: l2t_core::contract::MixProposed {
            delta_db: Some(1.5),
            pan: None,
            plugin_params: None, // мастеринг: ручки цепи — None для миксовых карточек
        },
        delta_display: "+1.5 дБ".into(),
        rationale: "тест шелла".into(),
        metrics: l2t_core::contract::MixMetrics {
            lufs_delta: Some(1.5),
            band_delta: None,
            true_peak: None,
        },
        confidence: 0.6,
        source: "shell test".into(),
        fingerprint: None, // R7: поле опционально — форма старого клиента легальна
        mode: MixSource::Bounce, // C10: дефолт — старый провод без поля
        grade: ProposalGrade::Guess, // дефолт старого провода — суждение
        slot: None,
        plugin: None,
        subject: None,
    }
}

#[tokio::test]
async fn v03_commands_respond_from_tauri_shell() {
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    let staging = std::env::temp_dir().join("l2t-shell-v03");
    let _ = std::fs::remove_dir_all(&staging);
    let core =
        CockpitCore::connect_in(broken("audio-analyzer"), broken("midi-gen"), staging).await;
    app.manage(Mutex::new(core));
    let handle = app.handle().clone();
    let state = app.state::<Mutex<CockpitCore>>();

    // C7: пустой манифест — нули и manifest_ok (панель empty-state)
    let stats: AcceptanceStats = commands::get_acceptance_stats(state.clone())
        .await
        .expect("get_acceptance_stats");
    assert_eq!(stats.total, 0);
    assert!(stats.manifest_ok);

    // C8: snapshot — движка нет, честный down-снимок
    let snap = commands::mix_snapshot(state.clone()).await.expect("mix_snapshot");
    assert_eq!(snap["engine"], json!("down"));

    // C8: mix_suggest без эталона — bounded-ошибка текстом сквозь шелл
    let err = commands::mix_suggest(
        handle.clone(),
        state.clone(),
        MixSuggestInput { bounce_path: "/tmp/l2t-shell-bounce.wav".into() },
    )
    .await
    .unwrap_err();
    assert!(err.contains("нет эталона"), "got: {err}");

    // v0.4.x мастеринг: master_suggest без движка — bounded (движок
    // проверяется до дорогого замера), субъект читается из входа
    let err = commands::master_suggest(
        handle.clone(),
        state.clone(),
        MasterSuggestInput {
            subject: MasterSubject::Master,
            target: Some(l2t_core::contract::MasterTarget::Spotify),
            track: None,
        },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "master_suggest bounded: {err}");

    // C8: apply_mix master_target (карточка-ссылка) — bounded-отказ без
    // движка (отказ не требует живого движка, детерминирован)
    let res: MixApplyResult = commands::apply_mix(
        handle.clone(),
        state.clone(),
        ApplyMixInput {
            proposals: vec![dummy_proposal("mix-link", MixProposalKind::MasterTarget)],
        },
    )
    .await
    .expect("apply_mix не паникует");
    assert!(res.applied.is_empty());
    assert_eq!(res.failed.len(), 1);
    assert!(res.failed[0].error.contains("не применяется"));

    // A/B-мутька: движка нет — движковая ошибка проходит текстом
    let err = commands::mix_mute(
        handle.clone(),
        state.clone(),
        MixMuteInput { tracks: Some(vec![9]), on: true },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");

    // C9: импорт-команды зарегистрированы и отдают bounded-ошибку движка
    let err = commands::import_audio(
        handle.clone(),
        state.clone(),
        ImportTrackInput { path: "/var/tmp/l2t-shell.wav".into() },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
    let err = commands::import_mid(
        handle.clone(),
        state.clone(),
        ImportTrackInput { path: "/var/tmp/l2t-shell.mid".into() },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");

    // C12: master-словарь — bounded-ошибки движка сквозь шелл
    let err = commands::insert_plugin(
        handle.clone(),
        state.clone(),
        InsertPluginInput {
            track: "Master 1".into(),
            plugin: "eq_7band".into(),
            slot: Some(5),
            params: None,
        },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
    let err = commands::get_chains(
        state.clone(),
        GetChainsInput { track: "Master 1".into() },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "get_chains bounded: {err}");
    let err = commands::insert_remove(
        handle.clone(),
        state.clone(),
        InsertRemoveInput { track: "Master 1".into(), slot: 3 },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
    let err = commands::insert_bypass(
        handle.clone(),
        state.clone(),
        InsertBypassInput { track: "Master 1".into(), slot: 0, on: true },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
    let err = commands::insert_param(
        handle.clone(),
        state.clone(),
        InsertParamInput {
            track: "Master 1".into(),
            slot: 0,
            param: "threshold".into(),
            value: -3.0,
        },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
    let err = commands::insert_params(
        handle,
        state,
        InsertParamsInput {
            track: "Master 1".into(),
            slot: 0,
            params: [("__k".to_string(), serde_json::json!(1.0))].into_iter().collect(),
        },
    )
    .await
    .unwrap_err();
    assert!(err.contains("движок"), "got: {err}");
}

#[tokio::test]
async fn v04_session_reads_carry_yesterdays_workspace() {
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    // «вчерашний» staging: манифест с решённой версией и запись эталона —
    // файлы в том виде, в каком их оставило прошлое ядро
    let staging = std::env::temp_dir().join("l2t-shell-v04-session");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).expect("staging dir");
    std::fs::write(
        staging.join("manifest.json"),
        serde_json::to_vec_pretty(&vec![json!({
            "suggestion": {
                "version": 2,
                "part": "bass",
                "notes": [],
                "rationale": "тест шелла",
                "confidence": 0.8,
                "source_tool": "midi-gen.generate_bassline",
                "params": {"bpm": 90},
                "status": "generated"
            },
            "decision": "accepted",
            "ts": 1_700_000_000_000_u64
        })])
        .expect("manifest json"),
    )
    .expect("manifest.json");
    std::fs::write(
        staging.join("loop_ref.json"),
        br#"{"loop_path":"~/music-workspace/loop_am90.wav","ts":1700000000000}"#,
    )
    .expect("loop_ref.json");
    let core =
        CockpitCore::connect_in(broken("audio-analyzer"), broken("midi-gen"), staging).await;
    app.manage(Mutex::new(core));
    let state = app.state::<Mutex<CockpitCore>>();

    // история: снимок версии пришёл целиком, решение — на месте
    let records: Vec<l2t_core::contract::ManifestRecord> =
        commands::get_manifest(state.clone()).await.expect("get_manifest");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].suggestion.part, l2t_core::contract::Part::Bass);
    assert_eq!(records[0].suggestion.version, 2);
    assert_eq!(
        records[0].decision,
        Some(l2t_core::contract::SuggestionStatus::Accepted)
    );

    // эталон: путь и время записи пережили рестарт
    let reference = commands::loop_reference(state.clone())
        .await
        .expect("loop_reference")
        .expect("loop_ref.json есть");
    assert_eq!(reference.loop_path, "~/music-workspace/loop_am90.wav");
    assert_eq!(reference.ts, 1_700_000_000_000);

    // факт сессии: путь — файл окна; движка не было — сессию ядро не открывало
    let info = commands::session_info(state.clone()).await.expect("session_info");
    let file = std::path::Path::new(&info.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(file.starts_with("cockpit.scraft"), "got: {}", info.path);
    assert!(!info.opened, "без движка сессия не открыта");
}

#[tokio::test]
async fn v04_session_reads_on_empty_staging_are_honest_empty() {
    // ни истории, ни эталона — пустой список и None, а не ошибка: панель
    // показывает пустые состояния
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    let staging = std::env::temp_dir().join("l2t-shell-v04-empty");
    let _ = std::fs::remove_dir_all(&staging);
    let core =
        CockpitCore::connect_in(broken("audio-analyzer"), broken("midi-gen"), staging).await;
    app.manage(Mutex::new(core));
    let state = app.state::<Mutex<CockpitCore>>();

    let records: Vec<l2t_core::contract::ManifestRecord> =
        commands::get_manifest(state.clone()).await.expect("get_manifest");
    assert!(records.is_empty());
    assert!(commands::loop_reference(state.clone()).await.expect("loop_reference").is_none());
}
