# Mercury as a server: the program without speech, Hover and the Mac parts, and the interface.
# Build from the root of the source: docker build -f deploy/Dockerfile -t mercury .
# Hosts use amd64, a Mac with Apple silicon builds arm64. Both work from this one file.

FROM node:22-bookworm-slim AS interface
WORKDIR /src
RUN npm install --global pnpm@12
COPY apps/desktop/package.json apps/desktop/pnpm-lock.yaml apps/desktop/pnpm-workspace.yaml apps/desktop/
RUN pnpm --dir apps/desktop install --frozen-lockfile
COPY apps/desktop/src apps/desktop/src
COPY apps/desktop/public apps/desktop/public
COPY apps/desktop/index.html apps/desktop/signed-out.html apps/desktop/closed.html apps/desktop/sign-in.html apps/desktop/join.html apps/desktop/
COPY apps/desktop/vite.config.ts apps/desktop/tsconfig.json apps/desktop/
# The Help pages of the interface show these.
COPY docs/user.md docs/whats-new.md docs/
COPY docs/hosting docs/hosting
RUN pnpm --dir apps/desktop exec vite build

FROM rust:1.96-bookworm AS program
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo build --release --locked -p local-brain-server --no-default-features --bin local-brain

FROM debian:bookworm-slim
# ca-certificates: to reach model providers. setpriv, which gives up root, is part of the system.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 mercury && useradd --uid 10001 --gid 10001 --no-create-home mercury \
    && mkdir /data && chown 10001:10001 /data && chmod 700 /data
COPY --from=program /src/target/release/local-brain /usr/local/lib/mercury/local-brain
COPY --from=interface /src/apps/desktop/dist /usr/local/share/mercury
# `local-brain` in a shell of this image is this script, so that no file in /data ends up as root's.
COPY deploy/local-brain.sh /usr/local/bin/local-brain
RUN chmod 755 /usr/local/bin/local-brain
ENV HOME=/tmp PORT=8080
EXPOSE 8080
ENTRYPOINT ["local-brain"]
CMD ["server", "--data", "/data", "--host", "0.0.0.0", "--ui-dir", "/usr/local/share/mercury"]
