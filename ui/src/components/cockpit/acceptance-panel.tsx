/**
 * S · Acceptance Rate (спека ui-acceptance-rate-v0), вкладка [Статистика]:
 * доля оставленных партий (метрика PRD §4). Два источника, оба показаны
 * честно (аудит v0.3 R3: total манифеста включает нерешённые записи, rate
 * = принятые/решённые — смешивать знаменатели нельзя):
 * - сводка манифеста — get_acceptance_stats (C7): факты ядра, без фраз
 *   «оставляешь X из total», которые врут при нерешённых записях;
 * - решения этой сессии — история каналов в store: лента решений с
 *   params-диффом (спека §2), с пометкой, что манифест шире.
 * Нет loading-состояния (принцип §0.3); ленты версий из manifest и режимы
 * появятся с обогащением C7 — сейчас панель их не рисует (принцип §0.4).
 * Приватность — суть фичи и часть интерфейса (§0.1).
 *
 * Счётная панель (дизайн-язык §3): числа — mono, rate-полоса — сегментный
 * ряд, ленты версий — ряд мини-LED (принято — зелёная, отклонено — красная,
 * не решено — серая) с mono-версией в подсказке; строка приватности —
 * гравировка «LOCAL · NO CLOUD».
 */
import { useEffect } from "react";
import { Copy, Lock } from "lucide-react";
import { useCockpit } from "@/store/cockpit";
import type { ChannelVersion } from "@/store/channels";
import { PARTS, PART_ORDER, versionDiff } from "@/lib/parts";
import { hasDrumFill, rhythmicPositions, voiceMotion } from "@/lib/proxies";
import { plural, pluralWord } from "@/lib/format";
import type { Note, PartId } from "@/types/contract";
import { Button } from "@/components/ui/button";
import { Caps } from "@/components/hw/caps";
import { Empty } from "@/components/hw/empty";
import { Led } from "@/components/hw/led";
import { SegmentRow } from "@/components/hw/segments";
import { cn } from "@/lib/utils";

/** Порог честности малых выборок (спека §0.2). */
const SMALL_SAMPLE = 10;

/** Модуль счётной панели: лицо на корпусе, граница — шов; поля — как до пересадки, панель не разжимается. */
const PLATE = "bg-raised rounded border border-ink px-3 py-2";

