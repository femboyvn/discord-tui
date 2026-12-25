use super::*;
use crate::app::{AppEvent, Command};

pub fn respond(app: &AppState, cmd: Command) -> Vec<AppEvent> {
    use AppEvent::*;
    vec![match cmd {
        Command::History {
            request, channel, ..
        } => HistoryLoaded {
            request,
            channel,
            messages: vec![],
            more: false,
        },
        Command::Send {
            request,
            channel,
            draft,
            ..
        } => {
            let Some(chat) = app.chats.get(&channel) else {
                return vec![SendFailed(request, channel)];
            };
            if let Some(id) = draft.edit {
                let Some(mut m) = chat
                    .messages
                    .get(&id)
                    .filter(|m| m.author.id == BOT)
                    .cloned()
                else {
                    return vec![SendFailed(request, channel)];
                };
                m.edited = true;
                m.body = draft.text;
                Sent(request, m)
            } else {
                let id = chat
                    .messages
                    .keys()
                    .chain(&chat.deleted)
                    .map(|v| v.get())
                    .max()
                    .unwrap_or(0)
                    + 1;
                let mut m = message(channel, id, app.me.as_ref().unwrap().clone(), draft.text);
                m.time = Utc::now();
                m.reply = draft
                    .reply
                    .and_then(|id| chat.messages.get(&id))
                    .map(|m| format!("{}    {}", m.author.name, m.body));
                Sent(request, m)
            }
        }
        Command::Moderate(request) if app.permitted(request) => Moderated(request),
        Command::React {
            channel,
            message,
            emoji,
            remove,
        } => Reaction {
            channel,
            message,
            emoji: Some(emoji),
            add: Some(!remove),
            mine: true,
        },
        Command::OpenDm(id) => {
            let user = app
                .guilds
                .values()
                .find_map(|g| g.members.get(&id))
                .map_or_else(|| User::unnamed(id), |m| m.user.clone());
            let next = app.rooms.keys().map(|c| c.get()).max().unwrap_or(900) + 1;
            OpenDm(Room::dm(ChannelId::new(next), &user))
        }
        Command::Archives { request, parent } => {
            let Some(room) = app.rooms.get(&parent) else {
                return vec![];
            };
            let mut archived = room.clone();
            archived.id = ChannelId::new(100_000 + parent.get());
            archived.name = "Planning archive".into();
            archived.parent = Some(parent);
            archived.kind = Kind::Thread;
            archived.archived = true;
            Archived {
                request,
                parent,
                rooms: vec![archived],
            }
        }
        _ => Notice("Action unavailable"),
    }]
}
