"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { Activity, Boxes, Clock, Eye } from "lucide-react";
import { DataTable } from "@/components/data-table";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { useScope } from "@/components/scope-provider";
import { StatGrid } from "@/components/stat-grid";
import { useApi } from "@/hooks/use-api";
import {
  formatDateTime,
  formatJson,
  formatRelative,
} from "@/lib/format";
import type { DecoyResponse, DecoySession } from "@/lib/types";

export default function DecoyPage() {
  const { selectedDomainId, domainName } = useScope();
  const data = useApi<DecoyResponse>("/api/v1/decoy");

  const actions = (
    <RefreshButton onClick={data.refresh} loading={data.loading} />
  );

  if (data.loading && !data.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  if (data.error && !data.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={data.error} onRetry={data.refresh} />
      </>
    );
  }

  if (!data.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  const decoy = data.data;
  const filtered = decoy.items.filter(
    (session) =>
      selectedDomainId === "all" || session.domain_id === selectedDomainId,
  );

  const columns: ColumnDef<DecoySession>[] = [
    {
      accessorKey: "id",
      header: "Session ID",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.id}</code>
      ),
    },
    {
      id: "domain",
      header: "Domain",
      cell: ({ row }) => (
        <code className="text-xs">
          {domainName(row.original.domain_id)}
        </code>
      ),
    },
    {
      accessorKey: "started_at",
      header: "Started",
      cell: ({ row }) => (
        <span title={formatDateTime(row.original.started_at)}>
          {formatRelative(row.original.started_at)}
        </span>
      ),
    },
    {
      accessorKey: "expires_at",
      header: "Expires",
      cell: ({ row }) => formatDateTime(row.original.expires_at),
    },
    {
      accessorKey: "budget_state",
      header: "Budget state",
      cell: ({ row }) => (
        <code className="block max-w-[220px] truncate text-xs">
          {formatJson(row.original.budget_state)}
        </code>
      ),
    },
  ];

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Decoy routing and environment templates are not implemented in the
          backend yet. This view lists recorded decoy sessions returned by the
          backend.
        </Notice>

        <StatGrid
          items={[
            {
              label: "Total sessions",
              value: decoy.total,
              icon: Boxes,
              hint: "Recorded decoy sessions",
            },
            {
              label: "Active sessions",
              value: decoy.active,
              icon: Activity,
              hint: "Expiry after current time",
            },
            {
              label: "Expired sessions",
              value: decoy.expired,
              icon: Clock,
              hint: "Expiry before current time",
            },
            {
              label: "In current scope",
              value: filtered.length,
              icon: Eye,
              hint: "Loaded rows after domain scope",
            },
          ]}
        />

        <Panel title="Decoy sessions" contentClassName="p-0">
          <DataTable
            columns={columns}
            data={filtered}
            searchPlaceholder="Search decoy sessions by ID, domain or state…"
            emptyMessage="No decoy sessions recorded by the backend."
            exportFilename="lieshees-decoy-sessions.csv"
            loading={data.loading}
          />
        </Panel>

        {data.error && (
          <ErrorState message={data.error} onRetry={data.refresh} />
        )}
      </div>
    </>
  );
}
