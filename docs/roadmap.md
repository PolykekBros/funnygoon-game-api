# Roadmap

Adapted from the original concept (Rust + Flutter + Lua) to this backend repo.
The Flutter client lives in a separate repository; stages here focus on the
server, with client-facing contracts noted.

## Stage 1 — Core: REST + Rooms + Lobby ✅ (done)

- [x] `axum` server with WebSocket support.
- [x] PostgreSQL schema + auto-migrations (`hosts`, `games`, `sessions`, `players`).
- [x] Host registration + bearer-token auth.
- [x] Game-definition CRUD (`/api/games`).
- [x] Session lifecycle: create / join / start / finish / delete + history.
- [x] In-RAM rooms with broadcast channel; player join updates scores.
- [x] WebSocket upgrade with per-role auth (screen / host / player).
- [x] Message protocol types (`ClientMessage`, `ServerMessage`, SDUI views).
- [x] Lobby polish: host manual `+/-` score endpoint; kick player.
- [x] Integration tests against a Podman Postgres (host → game → session → join →
      WS round flow). Run: `cargo test --test integration -- --ignored --test-threads=1`.

## Stage 2 — Lua engine + SDUI render loop ✅ (done)

- [x] Wire `RoundEngine` into the room runtime: load `games/<module>/round.lua`.
- [x] Register host API callbacks in Lua: `render_screen`, `render_host`,
      `render_player`, `add_score`, `start_timer`, `finish_round`.
- [x] Drain the Lua command queue → broadcast SDUI `render` / `scores` messages
      with per-audience targeting (screen / host / one player / all players).
- [x] Dispatch `player_action` / `host_action` WS events to `on_player_action` /
      `on_host_action`.
- [x] Server-side timers driving `on_timer_end`.
- [x] Round sequencing from a game's `rounds` playlist; leaderboard between rounds.
- [x] Reconnect: resend current state to a rejoining player.
- [x] Test round `ping_pong` proving Lua → Rust → client → click → Rust → Lua.
- [ ] Room settings (capacity, timers override) — deferred to Stage 4 polish.

## Stage 3 — Round modules 1, 2, 4 ✅ (done)

- [x] `funniest_answer` — input → host reveal cards → per-player voting
      (own answer excluded) → tally + results; config-driven timers/scoring.
- [x] `guess_the_answer` — unique shuffled questions per player; host reveals
      answers and awards points by tapping player buttons (idempotent).
- [x] `betting` — binary choice → stake + number guess (stake clamped to bank)
      → closest correct-side guesses split the losers' bank; ties split evenly.
- [x] Question-pack JSON loading (`games/<module>/questions.json` → `questions`
      global in Lua).
- [x] Unit tests driving the real scripts + end-to-end WS tests per round.

## Stage 4 — Modules 3, 5 + polish + deploy ✅ (done)

- [x] `truth_or_lie.lua` — shuffled storyteller queue on TV, optional
      truth/lie voting on phones, host scoring remote (`plus:`/`minus:`).
- [x] `word_blitz.lua` — elimination timer; host "out" buttons; last-player
      survivor bonus; phones idle.
- [x] Sound triggers from Lua (`play_sound("tick")`) → `sound` WS message.
- [x] Serve compiled Flutter Web static files from the Rust binary
      (`WEB_DIR`, SPA fallback; single container).
- [x] Container image (Podman/OCI, multi-stage `Containerfile`) +
      `compose.prod.yaml` + `docs/deploy.md`.
- [ ] Reconnect stability under mobile screen-lock; load test many rooms.

## Cross-cutting / later

- [ ] Rate limiting + room capacity limits.
- [ ] Observability: structured logs, metrics, room gauges.
- [ ] Admin moderation tools; persistence of mid-game state for crash recovery.
- [ ] Optional full user accounts (upgrade from host-token model).

## Original first five rounds (reference)

1. **funniest_answer** — input → reveal → vote.
2. **guess_the_answer** — unique prompts; host reveals + awards.
3. **truth_or_lie** — live storytelling; host scoring remote.
4. **betting** — choice → stake + guess → bank payout.
5. **word_blitz** — elimination blitz; phones idle; last standing wins bonus.