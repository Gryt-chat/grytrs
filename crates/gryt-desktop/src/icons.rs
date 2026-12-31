use std::borrow::Cow;

use gpui::{px, svg, AnyElement, IntoElement, Styled};

pub const ICONS: &[(&str, &[u8])] = &[
    ("icons/table-bold.svg", include_bytes!("../assets/icons/table-bold.svg")),
    ("icons/caret-up-bold.svg", include_bytes!("../assets/icons/caret-up-bold.svg")),
    ("icons/bookmark-simple-fill.svg", include_bytes!("../assets/icons/bookmark-simple-fill.svg")),
    ("icons/code-block-bold.svg", include_bytes!("../assets/icons/code-block-bold.svg")),
    ("icons/arrow-counter-clockwise-bold.svg", include_bytes!("../assets/icons/arrow-counter-clockwise-bold.svg")),
    ("icons/film-strip-regular.svg", include_bytes!("../assets/icons/film-strip-regular.svg")),
    ("icons/speaker-low-fill.svg", include_bytes!("../assets/icons/speaker-low-fill.svg")),
    ("icons/speaker-x-fill.svg", include_bytes!("../assets/icons/speaker-x-fill.svg")),
    ("icons/airplane-tilt-bold.svg", include_bytes!("../assets/icons/airplane-tilt-bold.svg")),
    ("icons/archive-fill.svg", include_bytes!("../assets/icons/archive-fill.svg")),
    ("icons/arrow-bend-up-left-bold.svg", include_bytes!("../assets/icons/arrow-bend-up-left-bold.svg")),
    ("icons/arrow-bend-up-left-fill.svg", include_bytes!("../assets/icons/arrow-bend-up-left-fill.svg")),
    ("icons/arrow-circle-down-fill.svg", include_bytes!("../assets/icons/arrow-circle-down-fill.svg")),
    ("icons/arrow-circle-up-right-fill.svg", include_bytes!("../assets/icons/arrow-circle-up-right-fill.svg")),
    ("icons/arrow-circle-up-fill.svg", include_bytes!("../assets/icons/arrow-circle-up-fill.svg")),
    ("icons/arrow-down-bold.svg", include_bytes!("../assets/icons/arrow-down-bold.svg")),
    ("icons/arrow-square-out-fill.svg", include_bytes!("../assets/icons/arrow-square-out-fill.svg")),
    ("icons/arrow-square-out-bold.svg", include_bytes!("../assets/icons/arrow-square-out-bold.svg")),
    ("icons/cloud-fill.svg", include_bytes!("../assets/icons/cloud-fill.svg")),
    ("icons/sparkle-fill.svg", include_bytes!("../assets/icons/sparkle-fill.svg")),
    ("icons/arrow-up-bold.svg", include_bytes!("../assets/icons/arrow-up-bold.svg")),
    ("icons/arrows-clockwise-bold.svg", include_bytes!("../assets/icons/arrows-clockwise-bold.svg")),
    ("icons/arrows-clockwise-fill.svg", include_bytes!("../assets/icons/arrows-clockwise-fill.svg")),
    ("icons/arrows-in-simple-bold.svg", include_bytes!("../assets/icons/arrows-in-simple-bold.svg")),
    ("icons/arrows-left-right-fill.svg", include_bytes!("../assets/icons/arrows-left-right-fill.svg")),
    ("icons/arrows-out-simple-bold.svg", include_bytes!("../assets/icons/arrows-out-simple-bold.svg")),
    ("icons/at-bold.svg", include_bytes!("../assets/icons/at-bold.svg")),
    ("icons/bell.svg", include_bytes!("../assets/icons/bell.svg")),
    ("icons/bell-fill.svg", include_bytes!("../assets/icons/bell-fill.svg")),
    ("icons/bell-simple-fill.svg", include_bytes!("../assets/icons/bell-simple-fill.svg")),
    ("icons/bell-slash-fill.svg", include_bytes!("../assets/icons/bell-slash-fill.svg")),
    ("icons/boot-fill.svg", include_bytes!("../assets/icons/boot-fill.svg")),
    ("icons/broadcast-fill.svg", include_bytes!("../assets/icons/broadcast-fill.svg")),
    ("icons/bug-fill.svg", include_bytes!("../assets/icons/bug-fill.svg")),
    ("icons/camera-fill.svg", include_bytes!("../assets/icons/camera-fill.svg")),
    ("icons/camera-slash-fill.svg", include_bytes!("../assets/icons/camera-slash-fill.svg")),
    ("icons/caret-down-bold.svg", include_bytes!("../assets/icons/caret-down-bold.svg")),
    ("icons/fold-chevron-down.svg", include_bytes!("../assets/icons/fold-chevron-down.svg")),
    ("icons/fold-chevron-up.svg", include_bytes!("../assets/icons/fold-chevron-up.svg")),
    ("icons/caret-down-regular.svg", include_bytes!("../assets/icons/caret-down-regular.svg")),
    ("icons/arrow-counter-clockwise-regular.svg", include_bytes!("../assets/icons/arrow-counter-clockwise-regular.svg")),
    ("icons/arrow-line-left-fill.svg", include_bytes!("../assets/icons/arrow-line-left-fill.svg")),
    ("icons/link-regular.svg", include_bytes!("../assets/icons/link-regular.svg")),
    ("icons/arrows-clockwise-regular.svg", include_bytes!("../assets/icons/arrows-clockwise-regular.svg")),
    ("icons/warning-regular.svg", include_bytes!("../assets/icons/warning-regular.svg")),
    ("icons/pencil-simple-regular.svg", include_bytes!("../assets/icons/pencil-simple-regular.svg")),
    ("icons/caret-up-down.svg", include_bytes!("../assets/icons/caret-up-down.svg")),
    ("icons/caret-down-fill.svg", include_bytes!("../assets/icons/caret-down-fill.svg")),
    ("icons/caret-left-bold.svg", include_bytes!("../assets/icons/caret-left-bold.svg")),
    ("icons/caret-right-bold.svg", include_bytes!("../assets/icons/caret-right-bold.svg")),
    ("icons/caret-right-fill.svg", include_bytes!("../assets/icons/caret-right-fill.svg")),
    ("icons/caret-up-fill.svg", include_bytes!("../assets/icons/caret-up-fill.svg")),
    ("icons/arrow-right-bold.svg", include_bytes!("../assets/icons/arrow-right-bold.svg")),
    ("icons/shuffle-bold.svg", include_bytes!("../assets/icons/shuffle-bold.svg")),
    ("icons/eyedropper-bold.svg", include_bytes!("../assets/icons/eyedropper-bold.svg")),
    ("icons/eyes-fill.svg", include_bytes!("../assets/icons/eyes-fill.svg")),
    ("icons/eyeglasses-fill.svg", include_bytes!("../assets/icons/eyeglasses-fill.svg")),
    ("icons/baseball-cap-fill.svg", include_bytes!("../assets/icons/baseball-cap-fill.svg")),
    ("icons/hoodie-fill.svg", include_bytes!("../assets/icons/hoodie-fill.svg")),
    ("icons/download-simple-bold.svg", include_bytes!("../assets/icons/download-simple-bold.svg")),
    ("icons/trash-fill.svg", include_bytes!("../assets/icons/trash-fill.svg")),
    ("icons/bowtie.svg", include_bytes!("../assets/icons/bowtie.svg")),
    ("icons/squares-four-fill.svg", include_bytes!("../assets/icons/squares-four-fill.svg")),
    ("icons/chart-bar-fill.svg", include_bytes!("../assets/icons/chart-bar-fill.svg")),
    ("icons/chat-teardrop-dots-fill.svg", include_bytes!("../assets/icons/chat-teardrop-dots-fill.svg")),
    ("icons/chat-teardrop-text-fill.svg", include_bytes!("../assets/icons/chat-teardrop-text-fill.svg")),
    ("icons/chat-circle-bold.svg", include_bytes!("../assets/icons/chat-circle-bold.svg")),
    ("icons/chats-teardrop-fill.svg", include_bytes!("../assets/icons/chats-teardrop-fill.svg")),
    ("icons/game-controller-fill.svg", include_bytes!("../assets/icons/game-controller-fill.svg")),
    ("icons/keyboard-fill.svg", include_bytes!("../assets/icons/keyboard-fill.svg")),
    ("icons/gauge-fill.svg", include_bytes!("../assets/icons/gauge-fill.svg")),
    ("icons/pinned-messages.svg", include_bytes!("../assets/icons/pinned-messages.svg")),
    ("icons/check-bold.svg", include_bytes!("../assets/icons/check-bold.svg")),
    ("icons/checks-bold.svg", include_bytes!("../assets/icons/checks-bold.svg")),
    ("icons/check-circle-fill.svg", include_bytes!("../assets/icons/check-circle-fill.svg")),
    ("icons/check-regular.svg", include_bytes!("../assets/icons/check-regular.svg")),
    ("icons/circle-notch-bold.svg", include_bytes!("../assets/icons/circle-notch-bold.svg")),
    ("icons/clock-bold.svg", include_bytes!("../assets/icons/clock-bold.svg")),
    ("icons/clock-fill.svg", include_bytes!("../assets/icons/clock-fill.svg")),
    ("icons/clock-clockwise-fill.svg", include_bytes!("../assets/icons/clock-clockwise-fill.svg")),
    ("icons/cloud-arrow-down-fill.svg", include_bytes!("../assets/icons/cloud-arrow-down-fill.svg")),
    ("icons/code-bold.svg", include_bytes!("../assets/icons/code-bold.svg")),
    ("icons/code-regular.svg", include_bytes!("../assets/icons/code-regular.svg")),
    ("icons/copy-bold.svg", include_bytes!("../assets/icons/copy-bold.svg")),
    ("icons/cloud-arrow-up-fill.svg", include_bytes!("../assets/icons/cloud-arrow-up-fill.svg")),
    ("icons/copy-fill.svg", include_bytes!("../assets/icons/copy-fill.svg")),
    ("icons/copy-simple-bold.svg", include_bytes!("../assets/icons/copy-simple-bold.svg")),
    ("icons/copy-simple-regular.svg", include_bytes!("../assets/icons/copy-simple-regular.svg")),
    ("icons/corners-in-fill.svg", include_bytes!("../assets/icons/corners-in-fill.svg")),
    ("icons/corners-out-fill.svg", include_bytes!("../assets/icons/corners-out-fill.svg")),
    ("icons/device-mobile-fill.svg", include_bytes!("../assets/icons/device-mobile-fill.svg")),
    ("icons/devices-fill.svg", include_bytes!("../assets/icons/devices-fill.svg")),
    ("icons/discord-logo.svg", include_bytes!("../assets/icons/discord-logo.svg")),
    ("icons/door-open-bold.svg", include_bytes!("../assets/icons/door-open-bold.svg")),
    ("icons/dots-six-vertical-fill.svg", include_bytes!("../assets/icons/dots-six-vertical-fill.svg")),
    ("icons/dots-three-bold.svg", include_bytes!("../assets/icons/dots-three-bold.svg")),
    ("icons/dots-three-circle-fill.svg", include_bytes!("../assets/icons/dots-three-circle-fill.svg")),
    ("icons/dots-three-vertical-bold.svg", include_bytes!("../assets/icons/dots-three-vertical-bold.svg")),
    ("icons/download-simple-fill.svg", include_bytes!("../assets/icons/download-simple-fill.svg")),
    ("icons/eye-fill.svg", include_bytes!("../assets/icons/eye-fill.svg")),
    ("icons/eye-slash-fill.svg", include_bytes!("../assets/icons/eye-slash-fill.svg")),
    ("icons/faders-horizontal-fill.svg", include_bytes!("../assets/icons/faders-horizontal-fill.svg")),
    ("icons/sliders-horizontal-fill.svg", include_bytes!("../assets/icons/sliders-horizontal-fill.svg")),
    ("icons/file-audio-fill.svg", include_bytes!("../assets/icons/file-audio-fill.svg")),
    ("icons/file-fill.svg", include_bytes!("../assets/icons/file-fill.svg")),
    ("icons/file-plus-fill.svg", include_bytes!("../assets/icons/file-plus-fill.svg")),
    ("icons/list-checks-fill.svg", include_bytes!("../assets/icons/list-checks-fill.svg")),
    ("icons/file-text-fill.svg", include_bytes!("../assets/icons/file-text-fill.svg")),
    ("icons/file-video-fill.svg", include_bytes!("../assets/icons/file-video-fill.svg")),
    ("icons/file-zip-fill.svg", include_bytes!("../assets/icons/file-zip-fill.svg")),
    ("icons/flag-bold.svg", include_bytes!("../assets/icons/flag-bold.svg")),
    ("icons/flag-fill.svg", include_bytes!("../assets/icons/flag-fill.svg")),
    ("icons/flask-fill.svg", include_bytes!("../assets/icons/flask-fill.svg")),
    ("icons/folder-fill.svg", include_bytes!("../assets/icons/folder-fill.svg")),
    ("icons/fork-knife-bold.svg", include_bytes!("../assets/icons/fork-knife-bold.svg")),
    ("icons/gear-fill.svg", include_bytes!("../assets/icons/gear-fill.svg")),
    ("icons/gear-six-fill.svg", include_bytes!("../assets/icons/gear-six-fill.svg")),
    ("icons/gift-fill.svg", include_bytes!("../assets/icons/gift-fill.svg")),
    ("icons/hand-waving-bold.svg", include_bytes!("../assets/icons/hand-waving-bold.svg")),
    ("icons/hand-waving-fill.svg", include_bytes!("../assets/icons/hand-waving-fill.svg")),
    ("icons/hard-drives-fill.svg", include_bytes!("../assets/icons/hard-drives-fill.svg")),
    ("icons/hash-bold.svg", include_bytes!("../assets/icons/hash-bold.svg")),
    ("icons/headphones-fill.svg", include_bytes!("../assets/icons/headphones-fill.svg")),
    ("icons/heart-bold.svg", include_bytes!("../assets/icons/heart-bold.svg")),
    ("icons/heart-fill.svg", include_bytes!("../assets/icons/heart-fill.svg")),
    ("icons/house-fill.svg", include_bytes!("../assets/icons/house-fill.svg")),
    ("icons/credit-card-fill.svg", include_bytes!("../assets/icons/credit-card-fill.svg")),
    ("icons/house-line.svg", include_bytes!("../assets/icons/house-line.svg")),
    ("icons/chat-teardrop-text.svg", include_bytes!("../assets/icons/chat-teardrop-text.svg")),
    ("icons/users-three-bold.svg", include_bytes!("../assets/icons/users-three-bold.svg")),
    ("icons/house-line-fill.svg", include_bytes!("../assets/icons/house-line-fill.svg")),
    ("icons/image-fill.svg", include_bytes!("../assets/icons/image-fill.svg")),
    ("icons/scissors-fill.svg", include_bytes!("../assets/icons/scissors-fill.svg")),
    ("icons/clipboard-text-fill.svg", include_bytes!("../assets/icons/clipboard-text-fill.svg")),
    ("icons/selection-all-fill.svg", include_bytes!("../assets/icons/selection-all-fill.svg")),
    ("icons/info-bold.svg", include_bytes!("../assets/icons/info-bold.svg")),
    ("icons/info-fill.svg", include_bytes!("../assets/icons/info-fill.svg")),
    ("icons/lightbulb-bold.svg", include_bytes!("../assets/icons/lightbulb-bold.svg")),
    ("icons/link-fill.svg", include_bytes!("../assets/icons/link-fill.svg")),
    ("icons/link-simple-bold.svg", include_bytes!("../assets/icons/link-simple-bold.svg")),
    ("icons/list-bullets-bold.svg", include_bytes!("../assets/icons/list-bullets-bold.svg")),
    ("icons/list-bold.svg", include_bytes!("../assets/icons/list-bold.svg")),
    ("icons/list-checks-fill.svg", include_bytes!("../assets/icons/list-checks-fill.svg")),
    ("icons/list-numbers-bold.svg", include_bytes!("../assets/icons/list-numbers-bold.svg")),
    ("icons/lock-fill.svg", include_bytes!("../assets/icons/lock-fill.svg")),
    ("icons/lock-simple-fill.svg", include_bytes!("../assets/icons/lock-simple-fill.svg")),
    ("icons/magnifying-glass-bold.svg", include_bytes!("../assets/icons/magnifying-glass-bold.svg")),
    ("icons/magnifying-glass-fill.svg", include_bytes!("../assets/icons/magnifying-glass-fill.svg")),
    ("icons/microphone-fill.svg", include_bytes!("../assets/icons/microphone-fill.svg")),
    ("icons/microphone-slash-fill.svg", include_bytes!("../assets/icons/microphone-slash-fill.svg")),
    ("icons/minus-bold.svg", include_bytes!("../assets/icons/minus-bold.svg")),
    ("icons/minus-circle-fill.svg", include_bytes!("../assets/icons/minus-circle-fill.svg")),
    ("icons/cursor-arrow.svg", include_bytes!("../assets/icons/cursor-arrow.svg")),
    ("icons/cursor-arrow-rim.svg", include_bytes!("../assets/icons/cursor-arrow-rim.svg")),
    ("icons/cursor-kite.svg", include_bytes!("../assets/icons/cursor-kite.svg")),
    ("icons/cursor-kite-rim.svg", include_bytes!("../assets/icons/cursor-kite-rim.svg")),
    ("icons/cursor-dot.svg", include_bytes!("../assets/icons/cursor-dot.svg")),
    ("icons/cursor-dot-rim.svg", include_bytes!("../assets/icons/cursor-dot-rim.svg")),
    ("icons/cursor-star.svg", include_bytes!("../assets/icons/cursor-star.svg")),
    ("icons/cursor-star-rim.svg", include_bytes!("../assets/icons/cursor-star-rim.svg")),
    ("icons/cursor-hand.svg", include_bytes!("../assets/icons/cursor-hand.svg")),
    ("icons/cursor-hand-rim.svg", include_bytes!("../assets/icons/cursor-hand-rim.svg")),
    ("icons/cursor-write.svg", include_bytes!("../assets/icons/cursor-write.svg")),
    ("icons/cursor-write-rim.svg", include_bytes!("../assets/icons/cursor-write-rim.svg")),
    ("icons/cursor-sparks.svg", include_bytes!("../assets/icons/cursor-sparks.svg")),
    ("icons/cursor-sparks-rim.svg", include_bytes!("../assets/icons/cursor-sparks-rim.svg")),
    ("icons/globe-bold.svg", include_bytes!("../assets/icons/globe-bold.svg")),
    ("icons/globe-fill.svg", include_bytes!("../assets/icons/globe-fill.svg")),
    ("icons/palette-fill.svg", include_bytes!("../assets/icons/palette-fill.svg")),
    ("icons/paperclip-bold.svg", include_bytes!("../assets/icons/paperclip-bold.svg")),
    ("icons/pause-fill.svg", include_bytes!("../assets/icons/pause-fill.svg")),
    ("icons/paw-print-bold.svg", include_bytes!("../assets/icons/paw-print-bold.svg")),
    ("icons/pencil-simple-bold.svg", include_bytes!("../assets/icons/pencil-simple-bold.svg")),
    ("icons/fingerprint-fill.svg", include_bytes!("../assets/icons/fingerprint-fill.svg")),
    ("icons/pencil-simple-fill.svg", include_bytes!("../assets/icons/pencil-simple-fill.svg")),
    ("icons/phone-call-fill.svg", include_bytes!("../assets/icons/phone-call-fill.svg")),
    ("icons/phone-disconnect-fill.svg", include_bytes!("../assets/icons/phone-disconnect-fill.svg")),
    ("icons/phone-fill.svg", include_bytes!("../assets/icons/phone-fill.svg")),
    ("icons/phone-x-fill.svg", include_bytes!("../assets/icons/phone-x-fill.svg")),
    ("icons/play-fill.svg", include_bytes!("../assets/icons/play-fill.svg")),
    ("icons/plugs-fill.svg", include_bytes!("../assets/icons/plugs-fill.svg")),
    ("icons/plus-bold.svg", include_bytes!("../assets/icons/plus-bold.svg")),
    ("icons/plus-regular.svg", include_bytes!("../assets/icons/plus-regular.svg")),
    ("icons/prohibit-bold.svg", include_bytes!("../assets/icons/prohibit-bold.svg")),
    ("icons/prohibit-fill.svg", include_bytes!("../assets/icons/prohibit-fill.svg")),
    ("icons/pulse-bold.svg", include_bytes!("../assets/icons/pulse-bold.svg")),
    ("icons/push-pin-fill.svg", include_bytes!("../assets/icons/push-pin-fill.svg")),
    ("icons/push-pin-slash-fill.svg", include_bytes!("../assets/icons/push-pin-slash-fill.svg")),
    ("icons/puzzle-piece-fill.svg", include_bytes!("../assets/icons/puzzle-piece-fill.svg")),
    ("icons/quotes-bold.svg", include_bytes!("../assets/icons/quotes-bold.svg")),
    ("icons/robot-fill.svg", include_bytes!("../assets/icons/robot-fill.svg")),
    ("icons/shield-check-fill.svg", include_bytes!("../assets/icons/shield-check-fill.svg")),
    ("icons/shield-slash-fill.svg", include_bytes!("../assets/icons/shield-slash-fill.svg")),
    ("icons/shield-warning-fill.svg", include_bytes!("../assets/icons/shield-warning-fill.svg")),
    ("icons/sign-in-fill.svg", include_bytes!("../assets/icons/sign-in-fill.svg")),
    ("icons/sign-out-fill.svg", include_bytes!("../assets/icons/sign-out-fill.svg")),
    ("icons/signpost-regular.svg", include_bytes!("../assets/icons/signpost-regular.svg")),
    ("icons/smiley-bold.svg", include_bytes!("../assets/icons/smiley-bold.svg")),
    ("icons/smiley-wink-bold.svg", include_bytes!("../assets/icons/smiley-wink-bold.svg")),
    ("icons/smiley-wink-fill.svg", include_bytes!("../assets/icons/smiley-wink-fill.svg")),
    ("icons/soccer-ball-bold.svg", include_bytes!("../assets/icons/soccer-ball-bold.svg")),
    ("icons/sparkle-bold.svg", include_bytes!("../assets/icons/sparkle-bold.svg")),
    ("icons/speaker-high-fill.svg", include_bytes!("../assets/icons/speaker-high-fill.svg")),
    ("icons/speaker-slash-fill.svg", include_bytes!("../assets/icons/speaker-slash-fill.svg")),
    ("icons/sidebar-simple-fill.svg", include_bytes!("../assets/icons/sidebar-simple-fill.svg")),
    ("icons/sidebar-simple-fill-mirrored.svg", include_bytes!("../assets/icons/sidebar-simple-fill-mirrored.svg")),
    ("icons/stop-fill.svg", include_bytes!("../assets/icons/stop-fill.svg")),
    ("icons/text-b-bold.svg", include_bytes!("../assets/icons/text-b-bold.svg")),
    ("icons/text-hone-bold.svg", include_bytes!("../assets/icons/text-hone-bold.svg")),
    ("icons/text-hthree-bold.svg", include_bytes!("../assets/icons/text-hthree-bold.svg")),
    ("icons/text-htwo-bold.svg", include_bytes!("../assets/icons/text-htwo-bold.svg")),
    ("icons/text-italic-bold.svg", include_bytes!("../assets/icons/text-italic-bold.svg")),
    ("icons/text-strikethrough-bold.svg", include_bytes!("../assets/icons/text-strikethrough-bold.svg")),
    ("icons/trash-simple-bold.svg", include_bytes!("../assets/icons/trash-simple-bold.svg")),
    ("icons/trash-simple-fill.svg", include_bytes!("../assets/icons/trash-simple-fill.svg")),
    ("icons/upload-simple-fill.svg", include_bytes!("../assets/icons/upload-simple-fill.svg")),
    ("icons/upload-simple-regular.svg", include_bytes!("../assets/icons/upload-simple-regular.svg")),
    ("icons/user-fill.svg", include_bytes!("../assets/icons/user-fill.svg")),
    ("icons/user-plus-fill.svg", include_bytes!("../assets/icons/user-plus-fill.svg")),
    ("icons/users-bold.svg", include_bytes!("../assets/icons/users-bold.svg")),
    ("icons/users-three-fill.svg", include_bytes!("../assets/icons/users-three-fill.svg")),
    ("icons/warning-circle-fill.svg", include_bytes!("../assets/icons/warning-circle-fill.svg")),
    ("icons/warning-circle-regular.svg", include_bytes!("../assets/icons/warning-circle-regular.svg")),
    ("icons/warning-fill.svg", include_bytes!("../assets/icons/warning-fill.svg")),
    ("icons/webhooks-logo-fill.svg", include_bytes!("../assets/icons/webhooks-logo-fill.svg")),
    ("icons/wifi-slash-fill.svg", include_bytes!("../assets/icons/wifi-slash-fill.svg")),
    ("icons/x-bold.svg", include_bytes!("../assets/icons/x-bold.svg")),
    ("icons/x-regular.svg", include_bytes!("../assets/icons/x-regular.svg")),
    ("icons/minus-regular.svg", include_bytes!("../assets/icons/minus-regular.svg")),
    ("icons/square-regular.svg", include_bytes!("../assets/icons/square-regular.svg")),
    ("icons/xcircle-fill.svg", include_bytes!("../assets/icons/xcircle-fill.svg")),
];

