/**
 * GhostPreview — мини-превью нот партии (proposal §4.5, паттерн GhostLayer).
 * Формат midi_io без изменений: тики → доля ширины, строки — высоты партии
 * (у бита это lanes бочки/снейра/хэта). Цвет закреплён за каналом и тот же
 * в Piano Roll. Ноты read-only: правка — только в SoundCraft после accept.
 *
 * Светлый сегментный ряд (дизайн-язык §3): углубление surface-sunken с
 * тонкой рамкой, тактовые линии — штрихи, ноты — краской канала.
 */
import { useMemo } from "react";
import type { Note } from "@/types/contract";
import { TICKS_PER_BAR, previewShape } from "@/lib/piano-roll-notes";
import { cn } from "@/lib/utils";

const MIN_NOTE_PX = 3;

const FIELD = "bg-sunken relative h-10 overflow-hidden rounded border border-ink/20";

export function GhostPreview({
  notes,
  color,
  className,
}: {
  notes: Note[];
  /** Цвет канала (PARTS[part].color). */
  color: string;
  className?: string;
}) {
  const shape = useMemo(() => previewShape(notes), [notes]);
  if (!shape) {
    return <div aria-hidden className={cn(FIELD, className)} />;
  }
  const rows = shape.maxPitch - shape.minPitch + 1;
  const rowHeight = 100 / rows;
  const total = shape.bars * TICKS_PER_BAR;
  return (
    <div
      aria-hidden
      className={cn(
        FIELD,
        "animate-in fade-in slide-in-from-bottom-2 duration-500",
        className,
      )}
    >
      {Array.from({ length: shape.bars - 1 }, (_, i) => (
        <span
          className="absolute inset-y-0 w-px bg-ink/15"
          key={i}
          style={{ left: `${((i + 1) / shape.bars) * 100}%` }}
        />
      ))}
      {notes.map((n, i) => {
        const top = (shape.maxPitch - n.note) * rowHeight;
        return (
          <span
            className="absolute rounded-[1px]"
            key={i}
            style={{
              left: `${(n.start / total) * 100}%`,
              width: `max(${MIN_NOTE_PX}px, ${((n.end - n.start) / total) * 100}%)`,
              top: `calc(${top}% + 1px)`,
              height: `max(1px, calc(${rowHeight}% - 2px))`,
              background: color,
              opacity: 0.55 + 0.45 * (n.velocity / 127),
            }}
          />
        );
      })}
    </div>
  );
}
