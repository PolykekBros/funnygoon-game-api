# WebSocket Protocol

Endpoint: `GET /ws/{room_code}` upgraded to WebSocket.

## Connection

Query parameters:

| Param       | Required for     | Meaning                                  |
|-------------|------------------|------------------------------------------|
| `role`      | all              | `screen`, `host`, or `player`            |
| `token`     | host, player     | Host bearer token / player reconnect token |
| `player_id` | player           | The player's UUID (from join response)   |

Examples:
```
ws://localhost:8090/ws/ABCD?role=screen
ws://localhost:8090/ws/ABCD?role=host&token=<host-token>
ws://localhost:8090/ws/ABCD?role=player&player_id=<uuid>&token=<reconnect-token>
```

The server validates the room exists and the role's credentials before upgrading.

## Client → Server messages

Tagged by `type`:

```json
{ "type": "player_action", "payload": { "text": "смешной ответ" } }
{ "type": "host_action", "action": "show", "payload": {} }
{ "type": "ping" }
```

- `player_action` — forwarded to the active Lua round's `on_player_action`.
- `host_action` — only accepted from `role=host`; forwarded to `on_host_action`.
- `ping` — server replies `{ "type": "pong" }`.

## Server → Client messages

```json
{ "type": "state",  "role": "player", "view": { … } }
{ "type": "render", "target": "screen", "view": { "type": "text_display", "title": "…" } }
{ "type": "scores", "scores": [ { "player_id": "…", "name": "Аня", "emoji": "🦊", "score": 300, "is_active": true } ] }
{ "type": "round",  "event": "started", "module": "funniest_answer", "title": "Смешной ответ", "index": 1, "total": 3 }
{ "type": "sound",  "name": "tick" }
{ "type": "error",  "message": "…" }
{ "type": "pong" }
```

`render.target` is `screen`, `host`, or `player`. The `view` object is an SDUI
primitive (see below).

**Audience targeting.** Every server message has an audience; each connection
only receives messages addressed to it:

| Message            | Audience                                        |
|--------------------|-------------------------------------------------|
| `state`            | the (re)connecting client only                  |
| `render` (screen)  | `role=screen` connections                       |
| `render` (host)    | `role=host` connections                         |
| `render` (player)  | one player, or all players for `render_player("*", …)` |
| `scores`, `round`, `sound`, `error` | everyone in the room                  |

`round.event` values: `started` (a round began; `module`, `title`, `index`,
`total` set — `title` is the module's human-readable name from its
`config.json`), `completed` (playlist exhausted — leaderboard shown, host then calls
`POST /api/sessions/{code}/finish`), `finished` (host ended the game; final
scores persisted). Between rounds the server broadcasts a `scores` leaderboard.
`index` is the 1-based playlist position; `total` is the playlist length.

## SDUI primitives (`view.type`)

| Type             | Purpose                          | Key fields                          |
|------------------|----------------------------------|-------------------------------------|
| `text_display`   | Title / text / card              | `title`, `text`                     |
| `text_input`     | Text entry + submit              | `prompt`, `max_length`              |
| `button_grid`    | Choice / voting buttons          | `title?`, `buttons: [{ id, label }]` |
| `betting_control`| Numeric answer and stake inputs  | `min`, `max`, `bank`, `max_number`, `prompt`, `error?` |
| `player_list`    | Avatars + statuses               | `players: [{ id, name, emoji, is_active }]` |
| `leaderboard`    | Ranked scores                    | `scores: [{ player_id, name, score }]` |

A Lua round emits these via `render_screen(view)`, `render_host(view)`,
`render_player(id, view)` (`"*"` broadcasts to all players).

## Lua round hooks (server side)

The core calls into the active round:
- `on_start()`
- `on_player_action(player_id, payload)`
- `on_host_action(action, payload)`

There are no server-side timers: the host drives every phase transition via
buttons (`host_action`).

The round calls back into the core:
- `render_screen(view)`, `render_host(view)`, `render_player(id, view)`
- `add_score(player_id, points)`
- `play_sound(name)` — broadcasts `{ "type": "sound", "name": … }` to the room;
  clients map names to bundled audio assets (e.g. `tick`, `fail`, `win`,
  `reveal`, `story`, `timeout`).
- `finish_round()`

The engine also injects three globals before `on_start`: `players` (roster:
`{ id, name, emoji, score }`), `config` (the round's `config` object from the
game playlist), and `questions` (a non-empty `config.questions` array from
the playlist overrides the pack; otherwise contents of
`games/<module>/questions.json`, or `[]` when absent). Lua scripts run
sandboxed — `os`, `io`, `package`,
`debug`, `dofile`, `loadfile` are removed.

## Shipped rounds

| Module             | Player payloads                          | Host actions                                    |
|--------------------|------------------------------------------|-------------------------------------------------|
| `funniest_answer`  | `{text}` (input), `{choice: owner_id}` (vote, no self-votes) | `show` (all answers at once, anonymously), `vote`, `end_vote`, `finish` |
| `guess_the_answer` | `{text}` (input), `{choice: "opt:<n>"}` (guess; answer's owner excluded) | `show`, `reveal`, `award:<player_id>`, `next`, `finish` |
| `betting`          | `{stake, guess}` (integers) | `resolve`, `finish` |
| `new_year_challenge` | `{choice: player_id}` | `vote`, `end_vote`, `award` or `skip`, `finish` |
| `truth_or_lie`     | `{choice: "truth"\|"lie"}` (storyteller excluded) | `vote`, `truth`, `lie`, `plus:<pid>`, `minus:<pid>`, `next`, `finish` |
| `word_blitz`       | — (phones idle)                          | `out:<player_id>`, `finish`                     |

All rounds also accept `ping_pong`-style flow: rounds end via `finish_round()`
and the runtime advances the playlist automatically.

`guess_the_answer` requires each question to carry three host-authored
options: `config.questions = [{ "text": …, "options": ["…", "…", "…"] }]`.
During the guess phase every player except the answer's owner receives a
`button_grid` of 4 shuffled options (3 host options + the real answer, ids
`opt:1`…`opt:4`). On `reveal`, players who picked the real answer are awarded
`scoring.per_award` automatically; `award:<pid>` remains for manual awards.
The host reveals each answer before moving on.

Per-round rewards are configured under `config.scoring`: `per_vote` (Funniest
Answer), `per_award` (Guess the Answer), `per_guess` (Truth or Lie),
`survivor_bonus` (Word Blitz), `winner_bonus` (Betting, added per winner on
top of the bank share, defaults to zero), and `per_ping` (Ping-Pong).

**Reserved host action.** `host_action` with `action: "prev_round"` is handled
by the core (never forwarded to Lua): it steps back to the previous round (or
restarts the last round when the playlist is exhausted), rolls player scores
back to the snapshot taken when that round first started, and restarts the
round fresh. Players who joined later keep their current scores.

> **Status:** Stages 1–4 are implemented. Starting a session spawns a room
> runtime actor that owns the Lua engine, sequences the playlist, drains the
> command queue into audience-targeted broadcasts, and sequences rounds. See
> `games/ping_pong/round.lua` for a minimal working round.

## Reconnect

A player whose phone locks reconnects by opening the same WS URL with their
original `player_id` + `reconnect_token`. On connect the server sends a `state`
snapshot for the role — in the lobby it contains `{status: "lobby", scores}`
(built from the live roster); during a running game it contains
`{status, round_index, total_rounds, module, scores, view}` — so a rejoining
client can rebuild its UI immediately. `view` is the last SDUI view rendered
for that role/player in the current round (or `null` between rounds); the
runtime caches views per audience and clears them when the round advances.