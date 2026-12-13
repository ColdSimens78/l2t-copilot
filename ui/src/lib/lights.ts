/**
 * Лампа светофора (спека S6): имя и тон линзы для ok / warn / fail. Свет — это
 * состояние: цвет лампы дублирован словами — читается и без цветового зрения.
 */
import type { LedTone } from "@/components/hw/led";
import type { Light } from "@/lib/xray";

export const LIGHTS: Record<
  Light,
  { name: string; tone: LedTone; text: string; border: string; stripe: string }
> = {
  ok: {
    name: "в порядке",
    tone: "ok",
    text: "text-ok",
    border: "border-ok/60",
    stripe: "bg-led-ok",
  },
  warn: {
    name: "замечание",
    tone: "warn",
    text: "text-warn",
    border: "border-warn/60",
    stripe: "bg-led-warn",
  },
  fail: {
    name: "расхождение",
    tone: "error",
    text: "text-error",
    border: "border-error/60",
    stripe: "bg-led-error",
  },
};

export const LIGHT_LABEL: Record<Light, string> = {
  ok: "микс в порядке",
  warn: "есть замечания",
  fail: "расхождение с лупом",
};
