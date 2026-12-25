const $ = (s) => document.querySelector(s),
  dlg = $("dialog"),
  esc = (v) =>
    String(v)
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
      .replaceAll("'", "&#39;");
const icon = (n) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${icons[n]}</svg>`;
const button = (t, fn, i = "", cls = "btn") =>
  `<button type="button" class="${cls}" onclick="${fn}">${i ? icon(i) : ""}${t}</button>`;
const single = (i, fn, t) =>
  `<button type="button" class="single" title="${t}" aria-label="${t}" onclick="${fn}">${icon(i)}</button>`;
const mono = (t) => `<code>${esc(t)}</code>`;
const count = (n) => n.toLocaleString("en-US");
const tag = (s) =>
  `<span class="tag ${/High|Critical|Blocked|unavailable|Failed|not_ready|failure|Superseded/i.test(s) ? "red" : /Pending|Medium|Investigating|review|Rate limited|paused|not configured|warning|Archived|draft/i.test(s) ? "amber" : /New|Low|Observed|Monitor|Draft|Planned|Challenged|Decoy|Disabled/i.test(s) ? "blue" : ""}">${esc(s)}</span>`;
const row = (a, b) => `<div class="line">${a}${b}</div>`;
const box = (title, html, action = "", cls = "") =>
  `<section class="box ${cls}">${title ? row("<h2>" + title + "</h2>", action) : ""}${html}</section>`;
const info = (t) => `<p class="info">${t}</p>`,
  notice = (t) =>
    `<div class="notice">${icon("circle-alert")}<span>${t}</span></div>`;
const pairs = (items) =>
  "<dl>" +
  items.map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join("") +
  "</dl>";
function table(headers, rows, emptyText = "No matching sample records.") {
  return `<div class="scroll" tabindex="0"><table><thead><tr>${headers.map((h) => "<th>" + h + "</th>").join("")}</tr></thead><tbody>${rows.map(([cells, fn]) => `<tr ${fn ? `onclick="${fn}"` : ""}>${cells.map((c) => "<td>" + c + "</td>").join("")}</tr>`).join("") || `<tr><td class="empty" colspan="${headers.length}">${esc(emptyText)}</td></tr>`}</tbody></table></div>`;
}
const field = (name, label, v = "", type = "text", attrs = "required") =>
  `<label>${label}<input type="${type}" name="${name}" value="${esc(v)}" ${attrs}></label>`;
const num = (k, l, v, min = 1, max = 99999) =>
  field(k, l, v, "number", `required min="${min}" max="${max}"`);
const options = (items, v) =>
  items
    .map((x) => `<option ${x === v ? "selected" : ""}>${esc(x)}</option>`)
    .join("");
const pick = (k, l, a, v) =>
  `<label>${l}<select name="${k}">${options(a, v)}</select></label>`;
const variantPick = (v = "auto") =>
  `<label>Variant<select name="variant">${LiesheesDungeon.variants
    .map(
      (x) =>
        `<option value="${esc(x.id)}" ${x.id === v ? "selected" : ""}>${esc(x.label)}</option>`,
    )
    .join("")}</select></label>`;
const toggle = (k, label, on = true) =>
  `<label class="switch"><input type="checkbox" name="${k}" ${on ? "checked" : ""}>${esc(label)}</label>`;
const form = (body, text = "Save settings", id = "editForm") =>
  `<form id="${id}">${body}<div role="alert" class="error"></div><button class="btn primary">${text}</button></form>`;
function modal(title, html, drawer = false, badge = "Sample data · Simulation only") {
  dlg.className = drawer ? "drawer" : "";
  dlg.innerHTML =
    row(
      `<h2 id="heading">${esc(title)}</h2>`,
      single("x", "dlg.close()", "Close"),
    ) +
    (badge ? `<p class="sample">${esc(badge)}</p>` : "") +
    html.replace('id="editForm"', 'id="dialogForm"');
  if (!dlg.open) dlg.showModal();
  dlg.scrollTop = 0;
  (
    (!drawer && dlg.querySelector("input:not([type=checkbox])")) ||
    dlg.querySelector("button")
  ).focus();
}
function bind(fn, id = dlg.open ? "dialogForm" : "editForm") {
  $("#" + id).onsubmit = (e) => {
    e.preventDefault();
    const f = new FormData(e.target),
      v = Object.fromEntries(f);
    try {
      for (const el of e.target.querySelectorAll("input[required]"))
        if (!el.value.trim()) throw Error("Complete all required fields.");
      fn(v, f);
    } catch (err) {
      e.target.querySelector(".error").textContent = err.message;
    }
  };
}
function bindAsync(fn, id = dlg.open ? "dialogForm" : "editForm") {
  const el = $("#" + id);
  if (!el) return;
  el.onsubmit = async (e) => {
    e.preventDefault();
    const f = new FormData(e.target),
      v = Object.fromEntries(f),
      errEl = el.querySelector(".error"),
      submit = el.querySelector('button[type="submit"], button:not([type])');
    if (errEl) errEl.textContent = "";
    try {
      for (const req of e.target.querySelectorAll("[required]"))
        if (!String(req.value || "").trim())
          throw Error("Complete all required fields.");
      if (submit) submit.disabled = true;
      await fn(v, f, el);
    } catch (err) {
      if (errEl) errEl.textContent = errText(err);
      else toast(errText(err));
    } finally {
      if (submit) submit.disabled = false;
    }
  };
}
function store(k, v) {
  try {
    localStorage.setItem("lieshees-" + k, v);
  } catch {}
}
function read(k) {
  try {
    return localStorage.getItem("lieshees-" + k);
  } catch {
    return null;
  }
}
let toastTimer;
function toast(s) {
  clearTimeout(toastTimer);
  $("#toast").innerText = s;
  toastTimer = setTimeout(() => ($("#toast").innerText = ""), 2800);
}
const pages = [
  "Overview",
  "Domains",
  "Traffic",
  "Security events",
  "Incidents",
  "Policies",
  "Rate limiting",
  "Dungeon challenge",
  "Decoy environments",
  "System health",
  "Storage and retention",
  "Security and keys",
  "Audit logs",
  "Settings",
  "Documentation",
  "Help",
];
const glyphs =
  "layout-dashboard globe activity shield-alert layers shield-check gauge castle boxes heart-pulse database key-round scroll-text settings book-open circle-help".split(
    " ",
  );
const modes = ["Active protection", "Monitor only", "Temporarily paused"],
  statuses = ["New", "Investigating", "Resolved", "False positive"],
  risks = ["High", "Medium", "Low"],
  ranges = ["Last hour", "Last 24 hours", "Last 7 days", "Last 30 days"],
  all = "All domains";
let pg = +read("page") || 0,
  scope = all,
  range = ranges[1],
  filters = {},
  limit = 10,
  hidden = read("notice") === "1",
  instance = "Main gateway",
  version = 12;
const SIM_PAGES = [2, 6, 7, 8, 10, 11, 13, 14, 15];
const LIVE_PAGES = [0, 1, 3, 4, 5, 9, 12];
const LIVE_SCOPE_PAGES = [0, 1, 3, 4, 5];
const AUTH_KEY = "lieshees-csrf",
  USER_KEY = "lieshees-user";
const authState = { user: null, csrf: null, expiresAt: null };
const listDefs = {
  domains: { path: "/api/v1/domains", query: "?limit=50" },
  policies: { path: "/api/v1/policies", query: "?limit=50" },
  events: { path: "/api/v1/events", query: "?limit=50" },
  incidents: { path: "/api/v1/incidents", query: "?limit=50" },
  audit: { path: "/api/v1/audit", query: "?limit=50" },
};
const pageDeps = {
  0: ["metrics", "ready", "domains", "incidents"],
  1: ["domains", "policies"],
  3: ["events", "domains"],
  4: ["incidents", "domains"],
  5: ["policies", "domains"],
  9: ["metrics", "ready"],
  12: ["audit"],
};
const mkList = () => ({
  items: [],
  next: null,
  loaded: false,
  loading: false,
  error: null,
  errorMore: null,
  loadingMore: false,
  promise: null,
});
const liveState = {
  domains: mkList(),
  policies: mkList(),
  events: mkList(),
  incidents: mkList(),
  audit: mkList(),
  metrics: { data: null, error: null, loading: false, loaded: false, promise: null },
  ready: { data: null, error: null, loading: false, loaded: false, promise: null },
  verifications: {},
};
function resetLiveState() {
  for (const k of ["domains", "policies", "events", "incidents", "audit"])
    Object.assign(liveState[k], mkList());
  Object.assign(liveState.metrics, { data: null, error: null, loading: false, loaded: false, promise: null });
  Object.assign(liveState.ready, { data: null, error: null, loading: false, loaded: false, promise: null });
  liveState.verifications = {};
}
function sessionGet(k) {
  try { return sessionStorage.getItem(k); } catch { return null; }
}
function sessionSet(k, v) {
  try { sessionStorage.setItem(k, v); } catch {}
}
function sessionClear() {
  try { sessionStorage.removeItem(AUTH_KEY); sessionStorage.removeItem(USER_KEY); } catch {}
}
function uuid() {
  try { if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID(); } catch {}
  return "req-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 12);
}
class ApiErr extends Error {
  constructor({ status, code, message, details, requestId, retryAfter }) {
    super(message || "Request failed");
    this.name = "ApiErr";
    this.status = status;
    this.code = code;
    this.details = details;
    this.requestId = requestId;
    this.retryAfter = retryAfter;
  }
}
async function api(method, path, opts = {}) {
  const { body, auth = true, allowStatus = [] } = opts;
  const headers = { "X-Request-Id": uuid() };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (auth && authState.csrf) headers["X-CSRF-Token"] = authState.csrf;
  let res;
  try {
    res = await fetch(path, {
      method,
      headers,
      credentials: "same-origin",
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new ApiErr({ status: 0, code: "network_error", message: "Cannot reach the Lieshees backend." });
  }
  const text = await res.text();
  let data = null;
  if (text) { try { data = JSON.parse(text); } catch {} }
  if (res.status === 401 && auth) handleUnauthorized();
  if (!res.ok && !allowStatus.includes(res.status)) {
    const e = data && data.error ? data.error : {};
    const ra = res.headers.get("Retry-After");
    const retryAfter = ra != null && /^\d+$/.test(ra.trim()) ? parseInt(ra.trim(), 10) : null;
    throw new ApiErr({
      status: res.status,
      code: e.code || "http_" + res.status,
      message: e.message || res.statusText || "Request failed",
      details: e.details,
      requestId: e.request_id || res.headers.get("x-request-id") || "",
      retryAfter,
    });
  }
  return data;
}
function errText(err) {
  if (!err) return "Unknown error";
  const code = err.code ? ` (${err.code}${err.requestId ? " · request " + err.requestId : ""})` : "";
  return (err.message || String(err)) + code;
}
function handleUnauthorized(msg = "Your session has ended. Sign in again to continue.") {
  sessionClear();
  authState.user = null;
  authState.csrf = null;
  resetLiveState();
  showAuthScreen(msg, "info");
}
function displayName() {
  return authState.user?.username || "Not signed in";
}
function roleLabel() {
  const r = authState.user?.role || "";
  return r ? r.charAt(0).toUpperCase() + r.slice(1) : "Operator";
}
function initials(name) {
  const parts = String(name || "?").replace(/[^\w.-]+/g, " ").trim().split(/\s+/).filter(Boolean);
  if (!parts.length) return "?";
  return (parts.length === 1 ? parts[0].slice(0, 2) : parts[0][0] + parts[1][0]).toUpperCase();
}
function fmtTime(v) {
  if (!v) return "—";
  const d = new Date(v);
  if (Number.isNaN(d.getTime())) return String(v);
  return d.toISOString().slice(0, 16).replace("T", " ") + " UTC";
}
function fmtList(v) {
  if (v == null || v === "") return "—";
  if (Array.isArray(v)) return v.length ? v.join(", ") : "—";
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}
function prettyJson(v) {
  if (v == null) return "—";
  try { return JSON.stringify(v, null, 2); } catch { return String(v); }
}
const arg = (v) => esc(JSON.stringify(String(v)));
function loadingBox(text) {
  return `<div class="state-box" role="status" aria-live="polite"><span class="spinner" aria-hidden="true"></span><span>${esc(text)}</span></div>`;
}
function errorBox(err, retryKey, text = "Could not load data") {
  return `<div class="state-box error-state" role="alert">${icon("circle-alert")}<div><strong>${esc(text)}</strong><p>${esc(errText(err))}</p>${retryKey ? button("Retry", `retryLive(${arg(retryKey)})`, "refresh-cw", "btn mt-3") : ""}</div></div>`;
}
function emptyBox(text) {
  return `<div class="state-box empty-state">${icon("inbox")}<span>${esc(text)}</span></div>`;
}
function inlineError(err, retryKey) {
  return `<div class="state-box error-state compact" role="alert">${icon("circle-alert")}<span>${esc(errText(err))}</span>${retryKey ? button("Retry", `retryLive(${arg(retryKey)})`, "", "link") : ""}</div>`;
}
function loadList(key, force = false, quiet = false) {
  const s = liveState[key], def = listDefs[key];
  if (s.loading && s.promise) return s.promise;
  if (s.loaded && !force) return Promise.resolve();
  if (s.error && !force) return Promise.resolve();
  s.loading = true;
  s.error = null;
  const p = api("GET", def.path + def.query)
    .then((d) => {
      s.items = Array.isArray(d?.items) ? d.items : [];
      s.next = d?.next_cursor ?? null;
      s.loaded = true;
      s.error = null;
    })
    .catch((err) => { s.error = err; })
    .finally(() => {
      s.loading = false;
      s.promise = null;
      if (!quiet && authState.user) afterLive(key);
    });
  s.promise = p;
  return p;
}
function loadMetrics(force = false, quiet = false) {
  const s = liveState.metrics;
  if (s.loading && s.promise) return s.promise;
  if (s.loaded && !force) return Promise.resolve();
  if (s.error && !force) return Promise.resolve();
  s.loading = true;
  s.error = null;
  const p = api("GET", "/api/v1/metrics")
    .then((d) => { s.data = d; s.loaded = true; s.error = null; })
    .catch((err) => { s.error = err; })
    .finally(() => {
      s.loading = false;
      s.promise = null;
      if (!quiet && authState.user) afterLive("metrics");
    });
  s.promise = p;
  return p;
}
function loadReady(force = false, quiet = false) {
  const s = liveState.ready;
  if (s.loading && s.promise) return s.promise;
  if (s.loaded && !force) return Promise.resolve();
  if (s.error && !force) return Promise.resolve();
  s.loading = true;
  s.error = null;
  const p = api("GET", "/health/ready", { auth: false, allowStatus: [503] })
    .then((d) => { s.data = d; s.loaded = true; s.error = null; })
    .catch((err) => { s.error = err; })
    .finally(() => {
      s.loading = false;
      s.promise = null;
      if (!quiet && authState.user) afterLive("ready");
    });
  s.promise = p;
  return p;
}
function retryLive(key) {
  if (key === "metrics") { liveState.metrics.error = null; loadMetrics(true); return; }
  if (key === "ready") { liveState.ready.error = null; loadReady(true); return; }
  const s = liveState[key];
  if (!s) return;
  s.error = null;
  s.loaded = false;
  loadList(key, true);
}
function reloadLive(keys) {
  return Promise.all(
    keys.map((k) =>
      k === "metrics" ? loadMetrics(true, true) : k === "ready" ? loadReady(true, true) : loadList(k, true, true),
    ),
  );
}
function afterLive(key) {
  if (!authState.user) return;
  if (key === "ready" || (pageDeps[pg] || []).includes(key)) draw();
}
function ensureDeps() {
  (pageDeps[pg] || []).forEach((k) => {
    if (k === "metrics") loadMetrics();
    else if (k === "ready") loadReady();
    else loadList(k);
  });
}
function loadMoreLive(key) {
  const s = liveState[key], def = listDefs[key];
  if (!s || !s.next || s.loadingMore) return;
  s.loadingMore = true;
  s.errorMore = null;
  const cursor = encodeURIComponent(s.next);
  api("GET", def.path + def.query + "&cursor=" + cursor)
    .then((d) => {
      s.items = s.items.concat(Array.isArray(d?.items) ? d.items : []);
      s.next = d?.next_cursor ?? null;
      s.loadingMore = false;
      draw();
    })
    .catch((err) => {
      s.loadingMore = false;
      if (err.status !== 401) { s.errorMore = err; draw(); }
    });
}
const domains = [
  "atlas.example",
  "api.atlas.example",
  "shop.example",
  "docs.example",
].map((name, i) => ({
  name,
  mode: modes[+(i === 3)],
  verified: true,
  url: "https://origin-" + (i + 1) + ".example",
  policy:
    i === 1 ? "API baseline" : i === 3 ? "Observation" : "Standard protection",
  events: [634, 429, 158, 63][i],
  last: [1, 2, 4, 12][i] + " min ago",
  notes: "",
}));
const names = () => domains.map((d) => d.name);
const selected = (d) =>
  scope === all ||
  scope === d ||
  (LIVE_SCOPE_PAGES.includes(pg) && !names().includes(scope));
const domainPick = (v = scope) => pick("domain", "Domain", names(), v);
const actions = [
  "Allowed",
  "Observed",
  "Rate limited",
  "Challenged",
  "Blocked",
  "Routed to decoy",
];
const rules = [
  "Baseline",
  "Path review",
  "Request burst",
  "Verification",
  "Sign-in protection",
  "Isolated route",
];
const signals = [
  "Routine request",
  "Repeated access to sensitive paths",
  "High request frequency",
  "Challenge not completed",
  "Multiple failed login attempts",
  "Decoy endpoint interaction",
];
const titles = [
  "Repeated sign-in failures",
  "Unusual API request volume",
  "Incomplete verification",
  "Sensitive path activity",
  "Decoy interaction",
  "Repeated checkout requests",
];
const incidents = Array.from({ length: 18 }, (_, i) => ({
  id: i,
  title: titles[i % 6],
  domain: domains[[0, 1, 2, 3, 0, 2][i % 6]].name,
  status: statuses[[0, 1, 0, 2, 3, 2][i % 6]],
  risk: risks[[0, 1, 1, 2, 2, 1][i % 6]],
  age: [
    4, 16, 39, 73, 96, 135, 200, 290, 340, 460, 580, 780, 900, 1300, 2300, 6400,
    16800, 27000,
  ][i],
  notes: [],
}));
const events = Array.from({ length: 54 }, (_, i) => {
  const inc = incidents[i % 18],
    k = [4, 2, 3, 1, 5, 2][i % 6];
  return {
    id: "EV-" + (8240 - i),
    inc: inc.id,
    domain: inc.domain,
    age: inc.age + Math.floor(i / 18),
    risk: inc.risk,
    action: actions[k],
    rule: rules[k],
    signal: signals[k],
    k,
  };
});
const traffic = events
  .flatMap((e, i) => [
    e,
    {
      ...e,
      id: "RQ-" + (9875 - i),
      k: 0,
      action: actions[0],
      rule: rules[0],
      signal: signals[0],
      risk: "Low",
    },
  ])
  .map((e, i) => ({
    ...e,
    path: ["/", "/account", "/api/items", "/checkout", "/login", "/directory"][
      e.k
    ],
    method: [3, 4].includes(e.k) ? "POST" : "GET",
    ip: "192.0.2." + (11 + (i % 180)),
    code: [200, 200, 429, 403, 403, 200][e.k],
    score: [8, 42, 64, 67, 88, 73][e.k],
  }));
const age = (n) =>
  n < 60
    ? n + "m ago"
    : n < 1440
      ? Math.floor(n / 60) + "h ago"
      : Math.floor(n / 1440) + "d ago";
const stamp = (n) =>
  new Date(Date.UTC(2026, 11, 25, 12, -n))
    .toISOString()
    .slice(0, 16)
    .replace("T", " ") + " UTC";
function done(action, target = pages[pg]) {
  dlg.close();
  draw();
  toast("Simulation · " + action + (target ? " · " + target : ""));
}
const logo = `<svg viewBox="0 0 36 36" aria-hidden="true"><path fill="#176947" d="M2 4h7v5h5V3h8v6h5V4h7v16q0 8-16 15Q2 28 2 20Z"/><path fill="#d0f19b" d="M12 27V17h3v-3h6v3h3v10h-4v-6h-4v6Z"/></svg>`;
function updateLoginMethodUI() {
  const method = $("#loginMethod")?.value === "recovery" ? "recovery" : "totp";
  const code = $("#loginCode"), label = $("#loginCodeLabel"), hint = $("#loginHint");
  if (!code || !label) return;
  const textNode = label.firstChild;
  if (textNode && textNode.nodeType === 3) {
    textNode.nodeValue = method === "totp" ? "Verification code (6 digits)" : "Recovery code";
  }
  if (method === "totp") {
    code.setAttribute("inputmode", "numeric");
    code.setAttribute("maxlength", "6");
    code.setAttribute("placeholder", "123456");
    code.setAttribute("autocomplete", "one-time-code");
    if (hint)
      hint.textContent =
        "Enter the 6-digit code from your authenticator app. Codes rotate every 30 seconds. Choose Recovery code above if you lost your authenticator.";
  } else {
    code.setAttribute("inputmode", "text");
    code.setAttribute("maxlength", "128");
    code.setAttribute("placeholder", "Recovery code");
    code.setAttribute("autocomplete", "off");
    if (hint)
      hint.textContent =
        "Enter one unused recovery code from your saved list. Each recovery code works once. Choose Authenticator code above to use a 6-digit TOTP code instead.";
  }
  code.value = "";
}
function showAuthScreen(message = "", kind = "info") {
  try { dlg.close(); } catch {}
  const aside = $("aside"), shell = $("#shell"), gate = $("#authGate"), bootEl = $("#boot");
  if (aside) aside.hidden = true;
  if (shell) shell.hidden = true;
  if (bootEl) bootEl.hidden = true;
  if (gate) gate.hidden = false;
  const st = $("#authStatus"), err = $("#loginError");
  if (st) {
    st.textContent = message || "";
    st.className = "auth-status" + (message ? " " + kind : "");
    st.hidden = !message;
  }
  if (err) err.textContent = "";
  const form = $("#loginForm");
  if (form) {
    form.querySelectorAll("input,select,button").forEach((el) => (el.disabled = false));
  }
  const user = $("#loginUser");
  if (user) setTimeout(() => user.focus({ preventScroll: true }), 0);
}
function enterApp() {
  const gate = $("#authGate"), bootEl = $("#boot"), aside = $("aside"), shell = $("#shell");
  if (gate) gate.hidden = true;
  if (bootEl) bootEl.hidden = true;
  if (aside) aside.hidden = false;
  if (shell) shell.hidden = false;
  if (!pages[pg] || pg < 0 || pg >= pages.length) pg = 0;
  loadReady();
  draw();
}
async function loginSubmit(e) {
  e.preventDefault();
  const formEl = $("#loginForm"), errEl = $("#loginError"), data = $("#authStatus");
  const user = $("#loginUser").value.trim(), pass = $("#loginPass").value;
  const method = $("#loginMethod").value === "recovery" ? "recovery" : "totp";
  const code = $("#loginCode").value.trim();
  const submit = formEl.querySelector('button[type="submit"]');
  if (errEl) errEl.textContent = "";
  if (data && !data.textContent) data.hidden = true;
  if (!user || !pass) {
    if (errEl) errEl.textContent = "Enter your username and password.";
    return;
  }
  if (method === "totp" && !/^\d{6}$/.test(code)) {
    if (errEl) errEl.textContent = "Enter the 6-digit code from your authenticator app.";
    return;
  }
  if (method === "recovery" && !code) {
    if (errEl) errEl.textContent = "Enter a recovery code.";
    return;
  }
  const body = { username: user, password: pass };
  if (method === "totp") body.totp_code = code;
  else body.recovery_code = code;
  if (submit) {
    submit.disabled = true;
    submit.textContent = "Signing in…";
  }
  try {
    const d = await api("POST", "/api/v1/auth/login", { body, auth: false });
    sessionSet(AUTH_KEY, d.csrf_token);
    sessionSet(USER_KEY, JSON.stringify(d.user));
    authState.user = d.user;
    authState.csrf = d.csrf_token;
    authState.expiresAt = d.expires_at;
    formEl.reset();
    updateLoginMethodUI();
    enterApp();
    toast("Signed in as " + displayName());
  } catch (err) {
    let msg;
    if (err.status === 401) msg = "Invalid username, password, or verification code.";
    else if (err.status === 429) {
      msg = err.retryAfter
        ? `Too many failed sign-in attempts. Try again in ${err.retryAfter} seconds.`
        : (err.message || "Too many failed sign-in attempts. Try again later.");
    } else if (err.status === 0) {
      msg = "Backend unavailable — cannot reach the Lieshees API on this origin.";
    } else msg = errText(err);
    if (errEl) errEl.textContent = msg;
  } finally {
    if (submit) {
      submit.disabled = false;
      submit.textContent = "Sign in";
    }
  }
}
async function logout() {
  try {
    await api("POST", "/api/v1/auth/logout");
  } catch (err) {
    if (err.status !== 401 && err.status !== 403)
      toast("Sign-out request failed · " + errText(err));
  }
  sessionClear();
  authState.user = null;
  authState.csrf = null;
  authState.expiresAt = null;
  resetLiveState();
  try { dlg.close(); } catch {}
  showAuthScreen("You have been signed out.", "info");
}
const liveNames = () => (liveState.domains.items || []).map((d) => d.hostname);
function liveDomains() {
  return liveState.domains.loaded ? liveState.domains.items : [];
}
function livePolicies() {
  return liveState.policies.loaded ? liveState.policies.items : [];
}
function navIncidentCount() {
  if (!liveState.incidents.loaded) return 0;
  return liveState.incidents.items.filter((x) => /^(new|open)$/i.test(String(x.status || ""))).length;
}
function backendStatusLabel() {
  const s = liveState.ready;
  if (s.error) return { text: "Backend unreachable", bad: true };
  if (s.loaded) {
    if (s.data?.status === "ready") return { text: "Backend ready", bad: false };
    return { text: "Backend not ready", bad: true };
  }
  return { text: "Live backend", bad: false };
}
function nav() {
  const incCount = navIncidentCount(), bs = backendStatusLabel();
  return `<div class="brand">${logo}Lieshees</div><button class="instance" onclick="instances()">${icon("server")}<span>${esc(instance)}<small>Self-hosted</small></span>${icon("chevrons-up-down")}</button><nav aria-label="Main">${pages.map((p, i) => (({ 0: "Main", 5: "Protection", 9: "System", 14: "Resources" })[i] ? "<small>" + { 0: "Main", 5: "Protection", 9: "System", 14: "Resources" }[i] + "</small>" : "") + `<button onclick="go(${i})" ${i === pg ? 'aria-current="page"' : ""}>${icon(glyphs[i])}${p}${i === 4 && incCount ? "<b>" + incCount + "</b>" : ""}</button>`).join("")}</nav><div class="foot"><button onclick="go(9)"><i class="led${bs.bad ? " bad" : ""}"></i>${esc(bs.text)}</button><button onclick="account()">${avatar()}<span>${esc(displayName())}<small>${esc(roleLabel())}</small></span>${icon("chevrons-up-down")}</button></div>`;
}
const avatar = () => `<span class="avatar">${esc(initials(displayName()))}</span>`;
function mobile() {
  modal("Navigation", nav(), true, "Signed in · " + displayName());
}
function instances() {
  modal(
    "Self-hosted instance",
    pairs([
      ["Instance", esc(instance)],
      ["Origin", mono(location.host)],
      ["Signed in as", esc(displayName()) + " · " + esc(roleLabel())],
      ["Domains loaded", liveState.domains.loaded ? liveState.domains.items.length : "—"],
      ["Connection", "Live backend (same origin)"],
    ]) + button("Instance settings", "go(13)", "settings"),
    false,
    "Live backend · Same origin",
  );
}
function account() {
  modal(
    "Account",
    pairs([
      ["Username", esc(displayName())],
      ["Role", esc(roleLabel())],
      ["Session expires", authState.expiresAt ? fmtTime(authState.expiresAt) : "—"],
      ["Authentication", "HttpOnly session cookie"],
    ]) +
      info("Signed in to the live Lieshees backend. Use Log out to end this browser session.") +
      button("Log out", "logout()", "lock", "btn primary mt-3") +
      button("Security and keys (prototype)", "go(11)", "key-round", "btn mt-3") +
      button("Preferences (prototype)", "go(13)", "settings", "btn mt-3"),
    true,
    "Live backend · Session",
  );
}
function search() {
  modal(
    "Search dashboard",
    '<input aria-label="Search" id="find" placeholder="Find a page, domain, event or incident"><div id="matches"></div>',
    false,
    "Live data plus navigation",
  );
  $("#find").oninput = () => {
    const q = $("#find").value.toLowerCase();
    const entries = [
      ...pages.map((p, i) => [p, "go(" + i + ")"]),
      ...(liveState.domains.items || []).map((d) => [
        d.hostname + " · Domain",
        `liveDomainDetail(${arg(d.id)})`,
      ]),
      ...(liveState.incidents.items || []).map((x) => [
        (x.summary || x.id) + " · Incident",
        `liveIncidentDetail(${arg(x.id)})`,
      ]),
      ...(liveState.events.items || []).map((e) => [
        e.id + " · Event",
        `liveEventDetail(${arg(e.id)})`,
      ]),
      ...(liveState.audit.items || []).map((a) => [
        a.action + " · Audit",
        `liveAuditDetail(${arg(a.id)})`,
      ]),
    ];
    $("#matches").innerHTML =
      entries
        .filter(([s]) => s.toLowerCase().includes(q))
        .slice(0, 18)
        .map(([s, f]) => button(esc(s), f, "arrow-up-right", "result"))
        .join("") || info("No matches");
  };
  $("#find").oninput();
}
function alerts() {
  modal(
    "Notifications",
    button("Open incidents", "go(4)", "layers", "result") +
      button("Manage domains", "go(1)", "globe", "result") +
      button("Review backup settings (prototype)", "go(10)", "database", "result"),
    true,
    "Live data plus prototype pages",
  );
}
function go(i) {
  try { dlg.close(); } catch {}
  pg = i;
  store("page", i);
  filters = {};
  limit = 10;
  draw();
  window.scrollTo(0, 0);
  $("main").focus({ preventScroll: true });
}
function changeDomain(s) {
  scope = s;
  filters = {};
  limit = 10;
  draw();
}
function draw() {
  if (!authState.user) return;
  document.title = pages[pg] + " · Lieshees";
  const scrollTop = $("aside nav")?.scrollTop || 0;
  $("aside").innerHTML = nav();
  $("aside nav").scrollTop = scrollTop;
  const usesLiveScope = LIVE_SCOPE_PAGES.includes(pg);
  const scopeOpts = usesLiveScope ? [all, ...liveNames()] : [all, ...names()];
  if (!scopeOpts.includes(scope)) scope = all;
  const isLive = LIVE_PAGES.includes(pg);
  $("header").innerHTML =
    `<div class="mobile">${single("menu", "mobile()", "Navigation")}</div><div class="crumb">Gateway ${icon("chevron-right")}<strong>${pages[pg]}</strong></div><span class="sample ${isLive ? "live" : "sim"}">${isLive ? "Live backend" : "Simulation"}</span><div class="ml-auto flex gap-2 items-center">${single("search", "search()", "Search (Ctrl K)")}${pg <= 8 ? `<select aria-label="Domain scope" onchange="changeDomain(this.value)">${options(scopeOpts, scope)}</select>` : ""}${single("bell", "alerts()", "Notifications")}<button class="avatarBtn" aria-label="Account: ${esc(displayName())}" onclick="account()">${avatar()}</button></div>`;
  const sub = [
    "Protected domains and recent activity across your gateway.",
    "Manage origins, verification and protection modes.",
    "Explore sample requests and gateway decisions.",
    "Investigate signals that triggered a rule.",
    "Review related events and document your findings.",
    "Manage domain rules and review version changes.",
    "Shared IP addresses and legitimate integrations can be affected by overly strict rules.",
    "Offer a short, optional puzzle when a request needs additional review.",
    "Observe selected interactions in isolated environments with synthetic content.",
    "Request processing, monitoring and resource usage.",
    "Manage event history and backup preferences.",
    "Review identity, secret storage and transport controls.",
    "Administrative activity on this instance.",
    "Preferences for this self-hosted instance.",
    "A quick guide to operating the gateway.",
    "Guidance for exploring the dashboard.",
  ];
  const action = [0, 2].includes(pg)
    ? `<label class="range">${icon("calendar-days")}<select aria-label="Time range" onchange="range=this.value;limit=10;draw()">${options(ranges, range)}</select></label>`
    : {
        1: button("Add domain", "domainForm()", "plus", "btn primary"),
        5: button("Create policy draft", "policyForm()", "plus", "btn primary"),
        6: button("Create rule", "rateForm()", "plus", "btn primary"),
      }[pg] || "";
  const sim = !isLive;
  $("main").innerHTML =
    `<div class="pagehead"><div><h1>${pages[pg]}</h1><p>${sub[pg]}</p></div>${action}</div>` +
    (sim ? `<div class="sim-banner" role="note">${icon("circle-alert")}<span>Local prototype simulation · this page is not backed by the live backend API yet.</span></div>` : "") +
    `<div id="view"></div><footer>Live backend API: Domains, Policies, Security events, Incidents, Audit logs and Health. Local prototype simulation: Traffic chart, Rate limiting, Dungeon challenge, Decoy environments, Storage, Security and keys, Settings, Documentation and Help.</footer>`;
  [
    overview,
    domainPage,
    trafficPage,
    eventsPage,
    incidentPage,
    policyPage,
    ratePage,
    dungeon,
    decoys,
    health,
    storage,
    security,
    audit,
    settings,
    docs,
    help,
  ][pg]();
}
const view = (h) => ($("#view").innerHTML = h);
const period = () => [60, 1440, 10080, 43200][ranges.indexOf(range)];
const inScope = (x) => selected(x.domain) && x.age <= period();
const factor = () =>
  [0.047, 1, 7.23, 29.6][ranges.indexOf(range)] *
  domains.reduce(
    (s, d, i) => s + (selected(d.name) ? [0.48, 0.28, 0.18, 0.06][i] || 0 : 0),
    0,
  );
function metrics(list) {
  return (
    '<div class="stats">' +
    list
      .map(([n, v, i]) => `<div><span>${icon(i)}${n}</span><b>${v}</b></div>`)
      .join("") +
    "</div>"
  );
}
// Sample volumes by domain. Distribute each total across chart intervals.
function volumes() {
  const factorTime = [0.047, 1, 7.23, 29.6][ranges.indexOf(range)];
  const sum = (values) =>
    domains.reduce(
      (v, d, i) =>
        v + (selected(d.name) ? Math.round((values[i] || 0) * factorTime) : 0),
      0,
    );
  const requests = sum([599352, 349622, 224757, 74919]),
    review = sum(domains.map((d) => d.events)),
    blocked = sum([240, 90, 46, 0]);
  return [requests - review - blocked, review, blocked, sum([541, 301, 0, 0])];
}
let samples = [];
function chart() {
  const vals = [
    22, 24, 20, 18, 21, 19, 19, 24, 28, 25, 34, 32, 41, 46, 38, 35, 45, 56, 52,
    48, 57, 54, 65, 82, 70, 59, 62, 53, 45, 50, 43, 37, 39, 43, 56, 51, 60, 66,
    61, 55, 49, 53, 46, 50, 42, 36, 40, 34,
  ];
  const mult = factor(),
    shift = ranges.indexOf(range) * 3 + Math.max(0, names().indexOf(scope)) * 4;
  let sets = [0, 1, 2].map((k) =>
    vals.map((_, i) => {
      let v = vals[(i + shift) % 48];
      return mult
        ? k === 0
          ? v
          : k === 1
            ? Math.max(4, v * 0.16 + Math.sin(i) * 2)
            : v * 0.045
        : 0;
    }),
  );
  const totals = volumes();
  samples = sets.map((a, j) => {
    let accumulated = 0,
      previous = 0;
    const sum = a.reduce((n, v) => n + v, 0) || 1;
    return a.map((v) => {
      accumulated += v;
      const running = Math.round((accumulated * totals[j]) / sum),
        value = running - previous;
      previous = running;
      return value;
    });
  });
  const left = Math.max(
    1000,
    Math.ceil(Math.max(...samples[0]) / 4000 / 0.86) * 4000,
  );
  const right = Math.max(
    4,
    Math.ceil(Math.max(...samples[1], ...samples[2]) / 2) * 4,
  );
  sets = samples.map((a, j) => a.map((v) => (v * 100) / (j ? right : left)));
  const labels = [
    ["11:00", "11:10", "11:20", "11:30", "11:40", "11:50", "12:00"],
    ["12:00", "16:00", "20:00", "00:00", "04:00", "08:00", "12:00"],
    ["Dec 19", "20", "21", "22", "23", "24", "25"],
    ["Nov 25", "30", "Dec 5", "10", "15", "20", "25"],
  ][ranges.indexOf(range)];
  const colors = ["#16825b", "#ce8a28", "#bd5150"],
    scale = left / 100000;
  const paths = sets.map((a) =>
    a
      .map((v, i) => (i ? "L" : "M") + (i * 800) / 47 + " " + (100 - v))
      .join(" "),
  );
  return box(
    "Traffic overview",
    `<p class="sample-note">Sample chart · illustrative fixed snapshot, not live traffic.</p><div class="legend">${["Normal", "Needs review", "Blocked"].map((n, i) => `<span><i style="background:${colors[i]}"></i>${n}</span>`).join("")}</div><small class="units">Left axis · Normal &nbsp; / &nbsp; Right axis · Review and blocked</small><div class="plot" tabindex="0" role="img" aria-label="Sample request volume. Use left or right arrow for values." onkeydown="chartKey(event)" onpointermove="inspectChart(event)" onpointerleave="hideTip()" onblur="hideTip()">
