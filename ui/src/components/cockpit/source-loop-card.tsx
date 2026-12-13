/**
 * S3 · SourceLoopCard — четвёртый канал: сам луп, референс под замком, не
 * трогаем.
 * Семплов в UI нет (никакого DSP во фронте) — карточка показывает имя файла
 * и сводку Loop X-Ray. Она же принимает другой луп, когда центр занят.
 *
 * Модуль колонки (дизайн-язык §3): полоса слева — графит, референс не партия;
 * над лотком несут другой луп — лицо подсвечивается.
 */
import { useCallback, useRef } from "react";
import { Lock } from "lucide-react";
import { useCockpit } from "@/store/cockpit";
import { fmt } from "@/lib/format";
import { basenameOf } from "@/lib/launch";
import { resolveDropPath, useFileDrop, type DroppedFile } from "@/lib/use-file-drop";
import { Caps } from "@/components/hw/caps";
import { cn } from "@/lib/utils";

export function SourceLoopCard() {
  const { loopFile, xray, analyzing, analyzeLoop, loopReference } = useCockpit();
  const ref = useRef<HTMLElement>(null);
  // эталон пережил рестарт (loop_ref.json), а X-Ray — нет: карточка не говорит
  // «лупа нет» о лупе, который в проекте есть
  const referenceName = loopReference ? basenameOf(loopReference.loop_path) : null;

  const onDrop = useCallback(
    (file: DroppedFile) => {
      const path = resolveDropPath(file);
      if (path) void analyzeLoop(path);
    },
    [analyzeLoop],
  );
  const { dragOver, html5 } = useFileDrop(ref, onDrop);

  return (
    <section
      {...html5}
      aria-label="Source Loop — референс"
      className={cn(
        "relative py-2.5 pr-3 pl-[15px] transition-colors duration-[90ms]",
        dragOver ? "bg-ink/10" : "bg-surface",
      )}
      ref={ref}
      title="Референс: перетащи сюда другой луп — X-Ray пересоберётся"
    >
      <span aria-hidden className="absolute inset-y-0 left-0 w-[3px] bg-ink-soft" />
      <header className="flex items-center gap-2">
        <Lock aria-hidden className="text-ink-soft size-3.5" />
        <h3 className="text-ink text-[13px] leading-none font-semibold tracking-[0.04em]">Source Loop</h3>
        <Caps className="ml-auto text-[10px]">референс</Caps>
      </header>
      {xray && loopFile ? (
        <>
          <p className="text-ink mt-1 truncate font-mono text-[11px]" title={loopFile.path}>
            {loopFile.name}
          </p>
          <p className="text-ink-soft mt-0.5 font-mono text-[11px]">
            {fmt(xray.bpm)} BPM · {xray.key} · {fmt(xray.lufs)} LUFS
          </p>
        </>
      ) : (
        <p className="text-ink-soft mt-1 text-xs leading-snug">
          {analyzing
            ? "Слушаю луп…"
            : referenceName
              ? <>
                  Эталон прошлого запуска:{" "}
                  <span className="text-ink font-mono break-all">{referenceName}</span>{" "}
                  — X-Ray пересоберётся по «переанализировать» в Миксе или Self-Check
                </>
              : "Лупа ещё нет — перетащи WAV/FLAC, появится X-Ray"}
        </p>
      )}
    </section>
  );
}