/** Заголовок модуля — гравировка в прежнюю строку 15 px. */
function Head({ children }: { children: string }) {
  return <Caps className="leading-[15px]">{children}</Caps>;
}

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
      <div className="border-error/60 text-error bg-raised rounded border p-3 text-xs" role="alert">
        <p className="mb-0.5 font-medium">Статистика недоступна</p>
        <p className="break-words">{acceptanceError}</p>
        <p className="text-ink-soft mt-1 text-[11px]">Остальные панели работают.</p>
        <Button className="mt-1.5" onClick={() => void refreshAcceptanceStats()} size="xs" variant="outline">
          Повторить
        </Button>
      </div>
    );
  }
  if (!acceptanceStats) {
    // данных ещё не запрашивали — один кадр до ответа ядра, без спиннера (§0.3)
    return (
      <div className="flex flex-1 items-center justify-center p-4 text-center">
        <Empty hint="manifest.json в папке проекта">Считаю решения…</Empty>
      </div>
    );
  }
  // файл манифеста есть, но не читается — это error-состояние (спека §3),
  // не empty: «битая история» и «истории нет» — разные вещи для пользователя
  if (acceptanceStats.manifest_ok === false) {
    return (
      <div className="border-error/60 text-error bg-raised rounded border p-3 text-xs" role="alert">
        <p className="text-ink mb-0.5 font-medium">Статистика недоступна: manifest.json повреждён</p>
        <p className="text-ink-soft mt-1 text-[11px] leading-snug">
          Файл: <span className="text-ink font-mono">staging/manifest.json</span> в папке проекта.
          Проверь его или удали staging/ — статистика начнётся заново. Остальные панели
          работают.
        </p>
        <Button className="mt-1.5" onClick={() => void refreshAcceptanceStats()} size="xs" variant="outline">
          Повторить
        </Button>
      </div>
    );
  }
  const { total, accepted, rate } = acceptanceStats;

  // «эта сессия» = решения этого окна: версии, восстановленные из manifest
  // после рестарта (restored), здесь не считаются — вчерашние решения видны
  // цифрой манифеста выше
  const local = PART_ORDER.map((part: PartId) => ({
    part,
    versions: channels[part].versions.filter((v) => !v.restored),
  })).filter((row) => row.versions.length > 0);
  const localDecided = local.reduce(
    (sum, row) => sum + row.versions.filter((v) => v.decision !== undefined).length,
    0,
  );
  const localAccepted = local.reduce(
    (sum, row) => sum + row.versions.filter((v) => v.decision === "accepted").length,
    0,
  );
  const localRate = localDecided > 0 ? Math.round((localAccepted / localDecided) * 100) : 0;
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
        () => pushToast({ tone: "ok", text: "Сводка скопирована в буфер — значения, без params" }),
        () => pushToast({ text: "Буфер обмена недоступен — скопируй вручную из инспектора" }),
      );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto">
      {/* общая фраза спеки §2 — по решениям этой сессии (знаменатель честный:
          решённые; манифест ниже — факты ядра, total включает нерешённые) */}
      {localDecided > 0 ? (
        <section aria-label="Acceptance Rate" className={PLATE}>
          <p className="text-ink text-sm leading-snug">
            Ты оставляешь{" "}
            <span className="text-ok font-semibold">
              {localAccepted} из {localDecided}
            </span>{" "}
            {pluralWord(localDecided, "предложение", "предложения", "предложений")} ИИ
            <span className="text-ink-soft text-[11px]"> (эта сессия)</span>
          </p>
          <SegmentRow
            className="mt-2 h-2"
            color={localAccepted / localDecided >= 0.5 ? "bg-ok" : "bg-warn"}
            label={`Доля принятых: ${localRate}%`}
            value={localAccepted / localDecided}
          />
          <p
            className={cn(
              "text-ink mt-1.5 font-mono text-[13px] leading-4",
              localAccepted / localDecided >= 0.5 ? "text-ok" : "text-warn",
            )}
          >
            {localRate}%
          </p>
          {localDecided < SMALL_SAMPLE ? (
            <p className="text-ink-soft mt-1 text-[11px] leading-snug">
              Метрика осмысленна от ~{SMALL_SAMPLE} решений — пока это просто история решений.
            </p>
          ) : null}
        </section>
      ) : null}

      {/* сводка манифеста — факты ядра (аудит: total включает нерешённые) */}
      <section aria-label="Сводка манифеста" className={PLATE}>
        <Head>Манифест проекта</Head>
        {total === 0 ? (
          <p className="text-ink-soft mt-1 text-xs leading-snug">
            Записей нет — решения появятся после первых решений в Channel Rack.
          </p>
        ) : (
          <p className="text-ink mt-1 text-sm leading-snug">
            Принято{" "}
            <span className="text-ok font-semibold">
              {accepted} из {plural(total, "записи", "записей", "записей")}
            </span>{" "}
            манифеста
            {rate !== null ? (
              <span className="text-ink-soft font-mono text-[11px]">
                {" "}
                · {Math.round(rate * 100)}% решённых
              </span>
            ) : null}
          </p>
        )}
      </section>

      {/* решения этой сессии — история каналов (решение по аудиту: C7 версий не несёт) */}
      <section aria-label="Решения этой сессии" className={PLATE}>
        <Head>По каналам · эта сессия</Head>
        {local.length === 0 ? (
          <p className="text-ink-soft mt-1 text-xs leading-snug">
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
        <p className="text-ink-soft mt-1.5 text-[10px] leading-snug">
          история этой сессии; манифест шире — решения прошлых запусков видны только цифрой
          выше
        </p>
      </section>

      {/* режимы (спека §2): v0 каждое решение инициирует UI — только ручной */}
      {localDecided > 0 ? (
        <section aria-label="Режимы" className={cn(PLATE, "text-xs")}>
          <Head>Режимы</Head>
          <p className="text-ink mt-1 font-mono">
            ручной: <span className="text-ok">{localDecided}</span>
          </p>
          <p className="text-ink-soft mt-0.5 text-[11px] leading-snug" title="внешние решения ядра не видит и атрибутировать не может — не притворяемся (спека §4)">
            решения в кокпите всегда ручные; режимы agent/autopilot появятся, когда команды
            пойдут через ядро
          </p>
        </section>
      ) : null}

      {/* факты генерации (прокси PRD §4) — по последней версии канала этой сессии */}
      {local.length > 0 ? (
        <section aria-label="Факты генерации" className={cn(PLATE, "text-xs")}>
          <Head>Факты генерации · последняя версия</Head>
          <ul className="mt-1 flex flex-col gap-1">
            {local.map(({ part, versions }) => {
              const fact = generationFact(part, versions.at(-1)!.suggestion);
              return fact ? (
                <li className="text-ink flex items-center gap-2" key={part}>
                  <span aria-hidden className={cn("h-3 w-[3px] shrink-0", PARTS[part].stripe)} />
                  <span className="truncate" title={`${PARTS[part].label}: ${fact}`}>
                    {fact}
                  </span>
                </li>
              ) : null;
            })}
          </ul>
          <p className="text-ink-soft mt-1 text-[10px] leading-snug">
            посчитано по нотам последней версии канала; полный манифест — с обогащением C7 у
            ядра
          </p>
        </section>
      ) : null}

      <Privacy onCopy={copySummary} />
    </div>
  );
}

