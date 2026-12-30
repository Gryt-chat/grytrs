# The Rust push relay as a drop-in for the TS image: same port, user, /data and healthcheck.
# Built from the repository root: docker build -f crates/gryt-push/Dockerfile .
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS push
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-push crates/gryt-push
# Only this crate is a member: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-push"]|' Cargo.toml \
 && cargo build --release -p gryt-push \
 && strip -o /gryt-push target/release/gryt-push

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6
RUN addgroup -g 1001 gryt && adduser -D -u 1001 -G gryt -h /app -s /sbin/nologin gryt \
 && mkdir -p /data && chown gryt:gryt /data
WORKDIR /app
VOLUME ["/data"]

ARG VERSION=dev
ENV DATA_DIR=/data PUSH_VERSION=${VERSION}

COPY --from=push /gryt-push /usr/local/bin/gryt-push

USER gryt
EXPOSE 8080

# The TS image's check reads PORT too.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD wget -q -O /dev/null "http://127.0.0.1:${PORT:-8080}/healthz" || exit 1

CMD ["/usr/local/bin/gryt-push"]
