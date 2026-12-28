import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const CLI = path.join(ROOT, "bin", "lieshees.mjs");

function runCli(args, env = {}) {
  return spawnSync(process.execPath, [CLI, ...args], {
    cwd: ROOT,
    env: { ...process.env, ...env },
    encoding: "utf8",
    timeout: 180000,
  });
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

test("help prints usage", () => {
  const result = runCli(["help"]);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Usage: lieshees/);
  assert.match(result.stdout, /LIESHEES_HOME/);
});

test("unknown commands fail clearly", () => {
  const result = runCli(["does-not-exist"]);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unknown command: does-not-exist/);
});

test("start, status, and stop work against an isolated runtime", async () => {
  const runtime = fs.mkdtempSync(path.join(os.tmpdir(), "lieshees-cli-"));
  const port = await freePort();
  const guardPort = await freePort();
  const statusPort = await freePort();
  const env = {
    LIESHEES_HOME: runtime,
    LIESHEES_PORT: String(port),
    LIESHEES_GUARD_PORT: String(guardPort),
    LIESHEES_GUARD_STATUS_PORT: String(statusPort),
    LIESHEES_ADMIN_USERNAME: "admin",
    LIESHEES_ADMIN_PASSWORD: "test-admin-password-123",
    LIESHEES_TELEMETRY: "1",
  };
  try {
    const started = runCli(["start"], env);
    assert.equal(started.status, 0, `${started.stdout}\n${started.stderr}`);
    assert.ok(fs.existsSync(path.join(runtime, "config.json")));
    assert.ok(fs.existsSync(path.join(runtime, "master.key")));
    assert.ok(fs.existsSync(path.join(runtime, "admin-bootstrap.txt")));
    assert.ok(fs.existsSync(path.join(runtime, "backend.pid")));
    assert.doesNotMatch(`${started.stdout}\n${started.stderr}`, /test-admin-password-123/);
    assert.match(
      fs.readFileSync(path.join(runtime, "admin-bootstrap.txt"), "utf8"),
      /Password: test-admin-password-123/,
    );
    const tokenPath = path.join(runtime, "telemetry.token");
    assert.match(fs.readFileSync(tokenPath, "utf8"), /^[a-f0-9]{64}$/);
    assert.equal(JSON.parse(fs.readFileSync(path.join(runtime, "config.json"), "utf8")).telemetry_token_path, tokenPath);
    if (process.platform !== "win32") {
      assert.equal(fs.statSync(tokenPath).mode & 0o777, 0o600);
      assert.equal(fs.statSync(path.join(runtime, "master.key")).mode & 0o777, 0o600);
      assert.equal(
        fs.statSync(path.join(runtime, "admin-bootstrap.txt")).mode & 0o777,
        0o600,
      );
    }

    const health = await fetch(`http://127.0.0.1:${port}/health/ready`);
    assert.equal(health.status, 200);
    assert.equal((await health.json()).status, "ready");

    fs.copyFileSync(path.join(ROOT, "examples", "snapshot.json"), path.join(runtime, "snapshot.json"));
    const guard = runCli(["guard"], env);
    assert.equal(guard.status, 0, `${guard.stdout}\n${guard.stderr}`);
    const guardConfig = JSON.parse(fs.readFileSync(path.join(runtime, "guard.json"), "utf8"));
    assert.equal(guardConfig.telemetry_spool_path, path.join(runtime, "telemetry-spool.sqlite3"));

    const status = runCli(["status"], env);
    assert.equal(status.status, 0, status.stderr);
    assert.match(status.stdout, /Backend: running/);
    assert.match(status.stdout, /Health: ready/);

    const stopped = runCli(["stop"], env);
    assert.equal(stopped.status, 0, stopped.stderr);
    assert.match(stopped.stdout, /Stopped backend/);
    assert.match(stopped.stdout, /Stopped Guard/);
    assert.equal(fs.existsSync(path.join(runtime, "backend.pid")), false);
    assert.equal(fs.existsSync(path.join(runtime, "guard.pid")), false);
    await assert.rejects(fetch(`http://127.0.0.1:${port}/health/ready`));
  } finally {
    runCli(["stop"], env);
    fs.rmSync(runtime, { recursive: true, force: true });
  }
});
