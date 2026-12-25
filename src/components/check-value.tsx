import { CircleAlert, CircleCheck } from "lucide-react";
import { cn } from "@/lib/utils";

export function CheckValue({
  ok,
  yes = "Ready",
  no = "Unavailable",
}: {
  ok: boolean;
  yes?: string;
  no?: string;
}) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 font-medium",
        ok ? "text-primary" : "text-destructive",
      )}
    >
      {ok ? (
        <CircleCheck className="size-4" />
      ) : (
        <CircleAlert className="size-4" />
      )}
      {ok ? yes : no}
    </span>
  );
}
