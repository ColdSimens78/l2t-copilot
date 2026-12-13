/**
 * Вкладки зоны: AI Panel (Loop X-Ray / Self-Check), центр (Слои / Playlist).
 * Роль tablist с клавиатурой: ← → переносят выбор по кругу, Home и End —
 * к краям; панель связывается с вкладкой через tabPanelProps (lib/tab-panel).
 *
 * Гравированный ряд (дизайн-язык §3): caps-подписи, под активной — оранжевая
 * линия 2 px; ряд сидит на шве колонки.
 */
import type { KeyboardEvent, ReactNode } from "react";
import { cn } from "@/lib/utils";

export interface PanelTab<ID extends string> {
  id: ID;
  label: string;
  /** Метка при вкладке: число, лампа статуса. */
  badge?: ReactNode;
}

export function PanelTabs<ID extends string>({
  label,
  tabs,
  value,
  onChange,
  idPrefix,
}: {
  /** Имя группы для скринридера. */
  label: string;
  tabs: PanelTab<ID>[];
  value: ID;
  onChange: (id: ID) => void;
  /** Префикс id: связывает вкладку с панелью (aria-controls / aria-labelledby). */
  idPrefix: string;
}) {
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const at = tabs.findIndex((tab) => tab.id === value);
    let next = at;
    if (event.key === "ArrowRight") next = (at + 1) % tabs.length;
    else if (event.key === "ArrowLeft") next = (at - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    else return;
    event.preventDefault();
    onChange(tabs[next].id);
    event.currentTarget
      .querySelectorAll<HTMLButtonElement>('[role="tab"]')
      [next]?.focus();
  };

  return (
    <div
      aria-label={label}
      className="flex shrink-0 border-b border-seam-dark shadow-[0_1px_0_var(--seam-light)]"
      onKeyDown={onKeyDown}
      role="tablist"
    >
      {tabs.map((tab) => {
        const selected = tab.id === value;
        return (
          <button
            aria-controls={`${idPrefix}-${tab.id}`}
            aria-selected={selected}
            className={cn(
              // flex-auto, не flex-1: вкладка не уже своего текста — на стартовом
              // размере окна «Self-Check»/«Статистика» иначе обрезались многоточием
              "relative flex h-9 min-w-0 flex-auto items-center justify-center gap-1.5 px-2 text-[11px] leading-none font-semibold tracking-[0.06em] uppercase transition-colors duration-150 outline-none select-none",
              "focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset",
              selected
                ? "text-ink after:absolute after:inset-x-0 after:-bottom-px after:h-0.5 after:bg-signal"
                : "text-ink-soft hover:text-ink",
            )}
            id={`${idPrefix}-tab-${tab.id}`}
            key={tab.id}
            onClick={() => onChange(tab.id)}
            role="tab"
            tabIndex={selected ? 0 : -1}
            type="button"
          >
            <span className="truncate">{tab.label}</span>
            {tab.badge}
          </button>
        );
      })}
    </div>
  );
}
