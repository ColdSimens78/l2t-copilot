/**
 * S · Acceptance Rate (спека ui-acceptance-rate-v0), вкладка [Статистика]:
 * доля оставленных партий (метрика PRD §4) — общая фраза + полоса и
 * per-канальные строки. Источник — get_acceptance_stats (C7, локальный
 * manifest), события не нужны: открытие вкладки = pull (спека §3).
 *
 * Нет loading-состояния (принцип §0.3): данные локальные, спиннер на этой
 * панели — ошибка дизайна. Чего нет в данных (лента версий, режимы, факты
 * генерации — обогащение C7 у ядра), панель не рисует (принцип §0.4).
 * Приватность — суть фичи и часть интерфейса (§0.1).
 */
import { useEffect, type ReactNode } from "react";
import { Copy } from "lucide-react";
import { useCockpit } from "@/store/cockpit";
import { PARTS, PART_ORDER } from "@/lib/parts";
import { plural } from "@/lib/format";
import type { PartId } from "@/types/contract";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** Порог честности малых выборок (спека §0.2). */
const SMALL_SAMPLE = 10;

export function AcceptancePanel() {
  const { acceptanceStats, acceptanceError, refreshAcceptanceStats, pushToast } = useCockpit();

  // открытие вкладки → pull; после локального accept/reject панель перемонтируется
  // при возврате на вкладку — данные всегда с последнего открытия (staleness §3)
  useEffect(() => {
    void refreshAcceptanceStats();
  }, [refreshAcceptanceStats]);

  if (acceptanceError) {
    return (
      <div className="border-destructive/40 rounded-lg border p-2 text-xs" role="alert">
        <p className="text-card-foreground mb-0.5 font-medium">Статистика недоступна</p>
        <p className="text-destructive break-words">{acceptanceError}</p>
        <p className="text-muted-foreground mt-1 text-[11px]">Остальные панели работают.</p>
        <Button className="mt-1.5" onClick={() => void refreshAcceptanceStats()} size="xs" variant="outline">
          Повторить
        </Button>
      </div>
    );
  }
  if (!acceptanceStats) {
    // данных ещё не запрашивали — один кадр до ответа ядра, без спиннера (§0.3)
    return <Empty />;
  }
  const { total, accepted, rate, per_part } = acceptanceStats;
  if (total === 0) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
        <Empty>
          <p className="text-card-foreground text-sm leading-snug">
            Пока нет решений. Сгенерируй партии в Channel Rack — после первого ✓/✕ здесь
            появится статистика.
          </p>
        </Empty>
        <section aria-label="Что будет измеряться" className="rounded-xl border p-2">
          <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">
            По каналам — после первых решений
          </h3>
          <ul className="mt-1.5 flex flex-col gap-1.5">
            {PART_ORDER.map((part: PartId) => (
              <li className="flex items-center gap-2 text-xs" key={part}>
                <span
                  aria-hidden
                  className="size-2 shrink-0 rounded-full opacity-40"
                  style={{ background: PARTS[part].color }}
                />
                <span className="text-muted-foreground">{PARTS[part].label}</span>
                <span className="text-muted-foreground ml-auto font-mono text-[11px]">0/0</span>
              </li>
            ))}
          </ul>
        </section>
        <Privacy />
      </div>
    );
  }

  const percent = Math.round((rate ?? accepted / total) * 100);
  const byPart = new Map(per_part.map((row) => [row.part, row]));
  const copySummary = () => {
    const payload = JSON.stringify({ overall: { accepted, total, rate }, per_part }, null, 2);
    navigator.clipboard
      .writeText(payload)
      .then(
        () => pushToast({ tone: "ok", text: "✓ Сводка скопирована в буфер — значения, без params" }),
        () => pushToast({ text: "Буфер обмена недоступен — скопируй вручную из инспектора" }),
      );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
      {/* общая фраза + полоса (спека §2) */}
      <section aria-label="Acceptance Rate" className="rounded-xl border p-2">
        <p className="text-card-foreground text-sm leading-snug">
          Ты оставляешь{" "}
          <span className="text-success font-semibold">
            {accepted} из {total}
          </span>{" "}
          {plural(total, "предложение", "предложения", "предложений")} ИИ
        </p>
        <div
          aria-hidden
          className="bg-foreground/15 mt-1.5 h-2 overflow-hidden rounded-full"
          role="img"
          aria-label={`Доля принятых: ${percent}%`}
        >
          <div className="bg-success h-full rounded-full" style={{ width: `${percent}%` }} />
        </div>
        <p className={cn("mt-1 font-mono text-xs", percent >= 50 ? "text-success" : "text-warning")}>
          {percent}%
        </p>
        {total < SMALL_SAMPLE ? (
          <p className="text-muted-foreground mt-1 text-[11px] leading-snug">
            Метрика осмысленна от ~{SMALL_SAMPLE} решений — пока это просто история решений.
          </p>
        ) : null}
      </section>

      {/* per-канал строки (спека §2); лента версий появится с обогащением C7 */}
      <section aria-label="По каналам" className="rounded-xl border p-2">
        <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">По каналам</h3>
        <ul className="mt-1.5 flex flex-col gap-1.5">
          {PART_ORDER.map((part: PartId) => {
            const row = byPart.get(part);
            const ratePart = row && row.total > 0 ? Math.round((row.accepted / row.total) * 100) : null;
            return (
              <li className="flex items-center gap-2 text-xs" key={part}>
                <span
                  aria-hidden
                  className="size-2 shrink-0 rounded-full"
                  style={{ background: PARTS[part].color }}
                />
                <span className="text-card-foreground">{PARTS[part].label}</span>
                <span className="text-muted-foreground ml-auto font-mono text-[11px]">
                  {row ? `${row.accepted}/${row.total}${ratePart !== null ? ` (${ratePart}%)` : ""}` : "0/0"}
                </span>
              </li>
            );
          })}
        </ul>
      </section>

      <Privacy onCopy={copySummary} />
    </div>
  );
}

function Empty({ children }: { children?: ReactNode }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-4 text-center">
      {children ?? (
        <>
          <p className="text-card-foreground text-sm">Считаю решения…</p>
          <p className="text-muted-foreground text-xs">manifest.json в папке проекта</p>
        </>
      )}
    </div>
  );
}

/** Строка приватности — суть фичи (спека §0.1, тексты §6). */
function Privacy({ onCopy }: { onCopy?: () => void }) {
  return (
    <section className="mt-auto shrink-0 rounded-lg border border-dashed p-2 text-[11px]">
      <p className="text-muted-foreground leading-snug" title="manifest.json лежит в staging/ workspace. Удалишь файл — статистика начнётся с нуля.">
        🔒 Всё локально: считается из manifest.json в папке твоего проекта. Без облака, без
        телеметрии, без отправки данных.
      </p>
      {onCopy ? (
        <Button className="mt-1.5" onClick={onCopy} size="xs" variant="outline">
          <Copy />
          Скопировать сводку
        </Button>
      ) : null}
    </section>
  );
}
