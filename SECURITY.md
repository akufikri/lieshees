# Security Policy

## Supported versions

| Version | Supported |
| --- | --- |
| `0.1.x` (including `v0.1.0` and current `main`) | :white_check_mark: |
| Older or untagged snapshots | :x: |

Security fixes are applied to the current supported line; older snapshots may
not receive patches. If a fix requires coordinated disclosure, details will be
published after a fix and advisory are available where practical.

## Reporting a vulnerability

Do **not** open a public GitHub issue with exploit details, proof-of-concept
payloads, or sensitive logs. Report privately using GitHub Security Advisories:

1. Open the repository **Security** tab and choose **Report a vulnerability**.
2. Or go directly to:
   <https://github.com/akufikri/lieshees/security/advisories/new>

Please include as much of the following as you can:

- affected version, tag, or commit hash;
- affected component and environment (OS, Rust/Node versions, config such as
  `observe` vs other modes);
- a clear description of the vulnerability and security impact;
- minimal reproduction steps or proof-of-concept;
- relevant sanitized logs or request/response excerpts — **remove secrets,
  cookies, tokens, master keys, admin credentials, and personal data**;
- any suggested fix, mitigation, or workaround;
- how you would like to be credited (optional).

Maintainers will make a best-effort acknowledgement and investigate the report.
This is an independent project with no guaranteed response SLA or bounty
program; timelines depend on severity, reproducibility, and maintainer
availability. Please keep details private until a fix and coordinated
disclosure are ready.

## In scope

Report vulnerabilities in Lieshees project code and shipped configuration,
including:

- `crates/lieshees-core`, `crates/lieshees-guard`, and `crates/lieshees-backend`;
- dashboard, API, and installer CLI (`bin/lieshees.mjs`);
- authentication, TOTP/recovery codes, sessions, CSRF, bearer tokens, and
  role/authorization checks;
- domain DNS verification, upstream validation, policy publication/rollback,
  snapshot validation, and Guard request routing/host checks;
- secret/master-key handling, file permissions, logging/redaction, and
  documented local deployment assumptions;
- server-side challenge flow once implemented (replay, forgery, leakage,
  binding, expiry, rate-limit, accessibility-bypass issues);
- dependency issues only where Lieshees configuration or code creates a
  demonstrable security impact.

## Out of scope

- Issues already documented as known limitations or unimplemented features in
  `README.md`, `AGENTS.md`, or issue tracker (unless the implementation creates
  a new security flaw);
- vulnerabilities in third-party services, operating systems, browsers,
  extensions, or upstream packages with no Lieshees-specific impact — report
  those to the upstream maintainer;
- the client-only practice dungeon on `/challenge` while it remains a preview
  with no server-side verification role;
- denial-of-service or resource-exhaustion tests against shared/public
  instances, including load or fuzzing without prior coordination;
- social engineering, phishing, physical access, or attacks requiring
  compromised admin/browser/host credentials that are outside the documented
  threat model;
- missing headers or best-practice hardening findings with no demonstrated
  impact.

## Research expectations

- Only test installations you own or are explicitly authorized to test. Use a
  local or staging/test instance whenever possible.
- Do not target third-party systems, users, or data, and do not access,
  modify, retain, or exfiltrate data that is not yours.
- Do not run destructive tests, degrade service, or use real user traffic for
  testing.
- Stop testing and report immediately if you encounter real credentials,
  personal data, or evidence of compromise.
- Good-faith research that follows these expectations will not be pursued or
  reported by the maintainer.

## Disclosure and credit

Maintainers will coordinate remediation and disclosure with the reporter
through the private advisory. Reporters may be credited in the advisory and
release notes when requested. Public disclosure before coordinated remediation
can put users at risk; please wait for an agreed disclosure date or a released
fix.

## References

- [`README.md`](README.md) — deployment and security notes
- [`LICENSING.md`](LICENSING.md) — project license and commercial/source obligations
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) — bundled and dependency licenses
- [`AGENTS.md`](AGENTS.md) — contributor and agent workflow
