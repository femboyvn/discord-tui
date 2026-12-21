use super::Dialog;
use crate::{config::Config, models::*};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Focus {
    Servers,
    Channels,
    #[default]
    Chat,
    Composer,
    Members,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavRow {
    NewDm,
    Room(ChannelId),
    Participant(UserId),
}

#[derive(Default)]
pub struct Call {
    pub guild: Option<GuildId>,
    pub session: u64,
    pub mode: crate::config::InputMode,
    pub microphone: bool,
    pub held: Option<super::Hold>,
    pub gate: crate::voice::Gate,
    pub channel: Option<ChannelId>,
    pub connected: bool,
    pub unmuted: bool,
    pub deaf: bool,
    pub transmitting: bool,
    pub volumes: HashMap<UserId, u8>,
    pub speaking: HashSet<UserId>,
    pub latency: Option<u32>,
    pub level: u8,
}

pub struct AppState {
    pub config: Config,
    pub demo: bool,
    // Kept outside the timeline so deleting and recreating a channel never
    // reuses the identity of an outstanding history or send request.
    pub(super) request_sequence: u64,
    pub(super) test_sequence: u64,
    pub active_test: Option<u64>,
    pub voice_disabled: bool,
    pub connected: bool,
    pub me: Option<User>,
    pub guilds: BTreeMap<GuildId, Guild>,
    pub(super) unavailable: HashSet<GuildId>,
    pub rooms: BTreeMap<ChannelId, Room>,
    pub guild: Option<GuildId>,
    pub(super) opening_dm: Option<UserId>,
    pub(super) archive_request: Option<(ChannelId, u64)>,
    pub(super) initial: Option<(GuildId, Option<ChannelId>)>,
    pub channel: Option<ChannelId>,
    pub chats: HashMap<ChannelId, Timeline>,
    pub focus: Focus,
    // The lists can be reordered between a key press and activation.
    // Resolve positions against the current rows only when needed.
    pub server_cursor: Option<GuildId>,
    pub nav_cursor: Option<NavRow>,
    pub selected_post: Option<ChannelId>,
    pub member_index: usize,
    pub collapsed: HashSet<ChannelId>,
    pub(super) forgotten: HashSet<ChannelId>,
    pub call: Call,
    pub capabilities: crate::voice::Capabilities,
    pub focused: bool,
    pub status: String,
    pub dialog: Option<Dialog>,
    pub quit: bool,
    pub compact: bool,
    pub last_channels: HashMap<Option<GuildId>, ChannelId>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            demo: false,
            request_sequence: 0,
            test_sequence: 0,
            active_test: None,
            voice_disabled: false,
            connected: false,
            me: None,
            guilds: BTreeMap::new(),
            unavailable: HashSet::new(),
            rooms: BTreeMap::new(),
            guild: None,
            opening_dm: None,
            archive_request: None,
            initial: None,
            channel: None,
            chats: HashMap::new(),
            focus: Focus::Chat,
            server_cursor: None,
            nav_cursor: None,
            selected_post: None,
            member_index: 0,
            collapsed: HashSet::new(),
            forgotten: HashSet::new(),
            call: Call::default(),
            capabilities: crate::voice::Capabilities::default(),
            focused: true,
            status: String::new(),
            dialog: None,
            quit: false,
            compact: false,
            last_channels: HashMap::new(),
        }
    }

    pub fn server(&self) -> Option<&Guild> {
        self.guild.and_then(|id| self.guilds.get(&id))
    }

    pub fn room(&self) -> Option<&Room> {
        self.channel.and_then(|id| self.rooms.get(&id))
    }

    pub fn chat(&self) -> Option<&Timeline> {
        self.channel.and_then(|id| self.chats.get(&id))
    }

    pub fn voice_enabled(&self) -> bool {
        self.config.voice.enabled && !self.voice_disabled
    }

    pub fn posts(&self) -> Vec<&Room> {
        let Some(parent) = self.room().filter(|r| r.kind.posts()) else {
            return vec![];
        };
        let mut posts: Vec<_> = self
            .rooms
            .values()
            .filter(|r| {
                r.kind == Kind::Thread
                    && r.parent == Some(parent.id)
                    && r.guild == parent.guild
                    && r.chat_access()
            })
            .collect();
        posts.sort_unstable_by_key(|r| (r.archived, std::cmp::Reverse(r.id)));
        posts
    }

    pub fn post_index(&self, posts: &[&Room]) -> usize {
        posts
            .iter()
            .position(|r| Some(r.id) == self.selected_post)
            .unwrap_or(0)
    }

    pub fn name(&self, id: UserId) -> String {
        self.server()
            .and_then(|g| g.members.get(&id))
            .map(|m| &m.user)
            .or_else(|| self.me.as_ref().filter(|m| m.id == id))
            .map(|u| u.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    pub fn servers(&self) -> impl Iterator<Item = Option<GuildId>> + '_ {
        std::iter::once(None).chain(self.guilds.keys().copied().map(Some))
    }

    pub fn server_index(&self) -> usize {
        self.servers()
            .position(|id| id == self.server_cursor)
            .unwrap_or(0)
    }

    pub fn nav_index(&self, rows: &[NavRow]) -> usize {
        rows.iter()
            .position(|row| Some(*row) == self.nav_cursor)
            .unwrap_or(0)
    }

    pub(super) fn selected_row(&self) -> Option<NavRow> {
        let rows = self.nav_rows();
        let row = *rows.get(self.nav_index(&rows))?;
        // If a participant or channel disappeared, require navigation before
        // activating a different row in their place.
        self.nav_cursor
            .is_none_or(|cursor| cursor == row)
            .then_some(row)
    }

    pub fn nav_rows(&self) -> Vec<NavRow> {
        let mut rows = vec![];
        let mut children = HashMap::<Option<ChannelId>, Vec<&Room>>::new();
        for room in self.rooms.values().filter(|r| r.guild == self.guild) {
            let parent = room.parent.filter(|p| self.rooms.contains_key(p));
            children.entry(parent).or_default().push(room);
        }
        if self.guild.is_none() {
            rows.push(NavRow::NewDm);
        }
        let mut participants = HashMap::<ChannelId, Vec<UserId>>::new();
        if let Some(guild) = self.server() {
            for (&user, voice) in &guild.voice {
                participants.entry(voice.channel).or_default().push(user);
            }
        }
        for rooms in children.values_mut() {
            if self.guild.is_none() {
                // Discord message IDs order by creation time. Keep this
                // ordering in memory, the DM index contains only ID pairs.
                rooms.sort_by_cached_key(|r| {
                    std::cmp::Reverse(
                        self.chats
                            .get(&r.id)
                            .and_then(|chat| chat.messages.keys().next_back().copied()),
                    )
                });
                continue;
            }
            rooms.sort_by_key(|r| {
                (
                    r.kind == Kind::Category,
                    r.kind.voice(),
                    r.archived,
                    r.position,
                    r.id,
                )
            });
        }
        let mut stack: Vec<_> = children
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .rev()
            .collect();
        while let Some(room) = stack.pop() {
            rows.push(NavRow::Room(room.id));
            if room.kind.voice()
                && let Some(mut people) = participants.remove(&room.id)
            {
                people.sort_unstable();
                rows.extend(people.into_iter().map(NavRow::Participant));
            }
            if !self.collapsed.contains(&room.id) {
                stack.extend(
                    children
                        .remove(&Some(room.id))
                        .unwrap_or_default()
                        .into_iter()
                        .rev(),
                );
            }
        }
        rows
    }
}
