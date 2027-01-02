# The image worker with the Rust binary in the image jail where the Node one has node and sharp.
# Built from the repository root: docker build -f crates/gryt-image-worker/Dockerfile .
FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6 AS sources
WORKDIR /build
# ffmpeg, dav1d and SVT-AV1 as the Node worker's Dockerfile pins them, and its ffjail.c by commit.
ARG FFMPEG_VERSION=9.0.2
ARG FFMPEG_SHA256=8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e
ARG DAV1D_VERSION=1.5.4
ARG DAV1D_SHA256=686616b7c69eb88d44459391ab25cac13b6647a3b288835c5784e71c1514a5c5
ARG SVTAV1_VERSION=4.2.0
ARG SVTAV1_SHA256=c7b13c4a84bd3751aa35fcc72be13e6875467e7c2216879251a486e5b1e4e740
ARG FFJAIL_COMMIT=9df8a563a3feb8fe3585f6e36453154997a4296d
ARG FFJAIL_SHA256=1ed1fb5a123334166a3a34ef093410f04affd4bd96aa12822a593635944f1b39
RUN wget -q "https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz" \
 && wget -q -O svtav1.tar.gz "https://gitlab.com/AOMediaCodec/SVT-AV1/-/archive/v${SVTAV1_VERSION}/SVT-AV1-v${SVTAV1_VERSION}.tar.gz" \
 && wget -q "https://download.videolan.org/pub/videolan/dav1d/${DAV1D_VERSION}/dav1d-${DAV1D_VERSION}.tar.xz" \
 && wget -q -O ffjail.c "https://raw.githubusercontent.com/Gryt-chat/image-worker/${FFJAIL_COMMIT}/jail/ffjail.c" \
 && printf '%s  %s\n' \
      "$FFMPEG_SHA256" "ffmpeg-${FFMPEG_VERSION}.tar.xz" \
      "$DAV1D_SHA256" "dav1d-${DAV1D_VERSION}.tar.xz" \
      "$SVTAV1_SHA256" "svtav1.tar.gz" \
      "$FFJAIL_SHA256" "ffjail.c" | sha256sum -c - \
 && tar xf "ffmpeg-${FFMPEG_VERSION}.tar.xz" && tar xf "dav1d-${DAV1D_VERSION}.tar.xz" && tar xf svtav1.tar.gz \
 && mv "ffmpeg-${FFMPEG_VERSION}" ffmpeg && mv "dav1d-${DAV1D_VERSION}" dav1d && mv "SVT-AV1-v${SVTAV1_VERSION}" svtav1

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6 AS ffmpeg
RUN apk add --no-cache build-base linux-headers meson nasm pkgconf zlib-dev zlib-static cmake samurai
COPY --from=sources /build /build
WORKDIR /build
RUN cd dav1d \
 && meson setup build --buildtype=release --default-library=static --prefix=/opt/dav1d --libdir=lib \
      -Denable_tools=false -Denable_tests=false -Denable_examples=false \
 && ninja -C build install
RUN cd svtav1 \
 && cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DBUILD_APPS=OFF \
      -DBUILD_TESTING=OFF -DCMAKE_INSTALL_PREFIX=/opt/svtav1 -DCMAKE_INSTALL_LIBDIR=lib \
 && cmake --build build && cmake --install build
# The Node worker's configure line, plus h264_metadata so filter_units can read H.264, and null with its encoders for the probe.
RUN cd ffmpeg \
 && PKG_CONFIG_PATH=/opt/dav1d/lib/pkgconfig:/opt/svtav1/lib/pkgconfig ./configure \
      --enable-pic --pkg-config-flags=--static --extra-ldexeflags=-static-pie \
      --extra-cflags="-fstack-protector-strong -D_FORTIFY_SOURCE=2" --extra-ldflags="-Wl,-z,relro,-z,now" \
      --disable-everything --disable-autodetect --disable-network \
      --disable-doc --disable-debug --disable-ffprobe --disable-ffplay \
      --disable-avdevice \
      --enable-zlib --enable-libdav1d --enable-libsvtav1 \
      --enable-protocol=fd,pipe \
      --enable-demuxer=mov,matroska \
      --enable-decoder=h264,hevc,vp8,vp9,libdav1d,aac,mp3,mp3float,opus,vorbis,flac,pcm_s16le,pcm_f32le \
      --enable-parser=h264,hevc,vp8,vp9,av1,aac,mpegaudio,opus,vorbis,flac \
      --enable-encoder=png,libsvtav1,aac,wrapped_avframe,pcm_s16le --enable-muxer=image2pipe,mp4,null \
      --enable-filter=scale,fps,crop,setsar,format,aresample,aformat,anull \
      --enable-bsf=filter_units,h264_metadata \
 && make -j"$(nproc)" ffmpeg \
 && ./ffmpeg -hide_banner -h muxer=null | grep -q "^Muxer null" \
 && mkdir /out && strip -o /out/ffmpeg ffmpeg
