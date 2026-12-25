# 🛡️ Lieshees

A self-hosted web defense and deception gateway. The Rust workspace contains
`lieshees-core`, `lieshees-guard`, and `lieshees-backend`; an Astro 7 dashboard
is served same-origin by the backend.

## Current status

**Implemented and usable:** admin authentication with Argon2id, TOTP and
recovery codes; session cookies with CSRF protection; bearer tokens and logout;
domain draft creation with DNS TXT verification, verification and upstream
editing; policy drafts, publish and rollback; read-only Events, Incidents and
Audit views; backend health endpoints and Guard metrics. The dashboard has no
mock, sample or simulated data: every operational page reads a backend API,
including traffic aggregates (`/api/v1/traffic`), login rate-limit and Guard
status (`/api/v1/rate-limits`), decoy session inventory (`/api/v1/decoy`),
storage and retention (`/api/v1/storage`), key/token metadata
(`/api/v1/security`) and runtime configuration (`/api/v1/settings`). Policy
publication currently documents `{"mode":"observe"}` only.

**Not implemented yet:** Guard traffic throttling, request telemetry ingestion,
decoy routing, active retention cleanup, master-key rotation and server-side
challenge verification. The dungeon challenge is a dynamic client-side practice
preview. Backup automation, PostgreSQL, post-quantum cryptography and AI
detection are not implemented.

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

Captured from the live browser E2E run. Desktop captures are 1440×900; the
mobile capture is 390×844.

<p align="center">
  <img src="assets/screenshots/dashboard-overview.png" alt="Live dashboard Overview and health (1440×900)" width="720">
  <br><em>Live dashboard Overview and health</em>
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-domains.png" alt="Live Domains page after upstream edit (1440×900)" width="720">
  <br><em>Live Domains page after upstream edit</em>
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-dungeon.png" alt="Dungeon challenge Standard rune-gate preview (1440×900)" width="720">
  <br><em>Dungeon challenge Standard rune-gate preview</em>
</p>
<p align="center">
  <img src="assets/screenshots/dashboard-mobile.png" alt="Dashboard mobile view (390×844)" width="260">
  <br><em>Dashboard mobile view</em>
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

## Embed the dungeon challenge (captcha-style)

Serve `dashboard/public/assets/embed/lieshees-dungeon.js` from the Lieshees
backend and add a widget container wherever the challenge should appear:

```html
<div data-lieshees-dungeon data-difficulty="Standard" data-variant="auto"
     data-challenge-id="optional-id" data-name="lieshees_challenge"
     data-callback="onLiesheesDungeon"></div>
<script src="https://YOUR-LIESHEES-HOST/assets/embed/lieshees-dungeon.js" async></script>
```

The Shadow DOM isolates widget styles, and the script auto-mounts
`[data-lieshees-dungeon]`. The public API is
`window.LiesheesDungeonWidget.mount(el)` / `reset(el)`. It dispatches
`lieshees:dungeon-complete`, `lieshees:dungeon-reset`,
`lieshees:dungeon-alternative` and `lieshees:dungeon-error`; an optional global
callback can receive completion details. Completion also writes a hidden input
whose value is a base64url-encoded JSON proof. The widget supports the dynamic
eight variants and rune-gate twist, plus an accessible fallback event.

The proof includes `client_proof_only: true`: it demonstrates client-side
rendering and completion only, **not a server-verified captcha token**. Server
challenge issuance/validation and Guard enforcement remain future work. A full
example is in `dashboard/public/embed-example.html`.

## Anti-AI / anti-automation posture

There is no absolute guarantee that a human-visible puzzle is unreadable or
unsolvable by AI. The local-only `docs/CHALLENGE-HARDENING.md` research informs
the direction below; the document is not tracked in git.

- Make the server authoritative: use a CSPRNG seed and state, and never expose
  the seed, map, answer or proof in the DOM or client.
- Validate one-step moves through an API, with atomic single-use state,
  TTL/session binding and a short-lived verification token enforced by Guard.
- Treat canvas, isolated rendering and opaque IDs as speed bumps, not security
  boundaries.
- Combine with behavioral/risk signals (pointer, keyboard, timing and
  automation indicators) under explicit privacy limits.
- Consider WebAuthn or device attestation later; keep the accessible fallback
  at lower assurance with risk limits.

The current client generator remains an algorithmic, dynamic prototype. Server
verification and a hardened anti-AI implementation are **not built yet**.

## Verification and known limits

- Full browser E2E: `python3 scripts/e2e_fullstack.py` covers recovery-code
  login, live Domains upstream edit, SQLite → snapshot → Guard → upstream B,
  unknown Host 421, policies, audit and health, and writes the screenshots.
- Dashboard data audit: operational pages read only `/api/v1` and
  `/health/ready` data, including Traffic, Rate limiting, Decoy environments,
  Storage and retention, Security and keys and Settings. Documentation and Help
  are static guidance; the Dungeon challenge remains a client-side preview.
- Embed widget: `python3.11 dashboard/tests/embed_widget_verify.py` (204 checks).
  Playwright requires Python 3.11; the E2E script also supports a system Edge
  fallback when its normal browser path is unavailable.
- Dungeon algorithms: `node --test dashboard/tests/dungeon.test.cjs` (7 tests).
- Dashboard production build: `cd dashboard && npm run build`.
- Rust workspace: `cargo test --workspace`.
- The admin API binds to loopback in the example configuration and uses HTTP;
  deploy behind a trusted TLS-terminating proxy for remote access.
- Master-key rotation and multi-key migration are not implemented.
- Event ingestion, active traffic throttling, server-side challenge
  verification, decoy routing and retention cleanup are not implemented.
- `docs/` contains local-only design material and is not included in this repo.
- Screenshots are Chromium captures; no formal WCAG audit has been completed.

## Non-goals

- Lieshees does not replace application authentication, authorization,
  validation or patching.
- The current prototype makes no hosted multi-tenant isolation claim.
- There are no "quantum-proof" guarantees.
