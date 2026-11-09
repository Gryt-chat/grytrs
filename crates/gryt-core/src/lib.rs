//! Gryt's shared client logic in Rust. Stage 1 of the POC: identity, the
//! protocol the Gryt server speaks, the SFU's own signalling, the join
//! handshake, and a WebSocket under them. No UI, no MLS.

pub mod activity;
pub mod bento_layout;
pub mod call_bubbles;
pub mod call_clock;
pub mod call_controls;
pub mod channel_kind;
pub mod contact_filter;
pub mod contact_prefs;
pub mod dm;
pub mod dm_info;
pub mod dm_rows;
pub mod doctor;
pub mod embeds;
pub mod emoji_files;
pub mod emoji_query;
pub mod emote_import;
pub mod fake_participants;
pub mod files;
pub mod forum;
pub mod friend_list;
pub mod forum_tags;
pub mod hidden;
pub mod http;
pub mod identity;
pub mod links;
pub mod mark_read;
pub mod mentions;
pub mod narrow_layout;
pub mod name_tags;
pub mod polls;
pub mod protocol;
pub mod permission_labels;
pub mod scope;
pub mod security_notices;
pub mod speaking;
pub mod sidebar;
pub mod session;
pub mod sfu;
pub mod socketio;
pub mod transport;
pub mod voice_call;
pub mod voice_grip;
pub mod voice_lifecycle;
pub mod voice_order;
