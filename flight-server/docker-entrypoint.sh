#!/usr/bin/env bash
set -e

echo "=== Fannie Mae Flight SQL ==="

: "${APP_PASSWORD:?APP_PASSWORD must be set}"
: "${FLIGHT_API_KEY:?FLIGHT_API_KEY must be set}"

if [ "${#APP_PASSWORD}" -lt 12 ]; then
  echo "APP_PASSWORD must contain at least 12 characters" >&2
  exit 1
fi
if [ "${#FLIGHT_API_KEY}" -lt 24 ]; then
  echo "FLIGHT_API_KEY must contain at least 24 characters" >&2
  exit 1
fi

# ── Start Flight SQL server ──
echo "[1/2] Starting Flight SQL on :50051..."
/app/flight-sql-server --data-dir /app/data --bind 0.0.0.0:50051 &
FLIGHT_PID=$!

# Wait until Flight SQL is accepting connections
echo -n "      Waiting"
for i in $(seq 1 30); do
  if curl -s -o /dev/null --max-time 1 http://127.0.0.1:50051/ 2>/dev/null; then
    echo " ready"
    break
  fi
  sleep 0.5
  echo -n "."
done

# ── Start SvelteKit + proxy server ──
echo "[2/2] Starting authenticated server on :8765..."
cd /app
HOST=0.0.0.0 APP_PASSWORD="${APP_PASSWORD}" FLIGHT_API_KEY="${FLIGHT_API_KEY}" node server.mjs &
PROXY_PID=$!

echo ""
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "  App:     http://localhost:8765"
echo "  Auth:    enabled"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo ""

# ── Wait for any child to exit ──
wait -n $FLIGHT_PID $PROXY_PID
