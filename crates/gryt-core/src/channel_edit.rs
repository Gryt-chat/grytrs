use crate::channel_kind::{to_fields, Kind, Level};
use crate::forum_tags::Tag;
use crate::session::Command;
use crate::sidebar::{place_new_channel, Item, Placement};

pub struct New {
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub level: Level,
    pub place: Placement,
    pub tags: Vec<Tag>,
}

// A channel nobody placed has no row in the list, so making one is always both.
pub fn create(items: &[Item], new: New, channel_id: String, item_id: String) -> [Command; 2] {
    let fields = to_fields(new.kind);
    let spot = place_new_channel(items, &new.place);
    [
        Command::UpsertChannel {
            channel_id: channel_id.clone(),
            name: new.name,
            kind: fields.kind.into(),
            layout: fields.layout.into(),
            automated: fields.automated,
            description: Some(new.description).filter(|d| !d.is_empty()),
            level: new.level.wire().into(),
            parent_item_id: spot.parent_item_id.clone(),
            tags: if new.kind == Kind::Forum { new.tags } else { Vec::new() },
        },
        Command::UpsertSidebarItem { item_id, kind: "channel".into(), channel_id: Some(channel_id), position: spot.position, parent_item_id: spot.parent_item_id },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel_kind::default_level;

    #[test]
    fn a_new_channel_comes_with_its_place_in_the_list() {
        let folder = Item { id: "f".into(), kind: crate::sidebar::Kind::Folder, position: Some(10), channel_id: None, spacer_height: None, label: None, parent_item_id: None };
        let new = New {
            name: "news".into(),
            description: String::new(),
            kind: Kind::Automated,
            level: default_level(Kind::Automated),
            place: Placement { folder_id: Some("f".into()), after_item_id: None },
            tags: vec![],
        };
        let [channel, item] = create(&[folder], new, "chan_1".into(), "sb_1".into());
        let Command::UpsertChannel { automated, level, description, parent_item_id, kind, .. } = channel else { panic!() };
        assert_eq!((automated, level.as_str(), description, parent_item_id.as_deref(), kind.as_str()), (true, "none", None, Some("f"), "text"));
        let Command::UpsertSidebarItem { channel_id, position, parent_item_id, .. } = item else { panic!() };
        assert_eq!((channel_id.as_deref(), position, parent_item_id.as_deref()), (Some("chan_1"), 20, Some("f")));
    }
}
