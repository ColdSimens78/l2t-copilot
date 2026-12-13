//! Живой прогон «завтрашнего запуска» без окна (ui-v04-spec §1): три чтения
//! окна — session_info, loop_reference, get_manifest — на настоящем движке
//! в изолированном workspace.
//!
//! «Вчера»: ядро разобрало луп, сгенерировало партию и приняло её — сессия
//! сохранилась автосейвом. «Сегодня»: новое ядро на том же workspace
//! поднимает сессию, как это делает старт окна, и команды читают то, что
//! пережило рестарт. Корни движка — временный каталог: рабочий workspace
//! владельца не читается и не пишется.
//!
//! Файл отдельный не случайно: session_info берёт путь сессии из окружения,
//! а переменные окружения меняются только в процессе с одним тестом.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use app_lib::commands;
use l2t_core::contract::{EngineState, ManifestRecord, Part, SuggestionStatus};
use l2t_core::CockpitCore;
use serde_json::json;
use tauri::Manager;
use tokio::sync::Mutex;

fn write_sine_wav(path: &Path) {
    let sr = 44100u32;
    let n = sr / 2;
    let mut data = Vec::with_capacity((n * 2) as usize);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let s = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 12000.0;
        data.extend_from_slice(&(s as i16).to_le_bytes());
    }
    let mut f = std::fs::File::create(path).unwrap();
    use std::io::Write;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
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
    f.write_all(&data).unwrap();
}

fn broken(name: &'static str) -> l2t_core::ServerConfig {
    l2t_core::ServerConfig {
        name,
        command: PathBuf::from("/nonexistent/binary"),
        args: vec![],
        env: HashMap::new(),
    }
}

/// Ядро забирается из приложения, чтобы его выключить: shutdown() забирает
/// self целиком, а на его место в приложении встаёт ядро без слотов.
async fn take_core(state: tauri::State<'_, Mutex<CockpitCore>>) -> CockpitCore {
    let idle = CockpitCore::connect_in(
        broken("audio-analyzer"),
        broken("midi-gen"),
        std::env::temp_dir(),
    )
    .await;
    std::mem::replace(&mut *state.lock().await, idle)
}

#[tokio::test]
async fn session_reads_see_yesterdays_project_on_a_live_engine() {
    let analyzer = l2t_core::resolve_audio_analyzer();
    let midi_gen = l2t_core::resolve_midi_gen();
    let engine_bin = l2t_core::resolve_soundcraft().command;
    if !analyzer.command.is_file() || !midi_gen.command.is_file() || !engine_bin.is_file() {
        eprintln!("SKIP: живые слоты шины недоступны");
        return;
    }

    let ws = std::env::temp_dir().join("l2t-shell-live-resume");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let root = ws.display().to_string();
    let engine = l2t_core::ServerConfig {
        name: "soundcraft",
        command: engine_bin,
        args: vec![
            "mcp".into(),
            "--automation-read-root".into(),
            root.clone(),
            "--automation-write-root".into(),
            root,
        ],
        env: HashMap::new(),
    };
    // SAFETY: путь сессии команда берёт из окружения, как старт окна. Файл
    // теста — отдельный процесс с одним тестом: других читателей окружения нет.
    unsafe {
        std::env::set_var("L2T_SOUNDCRAFT_WORKSPACE", &ws);
        // чужое переопределение сессии увело бы тест за пределы временного каталога
        std::env::remove_var("L2T_SESSION_PATH");
    }
    let session = l2t_core::resolve_session_path(&ws);
    let staging = ws.join("staging");
    let loop_wav = ws.join("loop_sine.wav");
    write_sine_wav(&loop_wav);

    // «вчера»
    let mut yesterday =
        CockpitCore::connect_in(analyzer.clone(), midi_gen.clone(), staging.clone()).await;
    yesterday.attach_engine(engine.clone()).await.expect("движок поднялся");
    yesterday.session_open_or_create(&session).await.expect("сессия создана и сохранена");
    let xray = yesterday.analyze_loop(&loop_wav).await.expect("живой analyze_loop");
    let suggestion = yesterday
        .generate_part(Part::Bass, json!({ "bpm": xray.bpm, "key": xray.key }))
        .await
        .expect("живой generate_part");
    let accepted = yesterday
        .accept_part(Part::Bass, suggestion.version)
        .await
        .expect("accept → import");
    assert!(!accepted.imported_tracks.is_empty());
    yesterday.shutdown().await;
    for name in ["cockpit.scraft", "staging/manifest.json", "staging/loop_ref.json"] {
        assert!(ws.join(name).is_file(), "не пережив «вчерашний» день: {name}");
    }

    // «сегодня»: старт окна — то же, что делает setup шелла
    let mut today = CockpitCore::connect_in(analyzer.clone(), midi_gen.clone(), staging.clone()).await;
    today.attach_engine(engine.clone()).await.expect("движок поднялся снова");
    today.session_open_or_create(&session).await.expect("вчерашняя сессия открылась");
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(Mutex::new(today));
    let state = app.state::<Mutex<CockpitCore>>();

    // сессия: файл на диске, ядро держит его открытым
    let info = commands::session_info(state.clone()).await.expect("session_info");
    assert_eq!(PathBuf::from(&info.path), session);
    assert!(info.exists, "{info:?}");
    assert!(info.opened, "{info:?}");

    // эталон: путь и время записи пережили рестарт
    let reference = commands::loop_reference(state.clone())
        .await
        .expect("loop_reference")
        .expect("эталон пережил рестарт");
    assert_eq!(PathBuf::from(&reference.loop_path), loop_wav);

    // история: снимок вчерашней версии и решение по ней
    let records: Vec<ManifestRecord> =
        commands::get_manifest(state.clone()).await.expect("get_manifest");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].suggestion.part, Part::Bass);
    assert_eq!(records[0].decision, Some(SuggestionStatus::Accepted));

    // и сама сессия поднялась: вчерашняя партия — дорожкой в движке
    let bus = {
        let mut core = state.lock().await;
        core.get_bus_state().await
    };
    assert_eq!(bus.engine, EngineState::Up);
    assert!(!bus.tracks.is_empty(), "вчерашней партии нет в сессии: {:?}", bus.tracks);
    take_core(state.clone()).await.shutdown().await;

    // «файл побили»: сессия не открывается — окно должно увидеть это как
    // session-error, а файл остаётся каким был. Что отвечает движок без
    // открытой сессии — печатается: от этого зависит, как окно это опознает.
    // Прежний файл возвращается на место в конце: каталог остаётся вчерашним
    // проектом и годится для прогона настоящего окна.
    let valid = std::fs::read(&session).unwrap();
    let broken = b"{ not a session";
    std::fs::write(&session, broken).unwrap();
    let mut core3 = CockpitCore::connect_in(analyzer, midi_gen, staging).await;
    core3.attach_engine(engine).await.expect("движок поднялся");
    let err = core3.session_open_or_create(&session).await.unwrap_err();
    eprintln!("session-error: {err}");
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app");
    app.manage(Mutex::new(core3));
    let state = app.state::<Mutex<CockpitCore>>();
    let info = commands::session_info(state.clone()).await.expect("session_info");
    assert!(info.exists, "{info:?}");
    assert!(!info.opened, "{info:?}");
    assert_eq!(std::fs::read(&session).unwrap(), broken, "битый файл не тронут");
    let bus = {
        let mut core = state.lock().await;
        core.get_bus_state().await
    };
    eprintln!("bus after a failed open: engine={:?} tracks={}", bus.engine, bus.tracks.len());
    take_core(state.clone()).await.shutdown().await;
    std::fs::write(&session, valid).unwrap();
}
