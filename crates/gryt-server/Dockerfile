# The Rust server as a drop-in for the TS server's image: same port, user, /data, healthcheck and admin commands.
# Built from the repository root: docker build -f crates/gryt-server/Dockerfile .
# With --target with-browser it also has Chromium, for the shared browser.
FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6 AS dav1d
RUN apk add --no-cache build-base meson nasm pkgconf samurai
WORKDIR /build
# The dav1d the image worker's Dockerfile pins, for AVIF decoding in-process.
ARG DAV1D_VERSION=1.5.4
ARG DAV1D_SHA256=686616b7c69eb88d44459391ab25cac13b6647a3b288835c5784e71c1514a5c5
RUN wget -q "https://download.videolan.org/pub/videolan/dav1d/${DAV1D_VERSION}/dav1d-${DAV1D_VERSION}.tar.xz" \
 && printf '%s  %s\n' "$DAV1D_SHA256" "dav1d-${DAV1D_VERSION}.tar.xz" | sha256sum -c - \
 && tar xf "dav1d-${DAV1D_VERSION}.tar.xz" && cd "dav1d-${DAV1D_VERSION}" \
 && meson setup build --buildtype=release --default-library=static --prefix=/opt/dav1d --libdir=lib \
      -Denable_tools=false -Denable_tests=false -Denable_examples=false \
 && ninja -C build install

FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS server
RUN apk add --no-cache build-base nasm pkgconf curl
COPY --from=dav1d /opt/dav1d /opt/dav1d
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-core crates/gryt-core
COPY crates/gryt-image-worker crates/gryt-image-worker
COPY crates/gryt-server crates/gryt-server
# Only these crates are members: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-core", "crates/gryt-image-worker", "crates/gryt-server"]|' Cargo.toml \
 && PKG_CONFIG_PATH=/opt/dav1d/lib/pkgconfig SYSTEM_DEPS_DAV1D_LINK=static \
    cargo build --release -p gryt-server \
 && strip -o /gryt-server target/release/gryt-server

# The shared browser's host opens ffmpeg and the GPU's libraries at run time, which a static musl program can't.
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS browser
RUN apk add --no-cache build-base pkgconf
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-core crates/gryt-core
COPY crates/gryt-browser crates/gryt-browser
COPY crates/gryt-desktop/src/h264_linux.rs crates/gryt-desktop/src/h264_linux.rs
RUN sed -i 's|^members = .*|members = ["crates/gryt-core", "crates/gryt-browser"]|' Cargo.toml \
 && RUSTFLAGS="-C target-feature=-crt-static" cargo build --release -p gryt-browser \
 && strip -o /gryt-browser target/release/gryt-browser
COPY crates/gryt-server/docker/browser/pwrite.c ./
RUN cc -O2 -Wall -Werror -shared -fPIC -o /gryt-pwrite.so pwrite.c

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6 AS plain
# GNU tar, as in the TS image: the archive commands pass -C twice, and busybox tar honours only the last.
RUN apk add --no-cache tar
# uid 1001, as in the TS image, so a volume either one wrote stays readable by the other.
RUN addgroup -g 1001 gryt && adduser -D -u 1001 -G gryt -h /app -s /sbin/nologin gryt \
 && mkdir -p /data && chown gryt:gryt /data
WORKDIR /app

ARG VERSION=1.0.0
ENV NODE_ENV=production SERVER_VERSION=${VERSION}
# Docker's port mapping can make every outside client look like a LAN address, and mDNS stays inside the bridge network.
ENV GRYT_LAN_JOIN=false GRYT_MDNS=false
# Scraped from another container, so in the image metrics listen on every interface.
ENV METRICS_HOST=0.0.0.0

COPY --from=server /gryt-server /usr/local/bin/gryt-server
COPY crates/gryt-server/docker/node /usr/local/bin/node

USER gryt
EXPOSE 5000

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD wget -q -O /dev/null http://127.0.0.1:5000/health || exit 1

CMD ["/usr/local/bin/gryt-server"]

FROM plain AS with-browser
USER root
# What the shared browser runs, draws and encodes with. It stays off until GRYT_BROWSER=on.
RUN apk add --no-cache chromium ffmpeg-libavcodec ffmpeg-libavfilter libgcc mesa-gbm mesa-egl mesa-gles mesa-va-gallium font-liberation font-noto font-noto-emoji \
 && if [ "$(uname -m)" = x86_64 ]; then apk add --no-cache intel-media-driver; fi
COPY crates/gryt-server/docker/browser/policy.json /etc/chromium/policies/managed/gryt.json
COPY crates/gryt-server/docker/browser/chromium.conf /etc/chromium/gryt.conf
COPY --from=browser /gryt-pwrite.so /usr/local/lib/gryt-pwrite.so
COPY --from=browser /gryt-browser /usr/local/bin/gryt-browser
USER gryt

# Last, so a build that names no target is the one without the browser.
FROM plain
