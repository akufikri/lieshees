import type { Metadata } from "next";
import Link from "next/link";
import {
  CodeBlock,
  DocsCallout,
  DocsPageHeader,
  DocsPager,
  DocsSection,
  DocsTable,
  InlineCode,
} from "@/components/docs-content";
import { docsPager } from "@/lib/docs";

export const metadata: Metadata = {
  title: "API reference",
  description:
    "Authentication, endpoint groups, pagination, errors, and current backend limits.",
};

const { previous, next } = docsPager("/docs/api/");

function EndpointTable({
  rows,
}: {
  rows: Array<[method: string, path: string, purpose: string]>;
}) {
  return (
    <DocsTable>
      <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
        <tr>
          <th scope="col" className="px-4 py-3 font-medium">
            Method
          </th>
          <th scope="col" className="px-4 py-3 font-medium">
            Path
          </th>
          <th scope="col" className="px-4 py-3 font-medium">
            Purpose
          </th>
        </tr>
      </thead>
      <tbody className="divide-y divide-border">
        {rows.map(([method, path, purpose]) => (
          <tr key={`${method} ${path}`}>
            <td className="whitespace-nowrap px-4 py-3 align-top font-mono text-xs font-medium text-primary">
              {method}
            </td>
            <td className="whitespace-nowrap px-4 py-3 align-top">
              <code className="font-mono text-xs text-foreground">{path}</code>
            </td>
            <td className="px-4 py-3 align-top text-muted-foreground">
              {purpose}
            </td>
          </tr>
        ))}
      </tbody>
    </DocsTable>
  );
}

