/**
 * S0 · «Разбудить движок» (спека §S0) — оверлей, пока engine ≠ up: что ждёт
 * кокпит и что работает без движка. Показывается сам, если движок не поднялся
 * за мгновение (в окне up приходит сразу — оверлея нет), и по запросу: лампа
 * движка в TopBar, [Разбудить] в Playlist, error-состояние канала.
 *
 * Кнопки — ровно то, что есть в контракте. [Починить за меня] = wake-цикл
 * ядра (поднять → подождать → retry): команды wake в контракте v0.3 нет, метод
 * адаптера optional — без него кнопка выключена и говорит почему. [Проверить
 * снова] = pull get_bus_state; пока движок прогревается, store опрашивает состояние
 * сам — шелл присылает host_status только при старте. [Продолжить без движка] =
 * закрыть оверлей: анализ и генерация работают без DAW. Номер попытки ядро не
 * отдаёт (только host_status) — строку «повтор 2/5» из спеки не выдумываем.
 *
 * «Прогрев прибора» (дизайн-язык §3): янтарная LED, сегментная полоса и mono-
 * строка с прошедшим временем — только то, что окно знает само.
 */
import { useCallback, useEffect, useState } from "react";
import { useApi } from "@/ipc/api";
import { useCockpit } from "@/store/cockpit";
import { Led } from "@/components/hw/led";
import { SegmentRow } from "@/components/hw/segments";
import { Button } from "@/components/ui/button";
import { fmt } from "@/lib/format";
import { cn } from "@/lib/utils";

/** Движок может просыпаться дольше — на старте окна up приходит за десятки мс, оверлей не должен мигнуть. */
const SHOW_DELAY_MS = 600;
/** Ожидание прогрева, из которого считается заполнение полосы. */
const WARMUP_MS = 8_000;

export function EngineOverlay() {
  const {
    hostStatus,
    engineOverlay,
    setEngineOverlay,
    refreshBusState,
    warmingQuiet,
    engineWakingSince,
  } = useCockpit();
  const wake = useApi().wakeEngine;
  const notUp = hostStatus !== "up";
  const waking = hostStatus === "waking";
  const [shown, setShown] = useState(false);
  const [dismissed, setDismissed] = useState(false);

  // последний статус, который видел предыдущий рендер
  const [seen, setSeen] = useState(hostStatus);

  // Поднявшийся движок начинает новый эпизод: авто-показ снова с задержкой,
  // «отмена» снята. Правка своего состояния во время рендера по смене статуса —
  // без лишнего прохода effect'а.
  if (seen !== hostStatus) {
    setSeen(hostStatus);
    if (!notUp) {
      setShown(false);
      setDismissed(false);
    }
  }

  // авто-показ с задержкой: на старте окна up приходит за десятки мс — оверлей не мигнет
  useEffect(() => {
    if (!notUp) return;
    const timer = window.setTimeout(() => setShown(true), SHOW_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [notUp]);

  // стартовый прогрев с опознанной сессией (ui-v04-spec §1.3): окно показывает
  // восстановление, оверлей не всплывает сам — но только пока прогрев не
  // затянулся; лампа движка в TopBar открывает его и раньше
  const open = notUp && (engineOverlay || (shown && !dismissed && !warmingQuiet));

  // «отмена» держится, пока движок не поднимется: авто-показ не вернёт оверлей
  const close = useCallback(() => {
    setEngineOverlay(false);
    setDismissed(true);
  }, [setEngineOverlay]);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, close]);

  // полоса прогрева живёт, пока открыт оверлей и движок греется
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!open || !waking) return;
    const timer = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(timer);
  }, [open, waking]);

  if (!open) return null;

  const warmElapsed = Math.max(0, now - (engineWakingSince ?? now));

  return (
    <div
      aria-label="Состояние движка"
      aria-modal="true"
      className="fixed inset-0 z-30 flex items-center justify-center bg-ink/40 p-6"
      role="dialog"
    >
      <div className="bg-raised text-ink relative flex w-full max-w-sm flex-col gap-3 rounded border border-ink p-4 pl-5">
        <span
          aria-hidden
          className={cn("absolute inset-y-0 left-0 w-[3px]", waking ? "bg-led-warn" : "bg-led-error")}
        />
        <header className="flex items-center gap-2">
          <Led breathe={waking} size={10} tone={waking ? "warn" : "error"} />
          <h2 className="text-sm leading-none font-semibold">
            {waking ? "Поднимаю движок…" : "Хост не отвечает"}
          </h2>
        </header>

        {waking ? (
          <>
            <SegmentRow
              className="h-3"
              label={`Прогрев: ${fmt(warmElapsed / 1000, 0)} с`}
              value={warmElapsed / WARMUP_MS}
            />
            <p className="font-mono text-xs leading-4 text-ink-soft" data-slot="warmup-line">
              прогрев · {fmt(warmElapsed / 1000, 0)} с
            </p>
            <p className="text-xs leading-snug text-ink-soft">
              Звуковому движку нужно ~8 с на прогрев — кокпит проверит сам. Анализ лупа
              и генерация партий уже работают.
            </p>
          </>
        ) : (
          <>
            <p className="text-xs leading-snug text-ink-soft">
              SoundCraft-движок не подключён. Анализ лупа и генерация партий работают;
              «Применить к сессии» и «Принять» — нет.
            </p>
            <p className="text-[11px] leading-snug text-ink-soft">
              Ядро ищет движок в{" "}
              <span className="font-mono">~/bin/soundcraft-cli</span> (другой путь —
              переменная <span className="font-mono">L2T_SOUNDCRAFT</span>) и подключает
              его при старте кокпита: после исправления перезапусти кокпит.
            </p>
          </>
        )}

        <div className="flex flex-wrap items-center gap-2">
          {waking ? null : (
            <span
              className="inline-flex"
              title={
                wake
                  ? "Wake-цикл ядра: поднять движок → подождать → повтор"
                  : "Команды wake в контракте v0.3 нет — ядро подключает движок только при старте; кнопка появится вместе с командой"
              }
            >
              <Button disabled={!wake} onClick={wake} size="sm">
                Починить за меня
              </Button>
            </span>
          )}
          <Button onClick={() => void refreshBusState()} size="sm" variant="outline">
            Проверить снова
          </Button>
          <Button onClick={close} size="sm" variant="ghost">
            {waking ? "Отмена ожидания" : "Продолжить без движка"}
          </Button>
        </div>
      </div>
    </div>
  );
}
