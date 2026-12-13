/**
 * TopBar (спека §4): точка engine (up зелёная / waking пульс / down красная;
 * пока движок не поднялся — кнопка, открывающая S0; когда он поднят — просто
 * индикатор), сессия (C6 session_name; с v0.4 — файл рабочей сессии окна),
 * BPM + key из get_bus_state (null при спящем движке — примечание 6
 * контракта), транспорт — read-only с подсказкой (T1: хост — движок).
 */
import { useState } from "react";
import { Pause, Play, Square } from "lucide-react";

import type { BusState } from "@/types/contract";
import { adapterMode } from "@/ipc/api";
import { stripKeyMarker } from "@/lib/parts";
import { basenameOf } from "@/lib/launch";
import { useCockpit } from "@/store/cockpit";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ThemeRocker } from "@/components/hw/rocker";
import { cn } from "@/lib/utils";

const engineLabelOf = (status: BusState["engine"]) =>
  status === "up" ? "движок" : status === "waking" ? "движок: прогрев" : "движок: спит";

function EngineDot() {
  const { hostStatus } = useCockpit();
  const dot =
    hostStatus === "up"
      ? "bg-success"
      : hostStatus === "waking"
        ? "bg-warning animate-pulse"
        : "bg-destructive";
  return (
    <>
      <span aria-hidden className={cn("size-2.5 rounded-full", dot)} />
      <span className="text-card-foreground">{engineLabelOf(hostStatus)}</span>
    </>
  );
}

export function TopBar() {
  const { hostStatus, busState, setDrawerOpen, drawerOpen, setEngineOverlay, sessionInfo } =
    useCockpit();
  const [transportHint, setTransportHint] = useState(false);

  const engineLabel = engineLabelOf(hostStatus);
  // сессия окна — её файл (ui-v04-spec §1.2): он опознаваем и на прогреве, и
  // когда не открылся; имени сессии движка доверяем, когда файла в факте нет
  const session = sessionInfo?.exists
    ? basenameOf(sessionInfo.path)
    : (busState?.session_name ?? null);
  const sessionTitle =
    sessionInfo?.exists && !sessionInfo.opened
      ? `${sessionInfo.path} — не открылся: работа без автосейва`
      : (sessionInfo?.path ?? busState?.session_name ?? undefined);
  const tempo = busState?.tempo != null ? `${Math.round(busState.tempo)} BPM` : "— BPM";
  const key = busState?.key_marker ? stripKeyMarker(busState.key_marker) : "—";

  return (
    <header className="bg-card flex items-center gap-3 rounded border px-3 py-2">
      {hostStatus === "up" ? (
        <span className="flex items-center gap-2 text-sm" title={engineLabel}>
          <EngineDot />
        </span>
      ) : (
        <button
          aria-label={`${engineLabel} — экран пробуждения движка`}
          className="focus-visible:ring-ring/50 hover:bg-muted flex items-center gap-2 rounded-md text-sm outline-none focus-visible:ring-2"
          onClick={() => setEngineOverlay(true)}
          title="Что с движком и что работает без него"
          type="button"
        >
          <EngineDot />
        </button>
      )}
      <span className="text-muted-foreground max-w-40 truncate font-mono text-xs" title={sessionTitle}>
        {session ? `сессия: ${session}` : "сессия: —"}
      </span>
      <span className="text-card-foreground font-mono text-xs">
        {tempo} · {key}
      </span>
      {adapterMode === "mock" ? (
        <Badge className="text-muted-foreground" title="Браузер работает на симуляции ядра; живое ядро — в окне приложения" variant="outline">
          демо
        </Badge>
      ) : null}

      <div className="relative ml-auto flex items-center gap-1">
        <Button
          aria-label="Play — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="ghost"
        >
          <Play />
        </Button>
        <Button
          aria-label="Pause — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="ghost"
        >
          <Pause />
        </Button>
        <Button
          aria-label="Stop — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="ghost"
        >
          <Square />
        </Button>
        {transportHint ? (
          <div
            className="bg-popover text-popover-foreground border-border absolute top-full right-0 z-30 mt-1 w-64 rounded-lg border p-2 text-xs shadow-lg"
            role="status"
          >
            Воспроизведением управляет SoundCraft: кокпит не трогает транспорт
            сессии.
            <button
              className="text-primary ml-2 underline"
              onClick={() => setTransportHint(false)}
            >
              понял
            </button>
          </div>
        ) : null}
      </div>

      <ThemeRocker />
      <Button
        aria-expanded={drawerOpen}
        aria-label="Инспектор шины"
        onClick={() => setDrawerOpen(!drawerOpen)}
        size="sm"
        variant={drawerOpen ? "secondary" : "outline"}
      >
        ▤ шина
      </Button>
    </header>
  );
}
