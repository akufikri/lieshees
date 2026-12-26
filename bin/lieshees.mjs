#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const IS_WIN = process.platform === "win32";
const IS_DARWIN = process.platform === "darwin";

const RUNTIME_DIR = path.resolve(
  process.env.LIESHEES_HOME || path.join(os.homedir(), ".lieshees"),
);
const BACKEND_PORT = String(process.env.LIESHEES_PORT || "8081");
const DEV_PORT = String(process.env.LIESHEES_DEV_PORT || "3000");
const GUARD_PORT = String(process.env.LIESHEES_GUARD_PORT || "8080");
const GUARD_STATUS_PORT = String(
  process.env.LIESHEES_GUARD_STATUS_PORT || "9090",
);
const ADMIN_USERNAME = process.env.LIESHEES_ADMIN_USERNAME || "admin";
const PROFILE = process.env.LIESHEES_PROFILE === "release" ? "release" : "debug";
const OPEN_BROWSER = process.env.LIESHEES_OPEN === "1";
const TELEMETRY_ENABLED = process.env.LIESHEES_TELEMETRY === "1";
const BIN_DIR = path.join(ROOT, "target", PROFILE);
const EXE = IS_WIN ? ".exe" : "";
const BACKEND_BIN = path.join(BIN_DIR, `lieshees-backend${EXE}`);
const GUARD_BIN = path.join(BIN_DIR, `lieshees-guard${EXE}`);
const OUTFILE = path.join(ROOT, "out");

const CONFIG = path.join(RUNTIME_DIR, "config.json");
const GUARD_CONFIG = path.join(RUNTIME_DIR, "guard.json");
const DB = path.join(RUNTIME_DIR, "lieshees.sqlite3");
const SNAPSHOT = path.join(RUNTIME_DIR, "snapshot.json");
const MASTER_KEY = path.join(RUNTIME_DIR, "master.key");
const TELEMETRY_TOKEN = path.join(RUNTIME_DIR, "telemetry.token");
const TELEMETRY_SPOOL = path.join(RUNTIME_DIR, "telemetry-spool.sqlite3");
const ADMIN_FILE = path.join(RUNTIME_DIR, "admin-bootstrap.txt");
const BACKEND_PID = path.join(RUNTIME_DIR, "backend.pid");
const DEV_PID = path.join(RUNTIME_DIR, "dev.pid");
const GUARD_PID = path.join(RUNTIME_DIR, "guard.pid");
const BACKEND_LOG = path.join(RUNTIME_DIR, "backend.log");
const DEV_LOG = path.join(RUNTIME_DIR, "dev.log");
const GUARD_LOG = path.join(RUNTIME_DIR, "guard.log");

const HELP = `Usage: lieshees <command> [options]

Commands:
  start       Build if needed, initialize runtime, and serve the dashboard/API on :${BACKEND_PORT}
  dev         Run the backend plus Next.js dev server on :${DEV_PORT}
  guard       Start Guard using the runtime snapshot after a policy is published
  build       Build Rust binaries and the dashboard static export
  status      Show running processes and URLs
  stop        Stop backend, dev server and Guard started by this CLI
  logs [name] Follow logs (backend, dev, or guard)

Options:
  --rebuild   Force Rust and dashboard rebuild (for start, dev, guard, build)

Environment:
  LIESHEES_HOME                Runtime directory (default: ~/.lieshees)
  LIESHEES_PORT                Backend/dashboard port (default: 8081)
  LIESHEES_DEV_PORT            Next dev port (default: 3000)
  LIESHEES_GUARD_PORT          Guard proxy port (default: 8080)
  LIESHEES_GUARD_STATUS_PORT   Guard status port (default: 9090)
  LIESHEES_ADMIN_USERNAME      First-run admin username (default: admin)
  LIESHEES_ADMIN_PASSWORD      First-run admin password (default: random)
  LIESHEES_PROFILE             debug (default) or release
  LIESHEES_OPEN=1              Open the dashboard URL in the browser (start/dev)
  LIESHEES_TELEMETRY=1         Enable local Guard request telemetry (start and guard)
`;

