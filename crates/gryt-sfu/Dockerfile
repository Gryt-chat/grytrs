# The Rust SFU, configured with the same environment as the Go SFU's image.
# Built from the repository root: docker build -f crates/gryt-sfu/Dockerfile .
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS sfu
RUN apk add --no-cache build-base pkgconf
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-core crates/gryt-core
COPY crates/gryt-sfu crates/gryt-sfu
ARG VERSION=0.1.0
# Only these crates are members: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-core", "crates/gryt-sfu"]|' Cargo.toml \
 && GRYT_SFU_VERSION=${VERSION} cargo build --release -p gryt-sfu \
 && strip -o /gryt-sfu target/release/gryt-sfu

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6
RUN addgroup -g 1001 gryt && adduser -D -u 1001 -G gryt -h /app -s /sbin/nologin gryt
WORKDIR /app
COPY --from=sfu /gryt-sfu /usr/local/bin/gryt-sfu

USER gryt
# The Gryt server registers from another container, so in the image these listen on every interface.
ENV SFU_CONTROL_HOST=:: SFU_METRICS_HOST=::
EXPOSE 5005

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD wget -q -O /dev/null http://127.0.0.1:5005/health || exit 1

CMD ["/usr/local/bin/gryt-sfu"]
