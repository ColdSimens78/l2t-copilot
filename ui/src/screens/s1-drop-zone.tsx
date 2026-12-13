/**
 * S1 · Пустой проект / Drop лупа (спека §2 S1): empty / analyzing / error.
 * Drop абсолютного пути → analyze_loop {path}; файл вне workspace → C5
 * copy_into_workspace (флаг включён контрактом v0.2).
 *
 * Приёмный лоток (дизайн-язык §3): гравированное гнездо «LOOP IN», внутри —
 * лицо модуля; анализ — сегментная строка «чтение»: ряд дышит, доли у чтения
 * нет и выдумывать её нечего.
 *
 * [Выбрать файл]: диалог ОС — с плагином dialog (пока не подключён);
 * в браузере кнопка подставляет демо-путь мока, в окне её нет — там файл
 * несут из менеджера перетаскиванием (lib/use-file-drop.ts).
 */
import { useCallback, useRef } from "react";
import { FileAudio } from "lucide-react";

import { adapterMode } from "@/ipc/api";
import { freshProjectText } from "@/lib/launch";
import { useCockpit } from "@/store/cockpit";
import { Button } from "@/components/ui/button";
import { Empty } from "@/components/hw/empty";
import { Notice } from "@/components/hw/notice";
import { SegmentRow } from "@/components/hw/segments";
import { Tray } from "@/components/hw/tray";
import { resolveDropPath, useFileDrop, type DroppedFile } from "@/lib/use-file-drop";

const DEMO_LOOP = "~/music-workspace/loop_am90.wav";
const OUTSIDE_LOOP = "~/Downloads/loop_am90.wav";

export function DropZone() {
  const { analyzing, xrayError, analyzeLoop, retryAnalyze, dismissXrayError, sessionInfo, launch } =
    useCockpit();
  const zoneRef = useRef<HTMLDivElement>(null);
  // пустой проект называется пустым (ui-v04-spec §1.3): сессия окна уже есть
  // на диске или родится с первым действием — как ответил шелл
  const fresh = launch === "fresh" ? freshProjectText(sessionInfo) : null;

  const drop = useCallback(
    (file: DroppedFile) => {
      const path = resolveDropPath(file);
      if (path) void analyzeLoop(path);
    },
    [analyzeLoop],
  );
  // fallback: дроп мимо всех зон окна считается дропом лупа
  const { dragOver, html5 } = useFileDrop(zoneRef, drop, { fallback: true });

  // правило 1 шины: файл вне песочницы → C5, копия в workspace
  const outsideWorkspace = /вне workspace/.test(xrayError ?? "");

  return (
    <div className="flex flex-1 items-center justify-center p-6">
      <Tray
        {...html5}
        active={dragOver}
        className="w-full max-w-xl"
        label="loop in"
        name="Зона перетаскивания лупа"
        ref={zoneRef}
      >
        {analyzing ? (
          <div aria-label="Слушаю луп" className="flex flex-col items-center gap-3" role="status">
            <Empty caps={null}>Слушаю луп…</Empty>
            <SegmentRow className="h-2 w-44" live value={1} />
          </div>
        ) : xrayError ? (
          <div className="flex flex-col gap-3">
            <Notice role="alert" tone="error">
              <p className="text-error break-words text-left">{xrayError}</p>
            </Notice>
            <div className="flex flex-wrap justify-center gap-2">
              {outsideWorkspace ? (
                <Button onClick={() => void retryAnalyze(true)} size="sm">
                  Поместить в workspace и анализировать
                </Button>
              ) : (
                <Button onClick={() => void retryAnalyze()} size="sm">
                  Повторить
                </Button>
              )}
              <Button onClick={dismissXrayError} size="sm" variant="ghost">
                убрать
              </Button>
            </div>
          </div>
        ) : (
          <div className="flex flex-col items-center gap-2">
            <FileAudio aria-hidden className="text-ink-soft mb-1 size-8" strokeWidth={1.5} />
            <Empty caps={null}>Перетащи WAV/FLAC сюда</Empty>
            <p className="text-ink-soft text-xs">
              Loop X-Ray расскажет: темп, тональность, чего лупу не хватает.
            </p>
            {fresh ? (
              <p className="text-ink-soft text-[11px]" data-launch="fresh">
                {fresh}
              </p>
            ) : null}
            {adapterMode === "mock" ? (
              <div className="mt-1 flex flex-wrap justify-center gap-2">
                <Button onClick={() => void analyzeLoop(DEMO_LOOP)} size="sm">
                  Выбрать файл
                </Button>
                <Button onClick={() => void analyzeLoop(OUTSIDE_LOOP)} size="sm" variant="ghost">
                  пример: вне workspace (C5)
                </Button>
              </div>
            ) : (
              <p className="text-ink-soft text-[11px]">
                файл — из менеджера файлов; диалог выбора появится с плагином dialog
              </p>
            )}
          </div>
        )}
      </Tray>
    </div>
  );
}
