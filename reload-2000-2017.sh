#!/usr/bin/env bash
# Re-download Fannie Mae 2000-2017 and load into DuckLake 'loans' table.
# - Deletes source files ONLY after a successful load into DuckLake.
# - Idempotent: skips quarters recorded in .reload-progress.txt (resumable).
# Run from project root. Requires flight-server stopped (exclusive lock).
set -euo pipefail
cd "$(dirname "$0")"

DATA_DIR="flight-server/data"
INGEST="./ingest/target/release/fannie-ingest"
LOG="/tmp/reload-2000-2017.log"
PROGRESS=".reload-progress.txt"

mkdir -p zip-backup test-data
touch "$PROGRESS"

log() { echo "[$(date +%H:%M:%S)] $*" | tee -a "$LOG"; }

for year in $(seq 2000 2017); do
  for q in Q1 Q2 Q3 Q4; do
    TAG="${year}${q}"
    if grep -qx "$TAG" "$PROGRESS"; then
      log "[skip] ${year} ${q} — already loaded"
      continue
    fi

    P="test-data/${TAG}.parquet"
    ZIP="zip-backup/fannie_${year}_${q}.zip"
    CSV="fannie_${year}_${q}.csv"

    log "━━━ ${year} ${q} ━━━"

    # 1. Download + convert (ingest does its own OAuth via .env)
    if ! $INGEST --year "$year" --quarter "$q" --output "$P" >> "$LOG" 2>&1; then
      log "✗ ${year} ${q} ingest FAILED — keeping files for retry"
      continue
    fi

    # 2. Load into DuckLake 'loans' table
    # DuckLake stores ./data/datalake as a path relative to the process working
    # directory. Run from flight-server so recovered files land in the same
    # canonical directory that Docker mounts at /app/data.
    if ! (cd flight-server && ./target/release/add-quarter \
      --data-dir data \
      --parquet "../$P" \
      --table loans \
      --max-memory-mb 4000) >> "$LOG" 2>&1; then
      log "✗ ${year} ${q} add-quarter FAILED — keeping files for retry"
      continue
    fi

    # 3. Only now that it's safely in DuckLake, record + delete sources
    echo "$TAG" >> "$PROGRESS"
    rm -f "$P" "$CSV" "$ZIP"
    log "✓ ${year} ${q} loaded into DuckLake + sources cleaned"

    # Rate-limit: wait between API calls
    sleep 120
  done
done

DONE=$(grep -c '' "$PROGRESS" 2>/dev/null || echo 0)
log "ALL DONE — $DONE quarters recorded"
