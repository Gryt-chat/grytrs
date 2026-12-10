# Builds and tests gryt-desktop on Linux. The second group only runs it headless: cage + grim (Wayland), Xvfb + import (X11), sway + the wlr portal + PipeWire (screen share).
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config curl git ca-certificates nodejs \
      libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libfreetype-dev libfontconfig-dev libdav1d-dev \
      cage grim xvfb imagemagick dbus-x11 libfontconfig1 libwayland-client0 libvulkan1 mesa-vulkan-drivers \
      pulseaudio pulseaudio-utils dunst xdg-utils desktop-file-utils gnome-keyring libsecret-tools \
      libavcodec60 sway xdg-desktop-portal xdg-desktop-portal-wlr pipewire wireplumber \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
