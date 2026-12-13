/**
 * S6 · Self-Check (спека §2 S6): светофор «луп → микс». Проверяется файл
 * рендера — принесённый перетаскиванием или сделанный здесь же командой
 * export_track (контракт v0.2.1). Критерии строк UI считает из полей отчёта
 * (тональность, темп, громкость), общий свет — из строк; контрактный verdict
 * показан рядом с ним.
 *
 * Панель ничего не чинит сама: показывает, что разошлось, и ведёт к
 * кандидатам на перегенерацию. Эталон — последний разобранный луп.
 *
 * Приборка (дизайн-язык §3, §4.1): три лампы в ряд — тональность, темп,
 * громкость; строки-вердикты — mono на дисплей-вставке; громкость —
 * стрелочный метр с зонами целей.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowRight, Download, MoveRight, Save } from "lucide-react";
import type { MasterTarget } from "@/types/contract";
import { useCockpit } from "@/store/cockpit";
import { PARTS, PART_ORDER } from "@/lib/parts";
import { resolveDropPath, useFileDrop, type DroppedFile } from "@/lib/use-file-drop";
import { useDelayed } from "@/lib/use-delayed";
import { VOLATILE } from "@/lib/launch";
import { LIGHTS, LIGHT_LABEL } from "@/lib/lights";
import {
  TARGET_TOLERANCE_LU,
  MASTERING_VERDICTS,
  bandDeltas,
  bandsFlat,
  masteringLight,
  mixLufs,
  overallLight,
  platformGap,
  selfCheckRows,
  targetLabel,
} from "@/lib/xray";
import { signed } from "@/lib/format";
import { Button } from "@/components/ui/button";
import { Caps } from "@/components/hw/caps";
import { Display } from "@/components/hw/display";
import { Empty } from "@/components/hw/empty";
import { Led } from "@/components/hw/led";
import { NeedleMeter } from "@/components/hw/needle-meter";
import { Notice } from "@/components/hw/notice";
import { Tray } from "@/components/hw/tray";
import { BandDeltaBars } from "@/components/cockpit/band-bars";
import { LightDot } from "@/components/cockpit/light";
import { PanelSkeleton } from "@/components/cockpit/panel-skeleton";
import { ReferenceLine } from "@/components/cockpit/reference-line";
import { Segmented } from "@/components/cockpit/segmented";
import { cn } from "@/lib/utils";

const AUDIO_FILE = /\.(wav|flac|aiff?|aif|mp3|ogg)$/i;
const CHECK_ROWS = ["Тональность", "Темп", "Громкость", "Полосы"];

/** Ссылка «Микс»: слово с линейной стрелкой — что улучшить. */
const MIX_LINK =
  "text-ink flex shrink-0 items-center gap-0.5 font-mono text-[10px] underline decoration-ink-faint underline-offset-2 hover:decoration-ink";

/**
 * Имя цели двумя строками — имя и уровень: «Spotify −14» в одну строку не
 * влезает в панель стартового размера и обрезалось до «Spotif…» без числа.
 */
function TargetLabel({ name, level }: { name: string; level: string }) {
  return (
    <span className="flex flex-col leading-tight">
      <span>{name}</span>
      <span className="text-ink-soft text-[10px]">{level}</span>
    </span>
  );
}

const TARGET_OPTIONS: { value: MasterTarget; label: ReactNode; title: string }[] = [
  { value: "none", label: <TargetLabel level="как есть" name="без цели" />, title: "Рендер как есть" },
  {
    value: "spotify",
    label: <TargetLabel level="−14 LUFS" name="Spotify" />,
    title: "Точный гейн до −14 LUFS; если пикового запаса не хватает — normalize-потолок −0.1 dBFS",
  },
  {
    value: "apple",
    label: <TargetLabel level="−16 LUFS" name="Apple" />,
    title: "Точный гейн до −16 LUFS; если пикового запаса не хватает — normalize-потолок −0.1 dBFS",
  },
  {
    value: "loop",
    label: <TargetLabel level="по X-Ray" name="как луп" />,
    title: "Reference-matching: громкость исходного лупа — цель ядро возьмёт из эталона Loop X-Ray",
  },
];

const fileName = (path: string | null) => (path ? path.split("/").pop() ?? path : "—");

