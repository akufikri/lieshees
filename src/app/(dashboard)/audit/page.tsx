"use client";

import { useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { Eye } from "lucide-react";
import { DataTable } from "@/components/data-table";
import { DetailList } from "@/components/detail-list";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { StatusBadge } from "@/components/status-badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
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
import { buildQuery } from "@/lib/api";
import { formatDateTime, formatJson } from "@/lib/format";
import type { AuditItem } from "@/lib/types";

const OUTCOME_ITEMS: Record<string, string> = {
  all: "All outcomes",
  success: "Success",
  failure: "Failure",
};

interface AuditFilters {
  action: string;
  outcome: string;
  target: string;
  actorId: string;
}

const EMPTY_FILTERS: AuditFilters = {
  action: "",
  outcome: "all",
  target: "",
  actorId: "",
};

function AuditDetailSheet({
  item,
  onOpenChange,
}: {
  item: AuditItem | null;
  onOpenChange: (open: boolean) => void;
}) {
  if (!item) return null;
  return (
    <Sheet open={Boolean(item)} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full gap-0 overflow-y-auto p-0 sm:max-w-[480px]"
      >
        <SheetHeader className="border-b border-border p-5 pr-12">
          <SheetTitle className="text-xl">Audit record</SheetTitle>
          <SheetDescription>
            <code>{item.action}</code> · {formatDateTime(item.time)}
          </SheetDescription>
        </SheetHeader>
        <div className="grid gap-4 p-5">
          <DetailList
            className="rounded-[10px] border border-border px-3"
            items={[
              {
                label: "Record ID",
                value: <code className="break-all text-xs">{item.id}</code>,
              },
              {
                label: "Time",
                value: formatDateTime(item.time),
              },
              {
                label: "Actor",
                value: item.actor_username ?? item.actor_id ?? "System",
              },
              {
                label: "Actor ID",
                value: item.actor_id ? (
                  <code className="break-all text-xs">{item.actor_id}</code>
                ) : (
                  "—"
                ),
              },
              {
                label: "Action",
                value: <code className="text-xs">{item.action}</code>,
              },
              {
                label: "Target",
                value: item.target ? (
                  <code className="break-all text-xs">{item.target}</code>
                ) : (
                  "—"
                ),
              },
              {
                label: "Outcome",
                value: <StatusBadge value={item.outcome} />,
              },
              {
                label: "Policy version",
                value:
                  item.policy_version !== null
                    ? `v${item.policy_version}`
                    : "—",
              },
            ]}
          />

          <div>
            <h3 className="mb-2 text-sm font-semibold">Details</h3>
            {item.details === null || item.details === undefined ? (
              <p className="text-sm text-muted-foreground">
                No additional details recorded.
              </p>
            ) : (
              <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-all rounded-[10px] border border-border bg-[#f8faf6] p-3 font-mono text-xs">
                {formatJson(item.details)}
              </pre>
            )}
          </div>
        </div>
      </SheetContent>
    </Sheet>
  );
}

export default function AuditPage() {
  const [draft, setDraft] = useState<AuditFilters>(EMPTY_FILTERS);
  const [applied, setApplied] = useState<AuditFilters>(EMPTY_FILTERS);
  const [detail, setDetail] = useState<AuditItem | null>(null);

  const query = buildQuery({
    action: applied.action.trim() || undefined,
    outcome: applied.outcome === "all" ? undefined : applied.outcome,
    target: applied.target.trim() || undefined,
    actor_id: applied.actorId.trim() || undefined,
  });
  const list = useCursorList<AuditItem>("/api/v1/audit", query);

  function applyFilters(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setApplied({
      action: draft.action.trim(),
      outcome: draft.outcome,
      target: draft.target.trim(),
      actorId: draft.actorId.trim(),
    });
  }

  function resetFilters() {
    setDraft(EMPTY_FILTERS);
    setApplied(EMPTY_FILTERS);
  }

  const columns: ColumnDef<AuditItem>[] = [
    {
      accessorKey: "time",
      header: "Time",
      cell: ({ row }) => formatDateTime(row.original.time),
    },
    {
      id: "actor",
      header: "Actor",
      cell: ({ row }) =>
        row.original.actor_username ?? row.original.actor_id ?? "System",
    },
    {
      accessorKey: "action",
      header: "Action",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.action}</code>
      ),
    },
    {
      accessorKey: "target",
      header: "Target",
      cell: ({ row }) =>
        row.original.target ? (
          <code className="block max-w-[220px] truncate text-xs">
            {row.original.target}
          </code>
        ) : (
          <span className="text-muted-foreground">—</span>
        ),
    },
    {
      accessorKey: "outcome",
      header: "Outcome",
      cell: ({ row }) => <StatusBadge value={row.original.outcome} />,
    },
    {
      accessorKey: "policy_version",
      header: "Policy",
      cell: ({ row }) =>
        row.original.policy_version !== null
          ? `v${row.original.policy_version}`
          : "—",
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
          aria-label={`View audit record ${row.original.id}`}
          onClick={() => setDetail(row.original)}
        >
          <Eye />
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
          Audit logs are restricted to administrator accounts. Server filters use
          exact matches; table search filters the rows already loaded.
        </Notice>

        <form
          onSubmit={applyFilters}
          className="grid gap-4 rounded-[13px] border border-border bg-card p-4 shadow-[0_1px_2px_#22372704] sm:grid-cols-2 lg:grid-cols-[repeat(4,minmax(0,1fr))_auto] lg:items-end"
        >
          <div className="grid gap-1.5">
            <Label htmlFor="audit-action">Action</Label>
            <Input
              id="audit-action"
              placeholder="policy.publish"
              value={draft.action}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  action: event.target.value,
                }))
              }
            />
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="audit-outcome">Outcome</Label>
            <Select
              items={OUTCOME_ITEMS}
              value={draft.outcome}
              onValueChange={(value) => {
                if (typeof value === "string") {
                  setDraft((current) => ({ ...current, outcome: value }));
                }
              }}
            >
              <SelectTrigger id="audit-outcome" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {Object.entries(OUTCOME_ITEMS).map(([value, label]) => (
                  <SelectItem key={value} value={value}>
                    {label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="audit-target">Target</Label>
            <Input
              id="audit-target"
              placeholder="Domain or resource ID"
              value={draft.target}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  target: event.target.value,
                }))
              }
            />
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="audit-actor">Actor ID</Label>
            <Input
              id="audit-actor"
              placeholder="Actor UUID"
              value={draft.actorId}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  actorId: event.target.value,
                }))
              }
            />
          </div>
          <div className="flex flex-wrap items-center gap-2 lg:justify-end">
            <Button
              type="button"
              variant="outline"
              onClick={resetFilters}
            >
              Reset
            </Button>
            <Button type="submit">Apply filters</Button>
          </div>
        </form>

        <Panel contentClassName="p-0">
          <DataTable
            columns={columns}
            data={list.items}
            searchPlaceholder="Search loaded audit records…"
            emptyMessage="No audit records match the current filters."
            exportFilename="lieshees-audit-logs.csv"
            loading={list.loading}
            hasMore={Boolean(list.nextCursor)}
            onLoadMore={list.loadMore}
            loadingMore={list.loadingMore}
            onRowClick={(item) => setDetail(item)}
          />
        </Panel>

        {list.error && (
          <ErrorState message={list.error} onRetry={list.refresh} />
        )}
      </div>

      <AuditDetailSheet
        item={detail}
        onOpenChange={(open) => {
          if (!open) setDetail(null);
        }}
      />
    </>
  );
}
