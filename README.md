# Agency Mortgage Performance — DataFusion Analytics

Local analytics pipeline for Fannie Mae and Ginnie Mae mortgage performance data.
The live DuckLake catalog contains **3.325 billion Fannie loan-month records**
and **420.5 million Ginnie disclosure records** queried with Apache DataFusion.

## Architecture

```mermaid
flowchart TB
    A[Fannie Mae API] -->|OAuth2| B[Local Disk]
    A -->|signed S3 URL| B
    A -->|ZIP stream| B
    
    subgraph B[Local Disk]
        I[ingest<br/>CSV → Parquet]
        AQ[add-quarter<br/>streaming]
        FS[Flight SQL<br/>:50051]
        NP[Node proxy<br/>:8765]
        I --> AQ --> FS --> NP
    end
    
    C[Browser] -->|SQL query| NP
    NP -->|Arrow RecordBatches| C
```

## Quick Start

```bash
# Build everything
cd ingest && cargo build --release
cd ../flight-server && cargo build --release --bin flight-sql-server --bin add-quarter

# Ingest a quarter (downloads ZIP, converts to Parquet)
cd ..
source .env
./ingest/target/release/fannie-ingest --year 2024 --quarter Q1 --output test-data/2024Q1.parquet

# Add to DuckLake catalog (streaming, 500k-row chunks)
cp test-data/2024Q1.parquet flight-server/data/
cd flight-server
./target/release/add-quarter --data-dir data --parquet data/2024Q1.parquet --max-memory-mb 4000
rm data/2024Q1.parquet

# Return to the repository root, build the dashboard, and start the
# authenticated local-only container.
cd ..
export APP_PASSWORD='your-long-browser-password'
export FLIGHT_API_KEY='your-long-random-flight-api-key'
./docker-up.sh --dashboard

# Open http://localhost:8765
```

### Docker

Use `./docker-up.sh --dashboard`. Add `--tunnel` only for an ephemeral
Cloudflare quick tunnel; the normal deployment uses the named host tunnel.

Set `TUNNEL=1` to auto-start a [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/) for public access via `*.trycloudflare.com`.

## Dataset

**116 loaded quarters** and ~3.745 billion total records.

| Dataset | Coverage | Records |
|---------|----------|--------:|
| Fannie `loans` | 2000 Q1 – 2025 Q4 | 3,324,981,224 |
| Ginnie `ginnie_loans` | 2023 Q2 – 2026 Q1 | 420,506,209 |

