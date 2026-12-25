import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { humanize } from "@/lib/format";

type Tone = "green" | "amber" | "red" | "blue" | "neutral";

function getTone(value: string): Tone {
  if (
    /^(active|verified|published|success|healthy|ready|ok|allowed|operational|enabled|configured|resolved)$/i.test(
      value,
    )
  ) {
    return "green";
  }
  if (
    /high|critical|blocked|failed|failure|error|unavailable|revoked|destructive/i.test(
      value,
    )
  ) {
    return "red";
  }
  if (
    /pending|warning|draft|superseded|medium|rate.?limited|expired|paused|not.?configured|archived|investigating/i.test(
      value,
    )
  ) {
    return "amber";
  }
  if (
    /new|low|observed|monitor|planned|challenged|decoy|disabled|info|open|analyst/i.test(
      value,
    )
  ) {
    return "blue";
  }
  return "neutral";
}

const toneClasses: Record<Tone, string> = {
  green: "bg-[#e7f5eb] text-[#145b39]",
  amber: "bg-[#fff3d9] text-[#86510b]",
  red: "bg-[#fceae7] text-[#9d352b]",
  blue: "bg-[#eaf0f5] text-[#405b74]",
  neutral: "bg-muted text-muted-foreground",
};

export function StatusBadge({
  value,
  label,
  className,
}: {
  value: string | null | undefined;
  label?: ReactNode;
  className?: string;
}) {
  if (!value) {
    return <span className="text-muted-foreground">—</span>;
  }
  const tone = getTone(value);
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-2 py-0.5 text-xs font-medium",
        toneClasses[tone],
        className,
      )}
    >
      <span className="size-1.5 rounded-full bg-current" />
      {label ?? humanize(value)}
    </span>
  );
}
