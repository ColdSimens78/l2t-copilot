/**
 * TopBar — корпусная рейка 48 px (дизайн-язык §3): LED движка, марка, моно-поля
 * BPM · тональность · LUFS, транспорт read-only с подсказкой (T1: хост — движок),
 * рокер день/ночь и шильда-паспорт, на которой — файл рабочей сессии окна
 * (ui-v04-spec §1.2). LED: up — зелёная горит ровно; waking — янтарная дышит;
 * down — красная. Пока движок не поднялся, лампа — клавиша, открывающая S0;
 * когда поднят — просто индикатор.
 */
import { useState } from "react";
import { PanelRight, Pause, Play, Square } from "lucide-react";

import type { BusState } from "@/types/contract";
import { adapterMode } from "@/ipc/api";
import { stripKeyMarker } from "@/lib/parts";
import { fmt } from "@/lib/format";
import { basenameOf } from "@/lib/launch";
import { useCockpit } from "@/store/cockpit";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Caps } from "@/components/hw/caps";
import { Led } from "@/components/hw/led";
import { Plate } from "@/components/hw/plate";
import { ThemeRocker } from "@/components/hw/rocker";

const engineLabelOf = (status: BusState["engine"]) =>
  status === "up" ? "движок" : status === "waking" ? "движок: прогрев" : "движок: спит";

/** Моно-поле рейки: значение и гравировка-подпись под ним. */
function Field({ label, value, name }: { label: string; value: string; name: string }) {
  return (
    <span aria-label={`${name}: ${value}`} className="flex flex-col gap-px" role="img">
      <span className="font-mono text-[13px] leading-none font-medium text-ink">{value}</span>
      <Caps className="text-[9px] leading-none">{label}</Caps>
    </span>
  );
}

function EngineLamp() {
  const { hostStatus, setEngineOverlay } = useCockpit();
  const label = engineLabelOf(hostStatus);
  const lamp = (
    <Led
      breathe={hostStatus === "waking"}
      label={label}
      tone={hostStatus === "up" ? "ok" : hostStatus === "waking" ? "warn" : "error"}
    />
  );
  if (hostStatus === "up") {
    return (
      <span className="flex items-center" title={label}>
        {lamp}
      </span>
    );
  }
  // не поднялся: подпись видна, а не только цвет лампы
  return (
    <button
      aria-label={`${label} — экран пробуждения движка`}
      className="hover:bg-sunken flex items-center gap-2 rounded px-1 py-0.5 text-xs outline-none select-none focus-visible:ring-2 focus-visible:ring-ring/50"
      onClick={() => setEngineOverlay(true)}
      title="Что с движком и что работает без него"
      type="button"
    >
      {lamp}
      <span className="text-ink">{label}</span>
    </button>
  );
}

export function TopBar() {
  const { busState, setDrawerOpen, drawerOpen, sessionInfo, xray, serial, unit } = useCockpit();
  const [transportHint, setTransportHint] = useState(false);

  // сессия окна — её файл (ui-v04-spec §1.2): он опознаваем и на прогреве, и
  // когда не открылся; имени сессии движка доверяем, когда файла в факте нет
  const session = sessionInfo?.exists
    ? basenameOf(sessionInfo.path)
    : (busState?.session_name ?? null);
  const failed = sessionInfo?.exists === true && !sessionInfo.opened;
  const sessionTitle = failed
    ? `${sessionInfo.path} — не открылся: работа без автосейва`
    : (sessionInfo?.path ?? busState?.session_name ?? undefined);

  return (
    <header className="bg-surface flex h-12 shrink-0 items-center gap-2.5 border-b border-seam-dark pr-2.5 pl-3 shadow-[0_1px_0_var(--seam-light)]">
      <EngineLamp />
      <span className="text-sm leading-none font-bold tracking-[0.06em] text-ink">L2T COCKPIT</span>
      <span aria-hidden className="h-6 w-px bg-seam-dark" />

      <Field
        label="bpm"
        name="темп"
        value={busState?.tempo != null ? String(Math.round(busState.tempo)) : "—"}
      />
      <Field
        label="тональность"
        name="тональность"
        value={busState?.key_marker ? stripKeyMarker(busState.key_marker) : "—"}
      />
      <Field label="lufs · луп" name="громкость лупа" value={xray ? fmt(xray.lufs) : "—"} />

      {adapterMode === "mock" ? (
        <Badge
          className="ml-1 text-ink-soft"
          title="Браузер работает на симуляции ядра; живое ядро — в окне приложения"
          variant="outline"
        >
          демо
        </Badge>
      ) : null}

      <div className="relative ml-auto flex items-center gap-1">
        <Button
          aria-label="Play — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="outline"
        >
          <Play />
        </Button>
        <Button
          aria-label="Pause — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="outline"
        >
          <Pause />
        </Button>
        <Button
          aria-label="Stop — управляет SoundCraft"
          onClick={() => setTransportHint(true)}
          size="icon-sm"
          variant="outline"
        >
          <Square />
        </Button>
        {transportHint ? (
          <div
            className="bg-raised text-ink border-border absolute top-full right-0 z-30 mt-1.5 w-64 rounded border p-2.5 text-xs"
            role="status"
          >
            Воспроизведением управляет SoundCraft: кокпит не трогает транспорт
            сессии.
            <button
              className="text-signal-ink ml-2 underline"
              onClick={() => setTransportHint(false)}
              type="button"
            >
              понял
            </button>
          </div>
        ) : null}
      </div>

      <Button
        aria-expanded={drawerOpen}
        aria-label="Инспектор шины"
        onClick={() => setDrawerOpen(!drawerOpen)}
        size="sm"
        variant={drawerOpen ? "secondary" : "outline"}
      >
        <PanelRight aria-hidden className="size-3.5" />
        шина
      </Button>
      <ThemeRocker />
      <Plate failed={failed} serial={serial} session={session} title={sessionTitle} unit={unit} />
    </header>
  );
}
