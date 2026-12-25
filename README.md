# Lieshees

Self-hosted web defense and deception gateway: observe suspicious automation,
apply bounded per-domain controls, and investigate interactions with isolated
decoys. One installation protects multiple domains; the data plane and control
plane are Rust, the future dashboard is Astro.

Status: Draft v0.2. Early Phase 1 implementation exists: the Rust
`lieshees-guard` proxy and shared snapshot validation crate. Control plane,
SQLite storage, detection actions, challenge, decoy and Astro dashboard are not
built yet. Decisions marked provisional are tracked in
[`docs/DECISIONS.md`](docs/DECISIONS.md).

## Architecture at a glance

```text
Client -> ingress/TLS -> host validation -> policy snapshot -> signals
       -> decision -> upstream OR challenge OR short block OR isolated decoy
       -> bounded event queue -> background writer -> storage
```

- Guard (data plane) never queries the database per request; it runs an
  immutable validated policy snapshot with explicit TTL.
- Backend (control plane) manages admins, domains, policy versions, incidents,
  SQLite storage, audit and backups. Admin API is not public by default.
- SQLite is the single-host default; PostgreSQL is optional only after
  measured need. No multi-tenant isolation guarantee.
- Everything is read-only toward third parties; decoys are synthetic and
  isolated, with no production data or unrestricted egress.

## Documents

| File | Covers |
|---|---|
| [`docs/PRD.md`](docs/PRD.md) | Product vision, users, scope, priorities, roadmap, risks |
| [`docs/SPEC.md`](docs/SPEC.md) | Behavior requirements S-01..S-08 and acceptance criteria |
| [`docs/TRD.md`](docs/TRD.md) | Technical requirements TR-01..TR-10, failure and crypto rules |
| [`docs/SPEC-TASK.md`](docs/SPEC-TASK.md) | Phased task breakdown F0..F7 with gates |
| [`docs/CORE-ARCH.md`](docs/CORE-ARCH.md) | Guard data plane, request lifecycle, failure modes |
| [`docs/BACKEND-ARCH.md`](docs/BACKEND-ARCH.md) | Control plane components, API outline, config publication |
| [`docs/DATABASE-DESIGN.md`](docs/DATABASE-DESIGN.md) | Logical schema, indexes, storage, backup and Postgres path |
| [`docs/SECURITY.md`](docs/SECURITY.md) | Threat model, trust boundaries, crypto, key lifecycle |
| [`docs/DESIGN-SYSTEM.md`](docs/DESIGN-SYSTEM.md) | UI direction, tokens, components, dashboard and challenge UX |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | Resolved defaults for TLS, auth, retention, API, failure, UX |

## Build and run

Requires Rust 1.85+ (builds with 1.100.1). Workspace crates:

- `crates/lieshees-core` — validated snapshot, host canonicalization and
  upstream URL rules.
- `crates/lieshees-guard` — Rust HTTP(S) reverse proxy binary.

```bash
cargo test --workspace
cargo run --release --bin lieshees-guard -- --config examples/guard.json
```

`examples/guard.json` listens on `127.0.0.1:8080` (public proxy) and
`127.0.0.1:9090` (health/metrics) and reads `examples/snapshot.json`, which
routes `app.example.test` to `http://127.0.0.1:3000`. Adjust both files before
use. A real upstream on port 3000 must be running; test the route with:

```bash
curl -i -H 'Host: app.example.test' http://127.0.0.1:8080/
curl -s http://127.0.0.1:9090/health/ready
curl -s http://127.0.0.1:9090/metrics
```

Guard capabilities in this slice:

- Exact allowlisted domain-to-upstream routing; unknown Host returns 421 and
  never reaches an upstream.
- Snapshot file validation on startup, atomic hot reload, expiry fail-closed.
- Bounded request headers, body (buffered, default 1 MiB), concurrent requests
  and connections; per-request upstream timeout; header read timeout.
- Strips hop-by-hop headers and untrusted forwarding headers; preserves
  streaming response bodies.
- Inbound TLS termination with SNI allowlist (`tls` cert/key in config) and
  verified TLS upstreams; TLS Host must match SNI, and duplicate Host or
  conflicting absolute-form request authority is rejected.
- Status listener: `/health/live`, `/health/ready`, `/metrics`.
- Graceful shutdown on SIGINT/SIGTERM with a bounded drain.
- Excluded for now: CONNECT, upgrades/WebSockets, streaming request bodies.

## Resolved defaults (v0.2)

Full detail and rationale in [`docs/DECISIONS.md`](docs/DECISIONS.md):

- Guard terminates TLS by default; unknown or ambiguous hosts fail closed.
- Domain ownership is proven by DNS TXT at `_lieshees-verify.<host>` before
  activation; no HTTP fetch or upstream-based proof.
- Default failure mode is fail-closed; fail-open is explicit per public route.
- Admin access: Argon2id, session cookie + CSRF, Bearer tokens, TOTP MFA.
- Retention: events 7d, incidents 90d, audit 365d; daily SQLite backups.
- API: `/api/v1`, JSON, cursor pagination, versioned errors, `X-Request-Id`.
- Accessible challenge fallback uses the same server-side state model.
- Performance targets are derived from a recorded Phase 1 baseline, not invented.

## Roadmap summary

