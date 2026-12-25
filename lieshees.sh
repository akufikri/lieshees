#!/usr/bin/env bash
set -euo pipefail
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

RUNTIME_DIR="${LIESHEES_HOME:-$HOME/.lieshees}"
BACKEND_PORT="${LIESHEES_PORT:-8081}"
DEV_PORT="${LIESHEES_DEV_PORT:-3000}"
GUARD_PORT="${LIESHEES_GUARD_PORT:-8080}"
GUARD_STATUS_PORT="${LIESHEES_GUARD_STATUS_PORT:-9090}"
ADMIN_USERNAME="${LIESHEES_ADMIN_USERNAME:-admin}"
PROFILE="${LIESHEES_PROFILE:-debug}"

if [ "$PROFILE" = "release" ]; then
  BIN_DIR="$ROOT/target/release"
else
  BIN_DIR="$ROOT/target/debug"
fi

BACKEND_BIN="$BIN_DIR/lieshees-backend"
GUARD_BIN="$BIN_DIR/lieshees-guard"
CONFIG="$RUNTIME_DIR/config.json"
GUARD_CONFIG="$RUNTIME_DIR/guard.json"
DB="$RUNTIME_DIR/lieshees.sqlite3"
SNAPSHOT="$RUNTIME_DIR/snapshot.json"
MASTER_KEY="$RUNTIME_DIR/master.key"
ADMIN_FILE="$RUNTIME_DIR/admin-bootstrap.txt"
BACKEND_PID="$RUNTIME_DIR/backend.pid"
DEV_PID="$RUNTIME_DIR/dev.pid"
GUARD_PID="$RUNTIME_DIR/guard.pid"
BACKEND_LOG="$RUNTIME_DIR/backend.log"
DEV_LOG="$RUNTIME_DIR/dev.log"
GUARD_LOG="$RUNTIME_DIR/guard.log"

REBUILD=0
NEW_ADMIN_CREATED=0
NEW_ADMIN_PASSWORD=""

die() { echo "Error: $*" >&2; exit 1; }

usage() {
  cat <<'EOF'
Usage: ./lieshees.sh [command] [options]

Commands:
  start       Build if needed, initialize runtime, and serve the dashboard/API on :8081
  dev         Run the backend plus Next.js dev server on :3000
  guard       Start Guard using the runtime snapshot after a policy is published
  build       Build Rust binaries and the dashboard static export
  status      Show running processes and URLs
  stop        Stop backend, dev server and Guard started by this script
  logs [name] Tail logs (backend, dev, or guard)

Options:
  --rebuild   Force Rust and dashboard rebuild (for start, dev, build)

Environment:
  LIESHEES_HOME             Runtime directory (default: ~/.lieshees)
  LIESHEES_PORT             Backend/dashboard port (default: 8081)
  LIESHEES_DEV_PORT         Next dev port (default: 3000)
  LIESHEES_GUARD_PORT       Guard proxy port (default: 8080)
  LIESHEES_GUARD_STATUS_PORT Guard status port (default: 9090)
  LIESHEES_ADMIN_USERNAME   First-run admin username (default: admin)
  LIESHEES_ADMIN_PASSWORD   First-run admin password (default: random)
  LIESHEES_PROFILE          debug (default) or release
  LIESHEES_OPEN=1           Open the dashboard URL in the browser (start/dev)
EOF
}

need_command() {
  command -v "$1" >/dev/null 2>&1 || die "'$1' is required. $2"
}

ensure_deps() {
  need_command cargo "Install Rust from https://rustup.rs"
  need_command pnpm "Install Node.js and pnpm from https://pnpm.io"
  need_command curl "Install curl."
}

pid_alive() {
  local pidfile="$1" pid
  [ -f "$pidfile" ] || return 1
  pid="$(cat "$pidfile" 2>/dev/null || true)"
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}

wait_http() {
  local url="$1" label="$2" log="$3" pidfile="${4:-}" pid="" i=0
  while [ "$i" -lt 60 ]; do
    if curl -fsS --max-time 2 "$url" >/dev/null 2>&1; then
      return 0
    fi
    if [ -n "$pidfile" ] && [ -f "$pidfile" ]; then
      pid="$(cat "$pidfile" 2>/dev/null || true)"
      if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
        break
      fi
    fi
    i=$((i + 1))
    sleep 0.5
  done
  echo "Error: $label did not become ready at $url" >&2
  if [ -f "$log" ]; then
    echo "--- last $label log lines ---" >&2
    tail -n 25 "$log" >&2 || true
  fi
  return 1
}

