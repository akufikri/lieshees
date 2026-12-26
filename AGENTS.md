# AGENTS.md

Instructions for AI coding agents and end-user setup assistants working in this repository.

## First response and setup fast path

When the user asks to install, run, or try Lieshees, prefer the Node CLI over
manual commands. Work from the repository root.

1. Check state first:
   ```bash
   pwd
   git status --short
   pnpm status
   ```
2. Start or initialize with one command:
   ```bash
   pnpm start
   ```
   For release binaries:
   ```bash
   LIESHEES_PROFILE=release pnpm start
   ```
   Direct equivalent: `node bin/lieshees.mjs start`.
3. Verify readiness:
   ```bash
   curl -fsS http://127.0.0.1:8081/health/ready
   curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8081/
   ```
   Expected: health JSON with `"status":"ready"`, HTTP `200`.

4. Report to the user:
   - Dashboard/API URL: `http://127.0.0.1:8081`
   - Runtime directory: `$LIESHEES_HOME` or `~/.lieshees`
   - Admin login file: `<runtime>/admin-bootstrap.txt` (username, password,
     TOTP secret, recovery codes; mode `600`)
   - Useful controls: `pnpm status`, `pnpm logs`, `pnpm stop`, `pnpm dev`, `pnpm guard`.

Never commit runtime files, admin credentials, database files, master keys,
logs, or `out/`. Never delete an existing runtime directory unless the user
explicitly asks; it contains their admin account and data.

### Installer CLI quick reference

The cross-platform Node CLI is `bin/lieshees.mjs` (Node >=18, no extra
dependencies), exposed as `pnpm` scripts and package `bin` entry `lieshees`.

| Command | Purpose |
| --- | --- |
| `pnpm start` (`node bin/lieshees.mjs start`) | Build missing pieces, initialize runtime/admin if needed, serve dashboard/API on `:8081` |
| `pnpm dev` (`node bin/lieshees.mjs dev`) | Backend + Next.js dev server on `:3000`; `pnpm dev:web` runs Next dev only |
| `pnpm guard` (`node bin/lieshees.mjs guard`) | Start Guard from `<runtime>/snapshot.json`; requires a published policy first |
| `pnpm lieshees build` (`node bin/lieshees.mjs build`) | Build Rust binaries and dashboard static export `out/` |
| `pnpm status` (`node bin/lieshees.mjs status`) | Show backend, dev and Guard state |
| `pnpm logs [backend\|dev\|guard]` | Follow runtime logs |
| `pnpm stop` (`node bin/lieshees.mjs stop`) | Stop processes tracked by the runtime PID files |
| `node bin/lieshees.mjs start --rebuild` | Force rebuild before start; also works with `dev`, `guard`, `build` |

Environment overrides: `LIESHEES_HOME` (default `~/.lieshees`),
`LIESHEES_PORT` (`8081`), `LIESHEES_DEV_PORT` (`3000`), `LIESHEES_GUARD_PORT`
(`8080`), `LIESHEES_GUARD_STATUS_PORT` (`9090`), `LIESHEES_PROFILE`
(`debug`/`release`), `LIESHEES_ADMIN_USERNAME` (`admin`),
`LIESHEES_ADMIN_PASSWORD`, `LIESHEES_OPEN=1`.

If `start` faces a port conflict, check what owns the port before stopping
anything. For a static test on another port use `LIESHEES_PORT=18081`; note the
Next dev proxy is fixed to backend `127.0.0.1:8081` in `next.config.ts`.

## Project layout

Lieshees is a self-hosted web defense and deception gateway. One repository
holds a Rust workspace and the Next.js control-plane dashboard.

- `crates/lieshees-core/` — hostname, upstream and policy snapshot validation
  library.
- `crates/lieshees-guard/` — Rust HTTP(S) reverse proxy; routes using an
  immutable validated snapshot. Needs a valid non-empty snapshot at startup.
- `crates/lieshees-backend/` — Rust control plane: SQLite storage, admin API,
  auth, domains, policies, audit and snapshot publication.
