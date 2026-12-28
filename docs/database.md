# Database Schema

PostgreSQL via `sqlx`. Migrations live in `migrations/` and run automatically on
server startup (`sqlx::migrate!`). Local DB is provided by **Podman**
(`compose.yaml`).

## Entity relationships

```mermaid
erDiagram
    hosts ||--o{ games : owns
    hosts ||--o{ sessions : hosts
    games ||--o{ sessions : "played as"
    sessions ||--o{ players : contains

    hosts {
        uuid id PK
        text display_name
        text token_hash UK
        timestamptz created_at
    }
    games {
        uuid id PK
        text slug UK
        text title
        text description
        jsonb rounds
        bool is_public
        uuid owner_host_id FK
        timestamptz created_at
        timestamptz updated_at
    }
    sessions {
        uuid id PK
        uuid game_id FK
        uuid host_id FK
        text room_code
        text status
        jsonb state
        timestamptz created_at
        timestamptz finished_at
    }
    players {
        uuid id PK
        uuid session_id FK
        text name
        text emoji
        int score
        bool is_active
        text reconnect_token_hash
        timestamptz joined_at
    }
```

## Tables

### `hosts`
Host accounts. `token_hash` is SHA-256 of the bearer token (unique). The raw
token is shown only once at creation.

### `games`
Reusable **game definitions** (content). `rounds` is a JSONB array of steps:
`[{ "module": "<lua-module-id>", "config": { … } }]`. `slug` is unique.
`owner_host_id` is `SET NULL` if the host is deleted (public games survive).

### `sessions`
A play session (room). `status`: `lobby | running | finished | aborted`.
`state` JSONB holds durable snapshots / final scores. `game_id` is `SET NULL` if
the definition is deleted (history survives). A **partial unique index** ensures
only one *live* (`lobby`/`running`) session per `room_code`; codes can be reused
after finish.

### `players`
Participants in a session. `reconnect_token_hash` (SHA-256) enables rejoin.
`score` and `is_active` track game progress; cascaded on session delete.

## Design notes

- **Content vs. history are separate:** `games` (definitions) and `sessions`
  (plays) both persist, per the project requirement to manage *and* record games.
- **Live state is not here:** realtime room state lives in RAM; the DB is the
  durable record. `sessions.state` is written on finish.
- **Tokens hashed at rest:** never store raw host/player tokens.
- **Runtime queries only:** handlers use `sqlx::query_as` etc., not compile-time
  `query!` macros, so the project builds without a live database.

## Adding a migration

Create `migrations/0002_<name>.sql`. Never edit an already-applied migration.
Migrations apply in filename order on next startup.