export default function DocsApiPage() {
  return (
    <>
      <DocsPageHeader
        section="API reference"
        title="Control plane API"
        description="The Rust backend serves the JSON API and the static dashboard from the same origin. Browser mutations use a session cookie plus CSRF header; automation can use bearer tokens for authorized calls."
      />

      <div className="grid gap-10">
        <DocsSection
          id="conventions"
          title="Request conventions"
        >
          <p className="text-sm leading-6 text-muted-foreground">
            The local base URL is{" "}
            <InlineCode>http://127.0.0.1:8081</InlineCode>. Send JSON request
            bodies with <InlineCode>Content-Type: application/json</InlineCode>.
            Paginated list endpoints accept <InlineCode>limit</InlineCode>{" "}
            (1–200) and an opaque <InlineCode>cursor</InlineCode>, and return{" "}
            <InlineCode>{'{ items, next_cursor }'}</InlineCode>.
          </p>
          <CodeBlock label="request headers">{`# Browser session authentication
Cookie: <HttpOnly session cookie>
X-CSRF-Token: <csrf_token returned at login>

# Bearer authentication (no CSRF token required)
Authorization: Bearer <token>`}</CodeBlock>
          <CodeBlock label="error envelope">{`{
  "error": {
    "code": "validation_failed",
    "message": "human-readable description",
    "details": null,
    "request_id": "<request id>"
  }
}`}</CodeBlock>
          <DocsCallout tone="info">
            Keep raw tokens, session cookies, master keys, and{" "}
            <InlineCode>admin-bootstrap.txt</InlineCode> out of logs, tickets,
            and source control. Errors include a request ID for correlation
            with backend logs.
          </DocsCallout>
        </DocsSection>

        <DocsSection id="auth" title="Authentication and sessions">
          <p className="text-sm leading-6 text-muted-foreground">
            Login requires a username, password, and exactly one of{" "}
            <InlineCode>totp_code</InlineCode> or{" "}
            <InlineCode>recovery_code</InlineCode>. A browser login sets an
            HttpOnly session cookie and returns a CSRF token. See{" "}
            <Link
              href="/docs/login/"
              className="font-medium text-primary underline-offset-4 hover:underline"
            >
              Sign in
            </Link>{" "}
            for the complete walkthrough and TOTP setup.
          </p>
          <EndpointTable
            rows={[
              ["POST", "/api/v1/auth/login", "Sign in with password and TOTP or recovery code; returns user and CSRF token."],
              ["POST", "/api/v1/auth/logout", "Revoke the current session; requires session cookie and CSRF token."],
              ["GET", "/api/v1/auth/session", "Read the current authentication state and user."],
            ]}
          />
          <p className="text-sm leading-6 text-muted-foreground">
            Create bearer tokens with{" "}
            <InlineCode>lieshees-backend create-token</InlineCode>. The CLI
            stores only token metadata and hashes; the raw token is shown once.
            Optional expiry is set with{" "}
            <InlineCode>--expires-in-days</InlineCode>.
          </p>
        </DocsSection>

        <DocsSection id="domains" title="Domains">
          <EndpointTable
            rows={[
              ["GET", "/api/v1/domains", "List domains with cursor pagination."],
              ["POST", "/api/v1/domains", "Create a pending domain and return its one-time verification token."],
              ["GET", "/api/v1/domains/{id}", "Read one domain, verification state, and upstream."],
              ["PATCH", "/api/v1/domains/{id}", "Update the upstream origin."],
              ["POST", "/api/v1/domains/{id}/verification", "Reissue a one-time TXT token for a pending domain."],
              ["POST", "/api/v1/domains/{id}/verify", "Check the DNS TXT record and verify the domain."],
            ]}
          />
          <p className="text-sm leading-6 text-muted-foreground">
            Upstreams must be <InlineCode>http://</InlineCode> or{" "}
            <InlineCode>https://</InlineCode> origins with no credentials,
            path, query, or fragment. A domain must be verified before policies
            can be created or published. See{" "}
            <Link
              href="/docs/domains/"
              className="font-medium text-primary underline-offset-4 hover:underline"
            >
              Verify a domain
            </Link>
            .
          </p>
        </DocsSection>

        <DocsSection id="policies" title="Policies">
          <EndpointTable
            rows={[
              ["GET", "/api/v1/policies", "List policy versions; filter by domain_id and state."],
              ["POST", "/api/v1/policies", "Create a draft policy document for a verified domain."],
              ["GET", "/api/v1/policies/{id}", "Read one policy version."],
              ["POST", "/api/v1/policies/{id}/publish", "Publish a draft, supersede the previous version, and write the snapshot."],
              ["POST", "/api/v1/policies/{id}/rollback", "Restore a superseded version and increment the snapshot version."],
            ]}
          />
          <p className="text-sm leading-6 text-muted-foreground">
            Observe documents use <InlineCode>{'{"mode":"observe"}'}</InlineCode>.
            Challenge documents require a bounded{" "}
            <InlineCode>paths</InlineCode> list and a{" "}
            <InlineCode>trigger</InlineCode> of{" "}
            <InlineCode>managed</InlineCode> or{" "}
            <InlineCode>always</InlineCode>. See{" "}
            <Link
              href="/docs/policies/"
              className="font-medium text-primary underline-offset-4 hover:underline"
            >
              Policies and Guard
            </Link>
            .
          </p>
        </DocsSection>

        <DocsSection id="challenge" title="Visitor challenge API">
          <p className="text-sm leading-6 text-muted-foreground">
            These endpoints are public by design and do not require admin auth
            or CSRF. Issuance sets an HttpOnly, SameSite=Lax binding cookie.
            Completion sets a signed HttpOnly clearance cookie. The server
            stores challenge state and validates every move; never send a
            client-side solved flag.
          </p>
          <EndpointTable
            rows={[
              ["POST", "/api/v1/challenge/sessions", "Issue an opaque challenge session and binding cookie."],
              ["GET", "/api/v1/challenge/sessions/{id}", "Resume a bound active challenge observation."],
              ["POST", "/api/v1/challenge/sessions/{id}/moves", "Submit one server-validated move; completion sets clearance."],
              ["GET", "/api/v1/challenge/metrics", "Admin-only aggregate challenge metrics and 7-day outcomes."],
            ]}
          />
        </DocsSection>

        <DocsSection id="operations" title="Operations and health">
          <EndpointTable
            rows={[
              ["GET", "/api/v1/summary", "Counts and snapshot version; alias of /api/v1/metrics."],
              ["GET", "/api/v1/traffic", "14-day stored event aggregates."],
              ["GET", "/api/v1/events", "Stored events (read-only)."],
              ["GET", "/api/v1/incidents", "Stored incidents (read-only)."],
              ["GET", "/api/v1/audit", "Admin audit log with filters."],
              ["GET", "/api/v1/rate-limits", "Login limiter configuration and throttling status."],
              ["GET", "/api/v1/decoy", "Recorded decoy sessions."],
              ["GET", "/api/v1/storage", "SQLite and snapshot storage state."],
              ["GET", "/api/v1/security", "Secret and token metadata."],
              ["GET", "/api/v1/settings", "Runtime configuration reported by the backend."],
              ["GET", "/health/live", "Liveness probe."],
              ["GET", "/health/ready", "Database, master key, and snapshot writer readiness."],
            ]}
          />
          <DocsCallout tone="info">
            <InlineCode>/api/v1/summary</InlineCode> exists as an alias of{" "}
            <InlineCode>/api/v1/metrics</InlineCode> because some browser
            extensions block the metrics path. Both routes are served by the
            same backend handler.
          </DocsCallout>
        </DocsSection>

        <DocsSection id="limits" title="Current limits">
          <ul className="grid gap-3 text-sm leading-6 text-muted-foreground">
            {[
              "Request telemetry is opt-in and bounded. Traffic views include stored events only and do not prove complete coverage.",
              "Guard traffic throttling and temporary block rules are not implemented.",
              "Production decoy routing is not implemented. The repository includes an isolated decoy lab crate only. Challenge verification uses server-authoritative state and offline Guard clearance checks with bounded static request risk only; there is no ML/behavioral scoring or third-party attestation.",
              "Expired challenge rows are purged on a periodic loop. Backup automation, retention previews, and other retention cleanups are not implemented.",
              "Incident review mutations and analyst notes are not implemented.",
              "Master-key rotation and HTTP API-token management are not implemented.",
              "PostgreSQL, post-quantum cryptography, and AI detection are not implemented.",
              "Offline GeoIP/ASN enrichment is optional and requires local MMDB files; missing, stale, corrupt, or non-public sources return explicit non-geographic statuses rather than fabricated values.",
            ].map((item) => (
              <li key={item} className="flex gap-3">
                <span className="mt-2.5 size-1.5 shrink-0 rounded-full bg-muted-foreground" />
                <span>{item}</span>
              </li>
            ))}
          </ul>
          <p className="text-sm leading-6 text-muted-foreground">
            Check the dashboard{" "}
            <InlineCode>System health</InlineCode> page for live readiness and{" "}
            <InlineCode>Settings</InlineCode> for the active configuration.
          </p>
        </DocsSection>
      </div>

      <DocsPager previous={previous} next={next} />
    </>
  );
}