pub const AIRPLANE_TILT_BOLD: &str = "icons/airplane-tilt-bold.svg";
pub const ARCHIVE_FILL: &str = "icons/archive-fill.svg";
pub const ARROW_BEND_UP_LEFT_BOLD: &str = "icons/arrow-bend-up-left-bold.svg";
pub const ARROW_BEND_UP_LEFT_FILL: &str = "icons/arrow-bend-up-left-fill.svg";
pub const ARROW_CIRCLE_DOWN_FILL: &str = "icons/arrow-circle-down-fill.svg";
pub const ARROW_CIRCLE_UP_RIGHT_FILL: &str = "icons/arrow-circle-up-right-fill.svg";
pub const ARROW_CIRCLE_UP_FILL: &str = "icons/arrow-circle-up-fill.svg";
pub const ARROW_DOWN_BOLD: &str = "icons/arrow-down-bold.svg";
pub const ARROW_SQUARE_OUT_FILL: &str = "icons/arrow-square-out-fill.svg";
pub const ARROW_UP_BOLD: &str = "icons/arrow-up-bold.svg";
pub const ARROWS_CLOCKWISE_BOLD: &str = "icons/arrows-clockwise-bold.svg";
pub const ARROWS_CLOCKWISE_FILL: &str = "icons/arrows-clockwise-fill.svg";
pub const ARROWS_IN_SIMPLE_BOLD: &str = "icons/arrows-in-simple-bold.svg";
pub const ARROWS_LEFT_RIGHT_FILL: &str = "icons/arrows-left-right-fill.svg";
pub const ARROWS_OUT_SIMPLE_BOLD: &str = "icons/arrows-out-simple-bold.svg";
pub const AT_BOLD: &str = "icons/at-bold.svg";
pub const BELL: &str = "icons/bell.svg";
pub const BELL_FILL: &str = "icons/bell-fill.svg";
pub const BELL_SIMPLE_FILL: &str = "icons/bell-simple-fill.svg";
pub const BELL_SLASH_FILL: &str = "icons/bell-slash-fill.svg";
pub const BOOT_FILL: &str = "icons/boot-fill.svg";
pub const BROADCAST_FILL: &str = "icons/broadcast-fill.svg";
pub const BUG_FILL: &str = "icons/bug-fill.svg";
pub const CAMERA_FILL: &str = "icons/camera-fill.svg";
pub const CAMERA_SLASH_FILL: &str = "icons/camera-slash-fill.svg";
pub const CARET_DOWN_BOLD: &str = "icons/caret-down-bold.svg";
pub const FOLD_CHEVRON_DOWN: &str = "icons/fold-chevron-down.svg";
pub const FOLD_CHEVRON_UP: &str = "icons/fold-chevron-up.svg";
pub const CARET_DOWN_REGULAR: &str = "icons/caret-down-regular.svg";
pub const ARROW_COUNTER_CLOCKWISE_REGULAR: &str = "icons/arrow-counter-clockwise-regular.svg";
pub const LINK_REGULAR: &str = "icons/link-regular.svg";
pub const ARROWS_CLOCKWISE_REGULAR: &str = "icons/arrows-clockwise-regular.svg";
pub const WARNING_REGULAR: &str = "icons/warning-regular.svg";
pub const PENCIL_SIMPLE_REGULAR: &str = "icons/pencil-simple-regular.svg";
pub const CARET_UP_DOWN: &str = "icons/caret-up-down.svg";
pub const CARET_DOWN_FILL: &str = "icons/caret-down-fill.svg";
pub const CARET_LEFT_BOLD: &str = "icons/caret-left-bold.svg";
pub const CARET_RIGHT_BOLD: &str = "icons/caret-right-bold.svg";
pub const ARROW_SQUARE_OUT_BOLD: &str = "icons/arrow-square-out-bold.svg";
pub const CLOUD_FILL: &str = "icons/cloud-fill.svg";
pub const SPARKLE_FILL: &str = "icons/sparkle-fill.svg";
pub const CARET_RIGHT_FILL: &str = "icons/caret-right-fill.svg";
pub const CARET_UP_BOLD: &str = "icons/caret-up-bold.svg";
pub const BOOKMARK_SIMPLE_FILL: &str = "icons/bookmark-simple-fill.svg";
pub const CARET_UP_FILL: &str = "icons/caret-up-fill.svg";
pub const ARROW_RIGHT_BOLD: &str = "icons/arrow-right-bold.svg";
pub const SHUFFLE_BOLD: &str = "icons/shuffle-bold.svg";
pub const SQUARES_FOUR_FILL: &str = "icons/squares-four-fill.svg";
pub const MONITOR_ARROW_UP_FILL: &str = "icons/monitor-arrow-up-fill.svg";
pub const MONITOR_FILL: &str = "icons/monitor-fill.svg";
pub const ARROW_LINE_LEFT_FILL: &str = "icons/arrow-line-left-fill.svg";
pub const X: &str = "icons/x.svg";
pub const PLUS: &str = "icons/plus.svg";
pub const CHART_BAR_FILL: &str = "icons/chart-bar-fill.svg";
pub const CHAT_TEARDROP_DOTS_FILL: &str = "icons/chat-teardrop-dots-fill.svg";
pub const CHAT_TEARDROP_TEXT_FILL: &str = "icons/chat-teardrop-text-fill.svg";
pub const CHAT_CIRCLE_BOLD: &str = "icons/chat-circle-bold.svg";
pub const CHATS_TEARDROP_FILL: &str = "icons/chats-teardrop-fill.svg";
pub const GAME_CONTROLLER_FILL: &str = "icons/game-controller-fill.svg";
pub const KEYBOARD_FILL: &str = "icons/keyboard-fill.svg";
pub const GAUGE_FILL: &str = "icons/gauge-fill.svg";
pub const PINNED_MESSAGES: &str = "icons/pinned-messages.svg";
pub const CHECK_BOLD: &str = "icons/check-bold.svg";
pub const CHECKS_BOLD: &str = "icons/checks-bold.svg";
pub const CHECK_CIRCLE_FILL: &str = "icons/check-circle-fill.svg";
pub const CHECK_REGULAR: &str = "icons/check-regular.svg";
pub const CIRCLE_NOTCH_BOLD: &str = "icons/circle-notch-bold.svg";
pub const CLOCK_BOLD: &str = "icons/clock-bold.svg";
pub const CLOCK_FILL: &str = "icons/clock-fill.svg";
pub const CLOCK_CLOCKWISE_FILL: &str = "icons/clock-clockwise-fill.svg";
pub const CLOUD_ARROW_DOWN_FILL: &str = "icons/cloud-arrow-down-fill.svg";
pub const CODE_BOLD: &str = "icons/code-bold.svg";
pub const CODE_BLOCK_BOLD: &str = "icons/code-block-bold.svg";
pub const TABLE_BOLD: &str = "icons/table-bold.svg";
pub const CODE_REGULAR: &str = "icons/code-regular.svg";
pub const COPY_BOLD: &str = "icons/copy-bold.svg";
pub const COPY_FILL: &str = "icons/copy-fill.svg";
pub const COPY_SIMPLE_BOLD: &str = "icons/copy-simple-bold.svg";
pub const COPY_SIMPLE_REGULAR: &str = "icons/copy-simple-regular.svg";
pub const CORNERS_IN_FILL: &str = "icons/corners-in-fill.svg";
pub const CORNERS_OUT_FILL: &str = "icons/corners-out-fill.svg";
pub const CLOUD_ARROW_UP_FILL: &str = "icons/cloud-arrow-up-fill.svg";
pub const DEVICE_MOBILE_FILL: &str = "icons/device-mobile-fill.svg";
pub const DEVICES_FILL: &str = "icons/devices-fill.svg";
pub const DISCORD_LOGO: &str = "icons/discord-logo.svg";
pub const DOOR_OPEN_BOLD: &str = "icons/door-open-bold.svg";
pub const DOTS_SIX_VERTICAL_FILL: &str = "icons/dots-six-vertical-fill.svg";
pub const DOTS_THREE_BOLD: &str = "icons/dots-three-bold.svg";
pub const DOTS_THREE_CIRCLE_FILL: &str = "icons/dots-three-circle-fill.svg";
pub const DOTS_THREE_VERTICAL_BOLD: &str = "icons/dots-three-vertical-bold.svg";
pub const DOWNLOAD_SIMPLE_FILL: &str = "icons/download-simple-fill.svg";
pub const EYE_FILL: &str = "icons/eye-fill.svg";
pub const EYE_SLASH_FILL: &str = "icons/eye-slash-fill.svg";
pub const FADERS_HORIZONTAL_FILL: &str = "icons/faders-horizontal-fill.svg";
pub const SLIDERS_HORIZONTAL_FILL: &str = "icons/sliders-horizontal-fill.svg";
pub const FILE_AUDIO_FILL: &str = "icons/file-audio-fill.svg";
pub const FILE_FILL: &str = "icons/file-fill.svg";
pub const FILE_PLUS_FILL: &str = "icons/file-plus-fill.svg";
pub const LIST_CHECKS_FILL: &str = "icons/list-checks-fill.svg";
pub const FILE_TEXT_FILL: &str = "icons/file-text-fill.svg";
pub const FILE_VIDEO_FILL: &str = "icons/file-video-fill.svg";
pub const FILE_ZIP_FILL: &str = "icons/file-zip-fill.svg";
pub const FLAG_BOLD: &str = "icons/flag-bold.svg";
pub const FLAG_FILL: &str = "icons/flag-fill.svg";
pub const FLASK_FILL: &str = "icons/flask-fill.svg";
pub const FOLDER_FILL: &str = "icons/folder-fill.svg";
pub const FORK_KNIFE_BOLD: &str = "icons/fork-knife-bold.svg";
pub const GEAR_FILL: &str = "icons/gear-fill.svg";
pub const GEAR_SIX_FILL: &str = "icons/gear-six-fill.svg";
pub const GIFT_FILL: &str = "icons/gift-fill.svg";
pub const HAND_WAVING_BOLD: &str = "icons/hand-waving-bold.svg";
pub const HAND_WAVING_FILL: &str = "icons/hand-waving-fill.svg";
pub const HARD_DRIVES_FILL: &str = "icons/hard-drives-fill.svg";
pub const HASH_BOLD: &str = "icons/hash-bold.svg";
pub const HEART_BOLD: &str = "icons/heart-bold.svg";
pub const HEART_FILL: &str = "icons/heart-fill.svg";
pub const HOUSE_FILL: &str = "icons/house-fill.svg";
pub const CREDIT_CARD_FILL: &str = "icons/credit-card-fill.svg";
pub const HOUSE_LINE: &str = "icons/house-line.svg";
pub const CHAT_TEARDROP_TEXT: &str = "icons/chat-teardrop-text.svg";
pub const USERS_THREE_BOLD: &str = "icons/users-three-bold.svg";
pub const HOUSE_LINE_FILL: &str = "icons/house-line-fill.svg";
pub const IMAGE_FILL: &str = "icons/image-fill.svg";
pub const SCISSORS_FILL: &str = "icons/scissors-fill.svg";
pub const CLIPBOARD_TEXT_FILL: &str = "icons/clipboard-text-fill.svg";
pub const SELECTION_ALL_FILL: &str = "icons/selection-all-fill.svg";
pub const INFO_BOLD: &str = "icons/info-bold.svg";
pub const INFO_FILL: &str = "icons/info-fill.svg";
pub const LIGHTBULB_BOLD: &str = "icons/lightbulb-bold.svg";
pub const LINK_FILL: &str = "icons/link-fill.svg";
pub const LINK_SIMPLE_BOLD: &str = "icons/link-simple-bold.svg";
pub const LIST_BOLD: &str = "icons/list-bold.svg";
pub const LIST_BULLETS_BOLD: &str = "icons/list-bullets-bold.svg";
pub const LIST_NUMBERS_BOLD: &str = "icons/list-numbers-bold.svg";
pub const LOCK_FILL: &str = "icons/lock-fill.svg";
pub const LOCK_SIMPLE_FILL: &str = "icons/lock-simple-fill.svg";
pub const MAGNIFYING_GLASS_BOLD: &str = "icons/magnifying-glass-bold.svg";
pub const MAGNIFYING_GLASS_FILL: &str = "icons/magnifying-glass-fill.svg";
pub const MICROPHONE_FILL: &str = "icons/microphone-fill.svg";
pub const MICROPHONE_SLASH_FILL: &str = "icons/microphone-slash-fill.svg";
pub const MINUS_BOLD: &str = "icons/minus-bold.svg";
pub const MINUS_CIRCLE_FILL: &str = "icons/minus-circle-fill.svg";
pub const PALETTE_FILL: &str = "icons/palette-fill.svg";
pub const PAUSE_FILL: &str = "icons/pause-fill.svg";
pub const PAW_PRINT_BOLD: &str = "icons/paw-print-bold.svg";
pub const PENCIL_SIMPLE_BOLD: &str = "icons/pencil-simple-bold.svg";
pub const FINGERPRINT_FILL: &str = "icons/fingerprint-fill.svg";
pub const PENCIL_SIMPLE_FILL: &str = "icons/pencil-simple-fill.svg";
pub const PHONE_CALL_FILL: &str = "icons/phone-call-fill.svg";
pub const PHONE_DISCONNECT_FILL: &str = "icons/phone-disconnect-fill.svg";
pub const PHONE_FILL: &str = "icons/phone-fill.svg";
pub const PHONE_X_FILL: &str = "icons/phone-x-fill.svg";
pub const PLAY_FILL: &str = "icons/play-fill.svg";
pub const PLUGS_FILL: &str = "icons/plugs-fill.svg";
pub const PLUS_BOLD: &str = "icons/plus-bold.svg";
pub const PLUS_REGULAR: &str = "icons/plus-regular.svg";
pub const PROHIBIT_BOLD: &str = "icons/prohibit-bold.svg";
pub const PROHIBIT_FILL: &str = "icons/prohibit-fill.svg";
pub const PULSE_BOLD: &str = "icons/pulse-bold.svg";
pub const PUSH_PIN_FILL: &str = "icons/push-pin-fill.svg";
pub const PUSH_PIN_SLASH_FILL: &str = "icons/push-pin-slash-fill.svg";
pub const PUZZLE_PIECE_FILL: &str = "icons/puzzle-piece-fill.svg";
pub const QUOTES_BOLD: &str = "icons/quotes-bold.svg";
pub const ROBOT_FILL: &str = "icons/robot-fill.svg";
pub const SHIELD_CHECK_FILL: &str = "icons/shield-check-fill.svg";
pub const SHIELD_SLASH_FILL: &str = "icons/shield-slash-fill.svg";
pub const SHIELD_WARNING_FILL: &str = "icons/shield-warning-fill.svg";
pub const SIGN_IN_FILL: &str = "icons/sign-in-fill.svg";
pub const GLOBE_BOLD: &str = "icons/globe-bold.svg";
pub const GLOBE_FILL: &str = "icons/globe-fill.svg";
pub const SIGN_OUT_FILL: &str = "icons/sign-out-fill.svg";
pub const SMILEY_BOLD: &str = "icons/smiley-bold.svg";
pub const SMILEY_WINK_BOLD: &str = "icons/smiley-wink-bold.svg";
pub const SMILEY_WINK_FILL: &str = "icons/smiley-wink-fill.svg";
pub const SOCCER_BALL_BOLD: &str = "icons/soccer-ball-bold.svg";
pub const SPARKLE_BOLD: &str = "icons/sparkle-bold.svg";
pub const ARROW_COUNTER_CLOCKWISE_BOLD: &str = "icons/arrow-counter-clockwise-bold.svg";
pub const FILM_STRIP_REGULAR: &str = "icons/film-strip-regular.svg";
pub const SPEAKER_LOW_FILL: &str = "icons/speaker-low-fill.svg";
pub const SPEAKER_X_FILL: &str = "icons/speaker-x-fill.svg";
pub const SPEAKER_HIGH_FILL: &str = "icons/speaker-high-fill.svg";
pub const SPEAKER_SLASH_FILL: &str = "icons/speaker-slash-fill.svg";
pub const SIDEBAR_SIMPLE_FILL: &str = "icons/sidebar-simple-fill.svg";
pub const SIDEBAR_SIMPLE_FILL_MIRRORED: &str = "icons/sidebar-simple-fill-mirrored.svg";
pub const STOP_FILL: &str = "icons/stop-fill.svg";
pub const TEXT_B_BOLD: &str = "icons/text-b-bold.svg";
pub const TEXT_HONE_BOLD: &str = "icons/text-hone-bold.svg";
pub const TEXT_HTHREE_BOLD: &str = "icons/text-hthree-bold.svg";
pub const TEXT_HTWO_BOLD: &str = "icons/text-htwo-bold.svg";
pub const TEXT_ITALIC_BOLD: &str = "icons/text-italic-bold.svg";
pub const TEXT_STRIKETHROUGH_BOLD: &str = "icons/text-strikethrough-bold.svg";
pub const TRASH_SIMPLE_BOLD: &str = "icons/trash-simple-bold.svg";
pub const TRASH_SIMPLE_FILL: &str = "icons/trash-simple-fill.svg";
pub const UPLOAD_SIMPLE_REGULAR: &str = "icons/upload-simple-regular.svg";
pub const USER_FILL: &str = "icons/user-fill.svg";
pub const USER_PLUS_FILL: &str = "icons/user-plus-fill.svg";
pub const USERS_BOLD: &str = "icons/users-bold.svg";
pub const USERS_THREE_FILL: &str = "icons/users-three-fill.svg";
pub const WARNING_CIRCLE_FILL: &str = "icons/warning-circle-fill.svg";
pub const WARNING_CIRCLE_REGULAR: &str = "icons/warning-circle-regular.svg";
pub const WARNING_FILL: &str = "icons/warning-fill.svg";
pub const X_BOLD: &str = "icons/x-bold.svg";
pub const X_REGULAR: &str = "icons/x-regular.svg";
pub const MINUS_REGULAR: &str = "icons/minus-regular.svg";
pub const SQUARE_REGULAR: &str = "icons/square-regular.svg";
pub const XCIRCLE_FILL: &str = "icons/xcircle-fill.svg";

