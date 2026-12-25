use super::*;
use crate::models::*;
use std::collections::{HashMap, HashSet};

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
        changed: &mut HashSet<GuildId>,
        out: &mut Vec<Effect>,
    ) {
        let gid = guild.id;
        self.invalidate_archives(gid);
        let recovered = self.unavailable.remove(&gid);
        let new = !self.guilds.contains_key(&gid);
        let selected = (self.guild == Some(gid))
            .then(|| self.member_selected())
            .flatten();
        if replace_members {
            // The Gateway snapshot already includes an index.
            changed.remove(&gid);
        } else if let Some(previous) = self.guilds.remove(&gid) {
            // Catalog updates contain only the current bot's membership.
            // A channel rename shouldn't clone or sort the entire server.
            let mut members = previous.members;
            if let Some(me) = &self.me {
                let before = members.remove(&me.id);
                let key = |m: &Member| (m.user.name.clone(), m.roles.clone());
                if before.as_ref().map(key) != guild.members.get(&me.id).map(key) {
                    changed.insert(gid);
                }
            }
            if guild.roles != previous.roles {
                changed.insert(gid);
            }
            members.extend(guild.members);
            guild.members = members;
            guild.voice = previous.voice;
            guild.presence = previous.presence;
            guild.roster = previous.roster;
        } else {
            changed.insert(gid);
        }
        if replace_members && let Some(id) = selected {
            self.member_index = guild
                .roster
                .iter()
                .position(|row| matches!(row, MemberRow::Person(who) if *who == id))
                .unwrap_or(1);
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
                // A fresh GuildCreate describes active threads only. It
                // cannot confirm a cached private archive membership.
                && (!replace_members || old.archived && old.private_membership.is_none())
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
                    chat.clear_history();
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
        if self.guild == Some(gid) {
            if recovered {
                self.status = "Server available".into();
            }
            self.load_current_history(out);
        }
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

    pub(super) fn invalidate_archives(&mut self, guild: GuildId) {
        if self.archive_request.is_some_and(|(parent, _)| {
            self.rooms
                .get(&parent)
                .is_none_or(|r| r.guild == Some(guild))
        }) {
            self.archive_request = None;
        }
    }

    pub(super) fn fresh_shard(&mut self, shard: u32, total: u32, guilds: HashSet<GuildId>) {
        if shard >= total {
            return;
        }
        let belongs = |id| serenity::utils::shard_id(id, total) == shard;
        let removed: Vec<_> = self
            .guilds
            .keys()
            .copied()
            .filter(|id| belongs(*id) && !guilds.contains(id))
            .collect();
        for id in removed {
            self.remove_guild(id);
        }
        // Hide private archives immediately, even when the replacement
        // GuildCreate is delayed or the guild stays unavailable.
        if let Some((parent, _)) = self.archive_request
            && self
                .rooms
                .get(&parent)
                .and_then(|r| r.guild)
                .is_some_and(belongs)
        {
            self.archive_request = None;
        }
        let stale: Vec<_> = self
            .rooms
            .values()
            .filter(|r| {
                r.archived && r.private_membership.is_some() && r.guild.is_some_and(belongs)
            })
            .map(|r| r.id)
            .collect();
        for id in stale {
            self.remove_room(id);
        }
    }

    pub(super) fn remove_room(&mut self, id: ChannelId) {
        if self.archive_request.is_some_and(|(parent, _)| parent == id) {
            self.archive_request = None;
        }
        if let Some(Dialog::List { items, .. }) = &self.dialog
            && items
                .iter()
                .any(|i| matches!(i.action, Action::Open(room) if room == id))
        {
            self.dialog = None;
        }
        if self.selected_post == Some(id) {
            self.selected_post = None;
        }
        if self.nav_cursor == Some(NavRow::Room(id)) {
            self.nav_cursor = None;
        }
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

    pub(super) fn pause_guild(&mut self, id: GuildId) {
        self.invalidate_archives(id);
        let Some(g) = self.guilds.get_mut(&id) else {
            return;
        };
        self.unavailable.insert(id);
        g.members.clear();
        g.roster.clear();
        g.roles.clear();
        g.presence.clear();
        g.voice.clear();
        g.count = 0;
        for room in self.rooms.values_mut().filter(|r| r.guild == Some(id)) {
            room.permissions = Permissions::empty();
            if let Some(chat) = self.chats.get_mut(&room.id) {
                chat.clear_history();
            }
        }
        if self.guild == Some(id) {
            self.dialog = None;
            self.focus = Focus::Chat;
            self.status = "Server unavailable · drafts kept".into();
        }
    }

    pub(super) fn remove_guild(&mut self, id: GuildId) {
        self.unavailable.remove(&id);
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
            self.nav_cursor = None;
            self.focus = Focus::Servers;
            self.dialog = None;
        }
        if self.server_cursor == Some(id) {
            self.server_cursor = self.guild;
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