${[100, 75, 50, 25, 0].map((v) => `<div class="gridline" style="bottom:${v}%"><small>${v ? +(v * scale).toFixed(2) + "k" : 0}</small><small class="rhs">${count((v * right) / 100)}</small></div>`).join("")}
<svg viewBox="0 0 800 100" preserveAspectRatio="none"><defs><linearGradient id="area" x2="0" y2="1"><stop stop-color="#79cca1" stop-opacity=".45"/><stop offset="1" stop-color="#79cca1" stop-opacity=".04"/></linearGradient></defs><path d="${paths[0]} L800 100H0Z" fill="url(#area)"/>${paths.map((p, i) => `<path d="${p}" fill="none" stroke="${colors[i]}" stroke-width="${i ? 1.7 : 2.3}" stroke-linejoin="round" vector-effect="non-scaling-stroke"/>`).join("")}</svg>
<div class="axis">${labels.map((s) => "<small>" + s + "</small>").join("")}</div><div id="tip" role="status" hidden></div></div>`,
    pg === 0
      ? button("View traffic", "go(2)", "arrow-up-right", "link")
      : info(range),
    "chart",
  );
}
let cursor = 0;
function hideTip() {
  $("#tip").hidden = true;
}
function chartKey(e) {
  if (!["ArrowRight", "ArrowLeft"].includes(e.key)) return;
  e.preventDefault();
  cursor = Math.max(
    0,
    Math.min(47, cursor + (e.key === "ArrowRight" ? 1 : -1)),
  );
  inspectChart();
}
function inspectChart(e) {
  let r = $(".plot").getBoundingClientRect();
  if (e)
    cursor = Math.max(
      0,
      Math.min(47, Math.round(((e.clientX - r.left) / r.width) * 47)),
    );
  const t = $("#tip");
  t.hidden = false;
  t.style.left =
    Math.max(0, Math.min(r.width - 165, (cursor / 47) * r.width)) + "px";
  t.innerHTML =
    stamp(Math.round(period() * (1 - cursor / 47))) +
    samples
      .map(
        (series, j) =>
          "<br>" +
          ["Normal", "Review", "Blocked"][j] +
          " · " +
          count(series[cursor]),
      )
      .join("");
}
function keep() {
  let trees = "";
  for (let i = 0; i < 23; i++) {
    const x = i * 8,
      h = 6 + (i % 4) * 3,
      y = 34 - Math.round(4 * Math.cos(i / 3));
    trees += `<path fill="${i % 2 ? "#6b945c" : "#477a54"}" d="M${x} ${y}v-4h-3v-3h1v-4h1v-${h / 3}h2v${h / 3}h1v4h1v3h-2v4Z"/>`;
  }
  return `<svg class="art" viewBox="0 0 180 36" preserveAspectRatio="none" shape-rendering="crispEdges" aria-hidden="true"><circle cx="129" cy="15" r="10" fill="#e6f2ac"/><path fill="#dfebd6" d="M0 18h15v-3h15v4h14v4h14v-5h8v-4h8v4h20v6h20v-4h20v-4h16v-3h11v4h19v19H0Z"/><path fill="#aaca87" d="M0 19h12v4h16v4h9v2h85v-5h16v-3h18v-3h24v18H0Z"/>${trees}<path fill="#244f3a" d="M0 27h25v4h22v-3h19v-3h9V11h3v3h3v-3h3v8h3V7h3v3h3V7h2v12h3v-8h3v3h3v-3h3v14h12v3h11v3h25v-4h25v9H0Z"/><path fill="#c9ed8a" d="M87 30V22h2v-2h4v2h2v8h5v3h7v3H85v-3h5v-3ZM79 18h2v4h-2zM101 18h2v4h-2z"/><path fill="#176947" d="M90 8V0h9v3h-8v5Z"/></svg>`;
}
function domainHost(id) {
  if (!id) return "—";
  const d = liveDomains().find((x) => x.id === id);
  return d ? d.hostname : id;
}
function policyForDomain(domainId) {
  return livePolicies().find((p) => p.domain_id === domainId && p.state === "published") || null;
}
function hostForScope() {
  return scope === all ? all : scope;
}
function liveDomainStatus(d) {
  const s = String(d.status || "pending");
  return s.charAt(0).toUpperCase() + s.slice(1);
}
function liveVerificationLabel(d) {
  const s = String(d.verification_state || (d.status === "active" ? "verified" : "pending"));
  return s.charAt(0).toUpperCase() + s.slice(1);
}
function verifyDomainInline(id) {
  return `verifyDomain(${arg(id)})`;
}
function editDomainInline(id) {
  return `domainForm(${arg(id)})`;
}
function liveDomainDetailInline(id) {
  return `liveDomainDetail(${arg(id)})`;
}
function liveIncidentDetailInline(id) {
  return `liveIncidentDetail(${arg(id)})`;
}
function liveEventDetailInline(id) {
  return `liveEventDetail(${arg(id)})`;
}
function liveAuditDetailInline(id) {
  return `liveAuditDetail(${arg(id)})`;
}
function viewDomainEvents(hostname) {
  scope = hostname;
  go(3);
}
function policyCell(domainId) {
  const p = policyForDomain(domainId);
  return p ? mono("v" + p.version) : '<span class="muted">No published policy</span>';
}
function liveDomainRows(ds, short = false) {
  return ds.map((d) => {
    const needsVerify = d.status !== "active" && d.verification_state !== "verified";
    const actions = `<div class="row-actions">${button("Details", liveDomainDetailInline(d.id), "eye", "link")}${button("Edit", editDomainInline(d.id), "pencil", "link")}${needsVerify ? button("Verify", verifyDomainInline(d.id), "check", "link") : ""}</div>`;
    if (short)
      return [
        mono(d.hostname),
        tag(liveDomainStatus(d)),
        tag(liveVerificationLabel(d)),
        mono(d.upstream),
        policyCell(d.id),
        actions,
      ];
    return [
      mono(d.hostname),
      tag(liveDomainStatus(d)),
      tag(liveVerificationLabel(d)),
      mono(d.upstream),
      policyCell(d.id),
      button("Details", liveDomainDetailInline(d.id), "eye", "link"),
      `<div class="row-actions">${button("Edit", editDomainInline(d.id), "pencil", "link")}${needsVerify ? button("Verify", verifyDomainInline(d.id), "check", "link") : ""}${button("Events", `viewDomainEvents(${arg(d.hostname)})`, "activity", "link")}</div>`,
    ];
  });
}
function liveIncidentRows(xs, compact = false) {
  return xs.map((x) =>
    compact
      ? [
          `<strong>${esc(x.summary || x.id || "Incident")}</strong>`,
          mono(domainHost(x.domain_id)),
          tag(x.status || "—"),
          fmtTime(x.opened_at),
          button("Review", liveIncidentDetailInline(x.id), "arrow-up-right", "link"),
        ]
      : [
          `<strong>${esc(x.summary || x.id || "Incident")}</strong>`,
          mono(x.id || "—"),
          mono(domainHost(x.domain_id)),
          tag(x.status || "—"),
          fmtTime(x.opened_at),
          x.confidence == null ? "—" : esc(String(x.confidence)),
          button("Review", liveIncidentDetailInline(x.id), "arrow-up-right", "link"),
        ],
  );
}
function overview() {
  ensureDeps();
  const met = liveState.metrics,
    ready = liveState.ready,
    doms = liveState.domains,
    incs = liveState.incidents;
  let liveTop = "";
  if (!met.loaded && met.loading) liveTop += loadingBox("live metrics");
  else if (!met.loaded && met.error)
    liveTop += errorBox(met.error, "metrics", "Could not load live metrics");
  else if (met.data) {
    const m = met.data,
      d = m.domains || {},
      p = m.policies || {};
    liveTop += metrics([
      ["Active domains", count(d.active ?? 0) + " / " + count(d.total ?? 0), "globe"],
      ["Policies published", count(p.published ?? 0) + " / " + count(p.total ?? 0), "shield-check"],
      ["Security events", count(m.events ?? 0), "shield-alert"],
      ["Incidents", count(m.incidents ?? 0), "layers"],
      ["Audit records", count(m.audit_logs ?? 0), "scroll-text"],
      ["Snapshot version", count(m.snapshot_version ?? 0), "database"],
    ]);
  }
  let statusHtml;
  if (!ready.loaded && ready.loading) statusHtml = loadingBox("backend readiness");
  else if (!ready.loaded && ready.error)
    statusHtml = errorBox(ready.error, "ready", "Could not reach /health/ready");
  else if (ready.data) {
    const r = ready.data,
      c = r.checks || {};
    statusHtml = pairs([
      ["Backend", tag(r.status === "ready" ? "Ready" : "Not ready")],
      ["Database", c.db ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Snapshot writer", c.snapshot_writer ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Snapshot version", met.data ? mono(String(met.data.snapshot_version ?? "—")) : "—"],
      ["Last snapshot", fmtTime(r.last_snapshot_at || met.data?.last_snapshot_at)],
      ...(r.snapshot_error ? [["Snapshot error", esc(r.snapshot_error)]] : []),
    ]);
  } else statusHtml = info("Readiness has not been checked yet.");
  const status = box("Live system status", statusHtml, single("arrow-up-right", "go(9)", "System health"), "status");
  const scopedDomains = doms.loaded
    ? doms.items.filter((d) => scope === all || d.hostname === scope)
    : [];
  const pendingDomains = scopedDomains.filter(
    (d) => d.status === "pending" || d.verification_state !== "verified",
  );
  let incidentsHtml;
  if (!incs.loaded && incs.loading) incidentsHtml = loadingBox("recent incidents");
  else if (!incs.loaded && incs.error) incidentsHtml = errorBox(incs.error, "incidents", "Could not load incidents");
  else if (incs.loaded) {
    const scoped = incs.items.filter((x) => scope === all || domainHost(x.domain_id) === scope);
    incidentsHtml = scoped.length
      ? table(
          ["Incident", "Domain", "Status", "Opened", "Action"],
          liveIncidentRows(scoped.slice(0, 4), true).map((cells) => [cells]),
        )
      : emptyBox("No incidents have been recorded yet.");
  } else incidentsHtml = loadingBox("recent incidents");
  let domainsHtml;
  if (!doms.loaded && doms.loading) domainsHtml = loadingBox("protected domains");
  else if (!doms.loaded && doms.error) domainsHtml = errorBox(doms.error, "domains", "Could not load domains");
  else if (doms.loaded) {
    domainsHtml = scopedDomains.length
      ? table(
          ["Domain", "Status", "Verification", "Upstream", "Policy", "Actions"],
          liveDomainRows(scopedDomains, true).map((cells) => [cells]),
          "No domains match this scope.",
        )
      : emptyBox(
          doms.items.length
            ? "No domains match the selected scope."
            : "No domains yet. Add and verify a domain to start.",
        );
  } else domainsHtml = loadingBox("protected domains");
  view(
    liveTop +
      `<div class="overview">${chart()}${status}</div>` +
      (!hidden && pendingDomains.length
        ? `<div class="attention">${icon("triangle-alert")}<span>${pendingDomains.length} domain${pendingDomains.length > 1 ? "s are" : " is"} pending DNS verification.</span>${button("Review", "go(1)", "", "link")}${single("x", "hidden=true;store('notice','1');draw()", "Dismiss notice")}</div>`
        : "") +
      box(
        "Recent incidents",
        incidentsHtml,
        button("All incidents", "go(4)", "arrow-up-right", "link"),
      ) +
      box(
        "Protected domains",
        domainsHtml,
        button("Manage domains", "go(1)", "arrow-up-right", "link"),
      ),
  );
}
function filtered(rows) {
  return rows.filter((x) =>
    Object.entries(filters).every(
      ([k, v]) =>
        !v ||
        (k === "q"
          ? [
              ...Object.values(x).map((val) =>
                typeof val === "string" ? val : JSON.stringify(val ?? ""),
              ),
              x.domain_id ? domainHost(x.domain_id) : "",
            ]
              .join(" ")
              .toLowerCase()
              .includes(v.toLowerCase())
          : x[k] === v),
    ),
  );
}
function filterBy(k, v) {
  filters[k] = v;
  limit = 10;
  updateList();
}
let refreshList;
function updateList() {
  refreshList();
}
function list(title, items, cols, render, prefix = "") {
  view(
    prefix +
      box(
        title,
        `<div class="filters"><input type="search" aria-label="Search records" placeholder="Search…" value="${esc(filters.q || "")}" oninput="filterBy('q',this.value)">${Object.entries(
          cols,
        )
          .map(
            ([k, [l, a]]) =>
              `<select aria-label="${l}" onchange="filterBy('${k}',this.value)"><option value="">All ${l}</option>${options(a, filters[k])}</select>`,
          )
          .join(
            "",
          )}${button("Reset", "filters={};limit=10;draw()", "", "link")}</div><div id="results"></div>`,
      ),
  );
  refreshList = () => {
    let rows = filtered(items);
    $("#results").innerHTML =
      render(rows.slice(0, limit)) +
      row(
        info(Math.min(limit, rows.length) + " of " + rows.length + " records"),
        rows.length > limit
          ? button("Load more", "limit+=10;updateList()")
          : "",
      );
    for (let el of document.querySelectorAll(".filters select"))
      el.value = filters[el.getAttribute("onchange").split("'")[1]] || "";
  };
  refreshList();
}
function verificationInfoHtml(v) {
  if (!v) return info("No verification token is available in this view.");
  return (
    pairs([
      ["Record type", "TXT"],
      ["TXT name", mono(v.name)],
      ["TXT value", `<span class="verify-value">${mono(v.value || "(shown once at creation)")}</span>`],
      ["Expires at", fmtTime(v.expires_at)],
    ]) +
    notice(
      "Create this DNS TXT record at your DNS provider, wait for it to propagate, then choose Verify. The token value is returned only once when the domain is created and expires at the time shown.",
    )
  );
}
function showVerificationModal(domain) {
  modal(
    "Domain created · verify DNS",
    info(`Add this TXT record for ${esc(domain.hostname)}, then verify the domain.`) +
      verificationInfoHtml(domain.verification) +
      button("Verify now", verifyDomainInline(domain.id), "check", "btn primary mt-3") +
      button("Close", "dlg.close()", "", "btn mt-3"),
    true,
    "Live backend · Verification instructions",
  );
}
async function verifyDomain(id) {
  try {
    await api("POST", "/api/v1/domains/" + encodeURIComponent(id) + "/verify");
    toast("Domain verified");
    await reloadLive(["domains", "policies", "metrics"]);
    draw();
    modal(
      "Domain verified",
      info("The DNS TXT record matched. You can now create a policy draft for this domain.") +
        button("View domains", "dlg.close();go(1)", "globe", "btn primary mt-3"),
      true,
      "Live backend · Verification",
    );
  } catch (err) {
    if (err.status === 401) return;
    if (err.status === 404 || err.status === 409)
      reloadLive(["domains", "policies", "metrics"]).then(draw);
    modal(
      "Verification failed",
      notice(esc(errText(err))) +
        info(
          "Check that the TXT record is published at the exact name and value, that it has not expired, and that DNS has propagated. DNS changes can take a few minutes.",
        ) +
        button("Close", "dlg.close()", "", "btn mt-3"),
      true,
      "Live backend · Verification",
    );
  }
}
function domainPage() {
  ensureDeps();
  loadList("policies");
  const s = liveState.domains;
  let bodyHtml;
  if (!s.loaded && s.loading) bodyHtml = box("Connected domains", loadingBox("domains"));
  else if (!s.loaded && s.error)
    bodyHtml = box("Connected domains", errorBox(s.error, "domains", "Could not load domains"));
  else {
    const rows = (s.items || []).filter((d) => scope === all || d.hostname === scope);
    const filterDefs = {
      status: ["Status", [...new Set(s.items.map((d) => d.status).filter(Boolean))]],
      verification_state: [
        "Verification",
        [...new Set(s.items.map((d) => d.verification_state).filter(Boolean))],
      ],
    };
    view(
      box(
        "Connected domains",
        (s.error && s.items.length ? inlineError(s.error, "domains") : "") +
          `<div class="filters"><input type="search" aria-label="Search domains" placeholder="Search…" value="${esc(filters.q || "")}" oninput="filterBy('q',this.value)">${Object.entries(
            filterDefs,
          )
            .map(
              ([k, [label, vals]]) =>
                `<select aria-label="${label}" onchange="filterBy('${k}',this.value)"><option value="">All ${label}</option>${vals.map((v) => `<option value="${esc(v)}">${esc(v)}</option>`).join("")}</select>`,
            )
            .join("")}${button("Reset", "filters={};limit=10;draw()", "", "link")}</div><div id="results" aria-live="polite"></div>`,
      ),
    );
    const renderResults = () => {
      const list = filtered(rows);
      const shown = s.items.length ? Math.min(limit, list.length) : 0;
      $("#results").innerHTML =
        (list.length
          ? table(
              [
                "Domain",
                "Status",
                "Verification",
                "Upstream",
                "Policy",
                "Details",
                "Actions",
              ],
              liveDomainRows(list.slice(0, limit)).map((cells) => [cells]),
            )
          : emptyBox(
              s.items.length
                ? "No domains match the current filters."
                : "No domains yet. Use Add domain to register a hostname and upstream origin.",
            )) +
        (s.items.length
          ? row(
              info(`${shown} of ${list.length} loaded domain records`),
              s.next ? button("Load more", `loadMoreLive("domains")`) : "",
            )
          : "") +
        (s.errorMore ? inlineError(s.errorMore, "domains") : "");
      for (const el of document.querySelectorAll(".filters select")) {
        const m = el.getAttribute("onchange").match(/'([^']+)'/);
        if (m) el.value = filters[m[1]] || filters[m[1].toLowerCase()] || "";
      }
    };
    refreshList = renderResults;
    renderResults();
    if (s.loadingMore) $("#results").insertAdjacentHTML("afterbegin", loadingBox("more domains"));
    return;
  }
  view(bodyHtml);
}
function liveDomainDetail(id) {
  const d = liveDomains().find((x) => x.id === id);
  if (!d) {
    toast("Domain not found in the loaded list");
    return;
  }
  const v = liveState.verifications[id] || null;
  const needsVerify = d.status !== "active" && d.verification_state !== "verified";
  modal(
    d.hostname,
    pairs([
      ["Domain ID", mono(d.id)],
      ["Status", tag(liveDomainStatus(d))],
      ["Verification", tag(liveVerificationLabel(d))],
      ["Upstream", mono(d.upstream)],
      ["Published policy", policyCell(d.id)],
      ["Created", fmtTime(d.created_at)],
      ["Updated", fmtTime(d.updated_at)],
    ]) +
      (v ? verificationInfoHtml(v) : "") +
      (needsVerify && !v
        ? info(
            "The DNS TXT verification value was returned only once when the domain was created. If it expired, add the domain again to get a fresh value.",
          )
        : "") +
      button("Edit upstream", editDomainInline(id), "pencil") +
      (needsVerify ? button("Verify domain", verifyDomainInline(id), "check", "btn mt-3") : "") +
      button("View events", `viewDomainEvents(${arg(d.hostname)})`, "activity", "btn mt-3"),
    true,
    "Live backend · Domain",
  );
}
function domainForm(id = "") {
  const editing = !!id;
  const d = editing ? liveDomains().find((x) => x.id === id) : null;
  if (editing && !d) {
    toast("Domain not found in the loaded list");
    return;
  }
  modal(
    editing ? "Edit domain" : "Add domain",
    form(
      field(
        "hostname",
        "Hostname",
        editing ? d.hostname : "",
        "text",
        editing
          ? "readonly"
          : 'required maxlength="253" placeholder="app.example" autocapitalize="none" spellcheck="false"',
      ) +
        field(
          "upstream",
          "Upstream URL",
          editing ? d.upstream : "",
          "text",
          'required maxlength="2048" placeholder="https://origin.example" autocapitalize="none" spellcheck="false"',
        ) +
        notice(
          editing
            ? "Only the upstream URL can be changed. The hostname is fixed for an existing domain."
            : "The backend validates the hostname and upstream URL. New domains start pending DNS verification; you will receive a TXT record once after creation.",
        ) +
        info("Use an HTTP(S) origin without credentials, query string or fragment."),
      editing ? "Save upstream" : "Add domain",
    ),
    false,
    editing ? "Live backend · Edit domain" : "Live backend · Add domain",
  );
  bindAsync(async (v) => {
    let hostname = String(v.hostname || "").trim().toLowerCase();
    const upstream = String(v.upstream || "").trim();
    if (!editing) {
      if (!/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(hostname))
        throw Error("Enter a hostname such as app.example.");
    }
    let parsed;
    try { parsed = new URL(upstream); } catch { throw Error("Enter a valid upstream URL such as https://origin.example."); }
    if (!["http:", "https:"].includes(parsed.protocol) || parsed.username || parsed.password || parsed.search || parsed.hash)
      throw Error("Use an HTTP(S) origin without credentials, query string or fragment.");
    if (editing) {
      await api("PATCH", "/api/v1/domains/" + encodeURIComponent(id), { body: { upstream } });
      dlg.close();
      toast("Upstream updated for " + d.hostname);
      await reloadLive(["domains", "metrics"]);
      draw();
      return;
    }
    const created = await api("POST", "/api/v1/domains", { body: { hostname, upstream } });
    dlg.close();
    if (created && created.verification)
      liveState.verifications[created.id] = created.verification;
    toast("Domain added · pending verification");
    await reloadLive(["domains", "metrics"]);
    draw();
    if (created) showVerificationModal(created);
  });
}
const eventFilters = {
  risk: ["severities", risks],
  rule: ["rules", rules.slice(1)],
  action: ["actions", actions.slice(1)],
};
function trafficPage() {
  list(
    "Request samples",
    traffic.filter(inScope),
    { action: ["actions", actions] },
    (rows) =>
      table(
        [
          "Time",
          "Domain",
          "Method",
          "Path",
          "Source IP",
          "Code",
          "Decision",
          "Risk",
          "Details",
        ],
        rows.map((x) => {
          const fn = "requestDetail(" + traffic.indexOf(x) + ")";
          return [
            [
              age(x.age),
              mono(x.domain),
              x.method,
              mono(x.path),
              mono(x.ip),
              x.code,
              tag(x.action),
              x.score,
              single("chevron-right", fn, "Request details"),
            ],
            fn,
          ];
        }),
      ),
    chart(),
  );
}
function requestDetail(i) {
  const x = traffic[i];
  modal(
    "Request summary",
    pairs([
      ["Time", stamp(x.age)],
      ["Domain", mono(x.domain)],
      ["Request", mono(x.method + " " + x.path)],
      ["Source", mono(x.ip)],
      ["HTTP status", x.code],
      ["Risk score", x.score + "/100"],
      ["Signal", x.signal],
      ["Policy", x.rule + " · v12"],
      ["Decision", tag(x.action)],
    ]) +
      info(
        [
          "No matching restriction in the sample policy.",
          "Monitoring recorded the request without enforcing a restriction.",
          "The sample request limit was exceeded.",
          "The rule requested an additional check.",
          "Repeated failures met the temporary block threshold.",
          "The sample route was isolated for observation.",
        ][x.k],
      ) +
      (x.k
        ? button(
            "Related event · " + x.id,
            "eventDetail(" + events.findIndex((y) => y.id === x.id) + ")",
            "arrow-right",
          )
        : info("No related event.")),
    true,
  );
}
function liveListView(key, title, rows, filterDefs, headers, rowFn, emptyText, topHtml = "") {
  const s = liveState[key];
  if (!s.loaded && s.loading) {
    view(topHtml + box(title, loadingBox(title.toLowerCase())));
    return;
  }
  if (!s.loaded && s.error) {
    view(topHtml + box(title, errorBox(s.error, key, "Could not load " + title.toLowerCase())));
    return;
  }
  const filterHtml = Object.entries(filterDefs)
    .map(
      ([k, [label, vals]]) =>
        `<select aria-label="${label}" onchange="filterBy('${k}',this.value)"><option value="">All ${esc(label)}</option>${vals
          .map(
            (v) =>
              `<option value="${esc(v)}" ${filters[k] === v ? "selected" : ""}>${esc(v)}</option>`,
          )
          .join("")}</select>`,
    )
    .join("");
  view(
    topHtml +
      box(
        title,
        (s.error && s.items.length ? inlineError(s.error, key) : "") +
          `<div class="filters"><input type="search" aria-label="Search records" placeholder="Search…" value="${esc(filters.q || "")}" oninput="filterBy('q',this.value)">${filterHtml}${button("Reset", "filters={};limit=10;draw()", "", "link")}</div><div id="results" aria-live="polite"></div>`,
      ),
  );
  const renderResults = () => {
    const list = filtered(rows);
    const listHtml = list.length
      ? table(headers, list.map((x) => [rowFn(x)]))
      : emptyBox(
          s.items.length
            ? "No records match the current filters."
            : emptyText,
        );
    const footer =
      row(
        info(`${list.length} shown of ${s.items.length} loaded records`),
        s.next
          ? s.loadingMore
            ? button("Loading…", "", "", "btn")
            : button("Load more", `loadMoreLive(${arg(key)})`)
          : "",
      ) + (s.errorMore ? inlineError(s.errorMore, key) : "");
    $("#results").innerHTML = listHtml + footer;
  };
  refreshList = renderResults;
  renderResults();
}
function eventsPage() {
  ensureDeps();
  const s = liveState.events;
  const scoped = (s.items || []).filter(
    (x) => scope === all || domainHost(x.domain_id) === scope,
  );
  const actionsList = [...new Set(scoped.map((x) => x.action).filter((v) => v != null))].sort();
  liveListView(
    "events",
    "Live security events",
    scoped,
    { action: ["Action", actionsList] },
    ["Event ID", "Time", "Domain", "Risk", "Rule IDs", "Action", "Incident", "Details"],
    (x) => [
      mono(x.id || "—"),
      fmtTime(x.occurred_at),
      mono(domainHost(x.domain_id)),
      x.risk == null ? "—" : esc(String(x.risk)),
      esc(fmtList(x.rule_ids)),
      x.action ? tag(x.action) : "—",
      x.incident_id ? mono(x.incident_id) : "—",
      button("Details", liveEventDetailInline(x.id), "eye", "link"),
    ],
    "No security events have been recorded yet. Events appear here once the gateway has processed traffic for a verified domain.",
    notice(
      "Live events are read-only in this dashboard. Use the Details button for the full event record and metadata.",
    ),
  );
}
function liveEventDetail(id) {
  const x = liveState.events.items.find((e) => String(e.id) === String(id));
  if (!x) {
    toast("Event not found in the loaded list");
    return;
  }
  modal(
    "Event " + (x.id || ""),
    pairs([
      ["Event ID", mono(x.id || "—")],
      ["Occurred", fmtTime(x.occurred_at)],
      ["Domain", mono(domainHost(x.domain_id))],
      ["Action", x.action ? tag(x.action) : "—"],
      ["Risk", x.risk == null ? "—" : esc(String(x.risk))],
      ["Rule IDs", esc(fmtList(x.rule_ids))],
      ["Incident ID", x.incident_id ? mono(x.incident_id) : "—"],
    ]) +
      "<h3>Metadata</h3>" +
      `<pre class="json-block">${esc(prettyJson(x.metadata))}</pre>` +
      info("Read-only event record from the live backend."),
    true,
    "Live backend · Read-only",
  );
}
function eventDetail(i) {
  const x = events[i];
  modal(
    "Event " + x.id,
    pairs([
      ["Timestamp", stamp(x.age)],
      ["Domain", mono(x.domain)],
      ["Risk", tag(x.risk)],
      ["Rule", x.rule],
      ["Decision", tag(x.action)],
      ["Policy", "Version 12"],
      ["Signal", x.signal],
    ]) +
      notice("Signals alone do not prove malicious intent.") +
      button(
        "Related incident · INC-" + (410 + x.inc),
        "incident(" + x.inc + ")",
        "layers",
        "btn mt-4",
      ),
    true,
  );
}
function incidentPage() {
  ensureDeps();
  const s = liveState.incidents;
  const scoped = (s.items || []).filter(
    (x) => scope === all || domainHost(x.domain_id) === scope,
  );
  const statusList = [...new Set(scoped.map((x) => x.status).filter((v) => v != null))].sort();
  liveListView(
    "incidents",
    "Live incident queue",
    scoped,
    { status: ["Status", statusList] },
    ["Incident", "ID", "Domain", "Status", "Opened", "Confidence", "Action"],
    (x) => [
      `<strong>${esc(x.summary || x.id || "Incident")}</strong>`,
      mono(x.id || "—"),
      mono(domainHost(x.domain_id)),
      tag(x.status || "—"),
      fmtTime(x.opened_at),
      x.confidence == null ? "—" : esc(String(x.confidence)),
      button("Review", liveIncidentDetailInline(x.id), "arrow-up-right", "link"),
    ],
    "No incidents have been recorded yet.",
    notice(
      "Live incidents are read-only in this dashboard. Review endpoints are not exposed by the backend yet.",
    ),
  );
}
function liveIncidentDetail(id) {
  const x = liveState.incidents.items.find((i) => String(i.id) === String(id));
  if (!x) {
    toast("Incident not found in the loaded list");
    return;
  }
  modal(
    "Incident " + (x.id || ""),
    pairs([
      ["Incident ID", mono(x.id || "—")],
      ["Summary", esc(x.summary || "—")],
      ["Domain", mono(domainHost(x.domain_id))],
      ["Status", tag(x.status || "—")],
      ["Opened", fmtTime(x.opened_at)],
      ["Confidence", x.confidence == null ? "—" : esc(String(x.confidence))],
    ]) + info("Read-only incident record from the live backend."),
    true,
    "Live backend · Read-only",
  );
}
function incident(i) {
  const x = incidents[i],
    ev = events.filter((e) => e.inc === i),
    e = ev[0];
  modal(
    x.title,
    mono("INC-" + (410 + i) + " · " + x.domain) +
      pairs([
        ["Observed behavior", e.signal],
        ["Interpretation", "Pattern matches " + e.rule.toLowerCase() + "."],
        ["Confidence", "Moderate · intent unknown"],
        ["Action taken", tag(e.action)],
        [
          "Review steps",
          "Compare timing with expected user activity and known integrations.",
        ],
      ]) +
      "<h3>Evidence timeline</h3>" +
      ev
        .reverse()
        .map((y) =>
          button(
            age(y.age) + " · " + y.id + " · " + y.action,
            "eventDetail(" + events.indexOf(y) + ")",
            "clock",
            "result",
          ),
        )
        .join("") +
      "<h3>Analyst notes</h3>" +
      x.notes.map((s) => info(esc(s))).join("") +
      form(
        pick("status", "Status", statuses, x.status) +
          field("note", "Add note", "", "text", 'maxlength="400"'),
        "Save review",
      ) +
      button(
        "Mark as false positive",
        `$('#dialogForm select').value='False positive';$('#dialogForm').requestSubmit()`,
        "",
        "link mt-4",
      ),
    true,
  );
  bind((v) => {
    x.status = v.status;
    if (v.note.trim()) x.notes.push(v.note);
    done("Incident reviewed", "INC-" + (410 + i));
  });
}
const defensive = [
  "Allow",
  "Observe",
  "Rate limit",
  "Challenge",
  "Temporary block",
  "Route to decoy",
];
const warning = () =>
  notice(
    "Changes can affect legitimate visitors. Review and test policies before publishing.",
  );
