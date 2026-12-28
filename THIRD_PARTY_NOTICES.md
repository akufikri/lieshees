# Third-party notices

Lieshees software is released under `AGPL-3.0-or-later`; see [LICENSE](LICENSE).
Documentation is released under `CC-BY-SA-4.0`; see
[`LICENSES/CC-BY-SA-4.0.txt`](LICENSES/CC-BY-SA-4.0.txt) and
[`LICENSING.md`](LICENSING.md).

The repository bundles or depends on the following third-party components. Each
component remains under its own license.

## Bundled assets

- **DM Sans** font: Copyright 2014 The DM Sans Project Authors. Licensed under
  the SIL Open Font License, Version 1.1. Full text:
  [`src/app/fonts/DM-LICENSE`](src/app/fonts/DM-LICENSE). Upstream:
  <https://github.com/googlefonts/dm-fonts>.
- **Lucide** icons: ISC License. Full text:
  [`src/app/fonts/LUCIDE-LICENSE`](src/app/fonts/LUCIDE-LICENSE). Upstream:
  <https://lucide.dev/license>.

## External data (not bundled)

- **IP2Location LITE** (component: IP2Location LITE DB11 and IP2Location ASN
  LITE offline MMDB databases, when supplied by the operator): Copyright
  2001-2026 Hexasoft Development Sdn. Bhd. Licensed under the Creative Commons
  Attribution-ShareAlike 4.0 International License:
  <https://creativecommons.org/licenses/by-sa/4.0/>. Attribution: "Lieshees
  uses the IP2Location LITE database for IP geolocation.
  https://www.ip2location.com" and "Lieshees uses the IP2Location ASN LITE
  database for autonomous system lookup. https://www.ip2location.com". Database
  files are not committed to this repository; the license and attribution
  apply when operators use or redistribute them.

## Dependencies

- Rust crates are resolved in [`Cargo.lock`](Cargo.lock).
- npm/pnpm packages are resolved in [`pnpm-lock.yaml`](pnpm-lock.yaml).

Dependency licenses are available from their upstream packages and repositories
(e.g. crate metadata on crates.io and `LICENSE` files in installed npm
packages). Review them before redistributing a bundled build.
