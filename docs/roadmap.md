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
      `render_player`, `add_score`, `finish_round`.
- [x] Drain the Lua command queue → broadcast SDUI `render` / `scores` messages
      with per-audience targeting (screen / host / one player / all players).
- [x] Dispatch `player_action` / `host_action` WS events to `on_player_action` /
      `on_host_action`.
- [x] Host-driven pacing (no server timers); `prev_round` navigation with score rollback.
- [x] Round sequencing from a game's `rounds` playlist; leaderboard between rounds.
- [x] Reconnect: resend current state to a rejoining player.
- [x] Test round `ping_pong` proving Lua → Rust → client → click → Rust → Lua.
- [x] Room capacity limit (`MAX_PLAYERS`, join 409 when full) — see Stage 5.

## Stage 3 — Round modules 1, 2, 4 ✅ (done)

- [x] `funniest_answer` — input → host reveal cards → per-player voting
      (own answer excluded) → tally + results; config-driven scoring.
- [x] `guess_the_answer` — unique shuffled questions per player; everyone but
      the answer's owner picks from 4 options (3 host-authored + real answer);
      reveal auto-awards correct guessers, manual awards stay idempotent.
- [x] `betting` — binary choice → stake + number guess (stake clamped to bank)
      → closest correct-side guesses split the losers' bank; ties split evenly.
- [x] Question-pack JSON loading (`games/<module>/questions.json` → `questions`
      global in Lua).
- [x] Unit tests driving the real scripts + end-to-end WS tests per round.

## Stage 4 — Modules 3, 5 + polish + deploy ✅ (done)

- [x] `truth_or_lie.lua` — shuffled storyteller queue on TV, optional
      truth/lie voting on phones, host scoring remote (`plus:`/`minus:`).
- [x] `word_blitz.lua` — host-paced elimination; host "out" buttons; last-player
      survivor bonus; phones idle.
- [x] Sound triggers from Lua (`play_sound("tick")`) → `sound` WS message.
- [x] Serve compiled Flutter Web static files from the Rust binary
      (`WEB_DIR`, SPA fallback; single container).
- [x] Container image (Podman/OCI, multi-stage `Containerfile`) +
      `compose.prod.yaml` + `docs/deploy.md`.
- [x] Reconnect stability + many-room load — covered by Stage 5 tests.

## Stage 5 — Hardening ✅ (done)

- [x] Room capacity: `MAX_PLAYERS` (default 12); join returns 409 when full.
- [x] Rate limiting: per-IP token buckets for host registration and joins
      (429), per-connection WS message throttle (`WS_RATE_PER_SEC`).
- [x] Observability: `/metrics` Prometheus endpoint — room/player/connection
      gauges, session/join/round/message/rate-limit counters.
- [x] Reconnect test: mid-round socket drop → snapshot with preserved score →
      keeps playing; 15-room concurrent load smoke test with isolation checks.

## Cross-cutting / later

- [ ] Admin moderation tools; persistence of mid-game state for crash recovery.
- [ ] Optional full user accounts (upgrade from host-token model).

## Original first five rounds (reference)

1. **funniest_answer** — input → reveal → vote.
2. **guess_the_answer** — unique prompts; others vote among 4 options; reveal awards.
3. **truth_or_lie** — live storytelling; host scoring remote.
4. **betting** — choice → stake + guess → bank payout.
5. **word_blitz** — elimination blitz; phones idle; last standing wins bonus.