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
{ "type": "round",  "event": "started", "module": "funniest_answer", "index": 1, "total": 3 }
{ "type": "timer",  "seconds": 30 }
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
| `scores`, `round`, `timer`, `error` | everyone in the room           |

`round.event` values: `started` (a round began; `module`, `index`, `total`
set), `completed` (playlist exhausted — leaderboard shown, host then calls
`POST /api/sessions/{code}/finish`), `finished` (host ended the game; final
scores persisted). Between rounds the server broadcasts a `scores` leaderboard.
`index` is the 1-based playlist position; `total` is the playlist length.

## SDUI primitives (`view.type`)

| Type             | Purpose                          | Key fields                          |
|------------------|----------------------------------|-------------------------------------|
| `text_display`   | Title / text / card              | `title`, `text`                     |
| `text_input`     | Text entry + submit              | `prompt`, `max_length`              |
| `button_grid`    | Choice / voting buttons          | `buttons: [{ id, label }]`          |
| `betting_control`| Stake slider + number guess      | `min`, `max`, `bank`                |
| `timer`          | Countdown                        | `seconds`                           |
| `player_list`    | Avatars + statuses               | `players: [{ id, name, emoji, is_active }]` |
| `leaderboard`    | Ranked scores                    | `scores: [{ player_id, name, score }]` |

A Lua round emits these via `render_screen(view)`, `render_host(view)`,
`render_player(id, view)` (`"*"` broadcasts to all players).

## Lua round hooks (server side)

The core calls into the active round:
- `on_start()`
- `on_player_action(player_id, payload)`
- `on_host_action(action, payload)`
- `on_timer_end()`

The round calls back into the core:
- `render_screen(view)`, `render_host(view)`, `render_player(id, view)`
- `add_score(player_id, points)`
- `start_timer(seconds)`
- `finish_round()`

The engine also injects two globals before `on_start`: `players` (roster:
`{ id, name, emoji, score, is_active }`) and `config` (the round's `config`
object from the game playlist). Lua scripts run sandboxed — `os`, `io`,
`package`, `debug`, `dofile`, `loadfile` are removed.

> **Status:** Stage 2 is implemented. Starting a session spawns a room runtime
> actor that owns the Lua engine, sequences the playlist, drains the command
> queue into audience-targeted broadcasts, and drives timers. See
> `games/ping_pong/round.lua` for a minimal working round.

## Reconnect

A player whose phone locks reconnects by opening the same WS URL with their
original `player_id` + `reconnect_token`. On connect the server sends a `state`
snapshot for the role (lobby view, or the running game's current scores/round
info), so a rejoining client can rebuild its UI immediately.