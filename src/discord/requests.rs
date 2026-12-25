use super::{convert, messages, moderation};
use crate::{
    app::{AppEvent, Command},
    models::*,
};
use serenity::all::{Cache, Channel, GetMessages, Http, ReactionType};
use serenity::http::{LightMethod, Request, Route};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Rest {
    pub http: Arc<Http>,
    pub cache: Arc<Cache>,
    pub bot: UserId,
}

/// No Discord error bodies cross the service boundary.
pub(super) struct Rejected;
impl From<serenity::Error> for Rejected {
    fn from(_: serenity::Error) -> Self {
        Self
    }
}
pub(super) type Response<T> = Result<T, Rejected>;

// Serenity 0.12 can deserialize type 16 as a GuildChannel but its Channel
// enum rejects that tag. Keep its strict handling for all other channel types.
fn decode_channel(payload: serde_json::Value) -> Response<Channel> {
    if payload.get("type").and_then(|t| t.as_u64()) == Some(16) {
        serde_json::from_value(payload)
            .map(Channel::Guild)
            .map_err(|_| Rejected)
    } else {
        serde_json::from_value(payload).map_err(|_| Rejected)
    }
}

impl Rest {
    // The application binds the channel, ID and author to a received
    // message before submission. When permitted, confirm that binding
    // over REST as well. A live message can be writable without history.
    pub(super) async fn check_author(
        &self,
        room: &Room,
        id: MessageId,
        author: UserId,
    ) -> Response<()> {
        if room.history() {
            let msg = self.http.get_message(room.id, id).await?;
            if msg.id != id || msg.channel_id != room.id || msg.author.id != author {
                return Err(Rejected);
            }
        }
        Ok(())
    }

    pub async fn room(&self, id: ChannelId) -> Response<Room> {
        let route = Route::Channel { channel_id: id };
        let value = self
            .http
            .fire(Request::new(route, LightMethod::Get))
            .await?;
        match decode_channel(value)? {
            Channel::Private(dm) if dm.id == id => {
                Ok(Room::dm(dm.id, &convert::user(&dm.recipient)))
            }
            Channel::Guild(c) if c.id == id => self
                .cache
                .guild(c.guild_id)
                .and_then(|g| convert::visible_room(&g, self.bot, &c))
                .ok_or(Rejected),
            _ => Err(Rejected),
        }
    }

    pub async fn execute(&self, cmd: Command) -> Response<Option<AppEvent>> {
        use Command::*;
        let http = &self.http;
        let event = match cmd {
            History {
                request,
                channel,
                before,
                limit,
            } => {
                let r = self.room(channel).await?;
                if !r.history() || !(1..=100).contains(&limit) {
                    return Err(Rejected);
                }
                let mut query = GetMessages::new().limit(limit);
                if let Some(id) = before {
                    query = query.before(id);
                }
                let page = channel.messages(http, query).await?;
                AppEvent::HistoryLoaded {
                    request,
                    channel,
                    more: page.len() == limit as usize,
                    messages: page.iter().map(convert::message).collect(),
                }
            }
            Send {
                request,
                channel,
                draft,
                allow_mass_mentions,
            } => {
                let room = self.room(channel).await?;
                if !room.writable()
                    || (draft.reply.is_some() && !room.can_reply())
                    || (draft.edit.is_some() && !room.editable())
                    || draft.text.trim().is_empty()
                    || draft.text.encode_utf16().count() > 2000
                {
                    return Err(Rejected);
                }
                let msg = if let Some(id) = draft.edit {
                    self.check_author(&room, id, self.bot).await?;
                    channel
                        .edit_message(http, id, messages::edit(&draft, allow_mass_mentions))
                        .await?
                } else {
                    channel
                        .send_message(http, messages::create(channel, &draft, allow_mass_mentions))
                        .await?
                };
                AppEvent::Sent(request, convert::message(&msg))
            }
            React {
                channel,
                message,
                emoji,
                remove,
            } => {
                let room = self.room(channel).await?;
                let value: ReactionType = emoji.parse().map_err(|_| Rejected)?;
                if !room.can_react(true) {
                    return Err(Rejected);
                }
                if remove {
                    channel.delete_reaction(http, message, None, value).await?;
                } else {
                    if !room.permissions.add_reactions()
                        && !http
                            .get_message(channel, message)
                            .await?
                            .reactions
                            .iter()
                            .any(|r| r.reaction_type == value)
                    {
                        return Err(Rejected);
                    }
                    channel.create_reaction(http, message, value).await?;
                }
                // The Gateway will reflect the change once, including in DMs.
                return Ok(None);
            }
            Typing(channel) => {
                channel.broadcast_typing(http).await?;
                return Ok(None);
            }
            ResolveDm(dm) => {
                let r = self.room(dm.channel_id).await?;
                if r.kind != Kind::Dm || r.recipient != Some(dm.recipient_id) {
                    return Err(Rejected);
                }
                AppEvent::VerifiedDm(r)
            }
            OpenDm(user) => {
                if user == self.bot {
                    return Err(Rejected);
                }
                let dm = user.create_dm_channel(http).await?;
                if dm.recipient.id != user || dm.recipient.bot {
                    return Err(Rejected);
                }
                AppEvent::OpenDm(Room::dm(dm.id, &convert::user(&dm.recipient)))
            }
            Moderate(request) => {
                moderation::submit(self, request).await?;
                AppEvent::Moderated(request)
            }
            Archives { request, parent } => {
                let room = self.room(parent).await?;
                AppEvent::Archived {
                    request,
                    parent,
                    rooms: messages::archives(http, &room, self.bot).await?,
                }
            }
        };
        Ok(Some(event))
    }
}

impl Command {
    pub fn failure(&self) -> AppEvent {
        match self {
            Self::Send {
                request, channel, ..
            } => AppEvent::SendFailed(*request, *channel),
            Self::History {
                request, channel, ..
            } => AppEvent::HistoryFailed(*request, *channel),
            Self::OpenDm(_) | Self::ResolveDm(_) => AppEvent::Notice("Could not open this DM"),
            Self::Moderate(_) => AppEvent::Notice("Action failed · check permission and target"),
            Self::Archives { request, parent } => AppEvent::ArchiveFailed(*request, *parent),
            Self::React { .. } => AppEvent::Notice("Could not change reaction"),
            Self::Typing(_) => AppEvent::Notice("Typing unavailable"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rest_channel_decodes_media_even_when_serenitys_channel_enum_rejects_it() {
        let mut media = serenity::all::GuildChannel::default();
        media.id = ChannelId::new(33);
        media.guild_id = GuildId::new(55);
        media.kind = serenity::all::ChannelType::Unknown(16);
        media.name = "Gallery".into();
        let payload = serde_json::to_value(media).unwrap();
        assert!(
            matches!(decode_channel(payload),Ok(Channel::Guild(channel)) if channel.id==ChannelId::new(33) && channel.kind==serenity::all::ChannelType::Unknown(16))
        );
        assert!(decode_channel(serde_json::json!({"type":3,"id":"20"})).is_err());
    }
}