function policyStateLabel(p) {
  const st = String(p?.state || "");
  return st ? st.charAt(0).toUpperCase() + st.slice(1) : "—";
}
function eligibleDomains() {
  return liveDomains().filter(
    (d) => d.verification_state === "verified" || d.status === "active",
  );
}
function policyViewInline(id) {
  return `viewPolicy(${arg(id)})`;
}
function policyActionInline(id, action) {
  return `policyAction(${arg(id)},${arg(action)})`;
}
function policyPage() {
  ensureDeps();
  const s = liveState.policies;
  const scoped = (s.items || []).filter(
    (p) => scope === all || domainHost(p.domain_id) === scope,
  );
  const states = [...new Set(scoped.map((p) => p.state).filter(Boolean))].sort();
  liveListView(
    "policies",
    "Live policy versions",
    scoped,
    { state: ["State", states] },
    ["Domain", "Version", "State", "Document", "Created by", "Updated", "Published", "Actions"],
    (p) => [
      mono(domainHost(p.domain_id)),
      mono("v" + (p.version ?? "—")),
      tag(policyStateLabel(p)),
      `<code>${esc(JSON.stringify(p.document ?? null))}</code>`,
      p.created_by ? mono(p.created_by) : "—",
      fmtTime(p.updated_at),
      p.published_at ? fmtTime(p.published_at) : "—",
      `<div class="row-actions">${button("Details", policyViewInline(p.id), "eye", "link")}${
        p.state === "draft"
          ? button("Publish", policyActionInline(p.id, "publish"), "check", "link")
          : ""
      }${
        p.state === "superseded"
          ? button("Rollback", policyActionInline(p.id, "rollback"), "history", "link")
          : ""
      }</div>`,
    ],
    "No policies yet. Verify a domain, then create a policy draft.",
    warning(),
  );
}
function policyForm() {
  ensureDeps();
  const dstate = liveState.domains;
  if (!dstate.loaded && !dstate.error) {
    modal(
      "Create policy draft",
      loadingBox("domains") +
        button("Reload domains", "dlg.close();loadList('domains',true);draw()", "refresh-cw", "btn mt-3"),
      true,
      "Live backend · Policy draft",
    );
    return;
  }
  if (!dstate.loaded && dstate.error) {
    modal(
      "Create policy draft",
      errorBox(dstate.error, "domains", "Could not load domains") +
        button("Close", "dlg.close()", "", "btn mt-3"),
      true,
      "Live backend · Policy draft",
    );
    return;
  }
  const eligible = eligibleDomains();
  if (!eligible.length) {
    modal(
      "Create policy draft",
      info("No verified domains are available. Add a domain and complete DNS TXT verification before creating a policy.") +
        button("Go to Domains", "dlg.close();go(1)", "globe", "btn primary mt-3"),
      true,
      "Live backend · Policy draft",
    );
    return;
  }
  const opts = eligible
    .map(
      (d) =>
        `<option value="${esc(d.id)}">${esc(d.hostname)} · ${esc(liveDomainStatus(d))}</option>`,
    )
    .join("");
  modal(
    "Create policy draft",
    form(
      `<label>Domain<select name="domain_id" required>${opts}</select></label>` +
        pairs([
          ["Policy document", mono('{"mode":"observe"}')],
          ["Initial state", tag("Draft")],
        ]) +
        info(
          "The backend currently supports a single policy document schema: {\"mode\":\"observe\"}. Creating a draft does not change active traffic decisions until it is published.",
        ) +
        warning(),
      "Create policy draft",
    ),
    true,
    "Live backend · Policy draft",
  );
  bindAsync(async (v) => {
    const domainId = String(v.domain_id || "");
    if (!domainId) throw Error("Select a verified domain.");
    const created = await api("POST", "/api/v1/policies", {
      body: { domain_id: domainId, document: { mode: "observe" } },
    });
    dlg.close();
    toast("Policy draft v" + (created?.version ?? "?") + " created");
    await reloadLive(["policies", "domains", "metrics"]);
    draw();
    modal(
      "Policy draft created",
      pairs([
        ["Policy ID", mono(created?.id || "—")],
        ["Domain", mono(domainHost(created?.domain_id || domainId))],
        ["Version", mono("v" + (created?.version ?? "—"))],
        ["State", tag(policyStateLabel(created))],
        ["Document", `<code>${esc(JSON.stringify(created?.document ?? { mode: "observe" }))}</code>`],
        ["Created", fmtTime(created?.created_at)],
      ]) +
        info("Publish this draft from the policy list when it is ready.") +
        button("View policies", "dlg.close();go(5)", "shield-check", "btn primary mt-3"),
      true,
      "Live backend · Policy draft",
    );
  });
}
function viewPolicy(id) {
  const p = liveState.policies.items.find((x) => String(x.id) === String(id));
  if (!p) {
    toast("Policy not found in the loaded list");
    return;
  }
  modal(
    "Policy v" + (p.version ?? "?") + " · " + policyStateLabel(p),
    pairs([
      ["Policy ID", mono(p.id || "—")],
      ["Domain", mono(domainHost(p.domain_id))],
      ["Version", mono("v" + (p.version ?? "—"))],
      ["State", tag(policyStateLabel(p))],
      ["Created by", p.created_by ? mono(p.created_by) : "—"],
      ["Created", fmtTime(p.created_at)],
      ["Updated", fmtTime(p.updated_at)],
      ["Published", p.published_at ? fmtTime(p.published_at) : "—"],
    ]) +
      "<h3>Document</h3>" +
      `<pre class="json-block">${esc(prettyJson(p.document))}</pre>` +
      warning() +
      (p.state === "draft"
        ? button("Publish", policyActionInline(p.id, "publish"), "check", "btn primary mt-3")
        : "") +
      (p.state === "superseded"
        ? button("Rollback to this version", policyActionInline(p.id, "rollback"), "history", "btn primary mt-3")
        : ""),
    true,
    "Live backend · Policy",
  );
}
async function policyAction(id, action) {
  const isPublish = action === "publish";
  const verb = isPublish ? "Publish" : "Rollback";
  try {
    const res = await api(
      "POST",
      "/api/v1/policies/" + encodeURIComponent(id) + "/" + (isPublish ? "publish" : "rollback"),
    );
    const p = res && res.policy ? res.policy : res || {};
    toast(
      (isPublish ? "Published v" : "Rolled back to v") +
        (p.version ?? "?") +
        " · snapshot " +
        (res?.snapshot_version ?? "—"),
    );
    await reloadLive(["policies", "domains", "metrics"]);
    draw();
    modal(
      isPublish ? "Policy published" : "Policy rolled back",
      pairs([
        ["Policy ID", mono(p.id || id)],
        ["Domain", mono(domainHost(p.domain_id))],
        ["Version", mono("v" + (p.version ?? "—"))],
        ["State", tag(policyStateLabel(p))],
        ["Snapshot version", res?.snapshot_version == null ? "—" : mono(String(res.snapshot_version))],
        ["Snapshot expires", res?.snapshot_expires_at ? fmtTime(res.snapshot_expires_at) : "—"],
        ["Published at", p.published_at ? fmtTime(p.published_at) : "—"],
      ]) + info("The live policy list and metrics have been refreshed."),
      true,
      "Live backend · Policy",
    );
  } catch (err) {
    if (err.status === 401) return;
    if (err.status === 409 || err.status === 404 || err.status === 422) {
      await reloadLive(["policies", "domains", "metrics"]);
      draw();
    }
    modal(
      verb + " failed",
      notice(esc(errText(err))) +
        info(
          "Review the current policy state. Only draft policies can be published, and only superseded versions can be rolled back to.",
        ) +
        button("Close", "dlg.close()", "", "btn mt-3"),
      true,
      "Live backend · Policy",
    );
  }
}
const limits = [
  {
    domain: names()[0],
    path: "/login",
    threshold: 12,
    window: 60,
    action: "Challenge",
    enabled: "on",
    exceptions: "Trusted integrations",
  },
  {
    domain: names()[1],
    path: "/api/items",
    threshold: 120,
    window: 60,
    action: "Rate limit",
    enabled: "on",
    exceptions: "None",
  },
];
function ratePage() {
  const rows = limits.filter((x) => selected(x.domain));
  view(
    box(
      "Rate limits",
      table(
        [
          "Domain",
          "Endpoint",
          "Threshold",
          "Window",
          "Decision",
          "Exceptions",
          "Status",
          "",
        ],
        rows.map((x) => [
          [
            mono(x.domain),
            mono(x.path),
            x.threshold + " requests",
            x.window + " s",
            x.action,
            esc(x.exceptions || "None"),
            tag(x.enabled ? "Enabled" : "Disabled"),
            button(
              "Edit",
              "rateForm(" + limits.indexOf(x) + ")",
              "pencil",
              "link",
            ),
          ],
        ]),
      ),
    ) +
      box(
        "Simulation preview",
        info(
          "UI demonstration · Counts within one rule window, without exceptions.",
        ) +
          (rows.length
            ? form(
                pick(
                  "rule",
                  "Rule",
                  rows.map((x, i) => i + 1 + " · " + x.domain + x.path),
                ) + num("requests", "Sample request count", 30, 0),
                "Simulate",
              ) + '<p class="info" id="result" role="status"></p>'
            : info("Create a rule for this domain.")),
        "",
        "narrow",
      ),
  );
  if (rows.length)
    bind((v) => {
      const x = rows[parseInt(v.rule) - 1];
      $("#result").textContent =
        "Sample decision · " +
        (x.enabled && +v.requests > +x.threshold ? x.action : "Allow") +
        " within " +
        x.window +
        " seconds.";
    });
}
function rateForm(i = -1) {
  const x = limits[i] || {
    domain: scope,
    path: "/",
    threshold: 60,
    window: 60,
    enabled: true,
  };
  modal(
    "Rate-limit rule",
    form(
      domainPick(x.domain) +
        field("path", "Endpoint", x.path, "text", 'required pattern="/.*"') +
        num("threshold", "Requests", x.threshold) +
        num("window", "Time window in seconds", x.window) +
        pick("action", "Action", defensive.slice(1, 5), x.action) +
        field(
          "exceptions",
          "Exceptions",
          x.exceptions,
          "text",
          'maxlength="160"',
        ) +
        toggle("enabled", "Rule enabled", !!x.enabled),
      "Save rule",
    ),
  );
  bind((v) => {
    if (i < 0) limits.push(v);
    else limits[i] = v;
    scope = v.domain;
    done("Rate rule saved", v.path);
  });
}
let challenge = {
  enabled: true,
  scope: [names()[0], names()[1]],
  expiry: 180,
  attempts: 3,
  difficulty: "Easy",
  variant: "auto",
  reduced: true,
  alt: "Manual review",
  after: "Observe",
};
const checks = (arr) =>
  "<fieldset><legend>Applicable domains</legend>" +
  names()
    .map(
      (n) =>
        `<label class="switch"><input name="sites" type="checkbox" value="${esc(n)}" ${arr.includes(n) ? "checked" : ""}>${esc(n)}</label>`,
    )
    .join("") +
  "</fieldset>";
