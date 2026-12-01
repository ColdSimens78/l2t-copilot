/**
 * Заглушка вкладки [Статистика] — панель Acceptance Rate (C7) приходит
 * следующим заходом; вкладка уже в тумблере, чтобы каркас не переделывать
 * (паттерн этапности S6 → ui-screens-v0).
 */
export function AcceptancePanel() {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-4 text-center">
      <p className="text-card-foreground text-sm">Статистика решений — следующий заход</p>
      <p className="text-muted-foreground text-xs leading-snug">
        Доля оставленных партий (Acceptance Rate) и лента версий по каналам.
      </p>
    </div>
  );
}
