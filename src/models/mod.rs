use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use chrono::{DateTime, Utc};
pub use serenity::all::{ChannelId, GuildId, MessageId, Permissions, RoleId, UserId};

#[derive(Clone)]
pub struct User {
    pub id: UserId,
    pub name: String,
    pub handle: String,
    pub bot: bool,
}

impl User {
    pub fn unnamed(id: UserId) -> Self {
        Self {
            id,
            name: id.to_string(),
            handle: id.to_string(),
            bot: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    Online,
    Idle,
    Busy,
    #[default]
    Offline,
}

impl Presence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Idle => "Idle",
            Self::Busy => "Do not disturb",
            Self::Offline => "Offline",
        }
    }
}

#[derive(Clone)]
pub struct Member {
    pub user: User,
    pub roles: Vec<RoleId>,
    pub timeout_until: Option<DateTime<Utc>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Role {
    pub name: String,
    pub position: u16,
    pub hoist: bool,
    pub permissions: Permissions,
}

#[derive(Clone, Copy)]
pub struct Participant {
    pub channel: ChannelId,
    pub muted: bool,
    pub deaf: bool,
    pub server_mute: bool,
    pub server_deaf: bool,
    pub suppressed: bool,
}

pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub owner: UserId,
    pub roles: HashMap<RoleId, Role>,
    pub members: HashMap<UserId, Member>,
    pub presence: HashMap<UserId, Presence>,
    pub voice: HashMap<UserId, Participant>,
    pub count: u64,
    pub roster: Vec<MemberRow>,
}

#[derive(Clone)]
pub enum MemberRow {
    Group(String, usize),
    Person(UserId),
}

impl Guild {
    pub fn presence(&self, id: UserId) -> Presence {
        self.presence.get(&id).copied().unwrap_or_default()
    }

    /// Materialize the sorted list only on membership, role or presence changes.
    pub fn index_members(&mut self) {
        use std::cmp::Reverse;
        let mut groups = BTreeMap::new();
        for (id, member) in &self.members {
            let offline = self.presence(*id) == Presence::Offline;
            let role = if offline {
                None
            } else {
                member
                    .roles
                    .iter()
                    .filter_map(|id| {
                        self.roles
                            .get(id)
                            .filter(|role| role.hoist)
                            .map(|role| (role.position, Reverse(*id)))
                    })
                    .max()
            };
            groups
                .entry((offline, Reverse(role)))
                .or_insert_with(Vec::new)
                .push((member.user.name.to_lowercase(), *id));
        }
        self.roster.clear();
        for ((offline, Reverse(role)), mut people) in groups {
            let name = role
                .and_then(|(_, Reverse(id))| self.roles.get(&id))
                .map(|r| r.name.as_str())
                .unwrap_or(if offline { "Offline" } else { "Online" });
            people.sort_unstable();
            self.roster
                .push(MemberRow::Group(name.to_uppercase(), people.len()));
            self.roster
                .extend(people.into_iter().map(|(_, id)| MemberRow::Person(id)));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Category,
    Text,
    News,
    Forum,
    Media,
    Thread,
    Voice,
    Stage,
    Dm,
}

impl Kind {
    pub fn voice(self) -> bool {
        matches!(self, Self::Voice | Self::Stage)
    }

    pub fn posts(self) -> bool {
        matches!(self, Self::Forum | Self::Media)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Text => "#",
            Self::News => "!",
            Self::Voice => "♪",
            Self::Stage => "◉",
            Self::Thread => "↳",
            Self::Forum => "☷",
            Self::Media => "▧",
            Self::Dm => "@",
            Self::Category => "⌄",
        }
    }
}

#[derive(Clone)]
pub struct Room {
    pub id: ChannelId,
    pub guild: Option<GuildId>,
    pub name: String,
    pub topic: String,
    pub kind: Kind,
    pub position: u16,
    pub parent: Option<ChannelId>,
    pub permissions: Permissions,
    pub recipient: Option<UserId>,
    /// None for public rooms. For private threads the flag records membership
    /// separately from the broad access granted by Manage Threads.
    pub private_membership: Option<bool>,
    pub archived: bool,
    pub locked: bool,
    pub limit: u32,
}

impl Room {
    pub fn dm(id: ChannelId, user: &User) -> Self {
        Self {
            id,
            guild: None,
            name: user.name.clone(),
            topic: format!("@{}", user.handle),
            kind: Kind::Dm,
            position: 0,
            parent: None,
            permissions: Permissions::VIEW_CHANNEL
                | Permissions::SEND_MESSAGES
                | Permissions::READ_MESSAGE_HISTORY
                | Permissions::ADD_REACTIONS,
            recipient: Some(user.id),
            private_membership: None,
            archived: false,
            locked: false,
            limit: 0,
        }
    }

