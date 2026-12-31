/**
 * Серийник шильды-паспорта (дизайн-язык §4.3): детерминированный хэш пути
 * файла рабочей сессии — стабилен между запусками одного проекта. Паспорт
 * говорит, для какого проекта сделан прибор; хэш манифеста для этого не
 * годится — он менялся бы с каждым решением. FNV-1a по пути.
 */
const FNV_OFFSET = 0x811c9dc5;
const FNV_PRIME = 0x01000193;

function fnv(text: string): number {
  let hash = FNV_OFFSET;
  for (let at = 0; at < text.length; at++) {
    hash ^= text.charCodeAt(at);
    hash = Math.imul(hash, FNV_PRIME) >>> 0;
  }
  return hash >>> 0;
}

/** «XXXX-XXXX» — все 32 бита хэша; null — путь сессии ещё не известен. */
export function serialOf(path: string | null): string | null {
  if (path === null) return null;
  const hex = fnv(path).toString(16).toUpperCase().padStart(8, "0");
  return `${hex.slice(0, 4)}-${hex.slice(4)}`;
}

/** Номер прибора «UNIT-NN» — из того же пути: 01…97. */
export function unitOf(path: string | null): string | null {
  if (path === null) return null;
  return String((fnv(path) % 97) + 1).padStart(2, "0");
}
