import type { ReactNode } from "react";
import { Card } from "@/components/ui/card";
import { cn } from "@/lib/utils";

export function Panel({
  title,
  description,
  action,
  children,
  className,
  contentClassName,
}: {
  title?: ReactNode;
  description?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
  contentClassName?: string;
}) {
  return (
    <Card
      className={cn(
        "min-w-0 gap-0 overflow-hidden rounded-[13px] border border-border bg-card py-0 shadow-[0_1px_2px_#22372704]",
        className,
      )}
    >
      {(title || description || action) && (
        <div className="flex flex-wrap items-start justify-between gap-3 px-5 pb-3 pt-4 sm:px-6">
          <div className="min-w-0">
            {title && (
              <h2 className="text-[17px] font-semibold leading-snug tracking-[-0.42px]">
                {title}
              </h2>
            )}
            {description && (
              <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                {description}
              </p>
            )}
          </div>
          {action && <div className="shrink-0">{action}</div>}
        </div>
      )}
      <div className={cn("min-w-0", contentClassName ?? "px-5 pb-5 sm:px-6")}>
        {children}
      </div>
    </Card>
  );
}
