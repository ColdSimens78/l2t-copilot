/**
 * Семантика дисплей-вставки (дизайн-язык §2.1): внутри тёмного «экрана»
 * приглушённый текст и статусы берутся из дисплейных токенов, чтобы обычные
 * классы (text-muted-foreground, text-success) оставались читаемыми на тёмном.
 * Здесь, а не рядом с компонентом: файл с компонентом экспортирует только его.
 */
import type { CSSProperties } from "react";

export const DISPLAY_SEMANTICS = {
  "--foreground": "var(--display-text)",
  "--card-foreground": "var(--display-text)",
  "--muted-foreground": "var(--display-muted)",
  "--primary": "var(--display-text)",
  "--primary-foreground": "var(--display-bg)",
  "--border": "var(--display-muted)",
  "--success": "var(--ok-led)",
  "--warning": "var(--warn-led)",
  "--destructive": "var(--error-led)",
} as CSSProperties;