- `src/`, `package.json`, `next.config.ts`, `tsconfig.json`,
  `components.json`, `eslint.config.mjs` — Next.js 16.5 App Router dashboard at
  the repository root; static export (`output: "export"`, `trailingSlash: true`).
- `examples/` — example backend/guard/snapshot configs. Do not put generated
  master keys/SQLite runtime data in tracked examples.
- `bin/lieshees.mjs` — cross-platform Node.js installer/launcher CLI. Keep it
  working when changing setup instructions or paths; `pnpm start|dev|guard|status|stop|logs`
  map to it, and `pnpm dev:web` runs Next dev only.
- `docs/` — local-only design notes, ignored by git. Do not commit it.
- `README.md`, `CHANGELOG.md`, `LICENSE`, `THIRD_PARTY_NOTICES.md` — user and
  release documentation.

Stack: Rust 2021 workspace (`axum`, `hyper`, `rusqlite`, `rustls`, `tokio`);
Next.js 16.5, React 19, shadcn `base-nova` (Base UI primitives, not Radix),
Tailwind CSS 4, `@tanstack/react-table` v8, react-hook-form and zod. Use `pnpm`
(`packageManager: pnpm@11.0.3`), not npm/yarn.

## Architecture and data flow

```text
Client -> Guard ingress/TLS -> host validation -> policy snapshot -> signals
       -> decision -> upstream OR challenge OR short block OR isolated decoy
       -> bounded event queue -> background writer -> storage

Admin/API client -> Rust backend API -> SQLite
                       backend publishes snapshot -> Guard
```

- Backend binds `127.0.0.1:8081` in local configs; dashboard static export is
  served by the backend from root `out/` when `static_dir` is configured.
- Guard validates its snapshot file at startup and must not trust unvalidated
  hosts/upstreams. Do not bypass `lieshees-core` validation.
- Domain ownership uses DNS TXT `_lieshees-verify.<hostname>` with a one-time
  token (expires after 24h). Publishing a policy for a verified domain marks it
  active and triggers snapshot publication.
- Policy documents support `observe` pass-through and `challenge` mode; see
  the challenge rules below.

## Backend and auth rules

- Local backend config schema: `bind`, `db_path`, `snapshot_path`,
  `master_key_path`, `master_key_id`, `snapshot_ttl_secs`,
  `snapshot_refresh_secs`, `secure_cookies`, optional `static_dir`, and
  challenge options (`challenge_ttl_secs`, `clearance_ttl_secs`,
  `challenge_max_moves`, `challenge_max_invalid_attempts`,
  `challenge_issue_per_session`, `challenge_issue_per_ip`,
  `challenge_issue_window_secs`, `challenge_cleanup_interval_secs`,
  `challenge_exemptions` `{extensions, paths}`). `challenge_exemptions`
  defaults to static/runtime extensions plus `/favicon.ico` and
  `/.well-known/acme-challenge/*`; both lists are bounded allowlists (max 64
  extensions, 32 path patterns), validated, copied into the Guard snapshot,
  and enforced by Guard and challenge issuance. `static_dir` must exist before
  backend startup; build the dashboard first.
- Create an admin by piping one password line (minimum 12 characters) to
  `lieshees-backend create-admin --config <cfg> --username <name>`. TOTP secret
  and recovery codes are printed once. Do not create a second admin blindly.
- Authentication uses an HttpOnly session cookie plus `X-CSRF-Token` on
  mutations; login returns `csrf_token` stored in `sessionStorage` key
  `lieshees.csrf`. Bearer tokens work for authorized reads/mutations without
  CSRF. Error envelope: `{ "error": { "code", "message", "details", "request_id" } }`.
- Use `/api/v1/summary` for aggregate metrics. Backend exposes
  `/api/v1/summary` as an alias of `/api/v1/metrics` (same handler) because
  browser extensions such as Ghostery can block `/api/v1/metrics` with
  `net::ERR_BLOCKED_BY_CLIENT` even when the backend is healthy.
- Policy documents accept `{"mode":"observe"}` and
  `{"mode":"challenge","challenge":{...}}`; challenge rules include `trigger`
  (`managed`/`always`), bounded route `paths`, optional static `risk_threshold`,
  `difficulty`, and `variant` (0..=7; variant 7 uses the rune-gate twist).
  Publishing writes challenge rules and the Ed25519 clearance public key into
  the Guard snapshot.
