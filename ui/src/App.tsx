/**
 * L2T Cockpit — каркас главного окна (спека ui-screens-v0.md §1):
 * TopBar / (Channel Rack | центр S4/S5 | AI Panel S2/S6) / AI Dock
 * + Bus Inspector drawer (S7). Экраны = фокусы зон одного окна.
 *
 * Каркас — корпус прибора (дизайн-язык §1.1 «панель, не страница»): рейка
 * сверху, статусная строка снизу, между ними три модуля-колонки, разделённые
 * гранью. Модуль стоит на своём месте; никаких «карточек-пузырей», плывущих
 * по странице.
 */
import { ApiContext, currentAdapter } from "@/ipc/api";
import { CockpitProvider, useCockpit } from "@/store/cockpit";
import { TopBar } from "@/components/cockpit/top-bar";
import { ChannelRack } from "@/components/cockpit/channel-rack";
import { AiPanel } from "@/components/cockpit/ai-panel";
import { AiDock } from "@/components/cockpit/ai-dock";
import { ToastHost } from "@/components/cockpit/toast-host";
import { BusInspector } from "@/components/cockpit/bus-inspector";
import { EngineOverlay } from "@/components/cockpit/engine-overlay";
import { DropZone } from "@/screens/s1-drop-zone";
import { CenterStage } from "@/screens/center-stage";
import { useDelayed } from "@/lib/use-delayed";
import { cn } from "@/lib/utils";

/**
 * Прогрев дольше мгновения: в окне up приходит за десятки мс, и приглушение
 * каркаса не должно мигнуть на каждом старте — та же отсрочка, что у S0.
 */
const WARMING_SHOW_MS = 600;

/**
 * Центр: без проекта — drop-зона лупа (S1), с проектом — тумблер Слои /
 * Playlist (S4/S5). Проект — это Loop X-Ray, дорожки сессии или история
 * партий из manifest: вчерашний проект виден и до нового разбора лупа.
 * Ошибка анализа и в таком проекте показывается зоной броска — у неё
 * кнопки повтора.
 */
function Center() {
  const { xray, xrayError, hasProject } = useCockpit();
  return (
    <main className="relative flex min-h-0 flex-col border-r border-ink bg-surface">
      {xray || (!xrayError && hasProject) ? <CenterStage /> : <DropZone />}
    </main>
  );
}

function Shell() {
  // стартовый прогрев с опознанной сессией: каркас виден приглушённо,
  // восстановление — строкой, а не блокером (ui-v04-spec §1.3)
  const { warming } = useCockpit();
  const restoring = useDelayed(warming, WARMING_SHOW_MS);
  return (
    <div className="bg-surface text-ink flex h-svh flex-col">
      <TopBar />
      <div
        aria-busy={restoring || undefined}
        className={cn(
          "relative grid min-h-0 flex-1 grid-cols-[300px_minmax(0,1fr)_320px] transition-opacity",
          restoring && "opacity-60",
        )}
      >
        <ChannelRack />
        <Center />
        <AiPanel />
        {/* S7: drawer поверх правой зоны, пока открыт */}
        <BusInspector />
        {restoring ? (
          <p
            className="bg-raised text-ink absolute top-14 left-1/2 z-20 -translate-x-1/2 rounded border border-ink px-3 py-1.5 text-xs"
            role="status"
          >
            Восстанавливаю вчерашний проект — движок прогревается…
          </p>
        ) : null}
      </div>
      <AiDock />
      <ToastHost />
      {/* S0: оверлей, пока движок не поднялся */}
      <EngineOverlay />
    </div>
  );
}

function App() {
  return (
    <ApiContext.Provider value={currentAdapter}>
      <CockpitProvider>
        <Shell />
      </CockpitProvider>
    </ApiContext.Provider>
  );
}

export default App;
