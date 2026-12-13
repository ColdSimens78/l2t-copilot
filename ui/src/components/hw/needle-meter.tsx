/**
 * Стрелочный LUFS-метр (дизайн-язык §4.1): шкала −20…−8 LUFS на дуге
 * −60°…+60°, зоны целей Spotify −14 и Apple −16 (допуск ядра ±1 LU), стрелка
 * с инерцией — пружина с демпфированием: доходит до значения с перелётом ~6%
 * и успокаивается без дрожания покоя. Цифры — только те, что есть у отчёта:
 * achieved — на приборе, под осью; delta и verdict строкой под шкалой, когда
 * проверен файл экспорта.
 *
 * Громкость — значение, а не оценка: стрелка стоит на achieved LUFS, verdict
 * словами — ядро. При reduced motion стрелка встаёт на место сразу.
 */
import { useEffect, useRef, type ReactNode } from "react";
import type { MasterTarget } from "@/types/contract";
import { TARGETS } from "@/lib/xray";
import { fmt, signed } from "@/lib/format";
import { cn } from "@/lib/utils";

/** Шкала прототипа: 12 LUFS на 120°. */
const LOW_LUFS = -20;
const HIGH_LUFS = -8;
const HALF_ARC_DEG = 60;
/** Допуск цели ядра (ON_TARGET_LU): зона на шкале — цель ± 1 LU. */
const ZONE_LU = 1;

const CX = 130;
const CY = 118;
const R_TICK = 86;
const R_TICK_MAJOR = 76;
const R_TICK_MINOR = 81;
const R_ZONE_OUT = 97;
const R_ZONE_IN = 90;
const R_MARK_IN = 84;
const R_LABEL = 108;

const REST_ANGLE = -HALF_ARC_DEG;

const angleOf = (lufs: number) =>
  -HALF_ARC_DEG + ((lufs - LOW_LUFS) / (HIGH_LUFS - LOW_LUFS)) * HALF_ARC_DEG * 2;

function point(angleDeg: number, radius: number): [number, number] {
  const a = (angleDeg * Math.PI) / 180;
  return [CX + Math.sin(a) * radius, CY - Math.cos(a) * radius];
}

