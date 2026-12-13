/**
 * Рабочая сессия из окна (ui-v04-spec §1): состояние запуска и его строки.
 * Состояние — вывод из фактов (движок, файл сессии, дорожки, история), а не
 * флаг, который кто-то выставляет руками; строки в одном месте, чтобы спека
 * и интерфейс не разошлись.
 */
import type { SessionInfo } from "@/types/contract";
import { plural } from "@/lib/format";

/**
 * - warming — стартовый прогрев: сессия на диске опознана, движок ещё не
 *   поднялся. Оверлей S0 не всплывает — окно показывает восстановление;
 * - resumed — сессия поднялась, в проекте есть что показывать: дорожки или
 *   версии из manifest;
 * - session-error — движок поднялся, а файл сессии ядро не открыло. Нового
 *   файла поверх старого не появляется: работа идёт без автосейва;
 * - fresh — пустой проект.
 */
export type LaunchState = "fresh" | "warming" | "resumed" | "session-error";

/** Решение по устоявшимся фактам: движок поднят, первый снимок сессии пришёл. */
export function resolveLaunch(session: SessionInfo | null, hasProject: boolean): LaunchState {
  if (session?.exists && !session.opened) return "session-error";
  return hasProject ? "resumed" : "fresh";
}

export const basenameOf = (path: string) => path.split("/").pop() ?? path;

/**
 * Toast восстановленного проекта (спека §1.3: «Проект восстановлен: 3 трека,
 * 90 BPM, A minor»). В строке только то, что действительно поднялось: дорожек
 * нет — говорится, что восстановлена одна история партий.
 */
export function restoredToast(args: {
  tracks: number;
  tempo: number | null;
  key: string | null;
  versions: number;
}): string {
  const parts: string[] = [];
  if (args.tracks > 0) parts.push(plural(args.tracks, "трек", "трека", "треков"));
  else if (args.versions > 0) {
    parts.push(
      `история партий (${plural(args.versions, "версия", "версии", "версий")}) — дорожек в сессии нет`,
    );
  }
  if (args.tempo !== null) parts.push(`${Math.round(args.tempo)} BPM`);
  if (args.key !== null) parts.push(args.key);
  return `Проект восстановлен: ${parts.join(", ") || "сессия без дорожек"}`;
}

/**
 * session-error. Строка спеки («создан новый проект») предполагала фолбэк,
 * которого в ядре нет: не открывшийся файл не заменяется и новый не пишется —
 * автосейма нет, старый файл не тронут. Говорится ровно это.
 */
export function sessionErrorToast(session: SessionInfo): string {
  return (
    `${basenameOf(session.path)} не открылся — работаешь в новом проекте без автосейва. ` +
    `Старый файл: ${session.path}`
  );
}

/**
 * Строка пустого проекта (S1). Файла на диске нет — сессия родится с первым
 * действием; файл есть и пуст — ядро создаёт его при старте. Факт сессии не
 * прочитан — строка не появляется: неизвестное не объявляем.
 */
export function freshProjectText(session: SessionInfo | null): string | null {
  if (session === null) return null;
  return session.exists
    ? "Новый проект — сессия пока пуста"
    : "Новый проект — сессия создастся при первом действии";
}

/** Что не переживает перезапуск окна — подписано, а не притворяется (спека §1.4). */
export const VOLATILE = {
  mix: "Предложения Микса не переживают перезапуск окна — они волатильны. Сводка выше из живой сессии, карточки собираются заново по свежему bounce.",
  logEmpty: "Журнал этой сессии окна — пуст: вызовов после запуска ещё не было.",
  logPast: "Прошлый журнал — в истории движка.",
  logCaption: "журнал этой сессии окна — прошлый в истории движка",
  referenceLost: "Кинь луп заново — эталон сессии окна не хранится",
};
