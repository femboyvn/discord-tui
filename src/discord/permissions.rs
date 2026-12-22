//! Shared policy for menu visibility, confirmation and the last check before HTTP.
use crate::{
    app::{AppState, Moderation, ModerationKind as Kind, TIMEOUTS},
    models::*,
};
use chrono::Utc;
use std::cmp::Reverse;

impl Guild {
    pub fn permissions(&self, member: &Member) -> Permissions {
        if member.user.id == self.owner {
            return Permissions::all();
        }
        let bits = member
            .roles
            .iter()
            .copied()
            .chain([RoleId::new(self.id.get())])
            .filter_map(|id| self.roles.get(&id))
            .fold(Permissions::empty(), |p, r| p | r.permissions);
        if bits.administrator() {
            Permissions::all()
        } else {
            bits
        }
    }

    fn rank(&self, member: &Member) -> Option<(u16, Reverse<RoleId>)> {
        let mut highest = (0, Reverse(RoleId::new(self.id.get())));
        for id in &member.roles {
            let role = self.roles.get(id)?;
            highest = highest.max((role.position, Reverse(*id)));
        }
        Some(highest)
    }
}

pub fn can_delete(bot: UserId, author: UserId, room: &Room) -> bool {
    room.chat_access()
        && (!room.archived || !room.locked || room.permissions.manage_threads())
        && (author == bot || (room.guild.is_some() && room.permissions.manage_messages()))
}

pub fn can_moderate(
    bot: UserId,
    request: Moderation,
    guild: &Guild,
    room: Option<&Room>,
    destination: Option<&Room>,
) -> bool {
    let target = request.target;
    if target.guild != Some(guild.id) || target.user == bot || target.user == guild.owner {
        return false;
    }
    let (Some(me), Some(member)) = (guild.members.get(&bot), guild.members.get(&target.user))
    else {
        return false;
    };
    let (Some(mine), Some(theirs)) = (guild.rank(me), guild.rank(member)) else {
        return false;
    };
    if mine <= theirs && bot != guild.owner {
        return false;
    }
    let permissions = guild.permissions(me);
    match request.kind {
        Kind::Delete(_) => false,
        Kind::Ban => permissions.ban_members(),
        Kind::Kick => permissions.kick_members(),
        Kind::Timeout(_) | Kind::RemoveTimeout => {
            if !permissions.moderate_members()
                || guild.permissions(member).administrator()
                || member.user.bot
            {
                return false;
            }
            match request.kind {
                Kind::Timeout(seconds) => TIMEOUTS.iter().any(|&(duration, _)| duration == seconds),
                _ => member.timeout_until.is_some_and(|until| until > Utc::now()),
            }
        }
        action => {
            let (Some(source), Some(voice)) = (room, guild.voice.get(&target.user)) else {
                return false;
            };
            if !source.permissions.view_channel()
                || !source.kind.voice()
                || source.guild != target.guild
                || target.channel != Some(source.id)
                || voice.channel != source.id
            {
                return false;
            }
            let p = source.permissions;
            match action {
                Kind::Mute(on) => p.mute_members() && voice.server_mute != on,
                Kind::Deafen(on) => p.deafen_members() && voice.server_deaf != on,
                Kind::Disconnect => p.move_members(),
                Kind::Move(id) => {
                    p.move_members()
                        && id != source.id
                        && destination.is_some_and(|r| {
                            r.id == id
                                && r.guild == target.guild
                                && r.kind.voice()
                                && r.permissions.contains(
                                    Permissions::VIEW_CHANNEL
                                        | Permissions::CONNECT
                                        | Permissions::MOVE_MEMBERS,
                                )
                        })
                }
                _ => false,
            }
        }
    }
}

impl AppState {
    pub fn permitted(&self, request: Moderation) -> bool {
        let Some(me) = &self.me else {
            return false;
        };
        if !self.connected {
            return false;
        }
        let target = request.target;
        let room = target.channel.and_then(|id| self.rooms.get(&id));
        if let Kind::Delete(id) = request.kind {
            let Some(room) = room else {
                return false;
            };
            let msg = self.chats.get(&room.id).and_then(|c| c.messages.get(&id));
            return room.guild == target.guild
                && msg.is_some_and(|m| {
                    m.id == id && m.author.id == target.user && m.channel == room.id
                })
                && can_delete(me.id, target.user, room);
        }
        let dest = if let Kind::Move(id) = request.kind {
            self.rooms.get(&id)
        } else {
            None
        };
        target
            .guild
            .and_then(|id| self.guilds.get(&id))
            .is_some_and(|guild| can_moderate(me.id, request, guild, room, dest))
    }
}
