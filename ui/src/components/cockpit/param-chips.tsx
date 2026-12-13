/**
 * ParamChips — параметры генератора как чипы (спека S3, словарь midi-gen v3):
 * чип = аргумент MCP-инструмента, и наоборот. Выбор значения = сразу
 * регенерация с diff (клик по чипу — команда, а не редактор). Чипы
 * показывают параметры той версии, что на карточке; key и bpm — не чипы:
 * их даёт сессия (правило 4 шины).
 *
 * Чип — тактильная клавиша (дизайн-язык §3): caps-гравировка 10 px, рельеф
 * покоя, ход 2 px; включённый — залит графитом.
 */
import { Check, ChevronDown } from "lucide-react";
import type { PartId } from "@/types/contract";
import { PARTS, type ChipValues } from "@/lib/parts";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

const CHIP =
  "inline-flex h-6 items-center gap-1 rounded-xl border px-2 text-caps leading-none font-semibold tracking-[0.06em] uppercase whitespace-nowrap shadow-[var(--key-rest)] transition-[transform,box-shadow,background-color,color] duration-[90ms] ease-[cubic-bezier(0.3,0,0.2,1)] outline-none focus-visible:ring-2 focus-visible:ring-ring/50 enabled:active:translate-y-[2px] enabled:active:shadow-none disabled:pointer-events-none disabled:opacity-50";

export function ParamChips({
  part,
  chips,
  disabled,
  onChange,
}: {
  part: PartId;
  chips: ChipValues;
  /** Канал генерирует — чипы выключены, чтобы не послать вторую команду. */
  disabled: boolean;
  onChange: (key: string, value: string | number | boolean) => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-1">
      {PARTS[part].chips.map((chip) => {
        const current = chips[chip.key];
        if (chip.kind === "enum") {
          const active = chip.values.find((v) => v.value === current);
          return (
            <DropdownMenu key={chip.key}>
              <DropdownMenuTrigger
                className={cn(CHIP, "border-ink bg-raised text-ink hover:bg-muted aria-expanded:bg-muted")}
                disabled={disabled}
                title={active?.hint}
              >
                <span className="text-ink-faint">{chip.caption}</span>
                {active?.label ?? String(current)}
                <ChevronDown className="size-3" />
              </DropdownMenuTrigger>
              <DropdownMenuContent className="min-w-44">
                {chip.values.map((v) => (
                  <DropdownMenuItem
                    key={String(v.value)}
                    onClick={() => {
                      if (v.value !== current) onChange(chip.key, v.value);
                    }}
                    title={v.hint}
                  >
                    <Check
                      aria-hidden
                      className={cn("size-3.5", v.value === current ? "text-success" : "opacity-0")}
                    />
                    {v.label}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          );
        }
        const usable = chip.enabledWhen?.(chips) ?? true;
        const on = Boolean(current);
        return (
          <button
            aria-pressed={on}
            className={cn(
              CHIP,
              on
                ? "border-ink bg-ink text-surface aria-expanded:bg-ink"
                : "border-ink bg-raised text-ink-soft hover:bg-muted hover:text-ink aria-expanded:bg-muted",
            )}
            disabled={disabled || !usable}
            key={chip.key}
            onClick={() => onChange(chip.key, !on)}
            title={usable ? chip.hint : chip.disabledHint}
            type="button"
          >
            {chip.label}
          </button>
        );
      })}
      {PARTS[part].fixed ? (
        <span className="text-ink-soft px-1 text-xs" title={PARTS[part].fixed.hint}>
          {PARTS[part].fixed.label}
        </span>
      ) : null}
    </div>
  );
}
