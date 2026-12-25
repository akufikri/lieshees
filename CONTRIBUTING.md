# Contributing to Lieshees

Lieshees welcomes focused bug fixes, documentation improvements, tests, accessibility fixes, security hardening, and well-scoped features. For large architecture, policy, or protocol changes, open or reference an issue first and agree on scope with the maintainer before substantial implementation.

## Choosing a contribution

- Explain the concrete problem and keep related corrections together.
- Report what you verified and any coverage you could not run. Do not present source-only reasoning as runtime evidence.
- Justify the review and maintenance cost of a change. Prefer extending existing endpoints, pages, crates, and conventions before adding new layers or services.
- Keep cosmetic polish with useful fixes where practical; collect unrelated cosmetic suggestions in an issue rather than mixing them into a behavior change.
- Finish or consolidate open work before starting a large series of pull requests. Link overlapping issues or PRs as soon as the overlap is known.
- Start with issues labeled `good first issue` or `help wanted` when available, or the open backlog issues (`LS-*`).

## Reporting issues

Every request should be tracked in a GitHub Issue before work starts. Use the issue type, labels, milestone, and project fields maintained by the repository.

Write issues in **English, completely and in detail**, using the relevant sections:

- **Context / goal:** the concrete problem, desired outcome, and affected user or workflow.
- **Scope:** components, dependencies, and boundaries.
- **Requirements:** actionable checklist of required behavior.
- **Acceptance criteria:** observable checks that prove completion.
- **Verification / test plan:** focused tests, commands, edge cases, or browser checks needed.
- **Risks / notes:** tradeoffs, constraints, migration/compatibility concerns.
- **Out of scope:** what this issue intentionally does not cover.
- **References:** source files, related issues/PRs, or external references when needed.

For bug reports include the observed result, shortest reproduction, tested version/commit, environment, expected behavior grounded in documentation/source/an existing good version, and the smallest useful sanitized output or screenshot. State observed impact and frequency. Mark missing information clearly (`NOT_ENOUGH_INFO`) rather than guessing. One issue per underlying problem; add related symptoms to the existing issue.

Feature and design proposals can start with a problem and desired outcome; examples, prior art, and measurements help but are not required. Maintainers may ask follow-up questions and decide scope.

Security reports must **not** be opened as public issues. Follow [`SECURITY.md`](SECURITY.md) and use GitHub private vulnerability reporting through the Security tab.

## Branch and pull request workflow

Development changes must use a new branch from up-to-date `main` and merge back through a pull request. `main` is protected by a repository ruleset; direct pushes, force-pushes, and branch deletion are not part of the workflow.

```bash
git switch main
git pull --ff-only
git switch -c <type>/<issue-number>-<short-slug>
```

Examples: `feat/28-node-cli-installer`, `fix/42-csrf-refresh`, `docs/30-contributing`, `refactor/17-snapshot-validation`.

- Reference the issue in commits and in the PR body (`Closes #N` or `Refs #N`).
- Keep the PR scoped to the issue. Split unrelated work into separate branches/PRs.
- Delete the branch after merge; keep the issue/PR trail readable.
- Do not overwrite unrelated working-tree changes.

## Pull request ownership and readiness

AI-assisted contributions are welcome. Every PR must have a human owner who takes responsibility for the complete change, including code, tests, documentation, and claims produced with AI assistance. The PR author is the owner unless another human is named in the PR and explicitly accepts ownership.

Before requesting review, the human owner must:

- Review the final diff and relevant existing code; be able to explain the problem, chosen approach, fit with the repository, and meaningful edge cases.
- Provide evidence that the change works: summarize what was checked, observed results, and gaps in the PR body. Use focused tests, representative CLI/HTTP output, screenshots, or other checks appropriate to the change. Never report an unrun check as passing.
- Keep the PR description concise and current: problem, observable outcome, approach, verification evidence, and risk/limitations.

PR titles must use a conventional commit subject, for example:

```text
feat: add server-side challenge session API
fix: prevent duplicate admin creation
docs: add contributor guide
refactor: simplify snapshot validation
```

