const SIDEBAR_WIDTH: i64 = 200;
const VOICE_SIDEBAR_WIDTH: i64 = 600;
const VOICE_PRESET_1: i64 = 352;
const MIN_CHAT_WIDTH: i64 = 200;

pub const CHANNEL_ICONS_MAX_WIDTH: i64 = 960;
pub const CHANNEL_ICON_LIST_WIDTH: i64 = 56;

pub fn channel_list_width(window_width: i64) -> i64 {
    if window_width <= CHANNEL_ICONS_MAX_WIDTH {
        CHANNEL_ICON_LIST_WIDTH
    } else {
        SIDEBAR_WIDTH
    }
}

const RAIL_WIDTH: i64 = 32;
const PAGE_PADDING: i64 = 16 * 2;
const GAP: i64 = 16;

const MEMBER_STRIP: i64 = 8;

pub const COMPACT_MAX_WIDTH: i64 = 1024;

pub const TINY_MAX_WIDTH: i64 = 520;

// The narrowest the desktop window goes: a phone's width, where it lays out like the phone app.
pub const PHONE_WIDTH: i64 = 375;

pub const THREAD_PANEL_WIDTH: i64 = 380;

// A side panel sits beside the chat only while the chat keeps this much; past that it opens as a drawer over it.
pub const DRAWER_CHAT_FLOOR: i64 = 480;

pub fn side_panel_fits(chat_width_with_panel: f32) -> bool {
    chat_width_with_panel >= DRAWER_CHAT_FLOOR as f32
}

const MIN_CHAT_BESIDE_THREAD: i64 = 440;

pub fn has_room_for_member_list(
    window_width: i64,
    voice_panel_width: i64,
    thread_panel_width: i64,
) -> bool {
    if voice_panel_width <= 0 && thread_panel_width <= 0 {
        return window_width > COMPACT_MAX_WIDTH;
    }

    let chat = if thread_panel_width > 0 { MIN_CHAT_BESIDE_THREAD } else { MIN_CHAT_WIDTH };

    let needed = PAGE_PADDING
        + RAIL_WIDTH
        + GAP
        + channel_list_width(window_width)
        + if voice_panel_width > 0 { GAP + voice_panel_width } else { 0 }
        + if thread_panel_width > 0 { GAP } else { 0 }
        + chat
        + thread_panel_width
        + GAP
        + SIDEBAR_WIDTH;

    window_width >= needed
}

pub const AVATAR_COLUMN_WIDTH: i64 = 40;
const MIN_CHAT_BESIDE_CALL: i64 = 440;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberListMode {
    Full,
    Avatars,
    None,
}

pub fn member_list_mode(
    window_width: i64,
    voice_panel_width: i64,
    voice_full: bool,
    thread_panel_width: i64,
    channel_list_shown: bool,
) -> MemberListMode {
    if voice_full {
        return if window_width > COMPACT_MAX_WIDTH {
            MemberListMode::Avatars
        } else {
            MemberListMode::None
        };
    }
    if voice_panel_width <= 0 || thread_panel_width > 0 {
        return if has_room_for_member_list(window_width, voice_panel_width, thread_panel_width) {
            MemberListMode::Full
        } else {
            MemberListMode::None
        };
    }
    let row = |chat: i64, members: i64| {
        PAGE_PADDING
            + RAIL_WIDTH
            + GAP
            + if channel_list_shown { channel_list_width(window_width) + GAP } else { 0 }
            + voice_panel_width
            + chat
            + GAP
            + members
    };
    if row(MIN_CHAT_BESIDE_CALL, SIDEBAR_WIDTH) <= window_width {
        return MemberListMode::Full;
    }
    if row(MIN_CHAT_WIDTH, AVATAR_COLUMN_WIDTH) <= window_width {
        return MemberListMode::Avatars;
    }
    MemberListMode::None
}

pub fn has_room_for_thread_beside(window_width: i64, voice_panel_width: i64) -> bool {
    let needed = PAGE_PADDING
        + RAIL_WIDTH
        + GAP
        + channel_list_width(window_width)
        + if voice_panel_width > 0 { GAP + voice_panel_width } else { 0 }
        + GAP
        + MIN_CHAT_BESIDE_THREAD
        + THREAD_PANEL_WIDTH
        + MEMBER_STRIP;

    window_width >= needed
}

pub const VOICE_PANEL_WIDTH: i64 = VOICE_SIDEBAR_WIDTH;

pub fn has_room_for_voice_panel(window_width: i64) -> bool {
    let needed = PAGE_PADDING
        + RAIL_WIDTH
        + GAP
        + channel_list_width(window_width)
        + GAP
        + VOICE_PRESET_1
        + 16
        + MIN_CHAT_WIDTH
        + GAP
        + MEMBER_STRIP;

    window_width >= needed
}

pub fn is_tiny_window(window_width: i64, pointer_fine: bool) -> bool {
    pointer_fine && window_width <= TINY_MAX_WIDTH
}

