"use client";

import { useState } from "react";
import Link from "next/link";
import { ChevronDown, LogOut, Server, ShieldCheck } from "lucide-react";
import { useAuth } from "@/components/auth-provider";
import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { Separator } from "@/components/ui/separator";
import { humanize, initials } from "@/lib/format";
import { cn } from "@/lib/utils";

export function AccountMenu({
  variant,
  onNavigate,
}: {
  variant: "sidebar" | "header";
  onNavigate?: () => void;
}) {
  const { user, authMethod, logout } = useAuth();
  const [open, setOpen] = useState(false);

  if (!user) return null;
  const authLabel =
    authMethod === "session" ? "Browser session" : humanize(authMethod);

  function closeAndNavigate() {
    setOpen(false);
    onNavigate?.();
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label="Account menu"
        className={cn(
          "rounded-lg transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
          variant === "sidebar"
            ? "flex w-full items-center gap-2.5 px-2 py-2 text-left"
            : "flex size-9 items-center justify-center rounded-full",
        )}
      >
        {variant === "sidebar" ? (
          <>
            <span className="flex size-[33px] shrink-0 items-center justify-center rounded-full bg-[#dcead1] text-xs font-bold text-[#204d36]">
              {initials(user.username)}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[13px] font-medium leading-tight text-foreground">
                {user.username}
              </span>
              <span className="block truncate text-xs text-muted-foreground">
                {humanize(user.role)}
              </span>
            </span>
            <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
          </>
        ) : (
          <span className="flex size-[33px] items-center justify-center rounded-full bg-[#dcead1] text-xs font-bold text-[#204d36]">
            {initials(user.username)}
          </span>
        )}
      </PopoverTrigger>
      <PopoverContent
        side={variant === "sidebar" ? "top" : "bottom"}
        align={variant === "sidebar" ? "start" : "end"}
        className="w-64 p-3"
      >
        <div className="flex items-center gap-2.5 pb-2.5">
          <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-[#dcead1] text-xs font-bold text-[#204d36]">
            {initials(user.username)}
          </span>
          <div className="min-w-0">
            <div className="truncate text-sm font-medium">{user.username}</div>
            <div className="truncate text-xs text-muted-foreground">
              {humanize(user.role)} · {authLabel}
            </div>
          </div>
        </div>
        <Separator />
        <div className="grid gap-0.5 py-1.5">
          <Link
            href="/security"
            onClick={closeAndNavigate}
            className="flex items-center gap-2 rounded-md px-2 py-2 text-sm hover:bg-muted"
          >
            <ShieldCheck className="size-4 text-muted-foreground" />
            Security and keys
          </Link>
          <Link
            href="/settings"
            onClick={closeAndNavigate}
            className="flex items-center gap-2 rounded-md px-2 py-2 text-sm hover:bg-muted"
          >
            <Server className="size-4 text-muted-foreground" />
            Settings
          </Link>
        </div>
        <Separator />
        <Button
          variant="ghost"
          size="sm"
          className="mt-1.5 w-full justify-start text-destructive hover:bg-[#fceae7] hover:text-destructive"
          onClick={() => {
            setOpen(false);
            onNavigate?.();
            void logout();
          }}
        >
          <LogOut />
          Sign out
        </Button>
      </PopoverContent>
    </Popover>
  );
}
