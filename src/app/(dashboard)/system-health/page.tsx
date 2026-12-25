"use client";

import {
  Database,
  HeartPulse,
  ShieldCheck,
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
import { StatusBadge } from "@/components/status-badge";
import { useApi } from "@/hooks/use-api";
import {
  formatDateTime,
  formatRelative,
  humanize,
} from "@/lib/format";
import type { HealthLive, HealthReady, Metrics } from "@/lib/types";

export default function SystemHealthPage() {
  const live = useApi<HealthLive>("/health/live");
  const ready = useApi<HealthReady>("/health/ready");
  const metrics = useApi<Metrics>("/api/v1/summary");

  function reload() {
    live.refresh();
    ready.refresh();
    metrics.refresh();
  }

  const actions = (
    <RefreshButton
      onClick={reload}
      loading={live.loading || ready.loading || metrics.loading}
    />
  );

  const initialLoading =
    (live.loading && !live.data) ||
    (ready.loading && !ready.data) ||
    (metrics.loading && !metrics.data);
  const initialError =
    (!live.data && live.error) ||
    (!ready.data && ready.error) ||
    (!metrics.data && metrics.error);

  if (initialLoading && !initialError) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  if (initialError) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={initialError} onRetry={reload} />
      </>
    );
  }

  if (!live.data || !ready.data || !metrics.data) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
      </>
    );
  }

  const health = ready.data;
  const counts = metrics.data;

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <StatGrid
          items={[
            {
              label: "Readiness status",
              value: humanize(health.status),
              icon: HeartPulse,
              hint: `Live probe: ${humanize(live.data.status)}`,
            },
            {
              label: "Database",
              value: health.checks.db ? "Ready" : "Unavailable",
              icon: Database,
              hint: "SQLite check",
            },
            {
              label: "Snapshot writer",
              value: health.checks.snapshot_writer
                ? "Ready"
                : "Unavailable",
              icon: ShieldCheck,
              hint: "Guard snapshot publication",
            },
            {
              label: "Snapshot version",
              value: `v${counts.snapshot_version}`,
              icon: ScrollText,
              hint: counts.last_snapshot_at
                ? `Last ${formatRelative(counts.last_snapshot_at)}`
                : "Never written",
            },
          ]}
        />

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel title="Readiness checks">
            <DetailList
              items={[
                {
                  label: "Live probe",
                  value: <StatusBadge value={live.data.status} />,
                },
                {
                  label: "Ready probe",
                  value: <StatusBadge value={health.status} />,
                },
                {
                  label: "Database",
                  value: <CheckValue ok={health.checks.db} />,
                },
                {
                  label: "Master key",
                  value: <CheckValue ok={health.checks.master_key} />,
                },
                {
                  label: "Snapshot writer",
                  value: <CheckValue ok={health.checks.snapshot_writer} />,
                },
                {
                  label: "Last snapshot",
                  value: health.last_snapshot_at
                    ? formatDateTime(health.last_snapshot_at)
                    : "Never",
                },
              ]}
            />
            {health.snapshot_error && (
              <Notice tone="error" className="mt-4">
                {health.snapshot_error}
              </Notice>
            )}
          </Panel>

          <Panel title="Backend metrics">
            <div className="grid gap-x-8 md:grid-cols-2">
              <DetailList
                items={[
                  {
                    label: "Domains total",
                    value: counts.domains.total,
                  },
                  {
                    label: "Domains active",
                    value: counts.domains.active,
                  },
                  {
                    label: "Domains verified",
                    value: counts.domains.verified,
                  },
                  {
                    label: "Domains pending",
                    value: counts.domains.pending,
                  },
                  {
                    label: "Policy versions",
                    value: counts.policies.total,
                  },
                ]}
              />
              <DetailList
                items={[
                  {
                    label: "Policies draft",
                    value: counts.policies.draft,
                  },
                  {
                    label: "Policies published",
                    value: counts.policies.published,
                  },
                  {
                    label: "Policies superseded",
                    value: counts.policies.superseded,
                  },
                  {
                    label: "Events / incidents",
                    value: `${counts.events} / ${counts.incidents}`,
                  },
                  {
                    label: "Audit records",
                    value: counts.audit_logs,
                  },
                ]}
              />
            </div>
            <Notice tone="info" className="mt-4">
              Host CPU, memory and process usage are not exposed by the backend
              API. These checks reflect only the backend, database and snapshot
              writer.
            </Notice>
          </Panel>
        </div>

        {(live.error || ready.error || metrics.error) && (
          <ErrorState
            message={live.error ?? ready.error ?? metrics.error ?? ""}
            onRetry={reload}
          />
        )}
      </div>
    </>
  );
}
