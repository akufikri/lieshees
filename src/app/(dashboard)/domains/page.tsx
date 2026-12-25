"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import type { ColumnDef } from "@tanstack/react-table";
import { ChevronRight, Plus } from "lucide-react";
import { DataTable } from "@/components/data-table";
import {
  DomainDetailSheet,
  DomainFormDialog,
  VerificationDialog,
} from "@/components/domain-dialogs";
import { ErrorState } from "@/components/error-state";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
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
import { useCursorList } from "@/hooks/use-api";
import { formatDateTime, formatRelative } from "@/lib/format";
import type { Domain } from "@/lib/types";

const STATUS_ITEMS: Record<string, string> = {
  all: "All statuses",
  pending: "Pending",
  verified: "Verified",
  active: "Active",
};

export default function DomainsPage() {
  const router = useRouter();
  const {
    selectedDomainId,
    setSelectedDomainId,
    refreshDomains,
  } = useScope();
  const list = useCursorList<Domain>("/api/v1/domains");

  const [statusFilter, setStatusFilter] = useState("all");
  const [formOpen, setFormOpen] = useState(false);
  const [editingDomain, setEditingDomain] = useState<Domain | null>(null);
  const [detailDomain, setDetailDomain] = useState<Domain | null>(null);
  const [verificationDomain, setVerificationDomain] = useState<Domain | null>(
    null,
  );

  const scopedDomains = list.items.filter(
    (domain) =>
      selectedDomainId === "all" || domain.id === selectedDomainId,
  );
  const visibleDomains = scopedDomains.filter(
    (domain) => statusFilter === "all" || domain.status === statusFilter,
  );

  function reloadData() {
    list.refresh();
    refreshDomains();
  }

  function handleCreated(domain: Domain) {
    setFormOpen(false);
    setEditingDomain(null);
    setVerificationDomain(domain);
    reloadData();
  }

  function handleUpdated(domain: Domain) {
    setFormOpen(false);
    setEditingDomain(null);
    setDetailDomain(domain);
    reloadData();
  }

  function handleChanged(domain: Domain) {
    setDetailDomain(domain);
    reloadData();
  }

  const columns: ColumnDef<Domain>[] = [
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
        <code className="block max-w-[300px] truncate text-xs">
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
    {
      id: "actions",
      header: "",
      enableSorting: false,
      enableHiding: false,
      cell: ({ row }) => (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Manage ${row.original.hostname}`}
          onClick={() => setDetailDomain(row.original)}
        >
          <ChevronRight />
        </Button>
      ),
    },
  ];

  const actions = (
    <Button
      onClick={() => {
        setEditingDomain(null);
        setFormOpen(true);
      }}
    >
      <Plus />
      Add domain
    </Button>
  );

  if (list.loading && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
        <DomainFormDialog
          open={formOpen}
          onOpenChange={setFormOpen}
          domain={editingDomain}
          onCreated={handleCreated}
          onUpdated={handleUpdated}
        />
      </>
    );
  }

  if (list.error && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={list.error} onRetry={reloadData} />
        <DomainFormDialog
          open={formOpen}
          onOpenChange={setFormOpen}
          domain={editingDomain}
          onCreated={handleCreated}
          onUpdated={handleUpdated}
        />
      </>
    );
  }

  return (
    <>
      <PageHeader actions={actions} />

      <Panel contentClassName="p-0">
        <DataTable
          columns={columns}
          data={visibleDomains}
          searchPlaceholder="Search domains…"
          emptyMessage={
            statusFilter === "all" && selectedDomainId === "all"
              ? "No domains yet. Add your first domain to start DNS verification."
              : "No domains match the current scope and status filter."
          }
          exportFilename="lieshees-domains.csv"
          toolbar={
            <Select
              items={STATUS_ITEMS}
              value={statusFilter}
              onValueChange={(value) => {
                if (typeof value === "string") setStatusFilter(value);
              }}
            >
              <SelectTrigger
                size="sm"
                aria-label="Filter by domain status"
                className="h-8 w-[140px]"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {Object.entries(STATUS_ITEMS).map(([value, label]) => (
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
          onRowClick={(domain) => setDetailDomain(domain)}
        />
      </Panel>

      {list.error && list.items.length > 0 && (
        <ErrorState message={list.error} onRetry={reloadData} />
      )}

      <DomainFormDialog
        open={formOpen}
        onOpenChange={(open) => {
          setFormOpen(open);
          if (!open) setEditingDomain(null);
        }}
        domain={editingDomain}
        onCreated={handleCreated}
        onUpdated={handleUpdated}
      />

      <VerificationDialog
        domain={verificationDomain}
        onOpenChange={(open) => {
          if (!open) setVerificationDomain(null);
        }}
      />

      <DomainDetailSheet
        domain={detailDomain}
        onOpenChange={(open) => {
          if (!open) setDetailDomain(null);
        }}
        onEdit={(domain) => {
          setEditingDomain(domain);
          setFormOpen(true);
        }}
        onChanged={handleChanged}
        onViewEvents={(domain) => {
          setSelectedDomainId(domain.id);
          router.push("/events");
        }}
      />
    </>
  );
}
