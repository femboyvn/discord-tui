use super::*;
use crate::models::*;

fn step(i: usize, n: i32, len: usize) -> usize {
    i.saturating_add_signed(n as isize)
        .min(len.saturating_sub(1))
}

impl AppState {
    pub fn nav_action(&self, id: ChannelId) -> Option<Action> {
        let room = self.rooms.get(&id)?;
        Some(match room.kind {
            Kind::Category => Action::Category(id),
            Kind::Voice | Kind::Stage if self.voice_enabled() => {
                Action::Voice(VoiceAction::Join(id))
            }
            _ => Action::Open(id),
        })
    }

    pub fn dispatch(&mut self, action: Action) -> Vec<Effect> {
        let mut effects = vec![];
        if matches!(
            action,
            Action::Open(_)
                | Action::Server(_)
                | Action::Escape
                | Action::Back
                | Action::Compose
                | Action::Input(_)
        ) {
            self.opening_dm = None;
            self.archive_request = None;
        }
        if !matches!(action, Action::Hold(..) | Action::Focused(_)) {
            self.status.clear();
        }
        if matches!(self.dialog, Some(Dialog::Audio(_) | Dialog::Volume { .. }))
            && matches!(
                action,
                Action::Activate
                    | Action::Back
                    | Action::Escape
                    | Action::Choose(_)
                    | Action::Step(_)
                    | Action::Horizontal(_)
                    | Action::Adjust(..)
            )
        {
            return self.settings_action(action);
        }
        match action {
            Action::Quit => {
                self.silence(true);
                self.quit = true;
            }
            Action::Focused(focused) => return self.focus_changed(focused),
            Action::Hold(source, pressed) => return self.hold(source, pressed),
            Action::Voice(v) => return self.voice(v),
            Action::ChangeFocus(reverse) => {
                let panels = if self.guild.is_some() {
                    &[Focus::Servers, Focus::Channels, Focus::Chat, Focus::Members][..]
                } else {
                    &[Focus::Servers, Focus::Channels, Focus::Chat][..]
                };
                let i = panels.iter().position(|f| *f == self.focus).unwrap_or(2);
                self.focus =
                    panels[(i + if reverse { panels.len() - 1 } else { 1 }) % panels.len()];
            }
            Action::Focus(f) => self.focus = f,
            Action::ToggleChannels => {
                if self.compact {
                    self.focus = if matches!(self.focus, Focus::Channels | Focus::Servers) {
                        Focus::Chat
                    } else {
                        Focus::Channels
                    };
                } else {
                    self.config.ui.show_channel_sidebar = !self.config.ui.show_channel_sidebar;
                    self.focus = Focus::Chat;
                }
            }
            Action::ToggleMembers if self.guild.is_some() => {
                if self.compact {
                    self.focus = if self.focus == Focus::Members {
                        Focus::Chat
                    } else {
                        Focus::Members
                    };
                } else {
                    self.config.ui.show_members = !self.config.ui.show_members;
                    self.focus = Focus::Chat;
                }
            }
            Action::ToggleMembers => {}
            Action::Escape if self.dialog.is_some() => self.dialog = None,
            Action::Escape
                if self.focus == Focus::Composer
                    || self
                        .chat()
                        .is_some_and(|c| c.draft.reply.is_some() || c.draft.edit.is_some()) =>
            {
                self.stop_composing()
            }
            Action::Back | Action::Escape => {
                if self.dialog.take().is_none() {
                    self.focus = Focus::Chat;
                }
            }
            Action::Step(n) if self.dialog.is_none() => self.scroll(self.focus, n, &mut effects),
            Action::ScrollLines(offset) => {
                if let Some(chat) = self.channel.and_then(|id| self.chats.get_mut(&id)) {
                    chat.offset = offset;
                }
            }
            Action::Page(n) => self.scroll(Focus::Chat, n * 5, &mut effects),
            Action::Scroll(f, n) => self.scroll(f, n, &mut effects),
            Action::Latest => {
                if let Some(chat) = self.channel.and_then(|id| self.chats.get_mut(&id)) {
                    chat.offset = 0;
                    chat.selected = None;
                    chat.unread = 0;
                    chat.first_unread = None;
                }
            }
            Action::Jump(id) => {
                if let Some(chat) = self.channel.and_then(|id| self.chats.get_mut(&id))
                    && chat.messages.contains_key(&id)
                {
                    chat.offset = 0;
                    chat.selected = Some(id);
                    self.focus = Focus::Chat;
                }
            }
            Action::Activate if self.dialog.is_none() => {
                if let Some(a) = self.active_action() {
                    return self.dispatch(a);
                }
            }
            Action::Server(gid) => self.select_server(gid, &mut effects),
            Action::Open(id) => self.open(id, &mut effects),
            Action::Category(id) => {
                if !self.collapsed.remove(&id) {
                    self.collapsed.insert(id);
                }
                self.nav_cursor = Some(NavRow::Room(id));
                self.focus = Focus::Channels;
            }
            Action::Message(id, right) => {
                self.focus = Focus::Chat;
                let Some(chat) = self.channel.and_then(|id| self.chats.get_mut(&id)) else {
                    return effects;
                };
                if chat.messages.contains_key(&id) {
                    chat.offset = 0;
                    chat.selected = Some(id);
                    if right {
                        return self.dispatch(Action::Context);
                    }
                }
            }
            Action::Member(id, right) => {
                if let Some(index) = self.server().and_then(|g| {
                    g.roster
                        .iter()
                        .position(|r| matches!(r,MemberRow::Person(who) if *who==id))
                }) {
                    self.member_index = index;
                } else {
                    self.status = "Member no longer available".into();
                    return effects;
                }
                self.focus = Focus::Members;
                return self.dispatch(if right {
                    Action::Context
                } else {
                    Action::Profile(id)
                });
            }
            Action::Input(_) if self.dialog.is_some() => return self.dialog_action(action),
            Action::Compose
            | Action::Input(_)
            | Action::Send
            | Action::Reply(_)
            | Action::EditOwn(_) => {
                effects.extend(self.compose(action));
            }
            Action::Copy(id) => effects.push(Effect::Copy(id)),
            Action::Dm(id) => {
                if let Some(room) = self.rooms.values().find(|r| r.recipient == Some(id)) {
                    return self.dispatch(Action::Open(room.id));
                }
                if self.me.as_ref().is_none_or(|u| u.id != id) {
                    self.opening_dm = Some(id);
                    effects.push(Effect::Discord(Command::OpenDm(id)));
                }
            }
            Action::Forget => {
                if let Some(id) = self.room().filter(|r| r.kind == Kind::Dm).map(|r| r.id) {
                    self.rooms.remove(&id);
                    self.chats.remove(&id);
                    self.last_channels.remove(&None);
                    self.channel = None;
                    self.forgotten.insert(id);
                    if let Some(me) = self.dm_owner() {
                        effects.push(Effect::Storage(crate::storage::StorageCommand::Forget(
                            me, id,
                        )));
                    }
                    self.select_server(None, &mut effects);
                    self.status = "Forgot local DM".into();
                }
            }
            Action::Archives(id) => {
                if self.connected
                    && let Some(room) = self.rooms.get(&id)
                    && room.permissions.view_channel()
                    && room.permissions.read_message_history()
                    && matches!(
                        room.kind,
                        Kind::Text | Kind::News | Kind::Forum | Kind::Media
                    )
                {
                    self.request_sequence = self.request_sequence.wrapping_add(1);
                    self.archive_request = Some((id, self.request_sequence));
                    effects.push(Effect::Discord(Command::Archives {
                        request: self.request_sequence,
                        parent: id,
                    }));
                }
            }
            Action::Reaction(id, emoji) => {
                if let Some(room) = self.room()
                    && let Some(msg) = self.chat().and_then(|c| c.messages.get(&id))
                {
                    let existing = msg.reactions.iter().find(|r| r.emoji == emoji);
                    if room.can_react(existing.is_some()) {
                        effects.push(Effect::Discord(Command::React {
                            channel: room.id,
                            message: id,
                            emoji,
                            remove: existing.is_some_and(|r| r.mine),
                        }));
                    } else {
                        self.status = "Reaction unavailable".into();
                    }
                }
            }
            _ => return self.dialog_action(action),
        }
        effects
    }

