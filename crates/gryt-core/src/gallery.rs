use crate::trf;
use crate::lang::tr;
use crate::protocol::Attachment;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryItem {
    pub kind: &'static str,
    pub name: String,
    pub file_id: String,
    pub local: Option<String>,
    pub has_thumbnail: bool,
}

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
            if meta.deleted || meta.refused || meta.processing || (meta.open_sealed && local_of(meta).is_none()) {
                return None;
            }
            let mime = meta.mime.as_deref().unwrap_or("");
            let kind = ["image", "video"].into_iter().find(|k| mime.starts_with(&format!("{k}/")))?;
            let fallback = if kind == "video" { tr("Video") } else { tr("Picture") };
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
    pub label: String,
    pub dead: bool,
    pub reason: Option<&'static str>,
    pub hint: String,
}

pub fn invite_state(invite: &MemberInvite) -> InviteState {
    let dead = invite.revoked != Some(false);
    let mut hint = vec![invite.code.clone()].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>();
    if let Some(max) = invite.max_uses.filter(|m| *m > 0) {
        hint.push(trf!("{used} of {max} used", used = invite.uses_consumed.unwrap_or(0), max));
    }
    InviteState {
        label: invite.note.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| invite.code.clone()),
        dead,
        reason: dead.then_some(if invite.revoked.is_none() { "deleted" } else { "revoked" }),
        hint: hint.join(" \u{b7} "),
    }
}
