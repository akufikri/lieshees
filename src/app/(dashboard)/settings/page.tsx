"use client";

import {
  Clock,
  Database,
  Globe,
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
  formatDateTime,
  formatDuration,
  formatNumber,
  formatRelative,
  formatSeconds,
} from "@/lib/format";
import type { SettingsResponse } from "@/lib/types";

export default function SettingsPage() {
  const data = useApi<SettingsResponse>("/api/v1/settings");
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

  const settings = data.data;

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Runtime settings are read-only through the dashboard. Updating them
          requires changing the backend configuration file and restarting the
          service.
        </Notice>

        <StatGrid
          items={[
            {
              label: "Snapshot version",
              value: `v${settings.snapshot_version}`,
              icon: ScrollText,
              hint: settings.last_snapshot_at
                ? `Last ${formatRelative(settings.last_snapshot_at)}`
                : "Never written",
            },
            {
              label: "Session TTL",
              value: formatDuration(settings.session_ttl_secs),
              icon: Clock,
              hint: `${formatNumber(settings.session_ttl_secs)} seconds`,
            },
            {
              label: "Snapshot TTL",
              value: formatDuration(settings.snapshot_ttl_secs),
              icon: Database,
              hint: `Refresh every ${formatDuration(
                settings.snapshot_refresh_secs,
              )}`,
            },
            {
              label: "Static frontend",
              value: settings.static_frontend_enabled
                ? "Enabled"
                : "Disabled",
              icon: Globe,
              hint: "Backend static_dir serving",
            },
          ]}
        />

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel title="Backend configuration">
            <DetailList
              items={[
                {
                  label: "Bind address",
                  value: <code className="text-xs">{settings.bind}</code>,
                },
                {
                  label: "Master key ID",
                  value: (
                    <code className="text-xs">{settings.master_key_id}</code>
                  ),
                },
                {
                  label: "Snapshot TTL",
                  value: formatSeconds(settings.snapshot_ttl_secs),
                },
                {
                  label: "Snapshot refresh",
                  value: formatSeconds(settings.snapshot_refresh_secs),
                },
                {
                  label: "Session TTL",
                  value: formatSeconds(settings.session_ttl_secs),
                },
                {
                  label: "Login max failures",
                  value: formatNumber(settings.login_max_failures),
                },
                {
                  label: "Login window",
                  value: formatSeconds(settings.login_window_secs),
                },
              ]}
            />
          </Panel>

          <Panel title="Security and runtime controls">
            <DetailList
              items={[
                {
                  label: "Argon2 memory",
                  value: `${formatNumber(settings.argon2_memory_kib)} KiB`,
                },
                {
                  label: "Argon2 iterations",
                  value: formatNumber(settings.argon2_iterations),
                },
                {
                  label: "Argon2 parallelism",
                  value: formatNumber(settings.argon2_parallelism),
                },
                {
                  label: "Secure cookies",
                  value: (
                    <CheckValue
                      ok={settings.secure_cookies}
                      yes="Enabled"
                      no="Disabled"
                    />
                  ),
                },
                {
                  label: "Static frontend",
                  value: (
                    <CheckValue
                      ok={settings.static_frontend_enabled}
                      yes="Enabled"
                      no="Disabled"
                    />
                  ),
                },
                {
                  label: "Challenge exemptions",
                  value: `${settings.challenge_exemptions.extensions.length} extensions · ${settings.challenge_exemptions.paths.length} paths`,
                },
                {
                  label: "Last snapshot",
                  value: settings.last_snapshot_at
                    ? formatDateTime(settings.last_snapshot_at)
                    : "Never",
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