    pub(super) fn select_server(&mut self, gid: Option<GuildId>, out: &mut Vec<Effect>) {
        if gid.is_some_and(|id| !self.guilds.contains_key(&id)) {
            return;
        }
        self.guild = gid;
        self.server_cursor = gid;
        self.member_index = 1;
        self.nav_cursor = None;
        self.channel = None;
        let last = self
            .last_channels
            .get(&gid)
            .copied()
            .filter(|id| self.rooms.get(id).is_some_and(|r| r.guild == gid));
        let next = last.or_else(|| {
            self.nav_rows().iter().find_map(|r| match *r {
                NavRow::Room(id)
                    if !matches!(
                        self.rooms[&id].kind,
                        Kind::Category | Kind::Voice | Kind::Stage
                    ) =>
                {
                    Some(id)
                }
                _ => None,
            })
        });
        if let Some(id) = next {
            self.open(id, out);
        }
        self.nav_cursor = self.nav_cursor.or_else(|| self.nav_rows().first().copied());
        self.focus = Focus::Channels;
    }

    pub(super) fn open(&mut self, id: ChannelId, out: &mut Vec<Effect>) {
        let Some(room) = self.rooms.get(&id) else {
            return;
        };
        if room.kind == Kind::Category {
            return;
        }
        let can_read = room.history();
        if !can_read && let Some(recipient_id) = room.recipient {
            out.push(Effect::Discord(Command::ResolveDm(crate::storage::DmIds {
                channel_id: id,
                recipient_id,
            })));
        }
        let guild = room.guild;
        if self.guild != guild {
            self.member_index = 1;
        }
        self.guild = guild;
        self.channel = Some(id);
        self.selected_post = None;
        self.last_channels.insert(guild, id);
        let parent = room.parent;
        if let Some(parent) = parent {
            self.collapsed.remove(&parent);
            if let Some(category) = self.rooms.get(&parent).and_then(|r| r.parent) {
                self.collapsed.remove(&category);
            }
        }
        self.server_cursor = guild;
        self.nav_cursor = Some(NavRow::Room(id));
        self.focus = Focus::Chat;
        let chat = self.chats.entry(id).or_default();
        chat.visited = true;
        chat.unread = 0;
        self.load_current_history(out);
    }

