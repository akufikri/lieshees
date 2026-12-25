"use client";

import type { ColumnDef } from "@tanstack/react-table";
import {
  Activity,
  Database,
  KeyRound,
  ShieldCheck,
} from "lucide-react";
import { CheckValue } from "@/components/check-value";
import { DataTable } from "@/components/data-table";
import { DetailList } from "@/components/detail-list";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { StatGrid } from "@/components/stat-grid";
import { useApi } from "@/hooks/use-api";
import {
  formatDateTime,
  formatRelative,
  formatSeconds,
} from "@/lib/format";
import type {
  ApiTokenMetadata,
  SecretMetadata,
  SecurityResponse,
} from "@/lib/types";

export default function SecurityPage() {
  const data = useApi<SecurityResponse>("/api/v1/security");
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

  const security = data.data;

  const secretColumns: ColumnDef<SecretMetadata>[] = [
    {
      accessorKey: "type",
      header: "Type",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.type}</code>
      ),
    },
    {
      id: "user",
      header: "User",
      cell: ({ row }) => row.original.username ?? row.original.user_id,
    },
    {
      accessorKey: "key_id",
      header: "Key ID",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.key_id}</code>
      ),
    },
    {
      accessorKey: "format_version",
      header: "Format",
      cell: ({ row }) => `v${row.original.format_version}`,
    },
    {
      accessorKey: "created_at",
      header: "Created",
      cell: ({ row }) => formatDateTime(row.original.created_at),
    },
    {
      accessorKey: "id",
      header: "Secret ID",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.id}</code>
      ),
    },
  ];

  const tokenColumns: ColumnDef<ApiTokenMetadata>[] = [
    {
      accessorKey: "name",
      header: "Name",
      cell: ({ row }) => (
        <span className="font-medium">{row.original.name}</span>
      ),
    },
    {
      id: "user",
      header: "User",
      cell: ({ row }) => row.original.username ?? row.original.user_id,
    },
    {
      accessorKey: "created_at",
      header: "Created",
      cell: ({ row }) => formatDateTime(row.original.created_at),
    },
    {
      accessorKey: "expires_at",
      header: "Expires",
      cell: ({ row }) =>
        row.original.expires_at
          ? formatDateTime(row.original.expires_at)
          : "Never",
    },
    {
      accessorKey: "last_used_at",
      header: "Last used",
      cell: ({ row }) =>
        row.original.last_used_at
          ? formatRelative(row.original.last_used_at)
          : "Never",
    },
    {
      accessorKey: "revoked_at",
      header: "Revoked",
      cell: ({ row }) =>
        row.original.revoked_at
          ? formatDateTime(row.original.revoked_at)
          : "No",
    },
    {
      accessorKey: "id",
      header: "Token ID",
      cell: ({ row }) => (
        <code className="text-xs">{row.original.id}</code>
      ),
    },
  ];

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <StatGrid
          items={[
            {
              label: "Active sessions",
              value: security.active_sessions,
              icon: Activity,
              hint: "Unexpired browser sessions",
            },
            {
              label: "Unused recovery codes",
              value: security.recovery_codes_unused,
              icon: ShieldCheck,
              hint: "Remaining one-time codes",
            },
            {
              label: "Secret metadata",
              value: security.secrets.length,
              icon: Database,
              hint: "Encrypted records (metadata only)",
            },
            {
              label: "API tokens",
              value: security.api_tokens.length,
              icon: KeyRound,
              hint: "Token metadata records",
            },
          ]}
        />

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel title="Administrator and keys">
            <DetailList
              items={[
                {
                  label: "Master key ID",
                  value: (
                    <code className="text-xs">
                      {security.master_key_id}
                    </code>
                  ),
                },
                {
                  label: "Secure cookies",
                  value: (
                    <CheckValue
                      ok={security.secure_cookies}
                      yes="Enabled"
                      no="Disabled"
                    />
                  ),
                },
                {
                  label: "Session TTL",
                  value: formatSeconds(security.session_ttl_secs),
                },
                {
                  label: "Active sessions",
                  value: security.active_sessions,
                },
                {
                  label: "Unused recovery codes",
                  value: security.recovery_codes_unused,
                },
              ]}
            />
          </Panel>

          <Panel title="Security model">
            <Notice tone="info">
              Secret values and API token secrets are never returned by this
              API. Only metadata is shown here.
            </Notice>
            <Notice tone="info" className="mt-3">
              Master-key rotation and HTTP API-token management are not
              implemented in the backend yet. API tokens can be created from
              the backend CLI.
            </Notice>
          </Panel>
        </div>

        <Panel
          title="Encrypted secret metadata"
          description="Identity-bound encrypted secrets; ciphertext and plaintext stay inside the backend."
          contentClassName="p-0"
        >
          <DataTable
            columns={secretColumns}
            data={security.secrets}
            searchPlaceholder="Search secret metadata…"
            emptyMessage="No encrypted secret metadata recorded."
            exportFilename="lieshees-secrets-metadata.csv"
            initialPageSize={10}
          />
        </Panel>

        <Panel
          title="API token metadata"
          description="Hashed bearer tokens for automation. Token values are printed only once by the CLI."
          contentClassName="p-0"
        >
          <DataTable
            columns={tokenColumns}
            data={security.api_tokens}
            searchPlaceholder="Search API token metadata…"
            emptyMessage="No API token metadata recorded."
            exportFilename="lieshees-api-tokens-metadata.csv"
            initialPageSize={10}
          />
        </Panel>

        {data.error && (
          <ErrorState message={data.error} onRetry={data.refresh} />
        )}
      </div>
    </>
  );
}
