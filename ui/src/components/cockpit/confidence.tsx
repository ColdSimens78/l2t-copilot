/**
 * Уверенность (proposal §4.1) — мини-шкала из 10 сегментов и mono-%
 * (дизайн-язык §3). Ниже порога зажжённые сегменты блёклы, рядом — янтарная
 * метка: низкую уверенность объясняют человеку, а не цитируют (урок PoC:
 * рубато-темп, одиночный бас).
 */
import { LOW_CONFIDENCE } from "@/lib/xray";
import { pct } from "@/lib/format";
import { Led } from "@/components/hw/led";
import { SegmentRow } from "@/components/hw/segments";
import { cn } from "@/lib/utils";

export function Confidence({
  value,
  className,
  title,
}: {
  value: number;
  className?: string;
  /** Чем объяснить значение; по умолчанию — «уверенность N%». */
  title?: string;
}) {
  const low = value < LOW_CONFIDENCE;
  const share = pct(value);
  const caption = `${title ?? `уверенность ${share}`}${low ? " — низкая, проверь вручную" : ""}`;
  return (
    <span
      aria-label={caption}
      className={cn(
        "inline-flex items-center gap-1.5 font-mono text-[11px]",
        low ? "text-warn" : "text-ink-soft",
        className,
      )}
      data-low={low || undefined}
      data-slot="confidence"
      role="img"
      title={caption}
    >
      <SegmentRow className="h-1.5 w-[58px]" color={low ? "bg-ink-faint" : "bg-ink"} count={10} value={value} />
      {low ? <Led size={6} tone="warn" /> : null}
      {share}
    </span>
  );
}
