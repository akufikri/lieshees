# Changelog

All notable changes to Lieshees are documented here.

## [Unreleased]

### Changed

- Restyled the Guard visitor challenge interstitial to match the dashboard
  practice dungeon (`/challenge/`): light card and beveled green maze, knight
  and exit flag glyphs, arrow controls, reset action, row/column feedback and
  text-only mode preserved while still rendering only server-provided known
  cells (#98).

### Added

- Defined the opt-in inbound inspection privacy contract (#79): bounded
  `InspectionConfig` defaults (disabled), pseudonymous source-key derivation,
  trusted-proxy IPv4/IPv6 resolution, route labels, reason IDs, client classes,
  geo/ASN statuses with explicit missing/unknown values, retention metadata and
  backend config validation. Identified raw-IP mode remains gated on #7/#60 and
  baseline nine-field telemetry is unchanged when inspection is disabled.
- Added explainable request scoring and decision context (#54): bounded
  `ScoringRule` policy/snapshot configuration, deterministic reason IDs
  (`method-non-read`, `missing-accept`, `missing-user-agent`, `repeat-risk`),
  per-domain/route counters with TTL and score decay, route labels derived from
  approved policy scopes, and event fields `action`, `risk`, `risk_state` and
  `rule_ids` stored through backend schema v5 and shown in the events view.
- Added opt-in bounded inspection capture and storage (#80): Guard resolves
  trusted source context, derives pseudonymous HMAC source keys without raw-IP
  persistence, emits versioned payload v2 `InspectionObservation`, and backend
  schema v6 stores validated rows in `inspection_observations` idempotently
  while old/mixed telemetry batches remain compatible.
- Added offline MMDB GeoIP/ASN enrichment for inspection (#81): Guard loads
  optional operator-supplied city and ASN databases (IPv4 and IPv6 paths),
  records bounded `GeoContext` values with database build provenance and
  explicit private/reserved/missing/stale/corrupt statuses, exposes
  `lieshees_geoip_*` metrics, never calls external APIs per request, and skips
  raw-IP persistence. Added README runbook and IP2Location LITE attribution.

## [0.2.0] - 2026-12-26

### Fixed

- Make route scopes ending in `/*` match both the bare prefix and its subtree
  (`/protected/*` covers `/protected`, `/protected/`, and `/protected/...`),
  closing the bare-prefix challenge bypass and documenting the wildcard
  contract (#40).
- Canonicalize Guard and challenge API request paths before case-insensitive
  challenge scope matching, static/API exemptions, clearance verification and
  upstream forwarding, closing unauthenticated scope bypasses via `.`/`..`
  segments, percent-encoded dots or separators, backslashes, duplicate slashes
  and case variants (#39).

### Changed

- Added README ARTEX pentest evidence with a Mermaid comparison graph, both
  before/after examples, a metrics table, and committed raw artifacts under
  `assets/evidence/artex/` (#44).
- Made challenge static/runtime exemptions configurable via backend
  `challenge_exemptions` (`extensions` and `paths` bounded allowlists),
  serialized into the Guard snapshot and enforced by both Guard and challenge
  issuance. Defaults preserve static asset exemptions but narrow `.well-known`
  to `/.well-known/acme-challenge/*`; the challenge API remains always exempt.
  Added `lieshees_challenge_exempted_total` metrics and exposed the policy in
  settings/challenge responses (#35).
- Relicensed software from MIT to `AGPL-3.0-or-later` and documentation to
  `CC-BY-SA-4.0`; commercial sale remains allowed, with source-availability and
  ShareAlike obligations. The published `v0.1.0` snapshot remains MIT.
- Added `LICENSING.md` and official license texts (`LICENSE`,
  `LICENSES/CC-BY-SA-4.0.txt`).

### Added

- Added an experimental standalone synthetic decoy lab with loopback-only
  binding, `.test` host isolation, disabled mode, bounded sessions and requests,
  and fixed interaction telemetry labels (#17).
- Added an optional bounded local Guard telemetry spool with retry after restart;
  the launcher enables it when telemetry is enabled (#48).
- Added opt-in local Guard request telemetry with a bounded in-memory queue,
  a dedicated authenticated backend ingestion channel, deduplication, a
  100,000-row storage cap, privacy restrictions and delivery counters (#4, #5).
- Added a Lieshees-specific `SECURITY.md` policy with supported versions,
  private reporting channel, scope, research expectations, and disclosure
  guidance.
- Replaced `lieshees.sh` with the cross-platform Node.js CLI
  `bin/lieshees.mjs` (package `bin` + `pnpm start|dev|guard|status|stop|logs`
  scripts, no new dependencies) and added CLI smoke/E2E tests.
- Added `CONTRIBUTING.md` covering contribution scope, issue quality, branch/PR
  workflow, human ownership/readiness, verification evidence, code/docs
  expectations, licensing, and review process.
- Added UI-derived logo SVG at `assets/branding/lieshees-logo.svg` and six
  populated synthetic-data dashboard screenshots under `assets/screenshots/`;
  expanded README with interface preview, installer CLI, architecture, security,
  contributing and licensing sections.
- Added a server-authoritative visitor challenge flow (#1): deterministic
  Rust maze generator with 8 variants, rune-gate twist and bounded shortest
  routes; SQLite schema v2 challenge counters; public challenge session/resume/
  move APIs with CSPRNG seeds, partial observation, TTL/sequence/rate limits,
  atomic single-use completion and periodic expiry purge; Ed25519-signed
  scoped clearance cookies verified offline by Guard; policy `challenge` mode
  with managed/always triggers and route scopes; Guard challenge API proxy,
  interstitial with accessible text-only fallback and embed frame-ancestor
  allowlist; dashboard live challenge metrics and policy challenge editor;
  updated docs/AGENTS/README and A1–A7/Guard integration tests.

## [0.1.0] - 2026-12-26

Initial public release.

### Added

- Rust workspace with `lieshees-core`, `lieshees-guard` and `lieshees-backend`.
- Backend control plane with Argon2id admin authentication, TOTP, single-use
  recovery codes, session cookies with CSRF protection and bearer tokens.
- Domain management with DNS TXT verification (`_lieshees-verify.<hostname>`),
  token reissue and upstream origin editing.
- Policy drafts, publishing and rollback with validated immutable snapshots for
  Guard.
- Read-only backend views for events, incidents, audit logs, traffic aggregates,
  login rate limits, decoy sessions, storage/retention, security metadata and
  runtime settings.
- Root-level Next.js 16 control-plane dashboard using shadcn/Base UI, Tailwind
  CSS 4 and TanStack Table; static export served by the backend.
- `/api/v1/summary` alias for `/api/v1/metrics`, used by the dashboard to avoid
  browser-extension blocking of `/api/v1/metrics`.
- `lieshees.sh` launcher for building, initializing runtime/admin credentials,
  starting the dashboard/API, dev mode, Guard, status, logs and stop.
- MIT license, third-party notices and project documentation.

### Known limits

- Guard traffic throttling, telemetry ingestion, decoy routing, active
  retention cleanup, master-key rotation and server-side challenge verification
  are not implemented yet.
- Policy publication currently documents `{"mode":"observe"}` only.
- PostgreSQL, backup automation, post-quantum cryptography and AI detection are
  not implemented.
