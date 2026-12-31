/**
 * S2 · Loop X-Ray (спека §2 S2) — «событие доверия»: что за луп. Строки
 * TEMPO / KEY / LOUDNESS / СПЕКТР / РИТМ — проекция XRayReport; уверенность
 * ниже порога — блёклая шкала и янтарная метка (низкую объясняют, а не
 * цитируют).
 *
 * Сегментные метры (дизайн-язык §3): каждая метрика — гравировка caps, mono-
 * значение и ряд из 12 сегментов; уверенность — мини-шкала 10 сегментов;
 * развилка темпа — тумблер с рычагом. Метр — носитель числа, что стоит рядом.
 *
 * Необязательные поля отчёта рисуют контролы, только когда пришли: bpm_alt —
 * выбор гипотезы темпа, key_relative — бейдж параллельной тональности.
 *
 * «Применить к сессии» — единственное, что панель меняет в движке, и только
 * по нажатию: автоприменения нет никогда (правило 4 шины). В сессию уходит
 * выбранная гипотеза темпа.
 */
import type { ReactNode } from "react";
import { ArrowRight } from "lucide-react";
import { useCockpit } from "@/store/cockpit";
import { describeContext, stripKeyMarker } from "@/lib/parts";
import { VOLATILE, basenameOf } from "@/lib/launch";
import {
  LOW_CONFIDENCE,
  LOUDNESS_METER,
  PEAK_OVERLOAD_DBTP,
  TEMPO_METER,
  adoptState,
  bandBars,
  meterLevel,
  platformGap,
  tempoAltHint,
} from "@/lib/xray";
import { fmt, pct, signed } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Caps } from "@/components/hw/caps";
import { KeyTurn } from "@/components/hw/key-turn";
import { Led } from "@/components/hw/led";
import { Empty } from "@/components/hw/empty";
import { Notice } from "@/components/hw/notice";
import { Seam } from "@/components/hw/seam";
import { SegmentRow } from "@/components/hw/segments";
import { BandBars } from "@/components/cockpit/band-bars";
import { Confidence } from "@/components/cockpit/confidence";
import { Segmented } from "@/components/cockpit/segmented";
import { PanelSkeleton } from "@/components/cockpit/panel-skeleton";
import { ReferenceLine } from "@/components/cockpit/reference-line";
import { cn } from "@/lib/utils";

/** Плотность событий выше этой считает «плотным» ритмом и упирается в край шкалы. */
const DENSITY_FULL = 8;

const SPOTIFY_LABEL = "Spotify −14";

function Row({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="py-1.5">
      <Caps>{title}</Caps>
      {children}
    </section>
  );
}

function Value({ children, low = false }: { children: ReactNode; low?: boolean }) {
  return <span className={cn("font-mono text-xl leading-tight", low && "text-warn")}>{children}</span>;
}

const unit = "text-ink-soft text-xs";

const XRAY_ROWS = ["Темп", "Тональность", "Громкость", "Спектр", "Ритм"];

