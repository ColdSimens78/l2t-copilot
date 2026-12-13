/**
 * S3 · PartChannel — канал партии (bass | chords | drums), состояния спеки:
 * idle → generating → карточка предложения; error и accepted — надстройки
 * над ними. Карточка — проекция версии из store: превью нот, rationale,
 * уверенность, source_tool, чипы, история, жесты. Локально — только hover.
 *
 * Модульная панель (дизайн-язык §3): полоса палитры канала 3 px слева, LED
 * канала — состояние (дышит янтарным, пока идёт генерация), версия — mono
 * гравировкой. Свет ловит лицо модуля.
 */
import { useEffect, useState } from "react";
import { ArrowRight, Plus } from "lucide-react";
import type { PartId } from "@/types/contract";
import { useApi } from "@/ipc/api";
import { useCockpit } from "@/store/cockpit";
import { displayedVersion } from "@/store/channels";
import {
  PARTS,
  chipParams,
  defaultChips,
  describeContext,
  versionDiff,
  type ChipValues,
} from "@/lib/parts";
import { previewKey, stopPreview, togglePreview, usePlayingPreview } from "@/lib/preview-player";
import { PULSE_DELAY, useDelayed } from "@/lib/use-delayed";
import { useSpecular } from "@/lib/use-specular";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Led, type LedTone } from "@/components/hw/led";
import { Notice } from "@/components/hw/notice";
import { Confidence } from "@/components/cockpit/confidence";
import { GhostPreview } from "@/components/cockpit/ghost-preview";
import { ParamChips } from "@/components/cockpit/param-chips";
import { SuggestionActions, type ChannelAction } from "@/components/cockpit/suggestion-actions";
import { VersionHistory } from "@/components/cockpit/version-history";
import { cn } from "@/lib/utils";

const NO_CONTEXT = "Сначала разбери луп: темп и тональность партий берутся из Loop X-Ray";
/** Ссылка в ряду жестов: слово с линейной стрелкой, а не глиф в тексте. */
const LINK =
  "text-ink flex shrink-0 items-center gap-0.5 text-[10px] underline decoration-ink-faint underline-offset-2 hover:decoration-ink";
const PREVIEW_POLL_MS = 500;
const PREVIEW_POLL_TRIES = 30;

/**
 * C2: превью-WAV ищем по конвенции staging/<part>_v<N>.wav, пока файл не
 * появится (события готовности в v0 нет — поллинг, пока карточка открыта).
 * missing — файл так и не появился: сайдкару нечем рендерить.
 */
function usePreviewUrl(
  part: PartId,
  version: number,
  enabled: boolean,
): { url: string | null; missing: boolean } {
  const lookup = useApi().previewUrl;
  const key = previewKey(part, version);
  const [ready, setReady] = useState<{ key: string; url: string } | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  useEffect(() => {
    if (!enabled || !lookup) return;
    let timer = 0;
    let tries = 0;
    const poll = () => {
      const next = lookup(part, version);
      if (next) {
        setReady({ key, url: next });
      } else if (tries < PREVIEW_POLL_TRIES) {
        tries += 1;
        timer = window.setTimeout(poll, PREVIEW_POLL_MS);
      } else {
        setMissing(key);
      }
    };
    poll();
    return () => window.clearTimeout(timer);
  }, [enabled, key, lookup, part, version]);
  if (ready?.key === key) return { url: ready.url, missing: false };
  return { url: null, missing: missing !== null && missing === key };
}