function die(message) {
  console.error(`Error: ${message}`);
  process.exit(1);
}

function log(message) {
  console.log(message);
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function chmodSafe(file, mode) {
  try {
    fs.chmodSync(file, mode);
  } catch {
    // Best effort on filesystems that do not support POSIX modes.
  }
}

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function commandExists(cmd) {
  const res = spawnSync(cmd, ["--version"], {
    cwd: ROOT,
    stdio: "ignore",
    shell: IS_WIN,
  });
  return res.status === 0;
}

function commandName(cmd) {
  return IS_WIN && cmd === "pnpm" ? "pnpm.cmd" : cmd;
}

function needCommand(cmd, hint) {
  if (!commandExists(commandName(cmd))) die(`'${cmd}' is required. ${hint}`);
}

function run(cmd, args, options = {}) {
  const res = spawnSync(commandName(cmd), args, {
    cwd: ROOT,
    stdio: options.stdio ?? "inherit",
    encoding: "utf8",
    shell: IS_WIN,
    ...options,
  });
  if (res.error) throw res.error;
  if (res.status !== 0) {
    throw new Error(`${cmd} ${args.join(" ")} exited with code ${res.status}`);
  }
  return res;
}

function readPid(file) {
  try {
    const raw = fs.readFileSync(file, "utf8").trim();
    if (!/^\d+$/.test(raw)) return null;
    const pid = Number(raw);
    return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
  } catch {
    return null;
  }
}

function isAlive(pid) {
  if (!pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function pidAlive(file) {
  return isAlive(readPid(file));
}

async function httpOk(url, timeoutMs = 2000) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const response = await fetch(url, { signal: controller.signal });
    return response.ok;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

function tailLines(file, lines = 25) {
  try {
    const content = fs.readFileSync(file, "utf8").trimEnd();
    if (!content) return "";
    return content.split(/\r?\n/).slice(-lines).join(os.EOL);
  } catch {
    return "";
  }
}

async function waitHttp(url, label, logFile, pidFile = null) {
  for (let i = 0; i < 60; i += 1) {
    if (await httpOk(url)) return;
    if (pidFile && fs.existsSync(pidFile)) {
      const pid = readPid(pidFile);
      if (!pid || !isAlive(pid)) break;
    }
    await sleep(500);
  }
  console.error(`Error: ${label} did not become ready at ${url}`);
  const tail = tailLines(logFile, 25);
  if (tail) console.error(`--- last ${label} log lines ---\n${tail}`);
  process.exit(1);
}

function buildRust() {
  needCommand("cargo", "Install Rust from https://rustup.rs");
  log(`Building Rust binaries (${PROFILE})...`);
  const args = PROFILE === "release" ? ["build", "--release", "--bins"] : ["build", "--bins"];
  run("cargo", args);
}

function buildDashboard() {
  needCommand("pnpm", "Install Node.js and pnpm from https://pnpm.io");
  if (!fs.existsSync(path.join(ROOT, "node_modules"))) {
    log("Installing dashboard dependencies...");
    run("pnpm", ["install"]);
  }
  log("Building dashboard...");
  run("pnpm", ["build"]);
}

function configObject() {
  return {
    bind: `127.0.0.1:${BACKEND_PORT}`,
    db_path: DB,
    snapshot_path: SNAPSHOT,
    master_key_path: MASTER_KEY,
    master_key_id: "k1",
    snapshot_ttl_secs: 600,
    snapshot_refresh_secs: 30,
    session_ttl_secs: 43200,
    login_max_failures: 5,
    login_window_secs: 900,
    secure_cookies: false,
    static_dir: OUTFILE,
    challenge_ttl_secs: 300,
    clearance_ttl_secs: 90,
    challenge_max_moves: 60,
    challenge_max_invalid_attempts: 5,
    challenge_issue_per_session: 10,
    challenge_issue_per_ip: 30,
    challenge_issue_window_secs: 60,
    challenge_cleanup_interval_secs: 60,
    ...(TELEMETRY_ENABLED && { telemetry_token_path: TELEMETRY_TOKEN }),
    challenge_exemptions: {
      extensions: [
        "css",
        "js",
        "mjs",
        "map",
        "png",
        "jpg",
        "jpeg",
        "gif",
        "webp",
        "avif",
        "svg",
        "ico",
        "woff",
        "woff2",
        "ttf",
        "otf",
        "eot",
        "mp4",
        "webm",
      ],
      paths: ["/favicon.ico", "/.well-known/acme-challenge/*"],
    },
  };
}

function guardConfigObject() {
  return {
    bind: `127.0.0.1:${GUARD_PORT}`,
    status_bind: `127.0.0.1:${GUARD_STATUS_PORT}`,
    snapshot_path: SNAPSHOT,
    max_body_bytes: 1048576,
    max_header_bytes: 16384,
    max_headers: 100,
    max_concurrent_requests: 512,
    max_connections: 2048,
    header_read_timeout_ms: 10000,
    upstream_timeout_ms: 15000,
    snapshot_poll_ms: 1000,
    shutdown_grace_ms: 10000,
    challenge_backend_url: `http://127.0.0.1:${BACKEND_PORT}`,
    challenge_frame_ancestors: [],
    ...(TELEMETRY_ENABLED && {
      telemetry_url: `http://127.0.0.1:${BACKEND_PORT}/internal/telemetry/events`,
      telemetry_token_path: TELEMETRY_TOKEN,
      telemetry_spool_path: TELEMETRY_SPOOL,
    }),
  };
}

function writeJson(file, value) {
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
  chmodSafe(file, 0o600);
}

function initRuntime() {
  ensureDir(RUNTIME_DIR);
  ensureDir(OUTFILE);
  chmodSafe(RUNTIME_DIR, 0o700);
  if (!fs.existsSync(MASTER_KEY) || fs.statSync(MASTER_KEY).size === 0) {
    fs.writeFileSync(MASTER_KEY, crypto.randomBytes(32));
  }
  chmodSafe(MASTER_KEY, 0o600);
  if (TELEMETRY_ENABLED && !fs.existsSync(TELEMETRY_TOKEN)) {
    fs.writeFileSync(TELEMETRY_TOKEN, crypto.randomBytes(32).toString("hex"), {
      mode: 0o600,
      flag: "wx",
    });
  }
  writeJson(CONFIG, configObject());
}

function dbHasAdmin() {
  if (!fs.existsSync(DB)) return false;
  const sqlite = spawnSync("sqlite3", [DB, "SELECT COUNT(*) FROM users;"], {
    encoding: "utf8",
  });
  if (sqlite.status === 0) {
    return Number.parseInt(sqlite.stdout.trim(), 10) > 0;
  }
  return fs.existsSync(ADMIN_FILE);
}

function randomPassword() {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
  const bytes = crypto.randomBytes(24);
  let out = "";
  for (let i = 0; i < 24; i += 1) out += chars[bytes[i] % chars.length];
  return out;
}

function ensureAdmin() {
  if (dbHasAdmin()) {
    log(`Using existing admin account in ${DB}`);
    return { created: false };
  }
  const password = process.env.LIESHEES_ADMIN_PASSWORD || randomPassword();
  if (password.length < 12) die("Admin password must be at least 12 characters.");
  log(`Creating admin user '${ADMIN_USERNAME}'...`);
  const res = spawnSync(
    BACKEND_BIN,
    ["create-admin", "--config", CONFIG, "--username", ADMIN_USERNAME],
    { input: `${password}\n`, encoding: "utf8" },
  );
  if (res.error) throw res.error;
  if (res.status !== 0) {
    throw new Error(res.stderr.trim() || `create-admin exited with code ${res.status}`);
  }
  const content = [
    "Lieshees admin credentials (keep private)",
    `Username: ${ADMIN_USERNAME}`,
    `Password: ${password}`,
    "",
    res.stdout.trim(),
    "",
  ].join("\n");
  fs.writeFileSync(ADMIN_FILE, content);
  chmodSafe(ADMIN_FILE, 0o600);
  return { created: true, password };
}

function printAdminNotice(admin) {
  if (!admin.created) return;
  log("");
  log("First-run admin created:");
  log(`  Username: ${ADMIN_USERNAME}`);
  log(`  Password: ${admin.password}`);
  log(`  TOTP secret and recovery codes: ${ADMIN_FILE}`);
  log(`  Keep ${ADMIN_FILE} private; secrets are shown only at creation.`);
}

function spawnDetached(command, args, logFile) {
  const fd = fs.openSync(logFile, "w");
  const child = spawn(commandName(command), args, {
    cwd: ROOT,
    detached: true,
    windowsHide: true,
    stdio: ["ignore", fd, fd],
  });
  child.unref();
  fs.closeSync(fd);
  if (!child.pid) throw new Error(`Failed to start ${command}`);
  return child.pid;
}

async function startBackend() {
  if (pidAlive(BACKEND_PID)) {
    log(`Backend already running (pid ${readPid(BACKEND_PID)}).`);
    return;
  }
  fs.rmSync(BACKEND_PID, { force: true });
  const pid = spawnDetached(BACKEND_BIN, ["serve", "--config", CONFIG], BACKEND_LOG);
  fs.writeFileSync(BACKEND_PID, `${pid}\n`);
  await waitHttp(
    `http://127.0.0.1:${BACKEND_PORT}/health/ready`,
    "Backend",
    BACKEND_LOG,
    BACKEND_PID,
  );
}

async function startDev() {
  if (pidAlive(DEV_PID)) {
    log(`Dashboard dev server already running (pid ${readPid(DEV_PID)}).`);
    return;
  }
  if (BACKEND_PORT !== "8081") {
    console.error(
      `Warning: Next dev proxies /api and /health to 127.0.0.1:8081; current backend port is ${BACKEND_PORT}.`,
    );
  }
  fs.rmSync(DEV_PID, { force: true });
  const pid = spawnDetached(
    "pnpm",
    ["exec", "next", "dev", "--port", DEV_PORT],
    DEV_LOG,
  );
  fs.writeFileSync(DEV_PID, `${pid}\n`);
  await waitHttp(`http://127.0.0.1:${DEV_PORT}/`, "Next dev server", DEV_LOG, DEV_PID);
}

async function startGuard() {
  if (!fs.existsSync(SNAPSHOT)) {
    die(
      `No Guard snapshot at ${SNAPSHOT}. Add and verify a domain, then publish a policy in the dashboard first.`,
    );
  }
  if (pidAlive(GUARD_PID)) {
    log(`Guard already running (pid ${readPid(GUARD_PID)}).`);
    return;
  }
  if (TELEMETRY_ENABLED && !fs.existsSync(TELEMETRY_TOKEN)) {
    die("Telemetry token missing. Start the backend with LIESHEES_TELEMETRY=1 first.");
  }
  writeJson(GUARD_CONFIG, guardConfigObject());
  fs.rmSync(GUARD_PID, { force: true });
  const pid = spawnDetached(GUARD_BIN, ["--config", GUARD_CONFIG], GUARD_LOG);
  fs.writeFileSync(GUARD_PID, `${pid}\n`);
  await waitHttp(
    `http://127.0.0.1:${GUARD_STATUS_PORT}/health/ready`,
    "Guard",
    GUARD_LOG,
    GUARD_PID,
  );
}

function killSignal(pid, signal, group = false) {
  try {
    if (group && !IS_WIN) process.kill(-pid, signal);
    else process.kill(pid, signal);
  } catch {
    if (group && !IS_WIN) {
      try {
        process.kill(pid, signal);
      } catch {
        // already gone
      }
    }
  }
}

async function stopPid(file, label) {
  if (!fs.existsSync(file)) return;
  const pid = readPid(file);
  if (pid && isAlive(pid)) {
    if (IS_WIN) {
      spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
    } else {
      killSignal(pid, "SIGTERM", true);
      const attempts = file === GUARD_PID ? 100 : 20;
      for (let i = 0; i < attempts && isAlive(pid); i += 1) await sleep(250);
      if (isAlive(pid)) killSignal(pid, "SIGKILL", true);
    }
    log(`Stopped ${label} (pid ${pid})`);
  }
  fs.rmSync(file, { force: true });
}

function openUrl(url) {
  if (!OPEN_BROWSER) return;
  try {
    let command;
    let args;
    if (IS_DARWIN) {
      command = "open";
      args = [url];
    } else if (IS_WIN) {
      command = "cmd";
      args = ["/c", "start", "", url];
    } else {
      command = "xdg-open";
      args = [url];
    }
    const child = spawn(command, args, { detached: true, stdio: "ignore" });
    child.unref();
  } catch {
    // Browser opening is best-effort.
  }
}

async function cmdStart(rebuild) {
  needCommand("cargo", "Install Rust from https://rustup.rs");
  needCommand("pnpm", "Install Node.js and pnpm from https://pnpm.io");
  if (rebuild || !fs.existsSync(BACKEND_BIN)) buildRust();
  if (rebuild || !fs.existsSync(path.join(OUTFILE, "index.html"))) buildDashboard();
  initRuntime();
  const admin = ensureAdmin();
  await startBackend();
  printAdminNotice(admin);
  const url = `http://127.0.0.1:${BACKEND_PORT}`;
  log("");
  log(`Lieshees is running: ${url}`);
  log(`Health: ${url}/health/ready`);
  log(`Logs: ${BACKEND_LOG}`);
  log("Stop: pnpm stop");
  openUrl(url);
}

async function cmdDev(rebuild) {
  needCommand("cargo", "Install Rust from https://rustup.rs");
  needCommand("pnpm", "Install Node.js and pnpm from https://pnpm.io");
  if (rebuild || !fs.existsSync(BACKEND_BIN)) buildRust();
  if (rebuild) buildDashboard();
  else ensureDir(OUTFILE);
  if (!fs.existsSync(path.join(ROOT, "node_modules"))) run("pnpm", ["install"]);
  initRuntime();
  const admin = ensureAdmin();
  const backendWasRunning = pidAlive(BACKEND_PID);
  await startBackend();
  try {
    await startDev();
  } catch (error) {
    if (!backendWasRunning) await stopPid(BACKEND_PID, "backend");
    throw error;
  }
  printAdminNotice(admin);
  const url = `http://127.0.0.1:${DEV_PORT}`;
  log("");
  log(`Lieshees dev is running: ${url}`);
  log(`Backend API: http://127.0.0.1:${BACKEND_PORT}`);
  log(`Logs: ${DEV_LOG} and ${BACKEND_LOG}`);
  log("Stop: pnpm stop");
  openUrl(url);
}

async function cmdGuard(rebuild) {
  needCommand("cargo", "Install Rust from https://rustup.rs");
  if (rebuild || !fs.existsSync(GUARD_BIN)) buildRust();
  ensureDir(RUNTIME_DIR);
  await startGuard();
  log(`Guard is running: http://127.0.0.1:${GUARD_PORT}`);
  log(`Status: http://127.0.0.1:${GUARD_STATUS_PORT}/health/ready`);
  log(`Logs: ${GUARD_LOG}`);
}

async function cmdBuild() {
  needCommand("cargo", "Install Rust from https://rustup.rs");
  needCommand("pnpm", "Install Node.js and pnpm from https://pnpm.io");
  buildRust();
  buildDashboard();
}

async function cmdStatus() {
  log(`Runtime: ${RUNTIME_DIR}`);
  if (pidAlive(BACKEND_PID)) {
    const pid = readPid(BACKEND_PID);
    log(`Backend: running (pid ${pid}) http://127.0.0.1:${BACKEND_PORT}`);
    const ready = await httpOk(`http://127.0.0.1:${BACKEND_PORT}/health/ready`);
    log(`  Health: ${ready ? "ready" : "not ready"}`);
  } else {
    log("Backend: stopped");
  }
  if (pidAlive(DEV_PID)) {
    log(`Dashboard dev: running (pid ${readPid(DEV_PID)}) http://127.0.0.1:${DEV_PORT}`);
  } else {
    log("Dashboard dev: stopped");
  }
  if (pidAlive(GUARD_PID)) {
    log(`Guard: running (pid ${readPid(GUARD_PID)}) http://127.0.0.1:${GUARD_PORT}`);
  } else {
    log("Guard: stopped");
  }
}

async function cmdStop() {
  const files = [DEV_PID, GUARD_PID, BACKEND_PID];
  const found = files.some((file) => fs.existsSync(file));
  await stopPid(DEV_PID, "dashboard dev");
  await stopPid(GUARD_PID, "Guard");
  await stopPid(BACKEND_PID, "backend");
  if (!found) log(`No Lieshees processes running in ${RUNTIME_DIR}.`);
}

function cmdLogs(name = "backend") {
  const files = { backend: BACKEND_LOG, dev: DEV_LOG, guard: GUARD_LOG };
  const file = files[name];
  if (!file) die(`Unknown log '${name}' (use backend, dev, or guard).`);
  if (!fs.existsSync(file)) die(`Log file not found: ${file}`);
  const initial = tailLines(file, 100);
  if (initial) log(initial);
  let offset = fs.statSync(file).size;
  const timer = setInterval(() => {
    try {
      const size = fs.statSync(file).size;
      if (size < offset) offset = 0;
      if (size > offset) {
        const fd = fs.openSync(file, "r");
        const buffer = Buffer.alloc(size - offset);
        fs.readSync(fd, buffer, 0, buffer.length, offset);
        fs.closeSync(fd);
        offset = size;
        const text = buffer.toString("utf8").trimEnd();
        if (text) log(text);
      }
    } catch {
      // Keep following if the file rotates.
    }
  }, 500);
  const stop = () => {
    clearInterval(timer);
    process.exit(0);
  };
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
}

async function main() {
  let args = process.argv.slice(2);
  const command = args.shift() || "start";

  if (command === "help" || command === "--help" || command === "-h") {
    log(HELP);
    return;
  }
  if (command === "logs") {
    cmdLogs(args[0] || "backend");
    return;
  }

  let rebuild = false;
  for (const arg of args) {
    if (arg === "--rebuild") rebuild = true;
    else if (arg === "-h" || arg === "--help") {
      log(HELP);
      return;
    } else {
      die(`Unknown option: ${arg}`);
    }
  }

  switch (command) {
    case "start":
      await cmdStart(rebuild);
      break;
    case "dev":
      await cmdDev(rebuild);
      break;
    case "guard":
      await cmdGuard(rebuild);
      break;
    case "build":
      await cmdBuild();
      break;
    case "status":
      await cmdStatus();
      break;
    case "stop":
      await cmdStop();
      break;
    default:
      console.error(HELP);
      die(`Unknown command: ${command}`);
  }
}

main().catch((error) => {
  console.error(`Error: ${error?.message || error}`);
  process.exit(1);
});
