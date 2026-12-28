# AGENTS.md — FunnyGoon Game API

Guidance for AI agents and contributors working in this repository.

## What this project is

Backend server for **FunnyGoon**, a Jackbox-style party-game framework. The core
(Rust) knows **nothing** about individual game rules — all round logic lives in
external **Lua scripts**. Clients (Flutter, separate repo) are dumb renderers of
Server-Driven UI (SDUI) JSON.

This repo is the **full backend**: REST content API + WebSocket room runtime +
Lua round engine, backed by **PostgreSQL**.

Three client roles connect to a room:
- **Screen** — big TV/desktop/web display (read-only).
- **Host** — remote control that drives the game (authenticated).
- **Player** — phone controller (joins with room code + name, reconnect token).

## Tech stack

| Concern        | Choice                                             |
|----------------|----------------------------------------------------|
| Language       | Rust (edition 2024)                                |
| HTTP + WS      | `axum` 0.8 + `tokio`                               |
| Database       | PostgreSQL via `sqlx` 0.8 (runtime queries)        |
| Lua engine     | `mlua` 0.11 (Lua 5.4, vendored, `send`)            |
| Serialization  | `serde` / `serde_json`                             |
| Auth           | Host bearer tokens + player reconnect tokens (SHA-256 hashed at rest) |
| Local DB       | **Podman** (`compose.yaml`)                        |

## Repository layout

```
src/
  main.rs          # bootstrap: config, DB pool, migrations, router, serve
  config.rs        # env-driven Config
  state.rs         # AppState: DB pool + in-RAM rooms map
  error.rs         # ApiError -> JSON error responses
  auth.rs          # token hashing / generation, room codes
  models.rs        # Game, Host, Session, Player (sqlx::FromRow)
  api/
    mod.rs         # router wiring
    auth.rs        # AuthHost extractor (+ optional variant)
    hosts.rs       # host registration / profile
    games.rs       # game-definition CRUD
    sessions.rs    # room lifecycle + player join
    ws.rs          # WebSocket upgrade + message loop
  ws/mod.rs        # Room, ClientMessage, ServerMessage, audience targeting
  ws/runtime.rs    # RoomRuntime actor: Lua engine, timers, round sequencing
  lua/mod.rs       # RoundEngine sandbox + command queue + JSON<->Lua bridge
migrations/        # sqlx migrations (0001_init.sql)
games/             # Lua round modules: <module>/round.lua + config.json
docs/              # architecture, API, protocol, database, roadmap
compose.yaml       # Podman compose for PostgreSQL
.env.example       # environment template
```

## Build / run / verify

```bash
# 1. Start PostgreSQL (Podman, NOT docker)
podman compose -f compose.yaml up -d

# 2. Configure
cp .env.example .env

# 3. Run (migrations apply automatically on startup)
cargo run

# Verify
cargo check          # fast type check
cargo clippy         # lint
cargo fmt            # format
curl localhost:8090/healthz

# Unit tests (no DB needed)
cargo test

# Integration tests (need running server + Postgres; serial)
cargo test --test integration -- --ignored --test-threads=1
```

> **Port note:** Podman's gvproxy occupies `127.0.0.1:8080` on macOS, so the
> local `.env` uses `BIND_ADDR=0.0.0.0:8090`. Override the test target with
> `FUNNYGOON_TEST_URL` if the server runs elsewhere.

There is **no compile-time DB dependency**: all queries use runtime
`sqlx::query*` (not `query!` macros), so `cargo check` works without a database.

## Conventions

- **Docs in English; in-game content (Lua strings, question packs) in Russian.**
- Errors: return `ApiError`; it renders `{ "error": { "code", "message" } }`.
- Auth: management + host actions require `Authorization: Bearer <host-token>`.
  Players authenticate over WS with their reconnect token + `player_id`.
- Live room state lives in RAM (`AppState.rooms`); PostgreSQL stores the durable
  record and final results. Do not treat the DB as the realtime source of truth.
- Lua scripts are **untrusted**: the sandbox strips `os`, `io`, `package`,
  `debug`, `dofile`, `loadfile`. Never re-expose these.
- Keep the core game-agnostic. New rounds = new Lua modules, never Rust changes.

## Roadmap status

See [docs/roadmap.md](docs/roadmap.md). Stages 1–5 are **done**: REST + rooms +
lobby, Lua engine + room runtime + SDUI render loop, all five round modules
(`funniest_answer`, `guess_the_answer`, `betting`, `truth_or_lie`, `word_blitz`)
with question packs, sound triggers, unit + end-to-end WS tests, Flutter Web
static hosting (`WEB_DIR`), a Podman container image with deploy docs
([docs/deploy.md](docs/deploy.md)), and hardening: room capacity
(`MAX_PLAYERS`), per-IP + per-connection rate limiting, `/metrics`, and
reconnect/load tests. Remaining: admin moderation, crash recovery, accounts.

## Git workflow

- **Commit regularly**: after each completed, verified unit of work (a feature,
  a fix, a docs update) — don't let changes pile up uncommitted.
- Commit only when the tree is green: `cargo fmt`, `cargo clippy`, and
  `cargo test` pass (integration tests too when the server + DB are available).
- Write concise imperative commit messages (`Add betting round module`), with a
  short body when the change needs explanation. One logical change per commit.
- Never commit `.env`, real tokens, `target/`, or `.venv/` (see `.gitignore`).

## Do / Don't

- ✅ Use Podman for containers.
- ✅ Commit after each verified unit of work.
- ✅ Add migrations as new numbered files; never edit applied ones.
- ✅ Keep handlers thin; put runtime logic in `ws`/`lua`.
- ❌ Don't put game rules in Rust.
- ❌ Don't use `sqlx::query!` compile-time macros (breaks DB-less builds).
- ❌ Don't commit `.env` or real tokens.