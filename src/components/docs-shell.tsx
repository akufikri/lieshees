"use client";

import type { ReactNode } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { ArrowUpRight } from "lucide-react";
import { Logo } from "@/components/logo";
import { DOCS_NAV_GROUPS, currentDocsItem } from "@/lib/docs";
import { cn } from "@/lib/utils";

function DocsNavigation({ mobile = false }: { mobile?: boolean }) {
  const pathname = usePathname();
  const current = currentDocsItem(pathname);

  if (mobile) {
    return (
      <nav aria-label="Documentation" className="-mx-4 overflow-x-auto px-4 sm:mx-0 sm:px-0">
        <div className="flex min-w-max gap-1 border-b border-border pb-2">
          {DOCS_NAV_GROUPS.flatMap((group) => group.items).map((item) => {
            const active = item.href === current.href;
            return (
              <Link
                key={item.href}
                href={item.href}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "rounded-lg px-3 py-2 text-sm transition-colors focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                  active
                    ? "bg-accent font-medium text-foreground"
                    : "text-muted-foreground hover:bg-muted hover:text-foreground",
                )}
              >
                {item.title}
              </Link>
            );
          })}
        </div>
      </nav>
    );
  }

  return (
    <nav aria-label="Documentation" className="grid gap-6">
      {DOCS_NAV_GROUPS.map((group) => (
        <div key={group.label}>
          <p className="mb-2 px-3 text-xs font-medium text-muted-foreground">
            {group.label}
          </p>
          <ul className="grid gap-0.5">
            {group.items.map((item) => {
              const active = item.href === current.href;
              return (
                <li key={item.href}>
                  <Link
                    href={item.href}
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "flex min-h-9 items-center gap-2 rounded-lg px-3 py-2 text-sm transition-colors focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                      active
                        ? "bg-accent font-medium text-foreground"
                        : "text-muted-foreground hover:bg-muted hover:text-foreground",
                    )}
                  >
                    <span
                      aria-hidden="true"
                      className={cn(
                        "size-1.5 shrink-0 rounded-full",
                        active ? "bg-primary" : "bg-transparent",
                      )}
                    />
                    {item.title}
                  </Link>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}

export function DocsShell({ children }: { children: ReactNode }) {
  return (
    <div className="min-h-screen bg-background">
      <a
        href="#content"
        className="sr-only z-[200] rounded-lg bg-primary px-3 py-2 text-sm text-primary-foreground focus:not-sr-only focus:fixed focus:left-4 focus:top-4"
      >
        Skip to content
      </a>

      <header className="sticky top-0 z-30 border-b border-border bg-background">
        <div className="mx-auto flex h-16 max-w-[1240px] items-center gap-3 px-4 sm:px-6 lg:px-8">
          <Link
            href="/docs/"
            className="flex items-center gap-2.5 rounded-lg focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <Logo className="size-7" />
            <span className="text-[17px] font-semibold text-foreground">
              Lieshees
            </span>
          </Link>
          <span className="hidden h-4 w-px bg-border sm:block" />
          <span className="hidden text-sm text-muted-foreground sm:block">
            Documentation
          </span>

          <div className="ml-auto flex items-center gap-2">
            <a
              href="https://github.com/akufikri/lieshees"
              target="_blank"
              rel="noreferrer"
              className="hidden items-center gap-1.5 rounded-lg px-3 py-2 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50 sm:inline-flex"
            >
              GitHub
              <ArrowUpRight className="size-3.5" strokeWidth={1.5} />
            </a>
            <Link
              href="/"
              className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-primary px-3.5 text-sm font-medium text-primary-foreground transition-colors hover:bg-primary/85 focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              Dashboard
              <ArrowUpRight className="size-3.5" strokeWidth={1.5} />
            </Link>
          </div>
        </div>
      </header>

      <div className="mx-auto grid max-w-[1240px] gap-8 px-4 pb-16 pt-6 sm:px-6 lg:grid-cols-[224px_minmax(0,1fr)] lg:gap-12 lg:px-8 lg:pt-10">
        <aside className="hidden lg:block">
          <div className="sticky top-24">
            <DocsNavigation />
          </div>
        </aside>

        <div className="min-w-0">
          <div className="mb-8 lg:hidden">
            <DocsNavigation mobile />
          </div>
          <main id="content" className="max-w-[820px] focus:outline-none">
            {children}
          </main>
          <footer className="mt-12 flex flex-wrap items-center justify-between gap-2 border-t border-border pt-6 text-xs text-muted-foreground">
            <span>Lieshees documentation</span>
            <span>Self-hosted web defense and deception gateway</span>
          </footer>
        </div>
      </div>
    </div>
  );
}
