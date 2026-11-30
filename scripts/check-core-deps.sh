#!/usr/bin/env bash
set -euo pipefail

crates=("$@")
[ ${#crates[@]} -gt 0 ] || crates=(gryt-core gryt-session gryt-ffi)
args=()
for c in "${crates[@]}"; do args+=(-p "$c"); done

ui_crates='gpui|gpui_[a-z_]+|objc2-app-kit|objc2-ui-kit|objc2-user-notifications|cocoa|cocoa-foundation|winit|wgpu|gtk|gtk4|gdk|gdk4|x11rb|x11|xcb|wayland-client|smithay-client-toolkit|xkbcommon|android-activity|tao|wry|egui|iced|slint|softbuffer|raw-window-handle'
ui_features='^windows feature "(Win32_UI_[A-Za-z_]+|UI_[A-Za-z_]+)"'

tree=$(cargo tree "${args[@]}" -e normal,features --target all --prefix none)
found=$( { grep -E "^($ui_crates) v" <<<"$tree" || true; grep -E "$ui_features" <<<"$tree" || true; } | sed 's/ (\*)$//' | sort -u)

if [ -n "$found" ]; then
  echo "${crates[*]} must not depend on a UI toolkit or platform UI (CORE.md). Found:"
  echo "$found"
  echo "See what pulls one in: cargo tree -e normal --target all -i <crate>"
  exit 1
fi
echo "${crates[*]}: no UI dependencies"
