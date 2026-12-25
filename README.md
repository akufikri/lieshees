<p align="center">
  <img src="assets/branding/lieshees-logo.png" alt="Lieshees" width="420">
</p>

# Lieshees

A self-hosted web defense and deception gateway. The Rust workspace contains
`lieshees-core`, `lieshees-guard`, and `lieshees-backend`; an Astro 7 dashboard
is served same-origin by the backend.

## Current status

**Implemented and usable:** admin authentication with Argon2id, TOTP and
recovery codes; session cookies with CSRF protection; bearer tokens and logout;
domain draft creation with DNS TXT verification, verification and upstream
editing; policy drafts, publish and rollback; read-only Events, Incidents and
Audit views; backend health endpoints and Guard metrics. Policy publication
currently documents `{"mode":"observe"}` only.

**Prototype or not enforced yet:** the traffic sample chart is illustrative,
not live telemetry. Rate limiting is not an active traffic control. The dungeon
challenge is a dynamic client-side prototype, not server-verified. Decoy
environments, storage/retention backup automation, key rotation, PostgreSQL,
post-quantum cryptography and AI detection are not implemented.

## Architecture at a glance

```text
Client -> Guard ingress/TLS -> host validation -> policy snapshot -> signals
       -> decision -> upstream OR challenge OR short block OR isolated decoy
       -> bounded event queue -> background writer -> storage

Admin browser -> same-origin Astro dashboard -> Rust backend API -> SQLite
                                      backend publishes snapshot -> Guard
```

- **Core:** shared host, snapshot and upstream validation.
- **Guard:** Rust HTTP(S) reverse proxy; routes against a validated immutable
  snapshot rather than querying the database per request.
- **Backend:** Rust control plane with SQLite storage, admin API, auth,
  domains, policies, audit and snapshot publication.
- **Dashboard:** Astro 7 UI served by the backend from `dashboard/dist`.

## Screenshots

These screenshots are captured by the browser E2E run and are not bundled as
mockups. The mobile view is intentionally shown narrower than desktop.

<p align="center">
  <img src="assets/screenshots/dashboard-overview.png" alt="Dashboard overview" width="720">
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-domains.png" alt="Domain management" width="720">
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-dungeon.png" alt="Dynamic dungeon challenge prototype" width="720">
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-mobile.png" alt="Dashboard on mobile" width="260">
</p>

## Build and run

Requires Rust and Node.js. From the repository root, build and test the Rust
workspace:

```bash
cargo build
cargo test --workspace
```

### Dashboard and backend

Install and build the Astro dashboard. The live backend example serves the
result from `dashboard/dist` at `http://127.0.0.1:8081` (loopback HTTP, so its
`secure_cookies: false` setting is for local development only).

```bash
cd dashboard
npm install
npm run build
cd ..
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

Start the backend and open the dashboard. `examples/backend.json` is the
non-dashboard backend configuration; `examples/backend-live.json` enables
same-origin static serving.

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

## Dynamic dungeon prototype

The client-side challenge provides **Auto** plus eight algorithmic layouts:
Braid, Rooms, Cavern, Pillars, Rings, Spiral, Lattice and Snake. Layouts are
seeded and deterministic. Easy uses an 11×7 grid; Standard uses 15×9. The
rune-gate twist, **New layout**, **Restart position**, and an accessible
alternative are available in the UI. This is a visual/interaction prototype;
the server does not verify challenge completion.

Dungeon tests live at `dashboard/tests/dungeon.test.cjs` and can be run with:

```bash
cd dashboard
node --test tests/dungeon.test.cjs
```

## Verification and known limits

- Rust workspace coverage: `cargo test --workspace`.
- Dungeon algorithm coverage: `node --test dashboard/tests/dungeon.test.cjs`.
- Dashboard production build: `cd dashboard && npm run build`.
- Browser E2E: `scripts/e2e_fullstack.py` (when present in the checkout).
- The admin API binds to loopback in the example configuration and uses HTTP;
  deploy behind a trusted TLS-terminating proxy for remote access.
- Master-key rotation and multi-key migration are not implemented.
- Event ingestion, active traffic controls, server-side challenge verification
  and decoy environments are not implemented.
- `docs/` contains local-only design material and is not included in this repo.
- Screenshots are Chromium captures; no formal WCAG audit has been completed.

## Non-goals

- Lieshees does not replace application authentication, authorization,
  validation or patching.
- The current prototype makes no hosted multi-tenant isolation claim.
- There are no "quantum-proof" guarantees.
