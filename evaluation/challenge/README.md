# Challenge outcome evaluation fixture

These checks are experimental and aggregate-only. They record whether the
server-issued dungeon was completed, expired, superseded, hit invalid attempts
or was moved with the text-only fallback enabled. They do not prove that a
visitor is human, and they do not identify a tool or person.

## Authorized automation fixture

Run the deterministic local challenge tests from the repository root:

```bash
cargo test -p lieshees-backend --test challenge \
  challenge_issue_move_completion_and_clearance_contract -- --nocapture
cargo test -p lieshees-backend --test challenge \
  challenge_parallel_completion_issues_one_clearance_and_expiry_purges -- --nocapture
```

The first test issues a server session, records one blocked move, solves the
dungeon with the fallback flag enabled, completes once, and checks the metrics
endpoint for issued, completed, invalid-attempt and fallback counts. The second
test checks single-use completion and that purge keeps the expired/abandoned
aggregate. Neither test uses a real network target.

## Local human usability fixture

1. Start the local stack (`pnpm start`) with a challenge policy and a test
   domain. Use a disposable local runtime and synthetic demo data.
2. Open the Guard challenge interstitial in a browser. Toggle **Text-only
   mode** before the first move, solve the route with keyboard arrows or the
   labelled direction buttons, and confirm the clearance cookie allows the
   protected route.
3. Open a second session and let it expire without moving. Trigger cleanup or
   wait for the cleanup interval, then inspect
   `GET /api/v1/challenge/metrics` as an authenticated admin.
4. Record the `outcomes` fields: `issued`, `completed`, `expired_abandoned`,
   `superseded`, `invalid_attempts`, `fallback_sessions`, `completion_rate`
   and `coverage`. Missing activity before `metrics_since` is unknown, not zero.

Fallback usage is reported by the browser (`fallback: true` on a move).
Treat it as a usability signal only. The aggregate table stores UTC days and
survives session-row purges; session rows still respect the normal cleanup
interval.
