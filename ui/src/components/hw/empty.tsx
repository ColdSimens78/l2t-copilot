/**
 * Пустое состояние (дизайн-язык §3): гравированная caps-строка и одна строка-
 * совет курсивом PT Serif — «интонация мастера на табличке», скупо (у Instrument
 * Serif нет кириллицы — он остался на шильде).
 * Подсказка моно — как действовать. Гравировка уже есть на корпусе (лоток) —
 * caps не повторяют её.
 */
import type { ReactNode } from "react";
import { Caps } from "@/components/hw/caps";
import { cn } from "@/lib/utils";

export function Empty({
  caps = "no data",
  children,
  hint,
  className,
}: {
  /** Гравировка над советом; null — когда её несёт корпус (лоток, модуль). */
  caps?: string | null;
  /** Строка-совет курсивом. */
  children: ReactNode;
  /** Как действовать — моно. */
  hint?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col items-center gap-2.5 text-center", className)}>
      {caps ? <Caps>{caps}</Caps> : null}
      <p className="font-voice text-[15px] leading-6 text-ink-soft italic">{children}</p>
      {hint ? <p className="text-ink-soft font-mono text-[11px] leading-4">{hint}</p> : null}
    </div>
  );
}