**Schema:** 113 columns — loan characteristics, borrower credit, property details, performance flags. See [CRT File Layout PDF](http://capitalmarkets.fanniemae.com/sites/capmrkt/files/2023-06/crt-file-layout-and-glossary.pdf).

Fannie performance dates use `MMYYYY`; Ginnie `as_of_date` values use `YYYYMM`.
Keep this difference explicit in queries and modeling features.

## Internal Dashboard

The `/dashboard` route provides catalog coverage, data-quality warnings, monthly
15- and 30-year primary mortgage rates from FRED, and curated portfolio queries.
Refresh its small static snapshot after catalog changes:

```bash
pnpm refresh-dashboard-data
```

The script opens `catalog.db` read-only and does not scan raw Parquet files. It
downloads only the public `MORTGAGE30US` and `MORTGAGE15US` FRED CSV series.

## Rust modeling

The `modeling/` crate is the dedicated Rust/Ferrolearn training boundary for the
combined agency prepayment and credit work. It uses one shared, bounded feature
extract and fits separate one-month prepayment and credit-event hazard models
with chronological validation. Ferrolearn is pinned to a reviewed Git commit
because the requested fork does not currently publish release tags.

See [`modeling/README.md`](modeling/README.md) for the input contract, outcome
mapping assumptions, and training command. Never point the in-memory trainer at
the full DuckLake catalog; materialize a deterministic sample first.

## Project Structure

```
.
├── ingest/                          # DataFusion 54 CSV→Parquet + Fannie Mae API
│   ├── Cargo.toml
│   └── src/main.rs                  # CLI: fetch, download ZIP, extract, convert
├── flight-server/                   # Flight SQL server + browser client
│   ├── Cargo.toml                   # DataFusion 54 + DuckLake 0.5 + Arrow Flight
│   ├── Dockerfile                   # debian:trixie-slim, 804MB, bind-mount data
│   ├── docker-entrypoint.sh         # Starts server → proxy → optional tunnel
│   ├── start.sh                     # Host launch: server + proxy + Tailscale
│   ├── src/
│   │   ├── main.rs                  # Flight SQL server + DuckLake catalog
│   │   ├── lock.rs                  # File locking (prevent concurrent writes)
│   │   └── bin/
│   │       ├── add_quarter.rs       # Streaming Parquet→DuckLake ingest
│   │       └── test_client.rs       # Test queries against Flight SQL
│   ├── public/
│   │   ├── index.html               # Browser query UI (dark theme)
│   │   ├── server.mjs               # Node proxy: password gate + gRPC-web
│   │   └── src/app.js               # @sparrowflight/js Flight SQL client
│   └── data/                        # (bind-mounted) DuckLake catalog
│       ├── catalog.db               # SQLite metadata
│       └── datalake/                 # UUID-named Parquet chunks
├── modeling/                         # Rust + Ferrolearn dual-hazard trainer
│   ├── Cargo.toml                    # Ferrolearn dependencies pinned by Git rev
│   └── src/main.rs                   # Time-split prepayment + credit baselines
├── wasm-query/                      # DataFusion WASM demo (separate branch)
├── test-data/                       # Source Parquet files (backup copies)
├── docs/                            # Implementation notes
├── scripts/setup-env.sh             # Reads secrets/datadynamics.yaml → .env
├── .pi/skills/                      # Cloudflare agent skills
└── ARCHITECTURE.md                  # Original architecture analysis
```

## Key Design Decisions

| Decision | Rationale |
|----------|-----------|
| **Flight SQL over WASM** | 33× faster (500ms vs 4.8s), no browser download, supports full SQL |
| **DuckLake over raw Parquet** | Schema enforcement, snapshots, SQL `ADD FILES`, time travel |
| **Streaming ingest** | `execute_stream()` + 500k-row chunks — never loads full CSV into memory |
| **File locking** | `flock()` prevents concurrent `add-quarter` + `flight-server` (SQLite corruption) |
| **Docker bind mount** | Catalog stays on host, image is only 804MB, no data baked in |
| **Cloudflare Tunnel** | Zero-config public access, no firewall rules, free |
| **Node proxy** | Password gate, gRPC-web support, CORS, serves static files |
| **DF 54 everywhere** | Single version across ingest + flight-server (upgraded from DF 47) |

## Query Examples

```sql
-- Total rows
SELECT count(*) FROM ducklake.main.loans;

-- Average loan amount by year
SELECT
  CASE
    WHEN loan_id LIKE '%2018%' THEN '2018'
    WHEN loan_id LIKE '%2019%' THEN '2019'
    -- ...
  END as year,
  count(*) as loans,
  round(avg(original_upb), 0) as avg_upb
FROM ducklake.main.loans
GROUP BY 1 ORDER BY 1;

-- Credit score distribution
SELECT
  round(borrower_credit_score_at_origination / 50) * 50 as score_bucket,
  count(*) as cnt
FROM ducklake.main.loans
WHERE borrower_credit_score_at_origination > 0
GROUP BY 1 ORDER BY 1;
```

## Credentials

Copy `.env.example` to `.env` and fill in:

- `FANNIE_CLIENT_ID` / `FANNIE_CLIENT_SECRET` — Fannie Mae developer portal app
- `APP_PASSWORD` — browser login password (12+ characters; no default)
- `FLIGHT_API_KEY` — native Flight bearer token (24+ characters)

The Docker launcher binds ports 8765 and 50051 to localhost. The named
Cloudflare Tunnel exposes only the authenticated web proxy. Native Flight
clients must send `Authorization: Bearer <FLIGHT_API_KEY>`.

## API Reference

| Item | Value |
|------|-------|
| API base | `https://api.fanniemae.com` |
| Token endpoint | `https://auth.pingone.com/4c2b23f9-52b1-4f8f-aa1f-1d477590770c/as/token` |
| Auth flow | OAuth2 client credentials |
| Auth header | `x-public-access-token: {token}` (not `Authorization: Bearer`) |
| Endpoint | `GET /v1/sf-loan-performance-data/years/{year}/quarters/{quarter}` |
| Response | `{ lphResponse: [{ s3Uri, year, quarter }] }` |
| ZIP contents | Single pipe-delimited CSV, no header, 113 columns |

## TODO

- [ ] **Save queries** — After SvelteKit consolidation: server-side SQLite CRUD with prepared statements, or localStorage for zero-server version.
- [x] **Consolidate Node proxy into SvelteKit** — `server.mjs` wraps SvelteKit handler (adapter-node) alongside gRPC-web proxy. One Docker container, one port.
- [x] **Fix docs page URLs** — Connection examples use `endpoint: '/'` (same-origin) instead of hardcoded `localhost:8765`.
- [ ] **Permanent Cloudflare Tunnel URL** — Ephemeral `*.trycloudflare.com` quick tunnels rotate on restart. Free tier option: named tunnel + Cloudflare-owned domain gives stable subdomain (`fannie-mae.example.com`). Requires Cloudflare account + domain in your account.
- [x] **Expose Flight SQL (:50051) remotely** — Published from Docker, tunneled alongside :8765. Python/ADBC clients connect directly, guard-rails prevent abuse.

## License

Refer to [Fannie Mae's website](https://capitalmarkets.fanniemae.com/credit-risk-transfer/single-family-credit-risk-transfer/fannie-mae-single-family-loan-performance-data) for all data licensing questions.
