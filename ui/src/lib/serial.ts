/**
 * Серийник шильды-паспорта (дизайн-язык §4.3): детерминированный хэш манифеста
 * сессии — стабилен между запусками одного проекта. FNV-1a по снимку записей
 * (партия, версия, решение, время): то, что переживает рестарт.
 */
import type { ManifestRecord } from "@/types/contract";

export function serialOf(records: ManifestRecord[]): string {
  const text = JSON.stringify(
    records.map((record) => [
      record.suggestion.part,
      record.suggestion.version,
      record.decision,
      record.ts,
    ]),
  );
  let hash = 0x811c9dc5;
  for (let at = 0; at < text.length; at++) {
    hash ^= text.charCodeAt(at);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  const hex = hash.toString(16).toUpperCase().padStart(8, "0");
  return `${hex.slice(0, 4)}-${hex.slice(4)}`;
}
