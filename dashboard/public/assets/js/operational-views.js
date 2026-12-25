(function (root) {
  function create(ctx) {
    const { state, ensureDeps, domainHost, go, ui } = ctx;
    const {
      view, box, metrics, pairs, table, tag, mono, esc, count, fmtTime, fmtList,
      loadingBox, errorBox, emptyBox, info, notice, single, button,
    } = ui;

    function fmtBytes(n) {
      let v = Number(n) || 0;
      if (v < 1024) return v + " B";
      const units = ["KB", "MB", "GB", "TB"];
      let i = -1;
      do {
        v /= 1024;
        i++;
      } while (v >= 1024 && i < units.length - 1);
      return v.toFixed(i === 0 ? 1 : 2) + " " + units[i];
    }

    function trafficPage() {
      ensureDeps();
      const s = state.traffic;
      const refresh = single("refresh-cw", "retryLive('traffic')", "Refresh traffic");
      if (!s.loaded && s.loading)
        return view(box("Traffic telemetry", loadingBox("traffic telemetry"), refresh));
      if (!s.loaded && s.error)
        return view(box("Traffic telemetry", errorBox(s.error, "traffic", "Could not load /api/v1/traffic"), refresh));
      const d = s.data || {};
      const daily = Array.isArray(d.daily) ? d.daily : [];
      const actions = Array.isArray(d.actions) ? d.actions : [];
      const recent = Array.isArray(d.recent) ? d.recent : [];
      const max = Math.max(1, ...daily.map((x) => Number(x.events) || 0));
      const chartHtml = daily.length
        ? `<div class="traffic-bars" role="img" aria-label="Daily security event counts">${daily
            .map((x) => {
              const h = Math.max(4, Math.round(((Number(x.events) || 0) / max) * 100));
              return `<div class="traffic-bar" title="${esc(x.date)} · ${esc(String(x.events ?? 0))} events"><span style="height:${h}%"></span><small>${esc(String(x.date || "").slice(5))}</small></div>`;
            })
            .join("")}</div>`
        : emptyBox("No security events have been recorded in the last " + (d.window_days ?? 14) + " days.");
      const actionHtml = actions.length
        ? table(["Action", "Events"], actions.map((x) => [[tag(String(x.action || "—")), count(x.count ?? 0)]]))
        : emptyBox("No event actions in this window.");
      const recentHtml = recent.length
        ? table(
            ["Time", "Domain", "Action", "Risk", "Rules"],
            recent.map((x) => [[
              fmtTime(x.occurred_at),
              mono(domainHost(x.domain_id)),
              x.action ? tag(String(x.action)) : "—",
              x.risk == null ? "—" : esc(String(x.risk)),
              esc(fmtList(x.rule_ids)),
            ]]),
          )
        : emptyBox("No recent events returned by the backend.");
      view(
        metrics([
          ["Events (window)", count(d.window_events ?? 0), "activity"],
          ["Total events", count(d.total_events ?? 0), "shield-alert"],
          ["Incidents", count(d.total_incidents ?? 0), "layers"],
          ["Window", (d.window_days ?? 14) + " days", "gauge"],
        ]) +
          box("Daily event volume", chartHtml, refresh) +
          box("Actions in window", actionHtml) +
          box("Recent events · /api/v1/traffic", recentHtml, button("All security events", "go(3)", "arrow-up-right", "link")) +
          notice("Traffic data is aggregated from recorded security events in SQLite. It updates when the gateway stores new events; the dashboard does not generate simulated chart data."),
      );
    }

    function rateLimitPage() {
      ensureDeps();
      const s = state.rateLimits;
      const refresh = single("refresh-cw", "retryLive('rateLimits')", "Refresh rate limits");
      if (!s.loaded && s.loading)
        return view(box("Rate limiting", loadingBox("rate limits"), refresh));
      if (!s.loaded && s.error)
        return view(box("Rate limiting", errorBox(s.error, "rateLimits", "Could not load /api/v1/rate-limits"), refresh));
      const d = s.data || {}, login = d.login || {}, traffic = d.traffic || {};
      view(
        metrics([
          ["Failed attempts", count(login.max_failures ?? 0), "shield-alert"],
          ["Window", (login.window_secs ?? 0) + " s", "gauge"],
          ["Scope", esc(login.scope || "—"), "key-round"],
          ["Traffic enforcement", traffic.enforcement ? "Enabled" : "Disabled", "activity"],
        ]) +
          box(
            "Login rate limiter · backend config",
            pairs([
              ["Max failures", count(login.max_failures ?? 0)],
              ["Window", (login.window_secs ?? 0) + " seconds"],
              ["Key scope", esc(login.scope || "—")],
              ["Storage", esc(login.storage || "—")],
            ]),
            refresh,
          ) +
          box(
            "Traffic throttling",
            notice(esc(traffic.note || "No traffic throttling configuration returned by the backend.")) +
              info("The login limiter protects the admin sign-in endpoint and returns HTTP 429 with Retry-After. This page reads /api/v1/rate-limits from the backend."),
          ),
      );
    }

    function decoyPage() {
      ensureDeps();
      const s = state.decoy;
      const refresh = single("refresh-cw", "retryLive('decoy')", "Refresh decoy sessions");
      if (!s.loaded && s.loading)
        return view(box("Decoy environments", loadingBox("decoy sessions"), refresh));
      if (!s.loaded && s.error)
        return view(box("Decoy environments", errorBox(s.error, "decoy", "Could not load /api/v1/decoy"), refresh));
      const d = s.data || {};
      const items = Array.isArray(d.items) ? d.items : [];
      const rows = items.map((x) => [[
        mono(x.id || "—"),
        mono(domainHost(x.domain_id)),
        fmtTime(x.started_at),
        fmtTime(x.expires_at),
        esc(fmtList(x.budget_state)),
      ]]);
      view(
        metrics([
          ["Active", count(d.active ?? 0), "layers"],
          ["Expired", count(d.expired ?? 0), "activity"],
          ["Total sessions", count(d.total ?? 0), "database"],
        ]) +
          box(
            "Decoy sessions · /api/v1/decoy",
            rows.length
              ? table(["Session ID", "Domain", "Started", "Expires", "Budget state"], rows)
              : emptyBox("No decoy sessions have been recorded by the backend yet."),
            refresh,
          ) +
          notice("Decoy session inventory is read from the backend decoy_sessions table. The dashboard does not create synthetic environments or simulate decoy traffic."),
      );
    }

    function storagePage() {
      ensureDeps();
      const s = state.storage;
      const refresh = single("refresh-cw", "retryLive('storage')", "Refresh storage");
      if (!s.loaded && s.loading)
        return view(box("Storage and retention", loadingBox("storage usage"), refresh));
      if (!s.loaded && s.error)
        return view(box("Storage and retention", errorBox(s.error, "storage", "Could not load /api/v1/storage"), refresh));
      const d = s.data || {}, database = d.database || {}, snapshot = d.snapshot || {}, counts = d.counts || {}, retention = d.retention || {};
      const retentionRows = [
        ["Events", (retention.events_days ?? 0) + " days"],
        ["Incidents", (retention.incidents_days ?? 0) + " days"],
        ["Audit logs", (retention.audit_days ?? 0) + " days"],
        ["Challenge sessions", (retention.challenge_ttl_secs ?? 0) + " seconds"],
        ["Decoy sessions", (retention.decoy_ttl_secs ?? 0) + " seconds"],
      ].map((cells) => [cells]);
      view(
        metrics([
          ["Database", fmtBytes(database.size_bytes), "database"],
          ["WAL", fmtBytes(database.wal_bytes), "activity"],
          ["Snapshot", fmtBytes(snapshot.size_bytes), "layers"],
          ["Audit records", count(counts.audit_logs ?? 0), "scroll-text"],
        ]) +
          box(
            "Storage usage · /api/v1/storage",
            pairs([
              ["Database total", fmtBytes(database.size_bytes)],
              ["Main DB file", fmtBytes(database.db_bytes)],
              ["WAL", fmtBytes(database.wal_bytes)],
              ["SHM", fmtBytes(database.shm_bytes)],
              ["Snapshot", (snapshot.exists ? "Present" : "Missing") + " · " + fmtBytes(snapshot.size_bytes)],
              ["Last snapshot", fmtTime(snapshot.last_snapshot_at)],
              ["Domains", count(counts.domains ?? 0)],
              ["Policies", count(counts.policies ?? 0)],
              ["Events", count(counts.events ?? 0)],
              ["Incidents", count(counts.incidents ?? 0)],
              ["Challenge sessions", count(counts.challenge_sessions ?? 0)],
              ["Decoy sessions", count(counts.decoy_sessions ?? 0)],
            ]),
            refresh,
          ) +
          box("Retention defaults", table(["Class", "Retention"], retentionRows)) +
          notice("Storage sizes are measured from the backend database, WAL/SHM files and snapshot file. Retention values are defaults reported by the backend; no cleanup job is triggered from this page."),
      );
    }

    function securityPage() {
      ensureDeps();
      const s = state.security;
      const refresh = single("refresh-cw", "retryLive('security')", "Refresh security inventory");
      if (!s.loaded && s.loading)
        return view(box("Security and keys", loadingBox("security inventory"), refresh));
      if (!s.loaded && s.error)
        return view(box("Security and keys", errorBox(s.error, "security", "Could not load /api/v1/security"), refresh));
      const d = s.data || {};
      const secrets = Array.isArray(d.secrets) ? d.secrets : [];
      const tokens = Array.isArray(d.api_tokens) ? d.api_tokens : [];
      const secretRows = secrets.map((x) => [[
        mono(x.id || "—"),
        esc(x.username || x.user_id || "—"),
        esc(x.type || "—"),
        mono(x.key_id || "—"),
        x.format_version == null ? "—" : mono("v" + x.format_version),
        fmtTime(x.created_at),
      ]]);
      const tokenRows = tokens.map((x) => [[
        mono(x.id || "—"),
        esc(x.name || "—"),
        esc(x.username || x.user_id || "—"),
        fmtTime(x.created_at),
        x.expires_at ? fmtTime(x.expires_at) : "—",
        fmtList(x.last_used_at),
        x.revoked_at ? tag("Revoked") : tag("Active"),
      ]]);
      view(
        metrics([
          ["Active sessions", count(d.active_sessions ?? 0), "shield-check"],
          ["API tokens", count(tokens.length), "key-round"],
          ["Secrets", count(secrets.length), "database"],
          ["Recovery codes", count(d.recovery_codes_unused ?? 0), "scroll-text"],
        ]) +
          box(
            "Key and session inventory · /api/v1/security",
            pairs([
              ["Master key ID", mono(d.master_key_id || "—")],
              ["Secure cookies", d.secure_cookies ? "Enabled" : "Disabled"],
              ["Session TTL", (d.session_ttl_secs ?? 0) + " seconds"],
              ["Active sessions", count(d.active_sessions ?? 0)],
              ["Unused recovery codes", count(d.recovery_codes_unused ?? 0)],
            ]),
            refresh,
          ) +
          box(
            "Secrets metadata",
            secretRows.length
              ? table(["ID", "User", "Type", "Key ID", "Format", "Created"], secretRows)
              : emptyBox("No encrypted secrets are stored by the backend yet."),
          ) +
          box(
            "API tokens",
            tokenRows.length
              ? table(["ID", "Name", "User", "Created", "Expires", "Last used", "Status"], tokenRows)
              : emptyBox("No API tokens have been created for this instance."),
          ) +
          notice("Only metadata is returned by /api/v1/security. Token hashes, encrypted secret material and private keys are never exposed."),
      );
    }

    function settingsPage() {
      ensureDeps();
      const s = state.settings;
      const refresh = single("refresh-cw", "retryLive('settings')", "Refresh settings");
      if (!s.loaded && s.loading)
        return view(box("Settings", loadingBox("instance settings"), refresh));
      if (!s.loaded && s.error)
        return view(box("Settings", errorBox(s.error, "settings", "Could not load /api/v1/settings"), refresh));
      const d = s.data || {};
      view(
        metrics([
          ["Bind", esc(d.bind || "—"), "settings"],
          ["Snapshot version", count(d.snapshot_version ?? 0), "database"],
          ["Session TTL", (d.session_ttl_secs ?? 0) + " s", "gauge"],
          ["Static frontend", d.static_frontend_enabled ? "Enabled" : "Disabled", "layers"],
        ]) +
          box(
            "Runtime configuration · /api/v1/settings",
            pairs([
              ["Bind address", mono(d.bind || "—")],
              ["Master key ID", mono(d.master_key_id || "—")],
              ["Snapshot TTL", (d.snapshot_ttl_secs ?? 0) + " seconds"],
              ["Snapshot refresh", (d.snapshot_refresh_secs ?? 0) + " seconds"],
              ["Session TTL", (d.session_ttl_secs ?? 0) + " seconds"],
              ["Login max failures", count(d.login_max_failures ?? 0)],
              ["Login window", (d.login_window_secs ?? 0) + " seconds"],
              ["Argon2 memory", (d.argon2_memory_kib ?? 0) + " KiB"],
              ["Argon2 iterations", count(d.argon2_iterations ?? 0)],
              ["Argon2 parallelism", count(d.argon2_parallelism ?? 0)],
              ["Secure cookies", d.secure_cookies ? "Enabled" : "Disabled"],
              ["Static frontend", d.static_frontend_enabled ? "Enabled" : "Disabled"],
              ["Snapshot version", count(d.snapshot_version ?? 0)],
              ["Last snapshot", fmtTime(d.last_snapshot_at)],
            ]),
            refresh,
          ) +
          notice("These values come from the backend configuration file and SQLite state through /api/v1/settings. Edit the backend configuration file and restart the backend to change runtime settings."),
      );
    }

    return { trafficPage, rateLimitPage, decoyPage, storagePage, securityPage, settingsPage };
  }

  root.LiesheesOperationalViews = { create };
})(globalThis);
