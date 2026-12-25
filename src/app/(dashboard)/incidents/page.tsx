"use client";

import { useMemo, useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { ChevronRight } from "lucide-react";
import { DataTable } from "@/components/data-table";
import { DetailList } from "@/components/detail-list";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { useScope } from "@/components/scope-provider";
import { StatusBadge } from "@/components/status-badge";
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
import { useCursorList } from "@/hooks/use-api";
import {
  formatDateTime,
  formatDecimal,
  formatRelative,
  humanize,
} from "@/lib/format";
import type { IncidentItem } from "@/lib/types";

function IncidentDetailSheet({
  incident,
  onOpenChange,
}: {
  incident: IncidentItem | null;
  onOpenChange: (open: boolean) => void;
}) {
  const { domainName } = useScope();
  if (!incident) return null;
  return (
    <Sheet open={Boolean(incident)} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full gap-0 overflow-y-auto p-0 sm:max-w-[480px]"
      >
        <SheetHeader className="border-b border-border p-5 pr-12">
          <SheetTitle className="text-xl">
            {incident.summary ?? "Incident"}
          </SheetTitle>
          <SheetDescription>
            Correlated incident record stored by the backend.
          </SheetDescription>
        </SheetHeader>
        <div className="grid gap-4 p-5">
          <div className="flex flex-wrap gap-2">
            <StatusBadge value={incident.status} />
          </div>
          <DetailList
            className="rounded-[10px] border border-border px-3"
            items={[
              {
                label: "Incident ID",
                value: <code className="break-all text-xs">{incident.id}</code>,
              },
              {
                label: "Domain",
                value: (
                  <code className="text-xs">
                    {domainName(incident.domain_id)}
                  </code>
                ),
              },
              {
                label: "Opened",
                value: formatDateTime(incident.opened_at),
              },
              {
                label: "Status",
                value: humanize(incident.status),
              },
              {
                label: "Confidence",
                value: formatDecimal(incident.confidence, 2),
              },
              {
                label: "Summary",
                value: incident.summary ?? "—",
              },
            ]}
          />
          <Notice tone="info">
            Incident review, notes and status mutation endpoints are not
            implemented in the backend yet. This view is read-only.
          </Notice>
        </div>
      </SheetContent>
    </Sheet>
  );
}

export default function IncidentsPage() {
  const { selectedDomainId, domainName } = useScope();
  const list = useCursorList<IncidentItem>("/api/v1/incidents");
  const [statusFilter, setStatusFilter] = useState("all");
  const [detailIncident, setDetailIncident] = useState<IncidentItem | null>(
    null,
  );

  const statusItems = useMemo(() => {
    const values = new Set(list.items.map((incident) => incident.status));
    return {
      all: "All statuses",
      ...Object.fromEntries(
        Array.from(values)
          .sort()
          .map((value) => [value, humanize(value)]),
      ),
    };
  }, [list.items]);

  const filtered = list.items.filter(
    (incident) =>
      (selectedDomainId === "all" ||
        incident.domain_id === selectedDomainId) &&
      (statusFilter === "all" || incident.status === statusFilter),
  );

  const columns: ColumnDef<IncidentItem>[] = [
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
      accessorKey: "id",
      header: "ID",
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
    {
      id: "actions",
      header: "",
      enableSorting: false,
      enableHiding: false,
      cell: ({ row }) => (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Review ${row.original.id}`}
          onClick={() => setDetailIncident(row.original)}
        >
          <ChevronRight />
        </Button>
      ),
    },
  ];

  const actions = (
    <RefreshButton onClick={list.refresh} loading={list.loading} />
  );

  if (list.loading && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  if (list.error && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={list.error} onRetry={list.refresh} />
      </>
    );
  }

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Incident triage is read-only in this backend build. Status changes and
          analyst notes are not implemented yet.
        </Notice>

        <Panel contentClassName="p-0">
          <DataTable
            columns={columns}
            data={filtered}
            searchPlaceholder="Search incidents by summary, ID, domain or status…"
            emptyMessage="No incidents recorded by the backend."
            exportFilename="lieshees-incidents.csv"
            toolbar={
              <Select
                items={statusItems}
                value={statusFilter}
                onValueChange={(value) => {
                  if (typeof value === "string") setStatusFilter(value);
                }}
              >
                <SelectTrigger
                  size="sm"
                  aria-label="Filter by incident status"
                  className="h-8 w-[150px]"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {Object.entries(statusItems).map(([value, label]) => (
                    <SelectItem key={value} value={value}>
                      {label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            }
            loading={list.loading}
            hasMore={Boolean(list.nextCursor)}
            onLoadMore={list.loadMore}
            loadingMore={list.loadingMore}
            onRowClick={(incident) => setDetailIncident(incident)}
          />
        </Panel>

        {list.error && (
          <ErrorState message={list.error} onRetry={list.refresh} />
        )}
      </div>

      <IncidentDetailSheet
        incident={detailIncident}
        onOpenChange={(open) => {
          if (!open) setDetailIncident(null);
        }}
      />
    </>
  );
}
