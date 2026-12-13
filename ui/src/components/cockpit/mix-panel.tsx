/**
 * S · AI Mix Assistant (спека ui-mix-assistant-v0), вкладка [Микс]:
 * «ИИ не рисует фейдеров» — панель показывает сводку микса из snapshot
 * (read-only) и карточки-предложения; ручки остаются в SoundCraft,
 * применяется ровно одно действие по кнопке, откат — обратной командой.
 *
 * Состояния: no-engine / empty / analyzing / normal (+no-suggestions) / error.
 * Предложения волатильны: [▲ переанализ] — единственный источник обновления.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowRight, Lock, Play, RefreshCw, Undo2 } from "lucide-react";
import type { MixProposal } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { PARTS } from "@/lib/parts";
import { fmt, signed } from "@/lib/format";
import { useDelayed } from "@/lib/use-delayed";
import { VOLATILE } from "@/lib/launch";
import { resolveDropPath, useFileDrop, type DroppedFile } from "@/lib/use-file-drop";
import { acceptedTrackIndex } from "@/lib/playlist";
import { Button } from "@/components/ui/button";
import { Confidence } from "@/components/cockpit/confidence";
import { PanelSkeleton } from "@/components/cockpit/panel-skeleton";
import { ReferenceLine } from "@/components/cockpit/reference-line";
import { cn } from "@/lib/utils";

const AUDIO_FILE = /\.(wav|flac|aiff?|aif|mp3|ogg)$/i;
/** [▲ Переанализ] после рестарта без bounce: оба источника пути пусты, пока не сделан рендер. */
const RESTORED_ANALYZE_HINT =
  "Нужен bounce: «Bounce и проверить» в Self-Check — или перетащи WAV сюда";
/** Подписи типов карточек — словарь §2 спеки (mute_check — v0.4, по сессии). */
const KIND_LABEL: Record<MixProposal["kind"], string> = {
  gain_balance: "громкость",
  pan_split: "пан",
  master_target: "до цели",
  phase_check: "фаза",
  mute_check: "mute/solo",
};

const hhmm = (ts: number) =>
  new Date(ts).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });

/**
 * pan на проводе — форма inspect: моно-дорожка шлёт массив [значение],
 * стерео — [L, R]; скаляр и null тоже возможны. Стерео отображается как
 * «стерео» — pan[0] стереопары читался бы как «L 1.0» (golden [-1, 1]).
 */
function panValue(pan: number | number[] | null): number | null | "stereo" {
  if (pan === null) return null;
  if (Array.isArray(pan)) return pan.length > 1 ? "stereo" : (pan[0] ?? null);
  return pan;
}