build_rust() {
  echo "Building Rust binaries ($PROFILE)..."
  if [ "$PROFILE" = "release" ]; then
    cargo build --release --bins
  else
    cargo build --bins
  fi
}

build_dashboard() {
  if [ ! -d "$ROOT/node_modules" ]; then
    echo "Installing dashboard dependencies..."
    pnpm install
  fi
  echo "Building dashboard..."
  pnpm build
}

write_config() {
  cat > "$CONFIG" <<EOF
{
  "bind": "127.0.0.1:$BACKEND_PORT",
  "db_path": "$DB",
  "snapshot_path": "$SNAPSHOT",
  "master_key_path": "$MASTER_KEY",
  "master_key_id": "k1",
  "snapshot_ttl_secs": 600,
  "snapshot_refresh_secs": 30,
  "session_ttl_secs": 43200,
  "login_max_failures": 5,
  "login_window_secs": 900,
  "secure_cookies": false,
  "static_dir": "$ROOT/out"
}
EOF
  chmod 600 "$CONFIG"
}

write_guard_config() {
  cat > "$GUARD_CONFIG" <<EOF
{
  "bind": "127.0.0.1:$GUARD_PORT",
  "status_bind": "127.0.0.1:$GUARD_STATUS_PORT",
  "snapshot_path": "$SNAPSHOT",
  "max_body_bytes": 1048576,
  "max_header_bytes": 16384,
  "max_headers": 100,
  "max_concurrent_requests": 512,
  "max_connections": 2048,
  "header_read_timeout_ms": 10000,
  "upstream_timeout_ms": 15000,
  "snapshot_poll_ms": 1000,
  "shutdown_grace_ms": 10000
}
EOF
  chmod 600 "$GUARD_CONFIG"
}

init_runtime() {
  mkdir -p "$RUNTIME_DIR" "$ROOT/out"
  chmod 700 "$RUNTIME_DIR" 2>/dev/null || true
  if [ ! -s "$MASTER_KEY" ]; then
    head -c 32 /dev/urandom > "$MASTER_KEY"
  fi
  chmod 600 "$MASTER_KEY"
  write_config
}

db_has_admin() {
  [ -f "$DB" ] || return 1
  if command -v sqlite3 >/dev/null 2>&1; then
    local count
    count="$(sqlite3 "$DB" "SELECT COUNT(*) FROM users;" 2>/dev/null || echo 0)"
    [ "${count:-0}" -gt 0 ]
  else
    [ -f "$ADMIN_FILE" ]
  fi
}

ensure_admin() {
  if db_has_admin; then
    echo "Using existing admin account in $DB"
    return 0
  fi

  local password="${LIESHEES_ADMIN_PASSWORD:-}" output
  if [ -z "$password" ]; then
    password="$(
      set +o pipefail
      LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 24
    )"
  fi
  [ "${#password}" -ge 12 ] || die "Admin password must be at least 12 characters."

  echo "Creating admin user '$ADMIN_USERNAME'..."
  output="$(printf '%s\n' "$password" | "$BACKEND_BIN" create-admin --config "$CONFIG" --username "$ADMIN_USERNAME")"
  {
    echo "Lieshees admin credentials (keep private)"
    echo "Username: $ADMIN_USERNAME"
    echo "Password: $password"
    echo
    printf '%s\n' "$output"
  } > "$ADMIN_FILE"
  chmod 600 "$ADMIN_FILE"
  NEW_ADMIN_CREATED=1
  NEW_ADMIN_PASSWORD="$password"
}

print_admin_notice() {
  if [ "$NEW_ADMIN_CREATED" = "1" ]; then
    echo
    echo "First-run admin created:"
    echo "  Username: $ADMIN_USERNAME"
    echo "  Password: $NEW_ADMIN_PASSWORD"
    echo "  TOTP secret and recovery codes: $ADMIN_FILE"
    echo "  Keep $ADMIN_FILE private; secrets are shown only at creation."
  fi
}

