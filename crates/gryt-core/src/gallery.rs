//! `lightboxGallery.ts` and `memberInvite.ts`: a message's pictures and videos
//! for the lightbox, and how a member's invite reads on the Members tab.

use crate::protocol::Attachment;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryItem {
    /// "image" or "video".
    pub kind: &'static str,
    pub name: String,
    pub file_id: String,
    pub local: Option<String>,
    pub has_thumbnail: bool,
}

/// `galleryOf`: the message's pictures and videos in the order they were sent.
/// Anything still processing, refused, or sealed and not decrypted yet stays out,
/// and so does everything when there's no server to load from.
pub fn gallery_of(file_ids: &[String], enriched: &[Attachment], has_host: bool) -> Vec<GalleryItem> {
    if !has_host {
        return Vec::new();
    }
    let local_of = |m: &Attachment| m.local_url.clone().filter(|u| !u.is_empty());
    file_ids
        .iter()
        .enumerate()
        .filter_map(|(i, file_id)| {
            let meta = enriched.get(i)?;
            // A sealed file not decrypted yet would load as ciphertext from the server.
            if meta.refused || meta.processing || (meta.open_sealed && local_of(meta).is_none()) {
                return None;
            }
            let mime = meta.mime.as_deref().unwrap_or("");
            let kind = ["image", "video"].into_iter().find(|k| mime.starts_with(&format!("{k}/")))?;
            let fallback = if kind == "video" { "Video" } else { "Picture" };
            Some(GalleryItem {
                kind,
                name: meta.original_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.into()),
                file_id: file_id.clone(),
                local: local_of(meta),
                has_thumbnail: meta.has_thumbnail,
            })
        })
        .collect()
}

/// A member's invite as `members:list` carries it. `revoked` is None when the invite
/// is gone altogether, which is a third state, not a false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberInvite {
    pub code: String,
    pub note: Option<String>,
    pub revoked: Option<bool>,
    pub uses_consumed: Option<u64>,
    pub max_uses: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteState {
    /// The note when it has one, the code when not.
    pub label: String,
    /// Whether nobody can arrive on it any more.
    pub dead: bool,
    /// "revoked" or "deleted" beside a dead one.
    pub reason: Option<&'static str>,
    /// The code, and the use count while the invite still exists.
    pub hint: String,
}

/// `inviteState`. `revoked != Some(false)`: a deleted invite is every bit as
/// shut, and would otherwise draw as live (GRYT-923).
pub fn invite_state(invite: &MemberInvite) -> InviteState {
    let dead = invite.revoked != Some(false);
    let mut hint = vec![invite.code.clone()].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>();
    if let Some(max) = invite.max_uses.filter(|m| *m > 0) {
        hint.push(format!("{} of {max} used", invite.uses_consumed.unwrap_or(0)));
    }
    InviteState {
        label: invite.note.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| invite.code.clone()),
        dead,
        reason: dead.then_some(if invite.revoked.is_none() { "deleted" } else { "revoked" }),
        hint: hint.join(" \u{b7} "),
    }
}