export function XRayPanel() {
  const {
    xray,
    xrayError,
    analyzing,
    loopFile,
    busState,
    hostStatus,
    selectedBpm,
    selectBpm,
    adopting,
    adoptLoop,
    retryAnalyze,
    dismissXrayError,
    requestRackFocus,
    loopReference,
    launch,
  } = useCockpit();

  // правило 1 шины: файл вне песочницы — C5, копия в workspace
  const outsideWorkspace = /вне workspace/.test(xrayError ?? "");
  const errorStrip = xrayError ? (
    <Notice className="mb-2 text-xs" role="alert" tone="error">
      {!xray ? <p className="text-ink mb-0.5 font-medium">Анализ не удался</p> : null}
      <p className="text-error break-words">{xrayError}</p>
      <div className="flex flex-wrap gap-1.5">
        <Button
          onClick={() => void retryAnalyze(outsideWorkspace || undefined)}
          size="xs"
          variant="outline"
        >
          {outsideWorkspace ? "Поместить в workspace и анализировать" : "Повторить"}
        </Button>
        <Button onClick={dismissXrayError} size="xs" variant="ghost">
          убрать
        </Button>
      </div>
    </Notice>
  ) : null;

  if (analyzing && !xray) return <PanelSkeleton label="Слушаю луп" rows={XRAY_ROWS} />;
  if (!xray) {
    // отчёта нет — в центре стоит зона броска, и ошибку с кнопками показывает она;
    // полоса выше нужна только когда отчёт на экране и зоны в центре нет.
    // После рестарта отчёт потерян, а эталон мог пережить его одним путём
    // (ui-v04-spec §1.4): «лупа ещё нет» о таком проекте — неправда
    const reference = loopReference ? basenameOf(loopReference.loop_path) : null;
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex flex-1 flex-col items-center justify-center gap-2 p-4 text-center">
          <Empty>{reference ? "X-Ray этого запуска ещё нет" : "Лупа ещё нет"}</Empty>
          <p className="text-ink-soft text-xs leading-snug">
            {reference
              ? "Отчёт не переживает перезапуск окна: эталон помнит только путь к лупу."
              : "Перетащи WAV/FLAC в центр окна — здесь появится разбор: темп, тональность, громкость и спектр."}
          </p>
          <ReferenceLine lost={launch === "resumed" ? VOLATILE.referenceLost : null} />
          {xrayError ? (
            <p className="text-ink-soft text-xs leading-snug">
              Прошлая попытка не удалась — ошибка и кнопки в центре окна.
            </p>
          ) : null}
        </div>
      </div>
    );
  }

  const chosenBpm = selectedBpm ?? xray.bpm;
  const lowTempo = xray.bpm_confidence < LOW_CONFIDENCE;
  const lowKey = xray.key_confidence < LOW_CONFIDENCE;
  const state = adoptState(busState, chosenBpm, xray.key);
  const engineUp = hostStatus === "up";
  const applied = state === "applied";
  const bars = bandBars(xray.bands);
  const altHint = xray.bpm_alt !== null ? tempoAltHint(xray.bpm, xray.bpm_alt) : null;
  // пик на нуле и выше — перегруз: последний сегмент метра громкости оранжевый
  const clipping = xray.true_peak >= PEAK_OVERLOAD_DBTP;
  const sessionTempo = busState?.tempo ?? null;
  const sessionLine =
    busState?.key_marker != null
      ? describeContext({
          bpm: sessionTempo,
          key: stripKeyMarker(busState.key_marker),
          source: "session",
        })
      : null;

  // что применит кнопка и почему сессия сейчас другая
  let note: ReactNode = null;
  if (applied) {
    note = (
      <p className="text-ok flex items-center gap-1.5 text-[11px] leading-snug">
        <Led size={6} tone="ok" />
        В сессии: {fmt(sessionTempo ?? chosenBpm, 1)} BPM · {xray.key}
      </p>
    );
  } else if (state === "different") {
    note = (
      <p className="text-warn text-[11px] leading-snug">
        В сессии другие настройки ({sessionLine}) — без применения партии лягут по ним.
      </p>
    );
  } else if (sessionTempo !== null && Math.abs(sessionTempo - chosenBpm) >= 0.05) {
    note = (
      <p className="text-ink-soft text-[11px] leading-snug">
        Сессия на {fmt(sessionTempo, 1)} BPM: примени настройки лупа, иначе партии
        посчитаются по её темпу.
      </p>
    );
  }
  // низкая уверенность темпа — повод проверить до применения; после него не актуальна
  if (lowTempo && !applied) {
    note = (
      <>
        {note}
        <p className="text-warn text-[11px] leading-snug">
          Темп определён на {pct(xray.bpm_confidence)} — сверь на слух
        </p>
      </>
    );
  }

  const adoptTitle = applied
    ? "Сессия уже на этих настройках"
    : hostStatus === "waking"
      ? "Движок прогревается"
      : !engineUp
        ? "Движок спит — настройки лупа применить нельзя"
        : `Темп сессии → ${fmt(chosenBpm, 1)} BPM и key-маркер «${xray.key}»`;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* pr-1.5: полоса прокрутки окна — накладная, без запаса она лежит на правых значениях */}
      <div className="min-h-0 flex-1 overflow-y-auto pr-1.5">
        {errorStrip}
        <p
          className="text-ink-soft flex items-center gap-1.5 truncate font-mono text-[11px]"
          title={loopFile?.path ?? undefined}
        >
          {loopFile?.name ?? "луп"}
          {analyzing ? (
            <span className="text-ink-soft flex items-center gap-1.5">
              <Led breathe size={6} tone="signal" />
              слушаю луп…
            </span>
          ) : null}
        </p>

        <Row title="Темп">
          <div className="mt-1 flex items-center justify-between gap-2">
            <Value low={lowTempo}>
              {fmt(chosenBpm, 1)} <span className={unit}>BPM</span>
            </Value>
            <Confidence value={xray.bpm_confidence} title="уверенность темпа" />
          </div>
          <SegmentRow
            className="mt-1.5 h-1.5"
            label={`темп на шкале: ${fmt(chosenBpm, 1)} из ${fmt(TEMPO_METER.low, 0)}–${fmt(TEMPO_METER.high, 0)}`}
            value={meterLevel(chosenBpm, TEMPO_METER.low, TEMPO_METER.high)}
          />
          {xray.bpm_alt !== null ? (
            <Segmented
              className="mt-1.5"
              label="Гипотеза темпа"
              onChange={(bpm) => selectBpm(bpm === xray.bpm ? null : bpm)}
              options={[
                { value: xray.bpm, label: fmt(xray.bpm, 1), title: "основная гипотеза" },
                {
                  value: xray.bpm_alt,
                  label: altHint ? (
                    <span className="flex flex-col leading-tight">
                      <span>{fmt(xray.bpm_alt, 1)}</span>
                      <span className="text-ink-soft text-[10px]">{altHint}</span>
                    </span>
                  ) : (
                    fmt(xray.bpm_alt, 1)
                  ),
                  title: "альтернативная гипотеза анализатора",
                },
              ]}
              value={chosenBpm}
            />
          ) : null}
        </Row>

        <Row title="Тональность">
          <div className="mt-1 flex items-center justify-between gap-2">
            <Value low={lowKey}>{xray.key}</Value>
            <Confidence value={xray.key_confidence} title="уверенность тональности" />
          </div>
          {xray.key_relative ? (
            <Badge
              className="mt-1 gap-1 font-normal"
              title="Параллельная тональность: те же ноты, другой центр — Self-Check засчитывает обе"
              variant="outline"
            >
              ≡ {xray.key_relative} <span className="text-ink-soft">(отн.)</span>
            </Badge>
          ) : null}
          {lowKey ? (
            <p className="text-warn mt-1 text-[11px] leading-snug">
              Тональность определена на {pct(xray.key_confidence)} — проверь на слух.
            </p>
          ) : null}
        </Row>

        <Row title="Громкость">
          <div className="mt-1 flex items-baseline justify-between gap-2">
            <Value>
              {fmt(xray.lufs, 1)} <span className={unit}>LUFS</span>
            </Value>
            <span className="text-ink-soft flex items-center gap-1.5 font-mono text-xs">
              {clipping ? <Led label="перегруз: пик на 0 dBTP" size={6} tone="error" /> : null}
              пик {fmt(xray.true_peak, 1)} dBTP
            </span>
          </div>
          <SegmentRow
            className="mt-1.5 h-1.5"
            hot={clipping}
            label={`громкость на шкале: ${fmt(xray.lufs, 1)} LUFS из ${fmt(LOUDNESS_METER.low, 0)}…${fmt(LOUDNESS_METER.high, 0)}`}
            value={meterLevel(xray.lufs, LOUDNESS_METER.low, LOUDNESS_METER.high)}
          />
          <p className="text-ink-soft mt-1 text-xs">
            до {SPOTIFY_LABEL}: <span className="text-ink font-mono">{signed(platformGap(xray.lufs, "spotify"))} dB</span>
          </p>
        </Row>

        <Row title="Спектр">
          <div className="mt-1">
            <BandBars bars={bars} label="Спектр лупа по полосам" />
          </div>
        </Row>

        <Row title="Ритм">
          {xray.onset_density !== null ? (
            <>
              <div className="mt-1 flex items-baseline justify-between gap-2">
                <Value>
                  {fmt(xray.onset_density, 2)} <span className={unit}>событий/с</span>
                </Value>
                <span className="text-ink-soft text-[11px]">плотность</span>
              </div>
              <SegmentRow
                className="mt-1.5 h-1.5"
                label={`плотность ритма: ${fmt(xray.onset_density, 2)} событий в секунду, полная шкала ${DENSITY_FULL}`}
                value={Math.min(1, xray.onset_density / DENSITY_FULL)}
              />
            </>
          ) : (
            <p className="text-ink-soft mt-1 text-xs">Плотность событий не измерена</p>
          )}
        </Row>
      </div>

      <Seam className="mt-2" />
      <div className="flex shrink-0 items-start gap-3 pt-2">
        {/* заметки о сессии и путь к каналам — слева; ключ-поворот (§4.2) — справа:
            низ панели не растёт */}
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          {note ? <div className="flex flex-col gap-0.5">{note}</div> : null}
          <Button
            onClick={requestRackFocus}
            size="sm"
            title="Каналы уже знают темп и тональность лупа"
            variant="outline"
          >
            К каналам
            <ArrowRight />
          </Button>
        </div>
        <KeyTurn
          busy={adopting}
          disabled={applied || !engineUp || adopting}
          name={applied ? "Применено к сессии" : adopting ? "Применяю…" : "Применить к сессии"}
          onClick={() => void adoptLoop(chosenBpm, xray.key)}
          on={applied}
          title={adoptTitle}
        />
      </div>
    </div>
  );
}
