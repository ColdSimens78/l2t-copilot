/**
 * S · Acceptance Rate (спека ui-acceptance-rate-v0), вкладка [Статистика]:
 * доля оставленных партий (метрика PRD §4). Два источника, оба показаны
 * честно (аудит v0.3 R3: total манифеста включает нерешённые записи, rate
 * = принятые/решённые — смешивать знаменатели нельзя):
 * - сводка манифеста — get_acceptance_stats (C7): факты ядра, без фраз
 *   «оставляешь X из total», которые врут при нерешённых записях;
 * - решения этой сессии — история каналов в store: лента точек ✓/✕/pending
 *   с params-диффом (спека §2), с пометкой, что манифест шире.
 * Нет loading-состояния (принцип §0.3); лента версий из manifest и режимы
 * появятся с обогащением C7 — сейчас панель их не рисует (принцип §0.4).
 * Приватность — суть фичи и часть интерфейса (§0.1).
 */
import { useEffect, type ReactNode } from "react";
import { Copy } from "lucide-react";
import { useCockpit } from "@/store/cockpit";
import type { ChannelVersion } from "@/store/channels";
import { PARTS, PART_ORDER, versionDiff } from "@/lib/parts";
import { plural } from "@/lib/format";
import type { PartId } from "@/types/contract";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** Порог честности малых выборок (спека §0.2). */
const SMALL_SAMPLE = 10;

export function AcceptancePanel() {
  const {
    acceptanceStats,
    acceptanceError,
    refreshAcceptanceStats,
    pushToast,
    channels,
  } = useCockpit();

  // открытие вкладки → pull; после локального accept/reject store переспрашивает
  // сам (спека §3) — панель обновляется в тот же кадр, что бейдж канала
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
  const { total, accepted, rate } = acceptanceStats;

  const local = PART_ORDER.map((part: PartId) => ({
    part,
    versions: channels[part].versions,
  })).filter((row) => row.versions.length > 0);
  const localDecided = local.reduce(
    (sum, row) => sum + row.versions.filter((v) => v.decision !== undefined).length,
    0,
  );
  const localAccepted = local.reduce(
    (sum, row) => sum + row.versions.filter((v) => v.decision === "accepted").length,
    0,
  );

  const copySummary = () => {
    const payload = JSON.stringify(
      {
        manifest: { total, accepted, rate },
        this_session: { accepted: localAccepted, decided: localDecided },
        per_part_manifest: acceptanceStats.per_part,
      },
      null,
      2,
    );
    navigator.clipboard
      .writeText(payload)
      .then(
        () => pushToast({ tone: "ok", text: "✓ Сводка скопирована в буфер — значения, без params" }),
        () => pushToast({ text: "Буфер обмена недоступен — скопируй вручную из инспектора" }),
      );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
      {/* сводка манифеста — факты ядра (аудит R3: total включает нерешённые) */}
      <section aria-label="Сводка манифеста" className="rounded-xl border p-2">
        <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">
          Манифест проекта
        </h3>
        {total === 0 ? (
          <p className="text-muted-foreground mt-1 text-xs leading-snug">
            Записей нет — решения появятся после первых ✓/✕ в Channel Rack.
          </p>
        ) : (
          <>
            <p className="text-card-foreground mt-1 text-sm leading-snug">
              Принято{" "}
              <span className="text-success font-semibold">
                {accepted} из {plural(total, "записи", "записей", "записей")}
              </span>{" "}
              манифеста
            </p>
            {rate !== null ? (
              <>
                <div
                  aria-hidden
                  className="bg-foreground/15 mt-1.5 h-2 overflow-hidden rounded-full"
                  role="img"
                  aria-label={`Доля принятых среди решённых: ${Math.round(rate * 100)}%`}
                >
                  <div
                    className="bg-success h-full rounded-full"
                    style={{ width: `${Math.round(rate * 100)}%` }}
                  />
                </div>
                <p
                  className={cn(
                    "mt-1 font-mono text-xs",
                    rate >= 0.5 ? "text-success" : "text-warning",
                  )}
                  title="доля = принятые / решённые; в total входят и нерешённые записи"
                >
                  {Math.round(rate * 100)}% решённых
                </p>
              </>
            ) : null}
            {total < SMALL_SAMPLE ? (
              <p className="text-muted-foreground mt-1 text-[11px] leading-snug">
                Метрика осмысленна от ~{SMALL_SAMPLE} решений — пока это просто история решений.
              </p>
            ) : null}
          </>
        )}
      </section>

      {/* решения этой сессии — история каналов (решение по аудиту: C7 версий не несёт) */}
      <section aria-label="Решения этой сессии" className="rounded-xl border p-2">
        <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">
          Решения этой сессии
        </h3>
        {local.length === 0 ? (
          <p className="text-muted-foreground mt-1 text-xs leading-snug">
            В этой сессии версии ещё не решались — работай в Channel Rack, ленты заполнятся
            здесь.
          </p>
        ) : (
          <ul className="mt-1.5 flex flex-col gap-1.5">
            {local.map(({ part, versions }) => (
              <PartRibbon key={part} part={part} versions={versions} />
            ))}
          </ul>
        )}
        <p className="text-muted-foreground mt-1.5 text-[10px] leading-snug">
          история этой сессии; манифест шире — решения прошлых запусков видны только цифрой
          выше
        </p>
      </section>

      <Privacy onCopy={copySummary} />
    </div>
  );
}

/** Лента версий канала (спека §2): точка на версию, последняя выделена. */
function PartRibbon({ part, versions }: { part: PartId; versions: ChannelVersion[] }) {
  const accepted = versions.filter((v) => v.decision === "accepted").length;
  const decided = versions.filter((v) => v.decision !== undefined).length;
  return (
    <li className="flex items-center gap-2 text-xs">
      <span
        aria-hidden
        className="size-2 shrink-0 rounded-full"
        style={{ background: PARTS[part].color }}
      />
      <span className="text-card-foreground shrink-0">{PARTS[part].label}</span>
      <span className="flex min-w-0 flex-1 items-center gap-1">
        {versions.map((version, index) => {
          const n = version.suggestion.version;
          const decision = version.decision;
          const prev = index > 0 ? versions[index - 1].suggestion.params : undefined;
          const diff = versionDiff(part, prev, version.suggestion.params);
          const state =
            decision === "accepted"
              ? "принято"
              : decision === "rejected"
                ? "отклонено"
                : version.auditioned
                  ? "прослушано, не решено"
                  : "не решено";
          return (
            <span
              aria-label={`v${n}: ${state}${diff ? ` (${diff})` : ""}`}
              className={cn(
                "flex size-3.5 shrink-0 items-center justify-center rounded-full border text-[8px] leading-none",
                decision === "accepted"
                  ? "border-success/60 bg-success/30 text-success"
                  : decision === "rejected"
                    ? "border-destructive/50 bg-destructive/20 text-destructive"
                    : "border-border text-muted-foreground",
                index === versions.length - 1 && "ring-foreground/40 ring-1 ring-offset-1 ring-offset-card",
              )}
              key={n}
              role="img"
              title={`v${n} — ${state}${diff ? `\n${diff}` : ""}`}
            >
              {decision === "accepted" ? "✓" : decision === "rejected" ? "✕" : ""}
            </span>
          );
        })}
      </span>
      <span className="text-muted-foreground ml-auto shrink-0 font-mono text-[11px]" title="принято / решено в этой сессии">
        {accepted}/{decided}
      </span>
    </li>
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
      <p
        className="text-muted-foreground leading-snug"
        title="manifest.json лежит в staging/ workspace. Удалишь файл — статистика начнётся с нуля."
      >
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