export function MixPanel() {
  const {
    hostStatus,
    mixSnapshot,
    mixSuggestions,
    mixAnalyzing,
    mixError,
    dismissMixError,
    mixRetry,
    mixApplied,
    abMuted,
    refreshMixSnapshot,
    mixSuggest,
    applySuggestion,
    revertSuggestion,
    toggleAb,
    selfCheckPath,
    lastExport,
    requestCheckTab,
    pushToast,
    channels,
    launch,
  } = useCockpit();
  const zoneRef = useRef<HTMLElement>(null);

  // другой bounce-файл из дропа — анализ с ним
  const onDrop = useCallback(
    (file: DroppedFile) => {
      const path = resolveDropPath(file);
      const name = file.name ?? path?.split("/").pop();
      if (!path) return;
      if (name && !AUDIO_FILE.test(name)) {
        pushToast({ text: `«${name}» — не аудио: жду файл рендера микса (WAV)` });
        return;
      }
      void mixSuggest(path);
    },
    [mixSuggest, pushToast],
  );
  const { dragOver, html5 } = useFileDrop(zoneRef, onDrop);

  // pull при открытии вкладки (спека §3); после apply/revert store переспрашивает сам
  useEffect(() => {
    void refreshMixSnapshot();
  }, [refreshMixSnapshot]);

  const busy = mixAnalyzing;
  const pulsing = useDelayed(busy);
  const engineUp = hostStatus === "up";
  // revert_mix не входит в контракт v0.3 (v1): кнопка выключена во всех средах,
  // клик по ней не должен обещать откат; при появлении команды — true
  const canRevert = false;
  /** Путь для [▲ переанализ]: проверенный Self-Check файл или последний экспорт. */
  const bouncePath = selfCheckPath ?? lastExport?.path ?? null;
  const summary = mixSuggestions?.summary ?? null;
  const cards = mixSuggestions?.suggestions ?? [];
  // [✕ Отклонить] — локальное решение, в manifest не пишется (вопрос §8 — за Lead'ом)
  const [dismissed, setDismissed] = useState<Record<string, true>>({});
  const visibleCards = cards.filter((c) => !dismissed[c.id]);
  const dismissedCards = cards.filter((c) => dismissed[c.id]);
  // палитра точек сводки: имя дорожки → канал принятой партии
  const palette = useMemo(() => acceptedTrackIndex(channels), [channels]);
  const snapshotUp = mixSnapshot?.engine === "up";
  // после рестарта предложений нет, и это не «ещё не спрашивали»: сводка на
  // месте, карточки волатильны — панель говорит об этом прямо (ui-v04 §1.4)
  const restored = launch === "resumed";

  const analyze = () => {
    if (!bouncePath) {
      pushToast({ text: "Сначала сделай bounce: экспорт в Self-Check или проверь файл перетаскиванием" });
      return;
    }
    void mixSuggest(bouncePath);
  };

  const metricLine = (card: MixProposal) => {
    const parts: string[] = [];
    // ядро шлёт явные null для отсутствующих значений — != null ловит и null,
    // и undefined (мок), но НЕ нулевую дельту 0
    if (card.metrics.lufs_delta != null) parts.push(`LUFS Δ ${signed(card.metrics.lufs_delta, 1)}`);
    if (card.metrics.band_delta != null) parts.push(`Δ mid ${signed(card.metrics.band_delta, 1)} дБ`);
    return parts.join(" · ");
  };

  if (!engineUp || (mixSnapshot !== null && !snapshotUp)) {
    return (
      <Centered>
        <p className="text-card-foreground text-sm">
          Микс живёт в DAW-движке — подключи SoundCraft (точка движка в шапке).
        </p>
        <p className="text-muted-foreground text-xs">Остальные вкладки работают и без него.</p>
      </Centered>
    );
  }
  if (busy) {
    return (
      <div className={cn("flex min-h-0 flex-1 flex-col", pulsing && "animate-pulse motion-reduce:animate-none")}>
        <PanelSkeleton label="Слушаю микс" rows={["bounce → анализ", "сверка с snapshot"]} />
      </div>
    );
  }
  if (mixError) {
    return (
      <div className="border-destructive/40 rounded-lg border p-2 text-xs" role="alert">
        <p className="text-card-foreground mb-0.5 font-medium">Анализ не удался</p>
        <p className="text-destructive break-words">{mixError}</p>
        <div className="mt-1.5 flex flex-wrap gap-1.5">
          {mixRetry ? (
            <Button onClick={() => void mixRetry.run()} size="xs" variant="outline">
              {mixRetry.label}
            </Button>
          ) : null}
          <Button onClick={dismissMixError} size="xs" variant="ghost">
            убрать
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
        {/* Эталон — строкой, пока X-Ray в окне нет: после рестарта его видно только отсюда */}
        <ReferenceLine lost={restored ? VOLATILE.referenceLost : null} />
        {/* СВОДКА МИКСА — только цифры из snapshot, ручки в SoundCraft */}
        {mixSnapshot && mixSnapshot.tracks.length > 0 ? (
          <section aria-label="Сводка микса" className="rounded-xl border p-2">
            <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">
              Сводка микса
            </h3>
            <ul className="mt-1 flex flex-col gap-1">
              {mixSnapshot.tracks.map((track) => {
                const part = palette.get(track.name);
                const pan = panValue(track.pan);
                return (
                  <li
                    className={cn(
                      "flex items-center gap-2 font-mono text-[11px]",
                      track.mute && "text-muted-foreground line-through",
                    )}
                    key={track.id}
                  >
                    <span
                      aria-hidden
                      className="size-2 shrink-0 rounded-full"
                      style={{ background: part ? PARTS[part].color : undefined }}
                    />
                    <span className="text-card-foreground min-w-0 flex-1 truncate">{track.name}</span>
                    <span className="text-muted-foreground shrink-0">
                      {track.volume_db !== null ? `${signed(track.volume_db, 1)} дБ` : "— дБ"} ·{" "}
                      {pan === "stereo"
                        ? "стерео"
                        : pan === null || pan === 0
                          ? "центр"
                          : `${pan < 0 ? "L" : "R"} ${Math.abs(pan)}`}
                    </span>
                  </li>
                );
              })}
              <li className="text-muted-foreground flex items-center gap-2 font-mono text-[11px]">
                <span aria-hidden className="bg-foreground/40 size-2 shrink-0 rounded-full" />
                <span className="text-card-foreground min-w-0 flex-1 truncate">Master bounce</span>
                <span className="shrink-0">
                  {summary
                    ? `${fmt(summary.bounce_lufs)} LUFS`
                    : lastExport
                      ? `${fmt(lastExport.lufs)} LUFS`
                      : "bounce —"}
                </span>
              </li>
            </ul>
            <p className="text-muted-foreground mt-1.5 flex items-center justify-between gap-2 text-[10px]">
              <span>Только цифры из snapshot — ручки крути в SoundCraft</span>
              {abMuted.length > 0 ? (
                <span className="text-warning shrink-0" title="A/B: заглушенные карточкой треки">
                  A/B: {abMuted.length}
                </span>
              ) : null}
            </p>
          </section>
        ) : null}

        {mixSuggestions === null ? (
          // empty: предложений ещё не запрашивали — или они не пережили рестарт
          <Centered data-mix={restored ? "volatile" : "empty"}>
            <p className="text-card-foreground text-sm leading-snug">
              {restored
                ? VOLATILE.mix
                : "Пришли bounce — ИИ измерит баланс и предложит 2–3 конкретных движения ручек. Ручки останутся в SoundCraft: применяем только по кнопке."}
            </p>
            {restored ? (
              <span className="inline-flex" title={bouncePath ? "bounce → анализ → сверка с snapshot" : RESTORED_ANALYZE_HINT}>
                <Button aria-label="Переанализировать микс" disabled={!bouncePath} onClick={analyze} size="sm" variant="outline">
                  <RefreshCw />
                  ▲ Переанализ
                </Button>
              </span>
            ) : (
              <span
                className="inline-flex"
                title={selfCheckPath ? undefined : "Self-Check ещё не проверял файл рендера"}
              >
                <Button disabled={!selfCheckPath} onClick={() => void mixSuggest(selfCheckPath!)} size="sm">
                  Взять bounce из Self-Check
                  <ArrowRight />
                </Button>
              </span>
            )}
            <p className="text-muted-foreground text-xs">или перетащи WAV сюда</p>
          </Centered>
        ) : visibleCards.length === 0 && mixApplied.length === 0 ? (
          // no-suggestions: честный положительный ответ + путь перепроверки
          <Centered>
            <p className="text-card-foreground text-sm">Заметных перекосов не нашёл — баланс близок к лупу.</p>
            <p className="text-muted-foreground text-xs">Можно переанализировать после изменений микса.</p>
            <Button
              aria-label="Переанализировать микс"
              disabled={!bouncePath}
              onClick={analyze}
              size="sm"
              title={bouncePath ? "bounce → анализ → сверка с snapshot" : "Нет файла bounce — экспортируй в Self-Check"}
              variant="outline"
            >
              <RefreshCw />
              Переанализировать
            </Button>
          </Centered>
        ) : (
          <section aria-label="Предложения микса" className="flex flex-col gap-1.5">
            <header className="flex items-center justify-between gap-2">
              <h3 className="text-card-foreground text-xs font-semibold">
                Предложения ({visibleCards.length}) — ИИ измерил, ты решаешь
              </h3>
              <Button
                aria-label="Переанализировать микс"
                disabled={!bouncePath}
                onClick={analyze}
                size="icon-xs"
                title={bouncePath ? "Переанализ: bounce → анализ → сверка с snapshot" : "Нет файла bounce — экспортируй в Self-Check"}
                variant="ghost"
              >
                <RefreshCw />
              </Button>
            </header>
            <p className="text-muted-foreground text-[10px]">
              каждое применение — одно действие, откатывается кнопкой
            </p>
            {visibleCards.map((card) => (
              <SuggestionCard
                abOn={abMuted.includes(card.target.track_id)}
                card={card}
                key={card.id}
                metricLine={metricLine(card)}
                onApply={() => void applySuggestion(card)}
                onCheckTab={() => requestCheckTab("spotify")}
                onDismiss={() => setDismissed((map) => ({ ...map, [card.id]: true }))}
                onToggleAb={() => void toggleAb(card)}
              />
            ))}
            {dismissedCards.map((card) => (
              <p
                className="text-muted-foreground flex items-center gap-2 text-[11px]"
                key={`dismissed-${card.id}`}
              >
                отклонено: {card.target.track_name} {card.delta_display}
                <button
                  className="text-primary underline"
                  onClick={() => setDismissed((map) => { const { [card.id]: _, ...rest } = map; return rest; })}
                  type="button"
                >
                  вернуть
                </button>
              </p>
            ))}
          </section>
        )}

        {mixApplied.length > 0 ? (
          <section aria-label="Применено в этой сессии" className="rounded-xl border p-2">
            <h3 className="text-muted-foreground text-[10px] tracking-wider uppercase">
              Применено в этой сессии ({mixApplied.length})
            </h3>
            <ul className="mt-1 flex flex-col gap-1">
              {mixApplied.map(({ card, at }) => (
                <li className="flex items-center gap-2 text-[11px]" key={card.id}>
                  <span aria-hidden className="text-success">
                    ✓
                  </span>
                  <span className="text-card-foreground min-w-0 flex-1 truncate font-mono">
                    {card.target.track_name} {card.delta_display}
                  </span>
                  <span className="text-muted-foreground shrink-0 font-mono">{hhmm(at)}</span>
                  <span
                    className="inline-flex"
                    title={
                      canRevert
                        ? "Обратная команда из сохранённого значения — не движковый undo"
                        : "Появится с revert_mix (v1)"
                    }
                  >
                    <Button
                      disabled={!canRevert}
                      onClick={() => void revertSuggestion(card.id, `${card.target.track_name} ${card.delta_display}`)}
                      size="xs"
                      variant="outline"
                    >
                      <Undo2 />
                      Откатить
                    </Button>
                  </span>
                </li>
              ))}
            </ul>
            <p className="text-muted-foreground mt-1.5 text-[10px] leading-snug">
              применения видны в сводке и SoundCraft · откат появится с revert_mix (v1)
            </p>
          </section>
        ) : null}
      </div>

      <section
        {...html5}
        aria-label="Зона перетаскивания bounce для анализа микса"
        className={cn(
          "mt-2 shrink-0 rounded-lg border border-dashed p-2 text-center text-[11px] transition-colors",
          dragOver ? "border-primary bg-primary/10" : "text-muted-foreground border-border",
        )}
        ref={zoneRef}
        title="Файл рендера микса (WAV) — анализ сравнит его с лупом и snapshot"
      >
        Перетащи bounce-WAV — ИИ измерит баланс
      </section>
      <p className="text-muted-foreground flex shrink-0 items-start gap-1 text-[10px]">
        <Lock aria-hidden className="mt-px size-3 shrink-0" />
        <span>Анализ локальный: bounce, snapshot и метрики не покидают машину.</span>
      </p>
    </div>
  );
}

function Centered({ children, ...rest }: { children: ReactNode } & Record<`data-${string}`, string | undefined>) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-4 text-center" {...rest}>
      {children}
    </div>
  );
}

