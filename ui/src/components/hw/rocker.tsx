/**
 * Рокер день/ночь (дизайн-язык §8.1): качелька на две позиции в TopBar.
 * Активная позиция утоплена, неактивная приподнята — состояние читается без
 * текста; гравировка DAY / NIGHT и иконки его дублируют. Управление первого
 * уровня: не дропдаун и не «настройки темы».
 */
import { Moon, Sun } from "lucide-react";

import { useCockpit } from "@/store/cockpit";
import { cn } from "@/lib/utils";

function Position({
  active,
  icon,
  label,
  name,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  name: string;
  onClick: () => void;
}) {
  return (
    <button
      aria-label={name}
      aria-pressed={active}
      className={cn(
        "flex flex-1 items-center justify-center gap-[3px] rounded-sm text-[9px] leading-none font-semibold tracking-[0.06em] uppercase outline-none select-none",
        "transition-[transform,box-shadow] duration-[90ms] ease-[cubic-bezier(0.3,0,0.2,1)]",
        "focus-visible:outline-2",
        active
          ? "border border-ink bg-raised text-ink shadow-[var(--key-pressed)]"
          : "border border-transparent text-ink-soft shadow-[var(--key-rest)] active:translate-y-[2px] active:shadow-none",
      )}
      onClick={onClick}
      type="button"
    >
      {icon}
      {label}
    </button>
  );
}

export function ThemeRocker() {
  const { theme, setTheme } = useCockpit();
  return (
    <div
      aria-label="День / ночь"
      className="flex h-[22px] w-[76px] gap-0.5 rounded-[3px] border border-ink bg-sunken p-0.5"
      role="group"
      title="День / ночь — та же панель после заката"
    >
      <Position
        active={theme === "day"}
        icon={<Sun aria-hidden className="size-2.5" strokeWidth={1.5} />}
        label="day"
        name="День"
        onClick={() => setTheme("day")}
      />
      <Position
        active={theme === "night"}
        icon={<Moon aria-hidden className="size-2.5" strokeWidth={1.5} />}
        label="night"
        name="Ночь"
        onClick={() => setTheme("night")}
      />
    </div>
  );
}