/**
 * Факт канала одной строкой — словарь спеки §2; null — ноты версии не
 * позволяют (пустая партия).
 */
function generationFact(
  part: PartId,
  suggestion: { notes: Note[]; params: Record<string, unknown> },
): string | null {
  const notes = suggestion.notes;
  if (notes.length === 0) return null;
  if (part === "chords") {
    const motion = voiceMotion(notes);
    const voicing = suggestion.params.voicing ?? "voiceled";
    return motion !== null ? `движение голосов ≤ ${motion} п/т (${voicing})` : null;
  }
  if (part === "bass") {
    const positions = rhythmicPositions(notes);
    const style = suggestion.params.style ?? "basic";
    return `${positions} ${pluralWord(positions, "ритмическая позиция", "ритмические позиции", "ритмических позиций")} (${style})`;
  }
  return hasDrumFill(notes)
    ? "филл шестнадцатыми в такте (variation)"
    : "ровная сетка без филла (basic)";
}

/** Лента версий канала (спека §2): мини-LED на версию, последняя — в рамке. */
function PartRibbon({ part, versions }: { part: PartId; versions: ChannelVersion[] }) {
  const accepted = versions.filter((v) => v.decision === "accepted").length;
  const decided = versions.filter((v) => v.decision !== undefined).length;
  return (
    <li className="text-ink flex items-center gap-2 text-xs">
      <span aria-hidden className={cn("h-3 w-[3px] shrink-0", PARTS[part].stripe)} />
      <span className="shrink-0">{PARTS[part].label}</span>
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
          // не решено и не прослушано — лампы нет: пустое гнездо
          const lamp =
            decision === "accepted" ? "ok" : decision === "rejected" ? "error" : version.auditioned ? "off" : null;
          return (
            <span
              aria-label={`v${n}: ${state}${diff ? ` (${diff})` : ""}`}
              className={cn(
                "flex size-2.5 shrink-0 items-center justify-center rounded-[1px] border",
                index === versions.length - 1 ? "border-ink" : "border-ink-faint",
              )}
              key={n}
              role="img"
              title={`v${n} — ${state}${diff ? `\n${diff}` : ""}`}
            >
              {lamp ? <Led size={6} tone={lamp} /> : null}
            </span>
          );
        })}
      </span>
      <span className="text-ink-soft ml-auto shrink-0 font-mono text-[11px]" title="принято / решено в этой сессии">
        {accepted}/{decided}
      </span>
    </li>
  );
}

/**
 * Строка приватности — суть фичи (спека §0.1, тексты §6): caps-гравировка
 * «LOCAL · NO CLOUD» (дизайн-язык, строка «Статистика») и под ней фраза §6
 * дословно — всегда видна внизу панели.
 */
function Privacy({ onCopy }: { onCopy?: () => void }) {
  return (
    <section
      aria-label="Приватность"
      className="mt-auto shrink-0 rounded border border-dashed border-ink p-2.5 text-[11px]"
    >
      <Caps className="flex items-center gap-1.5 leading-[15px]">
        <Lock aria-hidden className="size-3 shrink-0" />
        local · no cloud
      </Caps>
      <p
        className="text-ink-soft mt-0.5 leading-snug"
        title="manifest.json лежит в staging/ workspace. Удалишь файл — статистика начнётся с нуля."
      >
        Всё локально: считается из manifest.json в папке твоего проекта. Без облака, без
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
