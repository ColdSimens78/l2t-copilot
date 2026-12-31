/**
 * Шильда-паспорт на корпусе (дизайн-язык §4.3): гравированная табличка в
 * правом углу рейки — Instrument Serif + моно. Это лицо продукта: не
 * «AI-приложение», а прибор с паспортом. «LOCAL UNIT · NO CLOUD» — правило
 * приватности, выгравированное навсегда. Серийник и номер прибора — хэш пути
 * файла сессии: паспорт говорит, для какого проекта сделан прибор.
 */
import { Led } from "@/components/hw/led";

export function Plate({
  session,
  serial,
  unit,
  failed,
  title,
}: {
  /** Имя рабочей сессии окна; null — сессии ещё нет. */
  session: string | null;
  serial: string | null;
  /** Номер прибора «NN» — из пути файла сессии; null — сессии ещё нет. */
  unit: string | null;
  /** Файл сессии есть, но не открылся: на шильде горит красная лампа. */
  failed: boolean;
  title?: string;
}) {
  return (
    <div
      className="bg-raised flex shrink-0 flex-col items-center rounded border border-ink px-2.5 py-1 text-center leading-[11px]"
      title={title}
    >
      <span className="leading-[13px] text-ink">
        <span className="font-serif text-[11px] italic">L2T Cockpit</span>
        {unit ? <span className="font-mono text-[9px]"> · UNIT-{unit}</span> : null}
      </span>
      <span className="font-mono text-[9px] tracking-[0.05em] text-ink-soft" data-slot="plate-serial">
        {failed ? <Led className="mr-1 inline-block align-[-1px]" label="сессия не открылась — без автосейва" size={6} tone="error" /> : null}
        SER. {serial ?? "————"} · MADE FOR {session ?? "—"}
      </span>
      <span className="font-mono text-[9px] tracking-[0.05em] text-ink-soft uppercase">local unit · no cloud</span>
    </div>
  );
}
