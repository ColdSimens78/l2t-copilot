/**
 * Состояние канала партии (спека S3): версии, выбор в истории, ошибка.
 * Чистые переходы — зеркало событий ядра (suggestion_updated), без React:
 * проверяются тестами без окна.
 */
import type { ManifestRecord, PartId, Suggestion, SuggestionUpdatedEvent } from "@/types/contract";
import type { ChipValues } from "@/lib/parts";

export interface ChannelVersion {
  suggestion: Suggestion;
  /** Решение по версии: ответ accept/reject или событие suggestion_updated. */
  decision?: "accepted" | "rejected";
  /** Дорожки хоста после accept (imported_tracks — имена дорожек движка). */
  tracks?: string[];
  /** Эфемерно: версию прослушали (▶). Команды в контракте нет — до перезапуска. */
  auditioned?: boolean;
  /**
   * Версия восстановлена из manifest после рестарта окна: её решение (если
   * есть) принято в прошлый запуск, поэтому в счётчиках «эта сессия» она не
   * участвует. Снимается, когда окно само решило или перевыпустило версию.
   */
  restored?: boolean;
}

/**
 * Ошибка канала: причина текстом + что повторит кнопка [Повторить].
 * Ядро принимает и отклоняет только актуальную версию — поэтому повтор
 * всегда адресован конкретной версии.
 */
export interface ChannelError {
  text: string;
  retry:
    | { kind: "generate"; chips: ChipValues }
    | { kind: "accept"; version: number }
    | { kind: "reject"; version: number };
}

export interface ChannelState {
  /** idle → generating → ready; ошибки и решения живут в error и версиях. */
  status: "idle" | "generating" | "ready";
  versions: ChannelVersion[];
  /** Версия, выбранная в истории; null = последняя. */
  selectedVersion: number | null;
  error: ChannelError | null;
}

export const emptyChannel = (): ChannelState => ({
  status: "idle",
  versions: [],
  selectedVersion: null,
  error: null,
});

/** Версия, которую показывает канал: выбранную в истории либо последнюю. */
export function displayedVersion(channel: ChannelState): ChannelVersion | undefined {
  const last = channel.versions.at(-1);
  if (channel.selectedVersion === null) return last;
  return channel.versions.find((v) => v.suggestion.version === channel.selectedVersion) ?? last;
}

/** Событие suggestion_updated → новое состояние канала. */
export function applySuggestion(
  channel: ChannelState,
  event: SuggestionUpdatedEvent,
): ChannelState {
  const { suggestion, version } = event;
  const decision =
    suggestion.status === "accepted" || suggestion.status === "rejected"
      ? suggestion.status
      : undefined;
  const versions = [...channel.versions];
  const at = versions.findIndex((v) => v.suggestion.version === version);
  if (at >= 0) {
    // «сгенерировано» для известной версии = ядро перевыпустило её номер:
    // прежнее решение к новым нотам не относится
    const reissued = suggestion.status === "generated";
    versions[at] = {
      ...versions[at],
      suggestion,
      decision: decision ?? (reissued ? undefined : versions[at].decision),
      ...(decision || reissued ? { restored: false } : {}),
    };
  } else {
    versions.push({ suggestion, decision });
  }
  return {
    versions,
    // новая версия приходит последней — карточка показывает её
    selectedVersion: at < 0 ? null : channel.selectedVersion,
    status: "ready",
    error: null,
  };
}

/** Решение по версии — ответ accept/reject (после события или вместо него). */
export function decideVersion(
  channel: ChannelState,
  version: number,
  decision: "accepted" | "rejected",
  tracks?: string[],
): ChannelState {
  return {
    ...channel,
    versions: channel.versions.map((v) =>
      v.suggestion.version === version
        ? { ...v, decision, tracks: tracks ?? v.tracks, restored: false }
        : v,
    ),
  };
}

/**
 * Вчерашние версии из manifest (ui-v04-spec §1.2). По (партия, версия)
 * остаётся последняя запись — так решает и ядро: staging_log_decision ищет
 * запись с конца. Имена дорожек manifest не хранит — «в сессии» без дорожки.
 * Версии этого окна не трогает: восстановленные встают только на свободные
 * номера, поэтому повторный вызов ничего не меняет.
 */
export function restoreVersions(
  part: PartId,
  channel: ChannelState,
  records: ManifestRecord[],
): ChannelState {
  const latest = new Map<number, ManifestRecord>();
  for (const record of records) {
    if (record.suggestion.part === part) latest.set(record.suggestion.version, record);
  }
  const known = new Set(channel.versions.map((v) => v.suggestion.version));
  const restored = [...latest.values()]
    .filter((record) => !known.has(record.suggestion.version))
    .sort((a, b) => a.suggestion.version - b.suggestion.version)
    .map((record) => ({
      suggestion: record.suggestion,
      decision:
        record.decision === "accepted" || record.decision === "rejected" ? record.decision : undefined,
      restored: true,
    }));
  if (restored.length === 0) return channel;
  const versions = [...channel.versions, ...restored].sort(
    (a, b) => a.suggestion.version - b.suggestion.version,
  );
  return {
    ...channel,
    versions,
    status: channel.versions.length === 0 && channel.status === "idle" ? "ready" : channel.status,
  };
}