| Phase | Scope | Gate |
|---|---|---|
| 0 | Threat model, deployment/TLS design, benchmark plan, repo setup | Reviewed threat model and boundaries |
| 1 | Rust proxy foundation and routing | Correct routing, documented failure behavior |
| 2 | Backend, SQLite, admin auth, policy versions | Atomic publish/rollback, restore tested |
| 3 | Detection, bounded telemetry, health | Labeled evaluation, monitor-only evidence |
| 4 | Rate limits, blocks, exemptions, failure policy | Reversible staged rollout |
| 5 | Dungeon challenge and accessible fallback | Accessibility and integrity verified |
| 6 | Isolated decoy with budgets | Isolation and resource limits verified |
| 7 | Astro dashboard, Postgres if needed, PQ evaluation, AI lab | Measured need and review |

See [`docs/SPEC-TASK.md`](docs/SPEC-TASK.md) for the full task list.

## Non-goals

- Not a multipart protection that covers traffic outside Guard.
- Not a replacement for application auth, authorization, validation or patching.
- No attacking remote systems, extracting attacker data, or tool fingerprinting.
- No "quantum-proof" guarantees; only verified, maintained standard stacks.
- No hosted multi-tenant isolation claim in MVP.

## Open items

- License and distribution model (owner decision before public release).
- Final palette after WCAG 2.2 AA audit of proposed design tokens.
- Implementation has not started; Phase 0 tasks are unclaimed.

## Contributing to docs

Keep documents consistent with [`docs/DECISIONS.md`](docs/DECISIONS.md). When a
TBD or open decision changes, update the decision log and every document it
affects in the same change.

## Control plane backend (`lieshees-backend`)

`crates/lieshees-backend` is the Rust control plane (library + binary
`lieshees-backend`). It manages admins, Argon2id/TOTP/recovery auth, API
bearer tokens, domains with DNS TXT ownership verification, policy drafts,
publish/rollback and the Guard snapshot file. It uses SQLite (WAL, foreign
keys) with migrations through `PRAGMA user_version`, and encrypts stored TOTP
secrets with AES-256-GCM using a master key kept outside the database.

`examples/backend.json` listens on `127.0.0.1:8081`, writes
`examples/backend.sqlite3`, and publishes the Guard snapshot to
`examples/backend-snapshot.json`. Generate the master key first (32 raw bytes;
base64 text decoding to 32 bytes is also accepted) and keep it private:

```bash
head -c 32 /dev/urandom > examples/backend.master.key
chmod 600 examples/backend.master.key
```

Create an admin (password is read from one stdin line, minimum 12 characters;
the TOTP secret, otpauth URL and recovery codes are printed once) and an API
token for automation:

```bash
printf '%s\n' 'choose-a-long-admin-password' \
  | cargo run --bin lieshees-backend -- create-admin --config examples/backend.json --username admin
cargo run --bin lieshees-backend -- create-token --config examples/backend.json --username admin --name ci --expires-in-days 30
```

Run the API:

```bash
cargo run --bin lieshees-backend -- serve --config examples/backend.json
curl -s http://127.0.0.1:8081/health/live
curl -s http://127.0.0.1:8081/health/ready
```

Mutating endpoints accept either a browser session cookie plus `X-CSRF-Token`
or `Authorization: Bearer <token>`. Point Guard's `snapshot_path` at the same
file as the backend's `snapshot_path` (for example
`examples/backend-snapshot.json`). After a domain's DNS TXT record at
`_lieshees-verify.<host>` matches the token returned at creation and its
policy is published, the backend atomically rewrites the snapshot with a
fresh `expires_at`; Guard hot-reloads it and fails closed after the TTL if the
backend stops refreshing.

```bash
curl -s -X POST http://127.0.0.1:8081/api/v1/domains \
  -H 'Authorization: Bearer lsh_...' -H 'content-type: application/json' \
  -d '{"hostname":"app.example.test","upstream":"http://127.0.0.1:3000"}'
cargo test -p lieshees-backend
```

Backend tests cover config validation, crypto (Argon2id, AES-256-GCM TOTP
encryption, recovery codes), snapshot writing, auth/CSRF/bearer/roles, rate
limiting, domain verification (mock TXT resolver), policy lifecycle and
rollback, audit rollback on injected audit failure, snapshot refresh/short
TTL, pagination/errors, and an end-to-end run through `lieshees-guard`.

### Optional same-origin dashboard and session/audit APIs

Set `"static_dir": "dashboard/dist"` in the backend config to serve the built
Astro dashboard from the same origin as the API (no CORS needed). When
omitted, behavior is unchanged. `static_dir` must be an existing directory at
startup. `GET /` serves `index.html`, static assets are served with their
content type (no directory listing, path traversal rejected), unknown
non-API routes get a plain 404, while unknown `/api/v1/*` and `/health/*`
routes still return the JSON D-16 error envelope and never index.html.

`examples/backend-live.json` is a loopback local-dev config with
`secure_cookies: false` (cookie name `lieshees_admin`) and `static_dir`
pointing at `dashboard/dist`. Build the dashboard first, create an admin and
master key for that config, then run:

```bash
cd dashboard && npm run build && cd ..
cargo run --bin lieshees-backend -- serve --config examples/backend-live.json
curl -s http://127.0.0.1:8081/
```

Additional read endpoints:

- `GET /api/v1/auth/session` (cookie session or bearer token) returns
  `{ "user": {"id","username","role"}, "auth": "session"|"token",
  "expires_at": <RFC3339|null> }`. It never returns CSRF tokens or secrets;
  unauthenticated calls get the standard 401 error envelope.
- `GET /api/v1/audit` (admin only, cookie or bearer) returns newest-first
  `audit_logs` rows as `{ "items": [...], "next_cursor": ... }` with `limit`
  (1..=200, default 50), `cursor`, and optional `action`, `actor_id`,
  `outcome`, `target` filters. Each item has `id`, `actor_id`,
  `actor_username`, `action`, `target`, `time`, `outcome`, `policy_version`
  and parsed JSON `details` with no secrets.
