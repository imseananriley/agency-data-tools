# Browser Flight SQL client

## Purpose

The SvelteKit dashboard sends gRPC-web Flight SQL requests through the local
Node proxy. Results remain Arrow record batches for efficient rendering.

## Request flow

```text
browser → authenticated same-origin proxy → Flight SQL → DuckLake
```

The proxy provides:

- password-based browser login using `APP_PASSWORD`
- HttpOnly, SameSite session cookies
- same-origin enforcement
- rate limiting for failed login attempts
- server-side injection of the `FLIGHT_API_KEY`

The browser never receives the native Flight key.

## Local-only access

The production launcher publishes port 8765 only on `127.0.0.1`. Development
uses the local Vite port. This repository does not configure public tunnels,
mesh-network serving, SSH forwarding, or remote hostnames.

## Build

```bash
pnpm install
pnpm --filter fannie-dashboard build
```

## Run

```bash
cp .env.example .env
# Replace placeholders in the ignored .env file.
./docker-up.sh --dashboard
```

Open `http://127.0.0.1:8765`, sign in, and use the query or dashboard routes.
