"use client";

import {
  Activity,
  Clock,
  Database,
  Gauge,
  User,
} from "lucide-react";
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
import { formatNumber, formatSeconds } from "@/lib/format";
import type { RateLimitsResponse } from "@/lib/types";

export default function RateLimitsPage() {
  const data = useApi<RateLimitsResponse>("/api/v1/rate-limits");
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

  const limits = data.data;

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice>
          Traffic throttling rules are not implemented in the backend yet. Only
          the backend login rate limiter below is active.
        </Notice>

        <StatGrid
          items={[
            {
              label: "Max login failures",
              value: formatNumber(limits.login.max_failures),
              icon: Gauge,
              hint: "Per limiter window",
            },
            {
              label: "Login window",
              value: formatSeconds(limits.login.window_secs),
              icon: Clock,
              hint: "Rolling limiter window",
            },
            {
              label: "Limiter scope",
              value: limits.login.scope,
              icon: User,
              hint: "Failure counter key",
            },
            {
              label: "Limiter storage",
              value: limits.login.storage,
              icon: Database,
              hint: "Resets on backend restart",
            },
          ]}
        />

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel
            title="Login rate limiter"
            action={<StatusBadge value="enabled" label="Active" />}
          >
            <DetailList
              items={[
                {
                  label: "Maximum failures",
                  value: formatNumber(limits.login.max_failures),
                },
                {
                  label: "Window",
                  value: formatSeconds(limits.login.window_secs),
                },
                {
                  label: "Scope",
                  value: <code className="text-xs">{limits.login.scope}</code>,
                },
                {
                  label: "Storage",
                  value: (
                    <code className="text-xs">{limits.login.storage}</code>
                  ),
                },
              ]}
            />
            <Notice tone="info" className="mt-4">
              Failed sign-in attempts are tracked per username and source IP.
              Exceeding the limit returns HTTP 429 with a Retry-After value.
            </Notice>
          </Panel>

          <Panel
            title="Traffic throttling"
            action={
              <StatusBadge value="disabled" label="Not enforced" />
            }
          >
            <DetailList
              items={[
                {
                  label: "Enforcement",
                  value: limits.traffic.enforcement ? "Enabled" : "Disabled",
                },
                {
                  label: "Rule management",
                  value: "Not implemented",
                },
                {
                  label: "Traffic counters",
                  value: "Not available",
                },
              ]}
            />
            <Notice tone="info" className="mt-4">
              {limits.traffic.note}
            </Notice>
            <div className="mt-4 flex items-start gap-2 rounded-lg border border-dashed border-border p-3 text-xs leading-relaxed text-muted-foreground">
              <Activity className="mt-0.5 size-4 shrink-0" />
              Request throttling, challenge actions and temporary block rules
              are outside the current backend implementation.
            </div>
          </Panel>
        </div>

        {data.error && (
          <ErrorState message={data.error} onRetry={data.refresh} />
        )}
      </div>
    </>
  );
}