pub const BRANDS: &[(&str, &[u8])] = &[
    ("icons/brand-github.svg", include_bytes!("../assets/icons/brand-github.svg")),
    ("icons/brand-kofi.svg", include_bytes!("../assets/icons/brand-kofi.svg")),
    ("icons/monitor-arrow-up-fill.svg", include_bytes!("../assets/icons/monitor-arrow-up-fill.svg")),
    ("icons/monitor-fill.svg", include_bytes!("../assets/icons/monitor-fill.svg")),
    ("icons/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("icons/x.svg", include_bytes!("../assets/icons/x.svg")),
    ("cheer-wing.svg", include_bytes!("../assets/cheer-wing.svg")),
];
pub const BRAND_GITHUB: &str = "icons/brand-github.svg";
pub const BRAND_KOFI: &str = "icons/brand-kofi.svg";

pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Italic.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleMono-Regular.ttf"),
    include_bytes!("../assets/fonts/AtkinsonHyperlegibleMono-SemiBold.ttf"),
];

pub fn load_fonts(cx: &gpui::App) {
    let faces: Vec<std::borrow::Cow<'static, [u8]>> =
        FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect();
    if let Err(e) = cx.text_system().add_fonts(faces) {
        eprintln!("fonts    Atkinson Hyperlegible would not load: {e}");
    }
    #[cfg(target_os = "macos")]
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNSMono.ttf") {
        if let Err(e) = cx.text_system().add_fonts(vec![std::borrow::Cow::Owned(bytes)]) {
            eprintln!("fonts    SF Mono would not load: {e}");
        }
    }
    if std::env::var_os("GRYT_FONT_NAMES").is_some() {
        for name in cx.text_system().all_font_names().into_iter().filter(|n| n.contains("Atkinson")) {
            println!("fonts    {name:?}");
        }
    }
}

pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix(PHOSPHOR).and_then(|p| p.strip_suffix(".svg")) {
            return Ok(gryt_core::card_icons::fill_svg(name).map(|svg| Cow::Owned(svg.into_bytes())));
        }
        Ok(ICONS
            .iter()
            .chain(BRANDS)
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(ICONS
            .iter()
            .chain(BRANDS)
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| gpui::SharedString::from(*name))
            .collect())
    }
}

pub fn icon_rgba(path: &'static str, size: f32, colour: gpui::Rgba) -> AnyElement {
    svg().path(path).size(px(size)).flex_none().text_color(colour).into_any_element()
}

const PHOSPHOR: &str = "phosphor/";

pub fn phosphor(name: &str, size: f32, colour: u32) -> AnyElement {
    svg().path(format!("{PHOSPHOR}{name}.svg")).size(px(size)).flex_none().text_color(crate::theme::rgb(crate::theme::ink(colour))).into_any_element()
}

pub fn icon(path: &'static str, size: f32, colour: u32) -> AnyElement {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(crate::theme::rgb(crate::theme::ink(colour)))
        .into_any_element()
}
pub const EYES_FILL: &str = "icons/eyes-fill.svg";
pub const EYEGLASSES_FILL: &str = "icons/eyeglasses-fill.svg";
pub const BASEBALL_CAP_FILL: &str = "icons/baseball-cap-fill.svg";
pub const HOODIE_FILL: &str = "icons/hoodie-fill.svg";
pub const DOWNLOAD_SIMPLE_BOLD: &str = "icons/download-simple-bold.svg";
pub const TRASH_FILL: &str = "icons/trash-fill.svg";
pub const BOWTIE: &str = "icons/bowtie.svg";
pub const EYEDROPPER_BOLD: &str = "icons/eyedropper-bold.svg";
