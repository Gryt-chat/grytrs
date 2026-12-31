# The support bot as a container, built from the repository root:
#   docker build -f crates/gryt-bot/examples/support-bot/Dockerfile -t my-support-bot .
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS bot
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-core crates/gryt-core
COPY crates/gryt-bot crates/gryt-bot
# Only these crates are members: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-core", "crates/gryt-bot"]|' Cargo.toml \
 && cargo build --release -p gryt-bot --example support-bot \
 && strip -o /support-bot target/release/examples/support-bot

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6
RUN adduser -D -h /app -s /sbin/nologin bot && mkdir -p /data && chown bot:bot /data
WORKDIR /app

# Mount a volume here, or the bot is a stranger on every restart. See compose.yml.
ENV GRYT_IDENTITY_PATH=/data/gryt-bot-identity.json
VOLUME ["/data"]

COPY --from=bot /support-bot /usr/local/bin/support-bot
USER bot
CMD ["/usr/local/bin/support-bot"]
