# Deployment

The server ships as a single OCI image (built with **Podman**): Rust binary +
Lua round modules + migrations, and optionally the compiled Flutter Web client
served from the same process.

## Build the image

```bash
# API-only (web/ contains just a placeholder):
podman build -t funnygoon-game-api -f Containerfile .

# With the Flutter client: build Flutter Web into ./web first, then build.
#   (in the client repo)  flutter build web --release --no-web-resources-cdn
#   cp -r <client>/build/web/* web/
# --no-web-resources-cdn bundles CanvasKit locally so LAN/offline parties
# don't depend on gstatic.com. Built web/ output is gitignored (build artifact).
podman build -t funnygoon-game-api -f Containerfile .
```

The image is multi-stage (`rust:1-slim` build → `debian:bookworm-slim` runtime),
runs as a non-root user, and listens on `:8080` inside the container.

## Run the full stack (Podman compose)

```bash
podman compose -f compose.prod.yaml up -d
curl localhost:8090/healthz
```

`compose.prod.yaml` starts PostgreSQL + the app; the app is published on host
port **8090** (Podman's gvproxy occupies 8080 on macOS). Migrations apply
automatically on startup.

## Run the app container alone

```bash
podman run -d --name funnygoon-app \
  -e DATABASE_URL=postgres://funnygoon:funnygoon@host.containers.internal:5432/funnygoon \
  -p 8090:8080 localhost/funnygoon-game-api:latest
```

## Environment variables

| Variable               | Default (image)                  | Meaning                              |
|------------------------|----------------------------------|--------------------------------------|
| `DATABASE_URL`         | — (required)                     | PostgreSQL connection string         |
| `BIND_ADDR`            | `0.0.0.0:8080`                   | HTTP/WS listen address               |
| `GAMES_DIR`            | `/app/games`                     | Lua round modules directory          |
| `WEB_DIR`              | `/app/web`                       | Flutter Web files; missing/empty dir = API only |
| `BOOTSTRAP_HOST_TOKEN` | unset                            | Dev convenience; leave unset in prod |
| `MAX_PLAYERS`          | `12`                             | Room capacity; join returns 409 when full |
| `WS_RATE_PER_SEC`      | `10`                             | WS messages/s per connection (burst 2×) |
| `RUST_LOG`             | `funnygoon_game_api=info,…`      | Log filter                           |

## Single-binary deploy (no container)

```bash
cargo build --release
GAMES_DIR=games WEB_DIR=/path/to/flutter/build/web \
  DATABASE_URL=postgres://… ./target/release/funnygoon-game-api
```

The binary serves REST (`/api/*`), WebSocket (`/ws/{code}`), and the SPA
(everything else, with `index.html` fallback) from one process.

Guests join by room code or by scanning the QR shown on the TV lobby / host
room card: it opens `<origin>/?join=CODE`, which the SPA turns into the join
form with the code prefilled. The QR uses the page's own origin, so it works
on LAN IPs without extra configuration — just make sure phones can reach the
same address the TV page was opened at.

## Production notes

- Put a TLS-terminating reverse proxy (Caddy/nginx) in front; WebSocket
  upgrade must be forwarded for `/ws/*`.
- Live room state is in RAM: restarting the server drops running games
  (finished sessions and content survive in PostgreSQL). Drain rooms before
  restarts; crash recovery is a later roadmap item.
- Use a strong `POSTGRES_PASSWORD` and a matching `DATABASE_URL` in real
  deployments; the compose defaults are for local use only.
- Tokens are SHA-256 hashed at rest; never log or commit real tokens.
