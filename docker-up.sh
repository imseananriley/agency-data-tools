#!/usr/bin/env bash
# Start the Fannie Mae Flight SQL server
# Usage: APP_PASSWORD=... FLIGHT_API_KEY=... ./docker-up.sh [--tunnel] [--dashboard] [--dev]
#   --tunnel    - enable Cloudflare Tunnel for public access
#   --dashboard - build SvelteKit dashboard and bake into Docker image
#   --dev       - also start Vite dev server on :5173 for hot-reload

set -e
cd "$(dirname "$0")"

if [ -f .env ]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

: "${APP_PASSWORD:?Set APP_PASSWORD in the environment or .env}"
: "${FLIGHT_API_KEY:?Set FLIGHT_API_KEY in the environment or .env}"

if [ "${#APP_PASSWORD}" -lt 12 ]; then
  echo "APP_PASSWORD must contain at least 12 characters" >&2
  exit 1
fi
if [ "${#FLIGHT_API_KEY}" -lt 24 ]; then
  echo "FLIGHT_API_KEY must contain at least 24 characters" >&2
  exit 1
fi

TUNNEL=0
DASHBOARD=0
DEV=0

for arg in "$@"; do
  case "$arg" in
    --tunnel|-t) TUNNEL=1 ;;
    --dashboard|-d) DASHBOARD=1 ;;
    --dev) DEV=1 ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

DATA_DIR="$(pwd)/flight-server/data"
if [ ! -f "$DATA_DIR/catalog.db" ]; then
  echo "⚠️  No catalog.db found at $DATA_DIR"
  echo "   Run add-quarter first to load some data, or create an empty catalog."
  exit 1
fi

echo "Starting authenticated fannie-flight on http://localhost:8765"
if [ "$TUNNEL" = "1" ]; then
  echo "Cloudflare Tunnel: enabled"
fi

# ── Build flight-server binary (incremental when unchanged) ──
echo "🏗  Building flight-sql-server..."
(cd flight-server && cargo build --release --bin flight-sql-server)

# ── Dashboard ──
if [ "$DASHBOARD" = "1" ]; then
  if [ ! -d "$(pwd)/dashboard/node_modules" ]; then
    echo "📦 Installing dashboard dependencies..."
    (cd dashboard && pnpm install)
  fi
  echo "🏗  Building dashboard (adapter-node)..."
  (cd dashboard && pnpm build)
fi

# ── Build Docker image ──
echo "🐳 Building Docker image..."
docker build \
  -t fannie-flight:latest \
  -f flight-server/Dockerfile \
  .

# ── Start container ──
docker rm -f fannie-flight 2>/dev/null || true

docker run -d --name fannie-flight \
  --restart unless-stopped \
  -p 127.0.0.1:8765:8765 \
  -p 127.0.0.1:50051:50051 \
  -v "$DATA_DIR:/app/data" \
  -e APP_PASSWORD \
  -e FLIGHT_API_KEY \
  -e TUNNEL="$TUNNEL" \
  fannie-flight:latest

sleep 3
echo ""
echo "Ready: http://localhost:8765  (gRPC: localhost:50051)"
# Wait a bit for tunnel URL to appear in logs
if [ "$TUNNEL" = "1" ]; then sleep 10; fi
docker logs fannie-flight 2>&1 | grep -E "Serving|Tunnel:|snapshot" || true

# ── Dev server (optional) ──
if [ "$DEV" = "1" ]; then
  echo ""
  echo "🎛  Starting dashboard dev on http://localhost:5173"
  (cd dashboard && pnpm dev) &
  echo ""
  echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
  echo "  App:       http://localhost:8765"
  echo "  Dev:       http://localhost:5173"
  echo "  Auth:      enabled"
  echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
fi