let dungeonMap = null,
  dungeonPlay = null,
  dungeonFeedback = "";
function randomDungeonSeed() {
  try {
    const c = typeof globalThis !== "undefined" ? globalThis.crypto : null;
    if (c && typeof c.getRandomValues === "function") {
      const buf = new Uint32Array(1);
      c.getRandomValues(buf);
      return buf[0] >>> 0;
    }
  } catch {}
  return (Date.now() ^ Math.floor(Math.random() * 0x100000000)) >>> 0;
}
function dungeonVariantLabel(id) {
  const found = LiesheesDungeon.variants.find((v) => v.id === id);
  return found ? found.label : id;
}
function dungeonMetaText() {
  if (!dungeonMap || !dungeonPlay) return "";
  const twist =
    dungeonMap.twist === "rune-gate"
      ? dungeonPlay.runeCollected
        ? "Twist: Rune gate · Rune collected — exit unlocked"
        : "Twist: Rune gate · Exit locked — reach the rune"
      : "Twist: none";
  return `Seed ${dungeonMap.seed} · ${dungeonVariantLabel(dungeonMap.variant)} · ${twist}`;
}
function initialDungeonFeedback() {
  if (!dungeonMap || !dungeonPlay) return "";
  const pos = `Row ${dungeonPlay.y + 1}, column ${dungeonPlay.x + 1}.`;
  if (dungeonMap.twist === "rune-gate" && !dungeonPlay.runeCollected) {
    return `Start at ${pos} Exit locked — reach the rune first.`;
  }
  return `Start at ${pos} Reach the exit.`;
}
function dungeonStepMessage(result) {
  const pos = `Row ${result.y + 1}, column ${result.x + 1}.`;
  if (result.event === "wall") return `Wall. ${pos}`;
  if (result.event === "gate_locked") {
    return `Gate locked — exit locked, reach the rune first. ${pos}`;
  }
  if (result.event === "rune_collected") {
    return `Rune collected — exit unlocked. ${pos}`;
  }
  if (result.event === "completed") {
    return result.blocked
      ? `Practice complete — exit already reached. ${pos}`
      : `Exit reached — practice complete. ${pos}`;
  }
  return `Moved. ${pos}`;
}
function renderDungeon() {
  const maze = $("#maze");
  if (!maze || !dungeonMap || !dungeonPlay) return;
  maze.style.setProperty("--cols", dungeonMap.width);
  maze.setAttribute(
    "aria-label",
    `Practice dungeon: ${dungeonMap.width} by ${dungeonMap.height}, ${dungeonVariantLabel(dungeonMap.variant)}. Use the arrow keys.`,
  );
  const locked =
    dungeonMap.twist === "rune-gate" && !dungeonPlay.runeCollected;
  let html = "";
  for (let y = 0; y < dungeonMap.height; y++) {
    for (let x = 0; x < dungeonMap.width; x++) {
      const cell = dungeonMap.rows[y][x];
      const classes = [];
      let content = "";
      let title = "";
      if (cell === "#") {
        classes.push("wall");
      } else {
        const isExit = x === dungeonMap.exit.x && y === dungeonMap.exit.y;
        const isRune =
          dungeonMap.rune &&
          x === dungeonMap.rune.x &&
          y === dungeonMap.rune.y;
        const isPlayer = x === dungeonPlay.x && y === dungeonPlay.y;
        if (isExit) {
          classes.push("exit");
          if (locked) {
            classes.push("locked");
            title = "Exit locked — reach the rune";
          } else {
            title = "Exit";
          }
        }
        if (isRune) {
          classes.push("rune");
          if (dungeonPlay.runeCollected) classes.push("collected");
          title = dungeonPlay.runeCollected ? "Rune collected" : "Rune";
        }
        if (isPlayer) classes.push("player");
        if (isPlayer) {
          content = "<b>♞</b>";
        } else if (isExit) {
          content = locked ? icon("lock") : icon("flag");
        } else if (isRune) {
          content = icon("key-round");
        }
        if (isRune) {
          content += '<i class="cell-tag" aria-hidden="true">R</i>';
        }
      }
      html += `<span class="${classes.join(" ")}"${title ? ` title="${esc(title)}"` : ""} data-x="${x}" data-y="${y}">${content}</span>`;
    }
  }
  maze.innerHTML = html;
  const meta = $("#dungeonMeta");
  if (meta) meta.textContent = dungeonMetaText();
  const feedback = $("#feedback");
  if (feedback) feedback.textContent = dungeonFeedback;
}
function newDungeonPreview(difficulty, variant) {
  dungeonMap = LiesheesDungeon.create({
    seed: randomDungeonSeed(),
    difficulty: difficulty === "Standard" ? "Standard" : "Easy",
    variant: typeof variant === "string" ? variant : "auto",
  });
  dungeonPlay = LiesheesDungeon.begin(dungeonMap);
  dungeonFeedback = initialDungeonFeedback();
  renderDungeon();
}
function newDungeon() {
  if (!dungeonMap) {
    newDungeonPreview(challenge.difficulty, challenge.variant);
    return;
  }
  newDungeonPreview(dungeonMap.difficulty, dungeonMap.requestedVariant);
}
function restartDungeon() {
  if (!dungeonMap) return;
  dungeonPlay = LiesheesDungeon.begin(dungeonMap);
  dungeonFeedback = initialDungeonFeedback();
  renderDungeon();
}
function previewDungeonFromForm(form) {
  if (!form || !form.elements) return;
  const difficulty = form.elements.difficulty;
  const variant = form.elements.variant;
  newDungeonPreview(
    difficulty ? difficulty.value : challenge.difficulty,
    variant ? variant.value : challenge.variant,
  );
}
function dungeon() {
  let x = challenge,
    applies = names().slice(0, 2).filter(selected),
    n = applies.reduce(
      (a, d) => a + ([642, 358, 0, 0][names().indexOf(d)] || 0),
      0,
    );
  const difficultyValue =
    x.difficulty === "Standard" ? "Standard" : "Easy";
  const variantValue = LiesheesDungeon.variants.some((v) => v.id === x.variant)
    ? x.variant
    : "auto";
  view(
    metrics([
      ["Shown", n, "castle"],
      ["Completion", n ? "84.2%" : "—", "circle-check"],
      ["Abandonment", n ? "15.8%" : "—", "clock"],
      ["Alternative uses", Math.round(n * 0.064), "route"],
    ]) +
      notice(
        "A completed challenge is one signal, not proof that a visitor is human. Accessible alternatives must remain available.",
      ) +
      '<div class="duo">' +
      box(
        "Challenge settings",
        info(
          "Enabled on " +
            (x.enabled
              ? esc(x.scope.join(", ") || "no domains")
              : "no domains") +
            " · Metrics show historical samples.",
        ) +
          form(
            toggle("enabled", "Enable challenge", !!x.enabled) +
              checks(x.scope) +
              num("expiry", "Session expiry in seconds", x.expiry, 30, 3600) +
              num("attempts", "Maximum attempts", x.attempts, 1, 10) +
              pick(
                "difficulty",
                "Difficulty",
                ["Easy", "Standard"],
                difficultyValue,
              ) +
              variantPick(variantValue) +
              toggle("reduced", "Reduce motion", !!x.reduced) +
              pick(
                "alt",
                "Accessible alternative",
                ["Manual review", "Text confirmation"],
                x.alt,
              ) +
              pick(
                "after",
                "After expiration",
                ["Observe", "Offer alternative", "Rate limit"],
                x.after,
              ),
          ),
        tag(x.enabled ? "Enabled" : "Disabled"),
      ) +
      box(
        "Dungeon preview",
        info(
          "Move the knight to the flag using the arrow keys or buttons. Each layout is generated from a seed; use New layout for a fresh seed or Restart position to try the same layout again. No time limit or sound. This preview does not verify visitors.",
        ) +
          '<div id="maze" tabindex="0" role="group" aria-label="Practice dungeon. Use arrow keys." aria-describedby="dungeonMeta feedback"></div>' +
          '<p id="dungeonMeta" class="dungeon-meta"></p>' +
          '<div class="dungeon-controls">' +
          ["left", "up", "down", "right"]
            .map((s, i) => single("arrow-" + s, "move(" + i + ")", "Move " + s))
            .join("") +
          "</div>" +
          '<div class="dungeon-actions">' +
          button("New layout", "newDungeon()", "refresh-cw") +
          button("Restart position", "restartDungeon()", "history") +
          "</div>" +
          '<p id="feedback" class="dungeon-feedback" aria-live="polite"></p>' +
          button(
            "Use alternative · " + x.alt,
            "alternative()",
            "user",
            "btn mt-4",
          ),
      ) +
      "</div>",
  );
  bind((v, f) => {
    v.scope = f.getAll("sites");
    if (v.enabled && !v.scope.length) throw Error("Select a domain first.");
    v.difficulty = v.difficulty === "Standard" ? "Standard" : "Easy";
    v.variant = LiesheesDungeon.variants.some((item) => item.id === v.variant)
      ? v.variant
      : "auto";
    challenge = v;
    done("Challenge configuration updated");
  });
  const editForm = $("#editForm");
  if (editForm && editForm.elements) {
    ["difficulty", "variant"].forEach((name) => {
      const control = editForm.elements[name];
      if (control) control.onchange = () => previewDungeonFromForm(editForm);
    });
  }
  newDungeonPreview(challenge.difficulty, challenge.variant);
  const maze = $("#maze");
  if (maze) {
    maze.onkeydown = (e) => {
      const i = ["ArrowLeft", "ArrowUp", "ArrowDown", "ArrowRight"].indexOf(
        e.key,
      );
      if (i >= 0) {
        e.preventDefault();
        move(i);
      }
    };
  }
}
function move(i) {
  if (!dungeonMap || !dungeonPlay) return;
  const dx = [-1, 0, 0, 1][i] || 0;
  const dy = [0, -1, 1, 0][i] || 0;
  const result = LiesheesDungeon.step(dungeonMap, dungeonPlay, dx, dy);
  dungeonPlay = {
    x: result.x,
    y: result.y,
    runeCollected: result.runeCollected,
    completed: result.completed,
  };
  dungeonFeedback = dungeonStepMessage(result);
  renderDungeon();
}
function alternative() {
  modal(
    challenge.alt,
    info("Skip the maze in this sample session. No real verification occurs.") +
      button(
        challenge.alt === "Manual review"
          ? "Request sample review"
          : "Confirm sample visit",
        `dlg.close();$('#feedback').textContent='Alternative path demonstrated.'`,
        "check",
        "btn primary",
      ),
  );
}
const templates = [
  "Fake admin page",
  "Synthetic API",
  "Example file directory",
  "Synthetic configuration page",
];
const decoy = templates.map((name, i) => ({
  name,
  domain: names()[i],
  enabled: i === 0,
  timeout: 120,
  cpu: 10,
  memory: 128,
}));
function decoys() {
  const ds = decoy.filter((x) => selected(x.domain));
  view(
    notice(
      "Decoys must not contain production data, real credentials, or unrestricted access to internal services.",
    ) +
      box(
        "Environment templates",
        table(
          [
            "Template",
            "Domain",
            "Status",
            "CPU budget",
            "Memory",
            "Timeout",
            "",
          ],
          ds.map((d) => [
            [
              d.name,
              mono(d.domain),
              tag(d.enabled ? "Enabled" : "Disabled"),
              d.cpu + "%",
              d.memory + " MB",
              d.timeout + " s",
              button(
                "Configure",
                "decoyForm(" + decoy.indexOf(d) + ")",
                "settings",
                "link",
              ),
            ],
          ]),
        ),
      ) +
      box(
        "Isolation health",
        pairs([
          ["Isolation", tag("Healthy")],
          ["Outbound network", "Denied"],
          ["Internal services", "Inaccessible"],
          ["Content", "Synthetic only"],
        ]),
      ) +
      box(
        "Recent interactions",
        table(
          ["Time", "Template", "Domain", "Session duration"],
          events
            .filter((e) => e.k === 5 && selected(e.domain))
            .slice(0, 5)
            .map((x) => [
              [age(x.age), templates[0], mono(x.domain), 18 + x.inc + " s"],
            ]),
        ),
      ),
  );
}
function decoyForm(i) {
  const d = decoy[i];
  modal(
    d.name,
    form(
      toggle("enabled", "Enable environment", d.enabled) +
        domainPick(d.domain) +
        num("cpu", "CPU budget (%)", d.cpu, 1, 100) +
        num("memory", "Memory (MB)", d.memory, 32, 4096) +
        num("timeout", "Session timeout (s)", d.timeout, 10, 900) +
        info("Outbound traffic stays disabled."),
    ),
  );
  bind((v) => {
    Object.assign(d, v);
    d.enabled = !!v.enabled;
    scope = all;
    done("Decoy settings saved", d.name);
  });
}
let scenario = 0;
const warnings = [
  "Normal operation",
  "Queue nearing capacity",
  "Storage running low",
  "Backend temporarily unavailable",
  "Previously validated policy",
];
function health() {
  ensureDeps();
  const ready = liveState.ready, met = liveState.metrics, s = scenario;
  let readyHtml;
  if (!ready.loaded && ready.loading) readyHtml = loadingBox("backend readiness");
  else if (!ready.loaded && ready.error)
    readyHtml = errorBox(ready.error, "ready", "Could not reach /health/ready");
  else if (ready.data) {
    const r = ready.data, c = r.checks || {};
    readyHtml = pairs([
      ["Status", tag(r.status === "ready" ? "Ready" : "Not ready")],
      ["Database check", c.db ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Master key", c.master_key ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Snapshot writer", c.snapshot_writer ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Last snapshot", fmtTime(r.last_snapshot_at)],
      ...(r.snapshot_error ? [["Snapshot error", esc(r.snapshot_error)]] : []),
    ]);
  } else readyHtml = info("Readiness has not been checked yet.");
  let metricsHtml;
  if (!met.loaded && met.loading) metricsHtml = loadingBox("live metrics");
  else if (!met.loaded && met.error)
    metricsHtml = errorBox(met.error, "metrics", "Could not load /api/v1/metrics");
  else if (met.data) {
    const m = met.data, d = m.domains || {}, p = m.policies || {};
    metricsHtml = pairs([
      ["Snapshot version", mono(String(m.snapshot_version ?? "—"))],
      ["Last snapshot", fmtTime(m.last_snapshot_at)],
      ["Snapshot writer", m.snapshot_writer_ok ? `<span class="ok">${icon("circle-check")}OK</span>` : tag("Failed")],
      ["Domains", `${count(d.total ?? 0)} total · ${count(d.active ?? 0)} active · ${count(d.verified ?? 0)} verified · ${count(d.pending ?? 0)} pending`],
      ["Policies", `${count(p.total ?? 0)} total · ${count(p.draft ?? 0)} draft · ${count(p.published ?? 0)} published · ${count(p.superseded ?? 0)} superseded`],
      ["Events", count(m.events ?? 0)],
      ["Incidents", count(m.incidents ?? 0)],
      ["Audit records", count(m.audit_logs ?? 0)],
    ]);
  } else metricsHtml = info("Metrics have not been loaded yet.");
  view(
    box(
      "Backend readiness · /health/ready",
      readyHtml,
      single("refresh-cw", "loadReady(true)", "Refresh readiness"),
      "status",
    ) +
      box(
        "Live metrics · /api/v1/metrics",
        metricsHtml,
        single("refresh-cw", "loadMetrics(true)", "Refresh metrics"),
      ) +
      box(
        "Prototype scenario preview · simulation",
        notice(
          "Simulation only. The warning scenarios, CPU/memory/disk figures and process list below are sample values, not live backend data.",
        ) +
          info("Select a warning to preview its impact on this panel only.") +
          `<select aria-label="Preview warning" onchange="scenario=this.selectedIndex;health()">${options(warnings, warnings[s])}</select>` +
          (s
            ? notice(
                [
                  "",
                  "Monitoring may lag. Requests continue.",
                  "New event writes may fail. Request processing continues.",
                  "Monitoring and changes unavailable. Guard continues with the last validated policy.",
                  "Requests use older rules. New policy changes are delayed.",
                ][s],
              )
            : ""),
      ) +
      metrics([
        ["CPU usage (sample)", "18%", "gauge"],
        ["Memory (sample)", "416 MB", "server"],
        ["Disk usage (sample)", s === 2 ? "94%" : "38%", "database"],
        ["Dropped events (sample)", s === 1 ? "17" : "0", "activity"],
      ]) +
      '<div class="duo">' +
      box(
        "Processes (sample)",
        pairs([
          ["Guard", tag("Operational")],
          ["Backend", tag(s === 3 ? "Unavailable" : "Operational")],
          ["SQLite", tag(s === 2 ? "Warning" : "Healthy")],
          ["Policy", "Version " + ([3, 4].includes(s) ? version - 1 : version)],
          ["Queue depth", s === 1 ? "960 / 1,000" : "12 / 1,000"],
          ["Last restart", "6 days ago"],
        ]),
      ) +
      box(
        "Recent system events (sample)",
        pairs([
          ["Now", warnings[s]],
          ["2 min ago", "Storage check completed"],
          ["48 min ago", "Policy validated"],
          ["6 days ago", "Guard restarted"],
        ]),
      ) +
      "</div>",
  );
}
let retention = { events: 30, audit: 90, mask: true, backup: false };
function storage() {
  const x = retention;
  view(
    notice(
      "SQLite files are not automatically encrypted. Configure host storage protection and encrypted backups as appropriate.",
    ) +
      '<div class="duo">' +
      box(
        "Database",
        pairs([
          ["Engine", "SQLite"],
          ["Database file", tag("Healthy")],
          ["Usage", "3.8 GB / 10 GB"],
          ["Backup schedule", tag(x.backup ? "Configured" : "Not configured")],
          ["Last backup", "None recorded"],
        ]) + button("Restore documentation", "go(14)", "book-open", "link"),
      ) +
      box(
        "Data retention",
        form(
          num("events", "Event history (days)", x.events, 1, 3650) +
            num("audit", "Audit logs (days)", x.audit, 1, 3650) +
            toggle("mask", "Mask source addresses in archives", x.mask) +
            toggle("backup", "Schedule sample backups", x.backup) +
            info("Request bodies and credentials are excluded."),
        ),
      ) +
      "</div>",
  );
  bind((v) => {
    retention = v;
    done("Retention settings changed");
  });
}
function security() {
  view(
    box(
      "Administrator and keys",
      pairs([
        ["Administrator authentication", tag("Configured")],
        ["MFA", tag("Requires review")],
        ["Secret storage", tag("Configured")],
        ["Key identifier", mono("demo-key-04")],
        ["Key rotation", tag("Requires review")],
        ["Backup protection", tag("Not configured")],
        ["TLS termination", "Local reverse proxy"],
      ]),
    ) +
      box(
        "Cryptographic inventory",
        table(
          ["Control", "Purpose", "Status"],
          [
            [
              "Password hashing",
              "Verify passwords without recovering them",
              "Configured",
            ],
            [
              "Secret encryption",
              "Protect values that must be retrieved",
              "Configured",
            ],
            ["TLS", "Protect data in transit", "Configured"],
            [
              "Release signatures",
              "Verify update authenticity",
              "Requires review",
            ],
            [
              "Post-quantum readiness",
              "Review protocol compatibility",
              "Planned",
            ],
          ].map(([a, b, c]) => [[a, b, tag(c)]]),
        ),
      ) +
      notice(
        "Post-quantum support depends on the selected protocol, library, configuration, and the capabilities of both sides of a connection.",
      ),
  );
}
function audit() {
  ensureDeps();
  const s = liveState.audit;
  const items = s.items || [];
  const actionsList = [...new Set(items.map((x) => x.action).filter(Boolean))].sort();
  const outcomes = [...new Set(items.map((x) => x.outcome).filter(Boolean))].sort();
  liveListView(
    "audit",
    "Live administrative audit log",
    items,
    {
      action: ["Action", actionsList],
      outcome: ["Outcome", outcomes],
    },
    ["Time", "Actor", "Action", "Target", "Outcome", "Policy version", "Details"],
    (x) => [
      fmtTime(x.time),
      esc(x.actor_username || x.actor_id || "system"),
      esc(x.action || "—"),
      x.target ? (String(x.target).length > 16 ? mono(x.target) : esc(String(x.target))) : "—",
      tag(String(x.outcome || "—")),
      x.policy_version == null ? "—" : mono("v" + x.policy_version),
      button("Details", liveAuditDetailInline(x.id), "eye", "link"),
    ],
    "No audit records have been recorded yet.",
    notice("Audit records are read-only. Each entry includes the actor, action, target, outcome and policy version returned by the backend."),
  );
}
function liveAuditDetail(id) {
  const x = liveState.audit.items.find((a) => String(a.id) === String(id));
  if (!x) {
    toast("Audit record not found in the loaded list");
    return;
  }
  modal(
    "Audit record",
    pairs([
      ["Record ID", mono(x.id || "—")],
      ["Time", fmtTime(x.time)],
      ["Actor", esc(x.actor_username || "—")],
      ["Actor ID", x.actor_id ? mono(x.actor_id) : "—"],
      ["Action", esc(x.action || "—")],
      ["Target", x.target ? mono(x.target) : "—"],
      ["Outcome", tag(String(x.outcome || "—"))],
      ["Policy version", x.policy_version == null ? "—" : mono("v" + x.policy_version)],
    ]) +
      "<h3>Details</h3>" +
      `<pre class="json-block">${esc(prettyJson(x.details))}</pre>` +
      info("Read-only administrative record from the live backend."),
    true,
    "Live backend · Read-only",
  );
}
function settings() {
  const u = authState.user || {};
  view(
    notice(
      "Local prototype settings. Instance label and notice preference are stored only in this browser; they are not sent to the backend.",
    ) +
      '<div class="duo">' +
      box(
        "Local instance",
        form(
          field(
            "instance",
            "Instance label",
            instance,
            "text",
            'required maxlength="25"',
          ) +
            toggle("notices", "Show overview notice", !hidden),
        ),
      ) +
      box(
        "Signed-in account",
        table(
          ["Username", "Role"],
          [[[esc(u.username || "—"), esc(roleLabel())]]],
        ) + info("Administrator accounts are managed by the backend CLI, not from this dashboard."),
      ) +
      "</div>",
  );
  bind((v) => {
    instance = v.instance.trim();
    hidden = !v.notices;
    store("notice", +hidden);
    done("Preferences updated");
  });
}
function docs() {
  view(
    box(
      "Gateway guide",
      [
        [
          "Live pages",
          "Domains, Policies, Security events, Incidents, Audit logs and Health call the same-origin Lieshees backend at /api/v1 and /health. Mutations require the session cookie plus the X-CSRF-Token header stored by this tab after sign-in.",
        ],
        [
          "Domain onboarding",
          "Add a hostname and HTTP(S) upstream origin in Domains. The backend returns a DNS TXT verification name and value once; publish the TXT record, then choose Verify. A verified domain can receive a policy draft.",
        ],
        [
          "Policy lifecycle",
          "Create a draft for a verified domain using the backend's supported observe document. Publish a draft to activate it and write a new snapshot; roll back to a superseded version to make it published again. Publish and rollback responses report the resulting snapshot version.",
        ],
        [
          "Restore documentation",
          "In a separate environment, verify the backup source and integrity. Stop writes, preserve the current state and restore a consistent SQLite backup using the supported tools. Check database integrity, policy version and administrator access before resuming service. No restore is executed here.",
        ],
        [
          "Simulated pages",
          "Traffic charts, Rate limiting, Dungeon challenge, Decoy environments, Storage and retention, Security and keys, Settings, Documentation and Help are local prototypes. Their data and actions remain in this tab and are not sent to the backend.",
        ],
      ]
        .map(([a, b]) => "<h3>" + a + "</h3>" + info(b))
        .join(""),
    ),
  );
}
function help() {
  view(
    box(
      "Using this dashboard",
      info(
        "Press Ctrl or ⌘ K to search. Escape closes a drawer. Select a domain in the top bar to narrow live records on live pages. Use the arrow keys when the chart or practice dungeon has focus.",
      ) +
        info(
          "Live pages read from the same-origin Lieshees backend and require a signed-in session. If the backend is unavailable or the session ends, the sign-in screen appears again.",
        ) +
        button("Read documentation", "go(14)", "book-open"),
    ),
  );
}
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" && !dlg.open) {
    e.preventDefault();
    search();
  }
});
async function boot() {
  const bootEl = $("#boot");
  if (bootEl) bootEl.hidden = false;
  const gate = $("#authGate");
  if (gate) gate.hidden = true;
  updateLoginMethodUI();
  const method = $("#loginMethod");
  if (method) method.onchange = updateLoginMethodUI;
  const loginForm = $("#loginForm");
  if (loginForm) loginForm.onsubmit = loginSubmit;
  try {
    const s = await api("GET", "/api/v1/auth/session", { auth: false });
    const savedCsrf = sessionGet(AUTH_KEY);
    if (!savedCsrf) {
      authState.user = s.user || null;
      authState.expiresAt = s.expires_at || null;
      showAuthScreen(
        "An active session was found, but this tab needs a quick sign-in again to restore CSRF protection.",
        "info",
      );
      return;
    }
    authState.user = s.user;
    authState.csrf = savedCsrf;
    authState.expiresAt = s.expires_at || null;
    try { sessionSet(USER_KEY, JSON.stringify(s.user)); } catch {}
    enterApp();
  } catch (err) {
    if (err.status === 401) showAuthScreen();
    else
      showAuthScreen(
        "Cannot reach the Lieshees backend. Start the backend on this origin and reload to sign in.",
        "error",
      );
  }
}
boot();
