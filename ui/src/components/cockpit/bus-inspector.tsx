/**
 * S7 · Bus Inspector (спека §S7) — выдвижной журнал шины справа, поверх AI
 * Panel: прозрачность вызовов «кокпит → ядро → MCP-инструменты». Источник —
 * события bus_log {ts, tool, command, status, ms}; последние сверху. Фильтры
 * по статусу и инструменту — локальные. Состав v0 — только лог: чат-инпут
 * показан выключенным (вернётся с автопилотом, этап 4).
 */
import { useEffect, useMemo, useState } from "react";
import { X } from "lucide-react";
import type { BusLogEvent } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { Button } from "@/components/ui/button";
import { fmt } from "@/lib/format";
import { VOLATILE } from "@/lib/launch";
import { cn } from "@/lib/utils";

type StatusFilter = BusLogEvent["status"] | "all";

const STATUS: Record<BusLogEvent["status"], { glyph: string; label: string; caption: string; text: string }> = {
  ok: { glyph: "✓", label: "успех", caption: "готово за", text: "text-success" },
  timeout: { glyph: "⏱", label: "таймаут", caption: "нет ответа за", text: "text-warning" },
  error: { glyph: "✗", label: "ошибка", caption: "ошибка через", text: "text-destructive" },
};

const time = (ts: number) => new Date(ts).toLocaleTimeString("ru-RU", { hour12: false });

/** «120 мс», «1.5 с», «30 с»: долгие ожидания читаются в секундах. */
const duration = (ms: number) => (ms < 10_000 ? `${fmt(ms, 0)} мс` : `${fmt(ms / 1000)} с`);

const CHIP =
  "rounded-full border px-2 font-mono text-[11px] leading-5 transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50";

export function BusInspector() {
  const { busLog, drawerOpen, setDrawerOpen, launch } = useCockpit();
  // журнал волатилен (ui-v04-spec §1.4): после рестарта он пуст, и это не
  // «вызовов не было» — прошлая история осталась в движке, здесь её не рисуем
  const restored = launch === "resumed";
  const [status, setStatus] = useState<StatusFilter>("all");
  const [tool, setTool] = useState("all");
  const tools = useMemo(() => [...new Set(busLog.map((event) => event.tool))], [busLog]);
  const rows = useMemo(
    () =>
      busLog
        .filter((event) => (status === "all" || event.status === status) && (tool === "all" || event.tool === tool))
        .reverse(),
    [busLog, status, tool],
  );

  useEffect(() => {
    if (!drawerOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setDrawerOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [drawerOpen, setDrawerOpen]);

  if (!drawerOpen) return null;

  return (
    <aside
      aria-label="Инспектор шины"
      className="bg-card text-card-foreground absolute inset-y-0 right-0 z-30 flex w-80 flex-col gap-2 rounded-2xl border p-3 shadow-2xl"
    >
      <header className="flex items-center gap-2">
        <h2 className="text-sm font-semibold">Инспектор шины</h2>
        <span className="text-muted-foreground font-mono text-[11px]">
          {rows.length === busLog.length ? `${busLog.length}` : `${rows.length} из ${busLog.length}`}
        </span>
        <Button
          aria-label="Закрыть инспектор"
          className="ml-auto"
          onClick={() => setDrawerOpen(false)}
          size="icon-xs"
          variant="ghost"
        >
          <X />
        </Button>
      </header>

      <div aria-label="Фильтр по статусу" className="flex flex-wrap gap-1" role="group">
        <button
          className={cn(CHIP, status === "all" ? "border-foreground/40 text-card-foreground" : "border-border text-muted-foreground")}
          onClick={() => setStatus("all")}
          type="button"
        >
          все
        </button>
        {(Object.keys(STATUS) as BusLogEvent["status"][]).map((key) => (
          <button
            className={cn(
              CHIP,
              status === key ? "border-foreground/40 text-card-foreground" : "border-border text-muted-foreground",
            )}
            key={key}
            onClick={() => setStatus(key)}
            title={STATUS[key].label}
            type="button"
          >
            <span className={STATUS[key].text}>{STATUS[key].glyph}</span>
          </button>
        ))}
      </div>
      <div aria-label="Фильтр по инструменту" className="flex flex-wrap gap-1" role="group">
        {["all", ...tools].map((name) => (
          <button
            className={cn(CHIP, tool === name ? "border-foreground/40 text-card-foreground" : "border-border text-muted-foreground")}
            key={name}
            onClick={() => setTool(name)}
            type="button"
          >
            {name === "all" ? "все инструменты" : name}
          </button>
        ))}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto">
        {busLog.length === 0 ? (
          <p className="text-muted-foreground px-1 py-6 text-center text-xs leading-snug">
            {restored ? (
              <>
                {VOLATILE.logEmpty}
                <br />
                {VOLATILE.logPast}
              </>
            ) : (
              <>
                Вызовов ещё не было.
                <br />
                Строки появятся после первой команды — анализа, генерации или экспорта.
              </>
            )}
          </p>
        ) : rows.length === 0 ? (
          <p className="text-muted-foreground px-1 py-6 text-center text-xs">Под фильтр ничего не попало</p>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {rows.map((event, at) => {
              const took = duration(event.ms);
              return (
                <li
                  className="grid grid-cols-[4rem_minmax(0,1fr)_auto] items-baseline gap-x-2 font-mono text-[11px]"
                  key={at}
                >
                  <span className="text-muted-foreground">{time(event.ts)}</span>
                  <span className="text-card-foreground truncate" title={event.command}>
                    {event.command}
                  </span>
                  <span
                    className={cn("shrink-0", STATUS[event.status].text)}
                    title={`${STATUS[event.status].caption} ${took}`}
                  >
                    {STATUS[event.status].glyph} {took}
                  </span>
                  <span className="text-muted-foreground col-start-2 truncate">{event.tool}</span>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {restored ? (
        <p className="text-muted-foreground px-1 text-[10px] leading-snug">{VOLATILE.logCaption}</p>
      ) : null}

      {/* состав v0 — только лог: чат отложен до автопилота (этап 4) */}
      <input
        aria-label="Чат шины — недоступен до этапа 4"
        className="bg-muted/40 text-muted-foreground w-full rounded-lg border px-2 py-1 text-xs"
        disabled
        placeholder="чат вернётся с автопилотом (этап 4)"
        title="Чат отложен до автопилота — пока кокпит работает в ручном режиме"
      />
    </aside>
  );
}
