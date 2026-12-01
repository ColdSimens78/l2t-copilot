/**
 * Факты генерации (прокси PRD §4) — чистые функции над нотами midi_io
 * ({note, start, end, velocity, channel}, тики, 480 TPQ). Спека §4 отдаёт
 * вычисление ядру при записи манифеста — до обогащения C7 панель считает
 * те же метрики по нотам последней версии канала и честно подписывает
 * объём: «последняя версия этой сессии». Детерминизм — без рандома,
 * значения совпадают с midi-gen v3 (max_voice_motion и т.п.).
 */
import type { Note } from "@/types/contract";

/** Такт 4/4 в тиках. */
const TICKS_PER_BAR = 1920;

/**
 * Движение голосов между соседними аккордами (chords): для каждой пары
 * соседних групп нот по старту — максимальное из минимальных смещений
 * высот; итог — максимум по парам. Метрика midi-gen v3 (max_voice_motion).
 */
export function voiceMotion(notes: Note[]): number | null {
  const groups = new Map<number, number[]>();
  for (const n of notes) {
    const pitches = groups.get(n.start) ?? [];
    pitches.push(n.note);
    groups.set(n.start, pitches);
  }
  const voicings = [...groups.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([, pitches]) => [...pitches].sort((a, b) => a - b));
  if (voicings.length < 2) return voicings.length === 1 ? 0 : null;
  let max = 0;
  for (let i = 1; i < voicings.length; i++) {
    const before = voicings[i - 1];
    const after = voicings[i];
    let motion = 0;
    for (const x of before) {
      let nearest = Infinity;
      for (const y of after) nearest = Math.min(nearest, Math.abs(x - y));
      motion = Math.max(motion, nearest);
    }
    max = Math.max(max, motion);
  }
  return max;
}

/**
 * Разнообразие ритма (bass): сколько различных позиций внутри такта занимает
 * линия — «5 ритмических позиций (syncopated)» в спеке §2.
 */
export function rhythmicPositions(notes: Note[]): number {
  return new Set(notes.map((n) => n.start % TICKS_PER_BAR)).size;
}

/**
 * Вариация ударных (drums): снейр вне долей — филл шестнадцатыми
 * («fill на 4-м такте (variation)»); ровная сетка — false.
 */
export function hasDrumFill(notes: Note[]): boolean {
  return notes.some((n) => n.note === 38 && n.start % TICKS_PER_BAR % 480 !== 0);
}
