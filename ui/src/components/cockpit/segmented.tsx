/**
 * Тумблер (дизайн-язык §3): взаимоисключающие варианты — гипотеза темпа в
 * Loop X-Ray, цель громкости экспорта. Рычаг — клавиша в жёлобе: едет к
 * выбранной позиции и фиксируется (150 ms, «защёлка»). Роль radiogroup:
 * выбранное состояние читается скринридером, смена — кнопкой.
 */
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export interface SegmentOption<T> {
  value: T;
  label: ReactNode;
  title?: string;
}

export function Segmented<T>({
  label,
  value,
  options,
  onChange,
  disabled = false,
  className,
}: {
  label: string;
  value: T;
  options: SegmentOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
}) {
  const at = Math.max(
    0,
    options.findIndex((option) => option.value === value),
  );
  return (
    <div
      aria-label={label}
      className={cn(
        "bg-sunken relative grid rounded border border-ink/20 p-0.5",
        disabled && "opacity-60",
        className,
      )}
      role="radiogroup"
      style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}
    >
      {/* рычаг под подписями: позиция — transform, композитор */}
      {options.length > 0 ? (
        <span
          aria-hidden
          className="bg-raised absolute inset-y-0.5 left-0.5 rounded-[1px] border border-ink shadow-[var(--key-rest)] transition-transform duration-150 ease-[cubic-bezier(0.2,0,0,1)] motion-reduce:transition-none"
          data-slot="lever"
          style={{
            width: `calc((100% - 4px) / ${options.length})`,
            transform: `translateX(${at * 100}%)`,
          }}
        />
      ) : null}
      {options.map((option) => {
        const checked = option.value === value;
        return (
          <button
            aria-checked={checked}
            className={cn(
              "relative z-10 min-w-0 truncate rounded-[1px] px-2 py-1 text-center font-mono text-xs transition-colors duration-150 outline-none",
              "focus-visible:ring-2 focus-visible:ring-ring/50",
              checked ? "text-ink" : "text-ink-soft hover:text-ink",
            )}
            disabled={disabled}
            key={String(option.value)}
            onClick={() => {
              if (!checked) onChange(option.value);
            }}
            role="radio"
            title={option.title}
            type="button"
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
