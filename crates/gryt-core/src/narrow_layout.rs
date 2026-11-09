//! `lib/narrowLayout.ts`, ported whole.
//!
//! What a window this narrow can still hold. Pure there so
//! `check-narrow-layout.mjs` can assert it, and pure here for the same
//! reason: every number is a measurement, because a self-measuring layout
//! oscillates.

/// `useServerViewLayout`'s numbers, repeated here so this file needs none of
/// the rest.
const SIDEBAR_WIDTH: i64 = 200;
const VOICE_SIDEBAR_WIDTH: i64 = 600;
/// `voiceGrip`'s preset 1, the smallest stop the grip sets.
const VOICE_PRESET_1: i64 = 352;
const MIN_CHAT_WIDTH: i64 = 200;

/// At or below this the channel list folds to square icons, the Narrow
/// board's step after the member strip.
pub const CHANNEL_ICONS_MAX_WIDTH: i64 = 960;
pub const CHANNEL_ICON_LIST_WIDTH: i64 = 56;

/// The channel list's width at this window width: the full list, or the icon
/// column.
pub fn channel_list_width(window_width: i64) -> i64 {
    if window_width <= CHANNEL_ICONS_MAX_WIDTH {
        CHANNEL_ICON_LIST_WIDTH
    } else {
        SIDEBAR_WIDTH
    }
}

/// The rail, the page padding either side of it, and the gaps between panels.
const RAIL_WIDTH: i64 = 32;
const PAGE_PADDING: i64 = 16 * 2;
const GAP: i64 = 16;

/// What the member panel still costs when it is closed: it collapses to a
/// hover strip, and the row keeps a 24px gap. Leaving it out put the chat
/// 11px under.
const MEMBER_STRIP: i64 = 8;

/// The width below which both sidebars collapse to their hover strip. This is
/// `useIsCompact`'s 1024 and has to stay in step with it.
pub const COMPACT_MAX_WIDTH: i64 = 1024;

/// The width at or below which the window stops being an app and becomes one
/// channel. At 520 the chat still holds about 60 characters at the default
/// size.
pub const TINY_MAX_WIDTH: i64 = 520;

/// The thread panel's width when it sits beside the conversation. Over it, it
/// is `min(380px, 100%)` instead, because there is nothing to share with.
pub const THREAD_PANEL_WIDTH: i64 = 380;

/// What the conversation keeps beside an open thread: 440px of pane, measured
/// at about 45 characters a line. `TINY_MAX_WIDTH`'s 520 draws about 57.
const MIN_CHAT_BESIDE_THREAD: i64 = 440;