export function SelfCheckPanel() {
  const {
    checking,
    exporting,
    selfCheck,
    selfCheckPath,
    selfCheckError,
    selfCheckRetry,
    dismissSelfCheckError,
    runSelfCheck,
    lastExport,
    canExport,
    hostStatus,
    busState,
    xray,
    channels,
    exportAndCheck,
    exportWav,
    checkTargetRequest,
    setAiTab,
    requestRackFocus,
    pushToast,
    launch,
  } = useCockpit();
  const [target, setTarget] = useState<MasterTarget>("none");
  const zoneRef = useRef<HTMLDivElement>(null);

  // MASTER-TARGET карточка Микса ведёт сюда с готовой целью
  const appliedRequestAt = useRef(0);
  useEffect(() => {
    if (checkTargetRequest && checkTargetRequest.at !== appliedRequestAt.current) {
      appliedRequestAt.current = checkTargetRequest.at;
      setTarget(checkTargetRequest.target);
    }
  }, [checkTargetRequest]);

  const onDrop = useCallback(
    (file: DroppedFile) => {
      const path = resolveDropPath(file);
      const name = file.name ?? path?.split("/").pop();
      if (!path) return;
      // лишний вызов ядра не нужен: не-аудио анализатор всё равно не прочитает
      if (name && !AUDIO_FILE.test(name)) {
        pushToast({ text: `«${name}» — не аудио: жду файл рендера микса (WAV)` });
        return;
      }
      void runSelfCheck(path);
    },
    [pushToast, runSelfCheck],
  );
  const { dragOver, html5 } = useFileDrop(zoneRef, onDrop);

  const busy = checking || exporting;
  // трёхуровневая индикация: <300 мс — без неё, дальше — панель «дышит»
  const pulsing = useDelayed(busy);
  const engineUp = hostStatus === "up";
  const exportTitle = !engineUp
    ? "Движок спит — рендерить нечего"
    : (busState?.tracks?.length ?? 0) === 0
      ? "Сначала прими партию в Channel Rack — сессия пуста"
      : "Рендер сессии движком в WAV и проверка файла";

  const report = selfCheck;
  const measured =
    report && lastExport?.path === selfCheckPath ? lastExport.lufs : null;
  const rows = report ? selfCheckRows(report, xray, measured) : [];
  const light = report ? overallLight(rows) : null;
  const deltas = report ? bandDeltas(xray, report) : [];
  const mix = report ? mixLufs(report, xray, measured) : null;
  // блок цели — только когда проверен файл последнего экспорта
  const mastering =
    report && lastExport?.path === selfCheckPath ? lastExport.mastering : null;
  const accepted = PART_ORDER.filter((part) =>
    channels[part].versions.some((v) => v.decision === "accepted"),
  );
  const clash = rows.some((r) => r.light === "fail");
  const loud = rows.some((r) => r.metric === "loudness" && r.light === "warn");
  const offTarget =
    mix !== null && Math.abs(platformGap(mix, "spotify")) > TARGET_TOLERANCE_LU;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* pr-1.5: полоса прокрутки окна — накладная, без запаса она лежит на правых значениях */}
      <div className="min-h-0 flex-1 overflow-y-auto pr-1.5">
        {busy ? (
          <div className={cn("flex flex-1 flex-col", pulsing && "animate-pulse motion-reduce:animate-none")}>
            <PanelSkeleton
              label={exporting ? "Рендерю микс" : "Слушаю микс"}
              rows={CHECK_ROWS}
            />
          </div>
        ) : selfCheckError ? (
          <Notice role="alert" tone="error">
            <p className="text-ink text-xs font-medium">Проверка не удалась</p>
            <p className="text-error break-words text-xs">{selfCheckError}</p>
            <div className="flex flex-wrap gap-1.5">
              {selfCheckRetry ? (
                <Button onClick={() => void selfCheckRetry.run()} size="xs" variant="outline">
                  {selfCheckRetry.label}
                </Button>
              ) : null}
              <Button onClick={dismissSelfCheckError} size="xs" variant="ghost">
                убрать
              </Button>
            </div>
          </Notice>
        ) : report && light ? (
          <div className="flex flex-col gap-2">
            <section
              aria-label="Итог проверки"
              className={cn("bg-raised relative rounded border p-2", LIGHTS[light].border)}
            >
              <span
                aria-hidden
                className={cn("absolute inset-y-0 left-0 w-[3px]", LIGHTS[light].stripe)}
              />
              <div className="flex items-center justify-between gap-2 pl-1">
                <h3 className="text-ink text-sm font-semibold">Микс против лупа</h3>
                <span
                  className={cn(
                    "flex items-center gap-1.5 whitespace-nowrap font-mono text-xs",
                    LIGHTS[light].text,
                  )}
                >
                  <LightDot label={LIGHT_LABEL[light]} light={light} />
                  {LIGHT_LABEL[light]}
                </span>
              </div>
              <div className="mt-1 flex items-center justify-between gap-2 pl-1">
                <p
                  className="text-ink-soft min-w-0 truncate font-mono text-[11px]"
                  title={selfCheckPath ?? undefined}
                >
                  {fileName(selfCheckPath)}
                </p>
                {/* мини-вход Микса (спека ui-mix-assistant §1): светофор → что улучшить */}
                <button
                  className={MIX_LINK}
                  onClick={() => setAiTab("mix")}
                  title="ИИ измерит баланс и предложит движения ручек"
                  type="button"
                >
                  Микс
                  <MoveRight aria-hidden className="size-3" />
                </button>
                <span
                  className="text-ink-soft shrink-0 font-mono text-[10px]"
                  title="Вердикт ядра из SelfCheckReport"
                >
                  verdict: {report.verdict}
                </span>
              </div>
              {/* три лампы в ряд: тональность · темп · громкость */}
              <div aria-label="Лампы проверки" className="mt-2.5 grid grid-cols-3 gap-2">
                {rows.map((row) => (
                  <div className="flex flex-col items-center gap-1.5" key={row.metric}>
                    <Led
                      label={`${row.label}: ${LIGHTS[row.light].name}`}
                      size={10}
                      tone={LIGHTS[row.light].tone}
                    />
                    <Caps className="text-[9px] leading-none">{row.label}</Caps>
                  </div>
                ))}
              </div>
            </section>

            {/* строки-вердикты — mono на дисплей-вставке */}
            <Display aria-label="Строки проверки" className="p-2">
              <ul className="flex flex-col gap-2">
                {rows.map((row) => (
                  <li className="text-xs leading-4" key={row.metric}>
                    <span className="grid grid-cols-[5.25rem_minmax(0,1fr)] gap-x-2">
                      <span className="text-display-muted">{row.label}</span>
                      <span className="flex items-center gap-1.5">
                        <Led size={6} tone={LIGHTS[row.light].tone} />
                        <span className="text-display-text font-mono">{row.value}</span>
                      </span>
                    </span>
                    {/* толкование — во всю ширину дисплея: строка остаётся двухстрочной */}
                    <span className="text-display-muted block leading-snug">{row.note}</span>
                  </li>
                ))}
              </ul>
            </Display>
            {/* «Что делать» — над деталями: на стартовом размере окна блок с кнопками фикса
                виден без прокрутки */}
            {clash || (loud && offTarget) ? (
              <section aria-label="Что делать" className="bg-sunken flex flex-col gap-1.5 rounded p-2 text-xs">
                {clash ? (
                  <>
                    <p className="text-ink font-medium">Кандидаты на перегенерацию</p>
                    {accepted.length > 0 ? (
                      <ul className="flex flex-wrap gap-x-3 gap-y-1">
                        {accepted.map((part) => (
                          <li className="text-ink flex items-center gap-1.5" key={part}>
                            <span aria-hidden className={cn("h-3 w-[3px]", PARTS[part].stripe)} />
                            {PARTS[part].label}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="text-ink-soft">
                        В сессии нет принятых партий — расходится сам файл или темп сессии.
                      </p>
                    )}
                    <p className="text-ink-soft text-[11px] leading-snug">
                      Тональность или темп задаёт один из слоёв — перегенерируй его с другими
                      чипами.
                    </p>
                    <div>
                      <Button onClick={requestRackFocus} size="xs" variant="outline">
                        К каналам
                        <ArrowRight />
                      </Button>
                    </div>
                  </>
                ) : null}
                {loud && offTarget && mix !== null ? (
                  <>
                    <p className="text-ink font-medium">Громкость</p>
                    <p className="text-ink-soft text-[11px] leading-snug">
                      До Spotify −14: {signed(platformGap(mix, "spotify"))} dB — экспорт с целью
                      доведёт громкость до неё точным гейном; не хватит запаса по
                      пику — отчёт покажет остаток.
                    </p>
                    {canExport ? (
                      <div>
                        <span
                          className="inline-flex"
                          title="Точный гейн до −14 LUFS служебной сессией движка; не хватит запаса по пику — normalize-потолок −0.1 dBFS, отчёт покажет остаток"
                        >
                          <Button onClick={() => void exportAndCheck("spotify")} size="xs" variant="signal">
                            Экспорт под Spotify −14
                          </Button>
                        </span>
                      </div>
                    ) : null}
                  </>
                ) : null}
              </section>
            ) : null}

            {mastering ? (
              <section
                aria-label="Цель громкости"
                className={cn(
                  "bg-raised relative rounded border p-2",
                  LIGHTS[masteringLight(mastering.verdict)].border,
                )}
              >
                <span
                  aria-hidden
                  className={cn(
                    "absolute inset-y-0 left-0 w-[3px]",
                    LIGHTS[masteringLight(mastering.verdict)].stripe,
                  )}
                />
                <div className="flex items-center justify-between gap-2 pl-1 text-xs">
                  <span className="text-ink font-medium">
                    Цель: {targetLabel(lastExport?.target ?? "none")}
                  </span>
                  <span
                    className={cn(
                      "text-right font-mono",
                      LIGHTS[masteringLight(mastering.verdict)].text,
                    )}
                  >
                    {MASTERING_VERDICTS[mastering.verdict]}
                  </span>
                </div>
                <NeedleMeter
                  className="mt-1"
                  delta={mastering.delta}
                  lufs={mastering.achieved_lufs}
                  target={lastExport?.target ?? null}
                />
                <p className="text-ink-soft mt-1 text-[11px] leading-snug">
                  {mastering.applied === "gain"
                    ? "точный гейн до цели (служебная scratch-сессия движка)"
                    : mastering.applied === "normalize"
                      ? "normalize-потолок −0.1 dBFS: пикового запаса до цели не хватило"
                      : "файл без изменений"}{" "}
                  · {mastering.measured_by === "analyzer" ? "замер анализатором по файлу" : "замер движком"}
                </p>
                {mastering.verdict !== "on_target" ? (
                  <p className="text-ink-soft mt-0.5 text-[11px] leading-snug">
                    Точный гейн сходится с целью, когда хватает запаса по пику; иначе нормализация
                    упирается в потолок −0.1 dBFS — остаток закрывается лимитером в DAW.
                  </p>
                ) : null}
              </section>
            ) : null}
            <section>
              <Caps>Полосы · что добавили слои</Caps>
              {Object.keys(report.bands_delta).length === 0 ? (
                <p className="text-ink-soft mt-1 text-xs">Отчёт без полос</p>
              ) : bandsFlat(deltas) ? (
                <p className="text-ink-soft mt-1 text-xs leading-snug">
                  Дельты полос равны нулю: прироста нет либо он меньше точности отчёта
                </p>
              ) : (
                <div className="mt-1.5">
                  <BandDeltaBars deltas={deltas} label="Прирост полос микса относительно лупа" />
                </div>
              )}
            </section>

            {/* стрелка без экспорта — деталь за сгибом: над сгибом остаются лампы, вердикты и
                «Что делать» (progressive disclosure) */}
            {mastering ? null : (
              <section aria-label="Громкость микса" className="bg-raised rounded border border-ink p-2">
                <Caps>Громкость микса</Caps>
                <NeedleMeter className="mt-1" lufs={mix} />
              </section>
            )}
          </div>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 p-4 text-center">
            <Empty>Отчёта ещё нет</Empty>
            <p className="text-ink-soft text-xs leading-snug">
              Проверка сверяет микс с лупом: тональность, темп и громкость. Принеси файл
              рендера — или сделай его кнопкой ниже.
            </p>
            {!xray ? (
              // эталона в окне нет: либо он пережил рестарт одним путём
              // (ui-v04 §1.4), либо его не было — либо он не сохранился
              <ReferenceLine
                className="justify-center"
                lost={
                  launch === "resumed"
                    ? VOLATILE.referenceLost
                    : "Эталона нет: сначала разбери луп в Loop X-Ray"
                }
              />
            ) : null}
          </div>
        )}
      </div>

      <div className="mt-2 flex shrink-0 flex-col gap-2">
        <Tray
          {...html5}
          active={dragOver}
          className="px-2 pt-5 pb-2 text-[11px]"
          label="bounce in"
          name="Зона перетаскивания рендера микса"
          ref={zoneRef}
          title="Файл рендера микса (WAV), сделанный в DAW или экспортом ниже"
        >
          <span className="text-ink-soft">Перетащи bounce-WAV сюда</span>
        </Tray>
        <Segmented
          label="Цель громкости экспорта"
          onChange={setTarget}
          options={TARGET_OPTIONS}
          value={target}
        />
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex min-w-0 flex-1" title={exportTitle}>
            {/* «Сделать bounce и проверить» в панель стартового размера не влезало рядом с Save WAV */}
            <Button
              className="w-full justify-center"
              disabled={!canExport || busy}
              onClick={() => void exportAndCheck(target)}
              size="sm"
              title="Рендер сессии движком в WAV и проверка файла"
            >
              <Download />
              Bounce и проверить
            </Button>
          </span>
          <span
            className="inline-flex"
            title={
              !engineUp
                ? "Движок спит — рендерить нечего"
                : "Рендер без цели громкости: файл уходит из приложения как есть"
            }
          >
            <Button
              disabled={!canExport || busy}
              onClick={() => void exportWav()}
              size="sm"
              variant="outline"
            >
              <Save />
              Save WAV
            </Button>
          </span>
        </div>
      </div>
    </div>
  );
}
