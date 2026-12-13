/**
 * S7 · Bus Inspector (спека §S7) — выдвижной журнал шины справа, поверх AI
 * Panel: прозрачность вызовов «кокпит → ядро → MCP-инструменты». Источник —
 * события bus_log {ts, tool, command, status, ms}; последние сверху. Фильтры
 * по статусу и инструменту — локальные. Состав v0 — только лог: чат-инпут
 * показан выключенным (вернётся с автопилотом, этап 4).
 *
 * Экран устройства (дизайн-язык §3): тёмная дисплей-вставка во всю высоту,
 * mono-лог, статусы — LED-точки в строках; фильтры — клавиши-переключатели на
 * светлом козырьке дисплея.
 */
import { useEffect, useMemo, useState } from "react";
import { X } from "lucide-react";
import type { BusLogEvent } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { Display } from "@/components/hw/display";
import { Led, type LedTone } from "@/components/hw/led";
import { Button } from "@/components/ui/button";
import { fmt } from "@/lib/format";
import { VOLATILE } from "@/lib/launch";

type StatusFilter = BusLogEvent["status"] | "all";

const STATUS: Record<BusLogEvent["status"], { tone: LedTone; label: string; caption: string }> = {
  ok: { tone: "ok", label: "успех", caption: "готово за" },
  timeout: { tone: "warn", label: "таймаут", caption: "нет ответа за" },
  error: { tone: "error", label: "ошибка", caption: "ошибка через" },
};

const time = (ts: number) => new Date(ts).toLocaleTimeString("ru-RU", { hour12: false });

/** «120 мс», «1.5 с», «30 с»: долгие ожидания читаются в секундах. */
const duration = (ms: number) => (ms < 10_000 ? `${fmt(ms, 0)} мс` : `${fmt(ms / 1000)} с`);

/** Клавиша-переключатель фильтра: включённая залита графитом. */
const FILTER =
  "aria-pressed:border-ink aria-pressed:bg-ink aria-pressed:text-surface inline-flex h-6 items-center gap-1 rounded-xl border border-ink bg-raised px-2 font-mono text-[11px] leading-none whitespace-nowrap text-ink-soft transition-colors outline-none select-none hover:text-ink focus-visible:ring-2 focus-visible:ring-ring/50";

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
      className="absolute inset-y-0 right-0 z-30 flex w-80 flex-col border-l border-ink bg-surface"
    >
      <header className="flex h-9 shrink-0 items-center gap-2 border-b border-seam-dark pr-1.5 pl-3 shadow-[0_1px_0_var(--seam-light)]">
        <h2 className="text-[13px] leading-none font-semibold text-ink">Инспектор шины</h2>
        <span className="font-mono text-[10px] leading-none text-ink-soft">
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

      {/* светлый козырёк дисплея: фильтры */}
      <div className="flex shrink-0 flex-col gap-1.5 p-2">
        <div aria-label="Фильтр по статусу" className="flex flex-wrap gap-1" role="group">
          <button
            aria-pressed={status === "all"}
            className={FILTER}
            onClick={() => setStatus("all")}
            type="button"
          >
            все
          </button>
          {(Object.keys(STATUS) as BusLogEvent["status"][]).map((key) => (
            <button
              aria-label={STATUS[key].label}
              aria-pressed={status === key}
              className={FILTER}
              key={key}
              onClick={() => setStatus(key)}
              title={STATUS[key].label}
              type="button"
            >
              <Led size={6} tone={STATUS[key].tone} />
            </button>
          ))}
        </div>
        <div aria-label="Фильтр по инструменту" className="flex flex-wrap gap-1" role="group">
          {["all", ...tools].map((name) => (
            <button
              aria-pressed={tool === name}
              className={FILTER}
              key={name}
              onClick={() => setTool(name)}
              type="button"
            >
              {name === "all" ? "все инструменты" : name}
            </button>
          ))}
        </div>
      </div>

      <Display className="mx-2 flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto p-2">
        {busLog.length === 0 ? (
          <p className="text-display-muted px-1 py-6 text-center leading-4">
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
          <p className="text-display-muted px-1 py-6 text-center leading-4">Под фильтр ничего не попало</p>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {rows.map((event, at) => {
              const took = duration(event.ms);
              return (
                <li
                  className="grid grid-cols-[4rem_minmax(0,1fr)_auto] items-baseline gap-x-2 text-xs leading-4"
                  key={at}
                >
                  <span className="text-display-muted">{time(event.ts)}</span>
                  <span className="truncate text-display-text" title={event.command}>
                    {event.command}
                  </span>
                  <span className="flex items-center gap-1" title={`${STATUS[event.status].caption} ${took}`}>
                    <Led size={6} tone={STATUS[event.status].tone} />
                    <span className="text-display-muted">{took}</span>
                  </span>
                  <span className="text-display-muted col-start-2 truncate">{event.tool}</span>
                </li>
              );
            })}
          </ul>
        )}
      </Display>

      {restored ? (
        <p className="text-ink-soft px-3 pt-2 text-[10px] leading-snug">{VOLATILE.logCaption}</p>
      ) : null}

      {/* состав v0 — только лог: чат отложен до автопилота (этап 4) */}
      <input
        aria-label="Чат шины — недоступен до этапа 4"
        className="text-ink-soft m-2 h-7 rounded border border-ink-faint bg-sunken px-2 font-mono text-xs outline-none disabled:opacity-70"
        disabled
        placeholder="чат вернётся с автопилотом (этап 4)"
        title="Чат отложен до автопилота — пока кокпит работает в ручном режиме"
      />
    </aside>
  );
}
