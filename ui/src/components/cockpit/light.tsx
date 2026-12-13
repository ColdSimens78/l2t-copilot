/**
 * Лампа светофора (спека S6, дизайн-язык §3) — LED-линза, а не глиф: показ, а
 * не кнопка; знак дублирован словами для скринридера. LightDot — метка рядом
 * со словами итога.
 */
import type { Light } from "@/lib/xray";
import { LIGHTS } from "@/lib/lights";
import { Led } from "@/components/hw/led";

export function LightDot({ light, label }: { light: Light; label: string }) {
  return <Led label={label} size={6} tone={LIGHTS[light].tone} />;
}
