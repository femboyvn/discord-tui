use super::{
    convert, permissions,
    requests::{Rejected, Response, Rest},
};
use crate::app::{Moderation, ModerationKind as Kind};
use serenity::all::EditMember;

pub(super) async fn submit(rest: &Rest, request: Moderation) -> Response<()> {
    let t = request.target;
    let http = &rest.http;
    if let Kind::Delete(id) = request.kind {
        let channel = t.channel.ok_or(Rejected)?;
        let room = rest.room(channel).await?;
        let msg = http.get_message(channel, id).await?;
        if msg.channel_id != room.id
            || room.guild != t.guild
            || msg.author.id != t.user
            || !permissions::can_delete(rest.bot, t.user, &room)
        {
            return Err(Rejected);
        }
        channel.delete_message(http, id).await?;
        return Ok(());
    }
    let id = t.guild.ok_or(Rejected)?;
    // Fetch both current role assignments and the role definitions again after
    // confirmation. Do not rely on the state used to render a menu.
    let (g, me, member) = tokio::try_join!(
        http.get_guild(id),
        http.get_member(id, rest.bot),
        http.get_member(id, t.user)
    )?;
    if g.id != id || me.user.id != rest.bot || member.user.id != t.user {
        return Err(Rejected);
    }
    let mut guild = convert::base(id, &g.name, g.owner_id, &g.roles);
    guild.members.insert(rest.bot, convert::member(&me));
    guild.members.insert(t.user, convert::member(&member));
    let mut source = None;
    let mut dest = None;
    if let Some(channel) = t.channel {
        let v = http.get_user_voice_state(id, t.user).await?;
        if v.user_id != t.user || v.channel_id != Some(channel) {
            return Err(Rejected);
        }
        guild
            .voice
            .insert(t.user, convert::participant(&v).ok_or(Rejected)?);
        let fetch = async |cid| {
            let serenity::all::Channel::Guild(c) = http.get_channel(cid).await? else {
                return Err(Rejected);
            };
            if c.guild_id != id {
                return Err(Rejected);
            }
            convert::room(&c, g.user_permissions_in(&c, &me)).ok_or(Rejected)
        };
        source = Some(fetch(channel).await?);
        if let Kind::Move(to) = request.kind {
            dest = Some(fetch(to).await?);
        }
    }
    if !permissions::can_moderate(rest.bot, request, &guild, source.as_ref(), dest.as_ref()) {
        return Err(Rejected);
    }
    let edit = EditMember::new();
    let edit = match request.kind {
        Kind::Delete(_) => return Err(Rejected),
        Kind::Ban => {
            id.ban(http, t.user, 0).await?;
            return Ok(());
        }
        Kind::Kick => {
            id.kick(http, t.user).await?;
            return Ok(());
        }
        Kind::Timeout(seconds) => edit.disable_communication_until_datetime(
            (chrono::Utc::now() + chrono::TimeDelta::seconds(i64::from(seconds))).into(),
        ),
        Kind::RemoveTimeout => edit.enable_communication(),
        Kind::Mute(on) => edit.mute(on),
        Kind::Deafen(on) => edit.deafen(on),
        Kind::Move(to) => edit.voice_channel(to),
        Kind::Disconnect => edit.disconnect_member(),
    };
    id.edit_member(http, t.user, edit).await?;
    Ok(())
}
