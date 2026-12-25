"use client";

import {
  Activity,
  Database,
  HardDrive,
  ScrollText,
} from "lucide-react";
import { CheckValue } from "@/components/check-value";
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
  formatBytes,
  formatDateTime,
  formatNumber,
  formatSeconds,
} from "@/lib/format";
import type { StorageResponse } from "@/lib/types";

export default function StoragePage() {
  const data = useApi<StorageResponse>("/api/v1/storage");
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

  const storage = data.data;

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Retention values are reported as configured targets. Active retention
          cleanup and backup automation are not implemented in the backend yet.
        </Notice>

        <StatGrid
          items={[
            {
              label: "Database storage",
              value: formatBytes(storage.database.size_bytes),
              icon: Database,
              hint: "SQLite database + WAL + SHM",
            },
            {
              label: "Snapshot file",
              value: storage.snapshot.exists
                ? formatBytes(storage.snapshot.size_bytes)
                : "Not written",
              icon: HardDrive,
              hint: "Guard policy snapshot",
            },
            {
              label: "Stored events",
              value: formatNumber(storage.counts.events),
              icon: Activity,
              hint: "Event records",
            },
            {
              label: "Audit records",
              value: formatNumber(storage.counts.audit_logs),
              icon: ScrollText,
              hint: "Administrative audit rows",
            },
          ]}
        />

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel title="Database">
            <DetailList
              items={[
                {
                  label: "Total database files",
                  value: formatBytes(storage.database.size_bytes),
                },
                {
                  label: "Database file",
                  value: formatBytes(storage.database.db_bytes),
                },
                {
                  label: "WAL file",
                  value: formatBytes(storage.database.wal_bytes),
                },
                {
                  label: "SHM file",
                  value: formatBytes(storage.database.shm_bytes),
                },
                {
                  label: "Database engine",
                  value: "SQLite",
                },
              ]}
            />
          </Panel>

          <Panel title="Policy snapshot">
            <DetailList
              items={[
                {
                  label: "Snapshot file exists",
                  value: (
                    <CheckValue
                      ok={storage.snapshot.exists}
                      yes="Yes"
                      no="No"
                    />
                  ),
                },
                {
                  label: "Snapshot size",
                  value: formatBytes(storage.snapshot.size_bytes),
                },
                {
                  label: "Last snapshot",
                  value: storage.snapshot.last_snapshot_at
                    ? formatDateTime(storage.snapshot.last_snapshot_at)
                    : "Never",
                },
              ]}
            />
          </Panel>

          <Panel title="Retention configuration">
            <DetailList
              items={[
                {
                  label: "Event history",
                  value: `${storage.retention.events_days} days`,
                },
                {
                  label: "Incident history",
                  value: `${storage.retention.incidents_days} days`,
                },
                {
                  label: "Audit history",
                  value: `${storage.retention.audit_days} days`,
                },
                {
                  label: "Challenge session TTL",
                  value: formatSeconds(storage.retention.challenge_ttl_secs),
                },
                {
                  label: "Decoy session TTL",
                  value: formatSeconds(storage.retention.decoy_ttl_secs),
                },
              ]}
            />
            <Notice tone="info" className="mt-4">
              SQLite files are not automatically encrypted. Configure host
              storage protection and encrypted backups as appropriate.
            </Notice>
          </Panel>

          <Panel title="Stored record counts">
            <DetailList
              items={[
                {
                  label: "Domains",
                  value: formatNumber(storage.counts.domains),
                },
                {
                  label: "Policy versions",
                  value: formatNumber(storage.counts.policies),
                },
                {
                  label: "Events",
                  value: formatNumber(storage.counts.events),
                },
                {
                  label: "Incidents",
                  value: formatNumber(storage.counts.incidents),
                },
                {
                  label: "Audit logs",
                  value: formatNumber(storage.counts.audit_logs),
                },
                {
                  label: "Challenge sessions",
                  value: formatNumber(storage.counts.challenge_sessions),
                },
                {
                  label: "Decoy sessions",
                  value: formatNumber(storage.counts.decoy_sessions),
                },
              ]}
            />
          </Panel>
        </div>

        {data.error && (
          <ErrorState message={data.error} onRetry={data.refresh} />
        )}
      </div>
    </>
  );
}
