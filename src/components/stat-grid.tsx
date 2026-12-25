import type { LucideIcon } from "lucide-react";
import { Card } from "@/components/ui/card";
import { cn } from "@/lib/utils";

export interface StatItem {
  label: string;
  value: string | number;
  icon: LucideIcon;
  hint?: string;
}

export function StatGrid({
  items,
  className,
}: {
  items: StatItem[];
  className?: string;
}) {
  const columns =
    items.length >= 5
      ? "grid-cols-2 md:grid-cols-3 xl:grid-cols-5"
      : items.length === 4
        ? "grid-cols-2 xl:grid-cols-4"
        : items.length === 3
          ? "grid-cols-1 sm:grid-cols-3"
          : "grid-cols-1 sm:grid-cols-2";

  return (
    <Card
      className={cn(
        "grid gap-px overflow-hidden rounded-[13px] border border-border bg-border py-0 shadow-[0_1px_2px_#22372704]",
        columns,
        className,
      )}
    >
      {items.map((item) => {
        const Icon = item.icon;
        return (
          <div
            key={item.label}
            className="min-w-0 bg-card px-4 py-4 sm:px-5 sm:py-5"
          >
            <span className="flex min-h-[22px] items-center gap-2 text-xs font-medium leading-tight text-[#526056]">
              <Icon className="size-4 shrink-0 text-primary" />
              {item.label}
            </span>
            <b className="mt-2 block text-[clamp(25px,2.1vw,42px)] font-semibold leading-[1.2] tracking-[-0.05em]">
              {typeof item.value === "number"
                ? item.value.toLocaleString("en-US")
                : item.value}
            </b>
            {item.hint && (
              <span className="mt-1 block text-xs text-muted-foreground">
                {item.hint}
              </span>
            )}
          </div>
        );
      })}
    </Card>
  );
}
