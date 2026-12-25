"use client";

import { useEffect, useMemo, useState, type ReactNode } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { Bell, ChevronDown, ChevronRight, Menu, RefreshCw, Search, Server } from "lucide-react";
import { AccountMenu } from "@/components/account-menu";
import { useAuth } from "@/components/auth-provider";
import { GlobalSearchDialog } from "@/components/global-search";
import { Logo } from "@/components/logo";
import { LoginScreen, ConnectionErrorScreen } from "@/components/login-screen";
import { NotificationsDialog } from "@/components/notifications-dialog";
import { ScopeProvider, useScope } from "@/components/scope-provider";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { useApi } from "@/hooks/use-api";
import { NAV_GROUPS, pageForPath, type NavItem } from "@/lib/nav";
import type { HealthReady, Metrics } from "@/lib/types";
import { cn } from "@/lib/utils";

function LoadingScreen() {
  return (
    <div
      role="status"
      className="flex min-h-screen flex-col items-center justify-center gap-3 bg-background"
    >
      <Logo className="size-10" />
      <div className="flex items-center gap-2 text-sm text-muted-foreground">
        <RefreshCw className="size-4 animate-spin" />
        Loading control plane…
      </div>
    </div>
  );
}

function SidebarBody({
  page,
  incidentCount,
  healthHealthy,
  healthLabel,
  onNavigate,
}: {
  page: NavItem;
  incidentCount: number | null;
  healthHealthy: boolean;
  healthLabel: string;
  onNavigate?: () => void;
}) {
  return (
    <div className="flex h-full min-h-0 flex-col px-3.5">
      <Link
        href="/"
        onClick={onNavigate}
        className="flex min-h-[66px] shrink-0 items-center gap-2 px-2.5 text-[24px] font-bold tracking-[-1px]"
      >
        <Logo className="size-8" />
        Lieshees
      </Link>

      <Link
        href="/settings"
        onClick={onNavigate}
        className="mb-1 flex shrink-0 items-center gap-2.5 rounded-[10px] border border-border bg-white px-2.5 py-2.5 text-left text-[13px] font-semibold leading-tight transition-colors hover:bg-muted"
      >
        <span className="flex size-8 shrink-0 items-center justify-center rounded-[7px] bg-[#e5f1dd] text-primary">
          <Server className="size-4" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate">Lieshees backend</span>
          <span className="block truncate text-xs font-normal text-muted-foreground">
            Self-hosted
          </span>
        </span>
        <ChevronDown className="size-4 shrink-0 text-muted-foreground" />
      </Link>

      <nav
        aria-label="Main"
        className="min-h-0 flex-1 overflow-y-auto pb-4 [scrollbar-color:#dae4d6_transparent] [scrollbar-width:thin]"
      >
        {NAV_GROUPS.map((group) => (
          <div key={group.label}>
            <span className="mb-1.5 mt-[18px] block px-3 text-xs font-medium text-muted-foreground">
              {group.label}
            </span>
            {group.items.map((item) => {
              const Icon = item.icon;
              const active = item.href === page.href;
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  onClick={onNavigate}
                  aria-current={active ? "page" : undefined}
                  className={cn(
                    "mb-0.5 flex min-h-9 w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-[13px] transition-colors",
                    active
                      ? "bg-[#e0efdc] font-semibold text-[#125438]"
                      : "text-[#36433c] hover:bg-muted",
                  )}
                >
                  <Icon
                    className={cn(
                      "size-[17px] shrink-0",
                      active ? "text-primary" : "text-[#526159]",
                    )}
                  />
                  <span className="min-w-0 flex-1 truncate">{item.title}</span>
                  {item.href === "/incidents" &&
                    incidentCount !== null &&
                    incidentCount > 0 && (
                      <span className="ml-auto min-w-5 rounded-[5px] bg-[#ffede0] px-1.5 text-center text-xs font-medium text-[#9b4611]">
                        {incidentCount}
                      </span>
                    )}
                </Link>
              );
            })}
          </div>
        ))}
      </nav>

      <div className="shrink-0 border-t border-border py-2">
        <Link
          href="/system-health"
          onClick={onNavigate}
          className="flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-xs text-primary transition-colors hover:bg-muted"
        >
          <span
            className={cn(
              "size-[7px] shrink-0 rounded-full outline outline-4",
              healthHealthy
                ? "bg-[#31855c] outline-[#e3f4e7]"
                : "bg-[#ce8a28] outline-[#fff3d9]",
            )}
          />
          {healthLabel}
        </Link>
        <AccountMenu variant="sidebar" onNavigate={onNavigate} />
      </div>
    </div>
  );
}