RUN gcc -O2 -Wall -Wextra -Werror -fstack-protector-strong -D_FORTIFY_SOURCE=2 -static-pie \
      -o /out/ffjail /build/ffjail.c

# A static musl binary, so the jail holds that one file and no shared libraries.
FROM rust:1.99-alpine3.24@sha256:44819b27be4c97b0e4d7203bd2e02c4820f97700211b6a37fb4c246a2de59383 AS worker
RUN apk add --no-cache build-base nasm pkgconf
COPY --from=ffmpeg /opt/dav1d /opt/dav1d
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/gryt-image-worker crates/gryt-image-worker
# Only this crate is a member: the others pull GPUI from git. Versions still come from Cargo.lock.
RUN sed -i 's|^members = .*|members = ["crates/gryt-image-worker"]|' Cargo.toml \
 && PKG_CONFIG_PATH=/opt/dav1d/lib/pkgconfig SYSTEM_DEPS_DAV1D_LINK=static \
    cargo build --release -p gryt-image-worker \
 && strip -o /gryt-image-worker target/release/gryt-image-worker

FROM alpine:3.24@sha256:294b683cb724975bec92580e1e685676bd4b50bda910ddb8c51d4cabeaec77e6
RUN apk add --no-cache setpriv
COPY --from=ffmpeg /out/ffmpeg /opt/gryt-ff/jail/ffmpeg
COPY --from=ffmpeg /out/ffjail /usr/local/bin/ffjail
# The worker and the image jail run the same binary; in the jail it only ever gets `reencode <use>`.
COPY --from=worker /gryt-image-worker /usr/local/bin/gryt-image-worker
COPY --from=worker /gryt-image-worker /opt/gryt-image/jail/gryt-image-worker
COPY crates/gryt-image-worker/docker/entrypoint.sh /usr/local/bin/gryt-entrypoint

RUN addgroup -g 1001 gryt && adduser -D -u 1001 -G gryt -h /app -s /sbin/nologin gryt \
 && addgroup -g 1002 gryt-ff && adduser -D -H -u 1002 -G gryt-ff -h /nonexistent -s /sbin/nologin gryt-ff \
 && addgroup -g 1003 gryt-img && adduser -D -H -u 1003 -G gryt-img -h /nonexistent -s /sbin/nologin gryt-img \
 && chmod 0555 /opt/gryt-ff/jail /opt/gryt-ff/jail/ffmpeg /opt/gryt-image/jail /opt/gryt-image/jail/gryt-image-worker \
 && install -d -m 0750 -g gryt /run/gryt-ff \
 && mkdir -p /data && chown gryt:gryt /data
ENV FFJAIL_SOCKET=/run/gryt-ff/ffjail.sock IMAGEJAIL_SOCKET=/run/gryt-ff/imagejail.sock
WORKDIR /app
ENV NODE_ENV=production HEALTH_HOST=0.0.0.0

ARG IMAGE_WORKER_VERSION=""
ENV IMAGE_WORKER_VERSION=$IMAGE_WORKER_VERSION

EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
  CMD wget -q -O /dev/null http://127.0.0.1:8080/ || exit 1

# No USER: the entrypoint starts both jails as root, then runs the worker as gryt.
ENTRYPOINT ["/usr/local/bin/gryt-entrypoint"]
CMD ["/usr/local/bin/gryt-image-worker"]
