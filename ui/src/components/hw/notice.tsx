/**
 * Табличка на корпусе (дизайн-язык §3, тосты): прямоугольник surface-raised,
 * граница-шов, LED-полоса 3 px слева по тону; текст — интерфейсным шрифтом,
 * детали — моно. Не всплывашка-пузырь: предупреждение лежит на приборе.
 */
import type { HTMLAttributes } from "react";
import { cn } from "@/lib/utils";

const STRIPE = {
  ok: "bg-led-ok",
  warn: "bg-led-warn",
  error: "bg-led-error",
} as const;

export type NoticeTone = keyof typeof STRIPE;

export function Notice({
  tone = "error",
  className,
  children,
  ...props
}: HTMLAttributes<HTMLDivElement> & { tone?: NoticeTone }) {
  return (
    <div className={cn("bg-raised text-ink relative rounded border border-ink", className)} {...props}>
      <span aria-hidden className={cn("absolute inset-y-0 left-0 w-[3px]", STRIPE[tone])} />
      <div className="flex flex-col gap-2 py-2.5 pr-3 pl-4">{children}</div>
    </div>
  );
}
