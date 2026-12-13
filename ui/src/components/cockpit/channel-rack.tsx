/**
 * S3 · Channel Rack (StagingPanel, спека §1/S3): 3 генератора = 3 канала +
 * Source Loop как четвёртый, референс. Темп и тональность каналов — сессия
 * движка, пока она их не приняла — Loop X-Ray. «Принять всё готовое» —
 * единственная кнопка панели, меняющая DAW-сессию сразу для всех каналов.
 *
 * Колонка корпуса (дизайн-язык §1.1): шапка-гравировка на шве, ниже — каналы.
 */
import type { CSSProperties } from "react";
import { Download } from "lucide-react";
import type { PartId } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { PART_ORDER, describeContext } from "@/lib/parts";
import { useSpecular } from "@/lib/use-specular";
import { Button } from "@/components/ui/button";
import { PartChannel } from "@/components/cockpit/part-channel";
import { SourceLoopCard } from "@/components/cockpit/source-loop-card";

/**
 * Низ списка каналов тает: за краем rack'а видно, что список продолжается.
 * Полоса прокрутки окна — накладная и сама не видна, а на стартовом размере
 * окна три карточки + Source Loop в высоту не помещаются. Когда список
 * короткий, маска ложится на пустой нижний запас и ничего не прячет; внизу
 * прокрутки последний канал целиком над запасом.
 */
const SCROLL_FADE: CSSProperties = {
  paddingBottom: "1.5rem",
  WebkitMaskImage: "linear-gradient(to bottom, black calc(100% - 1.5rem), transparent)",
  maskImage: "linear-gradient(to bottom, black calc(100% - 1.5rem), transparent)",
};

export function ChannelRack() {
  const { musicContext, rackFocusAt, acceptAllReady, channels, hostStatus } = useCockpit();
  // свет на лице колонки — некликабельная поверхность (§8.3)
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
      {/* навигация из Loop X-Ray («→ К каналам»): короткая обводка колонки */}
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
        className="mt-3 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto overflow-x-hidden px-3"
        style={SCROLL_FADE}
      >
        {PART_ORDER.map((part) => (
          <PartChannel key={part} part={part} />
        ))}
        <SourceLoopCard />
      </div>
      <Button
        className="mx-3 my-3 w-[calc(100%-1.5rem)] shrink-0"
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
    </section>
  );
}