function WorkspaceShell({ children }: { children: ReactNode }) {
  const pathname = usePathname();
  const page = useMemo(() => pageForPath(pathname), [pathname]);
  const {
    domains,
    domainsLoading,
    domainsError,
    selectedDomainId,
    setSelectedDomainId,
  } = useScope();
  const metrics = useApi<Metrics>("/api/v1/summary");
  const health = useApi<HealthReady>("/health/ready");
  const [searchOpen, setSearchOpen] = useState(false);
  const [notificationsOpen, setNotificationsOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);

  useEffect(() => {
    document.title = `${page.title} · Lieshees`;
  }, [page.title]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (
        (event.ctrlKey || event.metaKey) &&
        event.key.toLowerCase() === "k"
      ) {
        event.preventDefault();
        setSearchOpen(true);
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  const healthHealthy = health.data?.status === "ready";
  const healthLabel = health.loading
    ? "Checking health"
    : health.error
      ? "Backend unreachable"
      : healthHealthy
        ? "Systems operational"
        : "Backend issue";

  const domainItems = useMemo<Record<string, string>>(
    () => ({
      all: "All domains",
      ...Object.fromEntries(domains.map((domain) => [domain.id, domain.hostname])),
    }),
    [domains],
  );

  return (
    <div className="min-h-screen bg-background">
      <a
        href="#main"
        className="sr-only z-[200] rounded-lg bg-primary px-3 py-2 text-sm text-primary-foreground focus:not-sr-only focus:fixed focus:left-4 focus:top-4"
      >
        Skip to content
      </a>

      <aside className="fixed inset-y-0 left-0 z-30 hidden w-[232px] flex-col border-r border-border bg-[#fcfdfa] min-[1041px]:flex">
        <SidebarBody
          page={page}
          incidentCount={metrics.data?.incidents ?? null}
          healthHealthy={healthHealthy}
          healthLabel={healthLabel}
        />
      </aside>

      <div className="min-[1041px]:ml-[232px]">
        <header className="sticky top-0 z-20 flex h-[66px] items-center gap-2 border-b border-border bg-white px-[clamp(14px,2.45vw,48px)] sm:gap-4">
          <Button
            variant="ghost"
            size="icon"
            className="min-[1041px]:hidden"
            aria-label="Open navigation"
            onClick={() => setMobileOpen(true)}
          >
            <Menu />
          </Button>

          <div className="hidden items-center gap-1.5 text-[13px] text-muted-foreground min-[1041px]:flex">
            Gateway
            <ChevronRight className="size-3.5 text-muted-foreground" />
            <strong className="font-medium text-foreground">
              {page.title}
            </strong>
          </div>

          <div className="ml-auto flex items-center gap-1 sm:gap-2">
            <span className="hidden rounded-md bg-[#eff2ea] px-2.5 py-1 text-xs font-medium text-[#4e604c] sm:inline-flex">
              Self-hosted
            </span>

            <Button
              variant="ghost"
              size="icon"
              aria-label="Search (Ctrl K)"
              onClick={() => setSearchOpen(true)}
            >
              <Search />
            </Button>

            {page.scope && (
              <Select
                items={domainItems}
                value={selectedDomainId}
                onValueChange={(value) => {
                  if (typeof value === "string") setSelectedDomainId(value);
                }}
                disabled={domainsLoading || Boolean(domainsError)}
              >
                <SelectTrigger
                  aria-label="Domain scope"
                  className="h-9 w-[132px] max-w-[36vw] text-xs sm:w-[190px] sm:text-sm"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="all">All domains</SelectItem>
                  {domains.map((domain) => (
                    <SelectItem key={domain.id} value={domain.id}>
                      {domain.hostname}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}

            <Button
              variant="ghost"
              size="icon"
              aria-label="Notifications"
              onClick={() => setNotificationsOpen(true)}
            >
              <Bell />
            </Button>

            <div className="hidden sm:block">
              <AccountMenu variant="header" />
            </div>
          </div>
        </header>

        <main
          id="main"
          tabIndex={-1}
          className="mx-auto w-full max-w-[1740px] px-[clamp(14px,2.45vw,48px)] pb-6 pt-7 focus:outline-none"
        >
          {children}
          <footer className="mt-7 text-xs text-muted-foreground">
            Lieshees control plane · Live backend API · Actions update the
            self-hosted instance.
          </footer>
        </main>
      </div>

      <Sheet open={mobileOpen} onOpenChange={setMobileOpen}>
        <SheetContent side="left" className="w-[300px] max-w-[86vw] gap-0 p-0">
          <SheetHeader className="sr-only">
            <SheetTitle>Navigation</SheetTitle>
            <SheetDescription>Dashboard navigation</SheetDescription>
          </SheetHeader>
          <SidebarBody
            page={page}
            incidentCount={metrics.data?.incidents ?? null}
            healthHealthy={healthHealthy}
            healthLabel={healthLabel}
            onNavigate={() => setMobileOpen(false)}
          />
        </SheetContent>
      </Sheet>

      <GlobalSearchDialog open={searchOpen} onOpenChange={setSearchOpen} />
      <NotificationsDialog
        open={notificationsOpen}
        onOpenChange={setNotificationsOpen}
      />
    </div>
  );
}

export function AppShell({ children }: { children: ReactNode }) {
  const { status, connectionError, retry } = useAuth();

  if (status === "loading") return <LoadingScreen />;
  if (status === "unreachable") {
    return (
      <ConnectionErrorScreen
        message={connectionError ?? "Cannot reach the Lieshees backend."}
        onRetry={retry}
      />
    );
  }
  if (status === "unauthenticated") return <LoginScreen />;

  return (
    <ScopeProvider>
      <WorkspaceShell>{children}</WorkspaceShell>
    </ScopeProvider>
  );
}
