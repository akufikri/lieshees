"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import type { ColumnDef } from "@tanstack/react-table";
import {
  Activity,
  ArrowUpRight,
  Globe,
  Layers,
  ScrollText,
  ShieldCheck,
  X,
} from "lucide-react";
import { CheckValue } from "@/components/check-value";
import { DataTable } from "@/components/data-table";
import { DetailList } from "@/components/detail-list";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { useScope } from "@/components/scope-provider";
import { StatGrid } from "@/components/stat-grid";
import { StatusArt } from "@/components/status-art";
import { StatusBadge } from "@/components/status-badge";
import { TextLink } from "@/components/link-button";
import { TrafficChart } from "@/components/traffic-chart";
import { Button } from "@/components/ui/button";
import { useApi } from "@/hooks/use-api";
import {
  formatDateTime,
  formatDecimal,
  formatRelative,
} from "@/lib/format";
import type {
  Domain,
  HealthReady,
  IncidentItem,
  ListResponse,
  Metrics,
  TrafficResponse,
} from "@/lib/types";

export default function OverviewPage() {
  const router = useRouter();
  const { domains } = useScope();
  const metrics = useApi<Metrics>("/api/v1/summary");
  const traffic = useApi<TrafficResponse>("/api/v1/traffic");
  const health = useApi<HealthReady>("/health/ready");
  const incidents = useApi<ListResponse<IncidentItem>>(
    "/api/v1/incidents?limit=5",
  );
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    try {
      setDismissed(
        window.localStorage.getItem("lieshees.overview.pending-dismissed") ===
          "1",
      );
    } catch {
      setDismissed(false);
    }
  }, []);

  function dismissNotice() {
    setDismissed(true);
    try {
      window.localStorage.setItem(
        "lieshees.overview.pending-dismissed",
        "1",
      );
    } catch {
      // Local preference only; ignoring storage failures is safe.
    }
  }

  function reload() {
    metrics.refresh();
    traffic.refresh();
    health.refresh();
    incidents.refresh();
  }

  const initialLoading =
    (metrics.loading && !metrics.data) ||
    (traffic.loading && !traffic.data) ||
    (health.loading && !health.data) ||
    (incidents.loading && !incidents.data);
  const initialError =
    (!metrics.data && metrics.error) ||
    (!traffic.data && traffic.error) ||
    (!health.data && health.error) ||
    (!incidents.data && incidents.error);

  const incidentColumns: ColumnDef<IncidentItem>[] = [
    {
      id: "incident",
      header: "Incident",
      cell: ({ row }) => (
        <span className="font-medium">
          {row.original.summary ?? row.original.id}
        </span>
      ),
    },
    {
      id: "domain",
      header: "Domain",
      cell: ({ row }) => {
        const id = row.original.domain_id;
        const name = id
          ? domains.find((domain) => domain.id === id)?.hostname ?? id
          : "—";
        return <code className="text-xs">{name}</code>;
      },
    },
    {
      accessorKey: "opened_at",
      header: "Opened",
      cell: ({ row }) => (
        <span title={formatDateTime(row.original.opened_at)}>
          {formatRelative(row.original.opened_at)}
        </span>
      ),
    },
    {
      accessorKey: "status",
      header: "Status",
      cell: ({ row }) => <StatusBadge value={row.original.status} />,
    },
    {
      accessorKey: "confidence",
      header: "Confidence",
      cell: ({ row }) => formatDecimal(row.original.confidence, 2),
    },
  ];

  const domainColumns: ColumnDef<Domain>[] = [
    {
      accessorKey: "hostname",
      header: "Domain",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.hostname}</code>
      ),
    },
    {
      accessorKey: "status",
      header: "Status",
      cell: ({ row }) => <StatusBadge value={row.original.status} />,
    },
    {
      accessorKey: "verification_state",
      header: "Verification",
      cell: ({ row }) => (
        <StatusBadge value={row.original.verification_state} />
      ),
    },
    {
      accessorKey: "upstream",
      header: "Upstream",
      cell: ({ row }) => (
        <code className="block max-w-[280px] truncate text-xs">
          {row.original.upstream}
        </code>
      ),
    },
    {
      accessorKey: "updated_at",
      header: "Updated",
      cell: ({ row }) => (
        <span title={formatDateTime(row.original.updated_at)}>
          {formatRelative(row.original.updated_at)}
        </span>
      ),
    },
  ];

  const header = <PageHeader />;

  if (initialError) {
    return (
      <>
        {header}
        <ErrorState message={initialError} onRetry={reload} />
      </>
    );
  }

  if (initialLoading || !metrics.data || !traffic.data || !health.data) {
    return (
      <>
        {header}
        <PageSkeleton />
      </>
    );
  }

  const m = metrics.data;
  const t = traffic.data;
  const h = health.data;
  const pendingDomains = domains.filter(
    (domain) =>
      domain.status === "pending" ||
      domain.verification_state === "pending",
  );
  const recentIncidents = incidents.data?.items ?? [];
  const recentDomains = domains.slice(0, 5);

  return (
    <>
      {header}

      <div className="grid gap-[18px]">
        <StatGrid
          items={[
            {
              label: "Active domains",
              value: m.domains.active,
              icon: Globe,
              hint: `${m.domains.total} total · ${m.domains.pending} pending`,
            },
            {
              label: "Stored events (14d)",
              value: t.window_events,
              icon: Activity,
              hint: `${m.events} total stored`,
            },
            {
              label: "Incidents",
              value: m.incidents,
              icon: Layers,
              hint: `${t.total_incidents} total records`,
            },
            {
              label: "Published policies",
              value: m.policies.published,
              icon: ShieldCheck,
              hint: `${m.policies.total} policy versions`,
            },
            {
              label: "Audit records",
              value: m.audit_logs,
              icon: ScrollText,
              hint: `Snapshot v${m.snapshot_version}`,
            },
          ]}
        />

        <div className="grid gap-[18px] xl:grid-cols-[minmax(0,2.4fr)_minmax(276px,1fr)]">
          <Panel
            title="Traffic overview"
            description={`Stored events over the last ${t.window_days} days · since ${formatDateTime(t.since)}`}
            action={
              <TextLink href="/traffic">
                View traffic
                <ArrowUpRight className="size-3.5" />
              </TextLink>
            }
          >
            <TrafficChart daily={t.daily} />
          </Panel>

          <Panel
            title="System status"
            action={
              <TextLink href="/system-health">
                System health
                <ArrowUpRight className="size-3.5" />
              </TextLink>
            }
            contentClassName="flex min-h-0 flex-1 flex-col px-5 pb-0 sm:px-6"
          >
            <DetailList
              className="my-0"
              items={[
                {
                  label: "Backend",
                  value: <StatusBadge value={h.status} />,
                },
                {
                  label: "Database",
                  value: <CheckValue ok={h.checks.db} />,
                },
                {
                  label: "Master key",
                  value: <CheckValue ok={h.checks.master_key} />,
                },
                {
                  label: "Snapshot writer",
                  value: <CheckValue ok={h.checks.snapshot_writer} />,
                },
                {
                  label: "Snapshot version",
                  value: <code className="text-xs">v{m.snapshot_version}</code>,
                },
                {
                  label: "Last snapshot",
                  value: (
                    <span title={formatDateTime(m.last_snapshot_at)}>
                      {formatRelative(m.last_snapshot_at)}
                    </span>
                  ),
                },
              ]}
            />
            {h.snapshot_error && (
              <Notice tone="error" className="mt-3">
                {h.snapshot_error}
              </Notice>
            )}
            <StatusArt className="-mx-5 mt-auto h-16 w-[calc(100%+2.5rem)] pt-3 sm:-mx-6 sm:w-[calc(100%+3rem)]" />
          </Panel>
        </div>

        {pendingDomains.length > 0 && !dismissed && (
          <Notice
            action={
              <div className="flex items-center gap-2">
                <TextLink href="/domains" className="text-[#704913]">
                  Review domains
                </TextLink>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label="Dismiss pending domain notice"
                  className="text-[#704913] hover:bg-[#f4e8cb] hover:text-[#704913]"
                  onClick={dismissNotice}
                >
                  <X />
                </Button>
              </div>
            }
          >
            {pendingDomains.length}{" "}
            {pendingDomains.length === 1 ? "domain is" : "domains are"} pending
            DNS ownership verification. A domain must be verified before a
            policy can be published.
          </Notice>
        )}

        <Panel
          title="Recent incidents"
          action={
            <TextLink href="/incidents">
              All incidents
              <ArrowUpRight className="size-3.5" />
            </TextLink>
          }
          contentClassName="p-0"
        >
          <DataTable
            columns={incidentColumns}
            data={recentIncidents}
            showToolbar={false}
            showPagination={false}
            initialPageSize={5}
            loading={incidents.loading && !incidents.data}
            emptyMessage="No incidents recorded by the backend."
            onRowClick={() => router.push("/incidents")}
          />
        </Panel>

        <Panel
          title="Protected domains"
          action={
            <TextLink href="/domains">
              Manage domains
              <ArrowUpRight className="size-3.5" />
            </TextLink>
          }
          contentClassName="p-0"
        >
          <DataTable
            columns={domainColumns}
            data={recentDomains}
            showToolbar={false}
            showPagination={false}
            initialPageSize={5}
            emptyMessage="No domains yet. Add a domain to begin DNS verification."
            onRowClick={() => router.push("/domains")}
          />
        </Panel>
      </div>
    </>
  );
}
