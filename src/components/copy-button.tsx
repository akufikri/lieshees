"use client";

import { Copy } from "lucide-react";
import { useToast } from "@/components/toast-provider";
import { Button } from "@/components/ui/button";
import { copyToClipboard } from "@/lib/format";
import { cn } from "@/lib/utils";

export function CopyButton({
  value,
  label = "value",
  className,
}: {
  value: string;
  label?: string;
  className?: string;
}) {
  const { toast } = useToast();

  async function copy() {
    const copied = await copyToClipboard(value);
    toast(
      copied ? "Copied to clipboard." : "Could not copy to clipboard.",
      copied ? "success" : "error",
    );
  }

  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      aria-label={`Copy ${label}`}
      title={`Copy ${label}`}
      className={cn("shrink-0 text-muted-foreground", className)}
      onClick={copy}
    >
      <Copy />
    </Button>
  );
}
