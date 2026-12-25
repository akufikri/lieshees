import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export interface DetailItem {
  label: ReactNode;
  value: ReactNode;
  valueClassName?: string;
}

export function DetailList({
  items,
  className,
}: {
  items: DetailItem[];
  className?: string;
}) {
  return (
    <dl className={cn("-my-1 divide-y divide-border", className)}>
      {items.map((item, index) => (
        <div
          key={index}
          className="flex items-start justify-between gap-4 py-3 text-sm"
        >
          <dt className="shrink-0 text-muted-foreground">{item.label}</dt>
          <dd
            className={cn(
              "min-w-0 max-w-[64%] break-words text-right font-medium",
              item.valueClassName,
            )}
          >
            {item.value}
          </dd>
        </div>
      ))}
    </dl>
  );
}
