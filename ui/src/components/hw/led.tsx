/**
 * LED-лампа (дизайн-язык §2.1, §3): круглая линза с бликом. Свет — это
 * состояние: ровное свечение у факта (движок поднят, ошибка), дыхание —
 * только у живого ожидания (pending, waking). Цвет никогда не бывает
 * единственным носителем смысла: рядом слово, для скринридера — label.
 */
import { cn } from "@/lib/utils";

const LENS = {
  off: "bg-led-off",
  ok: "bg-led-ok",
  warn: "bg-led-warn",
  error: "bg-led-error",
  /** оранжевый — активность ИИ, «голос системы» */
  signal: "bg-signal",
} as const;

export type LedTone = keyof typeof LENS;

export function Led({
  tone = "off",
  breathe = false,
  size = 8,
  label,
  className,
}: {
  tone?: LedTone;
  /** Дыхание — только живому ожиданию, не декорация. */
  breathe?: boolean;
  size?: number;
  /** Имя лампы для скринридера; без него лампа декоративна и скрыта. */
  label?: string;
  className?: string;
}) {
  return (
    <span
      aria-hidden={label ? undefined : true}
      aria-label={label}
      className={cn(
        "relative shrink-0 rounded-full",
        LENS[tone],
        breathe && "animate-hw-breathe motion-reduce:animate-none",
        className,
      )}
      data-slot="led"
      data-tone={tone}
      role={label ? "img" : undefined}
      style={{ height: size, width: size }}
    >
      {tone === "off" ? null : (
        <span
          aria-hidden
          className="absolute top-[12%] left-[19%] h-[2px] w-[38%] rounded-full bg-[rgba(255,255,255,0.55)]"
        />
      )}
    </span>
  );
}
