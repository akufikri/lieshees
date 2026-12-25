# 🛡️ Lieshees

A self-hosted web defense and deception gateway. The Rust workspace contains
`lieshees-core`, `lieshees-guard`, and `lieshees-backend`.

## Quick start

Requires Rust, Node.js, pnpm and curl. From the repository root:

```bash
./lieshees.sh start
```

The script builds missing binaries/dashboard files, initializes `~/.lieshees`
(config, master key, SQLite and logs), creates the first admin account, and
serves the dashboard at `http://127.0.0.1:8081`. On first run the admin password
is printed and the TOTP secret/recovery codes are saved to
`~/.lieshees/admin-bootstrap.txt` (keep private).

- `./lieshees.sh dev` runs the backend plus Next.js dev server on `:3000`.
- `./lieshees.sh guard` starts Guard after a policy snapshot exists.
- `./lieshees.sh status`, `stop`, `logs [backend|dev|guard]`, and `build` manage the stack.
- `LIESHEES_HOME` changes the runtime directory; `LIESHEES_PROFILE=release` uses release binaries; `LIESHEES_OPEN=1` opens the dashboard in a browser; `LIESHEES_ADMIN_USERNAME` and `LIESHEES_ADMIN_PASSWORD` override first-run admin defaults.

## Current status

**Implemented and usable:** admin authentication with Argon2id, TOTP and
recovery codes; session cookies with CSRF protection; bearer tokens and logout;
domain draft creation with DNS TXT verification, verification token reissue and
upstream editing; policy drafts, publish and rollback; read-only Events,
Incidents and Audit views; backend health endpoints and Guard metrics; backend
views for traffic aggregates (`/api/v1/traffic`), login rate-limit status
(`/api/v1/rate-limits`), decoy session inventory (`/api/v1/decoy`), storage and
retention (`/api/v1/storage`), key/token metadata (`/api/v1/security`) and
runtime configuration (`/api/v1/settings`). Policy publication currently
documents `{"mode":"observe"}` only.

**Frontend:** the repository root contains the rebuilt control-plane dashboard
(Next.js 16, shadcn/Base UI, Tailwind CSS 4, TanStack Table). It is a static
export that talks to the same-origin backend API and reads live data from every
backend endpoint. Pages whose backend mutation APIs are not implemented stay
read-only and say so in the UI.

**Not implemented yet:** Guard traffic throttling, request telemetry ingestion,
decoy routing, active retention cleanup, master-key rotation and server-side
challenge verification. Backup automation, PostgreSQL, post-quantum
cryptography and AI detection are not implemented.

## Architecture at a glance

```text
Client -> Guard ingress/TLS -> host validation -> policy snapshot -> signals
       -> decision -> upstream OR challenge OR short block OR isolated decoy
       -> bounded event queue -> background writer -> storage

Admin/API client -> Rust backend API -> SQLite
                       backend publishes snapshot -> Guard
```

- **Core:** shared host, snapshot and upstream validation.
- **Guard:** Rust HTTP(S) reverse proxy; routes against a validated immutable
  snapshot rather than querying the database per request.
- **Backend:** Rust control plane with SQLite storage, admin API, auth,
  domains, policies, audit and snapshot publication.

## Build and run

Requires Rust and pnpm (for the dashboard). From the repository root, build
and test the workspace:

```bash
cargo build
cargo test --workspace
```

Create a private 32-byte master key, then create an admin. The password is read
from one stdin line and must be at least 12 characters. The TOTP secret,
otpauth URL and recovery codes are shown once; store them securely.

```bash
head -c 32 /dev/urandom > examples/backend-live.master.key
chmod 600 examples/backend-live.master.key
printf '%s\n' 'choose-a-long-admin-password' \
  | cargo run --bin lieshees-backend -- create-admin \
      --config examples/backend-live.json --username admin
```

Optionally create a bearer token for automation; the command prints the token
once.

```bash
cargo run --bin lieshees-backend -- create-token \
  --config examples/backend-live.json --username admin \
  --name local-automation --expires-in-days 30
```

Start the backend API. `examples/backend-live.json` binds to loopback HTTP and
disables secure cookies for local development only.

```bash
cargo run --bin lieshees-backend -- serve --config examples/backend-live.json
# http://127.0.0.1:8081
```

### Guard

`examples/guard.json` is the reverse-proxy example. Review its bind addresses,
TLS settings and snapshot path before running it; the referenced snapshot must
contain the host and upstream you intend to test.

```bash
cargo run --bin lieshees-guard -- --config examples/guard.json
```

### Dashboard

The Next.js dashboard lives at the repository root and exports static files to
`out/`.

```bash
pnpm install
pnpm dev    # http://localhost:3000; proxies /api and /health to 127.0.0.1:8081
pnpm build  # static export into out/
```

After building the dashboard, add `"static_dir": "out"` to your backend config
(the directory must exist) to serve it on `http://127.0.0.1:8081` from the same
origin as the API. Use `pnpm dev` for the development server when the backend
is running on port `8081`.

Dashboard code layout: `src/app/(dashboard)/` route pages,
`src/components/` shell and UI, `src/lib/` API client, schemas and types,
`src/hooks/use-api.ts` data hooks, and `src/components/ui/` shadcn components.

## Backend API

- Authentication: `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`,
  `GET /api/v1/auth/session`
- Domains: `GET, POST /api/v1/domains`, `GET, PATCH /api/v1/domains/{id}`,
  `POST /api/v1/domains/{id}/verification`,
  `POST /api/v1/domains/{id}/verify`
- Policies: `GET, POST /api/v1/policies`, `GET /api/v1/policies/{id}`,
  `POST /api/v1/policies/{id}/publish`,
  `POST /api/v1/policies/{id}/rollback`
- Operations: `GET /api/v1/events`, `/api/v1/incidents`, `/api/v1/metrics`,
  `/api/v1/audit`, `/api/v1/traffic`, `/api/v1/rate-limits`,
  `/api/v1/decoy`, `/api/v1/storage`, `/api/v1/security`, `/api/v1/settings`
  (`/api/v1/summary` is an alias for `/api/v1/metrics`, used by the dashboard)
- Health: `GET /health/live`, `GET /health/ready`

Admin mutations require the session cookie plus `X-CSRF-Token`; bearer tokens
work for authorized reads and mutations without CSRF.

## Verification and known limits

- Rust workspace: `cargo test --workspace`.
- Dashboard: `pnpm exec next typegen && pnpm exec tsc --noEmit && pnpm run lint
  && pnpm run build`.
- The admin API binds to loopback in the example configuration and uses HTTP;
  deploy behind a trusted TLS-terminating proxy for remote access.
- Master-key rotation and multi-key migration are not implemented.
- Event ingestion, active traffic throttling, server-side challenge
  verification, decoy routing and retention cleanup are not implemented.
- Domain verification requires a DNS TXT record at
  `_lieshees-verify.<hostname>` with the one-time token value. Tokens expire
  after 24 hours and can be regenerated for pending domains.
- `docs/` contains local-only design material and is not included in this repo.

## Non-goals

- Lieshees does not replace application authentication, authorization,
  validation or patching.
- The current prototype makes no hosted multi-tenant isolation claim.
- There are no "quantum-proof" guarantees.
