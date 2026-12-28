# FunnyGoon Game API — Documentation

Backend server for the FunnyGoon Jackbox-style party-game framework.

| Document                          | Contents                                        |
|-----------------------------------|-------------------------------------------------|
| [architecture.md](architecture.md)| Components, state model, SDUI, round lifecycle  |
| [api.md](api.md)                  | REST endpoints + curl quick start               |
| [protocol.md](protocol.md)        | WebSocket messages + SDUI primitives + Lua hooks|
| [database.md](database.md)        | PostgreSQL schema + ER diagram                  |
| [roadmap.md](roadmap.md)          | Staged development plan                         |
| [deploy.md](deploy.md)            | Container image + production deployment (Podman)|

See also the repository [AGENTS.md](../AGENTS.md) for contributor/agent guidance.

## TL;DR

```bash
podman compose -f compose.yaml up -d   # PostgreSQL
cp .env.example .env
cargo run                              # migrations auto-apply
curl localhost:8090/healthz
```

**Principle:** the Rust core is game-agnostic. Rounds are Lua scripts in `games/`;
clients render Server-Driven UI JSON. PostgreSQL stores game definitions and
session history; live rooms live in RAM.