pub fn channel_icons(window_width: i64, pointer_fine: bool) -> bool {
    window_width <= CHANNEL_ICONS_MAX_WIDTH && !is_tiny_window(window_width, pointer_fine)
}

pub const SERVER_SETTINGS_CHROME: i64 = 64 + 42 + 200 + 16;
pub const USER_SETTINGS_CHROME: i64 = 48 + 42 + 220 + 16;
const MIN_SETTINGS_CONTENT: i64 = 400;

pub fn has_room_for_settings_rail(window_width: i64, chrome: i64) -> bool {
    window_width - chrome >= MIN_SETTINGS_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_panel_fits_while_the_chat_keeps_its_floor() {
        assert!(side_panel_fits(DRAWER_CHAT_FLOOR as f32));
        assert!(!side_panel_fits(DRAWER_CHAT_FLOOR as f32 - 1.0));
    }

    #[test]
    fn the_icon_list_stops_at_the_tiny_window_with_a_mouse() {
        assert!(channel_icons(960, true) && !channel_icons(961, true));
        assert!(channel_icons(TINY_MAX_WIDTH, false) && !channel_icons(TINY_MAX_WIDTH, true));
    }

    #[test]
    fn the_channel_list_folds_to_icons_at_960_and_under() {
        assert_eq!(channel_list_width(961), SIDEBAR_WIDTH);
        assert_eq!(channel_list_width(960), CHANNEL_ICON_LIST_WIDTH);
        assert_eq!(channel_list_width(400), CHANNEL_ICON_LIST_WIDTH);
    }

    #[test]
    fn with_no_call_the_member_list_is_the_compact_width_alone() {
        assert!(has_room_for_member_list(COMPACT_MAX_WIDTH + 1, 0, 0));
        assert!(!has_room_for_member_list(COMPACT_MAX_WIDTH, 0, 0));
    }

    #[test]
    fn a_call_makes_the_member_list_a_sum_rather_than_a_threshold() {
        assert!(has_room_for_member_list(1025, 0, 0));
        assert!(!has_room_for_member_list(1025, VOICE_PANEL_WIDTH, 0));
    }

    #[test]
    fn a_thread_beside_the_chat_asks_for_a_readable_chat_not_a_minimal_one() {
        assert!(has_room_for_member_list(1100, 0, 0));
        assert!(!has_room_for_member_list(1100, 0, THREAD_PANEL_WIDTH));
        assert!(has_room_for_member_list(1332, 0, THREAD_PANEL_WIDTH));
        assert!(!has_room_for_member_list(1331, 0, THREAD_PANEL_WIDTH));
    }

    #[test]
    fn beside_a_call_the_member_list_folds_to_faces_before_it_goes() {
        let at = |w: i64| member_list_mode(w, 352, false, 0, true);
        assert_eq!(at(1400), MemberListMode::Full);
        assert_eq!(at(1000), MemberListMode::Avatars);
        assert_eq!(at(700), MemberListMode::None);
    }

    #[test]
    fn a_full_call_keeps_the_faces_only_while_the_window_is_not_compact() {
        assert_eq!(
            member_list_mode(COMPACT_MAX_WIDTH + 1, 0, true, 0, true),
            MemberListMode::Avatars
        );
        assert_eq!(
            member_list_mode(COMPACT_MAX_WIDTH, 0, true, 0, true),
            MemberListMode::None
        );
    }

    #[test]
    fn folding_the_channel_list_buys_the_member_list_a_step() {
        assert_eq!(member_list_mode(1100, 352, false, 0, true), MemberListMode::Avatars);
        assert_eq!(member_list_mode(1100, 352, false, 0, false), MemberListMode::Full);
    }

    #[test]
    fn the_thread_sits_beside_the_chat_only_with_room_for_both() {
        assert!(has_room_for_thread_beside(1400, 0));
        assert!(!has_room_for_thread_beside(900, 0));
        assert!(!has_room_for_thread_beside(1400, VOICE_PANEL_WIDTH));
    }

    #[test]
    fn the_voice_panel_needs_preset_one_and_a_chat_beside_it() {
        assert!(has_room_for_voice_panel(1200));
        assert!(!has_room_for_voice_panel(600));
    }

    #[test]
    fn tiny_is_a_narrow_window_with_a_mouse_not_a_phone() {
        assert!(is_tiny_window(TINY_MAX_WIDTH, true));
        assert!(!is_tiny_window(TINY_MAX_WIDTH, false));
        assert!(!is_tiny_window(TINY_MAX_WIDTH + 1, true));
    }

    #[test]
    fn the_settings_tabs_are_a_rail_only_with_400_left_for_the_page() {
        assert!(has_room_for_settings_rail(SERVER_SETTINGS_CHROME + 400, SERVER_SETTINGS_CHROME));
        assert!(!has_room_for_settings_rail(
            SERVER_SETTINGS_CHROME + 399,
            SERVER_SETTINGS_CHROME
        ));
        assert!(USER_SETTINGS_CHROME > SERVER_SETTINGS_CHROME);
    }
}
