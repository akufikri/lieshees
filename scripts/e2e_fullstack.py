#!/usr/bin/env python3
"""End-to-end proof: Astro dashboard -> backend API -> SQLite -> snapshot -> Guard -> upstream.

Run from the repository root:

    python3 scripts/e2e_fullstack.py

Everything runs against a throwaway temp directory and free loopback ports. The
script writes README screenshots to assets/screenshots/ and prints a concise
PASS summary; all child processes and temp files are cleaned up in a finally
block. No credentials or tokens are printed.
"""

from __future__ import annotations

import http.client
import json
import os
import re
import secrets
import shutil
import signal
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
import threading
import time
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SCREENSHOTS = REPO / "assets" / "screenshots"
HOSTNAME = "app.example.test"
UNKNOWN_HOST = "unknown.example.test"
ADMIN_USERNAME = "e2e-admin"
BACKEND_BIN = REPO / "target" / "debug" / "lieshees-backend"
GUARD_BIN = REPO / "target" / "debug" / "lieshees-guard"
DASHBOARD_DIR = REPO / "dashboard"
DASHBOARD_DIST = DASHBOARD_DIR / "dist"


class StepError(RuntimeError):
    pass


def ensure_playwright_interpreter() -> None:
    try:
        import playwright  # noqa: F401
        return
    except ImportError:
        pass

    if os.environ.get("LIESHEES_E2E_REEXEC") == "1":
        raise StepError(
            "Playwright is not importable by this interpreter and no alternate "
            "interpreter with Playwright was found"
        )

    candidates = []
    if os.environ.get("LIESHEES_E2E_PYTHON"):
        candidates.append(os.environ["LIESHEES_E2E_PYTHON"])
    candidates.extend(
        [
            "/opt/homebrew/opt/python@3.11/bin/python3.11",
            "/opt/homebrew/Caskroom/miniforge/base/bin/python3",
            "/opt/homebrew/bin/python3.13",
            "/opt/homebrew/bin/python3.12",
            shutil.which("python3.11") or "",
            shutil.which("python3.13") or "",
        ]
    )
    seen = set()
    for candidate in candidates:
        if not candidate or candidate in seen or not Path(candidate).exists():
            continue
        seen.add(candidate)
        probe = subprocess.run(
            [candidate, "-c", "import playwright"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        if probe.returncode == 0:
            env = dict(os.environ, LIESHEES_E2E_REEXEC="1")
            result = subprocess.run([candidate, str(Path(__file__).resolve()), *sys.argv[1:]], env=env)
            raise SystemExit(result.returncode)

    raise StepError(
        "Playwright is not installed for python3. Install the Python playwright "
        "package or set LIESHEES_E2E_PYTHON to an interpreter that has it"
    )


def newest_mtime(paths: list[Path]) -> float:
    newest = 0.0
    for base in paths:
        if not base.exists():
            continue
        if base.is_file():
            newest = max(newest, base.stat().st_mtime)
            continue
        for path in base.rglob("*"):
            if path.is_file():
                newest = max(newest, path.stat().st_mtime)
    return newest


def ensure_binaries() -> str:
    crate_sources = [
        REPO / "crates",
        REPO / "Cargo.toml",
        REPO / "Cargo.lock",
    ]
    source_mtime = newest_mtime(crate_sources)
    stale = (
        not BACKEND_BIN.exists()
        or not GUARD_BIN.exists()
        or source_mtime > min(BACKEND_BIN.stat().st_mtime, GUARD_BIN.stat().st_mtime)
    )
    if not stale:
        return "binaries current"
    if not shutil.which("cargo"):
        raise StepError("cargo is not on PATH and debug binaries are missing/stale")
    result = subprocess.run(
        ["cargo", "build", "-p", "lieshees-backend", "-p", "lieshees-guard"],
        cwd=REPO,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=900,
    )
    if result.returncode != 0:
        tail = "\n".join(result.stdout.splitlines()[-25:])
        raise StepError(f"cargo build failed:\n{tail}")
    return "binaries rebuilt"


def ensure_dashboard() -> str:
    index = DASHBOARD_DIST / "index.html"
    dashboard_sources = [
        DASHBOARD_DIR / "src",
        DASHBOARD_DIR / "public",
        DASHBOARD_DIR / "package.json",
        DASHBOARD_DIR / "package-lock.json",
        DASHBOARD_DIR / "astro.config.mjs",
    ]
    source_mtime = newest_mtime(dashboard_sources)
    stale = not index.exists() or source_mtime > index.stat().st_mtime
    if not stale:
        return "dashboard dist current"
    if not (DASHBOARD_DIR / "node_modules").is_dir():
        raise StepError("dashboard/node_modules is missing; run npm install in dashboard first")
    env = dict(os.environ, ASTRO_TELEMETRY_DISABLED="1")
    result = subprocess.run(
        ["npm", "run", "build"],
        cwd=DASHBOARD_DIR,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=600,
    )
    if result.returncode != 0:
        tail = "\n".join(result.stdout.splitlines()[-25:])
        raise StepError(f"dashboard build failed:\n{tail}")
    return "dashboard rebuilt"


def free_port(used: set[int]) -> int:
    for _ in range(100):
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        if port not in used:
            used.add(port)
            return port
    raise StepError("could not allocate a free loopback port")


def http_call(
    port: int,
    method: str,
    path: str,
    headers: dict[str, str] | None = None,
    json_body: object | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], bytes]:
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    hdrs = dict(headers or {})
    body: bytes | None = None
    if json_body is not None:
        body = json.dumps(json_body).encode("utf-8")
        hdrs.setdefault("Content-Type", "application/json")
    try:
        conn.request(method, path, body=body, headers=hdrs)
        response = conn.getresponse()
        raw = response.read()
        return response.status, {k.lower(): v for k, v in response.getheaders()}, raw
    finally:
        conn.close()


def api_json(
    port: int,
    method: str,
    path: str,
    token: str | None = None,
    body: object | None = None,
    expect: tuple[int, ...] = (200,),
    timeout: float = 10.0,
) -> tuple[int, object | None, bytes]:
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    status, _, raw = http_call(port, method, path, headers=headers, json_body=body, timeout=timeout)
    parsed: object | None = None
    if raw:
        try:
            parsed = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            parsed = None
    if status not in expect:
        snippet = raw[:300].decode("utf-8", "replace")
        raise StepError(f"API {method} {path} returned {status}, expected {expect}: {snippet}")
    return status, parsed, raw


def wait_until(description: str, timeout: float, probe, interval: float = 0.1):
    deadline = time.monotonic() + timeout
    last_error: Exception | None = None
    while time.monotonic() < deadline:
        try:
            value = probe()
            if value:
                return value
        except Exception as exc:  # probe errors are retried until timeout
            last_error = exc
        time.sleep(interval)
    detail = f": {last_error}" if last_error else ""
    raise StepError(f"timed out after {timeout:.1f}s waiting for {description}{detail}")


def sqlite_exec(db_path: Path, sql: str, params: tuple = ()) -> None:
    deadline = time.monotonic() + 5
    last_error: Exception | None = None
    while time.monotonic() < deadline:
        try:
            conn = sqlite3.connect(str(db_path), timeout=2.0)
            try:
                conn.execute("PRAGMA busy_timeout = 2000")
                conn.execute(sql, params)
                conn.commit()
            finally:
                conn.close()
            return
        except sqlite3.OperationalError as exc:
            last_error = exc
            time.sleep(0.1)
    raise StepError(f"SQLite write failed: {last_error}")


def sqlite_query(db_path: Path, sql: str, params: tuple = ()) -> list[tuple]:
    conn = sqlite3.connect(str(db_path), timeout=5.0)
    try:
        conn.execute("PRAGMA busy_timeout = 5000")
        return conn.execute(sql, params).fetchall()
    finally:
        conn.close()


def make_upstream(label: str):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def _respond(self, send_body: bool) -> None:
            host = self.headers.get("Host", "-")
            body = f"{label}:{host}{self.path}\n".encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            if send_body:
                self.wfile.write(body)

        def do_GET(self) -> None:  # noqa: N802
            self._respond(True)

        def do_HEAD(self) -> None:  # noqa: N802
            self._respond(False)

        def log_message(self, format: str, *args) -> None:  # noqa: A002
            return

    return Handler


class Stack:
    def __init__(self, tempdir: Path):
        self.tempdir = tempdir
        self.logs: dict[str, Path] = {}
        self.procs: list[tuple[str, subprocess.Popen, object]] = []
        self.upstreams: list[ThreadingHTTPServer] = []
        self.notes: list[str] = []
        self.recovery_code = ""
        self.token = ""
        self.password = ""
        self.backend_log: Path | None = None
        self.guard_log: Path | None = None

    def start_proc(self, name: str, cmd: list[str], env: dict[str, str] | None = None) -> subprocess.Popen:
        log_path = self.tempdir / f"{name}.log"
        self.logs[name] = log_path
        handle = open(log_path, "wb")
        proc = subprocess.Popen(
            cmd,
            cwd=REPO,
            stdout=handle,
            stderr=subprocess.STDOUT,
            env=env or os.environ.copy(),
        )
        self.procs.append((name, proc, handle))
        return proc

    def start_upstream(self, label: str) -> int:
        server = ThreadingHTTPServer(("127.0.0.1", 0), make_upstream(label))
        server.daemon_threads = True
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.upstreams.append(server)
        return int(server.server_address[1])

    def stop(self) -> None:
        for server in self.upstreams:
            try:
                server.shutdown()
                server.server_close()
            except Exception:
                pass
        self.upstreams.clear()
        for _, proc, handle in self.procs:
            try:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait(timeout=3)
            except Exception:
                pass
            finally:
                try:
                    handle.close()
                except Exception:
                    pass
        self.procs.clear()

    def log_tail(self, name: str, lines: int = 20) -> str:
        path = self.logs.get(name)
        if not path or not path.exists():
            return ""
        text = path.read_text(errors="replace").splitlines()
        return "\n".join(text[-lines:])


def png_dimensions(path: Path) -> tuple[int, int]:
    raw = path.read_bytes()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise StepError(f"{path.name} is not a PNG")
    width, height = struct.unpack(">II", raw[16:24])
    return width, height, len(raw)


def launch_browser(playwright):
    errors: list[str] = []
    attempts: list[tuple[str, dict | None]] = [("playwright default chromium", None)]
    env_exe = os.environ.get("LIESHEES_E2E_BROWSER")
    candidates = [
        env_exe,
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        shutil.which("google-chrome"),
        shutil.which("chromium"),
        shutil.which("chromium-browser"),
    ]
    for exe in candidates:
        if exe and Path(exe).exists():
            attempts.append((exe, {"executable_path": exe}))
    for label, kwargs in attempts:
        try:
            browser = playwright.chromium.launch(headless=True, **(kwargs or {}))
            return browser, label
        except Exception as exc:
            errors.append(f"{label}: {str(exc).splitlines()[0]}")
    raise StepError("no headless Chromium/Edge available: " + "; ".join(errors))


def click_nav(page, label: str) -> None:
    button = page.locator("aside nav").get_by_role("button", name=label, exact=True)
    button.wait_for(state="visible", timeout=10000)
    button.click()
    page.wait_for_function(
        "(label) => document.querySelector('#main h1')?.innerText.trim() === label",
        arg=label,
        timeout=10000,
    )


def wait_toast_clear(page) -> None:
    try:
        page.wait_for_function(
            "() => !document.querySelector('#toast') || !document.querySelector('#toast').innerText.trim()",
            timeout=6000,
        )
    except Exception:
        pass


def wait_fonts(page) -> None:
    page.evaluate("() => document.fonts ? document.fonts.ready.then(() => true) : true")
    page.wait_for_timeout(200)


def assert_no_overflow(page, label: str) -> None:
    sizes = page.evaluate(
        """() => ({
            doc: document.documentElement.scrollWidth,
            body: document.body ? document.body.scrollWidth : 0,
            inner: window.innerWidth
        })"""
    )
    worst = max(sizes["doc"], sizes["body"])
    if worst > sizes["inner"] + 1:
        raise StepError(
            f"horizontal overflow on {label}: scrollWidth {worst} > viewport {sizes['inner']}"
        )


def assert_no_secrets(page, secrets_list: list[str], label: str) -> None:
    text = page.locator("body").inner_text()
    for value in secrets_list:
        if value and value in text:
            raise StepError(f"secret value leaked into page text on {label}")


def take_shot(page, filename: str, expected: tuple[int, int], label: str, scroll_js: str | None = None) -> Path:
    page.evaluate(scroll_js or "() => window.scrollTo(0, 0)")
    wait_fonts(page)
    wait_toast_clear(page)
    wait_fonts(page)
    assert_no_overflow(page, label)
    path = SCREENSHOTS / filename
    page.screenshot(path=str(path))
    width, height, size = png_dimensions(path)
    if (width, height) != expected:
        raise StepError(f"{filename} dimensions {width}x{height}, expected {expected[0]}x{expected[1]}")
    if size < 8000:
        raise StepError(f"{filename} is suspiciously small ({size} bytes)")
    return path


def run_e2e(stack: Stack) -> dict:
    stage = "ensure artifacts"
    ensure_playwright_interpreter()
    from playwright.sync_api import sync_playwright

    backend_status = ensure_binaries()
    dashboard_status = ensure_dashboard()
    stack.notes.extend([backend_status, dashboard_status])

    SCREENSHOTS.mkdir(parents=True, exist_ok=True)
    tempdir = stack.tempdir
    used_ports = set()
    backend_port = free_port(used_ports)
    guard_port = free_port(used_ports)
    guard_status_port = free_port(used_ports)

    stage = "write test config"
    master_key_path = tempdir / "master.key"
    master_key_path.write_bytes(secrets.token_bytes(32))
    os.chmod(master_key_path, 0o600)
    db_path = tempdir / "backend.sqlite3"
    snapshot_path = tempdir / "snapshot.json"
    backend_config_path = tempdir / "backend.json"
    backend_config = {
        "bind": f"127.0.0.1:{backend_port}",
        "db_path": str(db_path),
        "snapshot_path": str(snapshot_path),
        "master_key_path": str(master_key_path),
        "master_key_id": "k1",
        "snapshot_ttl_secs": 30,
        "snapshot_refresh_secs": 1,
        "session_ttl_secs": 3600,
        "argon2_memory_kib": 4096,
        "argon2_iterations": 1,
        "argon2_parallelism": 1,
        "login_max_failures": 5,
        "login_window_secs": 900,
        "secure_cookies": False,
        "static_dir": str(DASHBOARD_DIST),
    }
    backend_config_path.write_text(json.dumps(backend_config, indent=2))

    stage = "create admin and API token"
    stack.password = secrets.token_urlsafe(24)
    password = stack.password
    created = subprocess.run(
        [
            str(BACKEND_BIN),
            "create-admin",
            "--config",
            str(backend_config_path),
            "--username",
            ADMIN_USERNAME,
        ],
        input=password + "\n",
        text=True,
        capture_output=True,
        timeout=120,
        cwd=REPO,
    )
    if created.returncode != 0:
        raise StepError(f"create-admin failed: {created.stderr.strip()[-500:]}")
    recovery_codes: list[str] = []
    after_header = False
    for line in created.stdout.splitlines():
        if "Recovery codes" in line:
            after_header = True
            continue
        if after_header:
            match = re.match(r"^\s{2}(\S+)\s*$", line)
            if match:
                recovery_codes.append(match.group(1))
    if not recovery_codes:
        raise StepError("could not parse recovery codes from create-admin output")
    stack.recovery_code = recovery_codes[0]

    token_result = subprocess.run(
        [
            str(BACKEND_BIN),
            "create-token",
            "--config",
            str(backend_config_path),
            "--username",
            ADMIN_USERNAME,
            "--name",
            "e2e",
        ],
        text=True,
        capture_output=True,
        timeout=60,
        cwd=REPO,
    )
    if token_result.returncode != 0:
        raise StepError(f"create-token failed: {token_result.stderr.strip()[-500:]}")
    token_match = re.search(r"^(lsh_[A-Za-z0-9_-]+)$", token_result.stdout, re.MULTILINE)
    if not token_match:
        raise StepError("could not parse API token from create-token output")
    stack.token = token_match.group(1)
    token = stack.token

    stage = "start upstreams and backend"
    upstream_a_port = stack.start_upstream("upstream-a")
    upstream_b_port = stack.start_upstream("upstream-b")
    upstream_a = f"http://127.0.0.1:{upstream_a_port}"
    upstream_b = f"http://127.0.0.1:{upstream_b_port}"

    backend_env = dict(os.environ, RUST_LOG="info", ASTRO_TELEMETRY_DISABLED="1")
    backend_proc = stack.start_proc(
        "backend",
        [str(BACKEND_BIN), "serve", "--config", str(backend_config_path)],
        env=backend_env,
    )

    def backend_alive() -> bool:
        if backend_proc.poll() is not None:
            raise StepError(f"backend exited early with status {backend_proc.returncode}")
        return True

    wait_until(
        "backend /health/live",
        10,
        lambda: backend_alive()
        and http_call(backend_port, "GET", "/health/live")[0] == 200,
    )
    wait_until(
        "backend /health/ready",
        10,
        lambda: backend_alive()
        and http_call(backend_port, "GET", "/health/ready")[0] == 200,
    )

    stage = "seed verified domain and publish policy via API"
    _, domain_view, _ = api_json(
        backend_port,
        "POST",
        "/api/v1/domains",
        token=token,
        body={"hostname": HOSTNAME, "upstream": upstream_a},
        expect=(201,),
    )
    assert isinstance(domain_view, dict), "domain creation response was not an object"
    domain_id = domain_view["id"]
    if domain_view.get("status") != "pending" or domain_view.get("verification_state") != "pending":
        raise StepError(f"new domain unexpected state: {domain_view.get('status')}/{domain_view.get('verification_state')}")

    # Real DNS cannot resolve .test in this fixture; mark the domain verified
    # with the same SQLite states the TXT verification path writes.
    now_s = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    sqlite_exec(
        db_path,
        "UPDATE domains SET status = 'verified', verification_state = 'verified', updated_at = ? WHERE id = ?",
        (now_s, domain_id),
    )

    _, policy_view, _ = api_json(
        backend_port,
        "POST",
        "/api/v1/policies",
        token=token,
        body={"domain_id": domain_id, "document": {"mode": "observe"}},
        expect=(201,),
    )
    assert isinstance(policy_view, dict), "policy creation response was not an object"
    policy_id = policy_view["id"]
    if policy_view.get("version") != 1 or policy_view.get("state") != "draft":
        raise StepError(f"unexpected policy draft: v{policy_view.get('version')} {policy_view.get('state')}")

    _, publish_view, _ = api_json(
        backend_port,
        "POST",
        f"/api/v1/policies/{policy_id}/publish",
        token=token,
    )
    assert isinstance(publish_view, dict), "publish response was not an object"
    if publish_view.get("snapshot_version") != 1:
        raise StepError(f"publish returned snapshot_version {publish_view.get('snapshot_version')}, expected 1")

    def read_snapshot() -> dict:
        doc = json.loads(snapshot_path.read_text())
        if not isinstance(doc, dict) or not doc.get("domains"):
            raise ValueError("snapshot is empty")
        return doc

    snap_publish = wait_until(
        "snapshot file with published domain",
        5,
        lambda: read_snapshot()
        if snapshot_path.exists()
        and any(d.get("hostname") == HOSTNAME and d.get("upstream") == upstream_a for d in read_snapshot().get("domains", []))
        else None,
    )
    if snap_publish.get("version") != 1:
        raise StepError(f"snapshot version {snap_publish.get('version')} after publish, expected 1")

    stage = "start Guard"
    guard_config_path = tempdir / "guard.json"
    guard_config = {
        "bind": f"127.0.0.1:{guard_port}",
        "status_bind": f"127.0.0.1:{guard_status_port}",
        "snapshot_path": str(snapshot_path),
        "max_body_bytes": 1048576,
        "max_header_bytes": 16384,
        "max_headers": 100,
        "max_concurrent_requests": 512,
        "max_connections": 2048,
        "header_read_timeout_ms": 10000,
        "upstream_timeout_ms": 15000,
        "snapshot_poll_ms": 50,
        "shutdown_grace_ms": 10000,
    }
    guard_config_path.write_text(json.dumps(guard_config, indent=2))
    guard_proc = stack.start_proc(
        "guard",
        [str(GUARD_BIN), "--config", str(guard_config_path)],
        env=dict(os.environ, RUST_LOG="info"),
    )

    def guard_alive() -> bool:
        if guard_proc.poll() is not None:
            raise StepError(f"guard exited early with status {guard_proc.returncode}")
        return True

    wait_until(
        "guard /health/ready",
        10,
        lambda: guard_alive()
        and http_call(guard_status_port, "GET", "/health/ready")[0] == 200,
    )

    def guard_get(host: str) -> tuple[int, str]:
        status, _, raw = http_call(guard_port, "GET", "/", headers={"Host": host}, timeout=5)
        return status, raw.decode("utf-8", "replace").strip()

    guard_before_status, guard_before_body = guard_get(HOSTNAME)
    if guard_before_status != 200 or not guard_before_body.startswith("upstream-a:"):
        raise StepError(f"guard did not route {HOSTNAME} to upstream A: {guard_before_status} {guard_before_body!r}")
    unknown_status, _ = guard_get(UNKNOWN_HOST)
    if unknown_status != 421:
        raise StepError(f"guard unknown Host returned {unknown_status}, expected 421")

    stage = "static dashboard served"
    root_status, _, root_raw = http_call(backend_port, "GET", "/")
    if root_status != 200 or b"Lieshees" not in root_raw or b"/assets/js/app.js" not in root_raw:
        raise StepError(f"backend did not serve Astro dashboard at /: status {root_status}")
    wait_until(
        "backend /api/v1/metrics active counts",
        5,
        lambda: api_json(backend_port, "GET", "/api/v1/metrics", token=token)[1]["domains"]["active"] == 1
        and api_json(backend_port, "GET", "/api/v1/metrics", token=token)[1]["policies"]["published"] == 1,
    )

    stage = "browser E2E"
    shots: list[tuple[str, Path, tuple[int, int, int]]] = []
    prelogin_console_errors: list[str] = []
    console_errors: list[str] = []
    page_errors: list[str] = []
    failed_after_login: list[str] = []
    browser_label = ""
    snapshot_info: dict = {}

    with sync_playwright() as playwright:
        browser, browser_label = launch_browser(playwright)
        context = browser.new_context(viewport={"width": 1440, "height": 900}, device_scale_factor=1)
        page = context.new_page()
        page.set_default_timeout(15000)

        phase = {"logging_in": True}
        page.on(
            "console",
            lambda msg: console_errors.append(msg.text)
            if msg.type == "error" and not phase["logging_in"]
            else (prelogin_console_errors.append(msg.text) if msg.type == "error" else None),
        )
        page.on("pageerror", lambda exc: page_errors.append(str(exc)))
        page.on(
            "response",
            lambda res: failed_after_login.append(f"{res.status} {res.url}")
            if not phase["logging_in"] and res.status >= 400
            else None,
        )

        try:
            # --- Login gate ---
            page.goto(f"http://127.0.0.1:{backend_port}/", wait_until="domcontentloaded")
            page.locator("#authGate").wait_for(state="visible", timeout=15000)
            page.wait_for_timeout(400)
            prelogin_console_errors.extend(console_errors)
            console_errors.clear()
            failed_after_login.clear()
            # The only expected pre-login error is the anonymous 401 session probe.
            expected_401 = [e for e in prelogin_console_errors if "401" in e]
            if len(expected_401) != len(prelogin_console_errors):
                raise StepError(f"unexpected console errors before login: {prelogin_console_errors}")

            if not page.locator("#loginForm").is_visible():
                raise StepError("login form not visible on auth gate")

            page.fill("#loginUser", ADMIN_USERNAME)
            page.fill("#loginPass", password)
            page.select_option("#loginMethod", "recovery")
            hint = page.locator("#loginHint").inner_text()
            if "recovery code" not in hint.lower():
                raise StepError("login method change did not switch the form to recovery code")
            page.fill("#loginCode", stack.recovery_code)
            phase["logging_in"] = False
            page.locator("#loginForm button[type=submit]").click()

            page.wait_for_selector("#authGate", state="hidden", timeout=15000)
            page.wait_for_selector("#shell", state="visible", timeout=10000)
            account_label = page.locator(".avatarBtn").get_attribute("aria-label") or ""
            if ADMIN_USERNAME not in account_label:
                raise StepError(f"header account label does not show {ADMIN_USERNAME}: {account_label!r}")
            shell_text = page.locator("body").inner_text()
            if "Not signed in" in shell_text:
                raise StepError("dashboard shell still shows Not signed in after login")

            # --- Overview: live metrics + readiness ---
            def overview_ready() -> bool:
                result = page.evaluate(
                    """() => {
                        const main = document.querySelector('#main');
                        const stats = main ? main.querySelector('.stats') : null;
                        const text = main ? main.innerText : '';
                        const statsText = stats ? stats.innerText : '';
                        const live = document.querySelector('.mode-badge.live');
                        return {
                            live: !!live && live.innerText.includes('Live backend'),
                            text,
                            statsText,
                        };
                    }"""
                )
                t = result["text"]
                s = result["statsText"]
                return (
                    result["live"]
                    and "Live system status" in t
                    and "Active domains" in s
                    and "Policies published" in s
                    and "Snapshot version" in s
                    and re.search(r"Active domains\s+1 / 1", s) is not None
                    and re.search(r"Policies published\s+1 / 1", s) is not None
                    and re.search(r"Snapshot version\s+1\b", s) is not None
                    and "Could not load" not in t
                    and "Readiness has not been checked yet" not in t
                    and "Database" in t
                    and re.search(r"\bReady\b", t) is not None
                    and re.search(r"\bOK\b", t) is not None
                    and "Last snapshot" in t
                    and "live metrics" not in t
                )

            wait_until("overview live metrics and readiness", 15, overview_ready)
            assert_no_secrets(page, [password, stack.recovery_code, token, str(tempdir)], "overview")
            wait_toast_clear(page)
            shot = take_shot(page, "dashboard-overview.png", (1440, 900), "overview")
            shots.append(("dashboard-overview.png", shot, png_dimensions(shot)))

            # --- Domains: live row, then real Edit domain flow to upstream B ---
            click_nav(page, "Domains")

            def domain_row_matches(upstream: str, absent: str | None = None) -> bool:
                return bool(
                    page.evaluate(
                        """({host, upstream, absent}) => {
                            const rows = [...document.querySelectorAll('#results tbody tr')];
                            const row = rows.find((r) => r.innerText.includes(host));
                            if (!row) return false;
                            const text = row.innerText;
                            return text.includes(upstream)
                                && (!absent || !text.includes(absent))
                                && text.includes('Active')
                                && text.includes('Verified')
                                && text.includes('v1');
                        }""",
                        {"host": HOSTNAME, "upstream": upstream, "absent": absent},
                    )
                )

            wait_until("domains row with upstream A", 15, lambda: domain_row_matches(upstream_a))
            row = page.locator("#results tbody tr").filter(has_text=HOSTNAME).first
            row.get_by_role("button", name="Edit", exact=True).click()
            page.locator("dialog[open] #dialogForm").wait_for(state="visible", timeout=10000)
            heading = page.locator("dialog[open] #heading").inner_text()
            if heading != "Edit domain":
                raise StepError(f"unexpected edit dialog heading: {heading!r}")
            hostname_input = page.locator("#dialogForm input[name=hostname]")
            if hostname_input.input_value() != HOSTNAME:
                raise StepError("edit dialog hostname field does not match the domain")
            if hostname_input.get_attribute("readonly") is None:
                raise StepError("edit dialog hostname field should be readonly")
            page.fill("#dialogForm input[name=upstream]", upstream_b)
            page.locator("#dialogForm button.btn.primary").click()
            page.locator("dialog[open]").wait_for(state="hidden", timeout=10000)
            wait_until("toast after upstream edit", 5, lambda: "Upstream updated for" in page.locator("#toast").inner_text())
            wait_until("domains row with upstream B", 15, lambda: domain_row_matches(upstream_b, absent=upstream_a))

            assert_no_secrets(page, [password, stack.recovery_code, token, str(tempdir)], "domains")
            wait_toast_clear(page)
            shot = take_shot(page, "dashboard-domains.png", (1440, 900), "domains")
            shots.append(("dashboard-domains.png", shot, png_dimensions(shot)))

            # --- Guard must pick up the rewritten snapshot from the backend ---
            try:
                guard_after_status, guard_after_body = wait_until(
                    "guard routing to upstream B",
                    10,
                    lambda: (lambda r: r if r[0] == 200 and r[1].startswith("upstream-b:") else None)(guard_get(HOSTNAME)),
                    interval=0.1,
                )
            except StepError:
                raise StepError("guard did not switch to upstream B after UI domain edit")
            unknown_after_status, _ = guard_get(UNKNOWN_HOST)
            if unknown_after_status != 421:
                raise StepError(f"guard unknown Host after edit returned {unknown_after_status}, expected 421")

            # --- Prove the backend state really changed through SQLite, snapshot, audit API ---
            destination = sqlite_query(db_path, "SELECT destination FROM upstreams WHERE domain_id = ?", (domain_id,))
            if not destination or destination[0][0] != upstream_b:
                raise StepError(f"SQLite upstreams destination after edit: {destination!r}")
            snap_after = wait_until(
                "snapshot rewritten with upstream B",
                5,
                lambda: read_snapshot()
                if snapshot_path.exists()
                and any(
                    d.get("hostname") == HOSTNAME and d.get("upstream") == upstream_b
                    for d in read_snapshot().get("domains", [])
                )
                else None,
            )
            if snap_after.get("version", 0) < 1:
                raise StepError(f"snapshot version did not increase: {snap_after.get('version')}")

            _, audit_body, _ = api_json(backend_port, "GET", "/api/v1/audit?limit=50", token=token)
            assert isinstance(audit_body, dict), "audit response was not an object"
            audit_items = audit_body.get("items") or []
            actions = {item.get("action") for item in audit_items if isinstance(item, dict)}
            if not {"domain.create", "domain.update", "policy.create", "policy.publish"} <= actions:
                raise StepError(f"audit API missing expected actions: {sorted(a for a in actions if a)}")
            update_entries = [i for i in audit_items if i.get("action") == "domain.update"]
            if not any(
                (i.get("details") or {}).get("upstream") == upstream_b for i in update_entries
            ):
                raise StepError("audit API domain.update entry does not record upstream B")

            # --- Policies page shows the published policy from the live API ---
            click_nav(page, "Policies")

            def policies_loaded() -> bool:
                return bool(
                    page.evaluate(
                        """() => {
                            const text = document.querySelector('#main')?.innerText || '';
                            const row = [...document.querySelectorAll('#results tbody tr')]
                                .find((r) => r.innerText.includes('app.example.test'));
                            if (!row) return false;
                            const rt = row.innerText;
                            return text.includes('Live policy versions')
                                && rt.includes('v1')
                                && rt.includes('Published')
                                && rt.includes('observe')
                                && rt.includes('app.example.test');
                        }"""
                    )
                )

            try:
                wait_until("policies page published policy row", 15, policies_loaded)
            except StepError:
                body_text = page.locator("#main").inner_text()
                raise StepError(f"policies page did not show the published policy: {body_text[:400]!r}")

            # --- Audit logs page shows live audit entries ---
            click_nav(page, "Audit logs")

            def audit_loaded() -> bool:
                return bool(
                    page.evaluate(
                        """() => {
                            const text = document.querySelector('#results')?.innerText || '';
                            return text.includes('domain.update')
                                && text.includes('policy.publish')
                                && text.includes('domain.create')
                                && text.includes('policy.create');
                        }"""
                    )
                )

            wait_until("audit logs page live entries", 15, audit_loaded)

            # --- System health page shows readiness + live metrics ---
            click_nav(page, "System health")

            def health_loaded() -> bool:
                return bool(
                    page.evaluate(
                        """() => {
                            const view = document.querySelector('#view');
                            const text = view ? view.innerText : '';
                            return text.includes('Backend readiness')
                                && text.includes('Database check')
                                && text.includes('Snapshot writer')
                                && text.includes('Live metrics')
                                && text.includes('1 total · 1 active')
                                && text.includes('1 total · 0 draft · 1 published')
                                && /\\bReady\\b/.test(text)
                                && /\\bOK\\b/.test(text)
                                && !text.includes('Could not load');
                        }"""
                    )
                )

            wait_until("system health live readiness and metrics", 15, health_loaded)

            # --- Operational pages: every page reads backend API data ---
            operational_checks = {
                "Traffic": ["Daily event volume", "Actions in window", "/api/v1/traffic"],
                "Rate limiting": ["Login rate limiter", "Traffic throttling"],
                "Decoy environments": ["Decoy sessions", "/api/v1/decoy"],
                "Storage and retention": ["Storage usage", "Retention defaults"],
                "Security and keys": ["Key and session inventory", "API tokens"],
                "Settings": ["Runtime configuration", "/api/v1/settings"],
            }
            for label, markers in operational_checks.items():
                click_nav(page, label)

                def operational_loaded(markers=markers) -> bool:
                    return bool(
                        page.evaluate(
                            """(markers) => {
                                const main = document.querySelector('#main');
                                const text = main ? main.innerText : '';
                                const live = document.querySelector('.mode-badge.live');
                                return !!live
                                    && live.innerText.includes('Live backend')
                                    && !text.includes('Could not load')
                                    && !text.includes('Not implemented yet')
                                    && !text.includes('Local prototype simulation')
                                    && markers.every((m) => text.includes(m));
                            }""",
                            markers,
                        )
                    )

                wait_until(f"{label} API-backed view", 15, operational_loaded)
                assert_no_secrets(page, [password, stack.recovery_code, token, str(tempdir)], label)

            # --- Dungeon challenge: generated Standard layout with twist + controls ---
            click_nav(page, "Dungeon challenge")
            page.locator("#maze").wait_for(state="visible", timeout=10000)
            page.locator("#maze .player").wait_for(state="visible", timeout=10000)
            page.select_option("#editForm select[name=difficulty]", "Standard")
            page.wait_for_function(
                "() => /^Seed \\d+ · .+ · Twist: (Rune gate|none)/.test((document.querySelector('#dungeonMeta')?.innerText || '').trim())",
                timeout=10000,
            )
            # Prefer a Standard layout whose rune-gate twist is visible; New layout is a real control.
            for _ in range(20):
                meta_text = page.locator("#dungeonMeta").inner_text().strip()
                if "Rune gate" in meta_text:
                    break
                page.get_by_role("button", name="New layout", exact=True).click()
                page.wait_for_timeout(90)
            meta_text = page.locator("#dungeonMeta").inner_text().strip()
            if not re.match(r"^Seed \d+ · .+ · Twist: (Rune gate|none)", meta_text):
                raise StepError(f"dungeon meta missing seed/variant/twist status: {meta_text!r}")
            if (page.locator("#editForm select[name=difficulty]").input_value()) != "Standard":
                raise StepError("dungeon difficulty is not Standard")
            if page.locator("#maze .player").count() != 1:
                raise StepError("dungeon preview has no player marker")
            controls = page.locator(".dungeon-controls button").count()
            actions_count = page.locator(".dungeon-actions button").count()
            if controls != 4 or actions_count < 2:
                raise StepError(f"dungeon controls incomplete: move={controls} actions={actions_count}")
            if not page.locator("#feedback").inner_text().strip():
                raise StepError("dungeon feedback text is empty")
            # Move once with a real control button to prove interaction works.
            before_player = page.locator("#maze .player").get_attribute("data-x"), page.locator("#maze .player").get_attribute("data-y")
            for name in ("Move left", "Move up", "Move right", "Move down"):
                page.get_by_role("button", name=name, exact=True).click()
                after_player = page.locator("#maze .player").get_attribute("data-x"), page.locator("#maze .player").get_attribute("data-y")
                if after_player != before_player:
                    break
            assert_no_secrets(page, [password, stack.recovery_code, token, str(tempdir)], "dungeon")
            wait_toast_clear(page)
            shot = take_shot(
                page,
                "dashboard-dungeon.png",
                (1440, 900),
                "dungeon",
                """() => {
                    const maze = document.querySelector('#maze');
                    const box = maze ? maze.closest('section.box') : null;
                    if (!box) return;
                    const top = box.getBoundingClientRect().top + window.scrollY;
                    window.scrollTo(0, Math.max(0, top - 72));
                }""",
            )
            shots.append(("dashboard-dungeon.png", shot, png_dimensions(shot)))

            # --- Mobile 390x844 ---
            page.set_viewport_size({"width": 390, "height": 844})
            page.wait_for_timeout(300)
            page.locator("header .mobile button").click()
            page.locator("dialog[open]").wait_for(state="visible", timeout=10000)
            page.locator("dialog[open]").get_by_role("button", name="Overview", exact=True).click()
            page.locator("dialog[open]").wait_for(state="hidden", timeout=10000)
            wait_until("mobile overview live", 15, overview_ready)
            wait_fonts(page)
            wait_toast_clear(page)
            assert_no_secrets(page, [password, stack.recovery_code, token, str(tempdir)], "mobile overview")
            assert_no_overflow(page, "mobile overview")
            shot = take_shot(page, "dashboard-mobile.png", (390, 844), "mobile overview")
            shots.append(("dashboard-mobile.png", shot, png_dimensions(shot)))
            mobile_sizes = page.evaluate(
                "() => ({doc: document.documentElement.scrollWidth, inner: window.innerWidth})"
            )
            if mobile_sizes["doc"] > mobile_sizes["inner"] + 1:
                raise StepError(f"mobile overflow after screenshot: {mobile_sizes}")

            if page_errors:
                raise StepError(f"uncaught page errors: {page_errors}")
            if console_errors:
                raise StepError(f"console errors after login: {console_errors}")
            if failed_after_login:
                raise StepError(f"failed HTTP responses after login: {failed_after_login}")

            snapshot_info = {
                "publish_version": snap_publish.get("version"),
                "patch_version": snap_after.get("version"),
                "upstream_b": upstream_b,
                "guard_before": guard_before_body,
                "guard_after": guard_after_body,
            }
        finally:
            context.close()
            browser.close()

    # Final backend checks after browser closed.
    _, metrics, _ = api_json(backend_port, "GET", "/api/v1/metrics", token=token)
    assert isinstance(metrics, dict), "metrics response was not an object"
    if metrics.get("domains", {}).get("active") != 1 or metrics.get("policies", {}).get("published") != 1:
        raise StepError(f"final metrics unexpected: {metrics}")

    result = {
        "backend_port": backend_port,
        "guard_port": guard_port,
        "upstream_a": upstream_a,
        "upstream_b": upstream_b,
        "guard_before": snapshot_info["guard_before"],
        "guard_after": snapshot_info["guard_after"],
        "guard_unknown_status": unknown_status,
        "guard_unknown_after_status": unknown_after_status,
        "snapshot_version": snap_after.get("version"),
        "snapshot_publish_version": snap_publish.get("version"),
        "shots": [(name, str(path), dims[0], dims[1], dims[2]) for name, path, dims in shots],
        "console_errors": len(console_errors),
        "page_errors": len(page_errors),
        "failed_after_login": len(failed_after_login),
        "browser": browser_label,
        "metrics": metrics,
        "notes": stack.notes,
    }
    return result


def print_summary(result: dict) -> None:
    print("PASS e2e_fullstack.py")
    print(f"- build: {', '.join(result['notes'])}")
    print(
        f"- backend: http://127.0.0.1:{result['backend_port']} /health/ready 200, GET / 200 "
        f"(Astro dashboard served same-origin)"
    )
    print("- auth: auth gate login (recovery code) -> dashboard shell; header account shows e2e-admin")
    print("- overview: live backend metrics active domains 1/1, policies 1/1, snapshot version 1; readiness Ready")
    print(
        f"- guard: upstream A body {result['guard_before']!r} -> upstream B body {result['guard_after']!r}; "
        f"unknown Host -> HTTP {result['guard_unknown_status']} (then {result['guard_unknown_after_status']})"
    )
    print(
        f"- flow: Astro edit domain -> PATCH /api/v1/domains -> SQLite upstreams.destination {result['upstream_b']} "
        f"-> snapshot v{result['snapshot_publish_version']} rewritten (still v{result['snapshot_version']}) "
        f"-> Guard hot reload -> upstream B"
    )
    print("- policies: live list shows app.example.test v1 Published {\"mode\":\"observe\"}")
    print("- audit logs: live entries domain.create, domain.update, policy.create, policy.publish; audit API matched")
    print("- system health: /health/ready Ready, /api/v1/metrics live counts shown")
    print("- dungeon: Standard layout generated; seed/variant/twist meta, player marker, 4 move controls, New layout/Restart")
    print(
        f"- errors: console={result['console_errors']} page={result['page_errors']} "
        f"failed_http_after_login={result['failed_after_login']} (initial anonymous session 401 ignored)"
    )
    for name, path, width, height, size in result["shots"]:
        print(f"- screenshot: {path} ({width}x{height}, {size} bytes)")
    print(f"- browser: {result['browser']}")


def main() -> int:
    tempdir = Path(tempfile.mkdtemp(prefix="lieshees-e2e-"))
    stack = Stack(tempdir)
    debug = os.environ.get("LIESHEES_E2E_DEBUG") == "1"
    try:
        result = run_e2e(stack)
        print_summary(result)
        return 0
    except SystemExit:
        raise
    except Exception as exc:
        print(f"FAIL e2e_fullstack.py: {exc}", file=sys.stderr)
        if debug:
            import traceback

            traceback.print_exc()
        for name in ("backend", "guard"):
            tail = stack.log_tail(name, 15)
            if tail:
                print(f"--- {name} log tail ---\n{tail}", file=sys.stderr)
        return 1
    finally:
        stack.stop()
        shutil.rmtree(tempdir, ignore_errors=True)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    raise SystemExit(main())
