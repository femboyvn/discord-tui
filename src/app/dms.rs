use super::*;
use crate::{
    models::*,
    storage::{DmIds, StorageCommand},
};

impl AppState {
    pub fn dm_presence(&self, recipient: UserId) -> Option<Presence> {
        self.guilds.values().find_map(|guild| {
            guild
                .members
                .contains_key(&recipient)
                .then(|| guild.presence(recipient))
        })
    }

    pub(super) fn dm_owner(&self) -> Option<UserId> {
        self.me
            .as_ref()
            .filter(|u| u.bot && !self.demo && self.config.storage.remember_dm_ids)
            .map(|u| u.id)
    }

    pub(super) fn restore_dms(&mut self, bot: UserId, entries: Vec<DmIds>) {
        if self.dm_owner() != Some(bot) {
            return;
        }
        for entry in entries {
            if self.forgotten.contains(&entry.channel_id) {
                continue;
            }
            let user = User::unnamed(entry.recipient_id);
            let mut room = Room::dm(entry.channel_id, &user);
            // Treat the local file as untrusted. The channel and recipient must
            // match a real private channel before reading or sending anything.
            room.permissions = Permissions::empty();
            self.rooms.entry(room.id).or_insert(room);
        }
    }

    pub(super) fn discover(&mut self, room: Room, out: &mut Vec<Effect>) {
        let Some(recipient_id) = room.recipient else {
            return;
        };
        if room.guild.is_some() || room.kind != Kind::Dm {
            return;
        }
        let channel_id = room.id;
        self.forgotten.remove(&channel_id);
        if let Some(me) = self.dm_owner()
            && self
                .rooms
                .get(&channel_id)
                .is_none_or(|r| r.recipient != Some(recipient_id))
        {
            out.push(Effect::Storage(StorageCommand::Remember(
                me,
                DmIds {
                    channel_id,
                    recipient_id,
                },
            )));
        }
        self.rooms.insert(channel_id, room);
    }

    pub(super) fn verified(&mut self, room: Room, out: &mut Vec<Effect>) {
        let id = room.id;
        if room.kind == Kind::Dm
            && self
                .rooms
                .get(&id)
                .is_some_and(|r| r.kind == Kind::Dm && r.recipient == room.recipient)
        {
            self.rooms.insert(id, room);
            if self.channel == Some(id) {
                self.open(id, out);
            }
        }
    }
}
