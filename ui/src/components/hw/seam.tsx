/**
 * Панельный шов (дизайн-язык §2.1, seam): канавка в 1 px — тёмная линия со
 * светлой кромкой снизу; ночью перевёрнута токенами. Модули разделяет шов,
 * а не «мягкая рамка» и не пустой промежуток.
 */
import { cn } from "@/lib/utils";

export function Seam({ className }: { className?: string }) {
  return (
    <div aria-hidden className={cn("h-px shrink-0 bg-seam-dark shadow-[0_1px_0_var(--seam-light)]", className)} />
  );
}