/// Room for the member list, given what else is in the row. `useIsCompact` is
/// the window width alone, so the voice panel pushed the member panel off the
/// edge.
///
/// `voice_panel_width` is 0 when the voice view is minimized or there is no
/// call; `thread_panel_width` is 0 unless a thread is drawn beside the
/// conversation rather than over it.
pub fn has_room_for_member_list(
    window_width: i64,
    voice_panel_width: i64,
    thread_panel_width: i64,
) -> bool {
    if voice_panel_width <= 0 && thread_panel_width <= 0 {
        return window_width > COMPACT_MAX_WIDTH;
    }

    // The thread panel takes its room out of the conversation, so what is
    // left has to stay readable rather than only stay a chat.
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
/// What the chat keeps beside a call before the member list folds: about 60
/// characters.
const MIN_CHAT_BESIDE_CALL: i64 = 440;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberListMode {
    Full,
    Avatars,
    None,
}

/// Beside a call the list folds to a slim strip of faces before the chat
/// drops under 440; with no call it is `has_room_for_member_list`.
///
/// `voice_full` is the call taking the whole middle with the chat hidden.
/// `channel_list_shown` is false with "Keep channels open" off, where the
/// list folds to its hover strip and takes no row.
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

/// Whether the thread fits beside the conversation instead of over it. Below
/// this it takes the whole chat pane, which is a screen rather than a covered
/// one.
pub fn has_room_for_thread_beside(window_width: i64, voice_panel_width: i64) -> bool {
    let needed = PAGE_PADDING
        + RAIL_WIDTH
        + GAP
        + channel_list_width(window_width)
        + if voice_panel_width > 0 { GAP + voice_panel_width } else { 0 }
        + GAP
        + MIN_CHAT_BESIDE_THREAD
        + THREAD_PANEL_WIDTH
        // The collapsed member panel is still in the row.
        + MEMBER_STRIP;

    window_width >= needed
}

/// The widest the voice panel is allowed to be, before the chat's minimum
/// caps it.
pub const VOICE_PANEL_WIDTH: i64 = VOICE_SIDEBAR_WIDTH;

/// Room for the voice panel at all, next to a channel list and a usable chat.
/// `useVoiceLayout`'s clamp cannot save it: it measures a container the panel
/// grew.
pub fn has_room_for_voice_panel(window_width: i64) -> bool {
    let needed = PAGE_PADDING
        + RAIL_WIDTH
        + GAP
        + channel_list_width(window_width)
        + GAP
        // The smallest the grip sets, and its gap.
        + VOICE_PRESET_1
        + 16
        + MIN_CHAT_WIDTH
        + GAP
        + MEMBER_STRIP;

    window_width >= needed
}

/// One channel and nothing else. Not width alone — a phone that lost its
/// channel list has no way back, so `pointer_fine` guards it.
pub fn is_tiny_window(window_width: i64, pointer_fine: bool) -> bool {
    pointer_fine && window_width <= TINY_MAX_WIDTH
}

/// The server settings dialog's 2rem margins, 21px padding, 200px tab rail
/// and its gap.
pub const SERVER_SETTINGS_CHROME: i64 = 64 + 42 + 200 + 16;
/// User settings: 1.5rem margins, 21px padding, a 220px rail and its gap.
pub const USER_SETTINGS_CHROME: i64 = 48 + 42 + 220 + 16;
const MIN_SETTINGS_CONTENT: i64 = 400;

/// Whether a settings dialog's tabs fit as a rail beside the page. Below this
/// they are a picker.
pub fn has_room_for_settings_rail(window_width: i64, chrome: i64) -> bool {
    window_width - chrome >= MIN_SETTINGS_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // 1025 clears the compact step but not a 600px call beside it.
        assert!(has_room_for_member_list(1025, 0, 0));
        assert!(!has_room_for_member_list(1025, VOICE_PANEL_WIDTH, 0));
    }

    #[test]
    fn a_thread_beside_the_chat_asks_for_a_readable_chat_not_a_minimal_one() {
        // With no thread this is the 1024 step alone. With one it is a sum,
        // and the chat in that sum is 440 rather than 200.
        assert!(has_room_for_member_list(1100, 0, 0));
        assert!(!has_room_for_member_list(1100, 0, THREAD_PANEL_WIDTH));
        // 1332 is where the sum comes out, so a wider window holds all three.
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
        // The same window, with and without the channel column in the row.
        assert_eq!(member_list_mode(1100, 352, false, 0, true), MemberListMode::Avatars);
        assert_eq!(member_list_mode(1100, 352, false, 0, false), MemberListMode::Full);
    }

    #[test]
    fn the_thread_sits_beside_the_chat_only_with_room_for_both() {
        assert!(has_room_for_thread_beside(1400, 0));
        assert!(!has_room_for_thread_beside(900, 0));
        // A call takes its width out of the same row.
        assert!(!has_room_for_thread_beside(1400, VOICE_PANEL_WIDTH));
    }

    #[test]
    fn the_voice_panel_needs_preset_one_and_a_chat_beside_it() {
        assert!(has_room_for_voice_panel(1200));
        assert!(!has_room_for_voice_panel(600));
    }

    #[test]
    fn tiny_is_a_narrow_window_with_a_mouse_not_a_phone() {
        // The guard reads backwards from the name: a coarse pointer at the
        // same width is *not* tiny, because a phone that lost its channel
        // list has no way back.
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
        // User settings carry more chrome, so they need a wider window.
        assert!(USER_SETTINGS_CHROME > SERVER_SETTINGS_CHROME);
    }
}