    pub fn inherit(&mut self, parent: &Room) -> bool {
        if self.kind != Kind::Thread
            || self.parent != Some(parent.id)
            || self.guild != parent.guild
            || !matches!(
                parent.kind,
                Kind::Text | Kind::News | Kind::Forum | Kind::Media
            )
            || !parent.permissions.view_channel()
            || (self.private_membership == Some(false) && !parent.permissions.manage_threads())
        {
            return false;
        }
        self.permissions = parent.permissions;
        true
    }

    pub fn chat_access(&self) -> bool {
        self.permissions.view_channel()
            && (!self.kind.voice() || self.permissions.connect())
            && !matches!(self.kind, Kind::Category | Kind::Media | Kind::Forum)
    }

    pub fn history(&self) -> bool {
        self.chat_access() && self.permissions.read_message_history()
    }

    pub fn writable(&self) -> bool {
        self.chat_access()
            && if self.kind == Kind::Thread {
                self.permissions.send_messages_in_threads()
                    && (!self.locked || self.permissions.manage_threads())
            } else {
                self.permissions.send_messages()
            }
    }

    pub fn editable(&self) -> bool {
        self.writable() && !self.archived
    }

    pub fn can_reply(&self) -> bool {
        self.writable() && self.history()
    }

    pub fn can_react(&self, existing: bool) -> bool {
        self.history() && !self.archived && (existing || self.permissions.add_reactions())
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.kind.icon(), self.name)
    }
}

#[derive(Clone)]
pub struct Reaction {
    pub emoji: String,
    pub count: u64,
    pub mine: bool,
}

#[derive(Clone)]
pub struct Message {
    pub id: MessageId,
    pub channel: ChannelId,
    pub author: User,
    pub time: DateTime<Utc>,
    pub body: String,
    pub edited: bool,
    pub reply: Option<String>,
    pub attachments: Vec<(String, String)>,
    pub reactions: Vec<Reaction>,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub cursor: usize,
    pub reply: Option<MessageId>,
    pub edit: Option<MessageId>,
}

#[derive(Default)]
pub struct Timeline {
    pub messages: BTreeMap<MessageId, Message>,
    pub deleted: HashSet<MessageId>,
    pub loaded: bool,
    pub loading: Option<u64>,
    /// Pagination follows the REST cursor, even across a gap in the cache.
    pub(crate) before: Option<MessageId>,
    pub(crate) visited: bool,
    // The last page as it stood before a refresh. Gateway updates remove
    // their IDs so a delayed REST response cannot overwrite them.
    refreshing: Option<HashSet<MessageId>>,
    pub exhausted: bool,
    pub unread: u32,
    pub first_unread: Option<MessageId>,
    pub selected: Option<MessageId>,
    pub offset: u16,
    pub draft: Draft,
    pub sending: Option<(u64, Draft)>,
    pub suspended: Option<Draft>,
    pub last_typing: Option<Instant>,
    pub typing: HashMap<UserId, (String, Instant)>,
}