/** Кольцевой сектор между двумя углами: зона цели на шкале. */
function zonePath(fromDeg: number, toDeg: number): string {
  const [x1, y1] = point(fromDeg, R_ZONE_OUT);
  const [x2, y2] = point(toDeg, R_ZONE_OUT);
  const [x3, y3] = point(toDeg, R_ZONE_IN);
  const [x4, y4] = point(fromDeg, R_ZONE_IN);
  return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${R_ZONE_OUT} ${R_ZONE_OUT} 0 0 1 ${x2.toFixed(2)} ${y2.toFixed(2)} L ${x3.toFixed(2)} ${y3.toFixed(2)} A ${R_ZONE_IN} ${R_ZONE_IN} 0 0 0 ${x4.toFixed(2)} ${y4.toFixed(2)} Z`;
}

const ZONES = [
  { id: "apple", lufs: TARGETS.apple.lufs },
  { id: "spotify", lufs: TARGETS.spotify.lufs },
] as const;

const TICKS = Array.from({ length: 13 }, (_, at) => ({
  angle: -HALF_ARC_DEG + at * 10,
  major: at % 3 === 0,
}));

/** Пружина: собственная частота и демпфирование подобраны под перелёт ~6% и успокоение за ~0.6 с. */
const OMEGA = 18;
const ZETA = 0.67;
const SETTLED_DEG = 0.05;
/** Шаг интегрирования не длиннее: после паузы в кадрах (свёрнутая вкладка) стрелка не прыгает. */
const MAX_DT_S = 0.05;

/**
 * Стрелка живёт в ref: кадр пишет атрибут transform напрямую, React не
 * перерисовывает. Симулятор работает, пока стрелка не успокоилась.
 */
function useNeedle(lufs: number | null) {
  const ref = useRef<SVGLineElement>(null);
  const motion = useRef({ pos: REST_ANGLE, vel: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const to = lufs === null ? REST_ANGLE : angleOf(lufs);
    const put = (angle: number) => el.setAttribute("transform", `rotate(${angle.toFixed(2)} ${CX} ${CY})`);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      motion.current = { pos: to, vel: 0 };
      put(to);
      return;
    }
    let frame = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const dt = Math.min(MAX_DT_S, Math.max(0, (now - last) / 1000));
      last = now;
      const m = motion.current;
      m.vel += (to - m.pos) * OMEGA * OMEGA * dt;
      m.vel *= Math.exp(-2 * ZETA * OMEGA * dt);
      m.pos += m.vel * dt;
      if (Math.abs(to - m.pos) < SETTLED_DEG && Math.abs(m.vel) < SETTLED_DEG) {
        m.pos = to;
        m.vel = 0;
        put(to);
        return;
      }
      put(m.pos);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [lufs]);
  return ref;
}

export function NeedleMeter({
  lufs,
  target = null,
  delta = null,
  verdict,
  className,
}: {
  /** Achieved LUFS — на шкале прибора; null — замера нет, стрелка на упоре. */
  lufs: number | null;
  /** Цель последнего экспорта — её зона и подпись на шкале подсвечены. */
  target?: MasterTarget | null;
  /** Разница с целью, LU — из отчёта экспорта. */
  delta?: number | null;
  /** Вердикт словами — из отчёта экспорта. */
  verdict?: ReactNode;
  className?: string;
}) {
  const needle = useNeedle(lufs);
  const current = target === "spotify" || target === "apple" ? target : null;
  return (
    <div className={cn("flex flex-col gap-2", className)}>
      <svg
        aria-label={
          lufs === null
            ? "Стрелочный метр громкости: замера нет"
            : `Стрелочный метр громкости: ${fmt(lufs, 1)} LUFS`
        }
        className="text-ink block w-full"
        role="img"
        viewBox="0 0 260 132"
      >
        {ZONES.map((zone) => {
          const active = zone.id === current;
          const angle = angleOf(zone.lufs);
          const [mx1, my1] = point(angle, R_ZONE_OUT);
          const [mx2, my2] = point(angle, R_MARK_IN);
          const [lx, ly] = point(angle, R_LABEL);
          return (
            <g key={zone.id}>
              <path
                className={cn("fill-signal", active ? "opacity-30" : "opacity-18")}
                d={zonePath(angleOf(zone.lufs - ZONE_LU), angleOf(zone.lufs + ZONE_LU))}
              />
              <line
                className="stroke-signal"
                strokeWidth={1.5}
                x1={mx1}
                x2={mx2}
                y1={my1}
                y2={my2}
              />
              <text
                className={cn("font-mono", active ? "fill-signal-ink" : "fill-ink-soft")}
                fontSize={9}
                textAnchor="middle"
                x={lx}
                y={ly}
              >
                {fmt(zone.lufs, 0)}
              </text>
            </g>
          );
        })}
        {TICKS.map((tick) => {
          const [x1, y1] = point(tick.angle, R_TICK);
          const [x2, y2] = point(tick.angle, tick.major ? R_TICK_MAJOR : R_TICK_MINOR);
          return (
            <line
              className="stroke-ink"
              key={tick.angle}
              strokeWidth={1}
              x1={x1}
              x2={x2}
              y1={y1}
              y2={y2}
            />
          );
        })}
        <text className="fill-ink-soft font-mono" fontSize={9} x={26} y={124}>
          {fmt(LOW_LUFS, 0)}
        </text>
        <text className="fill-ink-soft font-mono" fontSize={9} textAnchor="end" x={234} y={124}>
          {fmt(HIGH_LUFS, 0)}
        </text>
        <line
          className="stroke-ink"
          data-slot="needle"
          ref={needle}
          style={{ willChange: "transform" }}
          strokeLinecap="round"
          strokeWidth={2}
          transform={`rotate(${REST_ANGLE} ${CX} ${CY})`}
          x1={CX}
          x2={CX}
          y1={CY - 6}
          y2={CY - R_MARK_IN + 10}
        />
        <circle className="fill-ink" cx={CX} cy={CY} r={5} />
        {/* achieved — на самом приборе, под осью: строка под шкалой не ест высоту панели */}
        <text
          className="fill-ink font-mono"
          fontSize={9}
          textAnchor="middle"
          x={CX}
          y={CY + 12}
        >
          achieved {lufs === null ? "—" : `${fmt(lufs, 1)} LUFS`}
        </text>
      </svg>
      {delta !== null && delta !== undefined ? (
        <p className="text-ink flex flex-wrap gap-x-3.5 font-mono text-[11px] leading-4">
          <span>
            delta <b className="font-semibold">{signed(delta, 1)} LU</b>
          </span>
          {verdict ? (
            <span>
              verdict <b className="font-semibold">{verdict}</b>
            </span>
          ) : null}
        </p>
      ) : null}
    </div>
  );
}
