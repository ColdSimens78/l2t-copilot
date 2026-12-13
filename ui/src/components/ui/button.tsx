import { Button as ButtonPrimitive } from "@base-ui/react/button";
import { cva, type VariantProps } from "class-variance-authority";

import { cn } from "@/lib/utils";

/**
 * Клавиша (дизайн-язык §1.4, §5): у всякой кнопки есть ход — 2 px вниз, рельеф
 * покоя уходит при нажатии. Грань 3 px. Главная клавиша залита графитом;
 * `signal` — с оранжевой кромкой слева: решение принял человек; `display` —
 * тёмная клавиша на дисплей-вставке.
 */
const TRAVEL =
  "enabled:active:not-aria-[haspopup]:translate-y-[2px] enabled:active:not-aria-[haspopup]:shadow-none";

const buttonVariants = cva(
  [
    "group/button inline-flex shrink-0 items-center justify-center whitespace-nowrap rounded-xl border border-ink bg-clip-padding font-semibold",
    "shadow-[var(--key-rest)] outline-none select-none",
    "transition-[transform,box-shadow,background-color,border-color,color] duration-[90ms] ease-[cubic-bezier(0.3,0,0.2,1)]",
    "focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30",
    "aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20",
    "disabled:pointer-events-none disabled:opacity-50",
    "[&_svg:not([class*='size-'])]:size-4 [&_svg]:pointer-events-none [&_svg]:shrink-0",
  ].join(" "),
  {
    defaultVariants: {
      size: "default",
      variant: "default",
    },
    variants: {
      size: {
        default: "h-9 gap-1.5 px-3 has-data-[icon=inline-end]:pr-2.5 has-data-[icon=inline-start]:pl-2.5",
        icon: "size-9",
        "icon-lg": "size-10",
        "icon-sm": "size-8",
        "icon-xs": "size-6 [&_svg:not([class*='size-'])]:size-3",
        lg: "h-10 gap-1.5 px-4 has-data-[icon=inline-end]:pr-3 has-data-[icon=inline-start]:pl-3",
        sm: "h-8 gap-1 px-3 has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2",
        xs: "h-6 gap-1 px-2.5 text-xs has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2 [&_svg:not([class*='size-'])]:size-3",
      },
      variant: {
        default: "bg-ink text-surface shadow-none hover:bg-ink/90",
        destructive:
          "border-destructive/60 bg-destructive/10 text-destructive hover:bg-destructive/20 aria-invalid:border-destructive",
        ghost:
          "border-transparent bg-transparent shadow-none hover:bg-muted hover:text-foreground aria-expanded:bg-muted aria-expanded:text-foreground",
        link: "border-transparent bg-transparent text-primary shadow-none underline underline-offset-4 hover:underline",
        outline: "bg-raised hover:bg-muted hover:text-foreground aria-expanded:bg-muted aria-expanded:text-foreground",
        secondary: "bg-sunken hover:bg-muted hover:text-foreground aria-expanded:bg-sunken aria-expanded:text-foreground",
        signal: "border-l-[3px] border-l-signal bg-raised hover:bg-muted aria-expanded:bg-muted",
        display:
          "border-display-text bg-transparent text-display-text shadow-none hover:bg-display-text/10",
      },
    },
  }
);

function Button({
  className,
  variant = "default",
  size = "default",
  ...props
}: ButtonPrimitive.Props & VariantProps<typeof buttonVariants>) {
  // ход есть у всех клавиш, кроме ссылки и клавиши на дисплее — им нечего нажимать
  const travels = variant !== "link" && variant !== "display";
  return (
    <ButtonPrimitive
      className={cn(buttonVariants({ className, size, variant }), travels && TRAVEL)}
      data-slot="button"
      {...props}
    />
  );
}

export { Button, buttonVariants };
