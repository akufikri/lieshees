"use client";

import Link from "next/link";
import { CircleCheck, Globe, Layers } from "lucide-react";
import { useScope } from "@/components/scope-provider";
import { StatusBadge } from "@/components/status-badge";
import { EmptyState } from "@/components/empty-state";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Skeleton } from "@/components/ui/skeleton";
import { useApi } from "@/hooks/use-api";
import { formatRelative } from "@/lib/format";
import type { IncidentItem, ListResponse } from "@/lib/types";

export function NotificationsDialog({
  open,
  onOpenChange,
  onNavigate,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onNavigate?: () => void;
}) {
  const { domains } = useScope();
  const incidents = useApi<ListResponse<IncidentItem>>(
    open ? "/api/v1/incidents?limit=5" : null,
  );
  const pendingDomains = domains.filter(
    (domain) =>
      domain.status === "pending" || domain.verification_state === "pending",
  );
  const recentIncidents = incidents.data?.items ?? [];

  function handleNavigate() {
    onOpenChange(false);
    onNavigate?.();
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="gap-4 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Notifications</DialogTitle>
          <DialogDescription>
            Pending domain checks and recent incident records from the backend.
          </DialogDescription>
        </DialogHeader>

        {pendingDomains.length === 0 &&
        !incidents.loading &&
        recentIncidents.length === 0 ? (
          <EmptyState
            title="Nothing needs attention"
            description="The backend reported no pending domains or recent incidents."
            icon={<CircleCheck />}
          />
        ) : (
          <div className="grid gap-5">
            {pendingDomains.length > 0 && (
              <div>
                <h3 className="mb-2 text-sm font-medium">
                  Pending domain verification
                </h3>
                <div className="grid gap-1.5">
                  {pendingDomains.slice(0, 5).map((domain) => (
                    <Link
                      key={domain.id}
                      href="/domains"
                      onClick={handleNavigate}
                      className="flex items-center gap-2.5 rounded-lg border border-border px-3 py-2 text-sm transition-colors hover:bg-muted"
                    >
                      <Globe className="size-4 shrink-0 text-primary" />
                      <code className="min-w-0 flex-1 truncate text-xs">
                        {domain.hostname}
                      </code>
                      <StatusBadge value={domain.status} />
                    </Link>
                  ))}
                </div>
              </div>
            )}

            <div>
              <h3 className="mb-2 text-sm font-medium">Recent incidents</h3>
              {incidents.loading ? (
                <div className="grid gap-2">
                  <Skeleton className="h-10 w-full" />
                  <Skeleton className="h-10 w-full" />
                </div>
              ) : incidents.error ? (
                <p className="text-xs text-muted-foreground">
                  {incidents.error}
                </p>
              ) : recentIncidents.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  No incident records reported.
                </p>
              ) : (
                <div className="grid gap-1.5">
                  {recentIncidents.map((incident) => (
                    <Link
                      key={incident.id}
                      href="/incidents"
                      onClick={handleNavigate}
                      className="flex items-center gap-2.5 rounded-lg border border-border px-3 py-2 text-sm transition-colors hover:bg-muted"
                    >
                      <Layers className="size-4 shrink-0 text-primary" />
                      <span className="min-w-0 flex-1 truncate">
                        {incident.summary ?? incident.id}
                      </span>
                      <span className="shrink-0 text-[11px] text-muted-foreground">
                        {formatRelative(incident.opened_at)}
                      </span>
                    </Link>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
