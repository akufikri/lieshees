# Licensing

Lieshees uses copyleft licensing so the project can be sold commercially while
requiring redistributors and network operators to keep the corresponding source
available under the same license.

## License map

| Material | License | Full text |
| --- | --- | --- |
| Software source code: `crates/`, `src/`, `bin/lieshees.mjs`, project configs/scripts, examples, and other executable/build material | `AGPL-3.0-or-later` | [`LICENSE`](LICENSE) |
| Project documentation and artwork not listed as third-party: `README.md`, `CHANGELOG.md`, `AGENTS.md`, `SECURITY.md`, `LICENSING.md`, `THIRD_PARTY_NOTICES.md`, and similar prose/assets | `CC-BY-SA-4.0` | [`LICENSES/CC-BY-SA-4.0.txt`](LICENSES/CC-BY-SA-4.0.txt) |
| Bundled third-party assets and dependencies | Their respective licenses | [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and files under `src/app/fonts/` |

Code samples or source snippets embedded in documentation remain under
`AGPL-3.0-or-later`. Bundled third-party components are not relicensed by this
project; DM Sans is under the SIL Open Font License 1.1 and Lucide is under the
ISC License as recorded in `THIRD_PARTY_NOTICES.md`.

## What this permits and requires

- **Commercial sale is allowed** under both `AGPL-3.0-or-later` and
  `CC-BY-SA-4.0`.
- **Software (`AGPL-3.0-or-later`):** if you distribute Lieshees code or a
  modified version, or make a modified version available to users over a
  network, you must provide the corresponding source code under the same
  `AGPL-3.0-or-later` license and preserve license/copyright notices. See the
  full license text in [`LICENSE`](LICENSE) for exact terms, including section
  13 (Remote Network Interaction).
- **Documentation (`CC-BY-SA-4.0`):** you may share and adapt the documentation,
  including commercially, provided you give appropriate attribution, link to
  the license, indicate changes, and distribute contributions under the same
  license. See [`LICENSES/CC-BY-SA-4.0.txt`](LICENSES/CC-BY-SA-4.0.txt).
- **Third-party components:** retain their original license notices and comply
  with their terms when redistributing.

This file is a summary, not legal advice; the authoritative terms are the full
license texts linked above.

## Why these licenses

`AGPL-3.0-or-later` covers both distribution and network-service use, which
matches a self-hosted gateway that may be offered to users over a network.
`CC-BY-SA-4.0` is appropriate for documentation and creative content.

`GPL-2.0`, `GPL-3.0`, and `MPL-2.0` are not applied as the project license:
GPL-2.0 and GPL-3.0 are mutually incompatible for one combined work; GPL-3.0
does not require source disclosure when software is only offered over a
network; and MPL-2.0 is file-level copyleft that does not keep the whole
combined application under the same license.

## Historical releases

The already-published `v0.1.0` release snapshot remains available under the MIT
License it was published with. Commits and releases after the license change
adopt `AGPL-3.0-or-later` for software and `CC-BY-SA-4.0` for documentation as
described above.
