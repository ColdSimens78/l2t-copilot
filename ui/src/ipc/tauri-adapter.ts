/**
 * TAURI-адаптер CockpitApi: тот же интерфейс, транспорт = Tauri IPC
 * (invoke команд ядра + listen событий). Экраны не меняются при переходе
 * на мок и обратно.
 *
 * Имена команд ядра — в точности ipc-contract v0.3:
 * analyze_loop / generate_part / regenerate / accept_part / reject_part /
 * adopt_loop / get_bus_state / run_self_check / export_track /
 * mix_snapshot / mix_suggest / apply_mix / mix_mute / get_acceptance_stats;
 * v0.4: import_audio / import_mid / mix_suggest_session;
 * v0.4 (сессия из окна): loop_reference / get_manifest / session_info;
 * события — bus_log / suggestion_updated / host_status (сверено с шеллом).
 *
 * Провод: вход команды уходит одним объектом `input`, поля внутри —
 * snake_case, 1:1 с `*Input` зеркала контракта. Стороны сходятся на этой
 * форме: ядро читает вход из `input`, а не из отдельных аргументов.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AcceptanceStats,
  BusLogEvent,
  BusState,
  ExportTrackOutput,
  HostStatusEvent,
  ImportAudioOutput,
  ImportMidOutput,
  LoopRef,
  ManifestRecord,
  MixApplyResult,
  MixSnapshot,
  MixSuggestions,
  SelfCheckReport,
  SessionInfo,
  Suggestion,
  SuggestionUpdatedEvent,
  XRayReport,
} from "@/types/contract";
import type { CockpitApi, Unsubscribe } from "@/ipc/api";

// Транспортные события ядра приходят в окно с префиксом контракта.
const EV = {
  busLog: "bus_log",
  suggestionUpdated: "suggestion_updated",
  hostStatus: "host_status",
} as const;

// Нативный drag-and-drop окна (WebKitGTK при dragDropEnabled перехватывает
// HTML5-drop — путь файла приходит только сюда). Позиция — физические
// пиксели от левого верхнего угла webview.
const DND = {
  enter: "tauri://drag-enter",
  over: "tauri://drag-over",
  drop: "tauri://drag-drop",
  leave: "tauri://drag-leave",
} as const;

interface DragDropPayload {
  paths?: unknown;
  position?: { x?: number; y?: number } | null;
}

/**
 * Подписка с отложенной регистрацией: listen асинхронен, а cleanup эффекта
 * может прийти раньше (StrictMode) — закрытый флаг не даёт слушателю
 * пережить свою подписку.
 */
function subscribe<T>(name: string, handler: (payload: T) => void): Unsubscribe {
  let un: UnlistenFn | null = null;
  let closed = false;
  listen<T>(name, (e) => handler(e.payload)).then(
    (u) => {
      if (closed) u();
      else un = u;
    },
    () => {
      /* ядро ещё не поднялось — событие всё равно не пришло бы */
    },
  );
  return () => {
    closed = true;
    un?.();
  };
}

export const tauriAdapter: CockpitApi = {
  async analyzeLoop(input) {
    // Ядро отдаёт ошибки текстом JSON-RPC (правило 3) — наверх идёт как есть.
    return invoke<XRayReport>("analyze_loop", { input });
  },
  async generatePart(input) {
    return invoke<Suggestion>("generate_part", { input });
  },
  async regenerate(input) {
    return invoke<Suggestion>("regenerate", { input });
  },
  async acceptPart(input) {
    return invoke<{ imported_tracks: string[] }>("accept_part", { input });
  },
  async rejectPart(input) {
    await invoke("reject_part", { input });
  },
  async adoptLoop(input) {
    return invoke<{ tempo: number; marker: string }>("adopt_loop", { input });
  },
  async getBusState() {
    return invoke<BusState>("get_bus_state");
  },
  async runSelfCheck(input) {
    return invoke<SelfCheckReport>("run_self_check", { input });
  },
  // v0.2.1: тот же вход одним объектом `input`, что и остальные команды.
  async exportTrack(input) {
    return invoke<ExportTrackOutput>("export_track", { input });
  },
  // C8 (v0.3): имена команд — контракт; появятся в шелле с бэкендом Desktop,
  // до того вызовы в окне упадут с внятной ошибкой — панель покажет её.
  mixSnapshot() {
    return invoke<MixSnapshot>("mix_snapshot");
  },
  mixSuggest(input) {
    return invoke<MixSuggestions>("mix_suggest", { input });
  },
  applyMix(input) {
    return invoke<MixApplyResult>("apply_mix", { input });
  },
  async mixMute(input) {
    await invoke("mix_mute", { input });
  },
  // C7 (v0.3): форма ef28003 — команда появится в шелле с его проводкой.
  getAcceptanceStats() {
    return invoke<AcceptanceStats>("get_acceptance_stats");
  },
  // v0.4 (C9): вход одним объектом `input`; ответ — passthrough движка, у
  // аудио и MIDI разные формы (ImportAudioOutput / ImportMidOutput)
  importAudio(input) {
    return invoke<ImportAudioOutput>("import_audio", { input });
  },
  importMid(input) {
    return invoke<ImportMidOutput>("import_mid", { input });
  },
  // v0.4 (C10): вход пустой — ядро берёт живой снимок само
  mixSuggestSession() {
    return invoke<MixSuggestions>("mix_suggest_session");
  },
  // v0.4 (сессия из окна): три чтения «завтрашнего запуска». Отказ чтения
  // проект не ломает (команды нет в старом шелле) — наверх идёт «нет
  // данных», и интерфейс рисует те же пустые состояния, что при пустом
  // staging. Сессия: null — факт неизвестен, состояния запуска не выводятся.
  async getManifest() {
    try {
      return await invoke<ManifestRecord[]>("get_manifest");
    } catch {
      return [];
    }
  },
  async loopReference(): Promise<LoopRef | null> {
    try {
      return await invoke<LoopRef | null>("loop_reference");
    } catch {
      return null;
    }
  },
  async sessionInfo(): Promise<SessionInfo | null> {
    try {
      return await invoke<SessionInfo>("session_info");
    } catch {
      return null;
    }
  },
  // previewUrl не реализован: окно пока не умеет читать файлы песочницы
  // (ни asset-протокола, ни команды чтения) — [▶] честно выключен.

  onBusLog(handler): Unsubscribe {
    return subscribe<BusLogEvent>(EV.busLog, handler);
  },
  onSuggestionUpdated(handler): Unsubscribe {
    return subscribe<SuggestionUpdatedEvent>(EV.suggestionUpdated, handler);
  },
  onHostStatus(handler): Unsubscribe {
    return subscribe<HostStatusEvent>(EV.hostStatus, handler);
  },

  dropMode: "tauri",
  onFileDrop(handler): Unsubscribe {
    const position = (p: DragDropPayload["position"]) =>
      p && typeof p.x === "number" && typeof p.y === "number" ? { x: p.x, y: p.y } : null;
    const firstPath = (p: DragDropPayload) =>
      Array.isArray(p.paths) && typeof p.paths[0] === "string" ? p.paths[0] : null;
    const offs = [
      subscribe<DragDropPayload>(DND.over, (p) => handler({ kind: "over", position: position(p.position), path: null })),
      subscribe<DragDropPayload>(DND.leave, () => handler({ kind: "leave", position: null, path: null })),
      subscribe<DragDropPayload>(DND.drop, (p) =>
        handler({ kind: "drop", position: position(p.position), path: firstPath(p) }),
      ),
    ];
    return () => offs.forEach((off) => off());
  },
};
