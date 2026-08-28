# Agency Mortgage Performance — DataFusion Analytics

Local analytics pipeline for Fannie Mae and Ginnie Mae mortgage-performance
data. It combines Rust ingestion, a DuckLake catalog, an authenticated Flight
SQL service, a SvelteKit dashboard, and a Rust/Ferrolearn modeling boundary.

## Security boundary

This repository is designed for local access only:

- Docker publishes the web and Flight SQL ports on `127.0.0.1`.
- Browser sessions require `APP_PASSWORD`.
- Native Flight SQL requests require `FLIGHT_API_KEY`.
- No Cloudflare Tunnel, Tailscale serving, SSH setup, public hostname, or remote
  access credential belongs in this repository.
- `.env`, `secrets/`, downloaded source data, catalogs, and Parquet files are
  ignored by Git.

If remote access is ever required, configure it outside this repository and
review it separately.

## Architecture

```text
Fannie/Ginnie source files
          │
          ▼
Rust ingestion ──► Parquet ──► DuckLake catalog
                                      │
                                      ▼
                              Flight SQL :50051
                                      │
                                      ▼
                         authenticated proxy :8765
                                      │
                                      ▼
                             SvelteKit dashboard
```

## Quick start

Prerequisites: Rust, Docker, Node.js, and pnpm.

```bash
# Build the Rust components.
cd ingest && cargo build --release
cd ../flight-server && cargo build --release --bin flight-sql-server --bin add-quarter
cd ..

# Load an already-downloaded Parquet quarter into DuckLake.
cp test-data/2024Q1.parquet flight-server/data/
cd flight-server
./target/release/add-quarter \
  --data-dir data \
  --parquet data/2024Q1.parquet \
  --max-memory-mb 4000
rm data/2024Q1.parquet
cd ..

# Configure local authentication without committing the values.
cp .env.example .env
# Edit .env and replace every placeholder with a unique random value.

# Build the dashboard and start the localhost-only container.
./docker-up.sh --dashboard
```

Open `http://127.0.0.1:8765`. Native Flight clients connect to
`grpc://127.0.0.1:50051` and send `Authorization: Bearer <FLIGHT_API_KEY>`.

## Data safety

The local catalog can contain billions of records. Do not bulk-download or
reprocess the full history during development. Reuse cached source files, load
one quarter at a time, and never run `add-quarter` while the Flight server is
using the same catalog.

Downloaded ZIP, CSV, Parquet, DuckLake, and SQLite catalog files are not part of
the Git repository.

## Dashboard

The `/dashboard` route provides catalog coverage, data-quality warnings,
term-matched primary mortgage rates from FRED, and curated portfolio queries.
Refresh its small static snapshot after catalog changes:

```bash
pnpm refresh-dashboard-data
```

The refresh script opens `catalog.db` read-only and does not scan the raw
Parquet files. It downloads only the public `MORTGAGE30US` and
`MORTGAGE15US` FRED series.

## Rust modeling

The `modeling/` crate uses Ferrolearn for a shared agency feature matrix and
separate one-month prepayment and credit-event hazard models. Validation splits
by reporting month, and the in-memory trainer rejects extracts larger than its
configured safety limit.

See [`modeling/README.md`](modeling/README.md) for the input contract, outcome
mapping assumptions, and training command.

## Project structure

```text
ingest/             Fannie acquisition and CSV-to-Parquet conversion
ginnie-ingest/      Ginnie disclosure ingestion
flight-server/      DuckLake-backed Flight SQL service and auth proxy
dashboard/          SvelteKit query and analytics interface
modeling/           Rust/Ferrolearn training CLI
scripts/            Safe operational and dashboard-refresh utilities
docs/               Flight SQL and dataset implementation notes
```

## Credentials

Copy `.env.example` to the ignored `.env` file. Supply these values locally:

- `FANNIE_CLIENT_ID` and `FANNIE_CLIENT_SECRET`
- optional R2 credentials when using R2 ingestion
- `APP_PASSWORD` with at least 12 characters
- `FLIGHT_API_KEY` with at least 24 characters

Never commit populated environment files, API keys, passwords, tunnel
credentials, private keys, catalog data, or remote-access configuration.

## License

Refer to [Fannie Mae's loan-performance data page](https://capitalmarkets.fanniemae.com/credit-risk-transfer/single-family-credit-risk-transfer/fannie-mae-single-family-loan-performance-data)
for data licensing questions.