    pub(super) fn load_current_history(&mut self, out: &mut Vec<Effect>) {
        if let Some(id) = self.channel
            && self.rooms.get(&id).is_some_and(Room::history)
            && let Some(chat) = self.chats.get_mut(&id)
            && !chat.loaded
            && chat.loading.is_none()
        {
            self.request_sequence = self.request_sequence.wrapping_add(1);
            chat.begin_recent(self.request_sequence, self.config.chat.history_page_size);
            out.push(Effect::Discord(Command::History {
                request: self.request_sequence,
                channel: id,
                before: None,
                limit: self.config.chat.history_page_size,
            }));
        }
    }

    fn active_action(&self) -> Option<Action> {
        match self.focus {
            Focus::Servers => Some(Action::Server(self.server_cursor)),
            Focus::Channels => match self.selected_row()? {
                NavRow::NewDm => Some(Action::NewDm),
                NavRow::Room(id) => self.nav_action(id),
                NavRow::Participant(id) => Some(Action::Profile(id)),
            },
            Focus::Members => self.member_selected().map(Action::Profile),
            Focus::Chat if self.room().is_some_and(|r| r.kind.posts()) => {
                let posts = self.posts();
                posts
                    .get(self.post_index(&posts))
                    .map(|r| Action::Open(r.id))
            }
            Focus::Chat => Some(Action::Compose),
            Focus::Composer => Some(Action::Send),
        }
    }

    pub fn member_selected(&self) -> Option<UserId> {
        match self.server()?.roster.get(self.member_index)? {
            MemberRow::Person(id) => Some(*id),
            _ => None,
        }
    }

    fn scroll(&mut self, focus: Focus, n: i32, out: &mut Vec<Effect>) {
        match focus {
            Focus::Servers => {
                let next = step(self.server_index(), n, self.guilds.len() + 1);
                let selected = self.servers().nth(next).flatten();
                self.server_cursor = selected;
            }
            Focus::Channels => {
                let rows = self.nav_rows();
                let next = step(self.nav_index(&rows), n, rows.len());
                self.nav_cursor = rows.get(next).copied();
            }
            Focus::Members => {
                let Some(g) = self.server() else {
                    return;
                };
                let mut index = step(self.member_index, n, g.roster.len());
                while matches!(g.roster.get(index), Some(MemberRow::Group(..))) {
                    let next = step(index, n.signum(), g.roster.len());
                    if index == next {
                        return;
                    }
                    index = next;
                }
                self.member_index = index;
            }
            Focus::Composer | Focus::Chat => {
                if self.room().is_some_and(|r| r.kind.posts()) {
                    let posts = self.posts();
                    let next = step(self.post_index(&posts), n, posts.len());
                    self.selected_post = posts.get(next).map(|r| r.id);
                    return;
                }
                let Some(channel) = self.channel else {
                    return;
                };
                let Some(chat) = self.chats.get_mut(&channel) else {
                    return;
                };
                let last = chat.messages.last_key_value().map(|(id, _)| *id);
                // A page can be entirely deleted while its request is in
                // flight. Its cursor still allows paging further back.
                let Some(last) = last.or(chat.before) else {
                    return;
                };
                let from = chat.selected.unwrap_or(last);
                let chosen = if n < 0 {
                    chat.messages
                        .range(..from)
                        .rev()
                        .take(n.unsigned_abs() as usize)
                        .last()
                        .map_or(from, |(id, _)| *id)
                } else {
                    chat.messages
                        .range(from..)
                        .nth(n as usize)
                        .map_or(last, |(id, _)| *id)
                };
                chat.offset = 0;
                chat.selected = (chosen != last).then_some(chosen);
                if chosen == last {
                    chat.unread = 0;
                    chat.first_unread = None;
                }
                if n < 0
                    && self.rooms.get(&channel).is_some_and(Room::history)
                    && chat.loading.is_none()
                    && !chat.exhausted
                    && let Some(oldest) =
                        chat.before.or_else(|| chat.messages.keys().next().copied())
                    && (chosen <= oldest || chat.messages.range(oldest..chosen).take(6).count() < 6)
                {
                    self.request_sequence = self.request_sequence.wrapping_add(1);
                    chat.loading = Some(self.request_sequence);
                    out.push(Effect::Discord(Command::History {
                        request: self.request_sequence,
                        channel,
                        before: Some(oldest),
                        limit: self.config.chat.history_page_size,
                    }));
                }
            }
        }
    }
}
