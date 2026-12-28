# FunnyGoon Game API — multi-stage OCI image (build with Podman).
#
#   podman build -t funnygoon-game-api -f Containerfile .
#
# Optional: include the compiled Flutter Web client by placing it in ./web
# before building (it is served with SPA fallback via WEB_DIR=/app/web).
# Without ./web the image is API-only.

# ---- Build stage -----------------------------------------------------------
FROM docker.io/library/rust:1-slim AS build
WORKDIR /src

# mlua vendored Lua 5.4 needs a C compiler + make.
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
COPY tests ./tests
RUN cargo build --release --locked

# ---- Runtime stage ---------------------------------------------------------
FROM docker.io/library/debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 funnygoon

WORKDIR /app
COPY --from=build /src/target/release/funnygoon-game-api /app/funnygoon-game-api
COPY games /app/games
COPY migrations /app/migrations
# Flutter Web build output. Always present in the build context: the repo
# ships web/.gitkeep, and a real Flutter build replaces/adds files next to it.
COPY web /app/web

ENV BIND_ADDR=0.0.0.0:8080 \
    GAMES_DIR=/app/games \
    WEB_DIR=/app/web \
    RUST_LOG=funnygoon_game_api=info,tower_http=info

USER funnygoon
EXPOSE 8080
ENTRYPOINT ["/app/funnygoon-game-api"]
