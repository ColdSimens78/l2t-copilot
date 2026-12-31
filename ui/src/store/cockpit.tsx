/**
 * Центральный store кокпита (спека ui-screens-v0.md §0–§3):
 * - источники данных: get_bus_state (pull) + события bus_log/suggestion_updated/
 *   host_status; локальный React-state — только эфемерщина (§0.2);
 * - AI Dock: цикл строки ведёт обёртка команды — pending рисуется локально с
 *   момента вызова (bus_log не имеет «start») и виден после 300 мс, итог —
 *   по завершении. bus_log лишь уточняет (таймаут → проверка → inspect), поэтому
 *   порядок «ответ / событие» на проводе не важен — строка не залипает;
 * - параллельные операции считаются каждая (фоновых: N−1), в Dock — последняя;
 * - ошибки = toast + кнопка-фикс из каталога §6; таймаут ядро разбирает само,
 *   UI не ретраит;
 * - [отменить] в Dock v0 = «отменить показ»: скрыть строку. Данные операции
 *   всё равно приходят — ядро её уже выполнило (семантика §3).
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useApi } from "@/ipc/api";
import type {
  AcceptPartOutput,
  AcceptanceStats,
  ApplyMixInput,
  BusLogEvent,
  BusState,
  ExportTrackOutput,
  LoopRef,
  MasterTarget,
  MixApplyResult,
  MixProposal,
  MixSnapshot,
  MixSuggestions,
  PartId,
  SelfCheckReport,
  SessionInfo,
  SuggestionUpdatedEvent,
  XRayReport,
} from "@/types/contract";
import {
  PARTS,
  PART_ORDER,
  paramDiff,
  resolveMusicContext,
  stripKeyMarker,
  toolParams,
  type ChipValues,
  type MusicContext,
} from "@/lib/parts";
import { fmt } from "@/lib/format";
import { resolveLaunch, restoredToast, sessionErrorToast, type LaunchState } from "@/lib/launch";
import { serialOf, unitOf } from "@/lib/serial";
import { readTheme, switchTheme, type Theme } from "@/lib/theme";
import { targetLabel } from "@/lib/xray";
import {
  applySuggestion as applyChannelSuggestion,
  decideVersion,
  emptyChannel,
  restoreVersions,
  type ChannelState,
} from "@/store/channels";

// ─── Типы состояния ─────────────────────────────────────────────────────────

export type { ChannelState, ChannelError, ChannelVersion } from "@/store/channels";
export type { LaunchState } from "@/lib/launch";

export interface ToastItem {
  id: number;
  text: string;
  tone?: "error" | "ok";
  /** Главная кнопка-фикс из каталога §6 (или undefined — только закрыть). */
  fixLabel?: string;
  fix?: () => void;
}

export interface DockLine {
  icon: "ok" | "timeout" | "error" | "inspect";
  text: string;
  ts: number;
}

export interface DockPending {
  tool: string;
  command: string;
  sinceTs: number;
  text: string;
}

/** Активная команда: пока идёт — pending-строка Dock. */
interface Op {
  command: string;
  startedAt: number;
  dismissed: boolean;
  pending: DockPending;
}

interface RunOptions<T> {
  /** Ошибку показывает вызывающий (error-state панели) — без toast. */
  quiet?: boolean;
  onError?: (text: string) => void;
  /** Хвост итоговой строки Dock: «→ слой бас v1». */
  effect?: (result: T) => string;
  /** Уточнение фразы pending: «изменено: style». */
  detail?: string;
  /** Кнопка-фикс в toast (без неё toast закрывается, но не чинит). */
  retry?: () => void;
}

// ─── Словарь AI Dock (спека §3) ─────────────────────────────────────────────

const DOCK_TOOL: Record<string, string> = {
  analyze_loop: "audio-analyzer",
  run_self_check: "audio-analyzer",
  generate_part: "midi-gen",
  regenerate: "midi-gen",
  accept_part: "soundcraft",
  reject_part: "soundcraft",
  adopt_loop: "soundcraft",
  export_track: "soundcraft",
  // C8: mix_suggest — композит ядра (анализатор + snapshot); применения — движок
  mix_suggest: "core",
  apply_mix: "soundcraft",
  revert_mix: "soundcraft",
  mix_mute: "soundcraft",
};

function dockVerb(command: string, arg?: string, detail?: string): string {
  switch (command) {
    case "analyze_loop":
      return "слушаю луп";
    case "generate_part":
      return `генерирую ${arg ?? "партию"}`;
    case "regenerate":
      return `перегенерирую${arg ? ` ${arg}` : ""}${detail ? ` (изменено: ${detail})` : ""}`;
    case "accept_part":
      return `передаю в сессию: ${arg ?? ""}`;
    case "reject_part":
      return `отклоняю версию: ${arg ?? ""}`;
    case "adopt_loop":
      return "применяю настройки лупа";
    case "run_self_check":
      return "проверяю микс";
    case "export_track":
      return `рендерю микс${detail ? ` (${detail})` : ""}`;
    case "mix_suggest":
      return "слушаю микс — ищу перекосы";
    case "apply_mix":
      return `применяю: ${arg ?? ""}`;
    case "revert_mix":
      return `откатываю: ${arg ?? ""}`;
    case "mix_mute":
      return "A/B: переключаю mute трека";
    default:
      return command;
  }
}

/** Ядро отдаёт ошибки текстом JSON-RPC; транспорт может reject-нуть чем угодно. */
function errorText(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
}

const basename = (path: string) => path.split("/").pop() ?? path;
const NO_CONTEXT = "Сначала разбери луп: темп и тональность партий берутся из Loop X-Ray";

