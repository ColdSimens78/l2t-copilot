/**
 * AI Dock (спека §3): постоянная нижняя строка, единственное место «подожди».
 * pending виден только после 300 мс (трёхуровневая индикация USER FLOW);
 * дольше 10 с — честная подпись, история — в drawer. [отменить] v0 =
 * «отменить показ». Претендовать на фокус окна НЕ должен (Tauri #11814 —
 * проектируем без no-focus требований).
 *
 * Статусная строка прибора (дизайн-язык §3): тёмная дисплей-полоса 48 px,
 * mono; статус несёт LED-точка операции — работающий ИИ дышит оранжевым,
 * таймаут — янтарная, ошибка — красная, готово — зелёная; глифов в строке нет.
 */
import { useEffect, useState } from "react";

import { useCockpit } from "@/store/cockpit";
import { DISPLAY_SEMANTICS } from "@/lib/display-semantics";
import { Led, type LedTone } from "@/components/hw/led";
import { Button } from "@/components/ui/button";

const PENDING_DELAY = 300;
const LONG_PENDING = 10_000;

export function AiDock() {
  const { dockPending, dockLine, dockBackground, dismissDock } = useCockpit();
  const [now, setNow] = useState(() => Date.now());

  // перерисовка раз в секунду: pending старше 10 с остаётся в dock до итога
  useEffect(() => {
    if (!dockPending && !dockLine) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [dockPending, dockLine]);

  const pendingVisible = dockPending !== null && now - dockPending.sinceTs >= PENDING_DELAY;
  const longPending = pendingVisible && now - dockPending!.sinceTs > LONG_PENDING;

  const icon = pendingVisible ? "pending" : (dockLine?.icon ?? null);
  const text = pendingVisible
    ? longPending
      ? `${dockPending!.tool}: ${dockPending!.command} — дольше 10 с; история в drawer`
      : dockPending!.text
    : (dockLine?.text ?? "ИИ: ожидание — ручной режим");
  const tone: LedTone =
    icon === "pending"
      ? "signal"
      : icon === "ok" || icon === "inspect"
        ? "ok"
        : icon === "timeout"
          ? "warn"
          : icon === "error"
            ? "error"
            : "off";

  return (
    <footer
      aria-live="polite"
      className="bg-display text-display-text flex h-12 shrink-0 items-center gap-2.5 border-t border-ink px-3.5 font-mono text-xs"
      style={DISPLAY_SEMANTICS}
    >
      <Led breathe={icon === "pending"} label={pendingVisible ? "ИИ работает" : undefined} size={7} tone={tone} />
      <span className="min-w-0 flex-1 truncate" title={text}>
        {text}
      </span>
      {dockBackground > 0 ? <span className="text-display-muted">фоновых: {dockBackground}</span> : null}
      {pendingVisible || dockLine ? (
        <Button onClick={dismissDock} size="xs" variant="display">
          отменить показ
        </Button>
      ) : null}
    </footer>
  );
}
