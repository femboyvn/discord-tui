use super::*;
use crate::models::*;
use std::collections::HashMap;

impl AppState {
    pub fn start_at(&mut self, guild: Option<GuildId>, channel: Option<ChannelId>) -> Vec<Effect> {
        self.initial = guild.map(|g| (g, channel));
        let mut out = vec![];
        if let Some(g) = guild.filter(|id| self.guilds.contains_key(id)) {
            self.try_start(g, &mut out);
        }
        out
    }

    fn try_start(&mut self, guild: GuildId, out: &mut Vec<Effect>) {
        if let Some((requested, channel)) = self.initial {
            if requested != guild {
                return;
            }
            self.initial = None;
            if let Some(id) = channel.filter(|id| {
                self.rooms
                    .get(id)
                    .is_some_and(|r| r.guild == Some(guild) && r.kind != Kind::Category)
            }) {
                self.open(id, out);
                return;
            }
            self.select_server(Some(guild), out);
            if channel.is_some() {
                self.status = "Requested channel is unavailable in this server".into();
            }
        } else if self.channel.is_none() && self.guild.is_none() && self.guilds.len() == 1 {
            self.select_server(Some(guild), out);
        } else {
            return;
        }
        if self.channel.is_some() {
            self.focus = Focus::Chat;
        }
    }

    pub(super) fn load_guild(
        &mut self,
        mut guild: Guild,
        rooms: Vec<Room>,
        replace_members: bool,
        out: &mut Vec<Effect>,
    ) {
        let gid = guild.id;
        let new = !self.guilds.contains_key(&gid);
        if !replace_members && let Some(previous) = self.guilds.remove(&gid) {
            guild.members.extend(
                previous
                    .members
                    .into_iter()
                    .filter(|(id, _)| !self.me.as_ref().is_some_and(|u| &u.id == id)),
            );
            guild.voice = previous.voice;
            guild.presence = previous.presence;
            guild.index_members();
        }
        self.guilds.insert(gid, guild);
        let mut fresh: HashMap<_, _> = rooms
            .into_iter()
            .filter(|r| r.guild == Some(gid))
            .map(|r| (r.id, r))
            .collect();
        let mut removed = vec![];
        for old in self.rooms.values().filter(|r| r.guild == Some(gid)) {
            if !fresh.contains_key(&old.id)
                && old.kind == Kind::Thread
                && (!replace_members || old.archived)
                && let Some(parent) = old.parent.and_then(|p| fresh.get(&p))
            {
                let mut thread = old.clone();
                if thread.inherit(parent) {
                    fresh.insert(thread.id, thread);
                }
            }
            let Some(next) = fresh.get(&old.id) else {
                removed.push(old.id);
                continue;
            };
            if old.history() && !next.history() || old.chat_access() && !next.chat_access() {
                // Discard no-longer-readable history including search results.
                // Keep unsent text scoped to this conversation.
                if let Some(chat) = self.chats.get_mut(&old.id) {
                    let mut draft = chat
                        .suspended
                        .take()
                        .unwrap_or_else(|| std::mem::take(&mut chat.draft));
                    draft.reply = None;
                    *chat = Timeline {
                        draft,
                        ..Timeline::default()
                    };
                }
                if self.channel == Some(old.id) {
                    self.dialog = None;
                    self.focus = Focus::Chat;
                }
            }
        }
        for id in removed {
            self.remove_room(id);
        }
        self.rooms.extend(fresh);
        if new {
            self.try_start(gid, out);
        }
        if self.guild == Some(gid) && self.channel.is_none() {
            self.select_server(Some(gid), out);
        }
        let index = self.servers().position(|g| g == self.guild).unwrap_or(0);
        self.server_index = index;
    }

    pub(super) fn upsert_thread(&mut self, mut room: Room) -> bool {
        if let Some(parent) = room.parent.and_then(|p| self.rooms.get(&p))
            && room.inherit(parent)
        {
            self.rooms.insert(room.id, room);
            return true;
        }
        false
    }

    pub(super) fn remove_room(&mut self, id: ChannelId) {
        self.rooms.remove(&id);
        self.chats.remove(&id);
        self.collapsed.remove(&id);
        self.last_channels.retain(|_, channel| *channel != id);
        if self.channel == Some(id) {
            self.channel = None;
            self.focus = Focus::Channels;
            self.dialog = None;
        }
    }

    pub(super) fn remove_guild(&mut self, id: GuildId) {
        self.guilds.remove(&id);
        let removed: Vec<_> = self
            .rooms
            .values()
            .filter(|r| r.guild == Some(id))
            .map(|r| r.id)
            .collect();
        for id in removed {
            self.remove_room(id);
        }
        if self.guild == Some(id) {
            self.guild = None;
            self.server_index = 0;
            self.focus = Focus::Servers;
            self.dialog = None;
        }
    }

    pub(super) fn refresh_roster(&mut self, guild: GuildId) {
        let selected = self.member_selected();
        let Some(g) = self.guilds.get_mut(&guild) else {
            return;
        };
        g.index_members();
        if self.guild == Some(guild) {
            self.member_index = g
                .roster
                .iter()
                .position(|r| matches!(r,MemberRow::Person(uid) if Some(*uid)==selected))
                .unwrap_or(1);
        }
    }
}
