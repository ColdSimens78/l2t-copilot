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
    InsertParamInput, InsertParamsInput, InsertPluginInput, InsertRemoveInput, MixApplyResult,
    MixMuteInput, MixProposal, MixProposalKind, MixSource, MixSuggestInput, MixTarget,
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