open_url() {
  [ "${LIESHEES_OPEN:-0}" = "1" ] || return 0
  if command -v open >/dev/null 2>&1; then
    open "$1" >/dev/null 2>&1 || true
  elif command -v xdg-open >/dev/null 2>&1; then
    xdg-open "$1" >/dev/null 2>&1 || true
  fi
}

start_backend() {
  if pid_alive "$BACKEND_PID"; then
    echo "Backend already running (pid $(cat "$BACKEND_PID"))."
    return 0
  fi
  rm -f "$BACKEND_PID"
  : > "$BACKEND_LOG"
  nohup "$BACKEND_BIN" serve --config "$CONFIG" >"$BACKEND_LOG" 2>&1 </dev/null &
  echo $! > "$BACKEND_PID"
  if ! wait_http "http://127.0.0.1:$BACKEND_PORT/health/ready" "Backend" "$BACKEND_LOG" "$BACKEND_PID"; then
    rm -f "$BACKEND_PID"
    return 1
  fi
}

start_dev() {
  if pid_alive "$DEV_PID"; then
    echo "Dashboard dev server already running (pid $(cat "$DEV_PID"))."
    return 0
  fi
  if [ "$BACKEND_PORT" != "8081" ]; then
    echo "Warning: Next dev proxies /api and /health to 127.0.0.1:8081; current backend port is $BACKEND_PORT." >&2
  fi
  rm -f "$DEV_PID"
  : > "$DEV_LOG"
  nohup pnpm dev --port "$DEV_PORT" >"$DEV_LOG" 2>&1 </dev/null &
  echo $! > "$DEV_PID"
  if ! wait_http "http://127.0.0.1:$DEV_PORT/" "Next dev server" "$DEV_LOG" "$DEV_PID"; then
    rm -f "$DEV_PID"
    return 1
  fi
}

start_guard() {
  [ -f "$SNAPSHOT" ] || die "No Guard snapshot at $SNAPSHOT. Add and verify a domain, then publish a policy in the dashboard first."
  if pid_alive "$GUARD_PID"; then
    echo "Guard already running (pid $(cat "$GUARD_PID"))."
    return 0
  fi
  write_guard_config
  rm -f "$GUARD_PID"
  : > "$GUARD_LOG"
  nohup "$GUARD_BIN" --config "$GUARD_CONFIG" >"$GUARD_LOG" 2>&1 </dev/null &
  echo $! > "$GUARD_PID"
  if ! wait_http "http://127.0.0.1:$GUARD_STATUS_PORT/health/ready" "Guard" "$GUARD_LOG" "$GUARD_PID"; then
    rm -f "$GUARD_PID"
    return 1
  fi
}

stop_pid() {
  local pidfile="$1" label="$2" pid="" i=0
  [ -f "$pidfile" ] || return 0
  pid="$(cat "$pidfile" 2>/dev/null || true)"
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    pkill -TERM -P "$pid" 2>/dev/null || true
    kill "$pid" 2>/dev/null || true
    while [ "$i" -lt 20 ] && kill -0 "$pid" 2>/dev/null; do
      i=$((i + 1))
      sleep 0.25
    done
    if kill -0 "$pid" 2>/dev/null; then
      kill -9 "$pid" 2>/dev/null || true
    fi
    echo "Stopped $label (pid $pid)"
  fi
  rm -f "$pidfile"
}

show_status() {
  local pid=""
  echo "Runtime: $RUNTIME_DIR"
  if pid_alive "$BACKEND_PID"; then
    pid="$(cat "$BACKEND_PID")"
    echo "Backend: running (pid $pid) http://127.0.0.1:$BACKEND_PORT"
    if curl -fsS --max-time 2 "http://127.0.0.1:$BACKEND_PORT/health/ready" >/dev/null 2>&1; then
      echo "  Health: ready"
    else
      echo "  Health: not ready"
    fi
  else
    echo "Backend: stopped"
  fi
  if pid_alive "$DEV_PID"; then
    echo "Dashboard dev: running (pid $(cat "$DEV_PID")) http://127.0.0.1:$DEV_PORT"
  else
    echo "Dashboard dev: stopped"
  fi
  if pid_alive "$GUARD_PID"; then
    echo "Guard: running (pid $(cat "$GUARD_PID")) http://127.0.0.1:$GUARD_PORT"
  else
    echo "Guard: stopped"
  fi
}

