/**
 * Гравировка-капсы (дизайн-язык §2.2): подпись функции на корпусе — caps
 * 10 px, letter-spacing 0.08em, ink-soft. Подписывает данные и управления,
 * никогда не орнаментирует.
 */
import type { HTMLAttributes } from "react";
import { cn } from "@/lib/utils";

export function Caps({ className, ...props }: HTMLAttributes<HTMLSpanElement>) {
  return (
    <span
      className={cn("text-caps leading-4 font-semibold tracking-[0.08em] text-ink-soft uppercase", className)}
      {...props}
    />
  );
}
