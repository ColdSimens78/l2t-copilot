/**
 * Спекуляр — «свет поймал поверхность» (дизайн-язык §8.3): блик следует за
 * курсором по некликабельной поверхности — лицу модуля, корпусу, рамке
 * дисплея. Слой один на панель (radial-gradient в .hw-spec::after), позиция —
 * в --mx / --my; обновление не чаще кадра, с лёгким lerp — поверхность
 * «ловит» свет с инерцией. Управлениям (клавиши, чипы, рокеры, LED) спекуляр
 * не дают: слой лежит под содержимым, а их лицо непрозрачно.
 *
 * prefers-reduced-motion — блик выключен целиком.
 */
import { useEffect, useLayoutEffect, useRef } from "react";

const CATCH = 0.12;

export function useSpecular<T extends HTMLElement>() {
  const ref = useRef<T>(null);

  // класс возвращается после каждого коммита: React перезаписывает className
  // целиком, когда проп элемента меняется, и вместе с ним снял бы слой
  useLayoutEffect(() => {
    const on = !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    ref.current?.classList.toggle("hw-spec", on);
  });

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let x = 50;
    let y = 30;
    let targetX = 50;
    let targetY = 30;
    let frame = 0;
    const tick = () => {
      x += (targetX - x) * CATCH;
      y += (targetY - y) * CATCH;
      el.style.setProperty("--mx", x.toFixed(1) + "%");
      el.style.setProperty("--my", y.toFixed(1) + "%");
      const settling = Math.abs(targetX - x) > 0.3 || Math.abs(targetY - y) > 0.3;
      frame = settling ? window.requestAnimationFrame(tick) : 0;
    };
    const wake = () => {
      if (!frame) frame = window.requestAnimationFrame(tick);
    };
    const onMove = (event: PointerEvent) => {
      const box = el.getBoundingClientRect();
      targetX = ((event.clientX - box.left) / box.width) * 100;
      targetY = ((event.clientY - box.top) / box.height) * 100;
      wake();
    };
    const onLeave = () => {
      targetX = 50;
      targetY = 30;
      wake();
    };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerleave", onLeave);
    return () => {
      window.cancelAnimationFrame(frame);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerleave", onLeave);
    };
  }, []);

  return ref;
}
