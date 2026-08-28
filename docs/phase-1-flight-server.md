# Flight SQL server

## Purpose

`flight-sql-server` exposes the local DuckLake catalog through Arrow Flight SQL.
DataFusion executes SQL and streams Arrow record batches without converting the
results to JSON.

## Components

- DataFusion query engine
- DataFusion DuckLake catalog backed by SQLite metadata and Parquet files
- Arrow Flight SQL transport
- shared catalog lock while the server is running
- bearer-token middleware using `FLIGHT_API_KEY`

## Local security boundary

For host development, bind the server to `127.0.0.1:50051`. The Docker image
listens inside its private network namespace, while `docker-up.sh` publishes the
port only on host loopback.

Do not add a public tunnel, public port binding, SSH forwarding, or a remote
hostname to this project. Native clients must supply:

```text
Authorization: Bearer <FLIGHT_API_KEY>
```

## Build

```bash
cd flight-server
cargo build --release --bin flight-sql-server --bin add-quarter
```

## Load one quarter

Stop the server before writing to the catalog:

```bash
cd flight-server
./target/release/add-quarter \
  --data-dir data \
  --parquet data/2024Q1.parquet \
  --max-memory-mb 4000
```

`add-quarter` holds an exclusive lock. The server holds a shared lock and must
not be running during catalog writes.

## Start locally

The normal entrypoint is the authenticated, localhost-only Docker launcher:

```bash
cd ..
cp .env.example .env
# Replace placeholders in .env.
./docker-up.sh --dashboard
```

The web proxy is then at `http://127.0.0.1:8765` and native Flight SQL is at
`grpc://127.0.0.1:50051`.
