use super::Moderation;
use crate::models::*;

pub enum Command {
    History {
        request: u64,
        channel: ChannelId,
        before: Option<MessageId>,
        limit: u8,
    },
    Send {
        request: u64,
        channel: ChannelId,
        draft: Draft,
        allow_mass_mentions: bool,
    },
    React {
        channel: ChannelId,
        message: MessageId,
        emoji: String,
        remove: bool,
    },
    OpenDm(UserId),
    ResolveDm(crate::storage::DmIds),
    Typing(ChannelId),
    Archives {
        request: u64,
        parent: ChannelId,
    },
    Moderate(Moderation),
}

pub enum Effect {
    Discord(Command),
    Copy(UserId),
    Storage(crate::storage::StorageCommand),
    Voice(crate::voice::VoiceCommand),
}

pub enum AppEvent {
    Voice(crate::voice::VoiceEvent),
    Authenticated(User),
    Connected(bool),
    GuildList {
        shard: u32,
        total: u32,
        guilds: std::collections::HashSet<GuildId>,
    },
    GuildLoaded(Box<Guild>, Vec<Room>),
    Catalog(Box<Guild>, Vec<Room>),
    GuildUnavailable(GuildId),
    GuildRemoved(GuildId),
    RoomRemoved(ChannelId),
    ThreadChanged(Room),
    ThreadMembership(GuildId, ChannelId, bool),
    Threads(GuildId, Option<Vec<ChannelId>>, Vec<Room>),
    Members {
        guild: GuildId,
        members: Vec<Member>,
        presence: Vec<(UserId, Presence)>,
        joined: bool,
    },
    MemberLeft(GuildId, UserId),
    Presence(GuildId, UserId, Presence),
    Participant(GuildId, UserId, Option<Participant>),
    Discovered(Room),
    Remembered(UserId, Vec<crate::storage::DmIds>),
    VerifiedDm(Room),
    Fatal(&'static str),
    Incoming(Message),
    Updated(Message),
    MessagePatch {
        channel: ChannelId,
        id: MessageId,
        body: Option<String>,
        attachments: Option<Vec<(String, String)>>,
        reactions: Option<Vec<Reaction>>,
    },
    Reaction {
        channel: ChannelId,
        message: MessageId,
        emoji: Option<String>,
        add: Option<bool>,
        mine: bool,
    },
    Deleted(ChannelId, MessageId),
    HistoryLoaded {
        request: u64,
        channel: ChannelId,
        messages: Vec<Message>,
        more: bool,
    },
    HistoryFailed(u64, ChannelId),
    Sent(u64, Message),
    SendFailed(u64, ChannelId),
    OpenDm(Room),
    Archived {
        request: u64,
        parent: ChannelId,
        rooms: Vec<Room>,
    },
    ArchiveFailed(u64, ChannelId),
    Typing(ChannelId, User),
    Moderated(Moderation),
    Notice(&'static str),
}