- Public visitor challenge endpoints live under `/api/v1/challenge/sessions`
  (no admin auth/CSRF): issuance sets an HttpOnly `SameSite=Lax` binding cookie;
  moves return structured outcomes and completion sets the signed HttpOnly
  clearance cookie. `GET /api/v1/challenge/metrics` is admin-only aggregate data.
  Never log/return raw binding tokens, clearance tokens, seeds, full grids,
  answer paths, or accept a client `solved` proof.
- Guard verifies clearance offline against snapshot keys (signature, host,
  scope, expiry, binding, replay cache), applies the snapshot's
  `challenge_exemptions` allowlists after path canonicalization (the challenge
  API is always exempt for the loop guard), serves the self-contained
  `challenge_page.html` interstitial (accessible text-only mode + buttons), and
  proxies `/api/v1/challenge/*` to `challenge_backend_url`. `challenge_frame_ancestors`
  controls CSP `frame-ancestors`; strip internal `x-lieshees-*` headers and
  binding/clearance cookies before forwarding upstream. Guard must never query
  the database per request.
- Keep honestly unimplemented surfaces read-only with clear labels: events/
  incidents mutations, traffic throttling rules, decoy routing, backup/other
  retention cleanup, master-key rotation, HTTP token management, ML/behavioral
  risk scoring and third-party attestation adapters. Do not fake these with
  mocks. The dashboard `/challenge` page shows live backend metrics and keeps
  its client-side practice dungeon explicitly labeled as a sandbox.
- When changing API response shapes, update `src/lib/types.ts`, schemas in
  `src/lib/schemas.ts`, affected hooks/pages and relevant backend tests together.
- Preserve security boundaries: validate host/upstream inputs, keep secrets
  out of logs/audit details, do not weaken CSRF/auth checks for convenience.

## Frontend rules and traps

- Next.js 16 has breaking changes. Before editing Next-specific code, read the
  relevant installed guide under `node_modules/next/dist/docs/` and follow
  deprecation notices. Do not upgrade Next unless asked.
- Keep the dashboard free of hardcoded/mock/sample data. Every page should use
  live backend endpoints or an honest empty/read-only state.
- shadcn uses `base-nova` (Base UI). Import generated primitives from
  `src/components/ui/`; check existing patterns before adding components.
- Static export routes include trailing slashes (`/domains/`, `/system-health/`).
  Browser tests and links must account for that.
- `VerificationDialog` must remain safe when `domain` is null; otherwise closing
  animation flashes the fallback token warning and can block interaction.
- `DataTable` row click ignores buttons/inputs/links. Base UI checkbox works
  inside Popover for column visibility. Base UI Select must use an `items` map so
  labels render instead of raw values.
- After submitting domain dialogs, wait for the dialog to unmount before
  clicking background elements.
- Do not edit `next-env.d.ts` (generated). `AGENTS.md` contains Next-managed
  marker blocks; preserve those markers/blocks when editing this file.

## Verification checklist

Run the checks that cover the change, from the repository root:

```bash
# Rust
cargo build --bins
cargo test --workspace          # or the narrow crate/test while iterating

# Dashboard
pnpm exec next typegen
pnpm exec tsc --noEmit
pnpm run lint
pnpm run build                  # writes out/

# Installer CLI
node --check bin/lieshees.mjs
pnpm test:cli
```

For end-to-end UI work, use an authenticated browser session against the
dashboard and check the changed page, console errors and network requests.
For launcher changes, test with an isolated runtime and alternate port, e.g.:

```bash
LIESHEES_HOME=/tmp/lieshees-test LIESHEES_PORT=18081 node bin/lieshees.mjs start
curl -fsS http://127.0.0.1:18081/health/ready
LIESHEES_HOME=/tmp/lieshees-test LIESHEES_PORT=18081 node bin/lieshees.mjs stop
```

