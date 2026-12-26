"use client";

import { useRouter } from "next/navigation";
import type { ColumnDef } from "@tanstack/react-table";
import {
  Activity,
  ArrowUpRight,
  Layers,
  ShieldCheck,
} from "lucide-react";
import { DataTable } from "@/components/data-table";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { TextLink } from "@/components/link-button";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { useScope } from "@/components/scope-provider";
import { StatGrid } from "@/components/stat-grid";
import { StatusBadge } from "@/components/status-badge";
import { TrafficChart } from "@/components/traffic-chart";
import { useApi } from "@/hooks/use-api";
import {
  formatDateTime,
  formatDecimal,
  formatNumber,
  formatRelative,
  humanize,
} from "@/lib/format";
import type { EventItem, TrafficResponse } from "@/lib/types";

export default function TrafficPage() {
  const router = useRouter();
  const { domainName } = useScope();
  const traffic = useApi<TrafficResponse>("/api/v1/traffic");

  const actions = (
    <RefreshButton onClick={traffic.refresh} loading={traffic.loading} />
  );

  if (traffic.loading && !traffic.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  if (traffic.error && !traffic.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={traffic.error} onRetry={traffic.refresh} />
      </>
    );
  }

  if (!traffic.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  const data = traffic.data;

  const eventColumns: ColumnDef<EventItem>[] = [
    {
      accessorKey: "id",
      header: "Event",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.id}</code>
      ),
    },
    {
      id: "domain",
      header: "Domain",
      cell: ({ row }) => (
        <code className="text-xs">
          {row.original.domain_id ? domainName(row.original.domain_id) : row.original.hostname ?? "—"}
        </code>
      ),
    },
    {
      accessorKey: "occurred_at",
      header: "Occurred",
      cell: ({ row }) => (
        <span title={formatDateTime(row.original.occurred_at)}>
          {formatRelative(row.original.occurred_at)}
        </span>
      ),
    },
    {
      id: "decision",
      accessorFn: (event) => event.outcome ?? event.action ?? "unknown",
      header: "Outcome / action",
      cell: ({ getValue }) => {
        const value = getValue<string>();
        return value === "unknown" ? (
          <span className="text-muted-foreground">Unknown</span>
        ) : (
          <StatusBadge value={value} />
        );
      },
    },
    {
      accessorKey: "risk",
      header: "Risk",
      cell: ({ row }) => formatDecimal(row.original.risk, 2),
    },
  ];

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Traffic is computed from stored events only.
        </Notice>

        <StatGrid
          items={[
            {
              label: "Stored events (window)",
              value: data.window_events,
              icon: Activity,
              hint: `Last ${data.window_days} days`,
            },
            {
              label: "Total stored events",
              value: data.total_events,
              icon: ShieldCheck,
              hint: `Since ${formatDateTime(data.since)}`,
            },
            {
              label: "Total incidents",
              value: data.total_incidents,
              icon: Layers,
              hint: "All recorded incidents",
            },
            {
              label: "Decision categories",
              value: data.actions.length,
              icon: ShieldCheck,
              hint: "Distinct decision buckets",
            },
          ]}
        />

        <Panel
          title="Traffic overview"
          description={`Stored events over the last ${data.window_days} days · since ${formatDateTime(data.since)}`}
        >
          <TrafficChart daily={data.daily} />
        </Panel>

        <div className="grid gap-[18px] xl:grid-cols-[minmax(260px,0.8fr)_minmax(0,1.8fr)]">
          <Panel title="Outcome / action distribution">
            {data.actions.length === 0 ? (
              <EmptyState
                title="No recorded decisions"
                description="No stored events in the current window."
                icon={<Activity />}
              />
            ) : (
              <div className="divide-y divide-border">
                {data.actions.map((item) => (
                  <div
                    key={item.action}
                    className="flex items-center justify-between gap-3 py-2.5 text-sm"
                  >
                    <StatusBadge
                      value={item.action}
                      label={humanize(item.action)}
                    />
                    <span className="font-medium">
                      {formatNumber(item.count)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </Panel>

          <Panel
            title="Recent events"
            action={
              <TextLink href="/events">
                All events
                <ArrowUpRight className="size-3.5" />
              </TextLink>
            }
            contentClassName="p-0"
          >
            <DataTable
              columns={eventColumns}
              data={data.recent}
              showToolbar={false}
              showPagination={false}
              initialPageSize={20}
              loading={traffic.loading}
              emptyMessage="No stored events in the current window."
              onRowClick={() => router.push("/events")}
            />
          </Panel>
        </div>

        {traffic.error && (
          <ErrorState message={traffic.error} onRetry={traffic.refresh} />
        )}
      </div>
    </>
  );
}
