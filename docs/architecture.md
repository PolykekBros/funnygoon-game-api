# Architecture Overview

FunnyGoon is a Jackbox-style party-game framework. This repository is the
**backend server**. The guiding principle: **the core knows nothing about game
rules**. Rounds are external Lua scripts; clients render Server-Driven UI.

## Components

```mermaid
flowchart LR
    subgraph Clients["Flutter clients (separate repo)"]
        TV["Screen (TV/Web)"]
        HOST["Host remote"]
        PHONE["Player phones"]
    end

    subgraph Server["funnygoon-game-api (Rust)"]
        REST["REST API (axum)"]
        WS["WebSocket rooms"]
        LUA["Lua round engine (mlua)"]
        RAM["In-RAM room state"]
    end

    PG[("PostgreSQL")]

    TV -- "WS /ws/:code?role=screen" --> WS
    HOST -- "WS + REST (Bearer token)" --> WS
    PHONE -- "REST join + WS" --> WS
    HOST -- "REST manage games/sessions" --> REST
    REST --> PG
    WS --> RAM
    WS <--> LUA
    LUA -- "render / add_score / finish" --> RAM
    RAM -- "broadcast SDUI JSON" --> WS
    REST -- "persist results" --> PG
```

## Two kinds of state

1. **Durable (PostgreSQL):** hosts, game definitions (content), session records,
   players, final scores. Survives restarts; queried via REST.
2. **Live (RAM):** active rooms, current phase, timers, per-player UI. Held in
   `AppState.rooms` (`Arc<RwLock<HashMap<code, Room>>>`). Authoritative during
   play; flushed to PostgreSQL when a session finishes.

## Server-Driven UI (SDUI)

The Flutter client ships a fixed set of UI primitives (`text_display`,
`text_input`, `button_grid`, `betting_control`, `timer`, `player_list`,
`leaderboard`). A Lua round emits JSON describing which primitive to show and
with what data; the client renders it and sends back `player_action` /
`host_action` events. Adding a new round never requires a client rebuild.

## Round lifecycle

```mermaid
sequenceDiagram
    participant H as Host
    participant S as Server (Rust)
    participant L as Lua round
    participant P as Players
    H->>S: POST /sessions (open room)
    P->>S: POST /sessions/:code/join
    H->>S: POST /sessions/:code/start
    S->>L: on_start()
    L-->>S: render_screen / render_player / start_timer
    S-->>P: SDUI render (WS)
    P->>S: player_action
    S->>L: on_player_action(id, payload)
    H->>S: host_action
    S->>L: on_host_action(action, payload)
    L-->>S: add_score / finish_round
    S-->>H: scores / round event
    H->>S: POST /sessions/:code/finish
    S->>S: persist final scores to PostgreSQL
```

## Auth model

- **Host token:** created via `POST /api/hosts`, returned once, stored as a
  SHA-256 hash. Required for game CRUD, session management, and `role=host` WS.
- **Player reconnect token:** issued on join, stored hashed. Lets a phone rejoin
  after screen lock via `role=player` WS with `player_id` + token.
- **Screen:** read-only, no auth (it only displays public room state).

## Why these choices

- **PostgreSQL** — durable content + history, ready for multi-instance/cloud.
- **RAM rooms** — low-latency realtime; party games are short-lived.
- **mlua sandbox** — safely run untrusted round scripts in-process.
- **Single binary** — Rust can serve the compiled Flutter Web static files too,
  so deployment is one container (see roadmap Stage 4).