Accepted types include `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, and `revert`. Draft PRs may request early feedback; leave human readiness/ownership declarations to the human owner. AI agents must not attest to human review on a human's behalf. Maintainers review the final diff, scope, and evidence before merging; passing CI or automated review does not replace human ownership.

If an overlap with another open PR or recently merged change appears, link it in the PR description or a comment, then rebase/align, narrow to the remaining work, or close if fully superseded.

## Development setup and checks

Requirements: Rust stable with Cargo, Node.js >=18, pnpm 11.0.3, and a supported shell/OS (the CLI itself is cross-platform Node.js).

```bash
pnpm start          # build if needed, initialize runtime/admin, serve dashboard/API :8081
pnpm dev            # backend + Next.js dev server :3000
pnpm dev:web        # Next.js dev server only (proxies /api and /health to :8081)
pnpm guard          # Guard after a published snapshot exists
pnpm status         # backend/dev/Guard state
pnpm stop           # stop processes started by the CLI
pnpm lieshees build # build Rust binaries + dashboard static export out/
```

See [`README.md`](README.md) for environment variables, runtime paths, manual setup, and architecture. The Node CLI lives at `bin/lieshees.mjs`; keep it aligned with setup instructions and document behavior changes.

Run checks that cover your change from the repository root:

```bash
# Rust workspace
cargo build --bins
cargo test --workspace        # or the narrow crate/test while iterating

# Dashboard
pnpm exec next typegen
pnpm exec tsc --noEmit
pnpm run lint
pnpm run build                # static export out/

# Installer CLI
node --check bin/lieshees.mjs
pnpm test:cli
```

For UI changes, verify the rendered page in a browser at desktop and mobile widths and check errors/network behavior. For launcher/CLI changes, exercise an isolated runtime and alternate port (see `AGENTS.md` and `tests/lieshees-cli.test.mjs`). For data/schema changes, test migrations and recovery on a disposable copy.

## Code and design expectations

- Preserve security boundaries: host and upstream validation in `lieshees-core`, auth/CSRF/TOTP/recovery checks, session binding, snapshot validation, and secret redaction in logs. Do not weaken checks for convenience.
- Keep unimplemented capabilities honest: no fake data, mock proof, placeholder backend behavior, or UI labels claiming unimplemented features work. Read-only views must say they are read-only.
- Prefer extending existing patterns and shared helpers over duplicate implementations. Delete dead code and stale comments when changing behavior.
- Keep server-authoritative validation authoritative; never trust client-provided solved/proof/role flags.
- Respect accessibility: keyboard navigation, focus visibility, labels, reduced motion, screen-reader announcements, and non-color-only meaning for challenge/UI work.
- Do not claim security, performance, or reliability guarantees without measured evidence.
- For API/schema changes, update TypeScript types, schemas, frontend hooks/pages, migrations, backend tests, and docs together. Preserve compatibility or document an explicit migration decision.
- Avoid unnecessary dependencies and keep runtime/build paths reproducible.

## Documentation and changelog

- Update `README.md`, `AGENTS.md`, and `CHANGELOG.md` when user-visible setup, configuration, API, CLI, or behavior changes.
- Update `SECURITY.md` for security-policy/reporting changes and `LICENSING.md`/`THIRD_PARTY_NOTICES.md` for licensing or dependency-notice changes.
- Keep links and images valid; use relative links for repository files. Do not commit generated artifacts (`node_modules/`, `.next/`, `out/`, `target/`), local `docs/`, runtime databases/keys/logs, or secrets.
- All issue and PR information must be written in English, complete and detailed.

## Dependencies and licensing

- Avoid adding a dependency when the standard library or an existing project dependency is sufficient.
- Review new dependency licenses and preserve third-party notices (`THIRD_PARTY_NOTICES.md`).
- Project software is licensed under `AGPL-3.0-or-later`; documentation is `CC-BY-SA-4.0`. See [`LICENSING.md`](LICENSING.md) for the component map, commercial-use summary, source/ShareAlike obligations, and historical v0.1.0 MIT snapshot note. Contributing code or documentation means agreeing it may be distributed under the applicable project license.

## Review and maintainer process

- Maintainers triage issues, confirm scope, and review the final diff, tests, documentation, and claims.
- Scope changes that materially expand a proposal need an explicit decision in the linked issue/PR before integration.
- Review comments are about the work; address actionable feedback or explain disagreement with evidence.
- If a change overlaps an existing fix or PR, maintainers may ask for rebase, narrowing, or closure when superseded.
- Unresolved security, privacy, accessibility, or scope-fit issues can block merge; do not merge by bypassing protected-main rules.

## References

- [`README.md`](README.md) — project overview, CLI, manual setup, architecture, API, limits
- [`AGENTS.md`](AGENTS.md) — repository/agent workflow, traps, verification checklist
- [`SECURITY.md`](SECURITY.md) — vulnerability reporting and supported versions
- [`LICENSING.md`](LICENSING.md) — license map and obligations
- [`CHANGELOG.md`](CHANGELOG.md) — release history