/** Карточка-предложение: словарь §2, жесты §4. Применение — оптимистичный статус. */
function SuggestionCard({
  card,
  metricLine,
  onApply,
  onDismiss,
  onToggleAb,
  onCheckTab,
  abOn,
}: {
  card: MixProposal;
  metricLine: string;
  onApply: () => void;
  onDismiss: () => void;
  onToggleAb: () => void;
  onCheckTab: () => void;
  abOn: boolean;
}) {
  const [applying, setApplying] = useState(false);
  const apply = () => {
    setApplying(true);
    onApply();
    // «применяю…» — до завершения команды карточка уйдёт из списка сама
    window.setTimeout(() => setApplying(false), 1500);
  };
  return (
    <article
      className={cn(
        "rounded-xl border p-2",
        card.kind === "phase_check" || card.kind === "mute_check"
          ? "border-warning/50"
          : "border-border",
      )}
    >
      <header className="flex items-baseline gap-2">
        <span className="text-muted-foreground text-[10px] tracking-wider uppercase">
          {KIND_LABEL[card.kind]}
        </span>
        <span className="text-card-foreground min-w-0 flex-1 truncate text-xs font-semibold">
          {card.target.track_name}: {card.delta_display}
        </span>
      </header>
      <p className="text-muted-foreground mt-1 text-[11px] leading-snug">{card.rationale}</p>
      <div className="mt-1.5 flex items-center gap-2">
        <Confidence className="shrink-0" value={card.confidence} />
        {metricLine ? (
          <span className="text-muted-foreground min-w-0 truncate font-mono text-[10px]" title={metricLine}>
            {metricLine}
          </span>
        ) : null}
      </div>
      <footer className="mt-1.5 flex items-center gap-1">
        {card.kind === "master_target" ? (
          <Button onClick={onCheckTab} size="xs" variant="outline">
            Экспорт с target −14
            <ArrowRight />
          </Button>
        ) : card.kind === "phase_check" ? (
          <span className="text-muted-foreground text-[10px]">
            диагностика: проверь фазу трека в SoundCraft
          </span>
        ) : card.kind === "mute_check" ? (
          <span className="text-muted-foreground text-[10px]">
            диагностика: проверь mute и solo трека в SoundCraft
          </span>
        ) : (
          <>
            <span
              className="inline-flex"
              title={abOn ? "Вернуть трек в микс" : "A/B: заглушить трек и сравнить"}
            >
              <Button
                aria-label={abOn ? "Вернуть трек в микс" : "A/B: заглушить трек"}
                aria-pressed={abOn}
                onClick={onToggleAb}
                size="icon-xs"
                variant={abOn ? "secondary" : "outline"}
              >
                <Play />
              </Button>
            </span>
            <span className="inline-flex" title="Применить — одно mix_*-действие движка">
              <Button disabled={applying} onClick={apply} size="xs">
                {applying ? "применяю…" : "Применить"}
              </Button>
            </span>
            <span className="inline-flex" title="Решение локальное — в manifest не пишется">
              <Button onClick={onDismiss} size="xs" variant="ghost">
                Отклонить
              </Button>
            </span>
          </>
        )}
      </footer>
    </article>
  );
}
