"use client";

import type { ReactNode } from "react";
import { usePathname } from "next/navigation";
import { pageForPath } from "@/lib/nav";

export function PageHeader({ actions }: { actions?: ReactNode }) {
  const pathname = usePathname();
  const page = pageForPath(pathname);
  return (
    <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
      <div className="min-w-0 max-w-3xl">
        <h1 className="text-[32px] font-semibold leading-[1.22] tracking-[-1.25px]">
          {page.title}
        </h1>
        <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
          {page.subtitle}
        </p>
      </div>
      {actions && (
        <div className="flex flex-wrap items-center gap-2">{actions}</div>
      )}
    </div>
  );
}