export function PartChannel({ part }: { part: PartId }) {
  const api = useApi();
  const {
    channels,
    musicContext,
    regenerate,
    acceptPart,
    rejectPart,
    retryChannel,
    selectChannelVersion,
    markAuditioned,
    setAiTab,
    setEngineOverlay,
    hostStatus,
  } = useCockpit();
  const spec = PARTS[part];
  const channel = channels[part];
  const shown = displayedVersion(channel);
  const latest = channel.versions.at(-1);
  const chips: ChipValues = shown
    ? chipParams(part, shown.suggestion.params)
    : defaultChips(part);
  const busy = channel.status === "generating";
  // трёхуровневая индикация: <300 мс — без индикации, дальше — канал «дышит»
  const pulsing = useDelayed(busy, PULSE_DELAY);
  const hasContext = musicContext !== null && musicContext.bpm !== null;
  const canPreview = api.previewUrl !== undefined;
  const version = shown?.suggestion.version ?? 0;
  const key = previewKey(part, version);
  const playing = usePlayingPreview() === key;
  const { url, missing } = usePreviewUrl(part, version, canPreview && shown !== undefined);
  // свет на лице модуля — некликабельная поверхность (§8.3)
  const face = useSpecular<HTMLElement>();

  const changeChip = (k: string, v: string | number | boolean) =>
    void regenerate(part, { ...chips, [k]: v });
  const onPlay = () => {
    if (playing) {
      stopPreview();
    } else if (url) {
      togglePreview(key, url);
      markAuditioned(part, version);
    }
  };

  const play: ChannelAction = {
    enabled: playing || url !== null,
    title: playing
      ? "Остановить превью"
      : !canPreview
        ? "Превью появится после настройки рендера"
        : url
          ? `Прослушать превью v${version}`
          : missing
            ? "Превью не отрендерилось — проверь soundfont"
            : "Рендер превью…",
    run: onPlay,
  };
  const again: ChannelAction = {
    enabled: hasContext && !busy,
    title: hasContext ? "Перегенерировать с теми же чипами — новая версия" : NO_CONTEXT,
    run: () => void regenerate(part, chips),
  };

  // решение — только для актуальной версии: прошлая ядром не принимается;
  // «принять» к тому же требует движка (мутатор сессии) — при спящем хосте
  // кнопка объясняет это заранее, а не ошибкой после нажатия (каталог §6)
  const engineUp = hostStatus === "up";
  const SLEEPING = "Движок спит — подними его, чтобы принять в сессию";
  const decision = shown?.decision;
  const isLatest = shown !== undefined && shown === latest;
  const stale = "Ядро принимает только актуальную версию — «↻» пересоздаст партию с этими чипами";
  const decided = decision === "accepted" ? "Версия уже в сессии" : "Версия отклонена";
  const acceptedBefore = channel.versions.filter((v) => v.decision === "accepted");
  const canDecide = isLatest && !decision && !busy;
  const accept: ChannelAction = {
    enabled: canDecide && engineUp,
    title: !isLatest
      ? stale
      : decision
        ? decided
        : !engineUp
          ? SLEEPING
          : `Принять v${version} в сессию${
            acceptedBefore.length ? " — добавит дорожку, принятые раньше останутся" : ""
          }`,
    run: () => {
      if (shown) void acceptPart(part, version);
    },
  };
  const reject: ChannelAction = {
    enabled: canDecide,
    title: !isLatest ? stale : decision ? decided : `Отклонить v${version}`,
    run: () => {
      if (shown) void rejectPart(part, version);
    },
  };

  // что изменилось относительно предыдущей версии — только не для первой
  const shownAt = shown ? channel.versions.indexOf(shown) : -1;
  const diff =
    shown && shownAt > 0
      ? versionDiff(part, channel.versions[shownAt - 1].suggestion.params, shown.suggestion.params)
      : "";
  // в сессии уже есть другая версия партии — карточка напоминает
  const acceptedAside = acceptedBefore.filter((v) => v !== shown);
  // мини-бейдж Acceptance Rate (спека ui-acceptance-rate §1): локальные решения
  const decidedTotal = channel.versions.filter((v) => v.decision !== undefined).length;
  const decidedAccepted = channel.versions.filter((v) => v.decision === "accepted").length;
  const error = channel.error;
  const errorHeadline =
    error?.retry.kind === "generate"
      ? "Генерация не удалась"
      : error?.retry.kind === "accept"
        ? "Не удалось передать в сессию"
        : "Не удалось отклонить";

  // свет — это состояние: ошибка — красная, версия в сессии — зелёная, генерация
  // дышит янтарным; каждую лампу дублирует текст (alert, бейдж, aria-busy)
  const lamp: LedTone =
    error ? "error" : decision === "accepted" ? "ok" : busy && pulsing ? "warn" : "off";

  // бейдж решения и ссылки канала живут в ряду жестов: шапка модуля всегда
  // одна строка, и модуль не меняет высоту в момент решения
  const decidedBadge =
    decision === "accepted" ? (
      <Badge className="border-ok/60 text-ok max-w-36 truncate" variant="outline">
        <Led size={6} tone="ok" />
        в сессии{shown?.tracks ? ` · ${shown.tracks}` : ""}
      </Badge>
    ) : decision === "rejected" ? (
      <Badge className="border-ink-faint text-ink-soft" variant="outline">
        <Led size={6} tone="error" />
        отклонено
      </Badge>
    ) : null;
  const asideLinks = (
    <>
      {decision === "accepted" ? (
        <button
          aria-label="Открыть Микс — что улучшить"
          className={LINK}
          onClick={() => setAiTab("mix")}
          title="ИИ измерит баланс микса и предложит движения ручек"
          type="button"
        >
          <ArrowRight aria-hidden className="size-3" />
          Микс
        </button>
      ) : null}
      {decidedTotal > 0 ? (
        <button
          className={cn(LINK, "font-mono")}
          onClick={() => setAiTab("stats")}
          title="Принято из решённых версий канала — открыть Статистику"
          type="button"
        >
          {decidedAccepted}/{decidedTotal}
        </button>
      ) : null}
    </>
  );

  return (
    <section aria-busy={busy} className="bg-raised relative py-2.5 pr-3 pl-[15px]" ref={face}>
      {/* полоса палитры канала 3 px */}
      <span aria-hidden className={cn("absolute inset-y-0 left-0 w-[3px]", spec.stripe)} />
      <header className="flex items-center gap-2">
        <Led breathe={busy && pulsing} size={8} tone={lamp} />
        <h3 className="text-ink shrink-0 text-[13px] leading-none font-semibold tracking-[0.04em]">
          {spec.label}
        </h3>
        {shown ? <span className="text-ink-soft shrink-0 font-mono text-[11px]">v{version}</span> : null}
        <span
          className="text-ink-soft ml-auto shrink-0 font-mono text-[10px]"
          title="Темп и тональность партий: сессия движка, пока её нет — Loop X-Ray"
        >
          {musicContext ? describeContext(musicContext) : "— BPM"}
        </span>
      </header>

      {acceptedAside.length > 0 ? (
        <p className="text-ink-soft mt-1 text-[11px]">
          в сессии:{" "}
          {acceptedAside
            .map((v) => `v${v.suggestion.version}${v.tracks ? ` · ${v.tracks}` : ""}`)
            .join(", ")}
        </p>
      ) : null}

      {error ? (
        <Notice className="mt-2 text-xs" role="alert" tone="error">
          <p className="text-error">
            {errorHeadline}: <span className="text-ink break-words">{error.text}</span>
          </p>
          <div className="flex flex-wrap gap-1.5">
            <Button onClick={() => void retryChannel(part)} size="xs" variant="outline">
              Повторить
            </Button>
            {/* accept при спящем хосте: повтор упадёт снова — ведём в S0 (каталог §6) */}
            {error.retry.kind === "accept" && !engineUp ? (
              <Button onClick={() => setEngineOverlay(true)} size="xs" variant="outline">
                Разбудить движок
              </Button>
            ) : null}
          </div>
        </Notice>
      ) : null}

      {shown ? (
        <div className="mt-2 flex flex-col gap-1.5">
          <GhostPreview color={spec.color} key={version} notes={shown.suggestion.notes} />
          <p className="text-ink line-clamp-1 text-xs leading-snug" title={shown.suggestion.rationale}>
            {shown.suggestion.rationale}
          </p>
          <div className="text-ink-soft flex min-w-0 items-center gap-2 text-[11px]">
            <Confidence className="shrink-0" value={shown.suggestion.confidence} />
            <span className="min-w-0 truncate font-mono" title={shown.suggestion.source_tool}>
              {shown.suggestion.source_tool}
            </span>
          </div>
          {diff ? <p className="text-ink-soft text-[11px]">изменено: {diff}</p> : null}
          <ParamChips chips={chips} disabled={busy || !hasContext} onChange={changeChip} part={part} />
          <VersionHistory
            active={version}
            onSelect={(v) => selectChannelVersion(part, v)}
            pinned={channel.selectedVersion !== null}
            versions={channel.versions}
          />
          <SuggestionActions
            accept={accept}
            aside={asideLinks}
            busy={busy}
            decided={decidedBadge}
            play={play}
            playing={playing}
            regenerate={again}
            reject={reject}
          />
        </div>
      ) : (
        <div className="mt-2 flex flex-col gap-2">
          <Button
            className="w-full justify-start"
            disabled={!hasContext || busy}
            onClick={() => void regenerate(part, chips)}
            size="sm"
            title={hasContext ? undefined : NO_CONTEXT}
          >
            <Plus />
            {busy ? `Генерирую ${spec.accusative}…` : `Сгенерировать ${spec.label.toLowerCase()}`}
          </Button>
          <p className="text-ink-soft text-xs leading-snug">{spec.hint}</p>
          <ParamChips chips={chips} disabled={busy || !hasContext} onChange={changeChip} part={part} />
        </div>
      )}
    </section>
  );
}
