import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { Panel } from "@/components/panel";
import { TextLink } from "@/components/link-button";

function CodeBlock({ children }: { children: string }) {
  return (
    <pre className="overflow-x-auto whitespace-pre-wrap break-all rounded-[10px] border border-border bg-[#f8faf6] p-3 font-mono text-xs leading-relaxed">
      {children}
    </pre>
  );
}

export default function DocsPage() {
  return (
    <>
      <PageHeader />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          This guide documents the current Rust backend and dashboard behavior
          in this repository. Design notes under local <code>docs/</code> are
          not part of the shipped repository.
        </Notice>

        <div className="grid gap-[18px] lg:grid-cols-2">
          <Panel title="Authentication and CSRF">
            <div className="grid gap-3 text-sm leading-relaxed text-muted-foreground">
              <p>
                Sign in through{" "}
                <code className="text-foreground">POST /api/v1/auth/login</code>{" "}
                with username, password and exactly one of a TOTP code or a
                one-time recovery code.
              </p>
              <p>
                A successful browser sign-in sets an{" "}
                <code className="text-foreground">HttpOnly</code>,{" "}
                <code className="text-foreground">SameSite=Strict</code> session
                cookie and returns a CSRF token. Every mutation from the
                dashboard sends that token as{" "}
                <code className="text-foreground">X-CSRF-Token</code>.
              </p>
              <p>
                The dashboard keeps the CSRF token in session storage for the
                current tab. If the token is missing, sign in again. Bearer
                tokens can also call the API directly for authorized reads and
                mutations without CSRF.
              </p>
            </div>
            <CodeBlock>{`POST /api/v1/auth/login
{ "username": "admin", "password": "...", "totp_code": "123456" }

POST /api/v1/auth/logout    (session cookie + X-CSRF-Token)
GET  /api/v1/auth/session`}</CodeBlock>
          </Panel>

          <Panel title="Domain onboarding and verification">
            <div className="grid gap-3 text-sm leading-relaxed text-muted-foreground">
              <p>
                Create a domain with a hostname and upstream origin. The origin
                must be an{" "}
                <code className="text-foreground">http://</code> or{" "}
                <code className="text-foreground">https://</code> URL with no
                credentials, path, query or fragment.
              </p>
              <p>
                New domains start pending. Publish the returned one-time token
                as a DNS TXT record at{" "}
                <code className="text-foreground">
                  _lieshees-verify.&lt;hostname&gt;
                </code>
                , then verify the domain. Tokens expire after 24 hours and can
                be reissued for pending domains.
              </p>
              <p>
                The backend stores only a hash of the verification token. Copy
                the token value when it is returned; it cannot be retrieved
                later.
              </p>
            </div>
            <CodeBlock>{`POST /api/v1/domains
{ "hostname": "app.example", "upstream": "https://origin.example" }

POST /api/v1/domains/{id}/verification   -> reissue one-time TXT token
POST /api/v1/domains/{id}/verify         -> check DNS TXT record
PATCH /api/v1/domains/{id}               -> { "upstream": "..." }`}</CodeBlock>
          </Panel>

          <Panel title="Policies and Guard snapshots">
            <div className="grid gap-3 text-sm leading-relaxed text-muted-foreground">
              <p>
                Policies are versioned per domain. Drafts can be listed and
                reviewed, then published. Publishing supersedes the previous
                published version, marks the domain active and writes the Guard
                snapshot file.
              </p>
              <p>
                Rolling back requires a superseded version and a currently
                published version. Rollback restores the selected version and
                increments the snapshot version.
              </p>
              <p>
                Policy documents support{" "}
                <code className="text-foreground">
                  {'{"mode":"observe"}'}
                </code>{" "}
                and rule-triggered challenge mode. Challenge rules define
                comma-separated route scopes, trigger{" "}
                <code className="text-foreground">managed</code> or{" "}
                <code className="text-foreground">always</code>, an optional
                static risk threshold, difficulty and variant. Publishing a
                challenge policy includes the clearance public key in the Guard
                snapshot.
              </p>
            </div>
            <CodeBlock>{`POST /api/v1/policies
{
  "domain_id": "<uuid>",
  "document": { "mode": "observe" }
}

Challenge document:
{
  "mode": "challenge",
  "challenge": {
    "trigger": "managed",
    "paths": ["/protected/*"],
    "risk_threshold": 0.5,
    "difficulty": "standard",
    "variant": 7
  }
}

POST /api/v1/policies/{id}/publish
POST /api/v1/policies/{id}/rollback
GET  /api/v1/policies?domain_id=<uuid>&state=draft&limit=50`}</CodeBlock>
          </Panel>

          <Panel title="Operations and health endpoints">
            <div className="grid gap-3 text-sm leading-relaxed text-muted-foreground">
              <p>
                Reads are paginated with{" "}
                <code className="text-foreground">limit</code> (1–200) and an
                opaque <code className="text-foreground">cursor</code>. The
                response envelope is{" "}
                <code className="text-foreground">
                  {"{ items, next_cursor }"}
                </code>
                . Errors use{" "}
                <code className="text-foreground">
                  {"{ error: { code, message, details, request_id } }"}
                </code>
                .
              </p>
            </div>
            <div className="mt-3 grid gap-1.5 text-sm">
              {[
                ["GET /api/v1/summary", "Counts and snapshot version (alias: /metrics)"],
                ["POST /api/v1/challenge/sessions", "Public visitor challenge issuance (opaque ID + HttpOnly binding cookie)"],
                ["GET /api/v1/challenge/sessions/{id}", "Resume a bound active challenge observation"],
                ["POST /api/v1/challenge/sessions/{id}/moves", "Server-validated move; atomic completion sets clearance"],
                ["GET /api/v1/challenge/metrics", "Admin aggregate challenge counts and limits"],
                ["GET /api/v1/traffic", "14-day event aggregates"],
                ["GET /api/v1/events", "Stored events (read-only)"],
                ["GET /api/v1/incidents", "Stored incidents (read-only)"],
                ["GET /api/v1/audit", "Admin audit log filters"],
                ["GET /api/v1/rate-limits", "Login limiter config"],
                ["GET /api/v1/decoy", "Recorded decoy sessions"],
                ["GET /api/v1/storage", "SQLite and snapshot storage"],
                ["GET /api/v1/security", "Secret and token metadata"],
                ["GET /api/v1/settings", "Runtime configuration"],
                ["GET /health/live", "Liveness probe"],
                ["GET /health/ready", "DB + snapshot writer readiness"],
              ].map(([endpoint, description]) => (
                <div
                  key={endpoint}
                  className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 border-b border-border pb-1.5 last:border-0"
                >
                  <code className="text-xs text-foreground">{endpoint}</code>
                  <span className="text-xs text-muted-foreground">
                    {description}
                  </span>
                </div>
              ))}
            </div>
          </Panel>
        </div>

        <Panel title="Current backend limits">
          <ul className="grid gap-2 text-sm leading-relaxed text-muted-foreground sm:grid-cols-2">
            {[
              "Request telemetry is opt-in and bounded; traffic views include stored events only and do not prove complete coverage.",
              "Guard traffic throttling and temporary block rules are not implemented.",
              "Decoy routing is not implemented. Challenge verification uses server-authoritative state and offline Guard clearance checks, with bounded static request risk only (no ML/behavioral scoring or third-party attestation).",
              "Expired challenge rows are purged on a periodic loop; backup automation and other retention cleanups are not implemented.",
              "Incident review mutations and analyst notes are not implemented.",
              "Master-key rotation and HTTP API-token management are not implemented.",
              "PostgreSQL, post-quantum cryptography and AI detection are not implemented.",
            ].map((item) => (
              <li key={item} className="flex items-start gap-2">
                <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-muted-foreground" />
                {item}
              </li>
            ))}
          </ul>
          <div className="mt-4 text-sm text-muted-foreground">
            Check{" "}
            <TextLink href="/system-health">System health</TextLink> for live
            backend readiness and{" "}
            <TextLink href="/settings">Settings</TextLink> for the active
            configuration.
          </div>
        </Panel>
      </div>
    </>
  );
}
