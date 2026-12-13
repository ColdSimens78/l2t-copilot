/**
 * Полосы частот: спектр лупа (S2) и прирост микса относительно лупа (S6).
 * Чистая проекция данных анализатора — никакого DSP во фронте: спектр — от
 * самой громкой полосы вниз на 40 дБ; прирост — от нуля на ±12 дБ (вправо —
 * громче, влево — тише). Подписи полные — в подсказках, под осью — короткие.
 *
 * Сегментные метры (дизайн-язык §3): спектр — колонки из сегментов, прирост
 * — ряд от центра. Заполненные сегменты — графит; прирост в минус — бледнее:
 * направление читается положением и знаком числа, цвет ничего не оценивает.
 */
import type { BandBar, BandDelta } from "@/lib/xray";
import { deltaLevel, spectrumLevel } from "@/lib/xray";
import { fmt, signed } from "@/lib/format";
import { cn } from "@/lib/utils";

/** Сегментов в колонке спектра. */
const SPECTRUM_SEGMENTS = 8;
/** Сегментов в каждую сторону от нуля: ±12 дБ — край. */
const HALF_SEGMENTS = 8;

const SEGMENT = "flex-1 rounded-[1px]";

export function BandBars({ bars, label }: { bars: BandBar[]; label: string }) {
  return (
    <ul aria-label={label} className="flex h-14 gap-1.5">
      {bars.map((bar) => {
        // самая тихая полоса окна — один сегмент; тишины в окне нет — ни одного
        const lit =
          bar.db === null
            ? 0
            : Math.max(1, Math.round(spectrumLevel(bar.db) * SPECTRUM_SEGMENTS));
        return (
          <li
            className="flex h-full min-w-0 flex-1 flex-col gap-1"
            key={bar.id}
            title={`${bar.label}: ${bar.db === null ? "тишина" : `${fmt(bar.db)} дБ от максимума`}`}
          >
            <span aria-hidden className="flex flex-1 flex-col-reverse gap-px">
              {Array.from({ length: SPECTRUM_SEGMENTS }, (_, at) => (
                <span className={cn(SEGMENT, at < lit ? "bg-ink" : "bg-ink/10")} key={at} />
              ))}
            </span>
            <span className="text-ink-soft truncate text-center font-mono text-[10px] leading-none">
              {bar.short}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

export function BandDeltaBars({ deltas, label }: { deltas: BandDelta[]; label: string }) {
  return (
    <ul aria-label={label} className="flex flex-col gap-1">
      {deltas.map((delta) => (
        <li
          className="flex items-center gap-2"
          key={delta.id}
          title={`${delta.label}: ${
            delta.missing === "absent"
              ? "полосы нет в отчёте"
              : delta.missing === "silence"
                ? "полоса была тишиной или стала"
                : `${signed(delta.db ?? 0)} дБ к лупу`
          }`}
        >
          <span className="text-ink-soft w-8 shrink-0 text-right font-mono text-[10px]">
            {delta.short}
          </span>
          <CenterMeter level={deltaLevel(delta.db)} />
          <span className="text-ink w-13 shrink-0 text-right font-mono text-[11px]">
            {delta.db === null ? "—" : `${signed(delta.db)} дБ`}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Ряд от центра: зажжённые сегменты — от нуля до уровня (±12 дБ = край). */
function CenterMeter({ level }: { level: number }) {
  const lit = Math.round(Math.abs(level) * HALF_SEGMENTS);
  return (
    <span aria-hidden className="relative flex h-2 flex-1 items-stretch gap-0.5">
      {Array.from({ length: HALF_SEGMENTS * 2 }, (_, at) => {
        const left = at < HALF_SEGMENTS;
        const fromCentre = left ? HALF_SEGMENTS - at : at - HALF_SEGMENTS + 1;
        const on = fromCentre <= lit && (level < 0 ? left : !left);
        return (
          <span
            className={cn(
              SEGMENT,
              on ? (left ? "bg-ink/40" : "bg-ink") : "border border-ink-faint bg-sunken",
            )}
            key={at}
          />
        );
      })}
      <span aria-hidden className="absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-ink" />
    </span>
  );
}
