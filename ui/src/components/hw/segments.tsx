/**
 * Сегментный ряд (дизайн-язык §3, §5): метр из count сегментов; заполненные —
 * графит, перегруз — оранжевый. Каскад «загорается колонка» сделан самим CSS:
 * у каждого зажжённого сегмента задержка анимации по его номеру, без JS-цикла.
 */
import type { CSSProperties } from "react";
import { cn } from "@/lib/utils";

export function SegmentRow({
  value,
  count = 12,
  hot = false,
  live = false,
  color = "bg-ink",
  label,
  className,
}: {
  /** Доля шкалы, 0…1; вне диапазона обрезается. */
  value: number;
  count?: number;
  /** Последний зажжённый сегмент — перегруз: оранжевый. */
  hot?: boolean;
  /** Живое ожидание без известной доли (чтение файла): зажжённые сегменты дышат. */
  live?: boolean;
  /** Цвет заполнения: графит или палитра канала. */
  color?: string;
  /** Текст метра для скринридера («уверенность 78%»); без него ряд скрыт. */
  label?: string;
  className?: string;
}) {
  const share = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
  const lit = Math.round(share * count);
  return (
    <div
      aria-hidden={label ? undefined : true}
      aria-label={label}
      data-slot="meter"
      className={cn("flex items-stretch gap-0.5", className)}
      role={label ? "img" : undefined}
    >
      {Array.from({ length: count }, (_, at) => {
        const on = at < lit;
        const overload = hot && on && at === lit - 1;
        return (
          <span
            aria-hidden
            className={cn(
              "flex-1 rounded-[1px]",
              on
                ? cn("hw-seg-on", overload ? "bg-signal" : color, live && "hw-seg-live")
                : "border border-ink-faint bg-sunken",
            )}
            key={at}
            style={on ? ({ animationDelay: `${at * 14}ms` } as CSSProperties) : undefined}
          />
        );
      })}
    </div>
  );
}
