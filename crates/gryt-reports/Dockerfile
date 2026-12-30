# The Rust reports service as a drop-in for the TS image: same port, user, /data and healthcheck.
# Built from the repository root: docker build -f crates/gryt-reports/Dockerfile .
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS reports
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-core crates/gryt-core
COPY crates/gryt-reports crates/gryt-reports
# Only these crates are members: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-core", "crates/gryt-reports"]|' Cargo.toml \
 && cargo build --release -p gryt-reports \
 && strip -o /gryt-reports target/release/gryt-reports

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6
# uid 1001, as in the TS image, so a volume either one wrote stays readable by the other.
RUN addgroup -g 1001 gryt && adduser -D -u 1001 -G gryt -h /app -s /sbin/nologin gryt \
 && mkdir -p /data && chown gryt:gryt /data
WORKDIR /app
VOLUME ["/data"]

ARG VERSION=""
ENV DATA_DIR=/data REPORTS_VERSION=${VERSION}

# No React dashboard: /admin serves the plain pages unless REPORTS_UI_DIR points at a built one.
COPY --from=reports /gryt-reports /usr/local/bin/gryt-reports

USER gryt
EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
  CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1

CMD ["/usr/local/bin/gryt-reports"]
