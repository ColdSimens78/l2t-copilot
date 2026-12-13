/**
 * Дисплей-вставка (дизайн-язык §2.1 display-bg): экран устройства —
 * единственная тёмная зона днём. Внутри семантика меняется на дисплейную:
 * приглушённый текст и статусы (✓/⏱/✗) берутся из дисплейных токенов, чтобы
 * классы text-muted-foreground и text-success оставались читаемыми на тёмном.
 */
import type { HTMLAttributes } from "react";
import { DISPLAY_SEMANTICS } from "@/lib/display-semantics";
import { cn } from "@/lib/utils";


export function Display({
  className,
  children,
  ...props
}: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "bg-display text-display-text rounded-display font-mono text-xs shadow-[var(--display-inset)]",
        className,
      )}
      style={DISPLAY_SEMANTICS}
      {...props}
    >
      {children}
    </div>
  );
}
