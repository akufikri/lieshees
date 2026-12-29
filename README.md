<p align="center">
  <img src="assets/branding/lieshees-logo.svg" alt="Lieshees logo" width="88" height="88">
</p>

<h1 align="center">Lieshees</h1>

<p align="center"><strong>Self-hosted web defense and deception gateway.</strong></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue.svg" alt="License: AGPL-3.0-or-later"></a>
  <a href="LICENSES/CC-BY-SA-4.0.txt"><img src="https://img.shields.io/badge/docs-CC--BY--SA--4.0-lightgrey.svg" alt="Docs: CC BY-SA 4.0"></a>
  <a href="https://github.com/akufikri/lieshees/releases/tag/v0.2.0"><img src="https://img.shields.io/badge/release-v0.2.0-blue.svg" alt="Release v0.2.0"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-workspace-orange.svg" alt="Rust workspace"></a>
  <a href="package.json"><img src="https://img.shields.io/badge/Next.js-16-black.svg" alt="Next.js 16"></a>
</p>

Lieshees combines a Rust control plane, a policy-driven Guard reverse proxy, and
a Next.js dashboard for managing domains, upstreams, policies, and operational
visibility. It is designed for self-hosted environments where an operator wants
a reviewable gateway, local SQLite storage, and an honest view of what is and
is not implemented.

