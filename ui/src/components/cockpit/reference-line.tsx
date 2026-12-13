/**
 * Эталон лупа — защита в глубину (ui-v04-spec §2.3, §1.4). Строка появляется
 * там, где эталон нужен, а X-Ray в окне нет: после рестарта ядро помнит
 * только путь (staging/loop_ref.json), и [переанализировать] собирает отчёт
 * заново. Записи нет — показывается `lost`: панель говорит, что эталон не
 * хранится, а не делает вид, что он есть. Пока X-Ray в окне, эталон виден
 * карточкой Source Loop — здесь строка не дублируется.
 */
import type { ReactNode } from "react";
import { basenameOf } from "@/lib/launch";
import { useCockpit } from "@/store/cockpit";
import { cn } from "@/lib/utils";

const REANALYZE_TITLE =
  "X-Ray потерян при перезапуске окна: разобрать луп заново по сохранённому пути";

export function ReferenceLine({
  /** Что показать, когда записи эталона нет; null — строка не появляется. */
  lost,
  className,
}: {
  lost: ReactNode;
  className?: string;
}) {
  const { xray, loopReference, reanalyzeReference, analyzing } = useCockpit();
  if (xray) return null;
  const name = loopReference ? basenameOf(loopReference.loop_path) : null;
  // записи нет и сказать нечего — пустой строки «эталон» не будет
  if (!name && lost === null) return null;
  return (
    <p
      aria-label="Эталон"
      className={cn(
        "text-ink-soft flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] leading-snug",
        className,
      )}
    >
      {name ? (
        <>
          <span data-reference={name}>
            эталон: <span className="text-ink font-mono break-all">{name}</span>
          </span>
          <button
            className="text-ink shrink-0 underline decoration-ink-faint underline-offset-2 hover:decoration-ink disabled:opacity-60"
            disabled={analyzing}
            onClick={() => void reanalyzeReference()}
            title={REANALYZE_TITLE}
            type="button"
          >
            переанализировать
          </button>
        </>
      ) : (
        lost
      )}
    </p>
  );
}
