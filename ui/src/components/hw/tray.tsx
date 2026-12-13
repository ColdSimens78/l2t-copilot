/**
 * Приёмный лоток (дизайн-язык §3): гравированное гнездо — рамка пунктиром
 * 1 px, caps-подпись по углу, внутри — лицо модуля. Место, куда несут файл.
 * Подсветку drag-over несёт зона, которая взяла лоток.
 */
import type { ComponentProps } from "react";
import { Caps } from "@/components/hw/caps";
import { cn } from "@/lib/utils";

export function Tray({
  label,
  name,
  active = false,
  className,
  children,
  ...props
}: ComponentProps<"div"> & {
  /** Гравировка по углу — что кладут в лоток («LOOP IN»). */
  label: string;
  /** Имя зоны для скринридера. */
  name: string;
  /** Над лотком несут файл. */
  active?: boolean;
}) {
  return (
    <div
      {...props}
      aria-label={name}
      className={cn(
        "bg-raised relative rounded border p-8 text-center transition-colors duration-[90ms]",
        active ? "border-solid border-ink bg-ink/10" : "border-dashed border-ink",
        className,
      )}
    >
      <Caps aria-hidden className="text-ink-soft absolute top-1.5 left-2.5">
        {label}
      </Caps>
      {children}
    </div>
  );
}
