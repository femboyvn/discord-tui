use super::{
    convert,
    requests::{Rejected, Response},
};
use crate::models::*;
use serenity::{
    all::{CreateAllowedMentions, CreateMessage, EditMessage, Http, ThreadsData},
    http::{LightMethod, Request, Route},
};

fn mentions(allow: bool) -> CreateAllowedMentions {
    CreateAllowedMentions::new()
        .all_users(true)
        .all_roles(allow)
        .everyone(allow)
        .replied_user(false)
}

pub(super) fn create(channel: ChannelId, draft: &Draft, allow: bool) -> CreateMessage {
    let mut builder = CreateMessage::new()
        .content(&draft.text)
        .allowed_mentions(mentions(allow));
    if let Some(reply) = draft.reply {
        builder = builder.reference_message((channel, reply));
    }
    builder
}

pub(super) fn edit(draft: &Draft, allow: bool) -> EditMessage {
    EditMessage::new()
        .content(&draft.text)
        .allowed_mentions(mentions(allow))
}

#[derive(Clone, Copy)]
enum Archive {
    Public,
    Private,
    Joined,
}

fn archive_request(
    channel_id: ChannelId,
    kind: Archive,
    before: Option<String>,
) -> Request<'static> {
    // Serenity's convenience methods accept only integer cursors, but Discord
    // requires an ISO 8601 archive timestamp except on the joined endpoint.
    let route = match kind {
        Archive::Public => Route::ChannelArchivedPublicThreads { channel_id },
        Archive::Private => Route::ChannelArchivedPrivateThreads { channel_id },
        Archive::Joined => Route::ChannelJoinedPrivateThreads { channel_id },
    };
    let mut params = vec![("limit", "100".into())];
    if let Some(cursor) = before {
        params.push(("before", cursor));
    }
    Request::new(route, LightMethod::Get).params(Some(params))
}

pub(super) async fn archives(http: &Http, parent: &Room) -> Response<Vec<Room>> {
    if !parent.permissions.read_message_history()
        || !matches!(
            parent.kind,
            Kind::Text | Kind::News | Kind::Forum | Kind::Media
        )
    {
        return Err(Rejected);
    }
    let mut kinds = vec![Archive::Public];
    if parent.kind == Kind::Text {
        kinds.push(if parent.permissions.manage_threads() {
            Archive::Private
        } else {
            Archive::Joined
        });
    }
    let mut rooms = vec![];
    for kind in kinds {
        let mut before = None;
        loop {
            let page: ThreadsData = match http
                .fire(archive_request(parent.id, kind, before.clone()))
                .await
            {
                Ok(page) => page,
                Err(_) if !rooms.is_empty() => break,
                Err(_) => return Err(Rejected),
            };
            let cursor = page.threads.last().and_then(|c| match kind {
                Archive::Joined => Some(c.id.to_string()),
                _ => Some(
                    c.thread_metadata
                        .as_ref()?
                        .archive_timestamp?
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                ),
            });
            rooms.extend(
                page.threads
                    .iter()
                    .filter(|c| c.parent_id == Some(parent.id) && Some(c.guild_id) == parent.guild)
                    .filter_map(|c| convert::room(c, parent.permissions)),
            );
            if !page.has_more || cursor.is_none() || before == cursor {
                break;
            }
            before = cursor;
        }
    }
    Ok(rooms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn bot_reply_does_not_ping_roles_everyone_or_author_by_default() {
        let ch = ChannelId::new(3);
        let draft = Draft {
            text: "@everyone @here <@&12>".into(),
            reply: Some(MessageId::new(9)),
            ..Draft::default()
        };
        let payload = to_value(create(ch, &draft, false)).unwrap();
        assert_eq!(payload["allowed_mentions"]["parse"], json!(["users"]));
        assert_eq!(payload["allowed_mentions"]["replied_user"], false);
        assert_eq!(payload["message_reference"]["message_id"], "9");
        let edit = to_value(edit(&draft, false)).unwrap();
        assert_eq!(edit["allowed_mentions"]["parse"], json!(["users"]));
        assert!(edit.get("message_reference").is_none());
    }

    #[test]
    fn enabling_mass_mentions_is_explicit() {
        let allowed = to_value(mentions(true)).unwrap();
        let parse = allowed["parse"].as_array().unwrap();
        assert!(parse.contains(&json!("everyone")) && parse.contains(&json!("roles")));
    }

    #[test]
    fn archive_cursors_use_time_for_public_and_id_for_joined_private() {
        let ch = ChannelId::new(23);
        let public = archive_request(ch, Archive::Public, Some("2026-12-19T12:45:23Z".into()));
        assert!(
            public
                .route_ref()
                .path()
                .ends_with("/23/threads/archived/public")
        );
        assert!(
            public
                .params_ref()
                .unwrap()
                .contains(&("before", "2026-12-19T12:45:23Z".to_string()))
        );
        let joined = archive_request(ch, Archive::Joined, Some("123".into()));
        assert!(
            joined
                .route_ref()
                .path()
                .ends_with("/23/users/@me/threads/archived/private")
        );
    }
}
