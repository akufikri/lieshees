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
function table(headers, rows, emptyText = "No matching records.") {
  return `<div class="scroll" tabindex="0"><table><thead><tr>${headers.map((h) => "<th>" + h + "</th>").join("")}</tr></thead><tbody>${rows.map(([cells, fn]) => `<tr ${fn ? `onclick="${fn}"` : ""}>${cells.map((c) => "<td>" + c + "</td>").join("")}</tr>`).join("") || `<tr><td class="empty" colspan="${headers.length}">${esc(emptyText)}</td></tr>`}</tbody></table></div>`;
}
const field = (name, label, v = "", type = "text", attrs = "required") =>
  `<label>${label}<input type="${type}" name="${name}" value="${esc(v)}" ${attrs}></label>`;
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
const form = (body, text = "Save", id = "editForm") =>
  `<form id="${id}">${body}<div role="alert" class="error"></div><button class="btn primary">${text}</button></form>`;
function modal(title, html, drawer = false, badge = "") {
  dlg.className = drawer ? "drawer" : "";
  dlg.innerHTML =
    row(
      `<h2 id="heading">${esc(title)}</h2>`,
      single("x", "dlg.close()", "Close"),
    ) +
    (badge ? `<p class="mode-badge">${esc(badge)}</p>` : "") +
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
const all = "All domains";
let pg = +read("page") || 0,
  scope = all,
  filters = {},
  limit = 10,
  hidden = read("notice") === "1";
const LIVE_PAGES = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13];
const LIVE_SCOPE_PAGES = [0, 1, 3, 4, 5];
const RESOURCE_PATHS = {
  traffic: "/api/v1/traffic",
  rateLimits: "/api/v1/rate-limits",
  decoy: "/api/v1/decoy",
  storage: "/api/v1/storage",
  security: "/api/v1/security",
  settings: "/api/v1/settings",
};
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
  0: ["metrics", "ready", "domains", "incidents", "traffic"],
  1: ["domains", "policies"],
  2: ["traffic", "domains"],
  3: ["events", "domains"],
  4: ["incidents", "domains"],
  5: ["policies", "domains"],
  6: ["rateLimits"],
  8: ["decoy", "domains"],
  9: ["metrics", "ready"],
  10: ["storage"],
  11: ["security"],
  12: ["audit"],
  13: ["settings"],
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
const mkResource = () => ({ data: null, error: null, loading: false, loaded: false, promise: null });
const liveState = {
  domains: mkList(),
  policies: mkList(),
  events: mkList(),
  incidents: mkList(),
  audit: mkList(),
  metrics: mkResource(),
  ready: mkResource(),
  traffic: mkResource(),
  rateLimits: mkResource(),
  decoy: mkResource(),
  storage: mkResource(),
  security: mkResource(),
  settings: mkResource(),
  verifications: {},
};
function resetLiveState() {
  for (const k of ["domains", "policies", "events", "incidents", "audit"])
    Object.assign(liveState[k], mkList());
  for (const k of ["metrics", "ready", ...Object.keys(RESOURCE_PATHS)])
    Object.assign(liveState[k], mkResource());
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
  return r ? r.charAt(0).toUpperCase() + r.slice(1) : "—";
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
function loadResource(key, force = false, quiet = false) {
  const s = liveState[key], path = RESOURCE_PATHS[key];
  if (!s || !path) return Promise.resolve();
  if (s.loading && s.promise) return s.promise;
  if (s.loaded && !force) return Promise.resolve();
  if (s.error && !force) return Promise.resolve();
  s.loading = true;
  s.error = null;
  const p = api("GET", path)
    .then((d) => { s.data = d; s.loaded = true; s.error = null; })
    .catch((err) => { s.error = err; })
    .finally(() => {
      s.loading = false;
      s.promise = null;
      if (!quiet && authState.user) afterLive(key);
    });
  s.promise = p;
  return p;
}
function retryLive(key) {
  if (key === "metrics") { liveState.metrics.error = null; loadMetrics(true); return; }
  if (key === "ready") { liveState.ready.error = null; loadReady(true); return; }
  if (RESOURCE_PATHS[key]) {
    liveState[key].error = null;
    liveState[key].loaded = false;
    loadResource(key, true);
    return;
  }
  const s = liveState[key];
  if (!s) return;
  s.error = null;
  s.loaded = false;
  loadList(key, true);
}
function reloadLive(keys) {
  return Promise.all(
    keys.map((k) => {
      if (k === "metrics") return loadMetrics(true, true);
      if (k === "ready") return loadReady(true, true);
      if (RESOURCE_PATHS[k]) return loadResource(k, true, true);
      return loadList(k, true, true);
    }),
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
    else if (RESOURCE_PATHS[k]) loadResource(k);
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
const names = () => liveNames();
const selected = (d) =>
  scope === all ||
  scope === d ||
  (LIVE_SCOPE_PAGES.includes(pg) && !names().includes(scope));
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
    code.setAttribute("placeholder", "6-digit code");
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
  return `<div class="brand">${logo}Lieshees</div><button class="instance" onclick="instances()">${icon("server")}<span>${esc(location.host)}<small>Self-hosted</small></span>${icon("chevrons-up-down")}</button><nav aria-label="Main">${pages.map((p, i) => (({ 0: "Main", 5: "Protection", 9: "System", 14: "Resources" })[i] ? "<small>" + { 0: "Main", 5: "Protection", 9: "System", 14: "Resources" }[i] + "</small>" : "") + `<button onclick="go(${i})" ${i === pg ? 'aria-current="page"' : ""}>${icon(glyphs[i])}${p}${i === 4 && incCount ? "<b>" + incCount + "</b>" : ""}</button>`).join("")}</nav><div class="foot"><button onclick="go(9)"><i class="led${bs.bad ? " bad" : ""}"></i>${esc(bs.text)}</button><button onclick="account()">${avatar()}<span>${esc(displayName())}<small>${esc(roleLabel())}</small></span>${icon("chevrons-up-down")}</button></div>`;
}
const avatar = () => `<span class="avatar">${esc(initials(displayName()))}</span>`;
function mobile() {
  modal("Navigation", nav(), true, "Signed in · " + displayName());
}
function instances() {
  modal(
    "Self-hosted instance",
    pairs([
      ["Instance", esc(location.host)],
      ["Origin", mono(location.origin)],
      ["Signed in as", esc(displayName()) + " · " + esc(roleLabel())],
      ["Domains loaded", liveState.domains.loaded ? liveState.domains.items.length : "—"],
      ["Connection", "Live backend (same origin)"],
    ]) + button("Settings", "go(13)", "settings"),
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
      button("Security and keys", "go(11)", "key-round", "btn mt-3") +
      button("Settings", "go(13)", "settings", "btn mt-3"),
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
      button("Storage and retention", "go(10)", "database", "result"),
    true,
    "Live data and navigation",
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
  const scopeOpts = [all, ...liveNames()];
  if (!scopeOpts.includes(scope)) scope = all;
  const isLive = LIVE_PAGES.includes(pg);
  const badge = isLive
    ? '<span class="mode-badge live">Live backend</span>'
    : pg === 7
      ? '<span class="mode-badge neutral">Client-side preview</span>'
      : '<span class="mode-badge neutral">Static reference</span>';
  $("header").innerHTML =
    `<div class="mobile">${single("menu", "mobile()", "Navigation")}</div><div class="crumb">Gateway ${icon("chevron-right")}<strong>${pages[pg]}</strong></div>${badge}<div class="ml-auto flex gap-2 items-center">${single("search", "search()", "Search (Ctrl K)")}${usesLiveScope ? `<select aria-label="Domain scope" onchange="changeDomain(this.value)">${options(scopeOpts, scope)}</select>` : ""}${single("bell", "alerts()", "Notifications")}<button class="avatarBtn" aria-label="Account: ${esc(displayName())}" onclick="account()">${avatar()}</button></div>`;
  const sub = [
    "Protected domains and recent activity across your gateway.",
    "Manage origins, verification and protection modes.",
    "Security event telemetry aggregated by the backend.",
    "Investigate signals that triggered a rule.",
    "Review related events and document your findings.",
    "Manage domain rules and review version changes.",
    "Login protection limits configured by the backend.",
    "Client-side practice puzzle for reviewing the planned challenge flow.",
    "Decoy session inventory stored by the backend.",
    "Request processing, monitoring and resource usage.",
    "Live storage usage, snapshot state and retention defaults from the backend.",
    "Key, token and session inventory returned by the backend.",
    "Administrative activity on this instance.",
    "Runtime configuration returned by the backend.",
    "A quick guide to operating the gateway.",
    "Guidance for exploring the dashboard.",
  ];
  const action =
    pg === 1
      ? button("Add domain", "domainForm()", "plus", "btn primary")
      : pg === 5
        ? button("Create policy draft", "policyForm()", "plus", "btn primary")
        : "";
  $("main").innerHTML =
    `<div class="pagehead"><div><h1>${pages[pg]}</h1><p>${sub[pg]}</p></div>${action}</div>` +
    `<div id="view"></div><footer>Operational pages load from the same-origin Lieshees backend at /api/v1 and /health, including Traffic, Rate limiting, Decoy environments, Storage and retention, Security and keys and Settings. Dungeon challenge is a client-side practice preview; Documentation and Help are static guidance.</footer>`;
  const render = [
    overview,
    domainPage,
    operationalViews.trafficPage,
    eventsPage,
    incidentPage,
    policyPage,
    operationalViews.rateLimitPage,
    dungeon,
    operationalViews.decoyPage,
    health,
    operationalViews.storagePage,
    operationalViews.securityPage,
    audit,
    operationalViews.settingsPage,
    docs,
    help,
  ];
  render[pg]();
}
const view = (h) => ($("#view").innerHTML = h);
const operationalViews = LiesheesOperationalViews.create({
  state: liveState,
  ensureDeps,
  domainHost,
  go,
  ui: {
    view, box, metrics, pairs, table, tag, mono, esc, count, fmtTime, fmtList,
    loadingBox, errorBox, emptyBox, info, notice, single, button,
  },
});
function metrics(list) {
  return (
    '<div class="stats">' +
    list
      .map(([n, v, i]) => `<div><span>${icon(i)}${n}</span><b>${v}</b></div>`)
      .join("") +
    "</div>"
  );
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
  const trafficState = liveState.traffic;
  let trafficHtml;
  if (!trafficState.loaded && trafficState.loading) trafficHtml = loadingBox("traffic summary");
  else if (!trafficState.loaded && trafficState.error)
    trafficHtml = errorBox(trafficState.error, "traffic", "Could not load /api/v1/traffic");
  else if (trafficState.data) {
    const t = trafficState.data;
    trafficHtml =
      metrics([
        ["Events (14d)", count(t.window_events ?? 0), "activity"],
        ["Total events", count(t.total_events ?? 0), "shield-alert"],
        ["Incidents", count(t.total_incidents ?? 0), "layers"],
      ]) + info("Aggregated from recorded security events by /api/v1/traffic.");
  } else trafficHtml = info("Traffic summary has not been loaded yet.");
  const trafficBox = box(
    "Traffic telemetry",
    trafficHtml,
    button("Open traffic", "go(2)", "arrow-up-right", "link"),
  );
  view(
    liveTop +
      `<div class="overview">${trafficBox}${status}</div>` +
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
    newDungeonPreview("Easy", "auto");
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
    difficulty ? difficulty.value : "Easy",
    variant ? variant.value : "auto",
  );
}
function dungeon() {
  view(
    notice(
      "A completed challenge is one signal, not proof that a visitor is human. Accessible alternatives must remain available.",
    ) +
      info(
        "This page is a client-side practice preview. The backend does not issue challenges, verify completion, or enforce challenge rules yet, so nothing configured here is sent to the gateway.",
      ) +
      box(
        "Practice controls",
        '<form id="editForm">' +
          pick("difficulty", "Difficulty", ["Easy", "Standard"], "Easy") +
          variantPick("auto") +
          "</form>" +
          info(
            "Move the knight to the flag using the arrow keys or buttons. Each layout is generated from a seed in your browser; use New layout for a fresh seed or Restart position to try the same layout again. No time limit or sound.",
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
          '<p id="feedback" class="dungeon-feedback" aria-live="polite"></p>',
      ),
  );
  const editForm = $("#editForm");
  if (editForm && editForm.elements) {
    ["difficulty", "variant"].forEach((name) => {
      const control = editForm.elements[name];
      if (control) control.onchange = () => previewDungeonFromForm(editForm);
    });
  }
  newDungeonPreview("Easy", "auto");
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
function health() {
  ensureDeps();
  const ready = liveState.ready, met = liveState.metrics;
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
function docs() {
  view(
    box(
      "Gateway guide",
      [
        [
          "Live pages",
          "Overview, Domains, Traffic, Security events, Incidents, Policies, Rate limiting, Decoy environments, System health, Storage and retention, Security and keys, Audit logs and Settings call the same-origin Lieshees backend at /api/v1 and /health. Mutations require the session cookie plus the X-CSRF-Token header stored by this tab after sign-in.",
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
          "Backend status pages",
          "Traffic aggregates recorded events from /api/v1/traffic; Rate limiting reports the backend login limiter and Guard traffic-throttling status from /api/v1/rate-limits; Decoy environments lists sessions from /api/v1/decoy; Storage and retention reports real file sizes and counts from /api/v1/storage; Security and keys lists metadata from /api/v1/security; Settings returns the runtime configuration from /api/v1/settings. Dungeon challenge is a client-side algorithmic practice preview and does not verify visitors or change gateway policy.",
        ],
        [
          "Static guidance",
          "Documentation and Help are static explanatory pages. They do not display or collect gateway data.",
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
        "Press Ctrl or ⌘ K to search. Escape closes a drawer. Select a domain in the top bar to narrow live records on live pages. Use the arrow keys when the practice dungeon has focus.",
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
