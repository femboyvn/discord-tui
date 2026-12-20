use super::*;

use crate::models::{GuildId, Presence as Status};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

impl AppState {
    pub fn observe(&mut self, event: AppEvent) -> Vec<Effect> {
        self.observe_batch([event])
    }

    /// Preserve Gateway order but sort each affected member list just once
    /// before the next frame, even during a burst of presences or chunks.
    pub fn observe_batch(&mut self, events: impl IntoIterator<Item = AppEvent>) -> Vec<Effect> {
        let mut changed = HashSet::new();
        let mut effects = vec![];
        for event in events {
            effects.extend(self.apply(event, &mut changed));
        }
        for guild in changed {
            self.refresh_roster(guild);
        }
        effects
    }

    fn apply(&mut self, event: AppEvent, changed: &mut HashSet<GuildId>) -> Vec<Effect> {
        use AppEvent::*;
        let mut out = vec![];
        match event {
            Voice(ev) => self.voice_event(ev),
            Authenticated(user) => {
                if !user.bot {
                    self.quit = true;
                    return out;
                }
                self.me = Some(user);
                if let Some(me) = self.dm_owner() {
                    out.push(Effect::Storage(crate::storage::StorageCommand::Load(me)));
                }
            }
            Connected(connected) => {
                let reconnect =
                    connected && !self.connected && self.me.is_some() && !self.guilds.is_empty();
                self.connected = connected;
                if connected {
                    self.status.clear();
                    if reconnect
                        && let Some(channel) = self.channel
                        && self.room().is_some_and(|r| r.history())
                        && let Some(chat) = self.chats.get_mut(&channel)
                        && !chat.loading
                    {
                        chat.loading = true;
                        out.push(Effect::Discord(Command::History {
                            channel,
                            before: None,
                            limit: self.config.chat.history_page_size,
                        }));
                    }
                } else {
                    self.status = "Reconnecting… · drafts kept".into();
                    self.silence(true);
                    self.call.connected = false;
                    if self.call.channel.is_some() {
                        out.push(self.sync());
                    }
                }
            }
            GuildLoaded(g, rooms) => self.load_guild(*g, rooms, true, changed, &mut out),
            Catalog(g, rooms) => self.load_guild(*g, rooms, false, changed, &mut out),
            GuildRemoved(id) => self.remove_guild(id),
            RoomRemoved(id) => self.remove_room(id),
            ThreadChanged(room) => {
                self.upsert_thread(room);
            }
            ThreadMembership(gid, id, joined) => {
                if let Some(room) = self.rooms.get_mut(&id)
                    && room.guild == Some(gid)
                    && room.private_membership.is_some()
                {
                    room.private_membership = Some(joined);
                    if !joined && !room.permissions.manage_threads() {
                        self.remove_room(id);
                    }
                }
            }
            Threads(gid, parents, rooms) => {
                let ids: std::collections::HashSet<_> = rooms.iter().map(|r| r.id).collect();
                let removed: Vec<_> = self
                    .rooms
                    .values()
                    .filter(|r| {
                        r.guild == Some(gid)
                            && r.kind == crate::models::Kind::Thread
                            && !r.archived
                            && parents
                                .as_ref()
                                .is_none_or(|ids| r.parent.is_some_and(|p| ids.contains(&p)))
                            && !ids.contains(&r.id)
                    })
                    .map(|r| r.id)
                    .collect();
                for id in removed {
                    self.remove_room(id);
                }
                for room in rooms.into_iter().filter(|r| r.guild == Some(gid)) {
                    self.upsert_thread(room);
                }
            }
            Members {
                guild,
                members,
                presence,
                joined,
            } => {
                if let Some(g) = self.guilds.get_mut(&guild) {
                    for m in members {
                        if g.members.insert(m.user.id, m).is_none() && joined {
                            g.count += 1;
                        }
                    }
                    g.presence.extend(presence);
                    changed.insert(guild);
                }
            }
            MemberLeft(gid, id) => {
                if let Some(g) = self.guilds.get_mut(&gid) {
                    if g.members.remove(&id).is_some() {
                        g.count = g.count.saturating_sub(1);
                        changed.insert(gid);
                    }
                    g.voice.remove(&id);
                    g.presence.remove(&id);
                }
            }
            Presence(gid, id, status) => {
                if let Some(g) = self.guilds.get_mut(&gid) {
                    let previous = g.presence.insert(id, status).unwrap_or_default();
                    if (previous == Status::Offline) != (status == Status::Offline)
                        && g.members.contains_key(&id)
                    {
                        changed.insert(gid);
                    }
                }
            }
            Participant(gid, id, voice) => {
                if let Some(g) = self.guilds.get_mut(&gid) {
                    if let Some(v) = voice {
                        g.voice.insert(id, v);
                    } else {
                        g.voice.remove(&id);
                    }
                }
                if self.call.guild == Some(gid)
                    && self.me.as_ref().is_some_and(|me| me.id == id)
                    && self.call.connected
                {
                    if voice.is_none_or(|v| Some(v.channel) != self.call.channel) {
                        out.extend(self.voice(VoiceAction::Disconnect));
                    } else if self.call.unmuted && !self.can_speak() {
                        out.extend(self.voice(VoiceAction::Mute));
                    }
                }
            }
            Discovered(room) => self.discover(room, &mut out),
            Remembered(bot, entries) => self.restore_dms(bot, entries),
            VerifiedDm(room) => self.verified(room, &mut out),
            Fatal(reason) => {
                self.status = reason.into();
                self.quit = true;
            }
            Incoming(msg) => {
                let id = msg.id;
                let own = self.me.as_ref().is_some_and(|u| u.id == msg.author.id);
                if self
                    .rooms
                    .get(&msg.channel)
                    .is_some_and(|r| r.chat_access())
                {
                    let chat = self.chats.entry(msg.channel).or_default();
                    if !chat.deleted.contains(&id) && !chat.messages.contains_key(&id) {
                        chat.typing.remove(&msg.author.id);
                        if !own && (self.channel != Some(msg.channel) || chat.selected.is_some()) {
                            if chat.unread == 0 {
                                chat.first_unread = Some(id);
                            }
                            chat.unread = chat.unread.saturating_add(1);
                        }
                        chat.messages.insert(id, msg);
                    }
                }
            }
            MessagePatch {
                channel,
                id,
                body,
                attachments,
                reactions,
            } => {
                if let Some(m) = self
                    .chats
                    .get_mut(&channel)
                    .and_then(|c| c.messages.get_mut(&id))
                {
                    if let Some(text) = body {
                        m.edited = true;
                        m.body = text;
                    }
                    if let Some(files) = attachments {
                        m.attachments = files;
                    }
                    if let Some(reactions) = reactions {
                        m.reactions = reactions;
                    }
                }
            }
            Reaction {
                channel,
                message,
                emoji,
                add,
                mine,
            } => {
                if let Some(m) = self
                    .chats
                    .get_mut(&channel)
                    .and_then(|c| c.messages.get_mut(&message))
                {
                    match (emoji, add) {
                        (None, _) => m.reactions.clear(),
                        (Some(emoji), None) => m.reactions.retain(|r| r.emoji != emoji),
                        (Some(emoji), Some(add)) => {
                            if let Some(r) = m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                                if !mine || r.mine != add {
                                    r.count = if add {
                                        r.count.saturating_add(1)
                                    } else {
                                        r.count.saturating_sub(1)
                                    };
                                }
                                if mine {
                                    r.mine = add;
                                }
                                m.reactions.retain(|r| r.count != 0);
                            } else if add {
                                m.reactions.push(crate::models::Reaction {
                                    emoji,
                                    count: 1,
                                    mine,
                                });
                            }
                        }
                    }
                }
            }
            Updated(msg) => {
                if let Some(chat) = self.chats.get_mut(&msg.channel)
                    && !chat.deleted.contains(&msg.id)
                    && (chat.messages.contains_key(&msg.id) || chat.loading)
                {
                    chat.messages.insert(msg.id, msg);
                }
            }
            Deleted(ch, id) => {
                if let Some(chat) = self.chats.get_mut(&ch) {
                    chat.deleted.insert(id);
                    chat.messages.remove(&id);
                    if chat.selected == Some(id) {
                        chat.selected = chat.messages.range(..id).next_back().map(|(k, _)| *k);
                    }
                    if chat.draft.edit == Some(id) {
                        chat.draft = chat.suspended.take().unwrap_or_default();
                    }
                    if chat.draft.reply == Some(id) {
                        chat.draft.reply = None;
                    }
                }
            }
            HistoryLoaded {
                channel,
                messages,
                more,
            } => {
                if self.rooms.get(&channel).is_some_and(|r| r.history())
                    && let Some(chat) = self.chats.get_mut(&channel)
                {
                    for msg in messages {
                        if msg.channel == channel && !chat.deleted.contains(&msg.id) {
                            chat.messages.entry(msg.id).or_insert(msg);
                        }
                    }
                    chat.loaded = true;
                    chat.loading = false;
                    chat.exhausted = !more;
                }
            }
            HistoryFailed(channel) => {
                if let Some(chat) = self.chats.get_mut(&channel) {
                    chat.loading = false;
                }
                self.status = "History unavailable · reopen to retry".into();
            }
            Sent(msg) => {
                if let Some(chat) = self.chats.get_mut(&msg.channel) {
                    if chat.sending.take().is_some_and(|sent| sent == chat.draft) {
                        chat.draft = chat.suspended.take().unwrap_or_default();
                    }
                    if !chat.deleted.contains(&msg.id) {
                        chat.messages.insert(msg.id, msg);
                    }
                    chat.selected = None;
                }
            }
            SendFailed(channel) => {
                if let Some(chat) = self.chats.get_mut(&channel) {
                    chat.sending = None;
                }
                self.status = "Send failed · draft kept".into();
            }
            OpenDm(room) => {
                let id = room.id;
                let requested = self.opening_dm.is_some() && self.opening_dm == room.recipient;
                if !self.forgotten.contains(&id) || requested {
                    self.discover(room, &mut out);
                    if requested {
                        self.opening_dm = None;
                        self.open(id, &mut out);
                    }
                }
            }
            Archived(parent, rooms) => {
                let mut items = vec![];
                let requested = self.archive_parent == Some(parent);
                if requested {
                    self.archive_parent = None;
                }
                for room in rooms {
                    let item = Item::new(room.label(), Action::Open(room.id));
                    if room.parent == Some(parent)
                        && self
                            .rooms
                            .get(&parent)
                            .is_some_and(|r| r.permissions.read_message_history())
                        && !self.rooms.get(&room.id).is_some_and(|r| !r.archived)
                        && self.upsert_thread(room)
                    {
                        items.push(item);
                    }
                }
                if requested && self.dialog.is_none() {
                    self.list(
                        "Archived threads",
                        "Select a thread to read its history",
                        items,
                    );
                }
            }
            Typing(ch, user) => {
                if self.me.as_ref().is_some_and(|me| me.id != user.id)
                    && let Some(chat) = self.chats.get_mut(&ch)
                {
                    chat.typing.insert(user.id, (user.name, Instant::now()));
                }
            }
            Moderated(request) => {
                self.moderated(request, changed);
                self.status = format!("{} · done", request.kind.label());
            }
            Notice(msg) => self.status = msg.into(),
        }
        if self.active_test.is_some() && !matches!(self.dialog, Some(Dialog::Audio(_))) {
            self.stop_test(&mut out);
        }
        if let Some(id) = self.call.channel {
            if self.rooms.get(&id).is_none_or(|r| {
                !r.kind.voice() || !r.permissions.connect() || !r.permissions.view_channel()
            }) {
                out.extend(self.voice(VoiceAction::Disconnect));
            } else if self.call.unmuted && !self.can_speak() {
                out.extend(self.voice(VoiceAction::Mute));
            }
        }
        out
    }

    fn moderated(&mut self, request: Moderation, changed: &mut HashSet<GuildId>) {
        use ModerationKind::*;
        let target = request.target;
        if let Delete(id) = request.kind
            && let Some(ch) = target.channel
        {
            self.observe(AppEvent::Deleted(ch, id));
            return;
        }
        let Some(g) = target.guild.and_then(|id| self.guilds.get_mut(&id)) else {
            return;
        };
        let user = target.user;
        match request.kind {
            Ban | Kick => {
                if g.members.remove(&user).is_some() {
                    g.count = g.count.saturating_sub(1);
                }
                g.presence.remove(&user);
                g.voice.remove(&user);
                changed.insert(g.id);
            }
            Timeout(_) | RemoveTimeout => {
                if let Some(member) = g.members.get_mut(&user) {
                    member.timeout_until = match request.kind {
                        Timeout(n) => {
                            Some(chrono::Utc::now() + chrono::TimeDelta::seconds(i64::from(n)))
                        }
                        _ => None,
                    };
                }
            }
            Disconnect => {
                g.voice.remove(&user);
            }
            action => {
                if let Some(voice) = g.voice.get_mut(&user)
                    && Some(voice.channel) == target.channel
                {
                    match action {
                        Mute(on) => {
                            voice.muted = on;
                            voice.server_mute = on;
                        }
                        Deafen(on) => {
                            voice.deaf = on;
                            voice.server_deaf = on;
                        }
                        Move(ch) => voice.channel = ch,
                        _ => {}
                    }
                }
            }
        }
    }

    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        for chat in self.chats.values_mut() {
            let old = chat.typing.len();
            chat.typing
                .retain(|_, (_, t)| t.elapsed() < Duration::from_secs(10));
            changed |= old != chat.typing.len();
        }
        changed
    }
}