/** Опрос состояния движка во время прогрева: раз в секунду, не дольше 30 проверок. */
const WAKE_POLL_MS = 1000;
const WAKE_POLLS = 30;

/**
 * Сколько стартовый прогрев с опознанной сессией обходится без оверлея S0.
 * Движку нужно ~8 с: за это время окно показывает восстановление, а не
 * блокер. Дольше — S0 объясняет, как и раньше: движка может не быть вовсе.
 */
const WARMUP_GRACE_MS = 12_000;

// ─── Контекст ───────────────────────────────────────────────────────────────

/** Вкладки AI Panel: X-Ray / Self-Check / Микс (C8) / Статистика (C7). */
export type AiPanelTab = "xray" | "check" | "mix" | "stats";

/** Запись раздела ПРИМЕНЕНО: карточка + момент применения (окно отката — сессия). */
export interface AppliedMix {
  card: MixProposal;
  at: number;
}

export interface CockpitStore {
  // шина
  hostStatus: BusState["engine"];
  busState: BusState | null;
  /**
   * S0: оверлей пробуждения просят показать явно (точка движка в TopBar,
   * [Разбудить] в Playlist и в error-состоянии канала). Автопоказ при
   * engine ≠ up — локальная логика самого оверлея.
   */
  engineOverlay: boolean;
  setEngineOverlay: (open: boolean) => void;
  // S1/S2
  loopFile: { name: string; path: string } | null;
  analyzing: boolean;
  xray: XRayReport | null;
  xrayError: string | null;
  dismissXrayError: () => void;
  /** Темп, выбранный в сегменте гипотез (null = bpm отчёта). */
  selectedBpm: number | null;
  selectBpm: (bpm: number | null) => void;
  adopting: boolean;
  // S3
  channels: Record<PartId, ChannelState>;
  /** Темп и тональность партий: сессия движка, пока нет — Loop X-Ray. */
  musicContext: MusicContext | null;
  /** Момент запроса внимания к Rack (обводка) — навигация из X-Ray. */
  rackFocusAt: number;
  requestRackFocus: () => void;
  selectChannelVersion: (part: PartId, version: number | null) => void;
  /** Эфемерно: версию прослушали (статус «прослушано» на карточке). */
  markAuditioned: (part: PartId, version: number) => void;
  // S6
  checking: boolean;
  selfCheck: SelfCheckReport | null;
  selfCheckPath: string | null;
  selfCheckError: string | null;
  dismissSelfCheckError: () => void;
  /** Повтор последнего действия проверки — файла рендера или экспорта. */
  selfCheckRetry: { label: string; run: () => Promise<void> } | null;
  /** Последний экспорт: громкость и блок цели, пока проверен его файл. */
  lastExport: ExportTrackOutput | null;
  exporting: boolean;
  /** Движок поднят и в сессии есть дорожки — есть что рендерить. */
  canExport: boolean;
  // S7
  busLog: BusLogEvent[];
  drawerOpen: boolean;
  setDrawerOpen: (open: boolean) => void;
  /** День/ночь (дизайн-язык §8): выбор пользователя, хранится вне манифеста. */
  theme: Theme;
  setTheme: (theme: Theme) => void;
  // AI Dock
  dockPending: DockPending | null;
  dockLine: DockLine | null;
  dockBackground: number;
  dismissDock: () => void;
  // toasts
  toasts: ToastItem[];
  pushToast: (t: Omit<ToastItem, "id">) => void;
  dismissToast: (id: number) => void;
  // действия (обёртки команд: pending-строка + bus_log + toasts)
  analyzeLoop: (path: string, copyIntoWorkspace?: boolean) => Promise<void>;
  retryAnalyze: (copyIntoWorkspace?: boolean) => Promise<void>;
  adoptLoop: (bpm: number, key: string) => Promise<void>;
  /** Первая генерация канала → generate_part. */
  generatePart: (part: PartId, chips: ChipValues) => Promise<void>;
  /**
   * Новая версия с данными чипами → regenerate (diff только изменений).
   * Без версий у канала — это первая генерация (generate_part).
   */
  regenerate: (part: PartId, chips: ChipValues) => Promise<void>;
  /** [Повторить] в error-состоянии канала: та же генерация, accept или reject. */
  retryChannel: (part: PartId) => Promise<void>;
  /** ⚙-мутатор: актуальную версию можно принять, любую показанную — нет. */
  acceptPart: (part: PartId, version: number) => Promise<void>;
  rejectPart: (part: PartId, version: number) => Promise<void>;
  /** ⤓ Принять всё готовое: по одному accept_part на канал с нерешённой версией. */
  acceptAllReady: () => Promise<void>;
  runSelfCheck: (bouncePath: string) => Promise<void>;
  /** Рендер микса движком → Self-Check (export_track, контракт v0.2.1). */
  exportAndCheck: (target: MasterTarget) => Promise<void>;
  /** [Save WAV]: рендер без цели и без проверки — файл уходит из приложения. */
  exportWav: () => Promise<void>;
  refreshBusState: () => Promise<void>;
  // C8 · вкладка «Микс» (спека ui-mix-assistant-v0)
  /** Снимок микса: pull при открытии вкладки и после apply/revert. */
  mixSnapshot: MixSnapshot | null;
  /** Предложения последнего mix_suggest; null — ещё не анализировали. */
  mixSuggestions: MixSuggestions | null;
  mixAnalyzing: boolean;
  mixError: string | null;
  dismissMixError: () => void;
  mixRetry: { label: string; run: () => Promise<void> } | null;
  /** ПРИМЕНЕНО в этой сессии: до перезапуска кокпита откатывается кнопкой. */
  mixApplied: AppliedMix[];
  /** Дорожки, заглушенные A/B карточкой (mix_mute; в применения не попадает). */
  abMuted: number[];
  refreshMixSnapshot: () => Promise<void>;
  /** ▲ переанализ: предложения по bounce (пути из Self-Check или свой). */
  mixSuggest: (bouncePath: string) => Promise<void>;
  /** ⚙-мутатор: [✓ Применить] — apply_mix одной карточки; failed = ошибка. */
  applySuggestion: (card: MixProposal) => Promise<void>;
  /** [Откатить] — revert_mix обратной командой из сохранённого current. */
  revertSuggestion: (id: string, label: string) => Promise<void>;
  /** [▶ A/B] — прямой mix_mute; не считается применением (§4 спеки). */
  toggleAb: (card: MixProposal) => Promise<void>;
  // C7 · вкладка «Статистика» (спека ui-acceptance-rate-v0)
  /** Последний ответ get_acceptance_stats; null — не запрашивали. */
  acceptanceStats: AcceptanceStats | null;
  acceptanceError: string | null;
  refreshAcceptanceStats: () => Promise<void>;
  // навигация AI Panel (вкладки из других зон: S3/S6 «→ Микс», MASTER-TARGET)
  aiTab: AiPanelTab;
  setAiTab: (tab: AiPanelTab) => void;
  /** MASTER-TARGET: перейти в Self-Check с выбранной целью экспорта. */
  checkTargetRequest: { target: MasterTarget; at: number } | null;
  requestCheckTab: (target: MasterTarget) => void;
  // ── рабочая сессия из окна (ui-v04-spec §1) ──
  /** Факт сессии окна: путь, файл на диске, открыта ли ядром; null — шелл не ответил. */
  sessionInfo: SessionInfo | null;
  /**
   * Состояние запуска. Решается один раз за запуск, когда движок поднялся и
   * пришёл первый снимок сессии; до того — fresh. Стартовый прогрев — не
   * состояние, а признак warming: он накладывается на любое из них.
   */
  launch: LaunchState;
  /** Стартовый прогрев: сессия на диске опознана, движок ещё не поднимался. */
  warming: boolean;
  /** warming в первые секунды: оверлей S0 не всплывает сам — окно показывает восстановление. */
  warmingQuiet: boolean;
  /** В проекте есть что показывать без Loop X-Ray: дорожки сессии или версии из manifest. */
  hasProject: boolean;
  /** Эталон лупа из staging — переживает рестарт; null — записи нет. */
  loopReference: LoopRef | null;
  /** Серийник шильды-паспорта: хэш манифеста, прочитанного на старте окна. */
  serial: string | null;
  /** Номер прибора на шильде — из пути файла сессии, тот же хэш. */
  unit: string | null;
  /** С какого момента движок непрерывно в прогреве (мс); null — не в прогреве. */
  engineWakingSince: number | null;
  /** [переанализировать]: собрать X-Ray заново по сохранённому пути эталона. */
  reanalyzeReference: () => Promise<void>;
}

