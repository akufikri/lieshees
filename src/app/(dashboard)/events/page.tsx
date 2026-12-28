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
  formatJson,
  formatRelative,
  formatRuleIds,
  humanize,
} from "@/lib/format";
import type { EventItem } from "@/lib/types";

function EventDetailSheet({
  event,
  onOpenChange,
}: {
  event: EventItem | null;
  onOpenChange: (open: boolean) => void;
}) {
  const { domainName } = useScope();
  if (!event) return null;

  return (
    <Sheet open={Boolean(event)} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full gap-0 overflow-y-auto p-0 sm:max-w-[480px]"
      >
        <SheetHeader className="border-b border-border p-5 pr-12">
          <SheetTitle className="text-xl">
            Event <code className="text-base">{event.id}</code>
          </SheetTitle>
          <SheetDescription>
            Stored signal, decision and metadata reported by the backend.
          </SheetDescription>
        </SheetHeader>
        <div className="grid gap-4 p-5">
          <DetailList
            className="rounded-[10px] border border-border px-3"
            items={[
              {
                label: "Occurred",
                value: formatDateTime(event.occurred_at),
              },
              {
                label: "Domain",
                value: (
                  <code className="text-xs">{event.domain_id ? domainName(event.domain_id) : event.hostname ?? "—"}</code>
                ),
              },
              {
                label: "Outcome",
                value: event.outcome ? <StatusBadge value={event.outcome} /> : "—",
              },
              {
                label: "Action",
                value: event.action ? <StatusBadge value={event.action} /> : "—",
              },
              { label: "Hostname", value: event.hostname ?? "—" },
              { label: "Method", value: event.method ?? "—" },
              { label: "Route", value: event.route_label ?? "—" },
              {
                label: "Status class",
                value: event.status_class == null ? "—" : `${event.status_class}xx`,
              },
              {
                label: "Duration",
                value: event.duration_ms == null ? "—" : `${event.duration_ms} ms`,
              },
              { label: "Snapshot version", value: event.snapshot_version ?? "—" },
              {
                label: "Risk",
                value:
                  event.risk == null
                    ? event.risk_state ?? "—"
                    : `${formatDecimal(event.risk, 2)} (${event.risk_state ?? "unknown"})`,
              },
              {
                label: "Rule IDs",
                value: (
                  <code className="text-xs">{formatRuleIds(event.rule_ids)}</code>
                ),
              },
              {
                label: "Incident",
                value: event.incident_id ? (
                  <code className="text-xs">{event.incident_id}</code>
                ) : (
                  "—"
                ),
              },
            ]}
          />

          <div>
            <h3 className="mb-2 text-sm font-semibold">Metadata</h3>
            {event.metadata === null || event.metadata === undefined ? (
              <p className="text-sm text-muted-foreground">
                No metadata recorded.
              </p>
            ) : (
              <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-all rounded-[10px] border border-border bg-[#f8faf6] p-3 font-mono text-xs">
                {formatJson(event.metadata)}
              </pre>
            )}
          </div>

          <Notice>
            A recorded signal alone does not prove malicious intent. Correlate
            it with the related incident and expected traffic.
          </Notice>
        </div>
      </SheetContent>
    </Sheet>
  );
}

export default function EventsPage() {
  const { selectedDomainId, domainName } = useScope();
  const list = useCursorList<EventItem>("/api/v1/events");
  const [actionFilter, setActionFilter] = useState("all");
  const [detailEvent, setDetailEvent] = useState<EventItem | null>(null);

  const actionItems = useMemo(() => {
    const values = new Set(list.items.map((event) => event.outcome ?? event.action ?? "unknown"));
    return {
      all: "All decisions",
      ...Object.fromEntries(
        Array.from(values)
          .sort()
          .map((value) => [
            value,
            humanize(value),
          ]),
      ),
    };
  }, [list.items]);

  const filtered = list.items.filter(
    (event) =>
      (selectedDomainId === "all" || event.domain_id === selectedDomainId) &&
      (actionFilter === "all" ||
        (event.outcome ?? event.action ?? "unknown") === actionFilter),
  );

  const columns: ColumnDef<EventItem>[] = [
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
    {
      id: "rules",
      header: "Rule IDs",
      cell: ({ row }) => (
        <code className="block max-w-[220px] truncate text-xs">
          {formatRuleIds(row.original.rule_ids)}
        </code>
      ),
    },
    {
      accessorKey: "incident_id",
      header: "Incident",
      cell: ({ row }) =>
        row.original.incident_id ? (
          <code className="text-xs">{row.original.incident_id}</code>
        ) : (
          <span className="text-muted-foreground">—</span>
        ),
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
          onClick={() => setDetailEvent(row.original)}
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
        <Panel contentClassName="p-0">
          <DataTable
            columns={columns}
            data={filtered}
            searchPlaceholder="Search events by ID, domain, outcome, action or rule…"
            emptyMessage="No stored security events match the current scope."
            exportFilename="lieshees-events.csv"
            toolbar={
              <Select
                items={actionItems}
                value={actionFilter}
                onValueChange={(value) => {
                  if (typeof value === "string") setActionFilter(value);
                }}
              >
                <SelectTrigger
                  size="sm"
                  aria-label="Filter by outcome or action"
                  className="h-8 w-[150px]"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {Object.entries(actionItems).map(([value, label]) => (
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
            onRowClick={(event) => setDetailEvent(event)}
          />
        </Panel>

        {list.error && (
          <ErrorState message={list.error} onRetry={list.refresh} />
        )}
      </div>

      <EventDetailSheet
        event={detailEvent}
        onOpenChange={(open) => {
          if (!open) setDetailEvent(null);
        }}
      />
    </>
  );
}
