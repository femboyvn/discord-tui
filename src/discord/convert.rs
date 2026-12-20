//! Reduce Discord payloads to the subset the UI uses. Never serialize a snapshot.
use crate::models::*;
use serenity::all as api;
use std::collections::{HashMap, HashSet};

pub fn user(u: &api::User) -> User {
    User {
        id: u.id,
        name: u.global_name.as_ref().unwrap_or(&u.name).clone(),
        handle: u.name.clone(),
        bot: u.bot,
    }
}

pub fn member(m: &api::Member) -> Member {
    let mut u = user(&m.user);
    if let Some(nick) = &m.nick {
        u.name.clone_from(nick);
    }
    Member {
        user: u,
        roles: m.roles.clone(),
        timeout_until: m.communication_disabled_until.map(|ts| *ts),
    }
}

pub fn presence(status: api::OnlineStatus) -> Presence {
    match status {
        api::OnlineStatus::Online => Presence::Online,
        api::OnlineStatus::Idle => Presence::Idle,
        api::OnlineStatus::DoNotDisturb => Presence::Busy,
        _ => Presence::Offline,
    }
}

pub fn participant(v: &api::VoiceState) -> Option<Participant> {
    Some(Participant {
        channel: v.channel_id?,
        muted: v.mute || v.self_mute,
        deaf: v.deaf || v.self_deaf,
        server_mute: v.mute,
        server_deaf: v.deaf,
        suppressed: v.suppress,
    })
}

pub fn room(c: &api::GuildChannel, permissions: Permissions) -> Option<Room> {
    use api::ChannelType as C;
    let kind = match c.kind {
        C::Text => Kind::Text,
        C::Category => Kind::Category,
        C::Voice => Kind::Voice,
        C::Stage => Kind::Stage,
        C::News => Kind::News,
        C::Forum => Kind::Forum,
        C::Unknown(16) => Kind::Media, // Discord GUILD_MEDIA in Serenity 0.12
        C::NewsThread | C::PublicThread | C::PrivateThread => Kind::Thread,
        _ => return None,
    };
    if !permissions.view_channel() {
        return None;
    }
    Some(Room {
        id: c.id,
        guild: Some(c.guild_id),
        name: c.name.clone(),
        position: c.position,
        kind,
        permissions,
        parent: c.parent_id,
        recipient: None,
        topic: c.topic.clone().unwrap_or_default(),
        private_membership: (c.kind == C::PrivateThread)
            .then_some(c.member.is_some() || !permissions.manage_threads()),
        archived: c.thread_metadata.as_ref().is_some_and(|m| m.archived),
        locked: c.thread_metadata.as_ref().is_some_and(|m| m.locked),
        limit: c.user_limit.unwrap_or(0),
    })
}

/// Use only threads delivered to this bot by Discord. Their parent carries
/// the overwrites. Missing parent or bot membership means no access.
pub fn visible_room(g: &api::Guild, bot: UserId, c: &api::GuildChannel) -> Option<Room> {
    if g.id != c.guild_id {
        return None;
    }
    let me = g.members.get(&bot)?;
    let permissions_channel = if thread(c.kind) {
        g.channels.get(&c.parent_id?)?
    } else {
        c
    };
    room(c, g.user_permissions_in(permissions_channel, me))
}

pub fn base(id: GuildId, name: &str, owner: UserId, roles: &HashMap<RoleId, api::Role>) -> Guild {
    Guild {
        id,
        name: name.into(),
        owner,
        roles: roles
            .iter()
            .map(|(&id, r)| {
                (
                    id,
                    Role {
                        name: r.name.clone(),
                        position: r.position,
                        hoist: r.hoist,
                        permissions: r.permissions,
                    },
                )
            })
            .collect(),
        count: 0,
        members: HashMap::new(),
        voice: HashMap::new(),
        presence: HashMap::new(),
        roster: vec![],
    }
}

pub fn catalog(g: &api::Guild, bot: UserId) -> (Guild, Vec<Room>) {
    let mut guild = base(g.id, &g.name, g.owner_id, &g.roles);
    if let Some(me) = g.members.get(&bot) {
        guild.members.insert(bot, member(me));
    }
    guild.count = g.member_count;
    let rooms = g
        .channels
        .values()
        .filter_map(|c| visible_room(g, bot, c))
        .collect();
    (guild, rooms)
}

/// Nested threads can omit the enclosing guild ID. Serenity substitutes
/// GuildId::default() in that case. Accept it only within a scoped list and
/// derive access from a visible parent. Standalone lookups stay strict.
pub fn thread_list(
    parents: &[Room],
    bot: UserId,
    threads: &[api::GuildChannel],
    members: &[api::ThreadMember],
) -> Vec<Room> {
    let parents: HashMap<_, _> = parents.iter().map(|r| (r.id, r)).collect();
    let joined: HashSet<_> = members
        .iter()
        .filter(|m| m.user_id == bot)
        .map(|m| m.id)
        .collect();
    threads
        .iter()
        .filter_map(|c| {
            let parent = parents.get(&c.parent_id?)?;
            let guild = parent.guild?;
            if c.guild_id != GuildId::default() && c.guild_id != guild {
                return None;
            }
            let mut thread = room(c, parent.permissions)?;
            thread.guild = Some(guild);
            if thread.private_membership.is_some() && joined.contains(&c.id) {
                thread.private_membership = Some(true);
            }
            thread.inherit(parent).then_some(thread)
        })
        .collect()
}

pub fn snapshot(g: &api::Guild, bot: UserId) -> (Guild, Vec<Room>) {
    let (mut guild, mut rooms) = catalog(g, bot);
    // GuildCreate supplies an initial active-thread set. Serenity does not
    // update this set for ThreadListSync, so subsequent catalogs only carry
    // parent channels. Thread events own the incremental thread set.
    let active = thread_list(&rooms, bot, &g.threads, &[]);
    rooms.extend(active);
    guild.members = g.members.iter().map(|(&id, m)| (id, member(m))).collect();
    guild.presence = g
        .presences
        .iter()
        .map(|(&id, p)| (id, presence(p.status)))
        .collect();
    guild.voice = g
        .voice_states
        .iter()
        .filter_map(|(&id, v)| Some((id, participant(v)?)))
        .collect();
    guild.index_members();
    (guild, rooms)
}

pub fn message(m: &api::Message) -> Message {
    let mut author = user(&m.author);
    if let Some(nick) = m.member.as_ref().and_then(|m| m.nick.as_ref()) {
        author.name.clone_from(nick);
    }
    Message {
        id: m.id,
        channel: m.channel_id,
        author,
        body: m.content.clone(),
        time: *m.timestamp,
        edited: m.edited_timestamp.is_some(),
        reply: m
            .referenced_message
            .as_ref()
            .map(|r| format!("{}    {}", r.author.name, r.content)),
        attachments: m
            .attachments
            .iter()
            .map(|a| (a.filename.clone(), a.url.clone()))
            .collect(),
        reactions: m.reactions.iter().map(reaction).collect(),
    }
}

pub fn thread(kind: api::ChannelType) -> bool {
    matches!(
        kind,
        api::ChannelType::NewsThread
            | api::ChannelType::PublicThread
            | api::ChannelType::PrivateThread
    )
}
pub fn reaction(r: &api::MessageReaction) -> Reaction {
    Reaction {
        emoji: r.reaction_type.to_string(),
        count: r.count,
        mine: r.me,
    }
}
