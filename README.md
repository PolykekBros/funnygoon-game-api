# FunnyGoon Game API

Backend server for **FunnyGoon**, a Jackbox-style party-game framework.
The Rust core is game-agnostic: round logic lives in external **Lua scripts**,
and Flutter clients (separate repo) render **Server-Driven UI** JSON.

This repo provides the full backend: **REST content API + WebSocket room
runtime + Lua round engine**, backed by **PostgreSQL**.

## Features

- 🎮 Game-definition CRUD (reusable round playlists) + session history.
- 🏠 Host accounts with bearer-token auth; players join by room code + name.
- 🔌 Realtime rooms over WebSocket with three roles: screen / host / player.
- 🌙 Sandboxed Lua round engine (`mlua`) — add rounds without touching Rust.
- 🐘 PostgreSQL persistence; live room state in RAM for low latency.

## Quick start

```bash
# 1. PostgreSQL via Podman
podman compose -f compose.yaml up -d

# 2. Configure
cp .env.example .env

# 3. Run (migrations apply automatically)
cargo run

# 4. Check
curl localhost:8090/healthz

# 5. Tests (unit; integration needs the running server + Postgres)
cargo test
cargo test --test integration -- --ignored --test-threads=1
```

## Documentation

See [docs/](docs/README.md): architecture, REST API, WebSocket protocol,
database schema, and roadmap. Contributor guidance: [AGENTS.md](AGENTS.md).

## Project layout

```
src/        Rust server (api/, ws/, lua/, models, state, auth, error)
migrations/ PostgreSQL migrations
games/      Lua round modules (<module>/round.lua + config.json)
docs/       Architecture, API, protocol, database, roadmap
compose.yaml Podman compose for PostgreSQL
```

## Status

Stages 1–3 are done: REST + rooms + lobby, the Lua engine wired into a live
room runtime (SDUI render loop, timers, round sequencing, reconnect), and three
playable rounds — `funniest_answer`, `guess_the_answer`, `betting` — with
question packs and full test coverage. Stage 4 (`truth_or_lie`, `word_blitz`,
sounds, deploy) is next — see [docs/roadmap.md](docs/roadmap.md).

## License

MIT