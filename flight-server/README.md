# Flight SQL server

Local DuckLake-backed Arrow Flight SQL service for the agency loan-performance
catalog.

## Security

- The server requires `FLIGHT_API_KEY`; startup fails if it is missing or
  shorter than 24 characters.
- The default bind address is `127.0.0.1:50051`.
- `docker-up.sh` publishes ports 50051 and 8765 only on host loopback.
- The browser proxy requires `APP_PASSWORD` and never sends the Flight key to
  the browser.
- Do not add remote-access or public-exposure configuration to this project.

## Build

```bash
cargo build --release --bin flight-sql-server --bin add-quarter
```

## Run

Use the repository-level launcher so the dashboard, proxy, authentication, and
localhost-only Docker mappings stay consistent:

```bash
cd ..
cp .env.example .env
# Replace every placeholder in the ignored .env file.
./docker-up.sh --dashboard
```

The authenticated browser UI is at `http://127.0.0.1:8765`. Native Flight SQL
clients use `grpc://127.0.0.1:50051` with an authorization bearer header.

## Catalog layout

```text
flight-server/data/
├── catalog.db        DuckLake SQLite metadata
└── datalake/         DuckLake-managed Parquet files
```

The data directory is bind-mounted and ignored by Git. Stop the Flight server
before running `add-quarter` against the same catalog.
