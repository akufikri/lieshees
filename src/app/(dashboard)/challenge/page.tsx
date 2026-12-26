"use client";

import {
  CheckCircle2,
  Clock3,
  Database,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { DetailList } from "@/components/detail-list";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { Panel } from "@/components/panel";
import { PracticeDungeon } from "@/components/practice-dungeon";
import { RefreshButton } from "@/components/refresh-button";
import { StatGrid } from "@/components/stat-grid";
import { useApi } from "@/hooks/use-api";
import { formatDateTime, formatDecimal, formatNumber } from "@/lib/format";
import type { ChallengeMetrics } from "@/lib/types";

export default function ChallengePage() {
  const { data: metrics, error, loading, refresh } =
    useApi<ChallengeMetrics>("/api/v1/challenge/metrics");

  return (
    <>
      <PageHeader
        actions={<RefreshButton onClick={refresh} loading={loading} />}
      />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Server-authoritative visitor challenges are implemented. Guard serves
          the challenge interstitial only when a published challenge rule and
          route trigger match; the backend validates every move, consumes
          completion atomically once, and issues a short-lived Ed25519-signed
          clearance cookie checked offline by Guard. Completing a challenge is
          one signal, not proof that a visitor is human.
        </Notice>

        {error && (
          <Notice tone="warning">
            Could not load live challenge metrics: {error}
          </Notice>
        )}

        {metrics ? (
          <>
            <StatGrid
            items={[
              {
                label: "Active sessions",
                value: metrics.active_sessions,
                icon: ShieldCheck,
                hint: `${metrics.total_sessions} total stored sessions`,
              },
              {
                label: "Completed (24h)",
                value: metrics.completed_24h,
                icon: CheckCircle2,
                hint: "Atomic single-use completions",
              },
              {
                label: "Expired pending purge",
                value: metrics.expired_pending_purge,
                icon: Clock3,
                hint: `Cleanup every ${metrics.cleanup_interval_secs}s`,
              },
              {
                label: "Server authority",
                value: metrics.server_authority ? "Enabled" : "Disabled",
                icon: Database,
                hint: `Clearance key ${metrics.clearance_key_id}`,
              },
            ]}
            />
            <Panel
              title={`Challenge outcomes (${metrics.outcomes.window_days} days)`}
              description={`${formatDateTime(metrics.outcomes.window_start)} to ${formatDateTime(metrics.outcomes.window_end)}`}
            >
              {metrics.outcomes.coverage !== "complete" && (
                <Notice tone="warning" className="mb-4">
                  Coverage is {metrics.outcomes.coverage}. Aggregate outcome
                  counts are complete only for activity recorded after{" "}
                  {formatDateTime(metrics.outcomes.metrics_since)}; earlier
                  challenge history is unknown.
                </Notice>
              )}
              <DetailList
                items={[
                  {
                    label: "Issued sessions",
                    value: formatNumber(metrics.outcomes.issued),
                  },
                  {
                    label: "Completed sessions",
                    value: formatNumber(metrics.outcomes.completed),
                  },
                  {
                    label: "Expired / abandoned",
                    value: formatNumber(metrics.outcomes.expired_abandoned),
                  },
                  {
                    label: "Superseded sessions",
                    value: formatNumber(metrics.outcomes.superseded),
                  },
                  {
                    label: "Invalid attempts",
                    value: formatNumber(metrics.outcomes.invalid_attempts),
                  },
                  {
                    label: "Fallback sessions (client-reported)",
                    value: formatNumber(metrics.outcomes.fallback_sessions),
                  },
                  {
                    label: "Completion rate",
                    value:
                      metrics.outcomes.completion_rate === null
                        ? "Unknown (no issued sessions)"
                        : `${formatDecimal(metrics.outcomes.completion_rate * 100, 1)}%`,
                  },
                ]}
              />
              <p className="mt-4 text-xs text-muted-foreground">
                {metrics.outcomes.note}
              </p>
            </Panel>
          </>
        ) : (
          <Panel title="Live challenge metrics">
            <p className="flex items-center gap-2 text-sm text-muted-foreground">
              {loading && <RefreshCw className="size-4 animate-spin" />}
              {loading
                ? "Loading live challenge session counts and limits…"
                : "No live challenge metrics are available."}
            </p>
          </Panel>
        )}

        <div className="grid gap-[18px] xl:grid-cols-[minmax(0,1.25fr)_minmax(280px,0.75fr)]">
          <Panel
            title="Practice sandbox (not verification)"
            description="Client-side practice only. This sandbox creates no server session, consumes no clearance and is not used to verify visitors."
          >
            <PracticeDungeon />
          </Panel>

          <Panel title="Live implementation status">
            {metrics ? (
              <>
                <DetailList
                  items={[
                    {
                      label: "Challenge TTL",
                      value: `${metrics.challenge_ttl_secs}s`,
                    },
                    {
                      label: "Clearance TTL",
                      value: `${metrics.clearance_ttl_secs}s (cookie HttpOnly, scoped)`,
                    },
                    {
                      label: "Move budget",
                      value: `${metrics.max_moves} valid moves`,
                    },
                    {
                      label: "Invalid attempts",
                      value: `${metrics.max_invalid_attempts} before 429`,
                    },
                    {
                      label: "Issuance limits",
                      value: `${metrics.issue_limit_per_session}/min per session · ${metrics.issue_limit_per_ip}/min per IP (${metrics.issue_window_secs}s window)`,
                    },
                    {
                      label: "Accessible fallback",
                      value:
                        "Same server endpoints, TTL and limits; Text-only mode plus N/W/E/S buttons",
                    },
                    {
                      label: "Trigger modes",
                      value: "Managed route + optional static risk threshold, or Always",
                    },
                    {
                      label: "Configured exemptions",
                      value: `${metrics.challenge_exemptions.extensions.length} extensions · ${metrics.challenge_exemptions.paths.length} paths (challenge API always exempt)`,
                    },
                    {
                      label: "Snapshot safety",
                      value:
                        "Offline signature, host, scope, expiry and binding checks; no per-request database query in Guard",
                    },
                  ]}
                />
                <Notice tone="info" className="mt-4">
                  The production interstitial is served by Guard and never
                  exposes seed, full grid, answer or clearance token to
                  JavaScript. Clearance reuse is bound to the HttpOnly browser
                  cookie until the short TTL; Guard pins replay nonces in a
                  bounded in-memory cache.
                </Notice>
              </>
            ) : (
              <p className="text-sm text-muted-foreground">
                Live challenge configuration appears after the metrics endpoint
                responds.
              </p>
            )}
            <p className="mt-4 text-xs text-muted-foreground">
              Bounded risk criteria use static request traits only. Behavioral
              scoring, ML, third-party attestation and a shared cross-instance
              clearance replay store are not implemented.
            </p>
          </Panel>
        </div>
      </div>
    </>
  );
}
