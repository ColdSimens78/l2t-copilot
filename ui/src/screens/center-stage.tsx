/**
 * Центр окна после Loop X-Ray: тумблер [Слои] [Playlist]. Слои (S4) — что
 * предложено в Rack; Playlist (S5) — что уже лежит в сессии движка. Сам центр
 * остаётся зоной приёма другого лупа: дроп мимо зон окна считается дропом лупа.
 * Наложение призрачных нот в Piano Roll — отдельная работа.
 */
import { useCallback, useRef, useState } from "react";
import { ArrowLeft } from "lucide-react";
import type { PartId } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { displayedVersion, type ChannelVersion } from "@/store/channels";
import { PARTS, PART_ORDER } from "@/lib/parts";
import { plural } from "@/lib/format";
import { resolveDropPath, useFileDrop, type DroppedFile } from "@/lib/use-file-drop";
import { tabPanelProps } from "@/lib/tab-panel";
import { PanelTabs } from "@/components/cockpit/panel-tabs";
import { Button } from "@/components/ui/button";
import { Caps } from "@/components/hw/caps";
import { Empty } from "@/components/hw/empty";
import { Led } from "@/components/hw/led";
import { cn } from "@/lib/utils";
import { PlaylistView } from "@/screens/playlist";

type CenterView = "layers" | "playlist";

export function CenterStage() {
  const { analyzeLoop, busState, hostStatus } = useCockpit();
  const [view, setView] = useState<CenterView>("layers");
  const ref = useRef<HTMLElement>(null);

  const onDrop = useCallback(
    (file: DroppedFile) => {
      const path = resolveDropPath(file);
      if (path) void analyzeLoop(path);
    },
    [analyzeLoop],
  );
  // fallback: дроп мимо всех зон окна — это новый луп
  const { dragOver, html5 } = useFileDrop(ref, onDrop, { fallback: true });
  // при спящем движке сессии для Playlist нет — счётчик дорожек не показываем
  const trackCount = hostStatus === "up" ? (busState?.tracks?.length ?? 0) : 0;

  return (
    <section
      {...html5}
      aria-label="Центр"
      className={cn(
        "relative flex min-h-0 flex-1 flex-col transition-colors",
        dragOver && "bg-ink/10",
      )}
      ref={ref}
    >
      <PanelTabs
        idPrefix="center"
        label="Центр"
        onChange={setView}
        tabs={[
          { id: "layers", label: "Слои" },
          {
            id: "playlist",
            label: "Playlist",
            badge:
              trackCount > 0 ? (
                <span className="bg-sunken text-ink rounded px-1.5 font-mono text-[10px] leading-4">
                  {trackCount}
                </span>
              ) : null,
          },
        ]}
        value={view}
      />
      <div
        {...tabPanelProps("center", view)}
        className="flex min-h-0 flex-1 flex-col p-2 animate-in fade-in slide-in-from-bottom-0.5 duration-150 motion-reduce:animate-none"
        key={view}
      >
        {view === "layers" ? <LayersStage /> : <PlaylistView />}
      </div>
      {dragOver ? (
        <div
          aria-hidden
          className="bg-surface/90 text-ink pointer-events-none absolute inset-0 z-10 flex items-center justify-center text-sm"
        >
          Отпусти — разберу как новый луп
        </div>
      ) : null}
    </section>
  );
}

function LayersStage() {
  const { channels, requestRackFocus } = useCockpit();

  const layers = PART_ORDER.flatMap((part: PartId) => {
    const version = displayedVersion(channels[part]);
    return version ? [{ part, version }] : [];
  });

  return (
    <section
      aria-label="Слои"
      className="flex flex-1 flex-col items-center justify-center gap-4 p-6 text-center"
    >
      <Caps>Слои поверх лупа</Caps>
      {layers.length === 0 ? (
        <Empty hint="другой луп — перетащи в центр окна">Нет предложений — сгенерируй в Rack</Empty>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {layers.map(({ part, version }) => (
            <li className="text-ink flex items-center gap-2 text-sm" key={`${part}:${version.suggestion.version}`}>
              <span aria-hidden className={cn("h-3 w-[3px] shrink-0", PARTS[part].stripe)} />
              {PARTS[part].label}
              <span className="text-ink-soft font-mono text-xs">
                v{version.suggestion.version} · {plural(version.suggestion.notes.length, "нота", "ноты", "нот")}
              </span>
              <Decision version={version} />
            </li>
          ))}
        </ul>
      )}
      <p className="text-ink-soft text-xs">
        Наложение призрачных нот в Piano Roll — следующий экран; ноты партий пока
        видны в мини-превью каналов.
      </p>
      <Button onClick={requestRackFocus} size="sm" variant="ghost">
        <ArrowLeft />
        к Channel Rack
      </Button>
      {layers.length > 0 ? (
        <p className="text-ink-soft text-[11px]">Другой луп — перетащи в центр окна</p>
      ) : null}
    </section>
  );
}

function Decision({ version }: { version: ChannelVersion }) {
  if (version.decision === "accepted") {
    return (
      <span className="text-ok flex items-center gap-1 text-xs">
        <Led size={6} tone="ok" />
        в сессии{version.tracks?.length ? ` · ${version.tracks.join(", ")}` : ""}
      </span>
    );
  }
  if (version.decision === "rejected") return <span className="text-ink-soft text-xs">отклонено</span>;
  return null;
}
