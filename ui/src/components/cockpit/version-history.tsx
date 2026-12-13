/**
 * VersionHistory — история версий партии (спека S3, §5.2 proposal): история
 * не удаляется регенерацией. Клик по версии показывает её на карточке, ещё
 * один клик — возвращает к последней.
 *
 * Гравированный ряд mono с номерами версий (дизайн-язык §3): выбранная — на
 * подложке surface-sunken. Марки решений — мини-LED (принято — зелёная, отклонено —
 * красная, прослушано — погасшая), words — в подсказке: сырье Acceptance Rate.
 */
import type { ChannelVersion } from "@/store/channels";
import { Led, type LedTone } from "@/components/hw/led";
import { Caps } from "@/components/hw/caps";
import { cn } from "@/lib/utils";

const markOf = (version: ChannelVersion): { tone: LedTone; state: string } | null => {
  if (version.decision === "accepted") return { tone: "ok", state: "принято" };
  if (version.decision === "rejected") return { tone: "error", state: "отклонено" };
  if (version.auditioned) return { tone: "off", state: "прослушано" };
  return null;
};

export function VersionHistory({
  versions,
  active,
  pinned,
  onSelect,
}: {
  versions: ChannelVersion[];
  /** Версия на карточке. */
  active: number;
  /** Выбрана прошлая версия (иначе на карточке последняя). */
  pinned: boolean;
  onSelect: (version: number | null) => void;
}) {
  if (versions.length < 2) return null;
  return (
    <div aria-label="История версий" className="flex flex-wrap items-center gap-1">
      <Caps className="mr-0.5 text-[10px]">
        история
      </Caps>
      {versions.map((v) => {
        const n = v.suggestion.version;
        const isActive = active === n;
        const mark = markOf(v);
        return (
          <button
            aria-current={isActive ? "true" : undefined}
            aria-pressed={isActive && pinned}
            className={cn(
              "inline-flex h-5 items-center gap-1 rounded border px-1.5 font-mono text-[10px] leading-none transition-colors",
              isActive && pinned
                ? "border-ink bg-sunken text-ink"
                : isActive
                  ? "border-ink/40 text-ink"
                  : "text-ink-soft hover:bg-sunken border-transparent",
            )}
            key={n}
            onClick={() => onSelect(isActive && pinned ? null : n)}
            title={`v${n} — ${mark?.state ?? "не прослушано"}`}
            type="button"
          >
            v{n}
            {mark ? <Led size={6} tone={mark.tone} /> : null}
          </button>
        );
      })}
    </div>
  );
}