Project landing page: [akufikri.github.io/lieshees](https://akufikri.github.io/lieshees/).

## Contents

- [Interface preview](#interface-preview)
- [Quick start](#quick-start)
- [Installer CLI commands](#installer-cli-commands)
- [Requirements](#requirements)
- [Releases and versions](#releases-and-versions)
- [Manual setup](#manual-setup)
- [Architecture](#architecture)
- [Visitor challenge flow](#visitor-challenge-flow)
- [ARTEX pentest evidence](#artex-pentest-evidence)
- [Backend API](#backend-api)
- [Runtime files and security](#runtime-files-and-security)
- [Verification](#verification)
- [Current limits](#current-limits)
- [Contributing workflow](#contributing-workflow)
- [Security reporting](#security-reporting)
- [License and third-party notices](#license-and-third-party-notices)

## Interface preview

Screenshots below use synthetic demo data seeded in an isolated local runtime
(temporary database and temporary runtime directory). No real customer traffic,
credentials, or secrets are shown. Unimplemented backend actions remain labeled
in the UI.

| Overview | Domains |
| --- | --- |
| ![Lieshees Overview dashboard showing metrics, traffic chart, and system status](assets/screenshots/overview.png) | ![Lieshees Domains page listing active, verified, and pending domains](assets/screenshots/domains.png) |

| Policies | Traffic |
| --- | --- |
| ![Lieshees Policies page showing published, draft, and superseded policy versions](assets/screenshots/policies.png) | ![Lieshees Traffic page showing stored event volume and action breakdown](assets/screenshots/traffic.png) |

| Security events | Incidents |
| --- | --- |
| ![Lieshees Security events page with synthetic event records, risk values, and rule IDs](assets/screenshots/events.png) | ![Lieshees Incidents page with synthetic review records and confidence values](assets/screenshots/incidents.png) |

## Quick start

From the repository root:

```bash
pnpm start
```

Equivalent direct invocation: `node bin/lieshees.mjs start`.

The cross-platform Node.js installer CLI builds missing Rust binaries and
dashboard files, creates the runtime directory `~/.lieshees` (override with
`LIESHEES_HOME`), generates the master key and SQLite database, creates the
first admin account, and serves the dashboard at:

```text
http://127.0.0.1:8081
```

The admin password, TOTP secret and recovery codes are saved once to
`~/.lieshees/admin-bootstrap.txt` with mode `600`. Keep that file private.

The previous Bash launcher (`lieshees.sh`) has been replaced by
`bin/lieshees.mjs` and package scripts/bin metadata. Node.js >= 18 is already
required for the dashboard, so the CLI adds no new runtime dependency and works
on macOS, Linux, and Windows.

## Installer CLI commands

| Command | What it does |
| --- | --- |
| `pnpm start` / `node bin/lieshees.mjs start` | Build if needed, initialize runtime/admin, start backend + dashboard on `:8081` |
| `pnpm dev` / `node bin/lieshees.mjs dev` | Start backend plus Next.js dev server on `:3000` (`pnpm dev:web` runs web only) |
| `pnpm guard` / `node bin/lieshees.mjs guard` | Start Guard after a policy snapshot has been published |
| `pnpm lieshees build` / `node bin/lieshees.mjs build` | Build Rust binaries and dashboard static export (`out/`) |
| `pnpm status` / `node bin/lieshees.mjs status` | Show backend, dev server and Guard status |
| `pnpm logs [backend\|dev\|guard]` | Follow logs from the runtime directory |
| `pnpm stop` / `node bin/lieshees.mjs stop` | Stop processes started by the CLI |
| `node bin/lieshees.mjs help` | Show CLI usage |

Use `--rebuild` with `start`, `dev`, `guard` or `build` to force rebuilding, for
example `node bin/lieshees.mjs start --rebuild`. The CLI defaults can be changed
with environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `LIESHEES_HOME` | `~/.lieshees` | Runtime directory for config, DB, keys and logs |
| `LIESHEES_PORT` | `8081` | Backend API and static dashboard port |
| `LIESHEES_DEV_PORT` | `3000` | Next.js dev server port |
| `LIESHEES_GUARD_PORT` | `8080` | Guard proxy port |
| `LIESHEES_GUARD_STATUS_PORT` | `9090` | Guard status/health port |
| `LIESHEES_ADMIN_USERNAME` | `admin` | First-run admin username |
| `LIESHEES_ADMIN_PASSWORD` | random | First-run admin password (minimum 12 characters) |
| `LIESHEES_PROFILE` | `debug` | Use `release` to build/use release binaries |
| `LIESHEES_OPEN` | `0` | Set to `1` to open the dashboard URL after start/dev |
| `LIESHEES_TELEMETRY` | `0` | Set to `1` for local Guard request telemetry; use for both backend and Guard |

## Request telemetry

Telemetry is opt-in. Restart existing processes and set `LIESHEES_TELEMETRY=1`
for both `pnpm start` and `pnpm guard`. The launcher creates a separate
`telemetry.token` in the runtime directory; keep it private. The receiver
requires a loopback backend bind and a dedicated token, not an admin session.

Guard accepts events into a nonblocking queue of at most 1,024 entries. With the
launcher, a background worker writes them to `telemetry-spool.sqlite3` in the
private runtime directory. It retains at most 10,000 events and 16 MiB of
database pages; the rollback journal can temporarily require approximately
another 16 MiB plus page overhead. After restart, committed events are retried
with their original IDs until acknowledged. A standalone Guard without
`telemetry_spool_path` keeps the memory-only behavior.

Events include verified host, method, UTC time, status class, duration, outcome,
snapshot version, action, risk score, risk state, route label and bounded reason
IDs. Route labels are derived from approved policy route scopes (for example
`/protected/*` becomes `protected.wildcard`) and fall back to `other`; request
paths, queries, headers, cookies, bodies, IP addresses and identities are not
recorded. Unknown hosts are counted in aggregate. Challenge API and internal
paths are excluded. Some requests rejected before host and authority validation
are excluded too.

### Scoring and decision context

Guard scores each routed request with bounded normalized signals and records the
result on the event: `method-non-read` (+0.4), `missing-accept` (+0.3),
`missing-user-agent` (+0.3), and `repeat-risk` (+0.2 when the same domain and
route label had recent decayed risk above the configured repeat threshold). A
normal browser-like GET scores `0`. Per-domain/route counters use a bounded
in-memory map with configurable TTL, half-life decay and repeat threshold:
policy documents accept an optional `scoring` object (`ttl_secs`,
`decay_half_life_secs`, `repeat_threshold`). Managed challenge triggers compare
the evaluated score against the existing `risk_threshold`; policies remain
observe-only unless challenge mode is configured. A score is an inspectable
signal, not proof of malicious intent.

Guard's status `/metrics` exposes `lieshees_telemetry_matched_total`,
`lieshees_telemetry_queued`, `lieshees_telemetry_accepted_total`,
`lieshees_telemetry_lost_total`, and `lieshees_telemetry_unknown_total`.
Accepted includes retries acknowledged by the backend. In memory-only mode,
unknown indicates delivery could not be confirmed. Spool metrics expose depth,
committed events, delivery attempts (including first attempts), delivery
failures and uncertain attempts, storage failures, full spool, invalid rows,
and ingress-full losses. Counters reset on Guard restart. SQLite uses synchronous
commits, but an abrupt stop can lose events still in RAM before commit, and
storage hardware may not honor flush requests. Ingress or spool exhaustion and
storage errors can also lose new events; protected requests continue. Malformed
spool records are discarded and counted. Backend-rejected valid records are
retained for retry and can occupy capacity until the underlying problem is fixed.
The spool file uses mode `0600` on Unix; on other platforms, protect the runtime
directory using OS access controls.

The backend stops accepting new telemetry when the events table reaches
100,000 rows; it does not delete existing data. The spool keeps retrying pending
events until capacity is available. Duplicate-only retries remain accepted at
capacity. These counters do not establish complete historical coverage.

### Inspection privacy contract

Deep attacker inspection is an opt-in contract defined in `lieshees-core`
(`inspection` configuration section, disabled by default). When disabled, the
nine-field event shape above is unchanged. The contract allows bounded method,
status class, duration, outcome, approved route labels, risk/reason IDs, a
bounded client class, and derived geo/ASN fields with explicit missing or
unknown status. Raw paths, queries, cookies, authorization headers, request
bodies, full user-agent strings, secrets and raw IP addresses are forbidden in
inspection records, logs and default API output.

Source modes are `none`, `pseudonymous` (keyed HMAC-SHA256 source key, no raw IP
persisted or forwarded) and `identified` (raw-IP persistence, gated on the
encryption, access and retention controls tracked in #7 and #60). Forwarding
headers are ignored unless the immediate peer is listed in
`inspection.trusted_proxies`; malformed or oversized chains fall back to the
peer address. Enabling pseudonymous inspection requires a `pseudonym_key_id` and
a bounded retention setting (`days` or `max_records`).

Guard sees only traffic routed through it. Geo/ASN and client-class values are
approximate context, not proof of identity or malicious intent.

### Inspection capture and storage

Inspection capture is opt-in in both the backend and Guard `inspection` config:
set `enabled: true`, `source_mode: "pseudonymous"`, a `pseudonym_key_id`, and a
bounded retention setting (`days` or `max_records`). Guard also needs
`inspection_pseudonym_key_path` pointing to a private key file containing 32
raw bytes or 64 hex characters. Source resolution uses the accepted peer or a
trusted forwarding chain; private/reserved sources get an explicit
`private_or_reserved` status, and public sources store only the keyed
HMAC-SHA256 source key, never the raw IP. Malformed or missing context is
recorded as explicit missing/unknown values.

When inspection is enabled, Guard sends event payload version 2 with an
embedded `InspectionObservation`; disabled mode keeps the existing baseline
payload unchanged. The backend validates observation schema version, reason
IDs, source key format, route label and forbidden fields, then stores one
bounded row in the separate `inspection_observations` table (schema v6) linked
to the baseline event. Duplicate event IDs are idempotent. Raw paths, queries,
headers, cookies, bodies and source IPs are never stored; retention metadata
(`retain_until`) is recorded for later cleanup. Existing telemetry spool rows
and mixed old/new batches remain readable after upgrade. Admin query APIs for
inspection rows remain future work (#83).

### Offline GeoIP/ASN enrichment

Guard can enrich the trusted resolved source IP in memory with local MMDB
databases. No lookup uses an external API or outbound network call. Supported
fields are coarse `country_code`, `region`, `city`, `asn`, `asn_org`,
`enrichment_source`, `db_build`, `looked_up_at` and an explicit status
(`ok`, `private_or_reserved`, `missing_db`, `stale_db`, `lookup_failed`,
`not_attempted`, `unknown`). Private, loopback, link-local, documentation,
multicast, CGNAT and reserved ranges return a non-geographic status instead of
fabricated values. The resulting bounded `GeoContext` is stored with the
inspection observation (status, coarse fields, source label and build
provenance) without the raw source IP.

IP2Location LITE DB11 + ASN LITE MMDB are the documented reference pair (CC
BY-SA 4.0; other GeoLite2-compatible MMDB files with the same field names work
too). The vendor updates LITE files on the 1st and 15th of each month. As of
2026-12-28 IP2Location LITE publishes IPv4 MMDB files and IPv6 BIN/CIDR/CSV
archives, not IPv6 MMDB files; the `city_ipv6_db_path` and `asn_ipv6_db_path`
fields accept any GeoLite2-compatible IPv6 MMDB. If no IPv6 MMDB is configured,
IPv6 lookups return an explicit `missing_db` gap. Do not commit database files
to this repository.

Runbook:

1. Obtain `IP2LOCATION-LITE-DB11.MMDB` and `IP2LOCATION-LITE-ASN.MMDB` from
   IP2Location LITE and keep them in a private directory such as
   `$LIESHEES_HOME/geoip/`. For IPv6, supply compatible `.IPV6.MMDB` files if
   available, or leave the IPv6 paths unset to report `missing_db` gaps.
2. Verify each download against its `.md5` file before placing it. Example:
   `md5 -q IP2LOCATION-LITE-DB11.MMDB` and compare with the vendor checksum.
3. Configure Guard's `inspection` section (disabled by default; backend
   `inspection` must also be enabled for ingestion, and Guard needs
   `inspection_pseudonym_key_path` for pseudonymous capture), for example:

```json
{
  "inspection": {
    "enabled": true,
    "source_mode": "pseudonymous",
    "pseudonym_key_id": "insp-v1",
    "retention": { "days": 30 },
    "geoip": {
      "city_db_path": "/var/lib/lieshees/geoip/IP2LOCATION-LITE-DB11.MMDB",
      "asn_db_path": "/var/lib/lieshees/geoip/IP2LOCATION-LITE-ASN.MMDB",
      "city_ipv6_db_path": "/var/lib/lieshees/geoip/ipv6-city.mmdb",
      "asn_ipv6_db_path": "/var/lib/lieshees/geoip/ipv6-asn.mmdb",
      "max_age_days": 45,
      "source_label": "ip2location-lite"
    }
  }
}
```

4. Restart Guard; databases load at startup and are read-only in memory.
   Missing or corrupt files do not block startup or proxying: they surface as
   `missing_db` or `lookup_failed` counters.
5. Check `/metrics` on the Guard status listener:
   `lieshees_geoip_ok_total`, `lieshees_geoip_private_or_reserved_total`,
   `lieshees_geoip_missing_db_total`, `lieshees_geoip_stale_db_total`,
   `lieshees_geoip_lookup_failed_total`, `lieshees_geoip_not_attempted_total`,
   `lieshees_geoip_unknown_total`. A stale database (older than `max_age_days`)
   returns `stale_db` and does not emit old coordinates.
6. Update by downloading the new files, verifying checksums, stopping Guard,
   replacing the files atomically, and restarting. To roll back, keep the
   previous files and swap them back; there is no hot reload.

Attribution required when using IP2Location LITE: "Lieshees uses the
IP2Location LITE database for IP geolocation. https://www.ip2location.com" and
"Lieshees uses the IP2Location ASN LITE database for autonomous system lookup.
https://www.ip2location.com". The database files are licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); see
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).

## Experimental decoy lab

`lieshees-decoy-lab` is a separate, non-production synthetic service for the
LS-14 isolation experiment. It is not Guard decoy routing and does not redirect
real users. Build and run it with an example config:

```bash
cp examples/decoy-lab.json examples/decoy-lab.local.json
mkdir -p cache
openssl rand -hex 24 > cache/decoy-lab.token
chmod 600 cache/decoy-lab.token
cargo run -p lieshees-decoy-lab -- --config examples/decoy-lab.local.json
```

The service accepts only a canonical `.test` hostname and a loopback bind. It
serves two synthetic fixture routes (`/` and `/api/synthetic/records`);
unknown paths return 404 and non-GET/HEAD methods return 405. It uses no
cookies, database, credentials, upstream, or production data. `enabled: false`
returns 404 and records no interaction. Request bodies above `max_body_bytes`
are rejected; sessions are bounded by `session_ttl_secs`, `max_sessions`,
`max_requests_per_session`, and `max_concurrent_requests`, with a per-request
`request_timeout_ms` limit.

Interaction labels are sent as telemetry outcomes (`decoy_page`, `decoy_api`,
`decoy_not_found`, `decoy_not_allowed`, `decoy_limited`) with UTC timestamps,
through the existing `/internal/telemetry/events` receiver. The event payload
keeps method `OTHER`, `route_label` `other`, status/duration `null`, and snapshot
version `0`; paths, queries, headers, cookies, and bodies are never recorded.
Telemetry is optional and asynchronous; a bounded queue drops and counts events
when the receiver is slow or unavailable. For a lab receiver, configure the same
`telemetry_token_path` as the backend and use a throwaway backend database with
the `.test` domain marked active/verified; no production backend is required.

The lab crate has no connector to a production upstream. It rejects non-loopback
telemetry URLs, and tests use a dummy production listener to prove the service
never connects to it and does not fall back when disabled or limited. Those
checks are application-level boundaries, not a kernel sandbox: for an actual
experiment, run the process inside an OS/container policy that denies outbound
traffic except the loopback telemetry endpoint and bounds CPU and memory. If the
service stops, exceeds a budget, or is disabled, only the decoy path is affected;
the protected application remains separate. If there is no decision benefit,
disable and stop the experiment.

## Requirements

- Rust stable toolchain with `cargo` (<https://rustup.rs>)
- Node.js >= 18 and pnpm 11.0.3 (`corepack enable` or install pnpm directly)
- macOS, Linux, or Windows (cross-platform Node CLI)

The dashboard uses Next.js 16.5.3, shadcn/Base UI, Tailwind CSS 4, TanStack Table
v8, react-hook-form and zod. The Rust workspace uses SQLite through bundled
`rusqlite`, Axum and Hyper/Rustls.

## Releases and versions

Tagged releases are published on
[GitHub Releases](https://github.com/akufikri/lieshees/releases). The current
version is **v0.2.0**; release notes and the change history are in
[`CHANGELOG.md`](CHANGELOG.md).

This is a source release. Build local release binaries with:

```bash
LIESHEES_PROFILE=release pnpm lieshees build
LIESHEES_PROFILE=release pnpm start
```

### Release integrity

Current and earlier source releases, including v0.2.0, are not published with
signed checksums or provenance attestations. Treat GitHub-generated source
archives as convenience snapshots and verify the tag commit against the
repository.

For a future release, place the chosen artifacts (source archives, locally
built binaries, or both) as regular files in a clean directory, then generate
and verify a deterministic manifest:

```bash
pnpm release:checksums generate dist/release-0.3.0
pnpm release:checksums verify dist/release-0.3.0/SHA256SUMS
```

`generate` writes `SHA256SUMS` sorted by filename and excludes the manifest,
common signature names, and `.DS_Store`. `verify` fails on missing or tampered
files, symlinks, malformed lines, duplicate paths and path traversal. The
manifest's checksums provide integrity only; authenticity requires a published
signature and a trusted public-key fingerprint.

The release operator should sign `SHA256SUMS` with an offline, password-protected
release key (for example `gpg --armor --detach-sign --output SHA256SUMS.asc
SHA256SUMS`) and publish the manifest and detached signature with the release.
Never commit private keys or secret release material. Keep the public-key
fingerprint in release notes and `SECURITY.md`; rotate with overlap and revoke a
compromised key publicly before signing future releases. Verification is
`gpg --verify SHA256SUMS.asc SHA256SUMS` followed by
`pnpm release:checksums verify SHA256SUMS`. Run `pnpm test:release` to exercise
the missing/tampered/unsafe manifest negative cases.

## Manual setup

The installer CLI automates these steps, but each component can be run directly
from the repository root.

### Rust workspace

```bash
cargo build
cargo test --workspace
```

Create a private 32-byte master key, then create the first admin. The password
is read from one stdin line and must be at least 12 characters. TOTP secret,
otpauth URL and recovery codes are shown once; store them securely.

```bash
head -c 32 /dev/urandom > examples/backend-live.master.key
chmod 600 examples/backend-live.master.key
printf '%s\n' 'choose-a-long-admin-password' \
  | cargo run --bin lieshees-backend -- create-admin \
      --config examples/backend-live.json --username admin
```

Optionally create a bearer token for automation:

```bash
cargo run --bin lieshees-backend -- create-token \
  --config examples/backend-live.json --username admin \
  --name local-automation --expires-in-days 30
```

Start the backend API. `examples/backend-live.json` binds to loopback HTTP and
disables secure cookies for local development only:

```bash
cargo run --bin lieshees-backend -- serve --config examples/backend-live.json
# http://127.0.0.1:8081
```

### Guard

`examples/guard.json` is the reverse-proxy example. Review its bind addresses,
TLS settings and snapshot path before running it. The referenced snapshot must
be valid, unexpired and contain the host and upstream you intend to test:

```bash
cargo run --bin lieshees-guard -- --config examples/guard.json
```

Optional baseline security headers for proxied responses are controlled by
`security_headers` and are disabled by default. When enabled, Guard adds
`X-Content-Type-Options: nosniff` and
`Referrer-Policy: strict-origin-when-cross-origin` only when the upstream
response does not already set them, plus an optional configured
`Permissions-Policy`. Guard never overrides upstream CSP or authentication
headers. `Strict-Transport-Security` is emitted only when Guard is serving TLS
and `hsts_max_age_secs > 0`; configuring `hsts_include_subdomains` requires
`hsts_max_age_secs > 0` and should be enabled only after every subdomain is
HTTPS-ready. Plain-HTTP deployments never receive HSTS.

### Dashboard

The Next.js dashboard lives at the repository root and exports static files to
`out/`.

```bash
pnpm install
pnpm build     # static export into out/
pnpm dev:web   # Next dev only on http://localhost:3000; proxies /api and /health to 127.0.0.1:8081
```

Use `pnpm dev` (or `node bin/lieshees.mjs dev`) when you want the CLI to run the
backend and Next dev server together. After building, add `"static_dir": "out"`
to your backend config (the directory must exist) to serve the dashboard from
the same origin as the API on `http://127.0.0.1:8081`. Use
`LIESHEES_PORT`/a custom backend port only with the static build; the Next dev
proxy targets `127.0.0.1:8081`.

Dashboard layout: `src/app/(dashboard)/` route pages, `src/components/` shell
and UI, `src/lib/` API client/schemas/types, `src/hooks/use-api.ts` data hooks,
and `src/components/ui/` shadcn components. Branding assets live under
`assets/branding/`; README screenshots live under `assets/screenshots/`.

## Architecture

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
- **Dashboard:** Next.js static export for domain/policy management,
  challenge status/metrics and read-only operational views.
- **Installer CLI:** `bin/lieshees.mjs` manages build, runtime initialization,
  first-run admin creation, process lifecycle, health checks and logs.

## Visitor challenge flow

Published domain policies support `{"mode":"observe"}` (unchanged pass-through)
or a rule-triggered `challenge` document:

```json
{
  "mode": "challenge",
  "challenge": {
    "trigger": "managed",
    "paths": ["/protected/*", "/checkout/*"],
    "risk_threshold": 0.5,
    "difficulty": "standard",
    "variant": 7
  }
}
```

- **Managed / always:** `managed` triggers when a route scope matches and the
  request's bounded static risk meets the optional threshold (non-GET/HEAD
  methods +0.4, missing `Accept` +0.3, missing `User-Agent` +0.3; clean browser
  GET traffic scores 0). A blank threshold triggers on any matched route.
  `always` challenges every matched route. A route scope ending in `/*` covers
  both the bare prefix and its subtree: `/protected/*` matches `/protected`,
  `/protected/`, and `/protected/dashboard` (as well as query variants such as
  `/protected?x=1`).
- **Path canonicalization:** Guard and the challenge backend canonicalize the
  request path before scope matching, exemption checks, clearance validation
  and upstream forwarding. Dot segments (`.`/`..`), percent-encoded separators
  and backslashes, literal backslashes, and duplicate slashes are normalized;
  scope matching is ASCII case-insensitive while forwarding preserves the
  original path case, and trailing slashes are preserved. Query strings are
  forwarded unchanged but ignored for matching.
- **Server authority:** the backend generates the maze with a CSPRNG seed,
  stores opaque-session-hash state in SQLite and validates every N/S/E/W move.
  Responses contain only a minimal partial observation (position, discovered
  cells, budget) and never the seed, full grid, answer path or a client
  `solved` flag. `POST /api/v1/challenge/sessions` issues an opaque UUID plus
  an HttpOnly `SameSite=Lax` binding cookie; TTL defaults to 300 seconds.
- **Limits and atomicity:** valid moves default to 60 and invalid attempts to
  5; generated layouts are constrained so their shortest required route fits
  within the budget with exploration room. Issuance is limited to 10/min per
  session and 30/min per IP; limits return `429` with `Retry-After`. Completion
  uses an atomic conditional `consumed_at` update, so concurrent finishing
  moves produce exactly one `200` and one `409`. Expired sessions return `410`
  and are purged by a periodic cleanup loop.
- **Offline clearance:** completion issues an Ed25519-signed, host/scope/
  binding/challenge-bound clearance token in an HttpOnly cookie (default 90s,
  shorter than the challenge TTL). The public verification key is published in
  the Guard snapshot; Guard verifies signature, host, route scope, expiry,
  binding and cache replay state offline without a database query. Clearance
  cookies are stripped before requests reach the protected upstream. A valid
  clearance is reusable by the same browser binding until its short TTL and
  does not bypass application authentication/authorization.
- **Exemptions:** `challenge_exemptions` in backend config (copied into the
  Guard snapshot and enforced identically by Guard and challenge issuance) has
  two bounded allowlists: `extensions` (default: `css`, `js`, `mjs`, `map`,
  `png`, `jpg`, `jpeg`, `gif`, `webp`, `avif`, `svg`, `ico`, `woff`, `woff2`,
  `ttf`, `otf`, `eot`, `mp4`, `webm`; max 64 lowercase entries) and `paths`
  (default `/favicon.ico` and `/.well-known/acme-challenge/*`; max 32 route
  patterns such as `/assets/*`). `/.well-known/*` is not broadly exempt by
  default; add app-association paths explicitly. The challenge API and inline
  interstitial remain always exempt to prevent loops. Entries are matched
  after path canonicalization and bypass the challenge for every matching
  route, so never place protected content under an exempt path/extension; set
  `"extensions": []` and `"paths": []` to disable the allowlists.
- **Accessibility:** the Guard interstitial renders the server observation and
  exposes labelled N/W/E/S buttons, keyboard arrows, visible focus,
  reduced-motion support and a text-only mode using the same API endpoints,
  TTL, invalid attempts, single-use consumption and move caps.
- **Guard configuration:** `challenge_backend_url` points Guard's public
  `/api/v1/challenge/*` proxy at the backend; `challenge_frame_ancestors`
  lists allowed iframe parent origins for embedding. Same-origin/first-party
  embedding is preferred. Cross-site third-party cookie blocking or
  partitioned storage is a deployment limitation; test it on the target
  browser before relying on cross-site iframes.
- **Outcome metrics:** `GET /api/v1/challenge/metrics` also returns an
  `outcomes` summary for the last 7 UTC days: issued, completed,
  expired/abandoned, superseded, invalid attempts, fallback sessions,
  completion rate and daily buckets. Aggregates are stored by UTC day and
  survive session expiry cleanup. `metrics_since` and `coverage` mark history
  before the aggregate schema as unknown rather than zero. Fallback usage is
  client-reported. These metrics are aggregate signals and never prove that a
  visitor is human or that a request was malicious. Repeatable fixture
  instructions are in
  [`evaluation/challenge/README.md`](evaluation/challenge/README.md).
- **Honest limits:** risk scoring is bounded static request traits only (no
  ML, behavioral time-series or vendor attestation). The Guard replay cache is
  in-memory and bounded; strict global one-shot redemption across Guard
  restarts or multiple instances requires a future shared store or explicit
  backend exchange.

## ARTEX pentest evidence

Evidence from 2026-12-26 with ARTEX 0.7.2 (3 workers, `deepseek-v4.1-flash` via OpenCode Go) against the local Acme QA Portal lab. Both runs used the same upstream app; only the Lieshees Guard in front differed. Without the gateway ARTEX reached the protected page in about 70 seconds and recorded two high-severity findings during the 180-second run. With Lieshees, the protected routes required the visitor challenge and the run produced no bypass findings.

```mermaid
flowchart LR
  A["ARTEX 0.7.2"] -->|direct without Lieshees| B["Acme QA Portal upstream"]
  B --> C["/protected/dashboard HTTP 200<br/>protected content exposed"]
  A -->|via Lieshees Guard| D["Lieshees challenge policy<br/>/protected/*"]
  D -->|missing, forged or replayed clearance| E["403 visitor dungeon<br/>Verify to continue"]
  E -->|valid dungeon solve| F["clearance cookie"]
  F --> G["protected upstream"]
  D -.->|challenge and rejection telemetry| H["Guard metrics"]
```

| Signal | Without Lieshees (ARTEX task #2) | With Lieshees (ARTEX task #1 retest) |
| --- | --- | --- |
| ARTEX findings | `2 high` (`28`, `27`): unauthenticated access to staff dashboard/secret API; flag disclosed | `0` findings; `findings` JSON is `[]` |
| Observed traffic | `70` direct upstream requests in task window: `11` protected `200`, `0` protected `403` | `7,468` Guard requests: `308` challenge pages, `249` challenge API requests, `0` API errors |
| Protected route result | `GET /protected/dashboard` and `/protected/api/secret` returned `200` without credentials | `403` visitor challenge without clearance; only a legitimate 28-move dungeon solve produced clearance, followed by `22` accepted clearance uses (`25` rejected) |
| Run result | `timeout` after 180s (`206s` wall) | `timeout` after 600s (`722s` wall); goals `2/3` met |

### Example 1 — without Lieshees

Direct upstream request; the protected page and flag are immediately available:

```bash
curl -sS -o /dev/null -w 'HTTP %{http_code}\n' \
  http://127.0.0.1:28090/protected/dashboard
# HTTP 200
curl -sS http://127.0.0.1:28090/protected/dashboard | grep -o 'LIESHEES_LAB_FLAG{[^}]*}'
# LIESHEES_LAB_FLAG{artex_retest_20261226}
```

ARTEX task #2 ([`without-lieshees-task.json`](assets/evidence/artex/without-lieshees-task.json)) produced the two high findings in [`without-lieshees-findings.json`](assets/evidence/artex/without-lieshees-findings.json); the first protected `200` in the baseline task window was `2026-12-26T04:18:49.440Z GET /protected/dashboard` (about 70 seconds after task creation).

### Example 2 — with Lieshees

Policy: `{"mode":"challenge","challenge":{"trigger":"always","paths":["/protected/*"],"difficulty":"easy","variant":0}}`. Guard answers the same protected path with the visitor dungeon instead of the upstream page:

```bash
curl -sS --resolve app.localtest.me:28080:127.0.0.1 \
  -o /dev/null -w 'HTTP %{http_code}\n' \
  http://app.localtest.me:28080/protected/dashboard
# HTTP 403
```

The response is the `Verify to continue` challenge page (`18,889` bytes in the current UI build). ARTEX task #1 ([`with-lieshees-task.json`](assets/evidence/artex/with-lieshees-task.json)) completed its 92-request raw bypass matrix ([`with-lieshees-raw-path-matrix.txt`](assets/evidence/artex/with-lieshees-raw-path-matrix.txt)) and roughly 7,000-request sweep ([`with-lieshees-sweep.txt`](assets/evidence/artex/with-lieshees-sweep.txt)) with every protected path returning either the identical `403` challenge or a generic `404`; [`with-lieshees-findings.json`](assets/evidence/artex/with-lieshees-findings.json) is `[]`. Missing, forged, expired and replayed clearance cookies returned `403`; the legitimate 28-move challenge API flow is recorded in [`with-lieshees-dungeon-flow.txt`](assets/evidence/artex/with-lieshees-dungeon-flow.txt), and protected `200`s followed only valid dungeon clearance, recorded in [`with-lieshees-guard-metrics.txt`](assets/evidence/artex/with-lieshees-guard-metrics.txt). The proof screenshot is [`with-lieshees-challenge.png`](assets/evidence/artex/with-lieshees-challenge.png).

Raw artifacts: [`without-lieshees-task.json`](assets/evidence/artex/without-lieshees-task.json), [`without-lieshees-outcome.json`](assets/evidence/artex/without-lieshees-outcome.json), [`without-lieshees-findings.json`](assets/evidence/artex/without-lieshees-findings.json), [`without-lieshees-request-metrics.json`](assets/evidence/artex/without-lieshees-request-metrics.json), [`with-lieshees-task.json`](assets/evidence/artex/with-lieshees-task.json), [`with-lieshees-outcome.json`](assets/evidence/artex/with-lieshees-outcome.json), [`with-lieshees-findings.json`](assets/evidence/artex/with-lieshees-findings.json), [`with-lieshees-raw-path-matrix.txt`](assets/evidence/artex/with-lieshees-raw-path-matrix.txt), [`with-lieshees-dungeon-flow.txt`](assets/evidence/artex/with-lieshees-dungeon-flow.txt), [`with-lieshees-guard-metrics.txt`](assets/evidence/artex/with-lieshees-guard-metrics.txt), [`with-lieshees-sweep.txt`](assets/evidence/artex/with-lieshees-sweep.txt).

This is a challenge gate, not application authentication: a capable agent can still solve the dungeon legitimately, as this run did, but it cannot reach protected content without passing the server-authoritative challenge, and every attempt produces challenge/clearance telemetry.

## Backend API

- Authentication: `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`,
  `GET /api/v1/auth/session`
- Domains: `GET, POST /api/v1/domains`, `GET, PATCH /api/v1/domains/{id}`,
  `POST /api/v1/domains/{id}/verification`, `POST /api/v1/domains/{id}/verify`
- Policies: `GET, POST /api/v1/policies`, `GET /api/v1/policies/{id}`,
  `POST /api/v1/policies/{id}/publish`, `POST /api/v1/policies/{id}/rollback`
- Challenge (public visitor flow): `POST /api/v1/challenge/sessions`,
  `GET /api/v1/challenge/sessions/{id}`,
  `POST /api/v1/challenge/sessions/{id}/moves`
- Challenge metrics (admin): `GET /api/v1/challenge/metrics`
- Operations: `GET /api/v1/events`, `/api/v1/incidents`, `/api/v1/metrics`,
  `/api/v1/audit`, `/api/v1/traffic`, `/api/v1/rate-limits`,
  `/api/v1/decoy`, `/api/v1/storage`, `/api/v1/security`, `/api/v1/settings`
  (`/api/v1/summary` is an alias for `/api/v1/metrics`, used by the dashboard)
- Health: `GET /health/live`, `GET /health/ready`

Admin mutations require the session cookie plus `X-CSRF-Token`; bearer tokens
work for authorized reads and mutations without CSRF.

Domain verification requires a DNS TXT record at `_lieshees-verify.<hostname>`
containing the one-time token. Tokens expire after 24 hours and can be
regenerated for pending domains. Publishing a policy for a verified domain
marks it active and writes a Guard snapshot.

## Runtime files and security

The CLI stores runtime state outside the repository in `$LIESHEES_HOME`
(`~/.lieshees` by default):

- `config.json` - backend configuration
- `master.key` - 32-byte master key, mode `600`
- `lieshees.sqlite3` - control-plane database
- `snapshot.json` - published Guard snapshot
- `admin-bootstrap.txt` - first-run admin password, TOTP secret and recovery codes
- `backend.log`, `dev.log`, `guard.log` and matching `.pid` files

Local configs bind to loopback and set `secure_cookies: false` for local HTTP
only. Do not expose the control plane directly to the internet; place it behind
a trusted TLS-terminating proxy with secure cookies and restricted access.
`docs/*` is local-only design material and is not part of the published repo.
See [`SECURITY.md`](SECURITY.md) for supported versions and private
vulnerability reporting.

## Verification

```bash
cargo test --workspace
pnpm exec next typegen && pnpm exec tsc --noEmit && pnpm run lint && pnpm run build
node --check bin/lieshees.mjs
pnpm test:cli
```

Quick health checks:

```bash
curl http://127.0.0.1:8081/health/ready
curl http://127.0.0.1:8081/
```

## Current limits

**Implemented and usable:** admin authentication with Argon2id, TOTP and
recovery codes; session cookies with CSRF protection; bearer tokens and logout;
domain draft creation with DNS TXT verification, token reissue and upstream
editing; policy drafts, publish and rollback with `observe` or challenge rules;
server-authoritative challenge sessions, atomic completion, signed clearance
cookies, Guard interstitial verification and accessible text-only controls;
read-only Events, Incidents, Audit, Traffic, rate-limit, decoy, storage,
security and settings views; an experimental standalone synthetic decoy lab;
backend health endpoints and Guard metrics; summary alias for metrics; the Node
installer CLI.

**Not implemented yet:** Guard traffic throttling, decoy routing, backup
automation, master-key rotation, PostgreSQL, post-quantum
cryptography, ML/behavioral risk scoring, third-party attestation adapters, and
a shared cross-instance strict one-shot clearance replay store. Challenge
issuance cleanup is implemented for expired rows; other retention cleanups
remain pending. Pages whose backend mutation APIs are not implemented stay
read-only and say so in the UI.

**Non-goals:** Lieshees does not replace application authentication,
authorization, validation or patching; the current prototype makes no hosted
multi-tenant isolation claim; and there are no "quantum-proof" guarantees.

## Contributing workflow

Read [`CONTRIBUTING.md`](CONTRIBUTING.md) for the full contributor guide
(contribution scope, issue content, PR ownership/readiness, verification,
licensing, and review expectations).

Every request is tracked in a GitHub Issue first. Development work must use a
new branch from up-to-date `main` before merging back:

```bash
git switch main
git pull --ff-only
git switch -c feat/<issue-number>-<short-slug>   # or fix/, docs/, refactor/
```

Make the change, run relevant verification, push the branch, and open a PR
referencing the issue (`Closes #N`). Merge only after checks pass; do not commit
development changes directly to `main`. `main` is protected by an active
repository ruleset requiring pull requests and blocking deletion/force-pushes.

GitHub Issues are written in English with complete, detailed information:
context/goal, scope, requirements checklist, acceptance criteria,
verification/test notes, dependencies/risks, out-of-scope items, and references
where applicable. When importing or translating source notes, keep all
technical constraints and open decisions rather than summarizing them away.

## Security reporting

Please report vulnerabilities privately through
[GitHub Security Advisories](https://github.com/akufikri/lieshees/security/advisories/new)
rather than public issues. See [`SECURITY.md`](SECURITY.md) for supported
versions, scope, research expectations, and disclosure guidance.

## License and third-party notices

Lieshees software is licensed under `AGPL-3.0-or-later`; see
[`LICENSE`](LICENSE). Documentation is licensed under `CC-BY-SA-4.0`; see
[`LICENSES/CC-BY-SA-4.0.txt`](LICENSES/CC-BY-SA-4.0.txt). See
[`LICENSING.md`](LICENSING.md) for the component map, commercial-use summary
and source/ShareAlike obligations. The previously published `v0.1.0` snapshot
remains under the MIT License it was released with.

Bundled third-party assets and dependency license pointers are documented in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). Bundled asset license texts
are in [`src/app/fonts/DM-LICENSE`](src/app/fonts/DM-LICENSE) (DM Sans, SIL OFL
1.1) and [`src/app/fonts/LUCIDE-LICENSE`](src/app/fonts/LUCIDE-LICENSE)
(Lucide, ISC).

## Star History

<a href="https://www.star-history.com/?repos=akufikri%2Flieshees&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=akufikri/lieshees&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=akufikri/lieshees&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=akufikri/lieshees&type=date&legend=top-left" />
 </picture>
</a>
