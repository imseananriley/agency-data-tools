# AGENTS.md — Repository operating rules

## Secrets and remote access

- Never read, print, log, or commit `.env`, `secrets/`, API credentials,
  passwords, private keys, or signed download URLs.
- Never add Cloudflare Tunnel, Tailscale Serve, SSH exposure, port-forwarding,
  public hostnames, or remote-access credentials to this repository.
- Keep Docker port publishing on `127.0.0.1` and keep host-launched services
  bound to loopback.
- `APP_PASSWORD` and `FLIGHT_API_KEY` are required at runtime and must come from
  the environment or ignored `.env` file.
- Examples must use obvious placeholders, never operational values.

## Project

Fannie Mae and Ginnie Mae mortgage-performance pipeline:

- Fetch source files using locally supplied credentials.
- Convert pipe-delimited source data to Parquet with Rust/DataFusion.
- Stream Parquet into a DuckLake catalog with SQLite metadata.
- Query through an authenticated Flight SQL server and same-origin web proxy.
- Present curated results in the SvelteKit dashboard.
- Train bounded prepayment and credit-event models with Rust/Ferrolearn.

## Do not re-download data unnecessarily

Fannie Mae rate-limits downloads and the source files are large. Reuse cached
ZIP or CSV files and process one quarter at a time. Never fetch the complete
history as a development or test action.

Downloaded ZIP, CSV, Parquet, DuckLake, and catalog files must remain ignored.
Do not add large test extracts to Git.

## Catalog locking

Do not run `add-quarter` while `flight-sql-server` is using the same catalog.
The shared/exclusive file lock is a safety net, not a substitute for sequencing
operations correctly.

Run `add-quarter` from `flight-server/` with `--data-dir data`; DuckLake paths
are relative to the process working directory.

## Modeling safety

- Never load the full DuckLake catalog into Ferrolearn.
- Materialize a deterministic, bounded loan-month extract first.
- Keep the Ferrolearn Git dependency pinned to a reviewed commit.
- Split validation by reporting month, not randomly by loan-month row.
- Build labels from the following monthly observation and exclude outcome-month
  removal fields from the feature row.
- Do not combine Fannie and Ginnie event codes until both mappings are tested.

## Local build and run

```bash
cd ingest && cargo build --release
cd ../flight-server && cargo build --release --bin flight-sql-server --bin add-quarter
cd ..

cp .env.example .env
# Replace all placeholders in the ignored .env file.
./docker-up.sh --dashboard
```

The application must remain available only at `127.0.0.1:8765` and the native
Flight endpoint only at `127.0.0.1:50051`.

## Key files

| File | Purpose |
|------|---------|
| `ingest/src/main.rs` | Fannie download and CSV-to-Parquet pipeline |
| `ginnie-ingest/src/main.rs` | Ginnie disclosure ingestion |
| `flight-server/src/main.rs` | DuckLake-backed Flight SQL service |
| `flight-server/src/auth.rs` | Flight bearer-token enforcement |
| `flight-server/src/bin/add_quarter.rs` | Streaming catalog loader |
| `flight-server/server.mjs` | Password gate and same-origin gRPC-web proxy |
| `dashboard/src/routes/dashboard/+page.svelte` | Curated analytics dashboard |
| `scripts/refresh-dashboard-data.py` | Read-only catalog and FRED snapshot refresh |
| `modeling/src/main.rs` | Bounded Ferrolearn dual-hazard trainer |
