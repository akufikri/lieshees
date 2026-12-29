import type { Metadata } from "next";
import Link from "next/link";
import {
  CodeBlock,
  DocsCallout,
  DocsPageHeader,
  DocsPager,
  DocsSection,
  DocsStep,
  DocsStepList,
  DocsTable,
  InlineCode,
} from "@/components/docs-content";
import { docsPager } from "@/lib/docs";

export const metadata: Metadata = {
  title: "Policies and Guard",
  description:
    "Create observe or challenge policies, publish a Guard snapshot, test a route, and roll back.",
};

const { previous, next } = docsPager("/docs/policies/");

export default function DocsPoliciesPage() {
  return (
    <>
      <DocsPageHeader
        section="Policies and Guard"
        title="Publish policies and run Guard"
        description="Policies are versioned per domain. Publishing writes a validated snapshot that Guard reads at startup and while it runs. Start in observe mode, verify the upstream path, then enable the challenge gate where it belongs."
      />

      <div className="grid gap-10">
        <DocsSection
          id="lifecycle"
          title="How versions move"
          description="A domain can have drafts, one published version, and superseded versions. Publishing or rolling back increments the snapshot version."
        >
          <DocsTable>
            <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  State
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Meaning
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[
                ["draft", "Editable document; not yet included in the Guard snapshot."],
                ["published", "Current policy for the domain; included in the snapshot and marks the domain active."],
                ["superseded", "Previous published version; available as a rollback target."],
              ].map(([state, meaning]) => (
                <tr key={state}>
                  <td className="whitespace-nowrap px-4 py-3 align-top">
                    <InlineCode>{state}</InlineCode>
                  </td>
                  <td className="px-4 py-3 align-top text-muted-foreground">
                    {meaning}
                  </td>
                </tr>
              ))}
            </tbody>
          </DocsTable>
        </DocsSection>

        <DocsSection
          id="documents"
          title="Policy documents"
          description="Two modes are supported. Observe passes verified traffic through unchanged; challenge gates matching routes with the visitor interstitial."
        >
          <p className="text-sm leading-6 text-muted-foreground">
            Observe is the safe first step. The document must be exactly{" "}
            <InlineCode>{'{"mode":"observe"}'}</InlineCode>; an optional{" "}
            <InlineCode>scoring</InlineCode> object is also accepted.
          </p>
          <CodeBlock label="observe policy">{`{
  "mode": "observe"
}`}</CodeBlock>
          <p className="text-sm leading-6 text-muted-foreground">
            Challenge policies require an explicit trigger and at least one
            bounded route scope. <InlineCode>managed</InlineCode> triggers when
            a scope matches and the bounded static risk meets the optional
            threshold; <InlineCode>always</InlineCode> challenges every matched
            route. A route scope ending in <InlineCode>{"/*"}</InlineCode> covers
            both the bare prefix and its subtree.
          </p>
          <CodeBlock label="challenge policy">{`{
  "mode": "challenge",
  "challenge": {
    "trigger": "managed",
    "paths": ["/protected/*", "/checkout/*"],
    "risk_threshold": 0.5,
    "difficulty": "standard",
    "variant": 7
  }
}`}</CodeBlock>
          <DocsCallout tone="info">
            A challenge gate is not application authentication. A capable
            visitor or agent can still solve the dungeon legitimately. The gate
            raises the cost of automated access and records challenge and
            clearance events; it does not replace upstream authentication.
          </DocsCallout>
        </DocsSection>

        <DocsSection
          id="workflow"
          title="Step-by-step rollout"
        >
          <DocsStepList>
            <DocsStep number="01" title="Create a draft">
              <p>
                In the dashboard open{" "}
                <strong className="font-medium text-foreground">Policies</strong>{" "}
                and create a draft for a verified domain, or call the API.
                Creating a policy requires a verified domain.
              </p>
              <CodeBlock label="http">{`POST /api/v1/policies
Content-Type: application/json

{
  "domain_id": "<domain-id>",
  "document": { "mode": "observe" }
}

# Response: 201 with the policy id, version, and draft state.`}</CodeBlock>
            </DocsStep>

            <DocsStep number="02" title="Publish the snapshot">
              <p>
                Publish the draft. Publishing supersedes the previous published
                version, marks the domain active, and writes the snapshot file
                consumed by Guard.
              </p>
              <CodeBlock label="http">{`POST /api/v1/policies/{id}/publish

# Response includes the published policy and the new snapshot_version.`}</CodeBlock>
            </DocsStep>

            <DocsStep number="03" title="Start Guard">
              <p>
                With a valid non-empty snapshot in place, start Guard through
                the launcher or the binary. Guard validates the snapshot at
                startup and refuses to serve without one.
              </p>
              <CodeBlock label="terminal">{`# From the repository root
pnpm guard

# Or run the binary directly
lieshees-guard --config examples/guard.json`}</CodeBlock>
            </DocsStep>

            <DocsStep number="04" title="Test on loopback before public traffic">
              <p>
                Send a request to Guard with the protected hostname in the{" "}
                <InlineCode>Host</InlineCode> header. In observe mode the
                upstream response should match the origin. For a challenge
                route, expect an HTML interstitial with HTTP 403 until a valid
                clearance is obtained.
              </p>
              <CodeBlock label="terminal">{`curl -i -H 'Host: app.example.com' \\
  http://127.0.0.1:8080/

# Challenge route:
curl -i -H 'Host: app.example.com' \\
  http://127.0.0.1:8080/protected/dashboard
# HTTP 403 · Verification required`}</CodeBlock>
              <p>
                Do not switch public DNS or tunnel routing until the upstream
                response and challenge behavior are verified on loopback.
              </p>
            </DocsStep>

            <DocsStep number="05" title="Iterate or roll back">
              <p>
                To return to a previous version, roll back to a superseded
                version. Rollback restores that version as published and
                increments the snapshot version. Otherwise create a new draft
                and publish it.
              </p>
              <CodeBlock label="http">{`POST /api/v1/policies/{id}/rollback

# {id} is the superseded policy version you want to restore.`}</CodeBlock>
            </DocsStep>
          </DocsStepList>
        </DocsSection>

        <DocsSection
          id="challenge-defaults"
          title="Challenge defaults"
          description="Guard and the challenge backend share bounded limits. These are the shipped defaults; configuration can set tighter values within their allowed ranges."
        >
          <DocsTable>
            <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Setting
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Default
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Behavior
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[
                ["challenge_ttl_secs", "300 s", "Session lifetime before it expires."],
                ["clearance_ttl_secs", "90 s", "Signed clearance lifetime; must not exceed challenge TTL."],
                ["challenge_max_moves", "60", "Valid move budget for an active session."],
                ["challenge_max_invalid_attempts", "5", "Invalid attempts allowed before the session closes."],
                ["challenge_issue_per_session", "10/min", "Issuance limit per session."],
                ["challenge_issue_per_ip", "30/min", "Issuance limit per source IP."],
              ].map(([setting, value, behavior]) => (
                <tr key={setting}>
                  <td className="whitespace-nowrap px-4 py-3 align-top">
                    <InlineCode>{setting}</InlineCode>
                  </td>
                  <td className="whitespace-nowrap px-4 py-3 align-top font-medium text-foreground">
                    {value}
                  </td>
                  <td className="px-4 py-3 align-top text-muted-foreground">
                    {behavior}
                  </td>
                </tr>
              ))}
            </tbody>
          </DocsTable>
          <p className="text-sm leading-6 text-muted-foreground">
            Challenge paths are canonicalized before matching. Static/runtime
            extensions and a small set of well-known paths are exempt by
            default; the exemption lists are copied into the snapshot and
            enforced by Guard and challenge issuance. Never put protected
            content behind an exempt path or extension.
          </p>
        </DocsSection>

        <DocsSection
          id="guard-config"
          title="Guard configuration"
          description="Review bind addresses, TLS, snapshot path, and challenge backend URL before starting Guard."
        >
          <CodeBlock label="guard config (abridged)">{`{
  "bind": "127.0.0.1:8080",
  "status_bind": "127.0.0.1:9090",
  "snapshot_path": "/var/lib/lieshees/snapshot.json",
  "challenge_backend_url": "http://127.0.0.1:8081",
  "challenge_frame_ancestors": [],
  "security_headers": {
    "enabled": true,
    "hsts_max_age_secs": 31536000,
    "hsts_include_subdomains": false
  }
}`}</CodeBlock>
          <p className="text-sm leading-6 text-muted-foreground">
            Guard validates the host and upstream through the shared core
            library; unknown hosts fail closed. Baseline security headers are
            added only when the upstream does not already set them. HSTS is
            emitted only when Guard terminates TLS.
          </p>
        </DocsSection>

        <DocsSection
          id="telemetry"
          title="Request telemetry"
          description="Telemetry is opt-in. Enable it for both the backend and Guard when you want stored events and traffic views."
        >
          <p className="text-sm leading-6 text-muted-foreground">
            Set <InlineCode>LIESHEES_TELEMETRY=1</InlineCode> for both processes.
            The launcher creates a dedicated loopback{" "}
            <InlineCode>telemetry.token</InlineCode>. Guard keeps a bounded
            nonblocking queue and can spool events to a local SQLite file; the
            default spool retains at most 10,000 events and 16 MiB of database
            pages.
          </p>
          <p className="text-sm leading-6 text-muted-foreground">
            Events contain verified host, method, UTC time, status class,
            duration, outcome, snapshot version, action, risk score, risk
            state, route label, and bounded reason IDs. Request paths, queries,
            headers, cookies, bodies, IP addresses, and identities are not
            recorded.
          </p>
        </DocsSection>

        <DocsSection id="limits" title="Current limits">
          <p className="text-sm leading-6 text-muted-foreground">
            Guard traffic throttling and temporary block rules are not
            implemented. Production decoy routing is not implemented; the
            repository includes an isolated decoy lab crate only. Risk scoring
            uses bounded static request traits only, with no ML, behavioral
            time-series, or third-party attestation. Backup automation and
            other retention cleanups remain unimplemented.
          </p>
          <p className="text-sm leading-6 text-muted-foreground">
            See the{" "}
            <Link href="/docs/api/" className="font-medium text-primary underline-offset-4 hover:underline">
              API reference
            </Link>{" "}
            for endpoint shapes and operational checks.
          </p>
        </DocsSection>
      </div>

      <DocsPager previous={previous} next={next} />
    </>
  );
}
