/**
 * AI Panel — правая зона окна: вкладки Loop X-Ray (S2), Self-Check (S6),
 * Микс (C8) и Статистика (C7). Семейство доверия: X-Ray — про луп,
 * Self-Check — про микс, Микс — что улучшить, Статистика — доверие агенту
 * во времени. Метки при вкладках: общий свет Self-Check и пульс анализа.
 * Вкладка живёт в store: «→ Микс» из S3/S6 и MASTER-TARGET ведут сюда.
 */
import { useCockpit } from "@/store/cockpit";
import { LIGHT_LABEL } from "@/lib/lights";
import { tabPanelProps } from "@/lib/tab-panel";
import { overallLight, selfCheckRows } from "@/lib/xray";
import { LightDot } from "@/components/cockpit/light";
import { PanelTabs } from "@/components/cockpit/panel-tabs";
import { MixPanel } from "@/components/cockpit/mix-panel";
import { SelfCheckPanel } from "@/components/cockpit/self-check-panel";
import { XRayPanel } from "@/components/cockpit/xray-panel";
import { AcceptancePanel } from "@/components/cockpit/acceptance-panel";

export function AiPanel() {
  const { aiTab, setAiTab, selfCheck, xray, analyzing } = useCockpit();
  // громкость строки не зависит от замера экспорта — для метки хватает отчёта
  const light = selfCheck ? overallLight(selfCheckRows(selfCheck, xray, null)) : null;

  return (
    <aside aria-label="AI Panel" className="bg-card flex min-h-0 flex-col gap-2 rounded-2xl border p-3">
      <PanelTabs
        idPrefix="ai"
        label="AI Panel"
        onChange={setAiTab}
        tabs={[
          {
            id: "xray",
            label: "X-Ray",
            badge: analyzing ? (
              <span
                aria-label="Слушаю луп"
                className="bg-warning inline-block size-1.5 shrink-0 animate-pulse rounded-full motion-reduce:animate-none"
                role="img"
              />
            ) : null,
          },
          {
            id: "check",
            label: "Self-Check",
            badge: light ? <LightDot label={LIGHT_LABEL[light]} light={light} /> : null,
          },
          { id: "mix", label: "Микс" },
          { id: "stats", label: "Статистика" },
        ]}
        value={aiTab}
      />
      <div {...tabPanelProps("ai", aiTab)} className="flex min-h-0 flex-1 flex-col">
        {aiTab === "xray" ? (
          <XRayPanel />
        ) : aiTab === "check" ? (
          <SelfCheckPanel />
        ) : aiTab === "mix" ? (
          <MixPanel />
        ) : (
          <AcceptancePanel />
        )}
      </div>
    </aside>
  );
}
