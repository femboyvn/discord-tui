//! Entirely synthetic. No environment credentials, files, devices or HTTP.
mod service;
mod voice;
use crate::{
    app::{AppState, NavRow},
    config::Config,
    models::*,
};
use chrono::{TimeZone, Utc};
pub use service::respond;
use std::collections::HashMap;
pub use voice::{activity, voice};

pub const GENERAL: ChannelId = ChannelId::new(101);
pub const VOICE: ChannelId = ChannelId::new(108);
pub const BOT: UserId = UserId::new(10);

pub fn demo() -> AppState {
    let mut app = AppState::new(Config::default());
    app.demo = true;
    app.connected = true;
    for (id, title) in [
        (1, "Northstar Lab"),
        (2, "Design Club"),
        (3, "Rust Lounge"),
        (4, "Orbit HQ"),
    ] {
        let gid = GuildId::new(id);
        let mut g = Guild {
            id: gid,
            name: title.into(),
            owner: UserId::new(1),
            roles: HashMap::new(),
            members: HashMap::new(),
            presence: HashMap::new(),
            voice: HashMap::new(),
            count: 0,
            roster: vec![],
        };
        for (n, name, position, permissions) in [
            (11, "Admin", 10, Permissions::ADMINISTRATOR),
            (12, "Moderators", 4, Permissions::MANAGE_MESSAGES),
            (13, "Apps", 6, Permissions::all()),
            (14, "Design", 1, Permissions::empty()),
        ] {
            g.roles.insert(
                RoleId::new(n),
                Role {
                    name: name.into(),
                    position,
                    hoist: n != 14,
                    permissions,
                },
            );
        }
        let names = [
            "Avery Chen",
            "Luca",
            "Noor",
            "Mika",
            "Ellis",
            "June",
            "Ravi",
            "Sasha",
            "Aria",
            "Orbit",
            "Ira",
            "Theo",
            "Sam",
            "Owen",
            "Nina",
            "Jess",
            "Ren",
            "Caleb",
        ];
        for (i, name) in names.iter().enumerate() {
            let uid = UserId::new(i as u64 + 1);
            let role = match uid.get() {
                1 => 11,
                2 => 12,
                10 => 13,
                _ => 14,
            };
            let user = User {
                id: uid,
                name: name.to_string(),
                handle: name.to_lowercase().replace(' ', "."),
                bot: uid == BOT,
            };
            g.members.insert(
                uid,
                Member {
                    user,
                    roles: vec![RoleId::new(role)],
                    timeout_until: None,
                },
            );
            g.presence.insert(
                uid,
                match uid.get() {
                    2 | 5 => Presence::Idle,
                    7 => Presence::Busy,
                    11.. => Presence::Offline,
                    _ => Presence::Online,
                },
            );
        }
        g.count = g.members.len() as u64;
        g.index_members();
        let cid = |n| ChannelId::new(id * 100 + n);
        for (n, name, kind, parent) in [
            (20, "Information", Kind::Category, 0),
            (21, "announcements", Kind::News, 20),
            (22, "rules", Kind::Text, 20),
            (30, "Text channels", Kind::Category, 0),
            (1, "general", Kind::Text, 30),
            (2, "development", Kind::Text, 30),
            (3, "release notes", Kind::Thread, 2),
            (4, "showcase", Kind::Forum, 30),
            (5, "New website", Kind::Thread, 4),
            (6, "gallery", Kind::Media, 30),
            (7, "Field trip", Kind::Thread, 6),
            (10, "random", Kind::Text, 30),
            (40, "Voice channels", Kind::Category, 0),
            (8, "Lounge", Kind::Voice, 40),
            (9, "Town Hall", Kind::Stage, 40),
        ] {
            let room = Room {
                id: cid(n),
                guild: Some(gid),
                name: name.into(),
                kind,
                position: n as u16,
                parent: (parent != 0).then(|| cid(parent)),
                topic: match n {
                    1 => "Team updates and conversation",
                    2 => "Building the next release",
                    _ => "",
                }
                .into(),
                permissions: if n == 22 {
                    Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY
                } else {
                    Permissions::all()
                },
                recipient: None,
                private_membership: None,
                archived: false,
                locked: false,
                limit: if n == 8 { 10 } else { 0 },
            };
            app.rooms.insert(room.id, room);
            if kind != Kind::Category && !kind.posts() {
                let chat = app.chats.entry(cid(n)).or_default();
                chat.loaded = true;
                chat.exhausted = true;
                let msg = message(
                    cid(n),
                    1,
                    g.members[&UserId::new(1)].user.clone(),
                    format!("Welcome to {name}!"),
                );
                chat.messages.insert(msg.id, msg);
            }
        }
        for n in [3, 4] {
            g.voice.insert(
                UserId::new(n),
                Participant {
                    channel: cid(8),
                    muted: n == 4,
                    deaf: false,
                    server_mute: false,
                    server_deaf: false,
                    suppressed: false,
                },
            );
        }
        let general = app.chats.get_mut(&cid(1)).unwrap();
        general.messages.clear();
        for (index, (author, body)) in [
            (
                1,
                "Morning! Are we ready for the **community demo** on Friday?",
            ),
            (
                3,
                "The new welcome screen is in. I left a preview in <#104>.",
            ),
            (4, "I can walk everyone through the changes."),
            (2, "Let's meet in Lounge for a quick sound check first."),
            (10, "The room is booked for **15:00 UTC**. See you there!"),
            (3, "Thanks, <@10>! I'll bring the slides."),
        ]
        .iter()
        .enumerate()
        {
            let mut msg = message(
                cid(1),
                (index + 1) as u64,
                g.members[&UserId::new(*author)].user.clone(),
                body.to_string(),
            );
            if index == 1 {
                msg.reactions.push(Reaction {
                    emoji: "✨".into(),
                    count: 3,
                    mine: false,
                });
            }
            if index == 4 {
                msg.reply =
                    Some("Luca   Let's meet in Lounge for a quick sound check first.".into());
            }
            general.messages.insert(msg.id, msg);
        }
        if id == 1 {
            app.me = Some(g.members[&BOT].user.clone());
            for n in [1, 3, 4, 5] {
                let user = &g.members[&UserId::new(n)].user;
                let dm = Room::dm(ChannelId::new(n + 900), user);
                let msg = message(
                    dm.id,
                    1,
                    user.clone(),
                    "Can you help with Friday's event?".into(),
                );
                let chat = app.chats.entry(dm.id).or_default();
                chat.loaded = true;
                chat.exhausted = true;
                chat.messages.insert(msg.id, msg);
                app.rooms.insert(dm.id, dm);
            }
        }
        app.chats.get_mut(&cid(2)).unwrap().unread = if id <= 2 { 1 } else { 0 };
        app.guilds.insert(gid, g);
    }
    app.guild = Some(GuildId::new(1));
    app.channel = Some(GENERAL);
    app.nav_index = app
        .nav_rows()
        .iter()
        .position(|r| *r == NavRow::Room(GENERAL))
        .unwrap();
    app.server_index = 1;
    app.member_index = 1;
    app
}

pub fn message(channel: ChannelId, id: u64, author: User, body: String) -> Message {
    Message {
        id: MessageId::new(id),
        channel,
        author,
        body,
        time: Utc
            .with_ymd_and_hms(2026, 12, 19, 10, 20 + (id % 40) as u32, 0)
            .unwrap(),
        edited: false,
        reply: None,
        attachments: vec![],
        reactions: vec![],
    }
}