impl Timeline {
    pub(crate) fn incoming(&mut self, msg: Message, unread: bool, limit: u8) {
        let id = msg.id;
        if self.deleted.contains(&id) || self.messages.contains_key(&id) {
            return;
        }
        // A busy server should not retain every message body in channels
        // never opened. Keep enough for the initial view, plus unread counts.
        if !self.visited && !self.loaded && self.messages.len() >= usize::from(limit) {
            if self
                .messages
                .first_key_value()
                .is_some_and(|(&first, _)| id < first)
            {
                return;
            }
            self.messages.pop_first();
        }
        self.typing.remove(&msg.author.id);
        if unread {
            if self.unread == 0 {
                self.first_unread = Some(id);
            }
            self.unread = self.unread.saturating_add(1);
        }
        self.messages.insert(id, msg);
    }

    pub(crate) fn begin_recent(&mut self, request: u64, limit: u8) {
        self.loading = Some(request);
        self.refreshing = Some(
            self.messages
                .keys()
                .rev()
                .take(usize::from(limit))
                .copied()
                .collect(),
        );
    }

    pub(crate) fn live_message(&mut self, id: MessageId) -> Option<&mut Message> {
        if let Some(pending) = &mut self.refreshing {
            pending.remove(&id);
        }
        self.messages.get_mut(&id)
    }

    pub(crate) fn finish_page(&mut self, channel: ChannelId, page: Vec<Message>, more: bool) {
        let mut refresh = self.refreshing.take();
        let mut oldest = None;
        for msg in page {
            if msg.channel != channel {
                continue;
            }
            oldest = Some(oldest.map_or(msg.id, |id: MessageId| id.min(msg.id)));
            if self.deleted.contains(&msg.id) {
                continue;
            }
            if refresh
                .as_mut()
                .is_some_and(|pending| pending.remove(&msg.id))
            {
                self.messages.insert(msg.id, msg);
            } else {
                self.messages.entry(msg.id).or_insert(msg);
            }
        }
        if let Some(pending) = refresh {
            // A message absent from the returned range was deleted while
            // offline. Older pages have no authority over the latest page.
            for id in pending {
                if !more || oldest.is_some_and(|first| id >= first) {
                    self.remove_message(id);
                }
            }
        }
        self.loaded = true;
        self.loading = None;
        self.before = oldest;
        self.exhausted = !more || oldest.is_none();
    }

    pub(crate) fn fail_page(&mut self) {
        self.loading = None;
        self.refreshing = None;
    }

    pub(crate) fn remove_message(&mut self, id: MessageId) {
        self.deleted.insert(id);
        let removed = self.messages.remove(&id);
        if self.selected == Some(id) {
            self.selected = self.messages.range(..id).next_back().map(|(k, _)| *k);
            self.offset = 0;
        }
        if self.draft.edit == Some(id) {
            self.draft = self.suspended.take().unwrap_or_default();
        }
        for draft in std::iter::once(&mut self.draft).chain(&mut self.suspended) {
            if draft.reply == Some(id) {
                draft.reply = None;
            }
        }
        if removed.is_some() && self.first_unread.is_some_and(|first| id >= first) {
            self.unread = self.unread.saturating_sub(1);
            if self.first_unread == Some(id) {
                self.first_unread = self.messages.range(id..).next().map(|(k, _)| *k);
            }
        }
    }

    /// Never keep received history or an edit of a received message after
    /// access loss. A suspended local draft is still owned by the operator.
    pub(crate) fn clear_history(&mut self) {
        let mut draft = self
            .suspended
            .take()
            .unwrap_or_else(|| std::mem::take(&mut self.draft));
        draft.reply = None;
        *self = Timeline {
            draft,
            visited: self.visited,
            ..Timeline::default()
        };
    }

    pub fn current(&self) -> Option<&Message> {
        self.selected
            .and_then(|id| self.messages.get(&id))
            .or_else(|| self.messages.last_key_value().map(|(_, msg)| msg))
    }
}
