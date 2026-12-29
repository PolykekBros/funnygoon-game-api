# REST API Reference

Base URL: `http://localhost:8090`. All bodies are JSON. Errors use:

```json
{ "error": { "code": "not_found", "message": "resource not found" } }
```

Auth: send `Authorization: Bearer <host-token>` where marked 🔒.

## Health

| Method | Path        | Auth | Description           |
|--------|-------------|------|-----------------------|
| GET    | `/healthz`  | —    | Liveness probe        |
| GET    | `/metrics`  | —    | Prometheus text metrics (rooms, connections, counters) |

## Hosts

| Method | Path             | Auth | Description                          |
|--------|------------------|------|--------------------------------------|
| POST   | `/api/hosts`     | —    | Register host; returns token (once)  |
| GET    | `/api/hosts/me`  | 🔒   | Current host profile                 |

**POST /api/hosts**
```json
// request
{ "display_name": "Kirill" }
// response 200
{ "host": { "id": "…", "display_name": "Kirill", "created_at": "…" },
  "token": "a1b2c3…" }
```

## Games (content definitions)

A *game* is a reusable definition: metadata + an ordered `rounds` playlist
referencing Lua modules by id.

| Method | Path              | Auth | Description                          |
|--------|-------------------|------|--------------------------------------|
| GET    | `/api/games`      | opt  | List public games (+ own if authed)  |
| GET    | `/api/games/{id}` | opt  | Get one game                         |
| POST   | `/api/games`      | 🔒   | Create game                          |
| PATCH  | `/api/games/{id}` | 🔒   | Edit game (owner only)               |
| DELETE | `/api/games/{id}` | 🔒   | Delete game (owner only)             |

**POST /api/games**
```json
{
  "slug": "party-night-1",
  "title": "Вечеринка #1",
  "description": "Набор раундов для вечеринки",
  "is_public": true,
  "rounds": [
    { "module": "funniest_answer", "config": { "question": "Свой вопрос?" } },
    { "module": "betting", "config": {} }
  ]
}
```

`PATCH` accepts any subset of `title`, `description`, `rounds`, `is_public`.

## Sessions (rooms / play history)

| Method | Path                          | Auth | Description                       |
|--------|-------------------------------|------|-----------------------------------|
| POST   | `/api/sessions`               | 🔒   | Open a room (lobby)               |
| GET    | `/api/sessions`               | 🔒   | Host's session history            |
| GET    | `/api/sessions/{code}`        | —    | Public room info + players        |
| POST   | `/api/sessions/{code}/join`   | —    | Player joins; gets reconnect token|
| POST   | `/api/sessions/{code}/start`  | 🔒   | Start the game                    |
| POST   | `/api/sessions/{code}/finish` | 🔒   | Finish; persist final scores      |
| DELETE | `/api/sessions/{code}`        | 🔒   | Abort / remove session            |
| POST   | `/api/sessions/{code}/players/{pid}/score` | 🔒 | Host manual `+/-` score |
| DELETE | `/api/sessions/{code}/players/{pid}`       | 🔒 | Kick player from room   |

**POST /api/sessions/{code}/players/{pid}/score**
```json
// request
{ "delta": 100 }        // negative values subtract
// response 200 (lobby)
{ "ok": true, "score": 300 }
// response 200 (running game — applied asynchronously by the runtime)
{ "ok": true }
```

Works in lobby and during a running game (routed through the room runtime so
Lua state and broadcasts stay consistent). A `scores` message is broadcast.
`DELETE …/players/{pid}` returns `204 No Content` and marks the player inactive.

**POST /api/sessions**
```json
// request
{ "game_id": "uuid-or-null" }
// response 200
{ "session": { "id": "…", "room_code": "ABCD", "status": "lobby", … },
  "room_code": "ABCD" }
```

**POST /api/sessions/{code}/join**
```json
// request
{ "name": "Аня", "emoji": "🦊" }
// response 200
{ "player": { "id": "…", "name": "Аня", "emoji": "🦊", "score": 0, … },
  "reconnect_token": "…", "session_id": "…" }
```

Session `status` values: `lobby` → `running` → `finished` (or `aborted`).

## Limits

- **Room capacity**: `MAX_PLAYERS` (default 12) players per room; joining a
  full room returns `409` with `"room is full"`. A kicked player frees a slot.
- **Rate limiting** (token bucket, per client IP): host registration bursts
  up to 60 then 1/s; joins burst up to 60 then 2/s. Exceeding returns `429`
  with code `rate_limited`.
- **WS throttle**: each connection may send `WS_RATE_PER_SEC` (default 10)
  messages/s sustained, burst 2×. Excess messages are dropped and answered
  with `{ "type": "error", "message": "rate limited: slow down" }`; the
  connection stays open.

## WebSocket

| Method | Path         | Description                     |
|--------|--------------|---------------------------------|
| GET    | `/ws/{code}` | Upgrade to WebSocket for a room |

Query params: `role=screen|host|player`, `token`, `player_id`.
See [protocol.md](protocol.md) for the message format.

## Quick start (curl)

```bash
# register host
TOKEN=$(curl -s localhost:8090/api/hosts -H 'content-type: application/json' \
  -d '{"display_name":"Kirill"}' | jq -r .token)

# create a game
curl -s localhost:8090/api/games -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"slug":"demo","title":"Демо","rounds":[{"module":"funniest_answer"}]}'

# open a room
curl -s localhost:8090/api/sessions -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' -d '{}'
```