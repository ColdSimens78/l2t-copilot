/**
 * День/ночь (дизайн-язык v1.1 §8): ночь — та же панель после заката, класс
 * `dark` на корне. Выбор — локальная настройка пользователя (localStorage, не
 * манифест проекта); до первого выбора — день, сигнатура продукта.
 *
 * Кросс-фейд поверхностей на 160 мс: класс `theme-fade` стоит на корне, пока
 * идёт переключение. Холсты (вейвформа, piano roll) перечитывают цвета по
 * атрибуту `data-theme` — он ставится уже после фейда, с конечными цветами.
 */
export type Theme = "day" | "night";

const STORAGE_KEY = "l2t.theme";
export const THEME_FADE_MS = 200;

export function readTheme(): Theme {
  try {
    return window.localStorage.getItem(STORAGE_KEY) === "night" ? "night" : "day";
  } catch {
    // хранилище недоступно (приватный режим, квота) — живём до перезапуска
    return "day";
  }
}

function writeTheme(theme: Theme): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, theme);
  } catch {
    // выбор переживёт хотя бы эту сессию окна
  }
}

export function applyThemeClass(theme: Theme): void {
  document.documentElement.classList.toggle("dark", theme === "night");
}

/** Старт окна: применить сохранённый выбор до первого кадра. */
export function initTheme(): Theme {
  const theme = readTheme();
  applyThemeClass(theme);
  document.documentElement.dataset.theme = theme;
  return theme;
}

/**
 * Переключить тему с кросс-фейдом. Классы снимаются таймером: переключатель
 * живёт в сторе и не всегда успевает получить разборку.
 */
export function switchTheme(theme: Theme): void {
  writeTheme(theme);
  const root = document.documentElement;
  if (root.dataset.theme === theme) return;
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const settle = () => {
    root.classList.remove("theme-fade");
    // атрибут — после фейда: холсты перечитают уже конечные цвета
    root.dataset.theme = theme;
  };
  if (reduce) {
    applyThemeClass(theme);
    settle();
    return;
  }
  root.classList.add("theme-fade");
  applyThemeClass(theme);
  window.setTimeout(settle, THEME_FADE_MS);
}