cmd_start() {
  ensure_deps
  if [ "$REBUILD" = "1" ] || [ ! -x "$BACKEND_BIN" ]; then
    build_rust
  fi
  if [ "$REBUILD" = "1" ] || [ ! -f "$ROOT/out/index.html" ]; then
    build_dashboard
  fi
  init_runtime
  ensure_admin
  start_backend
  print_admin_notice
  local url="http://127.0.0.1:$BACKEND_PORT"
  echo
  echo "Lieshees is running: $url"
  echo "Health: $url/health/ready"
  echo "Logs: $BACKEND_LOG"
  echo "Stop: ./lieshees.sh stop"
  open_url "$url"
}

cmd_dev() {
  ensure_deps
  if [ "$REBUILD" = "1" ] || [ ! -x "$BACKEND_BIN" ]; then
    build_rust
  fi
  if [ "$REBUILD" = "1" ]; then
    build_dashboard
  else
    mkdir -p "$ROOT/out"
  fi
  if [ ! -d "$ROOT/node_modules" ]; then
    pnpm install
  fi
  init_runtime
  ensure_admin
  local backend_was_running=0
  if pid_alive "$BACKEND_PID"; then
    backend_was_running=1
  fi
  start_backend
  if ! start_dev; then
    if [ "$backend_was_running" = "0" ]; then
      stop_pid "$BACKEND_PID" "backend"
    fi
    exit 1
  fi
  print_admin_notice
  local url="http://127.0.0.1:$DEV_PORT"
  echo
  echo "Lieshees dev is running: $url"
  echo "Backend API: http://127.0.0.1:$BACKEND_PORT"
  echo "Logs: $DEV_LOG and $BACKEND_LOG"
  echo "Stop: ./lieshees.sh stop"
  open_url "$url"
}

cmd_guard() {
  need_command curl "Install curl."
  if [ "$REBUILD" = "1" ] || [ ! -x "$GUARD_BIN" ]; then
    need_command cargo "Install Rust from https://rustup.rs"
    build_rust
  fi
  mkdir -p "$RUNTIME_DIR"
  start_guard
  echo "Guard is running: http://127.0.0.1:$GUARD_PORT"
  echo "Status: http://127.0.0.1:$GUARD_STATUS_PORT/health/ready"
  echo "Logs: $GUARD_LOG"
}

cmd_build() {
  ensure_deps
  build_rust
  build_dashboard
}

cmd_stop() {
  local found=0
  [ -f "$DEV_PID" ] && found=1
  [ -f "$GUARD_PID" ] && found=1
  [ -f "$BACKEND_PID" ] && found=1
  stop_pid "$DEV_PID" "dashboard dev"
  stop_pid "$GUARD_PID" "Guard"
  stop_pid "$BACKEND_PID" "backend"
  if [ "$found" = "0" ]; then
    echo "No Lieshees processes running in $RUNTIME_DIR."
  fi
}

cmd_logs() {
  local name="${1:-backend}" file="$BACKEND_LOG"
  case "$name" in
    backend) file="$BACKEND_LOG" ;;
    dev) file="$DEV_LOG" ;;
    guard) file="$GUARD_LOG" ;;
    *) die "Unknown log '$name' (use backend, dev, or guard)." ;;
  esac
  [ -f "$file" ] || die "Log file not found: $file"
  tail -n 100 -f "$file"
}

COMMAND="${1:-start}"
[ $# -gt 0 ] && shift

if [ "$COMMAND" = "logs" ]; then
  cmd_logs "${1:-backend}"
  exit 0
fi
if [ "$COMMAND" = "help" ] || [ "$COMMAND" = "--help" ] || [ "$COMMAND" = "-h" ]; then
  usage
  exit 0
fi

while [ $# -gt 0 ]; do
  case "$1" in
    --rebuild) REBUILD=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "Unknown option: $1" ;;
  esac
  shift
done

case "$COMMAND" in
  start) cmd_start ;;
  dev) cmd_dev ;;
  guard) cmd_guard ;;
  build) cmd_build ;;
  status) show_status ;;
  stop) cmd_stop ;;
  *) usage >&2; die "Unknown command: $COMMAND" ;;
esac
