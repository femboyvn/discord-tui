use super::Focus;
use crate::models::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Key,
    Mouse,
}

#[derive(Clone)]
pub enum Edit {
    Insert(String),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
}

#[derive(Clone)]
pub enum Action {
    Quit,
    Focused(bool),
    Hold(Hold, bool),
    ChangeFocus(bool),
    Focus(Focus),
    Step(i32),
    Horizontal(i32),
    Page(i32),
    ScrollLines(u16),
    Scroll(Focus, i32),
    Activate,
    Escape,
    ToggleChannels,
    ToggleMembers,
    Switch,
    Search,
    Help,
    Settings,
    TogglePreference(Preference),
    SavePreferences,
    Compose,
    Input(Edit),
    Send,
    Reply(MessageId),
    EditOwn(MessageId),
    React(MessageId),
    Delete,
    Context,
    Latest,
    Server(Option<GuildId>),
    Open(ChannelId),
    Category(ChannelId),
    Member(UserId, bool),
    Message(MessageId, bool),
    Profile(UserId),
    Dm(UserId),
    NewDm,
    Forget,
    Archives(ChannelId),
    Copy(UserId),
    Ask(Moderation),
    Timeout(Target),
    Move(Target),
    Confirm(bool),
    Choose(usize),
    Jump(MessageId),
    Reaction(MessageId, String),
    Voice(VoiceAction),
    Adjust(usize, u8),
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Preference {
    Channels,
    Members,
    Clock,
    Timestamps,
    GroupMessages,
}

#[derive(Clone, Copy)]
pub enum VoiceAction {
    Settings,
    Mute,
    Deafen,
    Disconnect,
    Join(ChannelId),
    Volume(UserId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    pub guild: Option<GuildId>,
    pub user: UserId,
    pub channel: Option<ChannelId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModerationKind {
    Delete(MessageId),
    Timeout(u32),
    RemoveTimeout,
    Kick,
    Ban,
    Mute(bool),
    Deafen(bool),
    Move(ChannelId),
    Disconnect,
}

impl ModerationKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Delete(_) => "Delete Message",
            Self::Timeout(_) => "Timeout Member",
            Self::RemoveTimeout => "Remove Timeout",
            Self::Kick => "Kick Member",
            Self::Ban => "Ban Member",
            Self::Mute(true) => "Server Mute",
            Self::Mute(false) => "Server Unmute",
            Self::Deafen(true) => "Server Deafen",
            Self::Deafen(false) => "Server Undeafen",
            Self::Move(_) => "Move Participant",
            Self::Disconnect => "Disconnect Participant",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Moderation {
    pub target: Target,
    pub kind: ModerationKind,
}

pub const TIMEOUTS: [(u32, &str); 6] = [
    (60, "1 minute"),
    (300, "5 minutes"),
    (600, "10 minutes"),
    (3600, "1 hour"),
    (86400, "1 day"),
    (604800, "1 week"),
];