const StoreContext = createContext<CockpitStore | null>(null);

export function useCockpit(): CockpitStore {
  const store = useContext(StoreContext);
  if (!store) throw new Error("useCockpit вне CockpitProvider");
  return store;
}

let toastSeq = 1;

export function CockpitProvider({ children }: { children: ReactNode }) {
  const api = useApi();
  const [hostStatus, setHostStatus] = useState<BusState["engine"]>("waking");
  // момент, с которого движок непрерывно греется: отсчёт ведёт тот, кто меняет
  // статус (событие или pull), — полоса S0 честно показывает, сколько прошло
  const [engineWakingSince, setEngineWakingSince] = useState<number | null>(null);
  const applyEngineStatus = useCallback((engine: BusState["engine"]) => {
    setHostStatus(engine);
    setEngineWakingSince((since) => (engine === "waking" ? (since ?? Date.now()) : null));
  }, []);
  const [busState, setBusState] = useState<BusState | null>(null);
  const [loopFile, setLoopFile] = useState<{ name: string; path: string } | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [xray, setXray] = useState<XRayReport | null>(null);
  const [xrayError, setXrayError] = useState<string | null>(null);
  const [selectedBpm, setSelectedBpm] = useState<number | null>(null);
  const [adopting, setAdopting] = useState(false);
  const [channels, setChannels] = useState<Record<PartId, ChannelState>>({
    bass: emptyChannel(),
    chords: emptyChannel(),
    drums: emptyChannel(),
  });
  const [checking, setChecking] = useState(false);
  const [selfCheck, setSelfCheck] = useState<SelfCheckReport | null>(null);
  const [selfCheckPath, setSelfCheckPath] = useState<string | null>(null);
  const [selfCheckError, setSelfCheckError] = useState<string | null>(null);
  const [selfCheckRetry, setSelfCheckRetry] = useState<{
    label: string;
    run: () => Promise<void>;
  } | null>(null);
  const [lastExport, setLastExport] = useState<ExportTrackOutput | null>(null);
  const [exporting, setExporting] = useState(false);
  const [mixSnapshot, setMixSnapshot] = useState<MixSnapshot | null>(null);
  const [mixSuggestions, setMixSuggestions] = useState<MixSuggestions | null>(null);
  const [mixAnalyzing, setMixAnalyzing] = useState(false);
  const [mixError, setMixError] = useState<string | null>(null);
  const [mixRetry, setMixRetry] = useState<{ label: string; run: () => Promise<void> } | null>(null);
  const [mixApplied, setMixApplied] = useState<AppliedMix[]>([]);
  const [abMuted, setAbMuted] = useState<number[]>([]);
  const [acceptanceStats, setAcceptanceStats] = useState<AcceptanceStats | null>(null);
  const [acceptanceError, setAcceptanceError] = useState<string | null>(null);
  const [aiTab, setAiTab] = useState<AiPanelTab>("xray");
  const [checkTargetRequest, setCheckTargetRequest] = useState<{ target: MasterTarget; at: number } | null>(
    null,
  );
  const [busLog, setBusLog] = useState<BusLogEvent[]>([]);
  const [drawerOpen, setDrawerOpen] = useState(false);
  // класс на корне применён до первого кадра (main.tsx) — здесь только состояние рокера
  const [theme, setThemeState] = useState<Theme>(readTheme);
  const setTheme = useCallback((next: Theme) => {
    setThemeState(next);
    switchTheme(next);
  }, []);
  const [engineOverlay, setEngineOverlay] = useState(false);
  const [dockPending, setDockPending] = useState<DockPending | null>(null);
  const [dockLine, setDockLine] = useState<DockLine | null>(null);
  const [dockBackground, setDockBackground] = useState(0);
  const [rackFocusAt, setRackFocusAt] = useState(0);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  // ── рабочая сессия из окна: старт ──
  const [sessionInfo, setSessionInfo] = useState<SessionInfo | null>(null);
  const [serial, setSerial] = useState<string | null>(null);
  const [unit, setUnit] = useState<string | null>(null);
  const [loopReference, setLoopReference] = useState<LoopRef | null>(null);
  /** null — факт запуска ещё не устоялся: движок не поднимался либо снимка сессии нет. */
  const [launchResolved, setLaunchResolved] = useState<LaunchState | null>(null);
  const [startupRead, setStartupRead] = useState(false);
  const [graceOver, setGraceOver] = useState(false);

  const inflight = useRef<Op[]>([]);
  const lastAttempt = useRef<{ path: string; copy: boolean } | null>(null);
  // Свежие снимки для колбэков команд — без лишних зависимостей у useCallback
  const live = useRef({ channels, loopFile, abMuted, loopReference });
  useEffect(() => {
    live.current = { channels, loopFile, abMuted, loopReference };
  });
  const musicContext = useMemo(
    () => resolveMusicContext(busState, xray, selectedBpm),
    [busState, xray, selectedBpm],
  );
  /** Проект, который виден без Loop X-Ray: дорожки живой сессии или история партий. */
  const hasProject = useMemo(
    () =>
      (busState?.tracks?.length ?? 0) > 0 ||
      PART_ORDER.some((part) => channels[part].versions.length > 0),
    [busState, channels],
  );

  const pushToast = useCallback((t: Omit<ToastItem, "id">) => {
    setToasts((list) => [...list.slice(-2), { ...t, id: toastSeq++ }]);
  }, []);
  const dismissToast = useCallback((id: number) => {
    setToasts((list) => list.filter((t) => t.id !== id));
  }, []);

  const refreshBusState = useCallback(async () => {
    try {
      const next = await api.getBusState();
      setBusState(next);
      applyEngineStatus(next.engine);
      // S0: запрос показать оверлей пробуждения отработан — движок поднялся
      if (next.engine === "up") setEngineOverlay(false);
    } catch {
      /* шелл ещё поднимается — состояние останется прежним, host_status поправит */
    }
  }, [api, applyEngineStatus, setEngineOverlay]);

  /** pull локальной статистики: открытие вкладки + после локального решения (§3). */
  const refreshAcceptanceStats = useCallback(async () => {
    try {
      setAcceptanceError(null);
      setAcceptanceStats(await api.getAcceptanceStats());
    } catch (error) {
      setAcceptanceStats(null);
      setAcceptanceError(errorText(error));
    }
  }, [api]);

  const patchChannel = useCallback((part: PartId, patch: (c: ChannelState) => ChannelState) => {
    setChannels((map) => ({ ...map, [part]: patch(map[part]) }));
  }, []);

  // События ядра → состояние (спека §0.2)
  useEffect(() => {
    const un1 = api.onBusLog((event) => {
      setBusLog((log) => [...log.slice(-199), event]);
      const op = inflight.current.find((o) => o.pending.command === event.command);
      if (op) {
        // таймаут ≠ отказ: ядро само делает inspect — UI ждёт его вердикта
        if (event.status === "timeout" && !op.dismissed) {
          setDockLine({
            icon: "timeout",
            ts: event.ts,
            text: `${event.tool}: ${event.command} — таймаут → проверяю состояние…`,
          });
        }
        return;
      }
      if (inflight.current.length === 0 && event.tool === "core" && event.command.startsWith("inspect")) {
        setDockLine({
          icon: "inspect",
          ts: event.ts,
          text: "inspect — операция прошла, ответ потерян",
        });
      }
    });
    const un2 = api.onSuggestionUpdated((event: SuggestionUpdatedEvent) => {
      setChannels((map) => ({ ...map, [event.part]: applyChannelSuggestion(map[event.part], event) }));
    });
    const un3 = api.onHostStatus((event) => {
      applyEngineStatus(event.engine);
      // при спящем движке сессии нет — поля обнуляются (примечание 6 контракта)
      setBusState((prev) =>
        event.engine === "up"
          ? prev
          : prev
            ? { ...prev, engine: event.engine, tempo: null, key_marker: null, session_name: null }
            : prev,
      );
      if (event.engine === "up") {
        setEngineOverlay(false);
        void refreshBusState();
      }
    });
    void refreshBusState();
    return () => {
      un1();
      un2();
      un3();
    };
  }, [api, applyEngineStatus, refreshBusState, setEngineOverlay]);

  // Шелл присылает host_status один раз при старте: переход «прогрев → поднят»
  // некому прислать. Пока движок прогревается — проверяем сами; после
  // WAKE_POLLS проверок ждём кнопки «Проверить снова» (S0).
  useEffect(() => {
    if (hostStatus !== "waking") return;
    let polls = 0;
    const timer = window.setInterval(() => {
      polls += 1;
      if (polls >= WAKE_POLLS) window.clearInterval(timer);
      void refreshBusState();
    }, WAKE_POLL_MS);
    return () => window.clearInterval(timer);
  }, [hostStatus, refreshBusState]);

  // ── рабочая сессия из окна (ui-v04-spec §1) ──

  // История партий, эталон и факт сессии читаются без движка — приходят и на
  // прогреве. История встаёт в каналы один раз: restoreVersions не трогает
  // версии, которые окно создало само, так что двойной mount ничего не ломает.
  useEffect(() => {
    let cancelled = false;
    void Promise.all([api.sessionInfo(), api.getManifest(), api.loopReference()]).then(
      ([session, records, reference]) => {
        if (cancelled) return;
        setSessionInfo(session);
        setLoopReference(reference);
        // паспорт прибора — путь файла сессии: тот же проект, тот же серийник
        setSerial(serialOf(session?.path ?? null));
        setUnit(unitOf(session?.path ?? null));
        setChannels((map) =>
          PART_ORDER.reduce<Record<PartId, ChannelState>>(
            (next, part) => ({ ...next, [part]: restoreVersions(part, next[part], records) }),
            map,
          ),
        );
        setStartupRead(true);
      },
      () => {
        // чтения не ответили — окно работает как пустой проект
        if (!cancelled) setStartupRead(true);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api]);

  useEffect(() => {
    const timer = window.setTimeout(() => setGraceOver(true), WARMUP_GRACE_MS);
    return () => window.clearTimeout(timer);
  }, []);

  // Состояние запуска решается один раз за запуск — в рендере, где факт
  // устоялся, без лишнего прохода effect'а: двигаться должен не только флаг
  // движка, но и сам снимок сессии — пока движок спал, его поля обнулены, и
  // тост «восстановлен» по такому снимку остался бы без темпа и тональности.
  // Повторный сон движка (S0) состояние не перевыбирает и тостов не даёт.
  if (
    launchResolved === null &&
    startupRead &&
    hostStatus === "up" &&
    busState?.engine === "up"
  ) {
    setLaunchResolved(resolveLaunch(sessionInfo, hasProject));
  }

  /** Стартовый прогрев с опознанной сессией: восстановление, а не блокер. */
  const warming = launchResolved === null && hostStatus !== "up" && sessionInfo?.exists === true;
  const warmingQuiet = warming && !graceOver;

  // Тост состояния запуска — один на запуск: снимки сессии меняются часто,
  // поэтому объявление помечается, а не выводится из зависимостей.
  const launchAnnounced = useRef(false);
  useEffect(() => {
    if (launchResolved === null || launchAnnounced.current) return;
    launchAnnounced.current = true;
    if (launchResolved === "resumed") {
      const tracks = busState?.tracks?.length ?? 0;
      const versions = PART_ORDER.reduce(
        (sum, part) => sum + live.current.channels[part].versions.filter((v) => v.restored).length,
        0,
      );
      pushToast({
        tone: "ok",
        text: restoredToast({
          tracks,
          tempo: busState?.tempo ?? null,
          key: busState?.key_marker ? stripKeyMarker(busState.key_marker) : null,
          versions,
        }),
      });
    } else if (launchResolved === "session-error" && sessionInfo) {
      pushToast({ text: sessionErrorToast(sessionInfo) });
    }
  }, [launchResolved, pushToast, busState, sessionInfo]);

  /** Обёртка команды: pending-строка Dock (видна после 300 мс) + итог + toast на ошибку. */
  const run = useCallback(
    async <T,>(
      command: string,
      arg: string | undefined,
      fn: () => Promise<T>,
      options: RunOptions<T> = {},
    ): Promise<T | undefined> => {
      const tool = DOCK_TOOL[command] ?? "core";
      const title = `${command}${arg ? ` (${arg})` : ""}`;
      const op: Op = {
        command,
        startedAt: performance.now(),
        dismissed: false,
        pending: {
          tool,
          command,
          sinceTs: Date.now(),
          text: `● ${tool}: ${title} — ${dockVerb(command, arg, options.detail)}…`,
        },
      };
      const finish = (line: DockLine | null) => {
        inflight.current = inflight.current.filter((o) => o !== op);
        const rest = inflight.current.at(-1);
        setDockBackground(Math.max(0, inflight.current.length - 1));
        if (rest) {
          setDockPending(rest.pending);
        } else {
          setDockPending(null);
          if (!op.dismissed) setDockLine(line);
        }
      };
      inflight.current.push(op);
      setDockBackground(Math.max(0, inflight.current.length - 1));
      setDockLine(null);
      setDockPending(op.pending);
      try {
        const result = await fn();
        const secs = fmt((performance.now() - op.startedAt) / 1000);
        const tail = options.effect?.(result);
        finish({
          icon: "ok",
          ts: Date.now(),
          text: `${tool}: ${title} — готово · ${secs} с${tail ? ` ${tail}` : ""}`,
        });
        return result;
      } catch (error) {
        const text = errorText(error);
        finish({ icon: "error", ts: Date.now(), text: `${tool}: ${title} — ${text}` });
        if (!options.quiet) pushToast({ text, fixLabel: "Повторить", fix: options.retry });
        options.onError?.(text);
        return undefined;
      }
    },
    [pushToast],
  );

  const analyzeLoop = useCallback(
    async (path: string, copyIntoWorkspace = false) => {
      lastAttempt.current = { path, copy: copyIntoWorkspace };
      setAnalyzing(true);
      setXrayError(null);
      const report = await run(
        "analyze_loop",
        undefined,
        () => api.analyzeLoop({ path, copy_into_workspace: copyIntoWorkspace }),
        {
          quiet: true,
          onError: setXrayError,
          effect: (r) => `→ ${fmt(r.bpm)} BPM · ${r.key}`,
        },
      );
      setAnalyzing(false);
      if (report) {
        setXray(report);
        setSelectedBpm(null);
        setLoopFile({ name: basename(path), path });
      }
    },
    [api, run],
  );

  const retryAnalyze = useCallback(
    async (copyIntoWorkspace?: boolean) => {
      const last = lastAttempt.current;
      if (last) await analyzeLoop(last.path, copyIntoWorkspace ?? last.copy);
    },
    [analyzeLoop],
  );

  /** [переанализировать] у эталона: X-Ray по пути из loop_ref.json — после рестарта сам отчёт потерян. */
  const reanalyzeReference = useCallback(async () => {
    const path = live.current.loopReference?.loop_path;
    if (!path) return;
    await analyzeLoop(path);
    // ядро перезаписало запись — читаем факт, а не сочиняем время сами
    setLoopReference(await api.loopReference());
  }, [analyzeLoop, api]);

  // Именованные выражения: кнопка [Повторить] в toast перезапускает ту же команду.
  const adoptLoop = useCallback(async function adoptLoop(bpm: number, key: string) {
    setAdopting(true);
    const result = await run(
      "adopt_loop",
      undefined,
      () => api.adoptLoop({ bpm, key, source: live.current.loopFile?.path ?? "loop" }),
      {
        effect: (r) => `→ сессия: ${fmt(r.tempo)} BPM · ${r.marker}`,
        retry: () => void adoptLoop(bpm, key),
      },
    );
    setAdopting(false);
    if (result) await refreshBusState();
  }, [api, refreshBusState, run]);

  const generatePart = useCallback(
    async (part: PartId, chips: ChipValues) => {
      if (!musicContext || musicContext.bpm == null) {
        pushToast({ text: NO_CONTEXT });
        return;
      }
      const name = PARTS[part].accusative;
      patchChannel(part, (c) => ({ ...c, status: "generating", error: null }));
      await run(
        "generate_part",
        name,
        () => api.generatePart({ tool: part, params: toolParams(part, chips, musicContext) }),
        {
          quiet: true,
          onError: (text) =>
            patchChannel(part, (c) => ({
              ...c,
              status: "ready",
              error: { text, retry: { kind: "generate", chips } },
            })),
          effect: (s) => `→ слой ${PARTS[s.part].accusative} v${s.version}`,
        },
      );
      patchChannel(part, (c) => (c.status === "generating" ? { ...c, status: "ready" } : c));
    },
    [api, musicContext, patchChannel, pushToast, run],
  );

  const regenerate = useCallback(
    async (part: PartId, chips: ChipValues) => {
      const last = live.current.channels[part].versions.at(-1)?.suggestion;
      if (!last) {
        await generatePart(part, chips);
        return;
      }
      if (!musicContext || musicContext.bpm == null) {
        pushToast({ text: NO_CONTEXT });
        return;
      }
      const name = PARTS[part].accusative;
      // ядро накладывает diff на параметры последней версии — считаем против неё
      const { diff, keys } = paramDiff(part, last.params, chips, musicContext);
      patchChannel(part, (c) => ({ ...c, status: "generating", error: null }));
      await run(
        "regenerate",
        name,
        () => api.regenerate({ part, params_diff: diff }),
        {
          quiet: true,
          detail: keys.length ? keys.join(", ") : undefined,
          onError: (text) =>
            patchChannel(part, (c) => ({
              ...c,
              status: "ready",
              error: { text, retry: { kind: "generate", chips } },
            })),
          effect: (s) => `→ слой ${PARTS[s.part].accusative} обновлён (v${s.version})`,
        },
      );
      patchChannel(part, (c) => (c.status === "generating" ? { ...c, status: "ready" } : c));
    },
    [api, generatePart, musicContext, patchChannel, pushToast, run],
  );

  const acceptPart = useCallback(
    async (part: PartId, version: number) => {
      const name = PARTS[part].accusative;
      patchChannel(part, (c) => ({ ...c, error: null }));
      const result = await run(
        "accept_part",
        `${name} v${version}`,
        () => api.acceptPart({ part, version }),
        {
          quiet: true,
          onError: (text) =>
            patchChannel(part, (c) => ({
              ...c,
              error: { text, retry: { kind: "accept", version } },
            })),
          effect: (r: AcceptPartOutput) => `→ дорожка ${r.imported_tracks.join(", ") || "создана"}`,
        },
      );
      if (!result) return;
      patchChannel(part, (c) =>
        decideVersion(c, version, "accepted", result.imported_tracks),
      );
      const tracks = result.imported_tracks.join(", ");
      pushToast({ tone: "ok", text: `${name} v${version} в сессии — ${tracks || "дорожка создана"}` });
      await refreshBusState();
      // спека acceptance §3: локальное решение → немедленный повторный pull,
      // панель Статистики обновляется в тот же кадр, что бейдж канала
      await refreshAcceptanceStats();
    },
    [api, patchChannel, pushToast, refreshAcceptanceStats, refreshBusState, run],
  );

  const rejectPart = useCallback(
    async (part: PartId, version: number) => {
      const name = PARTS[part].accusative;
      // void не отличить от ошибки — успех маркируем сами
      const ok = await run(
        "reject_part",
        `${name} v${version}`,
        () => api.rejectPart({ part, version }).then(() => true as const),
        {
          quiet: true,
          onError: (text) =>
            patchChannel(part, (c) => ({
              ...c,
              error: { text, retry: { kind: "reject", version } },
            })),
          effect: () => "→ версия отклонена",
        },
      );
      if (ok) {
        patchChannel(part, (c) => decideVersion(c, version, "rejected"));
        await refreshAcceptanceStats();
      }
    },
    [api, patchChannel, refreshAcceptanceStats, run],
  );

  const retryChannel = useCallback(
    async (part: PartId) => {
      const err = live.current.channels[part].error;
      if (!err) return;
      if (err.retry.kind === "generate") await regenerate(part, err.retry.chips);
      else if (err.retry.kind === "accept") await acceptPart(part, err.retry.version);
      else await rejectPart(part, err.retry.version);
    },
    [acceptPart, regenerate, rejectPart],
  );

  const acceptAllReady = useCallback(async () => {
    for (const part of PART_ORDER) {
      const last = live.current.channels[part].versions.at(-1);
      if (last && !last.decision) await acceptPart(part, last.suggestion.version);
    }
  }, [acceptPart]);

  const runSelfCheck = useCallback(
    async function runSelfCheck(bouncePath: string) {
      setChecking(true);
      setSelfCheckError(null);
      setSelfCheck(null);
      setSelfCheckRetry({ label: "Повторить проверку", run: () => runSelfCheck(bouncePath) });
      const report = await run(
        "run_self_check",
        undefined,
        () => api.runSelfCheck({ bounce_path: bouncePath }),
        {
          quiet: true,
          onError: setSelfCheckError,
          effect: (r) => `→ итог: ${r.verdict}`,
        },
      );
      setChecking(false);
      // блок цели показываем, только когда проверен файл последнего экспорта
      setLastExport((prev) => (prev?.path === bouncePath ? prev : null));
      if (report) {
        setSelfCheckRetry(null);
        setSelfCheck(report);
        setSelfCheckPath(bouncePath);
      }
    },
    [api, run],
  );

  const exportAndCheck = useCallback(async function exportAndCheck(target: MasterTarget) {
    setExporting(true);
    setSelfCheckError(null);
    setSelfCheckRetry({ label: "Повторить экспорт", run: () => exportAndCheck(target) });
    const result = await run<ExportTrackOutput>(
      "export_track",
      undefined,
      () => api.exportTrack({ target }),
      {
        // ошибку показывает и вкладка Self-Check, и toast
        onError: setSelfCheckError,
        detail: target === "none" ? undefined : `цель ${targetLabel(target)}`,
        effect: (r) => `→ ${fmt(r.seconds)} с · ${fmt(r.lufs)} LUFS`,
      },
    );
    setExporting(false);
    if (result) {
      setLastExport(result);
      await runSelfCheck(result.path);
    }
  }, [api, run, runSelfCheck]);

  /** [Save WAV]: трек уходит из приложения без цели громкости и без проверки. */
  const exportWav = useCallback(async function exportWav() {
    setExporting(true);
    const result = await run<ExportTrackOutput>(
      "export_track",
      undefined,
      () => api.exportTrack({ target: "none" }),
      {
        detail: "Save WAV",
        effect: (r) => `→ ${fmt(r.seconds)} с · ${fmt(r.lufs)} LUFS`,
        retry: () => void exportWav(),
      },
    );
    setExporting(false);
    if (result) {
      setLastExport(result);
      pushToast({
        tone: "ok",
        text: `WAV сохранён — ${result.path.split("/").pop() ?? result.path} (${fmt(result.lufs)} LUFS)`,
      });
    }
  }, [api, pushToast, run]);

  // ── C8 · Микс (спека ui-mix-assistant-v0) ──

  const refreshMixSnapshot = useCallback(async () => {
    try {
      setMixSnapshot(await api.mixSnapshot());
    } catch {
      /* pull: панель показывает no-engine — данные подтянутся при следующем открытии */
    }
  }, [api]);

  const mixSuggest = useCallback(
    async function mixSuggest(bouncePath: string) {
      setMixAnalyzing(true);
      setMixError(null);
      setMixRetry({ label: "Повторить анализ", run: () => mixSuggest(bouncePath) });
      const result = await run(
        "mix_suggest",
        undefined,
        () => api.mixSuggest({ bounce_path: bouncePath }),
        {
          quiet: true,
          onError: setMixError,
          effect: (r) => `→ предложений: ${r.suggestions.length}`,
        },
      );
      setMixAnalyzing(false);
      if (result) {
        setMixRetry(null);
        setMixSuggestions(result);
        // сводка живая: текущие значения могли быть сняты до анализа
        await refreshMixSnapshot();
      }
    },
    [api, refreshMixSnapshot, run],
  );

  const applySuggestion = useCallback(
    async function applySuggestion(card: MixProposal) {
      const result = await run(
        "apply_mix",
        `${card.target.track_name} ${card.delta_display}`,
        () =>
          api
            .applyMix({ proposals: [card] } satisfies ApplyMixInput)
            .then((r: MixApplyResult) => {
              // неудача одного предложения — честная ошибка этой карточки
              const fail = r.failed.find((f) => f.id === card.id);
              if (fail) throw new Error(fail.error);
              return r;
            }),
        {
          effect: (r: MixApplyResult) =>
            `→ ${r.applied.find((a) => a.id === card.id)?.command ?? "mix"}`,
          retry: () => void applySuggestion(card),
        },
      );
      if (!result) return;
      setMixApplied((list) => [...list, { card, at: Date.now() }]);
      setMixSuggestions((prev) =>
        prev ? { ...prev, suggestions: prev.suggestions.filter((s) => s.id !== card.id) } : prev,
      );
      // сводка обновилась — пользователь видит новое текущее (§4 спеки)
      await refreshMixSnapshot();
    },
    [api, refreshMixSnapshot, run],
  );

  // revert_mix в контракте v0.3 нет (v1): вызывать ядро нечем, поэтому этот
  // путь честно объясняет это вместо мёртвого вызова. Сигнатура остаётся,
  // пока панель зовёт её с (id, label); с появлением команды сюда вернётся вызов.
  const revertSuggestion = useCallback(async function revertSuggestion() {
    pushToast({
      text: "Откат появится с revert_mix (v1) — пока верни значения руками в SoundCraft (они видны в сводке)",
    });
  }, [pushToast]);

  const toggleAb = useCallback(
    async function toggleAb(card: MixProposal) {
      const on = !live.current.abMuted.includes(card.target.track_id);
      const ok = await run(
        "mix_mute",
        `${card.target.track_name} — ${on ? "глушу" : "возвращаю"}`,
        () => api.mixMute({ tracks: [card.target.track_id], on }).then(() => true as const),
        {
          effect: () => (on ? "→ A/B: трек заглушен — сравни" : "→ A/B: трек снова слышен"),
          retry: () => void toggleAb(card),
        },
      );
      if (ok) setAbMuted((list) => (on ? [...list, card.target.track_id] : list.filter((x) => x !== card.target.track_id)));
    },
    [api, run],
  );

  const requestCheckTab = useCallback((target: MasterTarget) => {
    setCheckTargetRequest({ target, at: Date.now() });
    setAiTab("check");
  }, []);

  const dismissDock = useCallback(() => {
    // v0: «отменить показ» — строка уходит, операция в ядре продолжается
    inflight.current.forEach((o) => {
      o.dismissed = true;
    });
    setDockPending(null);
    setDockLine(null);
  }, []);

  const dismissXrayError = useCallback(() => setXrayError(null), []);
  const dismissSelfCheckError = useCallback(() => {
    setSelfCheckError(null);
    setSelfCheckRetry(null);
  }, []);
  const dismissMixError = useCallback(() => {
    setMixError(null);
    setMixRetry(null);
  }, []);

  const requestRackFocus = useCallback(() => setRackFocusAt(Date.now()), []);

  const selectChannelVersion = useCallback((part: PartId, version: number | null) => {
    patchChannel(part, (c) => ({ ...c, selectedVersion: version }));
  }, [patchChannel]);

  const markAuditioned = useCallback((part: PartId, version: number) => {
    setChannels((map) => ({
      ...map,
      [part]: {
        ...map[part],
        versions: map[part].versions.map((v) =>
          v.suggestion.version === version ? { ...v, auditioned: true } : v,
        ),
      },
    }));
  }, []);

  const value = useMemo<CockpitStore>(
    () => ({
      hostStatus,
      busState,
      engineOverlay,
      setEngineOverlay,
      loopFile,
      analyzing,
      xray,
      xrayError,
      dismissXrayError,
      selectedBpm,
      selectBpm: setSelectedBpm,
      adopting,
      channels,
      musicContext,
      rackFocusAt,
      requestRackFocus,
      selectChannelVersion,
      markAuditioned,
      checking,
      selfCheck,
      selfCheckPath,
      selfCheckError,
      dismissSelfCheckError,
      selfCheckRetry,
      lastExport,
      exporting,
      canExport: busState?.engine === "up" && (busState.tracks?.length ?? 0) > 0,
      busLog,
      drawerOpen,
      setDrawerOpen,
      theme,
      setTheme,
      dockPending,
      dockLine,
      dockBackground,
      dismissDock,
      toasts,
      pushToast,
      dismissToast,
      analyzeLoop,
      retryAnalyze,
      adoptLoop,
      generatePart,
      regenerate,
      retryChannel,
      acceptPart,
      rejectPart,
      acceptAllReady,
      runSelfCheck,
      exportAndCheck,
      exportWav,
      refreshBusState,
      mixSnapshot,
      mixSuggestions,
      mixAnalyzing,
      mixError,
      dismissMixError,
      mixRetry,
      mixApplied,
      abMuted,
      refreshMixSnapshot,
      mixSuggest,
      applySuggestion,
      revertSuggestion,
      toggleAb,
      aiTab,
      setAiTab,
      checkTargetRequest,
      requestCheckTab,
      acceptanceStats,
      acceptanceError,
      refreshAcceptanceStats,
      sessionInfo,
      launch: launchResolved ?? "fresh",
      warming,
      warmingQuiet,
      hasProject,
      loopReference,
      reanalyzeReference,
      serial,
      unit,
      engineWakingSince,
    }),
    [
      hostStatus, busState, engineOverlay, loopFile, analyzing, xray, xrayError, dismissXrayError,
      selectedBpm, adopting, channels, musicContext, rackFocusAt, requestRackFocus,
      selectChannelVersion, markAuditioned, checking, selfCheck, selfCheckPath,
      selfCheckError, dismissSelfCheckError, selfCheckRetry, lastExport, exporting, busLog, drawerOpen,
      theme, setTheme,
      dockPending, dockLine, dockBackground, dismissDock, toasts, pushToast, dismissToast,
      analyzeLoop, retryAnalyze, adoptLoop, generatePart, regenerate, retryChannel,
      acceptPart, rejectPart, acceptAllReady, runSelfCheck, exportAndCheck, exportWav, refreshBusState,
      mixSnapshot, mixSuggestions, mixAnalyzing, mixError, dismissMixError, mixRetry,
      mixApplied, abMuted, refreshMixSnapshot, mixSuggest, applySuggestion, revertSuggestion,
      toggleAb, aiTab, checkTargetRequest, requestCheckTab,
      acceptanceStats, acceptanceError, refreshAcceptanceStats,
      sessionInfo, launchResolved, warming, warmingQuiet, hasProject, loopReference, reanalyzeReference,
      serial, unit, engineWakingSince,
    ],
  );

  return <StoreContext.Provider value={value}>{children}</StoreContext.Provider>;
}
