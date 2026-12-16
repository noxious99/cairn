# Cairn server image for Render (or any Docker host).
# Builds the web UI, then the Rust server with the UI embedded, into a small image.

FROM node:24-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-slim-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# The desktop app is a workspace member; its manifest must exist, but it isn't built here.
COPY apps/desktop/Cargo.toml apps/desktop/build.rs ./apps/desktop/
COPY apps/desktop/src ./apps/desktop/src
COPY --from=web /src/web/dist ./web/dist
RUN cargo build --release --locked -p cairn-server --bin cairn-hub

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=server /src/target/release/cairn-hub /usr/local/bin/cairn-hub
ENV HOST=0.0.0.0 PORT=8080 RUST_LOG=info,sqlx=warn
EXPOSE 8080
USER nobody
CMD ["cairn-hub"]
