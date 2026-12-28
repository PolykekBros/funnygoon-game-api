-- FunnyGoon initial schema: hosts, game definitions, sessions, players.

CREATE TABLE IF NOT EXISTS hosts (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    display_name TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS games (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    slug          TEXT NOT NULL UNIQUE,
    title         TEXT NOT NULL,
    description   TEXT NOT NULL DEFAULT '',
    rounds        JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_public     BOOLEAN NOT NULL DEFAULT false,
    owner_host_id UUID REFERENCES hosts(id) ON DELETE SET NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sessions (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id     UUID REFERENCES games(id) ON DELETE SET NULL,
    host_id     UUID NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
    room_code   TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'lobby',
    state       JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

-- A room code may be reused once a session is finished; only one live session per code.
CREATE UNIQUE INDEX IF NOT EXISTS sessions_live_code_idx
    ON sessions (room_code) WHERE status IN ('lobby', 'running');
CREATE INDEX IF NOT EXISTS sessions_host_idx ON sessions (host_id);

CREATE TABLE IF NOT EXISTS players (
    id                   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id           UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    name                 TEXT NOT NULL,
    emoji                TEXT NOT NULL DEFAULT '🙂',
    score                INTEGER NOT NULL DEFAULT 0,
    is_active            BOOLEAN NOT NULL DEFAULT true,
    reconnect_token_hash TEXT NOT NULL,
    joined_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS players_session_idx ON players (session_id);