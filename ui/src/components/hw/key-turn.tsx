/**
 * Ключ-поворот (дизайн-язык §4.2): «Применить к сессии» — не кнопка, а
 * замок-ключ. Гравированный цилиндр с прорезью и оранжевой меткой в гнезде
 * 74×74, под ним гравировка «APPLY TO SESSION». Поворот 0→35° в два такта
 * (быстрый ход с перелётом → долёт) и вспышка по краю гнезда.
 *
 * Ключ идёт только вперёд: применённое положение фиксируется, пока сессия
 * держит эти темп и тональность (реверс — после команды ядра). Неудача
 * возвращает цилиндр на упор: применённого нет — и повернутого нет. Если
 * сессия уже на этих настройках к моменту открытия панели, цилиндр стоит
 * повернутым без анимации — жест совершает только нажатие.
 */
import { useEffect, useState, type ReactNode } from "react";
import { Caps } from "@/components/hw/caps";
import { cn } from "@/lib/utils";

export function KeyTurn({
  on,
  busy,
  disabled,
  name,
  caption,
  title,
  onClick,
}: {
  /** Сессия на этих настройках — цилиндр повернут. */
  on: boolean;
  /** Команда в полёте. */
  busy: boolean;
  disabled: boolean;
  /** Имя клавиши для скринридера — то же, что было на кнопке. */
  name: string;
  /** Строка состояния под гравировкой. */
  caption?: ReactNode;
  title: string;
  onClick: () => void;
}) {
  // анимацию запускает только нажатие: повернутый при открытии панели цилиндр её не играет
  const [pressed, setPressed] = useState(false);
  // неудача — это «полёт кончился, а сессия не приняла». Флаг полёта снимается раньше,
  // чем шина отдаёт новое состояние сессии, поэтому цилиндр ждёт его и только потом
  // возвращается на упор
  useEffect(() => {
    if (!pressed || busy || on) return;
    const timer = window.setTimeout(() => setPressed(false), 600);
    return () => window.clearTimeout(timer);
  }, [pressed, busy, on]);
  // повернут — пока жест не кончился: в полёте, в ожидании шины или применён
  const turned = on || busy || pressed;
  return (
    // подсказка на обёртке: у выключенного ключа она тоже видна
    <div
      className="flex shrink-0 flex-col items-center gap-1.5"
      data-slot="key-turn"
      data-turned={turned ? "" : undefined}
      title={title}
    >
      <button
        aria-busy={busy || undefined}
        aria-label={name}
        className="hw-keyhole"
        disabled={disabled}
        onClick={() => {
          setPressed(true);
          onClick();
        }}
        type="button"
      >
        <span
          aria-hidden
          className={cn("hw-cyl", pressed ? "hw-cyl-turning" : turned ? "hw-cyl-set" : "hw-cyl-rest")}
        >
          <span className="hw-dot" />
        </span>
        {/* вспышка — только когда нажатие дошло до цели */}
        <span aria-hidden className="hw-flash" data-flash={pressed && on ? "" : undefined} />
        <span className="sr-only">{name}</span>
      </button>
      <Caps className="text-[10px]">apply to session</Caps>
      {caption ? (
        <span className="text-ink-soft text-center font-mono text-[10px] leading-snug">{caption}</span>
      ) : null}
    </div>
  );
}
