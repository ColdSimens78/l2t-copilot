/**
 * S3 · Channel Rack (StagingPanel, спека §1/S3): 3 генератора = 3 канала +
 * Source Loop как четвёртый, референс. Темп и тональность каналов — сессия
 * движка, пока она их не приняла — Loop X-Ray. «Принять всё готовое» —
 * единственная кнопка панели, меняющая DAW-сессию сразу для всех каналов.
 *
 * Колонка корпуса (дизайн-язык §1.1, §3): шапка-гравировка на шве, ниже —
 * модули каналов, разделённые швами; свет ловит лицо каждого модуля.
 */
import { Fragment, type CSSProperties } from "react";
import { Download } from "lucide-react";
import type { PartId } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { PART_ORDER, describeContext } from "@/lib/parts";
import { useSpecular } from "@/lib/use-specular";
import { Seam } from "@/components/hw/seam";
import { Button } from "@/components/ui/button";
import { PartChannel } from "@/components/cockpit/part-channel";
import { SourceLoopCard } from "@/components/cockpit/source-loop-card";

/**
 * Низ списка модулей тает: за краем rack'а видно, что список продолжается.
 * Полоса прокрутки окна — накладная и сама не видна, а на стартовом размере
 * окна три канала + Source Loop в высоту не помещаются. Когда список короткий,
 * маска ложится на пустой нижний запас и ничего не прячет; внизу прокрутки
 * последний модуль целиком над запасом.
 */
const SCROLL_FADE: CSSProperties = {
  paddingBottom: "1.5rem",
  WebkitMaskImage: "linear-gradient(to bottom, black calc(100% - 1.5rem), transparent)",
  maskImage: "linear-gradient(to bottom, black calc(100% - 1.5rem), transparent)",
};

export function ChannelRack() {
  const { musicContext, rackFocusAt, acceptAllReady, channels, hostStatus } = useCockpit();
  // свет на рейке и полке — некликабельные поверхности (§8.3)
  const face = useSpecular<HTMLElement>();
  const engineUp = hostStatus === "up";

  const ready = PART_ORDER.filter((part: PartId) => {
    const last = channels[part].versions.at(-1);
    return last !== undefined && !last.decision;
  }).length;
  const context = musicContext
    ? `${describeContext(musicContext)} · ${musicContext.source === "session" ? "сессия" : "X-Ray"}`
    : "— BPM";

  return (
    <section
      aria-label="Channel Rack"
      className="relative flex min-h-0 flex-col border-r border-ink bg-surface"
      ref={face}
    >
      {/* навигация из Loop X-Ray («К каналам»): короткая обводка колонки */}
      {rackFocusAt !== 0 ? (
        <span
          aria-hidden
          className="animate-rack-focus pointer-events-none absolute inset-0 z-10 motion-reduce:hidden"
          key={rackFocusAt}
        />
      ) : null}
      <header className="flex h-9 shrink-0 items-center justify-between gap-2 border-b border-seam-dark pr-3 pl-3 shadow-[0_1px_0_var(--seam-light)]">
        <h2 className="text-[13px] leading-none font-semibold text-ink">Channel Rack</h2>
        <span
          className="font-mono text-[10px] leading-none text-ink-soft truncate"
          title={
            musicContext?.source === "session"
              ? "Темп и тональность — из сессии движка (источник истины)"
              : "Темп и тональность — из Loop X-Ray: сессия их ещё не приняла"
          }
        >
          {context}
        </span>
      </header>
      <div
        className="flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden"
        style={SCROLL_FADE}
      >
        {PART_ORDER.map((part, at) => (
          <Fragment key={part}>
            {at > 0 ? <Seam /> : null}
            <PartChannel part={part} />
          </Fragment>
        ))}
        <Seam />
        <SourceLoopCard />
      </div>
      <div className="shrink-0 border-t border-seam-dark px-3 py-2.5 shadow-[inset_0_1px_0_var(--seam-light)]">
        <Button
          className="w-full"
          disabled={ready === 0 || !engineUp}
          onClick={() => void acceptAllReady()}
          size="sm"
          title={
            ready === 0
              ? "Нечего принимать: актуальные версии либо не созданы, либо уже решены"
              : !engineUp
                ? "Движок спит — сначала подними его"
                : "По одному accept_part на каждый канал с нерешённой версией"
          }
          variant="secondary"
        >
          <Download />
          Принять всё готовое{ready > 0 ? ` (${ready})` : ""}
        </Button>
      </div>
    </section>
  );
}
