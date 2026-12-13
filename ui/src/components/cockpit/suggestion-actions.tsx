/**
 * SuggestionActions — жесты канала: [прослушать] [перегенерировать] [принять]
 * [отклонить] (спека S3). Выключенная кнопка говорит причину в подсказке, а
 * не «недоступно»: прослушивание — только отрендеренный WAV (никакого DSP в
 * UI), решение — только для актуальной версии; у решённой версии на их месте
 * стоит бейдж решения.
 *
 * Ряд клавиш с ходом (дизайн-язык §3): «принять» — с оранжевой кромкой слева
 * (решение ИИ принял человек), «отклонить» — нейтральный графит.
 */
import type { ReactNode } from "react";
import { Check, Play, RotateCw, Square, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface ChannelAction {
  enabled: boolean;
  title: string;
  run: () => void;
}

export function SuggestionActions({
  busy,
  playing,
  play,
  regenerate,
  accept,
  reject,
  decided,
  aside,
}: {
  busy: boolean;
  /** Играет превью этой версии — клавишка прослушивания становится «остановить». */
  playing: boolean;
  play: ChannelAction;
  regenerate: ChannelAction;
  accept: ChannelAction;
  reject: ChannelAction;
  /**
   * Бейдж решения показанной версии («в сессии» / «отклонено»). Решённую
   * версию решить второй раз нельзя: бейдж стоит на месте клавиш решения, и
   * карточка не меняет высоту, когда решение принято.
   */
  decided?: ReactNode;
  /** Ссылки канала («Микс», «1/1») — правый край ряда. */
  aside?: ReactNode;
}) {
  // подсказка висит на обёртке: у выключенной кнопки она тоже видна
  const icon = (
    action: ChannelAction,
    glyph: ReactNode,
    label: string,
    { pressed = false, signal = false }: { pressed?: boolean; signal?: boolean } = {},
  ) => (
    <span className="inline-flex" title={action.title}>
      <Button
        aria-label={label}
        aria-pressed={pressed || undefined}
        className={cn(pressed && "border-ink bg-sunken")}
        disabled={busy || !action.enabled}
        onClick={action.run}
        size="icon-xs"
        variant={signal ? "signal" : "outline"}
      >
        {glyph}
      </Button>
    </span>
  );
  return (
    <div className="flex items-center gap-1">
      {icon(
        play,
        playing ? <Square /> : <Play />,
        playing ? "Остановить превью" : "Прослушать превью",
        { pressed: playing },
      )}
      {icon(regenerate, <RotateCw />, "Перегенерировать")}
      {decided ?? (
        <>
          {icon(accept, <Check />, "Принять в сессию", { signal: true })}
          {icon(reject, <X />, "Отклонить")}
        </>
      )}
      {aside ? <span className="ml-auto flex items-center gap-2">{aside}</span> : null}
    </div>
  );
}