Only one Next dev server can run per project directory; stop an existing dev
process before starting another. If the user's browser reports "Cannot reach
the Lieshees backend", verify `/health/ready` and check extension blocking
before blaming CORS or the backend.

## Troubleshooting map

- `Cannot reach the Lieshees backend` / network error: backend not running,
  wrong port, or browser extension blocked the request. Check health endpoint
  and DevTools/console; do not change CORS blindly.
- `ERR_BLOCKED_BY_CLIENT` on `/api/v1/metrics`: extension block; dashboard
  should use `/api/v1/summary` (both backend routes are valid).
- Backend startup fails on `static_dir`: directory missing; run `pnpm build`
  (or `pnpm lieshees build`) so root `out/` exists, and use an absolute path.
- `Another next dev server is already running`: stop the existing Next dev
  process/service; Next refuses a second dev server in the same directory.
- Guard fails to start: no valid non-empty snapshot at `snapshot_path`; add and
  verify a domain in Dashboard, then publish a policy before `pnpm guard`.
- `create-admin` fails: password under 12 characters or admin already exists.
  Check runtime database/admin file; do not overwrite user data.

## Git workflow (mandatory)

Contributor expectations beyond agent-specific setup live in
[`CONTRIBUTING.md`](CONTRIBUTING.md).

- **Issue first:** every request must be written or linked to a GitHub Issue before work starts; use the issue number in branch, commit and PR references. Track work in the issue body/checklists.
- **Issue content standard:** every GitHub Issue body must be written in English and be complete and detailed. Include the relevant context/goal, scope, requirements checklist, acceptance criteria, verification/test plan, dependencies/risks, out-of-scope items, and references. When converting or translating source materials, preserve all technical constraints, edge cases, operational/security/accessibility requirements, and open decisions; never replace detail with a short summary.
- **Branch first:** never edit or commit development changes directly on `main`. Before any feat, fix, refactor, docs, test, chore or config change:
  ```bash
  git switch main
  git pull --ff-only
  git switch -c <type>/<issue-number>-<short-slug>
  ```
  Examples: `feat/1-server-challenge`, `fix/27-csrf-refresh`, `docs/2-branch-workflow`.
- Commit on the feature branch, run the checks covering the change, then push the branch and open a PR that references the issue (`Closes #N` or `Refs #N`).
- Merge to `main` only through the PR after verification; delete the branch after merge. Do not bypass this with a direct push to `main`.
- Do not overwrite unrelated user changes in the working tree; if the branch already exists or worktree is dirty, adapt without discarding others' work.

## Repo, release and license conventions

- Do not commit generated/ignored files: `node_modules/`, `.next/`, `out/`,
  `target/`, `docs/`, `cache/`, runtime DB/keys/logs, `next-env.d.ts`.
- Keep changes scoped; use conventional commit subjects (e.g.
  `feat: ...`, `fix: ...`, `docs: ...`); do not move/delete release tags unless
  explicitly asked.
- Current version is `0.1.0` (`Cargo.toml`, `package.json`, `CHANGELOG.md`,
  GitHub release `v0.1.0`). Software is `AGPL-3.0-or-later`, documentation is
  `CC-BY-SA-4.0`; full details are in `LICENSING.md`, `LICENSE` and
  `LICENSES/CC-BY-SA-4.0.txt`. Bundled DM Sans (OFL 1.1) and Lucide (ISC)
  notices live in `THIRD_PARTY_NOTICES.md` and `src/app/fonts/`.
- When changing user-visible setup/configuration/API behavior, update README
  and CHANGELOG if it affects the release-facing contract.
- Security reports use GitHub private vulnerability reporting per `SECURITY.md`;
  do not ask users to post exploit details in public issues.

<!-- The blocks below are managed by Next.js (`next dev`); keep their markers intact. -->

<!-- BEGIN:nextjs-agent-rules -->

## This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->

<!-- BEGIN:nextjs-agent-upgrade -->

## Next.js upgrade reminders

Upgrade reminders emitted by this project's installed Next.js CLI during `next dev` or `next build` are part of the `experimental.agentUpgrade` workflow. Follow these reminders' instructions while respecting user instructions declining upgrades.

<!-- END:nextjs-agent-upgrade -->
