import type { ReactNode } from "react";
import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import { cn } from "@/lib/utils";

const toneClasses = {
  warning: "border-[#e9dcb7] bg-[#fff8e8] text-[#704913]",
  info: "border-border bg-[#f8faf6] text-foreground",
  error: "border-[#f0c9c3] bg-[#fceae7] text-[#9d352b]",
} as const;

const toneIcons = {
  warning: TriangleAlert,
  info: Info,
  error: CircleAlert,
} as const;

export function Notice({
  children,
  tone = "warning",
  action,
  className,
}: {
  children: ReactNode;
  tone?: keyof typeof toneClasses;
  action?: ReactNode;
  className?: string;
}) {
  const Icon = toneIcons[tone];
  return (
    <div
      role={tone === "error" ? "alert" : undefined}
      className={cn(
        "flex flex-wrap items-start gap-2.5 rounded-[10px] border px-4 py-3 text-[13px] leading-relaxed",
        toneClasses[tone],
        className,
      )}
    >
      <Icon className="mt-0.5 size-4 shrink-0" />
      <div className="min-w-0 flex-1">{children}</div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}
