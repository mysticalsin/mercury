# syntax=docker/dockerfile:1.7
#
# Mercury Enterprise Multi-Stage Dockerfile (On-Prem Silo & Multi-Tenant SaaS)
# Optimized for BuildKit layer caching:
#   1. UI dependencies cached via `pnpm fetch` (lockfile-only layer) before copying UI source.
#   2. Rust dependencies compiled via `cargo-chef cook` before copying Rust `src/` files.
#   3. Pure-Rust headless server build (`--no-default-features`) drops Whisper/CMake/C++ (~40% faster, ~60% smaller).
#   4. Distroless non-root runtime (`gcr.io/distroless/cc-debian12:nonroot`, UID 65532) with native Rust HEALTHCHECK.

# ---- Stage 1: Frontend dependencies (invalidates ONLY when pnpm-lock.yaml changes) ----
FROM node:22-bookworm-slim AS ui-deps
WORKDIR /app/apps/desktop
RUN corepack enable && corepack prepare pnpm@10.12.1 --activate
COPY apps/desktop/package.json apps/desktop/pnpm-lock.yaml ./
RUN --mount=type=cache,id=mercury-pnpm-store,target=/root/.local/share/pnpm/store \
    pnpm fetch --frozen-lockfile

# ---- Stage 2: Frontend bundle build ----
FROM ui-deps AS ui-build
COPY apps/desktop/tsconfig.json apps/desktop/vite.config.ts apps/desktop/pnpm-workspace.yaml ./
COPY apps/desktop/index.html apps/desktop/closed.html apps/desktop/signed-out.html apps/desktop/sign-in.html apps/desktop/join.html ./
COPY docs /app/docs
COPY apps/desktop/public ./public
COPY apps/desktop/src ./src
RUN --mount=type=cache,id=mercury-pnpm-store,target=/root/.local/share/pnpm/store \
    pnpm install --offline --frozen-lockfile && \
    pnpm build

# ---- Stage 3: Rust cargo-chef planner ----
FROM rust:slim-bookworm AS chef
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo chef prepare --recipe-path recipe.json

# ---- Stage 4: Rust dependency cache layer (invalidates ONLY when Cargo.toml / Cargo.lock change) ----
FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN --mount=type=cache,id=mercury-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=mercury-cargo-git,target=/usr/local/cargo/git \
    cargo chef cook --release --locked --recipe-path recipe.json \
      --package local-brain-server --no-default-features --bin local-brain

# ---- Stage 5: Application compilation ----
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN --mount=type=cache,id=mercury-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=mercury-cargo-git,target=/usr/local/cargo/git \
    cargo build --release --locked \
      --package local-brain-server --no-default-features --bin local-brain && \
    strip target/release/local-brain && \
    mkdir -p /var/lib/mercury/vault /var/lib/mercury/state

# ---- Stage 6: Minimal Distroless Non-Root Runtime ----
FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
LABEL org.opencontainers.image.title="Mercury by Rain (Enterprise Server)" \
      org.opencontainers.image.description="Pure-Rust multi-tenant & on-prem regulated enterprise brain server" \
      org.opencontainers.image.vendor="Rain"

WORKDIR /srv/mercury
COPY --from=builder --chown=65532:65532 /app/target/release/local-brain /usr/local/bin/local-brain
COPY --from=builder --chown=65532:65532 /var/lib/mercury /var/lib/mercury
COPY --from=ui-build --chown=65532:65532 /app/apps/desktop/dist /srv/mercury/ui

ENV MERCURY_MODE="on-prem" \
    MERCURY_HOST="0.0.0.0" \
    MERCURY_PORT="47200" \
    MERCURY_VAULT="/var/lib/mercury/vault" \
    MERCURY_STATE_DIR="/var/lib/mercury/state" \
    MERCURY_UI_DIR="/srv/mercury/ui" \
    MERCURY_LOG_FORMAT="json" \
    RUST_LOG="info,local_brain_server=info"

VOLUME ["/var/lib/mercury/vault", "/var/lib/mercury/state"]
EXPOSE 47200

USER 65532:65532

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
  CMD ["/usr/local/bin/local-brain", "healthcheck", "--url", "http://127.0.0.1:47200/healthz"]

ENTRYPOINT ["/usr/local/bin/local-brain"]
CMD ["serve"]
