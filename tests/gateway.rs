use discord_tui::{
    app::*,
    config::Config,
    discord::{self, convert},
    mock,
    models::*,
};
use serenity::all as api;

fn guild() -> api::Guild {
    let mut g = api::Guild::default();
    g.id = GuildId::new(1);
    g.owner_id = UserId::new(2);
    g.name = "Mountain Club".into();
    let mut role = api::Role::default();
    role.id = RoleId::new(1);
    role.guild_id = g.id;
    role.permissions = Permissions::VIEW_CHANNEL
        | Permissions::READ_MESSAGE_HISTORY
        | Permissions::SEND_MESSAGES_IN_THREADS;
    g.roles.insert(role.id, role);
    let mut me = api::Member::default();
    me.user.id = mock::BOT;
    me.user.bot = true;
    me.guild_id = g.id;
    g.members.insert(mock::BOT, me);
    let mut c = api::GuildChannel::default();
    c.id = ChannelId::new(20);
    c.name = "Forum".into();
    c.guild_id = g.id;
    c.kind = api::ChannelType::Forum;
    g.channels.insert(c.id, c.clone());
    let mut post = c.clone();
    post.kind = api::ChannelType::PublicThread;
    post.id = ChannelId::new(21);
    post.parent_id = Some(c.id);
    g.threads.push(post);
    c.id = ChannelId::new(22);
    c.kind = api::ChannelType::Unknown(16);
    g.channels.insert(c.id, c);
    g
}

#[test]
fn guild_create_threads_inherit_omitted_guild_but_never_cross_servers() {
    let mut g = guild();
    g.id = GuildId::new(900);
    let mut role = g.roles.drain().next().unwrap().1;
    role.id = g.id.everyone_role();
    g.roles.insert(role.id, role);
    let mut other = g.threads[0].clone();
    other.id = ChannelId::new(40);
    other.guild_id = GuildId::new(901);
    g.threads.push(other);
    let mut payload = serde_json::to_value(g).unwrap();
    payload["threads"][0]
        .as_object_mut()
        .unwrap()
        .remove("guild_id");
    let event: api::GuildCreateEvent = serde_json::from_value(payload).unwrap();
    let (_, rooms) = convert::snapshot(&event.guild, mock::BOT);
    let posts: Vec<_> = rooms.iter().filter(|r| r.kind == Kind::Thread).collect();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].id, ChannelId::new(21));
    assert_eq!(posts[0].guild, Some(event.guild.id));
    assert!(posts[0].writable());
}

#[test]
fn private_thread_memberships_from_lists_survive_loss_of_manage_threads() {
    let mut g = guild();
    let role = g.roles.get_mut(&RoleId::new(1)).unwrap();
    role.permissions.insert(Permissions::MANAGE_THREADS);
    let parent = g.channels.get_mut(&ChannelId::new(20)).unwrap();
    parent.kind = api::ChannelType::Text;
    g.threads[0].kind = api::ChannelType::PrivateThread;
    let mut other = g.threads[0].clone();
    other.id = ChannelId::new(23);
    g.threads.push(other);
    let membership = serde_json::from_value(serde_json::json!({
        "id": "21", "user_id": mock::BOT, "flags": 0, "join_timestamp": "2026-01-01T00:00:00Z"
    }))
    .unwrap();
    let (_, parents) = convert::catalog(&g, mock::BOT);
    let mut threads = convert::thread_list(&parents, mock::BOT, &g.threads, &[membership]);
    let mut parent = parents
        .into_iter()
        .find(|r| r.id == ChannelId::new(20))
        .unwrap();
    parent.permissions.remove(Permissions::MANAGE_THREADS);
    assert_eq!(threads.len(), 2);
    assert!(threads[0].inherit(&parent));
    assert!(!threads[1].inherit(&parent));
}

#[test]
fn parent_overwrites_hide_posts_and_media_uses_discord_type_16() {
    let mut g = guild();
    let (_, rooms) = convert::snapshot(&g, mock::BOT);
    assert_eq!(rooms.len(), 3);
    assert!(rooms.iter().any(|r| r.kind == Kind::Thread && r.writable()));
    assert!(rooms.iter().any(|r| r.kind == Kind::Media && !r.writable()));
    g.channels
        .get_mut(&ChannelId::new(20))
        .unwrap()
        .permission_overwrites
        .push(api::PermissionOverwrite {
            allow: Permissions::empty(),
            deny: Permissions::VIEW_CHANNEL,
            kind: api::PermissionOverwriteType::Member(mock::BOT),
        });
    let (_, rooms) = convert::snapshot(&g, mock::BOT);
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0].kind, Kind::Media);
    g.members.clear();
    assert!(convert::snapshot(&g, mock::BOT).1.is_empty());
}

#[test]
fn intents_include_full_roster_content_presence_reactions_and_typing() {
    use api::GatewayIntents as I;
    assert_eq!(
        discord::intents(),
        I::GUILDS
            | I::GUILD_MESSAGES
            | I::DIRECT_MESSAGES
            | I::MESSAGE_CONTENT
            | I::GUILD_MEMBERS
            | I::GUILD_PRESENCES
            | I::GUILD_VOICE_STATES
            | I::GUILD_MESSAGE_REACTIONS
            | I::DIRECT_MESSAGE_REACTIONS
            | I::GUILD_MESSAGE_TYPING
            | I::DIRECT_MESSAGE_TYPING
    );
}

#[test]
fn startup_waits_for_requested_guild_and_revocation_purges_inaccessible_chat() {
    let mut app = AppState::new(Config::default());
    let gid = GuildId::new(1);
    let post = ChannelId::new(21);
    app.start_at(Some(gid), Some(post));
    let mut other = guild();
    other.id = GuildId::new(2);
    other.channels.clear();
    other.threads.clear();
    let (g, rooms) = convert::snapshot(&other, mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    assert!(app.guild.is_none());
    let (g, rooms) = convert::snapshot(&guild(), mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    assert_eq!(app.channel, Some(post));
    app.observe(AppEvent::RoomRemoved(post));
    assert_ne!(app.channel, Some(post));
    assert!(!app.chats.contains_key(&post));
}

#[test]
fn chunks_and_live_presence_stay_scoped_to_one_guild() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    let uid = UserId::new(999);
    let member = Member {
        user: User::unnamed(uid),
        roles: vec![],
        timeout_until: None,
    };
    app.observe(AppEvent::Members {
        guild: gid,
        members: vec![member],
        presence: vec![(uid, Presence::Idle)],
        joined: false,
    });
    assert_eq!(app.server().unwrap().presence(uid), Presence::Idle);
    app.observe(AppEvent::Presence(gid, uid, Presence::Busy));
    assert_eq!(app.server().unwrap().presence(uid), Presence::Busy);
    assert_eq!(
        app.guilds[&GuildId::new(2)].presence(uid),
        Presence::Offline
    );
    app.observe(AppEvent::MemberLeft(gid, uid));
    assert!(!app.server().unwrap().members.contains_key(&uid));
}

#[test]
fn reconnect_keeps_drafts_and_never_resumes_talking() {
    let mut app = mock::demo();
    app.dispatch(Action::Input(Edit::Insert("pending".into())));
    app.call.channel = Some(mock::VOICE);
    app.call.connected = true;
    app.call.unmuted = true;
    app.call.transmitting = true;
    app.observe(AppEvent::Connected(false));
    assert!(!app.connected && !app.call.transmitting && !app.call.unmuted);
    app.observe(AppEvent::Connected(true));
    assert!(app.connected && !app.call.transmitting);
    assert_eq!(app.chat().unwrap().draft.text, "pending");
}

#[test]
fn partial_updates_preserve_content_and_clear_reactions_by_scope() {
    let mut app = mock::demo();
    let channel = mock::GENERAL;
    let message = MessageId::new(2);
    app.observe(AppEvent::MessagePatch {
        channel,
        id: message,
        body: None,
        attachments: Some(vec![("notes".into(), "https://example.org".into())]),
        reactions: None,
    });
    app.observe(AppEvent::Reaction {
        channel,
        message,
        emoji: Some("✅".into()),
        add: Some(true),
        mine: true,
    });
    let m = &app.chat().unwrap().messages[&message];
    assert!(m.body.contains("preview"));
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.reactions.len(), 2);
    app.observe(AppEvent::Reaction {
        channel,
        message,
        emoji: Some("✨".into()),
        add: None,
        mine: false,
    });
    assert!(app.chat().unwrap().messages[&message].reactions[0].mine);
    app.observe(AppEvent::Reaction {
        channel,
        message,
        emoji: None,
        add: None,
        mine: false,
    });
    assert!(app.chat().unwrap().messages[&message].reactions.is_empty());
}

#[test]
fn later_server_discovery_does_not_steal_an_active_composer() {
    let mut app = mock::demo();
    app.dispatch(Action::Compose);
    let mut extra = guild();
    extra.id = GuildId::new(404);
    extra.channels.clear();
    extra.threads.clear();
    let (g, rooms) = convert::snapshot(&extra, mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    assert_eq!(app.channel, Some(mock::GENERAL));
    assert_eq!(app.focus, Focus::Composer);
}

fn archive_response(app: &mut AppState, parent: ChannelId, room: &Room) -> AppEvent {
    let commands = app.dispatch(Action::Archives(parent));
    let [
        Effect::Discord(Command::Archives {
            request,
            parent: requested,
        }),
    ] = commands.as_slice()
    else {
        panic!("expected an archive request");
    };
    assert_eq!(*requested, parent);
    AppEvent::Archived {
        request: *request,
        parent,
        rooms: vec![room.clone()],
    }
}

fn private_archive() -> (AppState, api::Guild, Room) {
    let mut app = AppState::new(Config::default());
    app.observe(AppEvent::Connected(true));
    let mut server = guild();
    server.channels.get_mut(&ChannelId::new(20)).unwrap().kind = api::ChannelType::Text;
    let (g, rooms) = convert::snapshot(&server, mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    let mut private = app.rooms[&ChannelId::new(21)].clone();
    private.id = ChannelId::new(31);
    private.archived = true;
    private.private_membership = Some(true);
    (app, server, private)
}

#[test]
fn fresh_guild_snapshots_drop_private_archives_and_their_history() {
    let (mut app, server, private) = private_archive();
    let response = archive_response(&mut app, private.parent.unwrap(), &private);
    app.observe(response);
    app.dispatch(Action::Open(private.id));
    assert!(app.chats.contains_key(&private.id));
    let (g, rooms) = convert::snapshot(&server, mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    assert!(!app.rooms.contains_key(&private.id));
    assert!(!app.chats.contains_key(&private.id));
    assert_ne!(app.channel, Some(private.id));
}

#[test]
fn a_fresh_identify_drops_private_archives_from_the_open_list() {
    let (mut app, server, private) = private_archive();
    let response = archive_response(&mut app, private.parent.unwrap(), &private);
    app.observe(response);
    assert!(matches!(app.dialog, Some(Dialog::List { .. })));
    app.observe(AppEvent::GuildList {
        shard: 0,
        total: 1,
        guilds: [server.id].into(),
    });
    assert!(app.dialog.is_none());
    assert!(!app.rooms.contains_key(&private.id));
}

#[test]
fn a_late_private_archive_cannot_undo_membership_loss_or_replace_a_retry() {
    let (mut app, server, private) = private_archive();
    let parent = private.parent.unwrap();
    let first = archive_response(&mut app, parent, &private);
    app.observe(first);
    app.dispatch(Action::Escape);
    let delayed = archive_response(&mut app, parent, &private);
    app.observe(AppEvent::ThreadMembership(server.id, private.id, false));
    assert!(!app.rooms.contains_key(&private.id));
    let mut public = private.clone();
    public.id = ChannelId::new(32);
    public.private_membership = None;
    let retry = archive_response(&mut app, parent, &public);
    app.observe(delayed);
    assert!(!app.rooms.contains_key(&private.id));
    assert!(app.dialog.is_none());
    app.observe(retry);
    assert!(app.rooms.contains_key(&public.id));
}

#[test]
fn synced_and_archived_threads_follow_the_parent_across_catalog_refreshes() {
    let mut app = AppState::new(Config::default());
    app.observe(AppEvent::Connected(true));
    let mut server = guild();
    let gid = server.id;
    let parent = ChannelId::new(20);
    let (g, rooms) = convert::snapshot(&server, mock::BOT);
    app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    let mut post = app.rooms[&ChannelId::new(21)].clone();
    post.id = ChannelId::new(30);
    app.observe(AppEvent::Threads(
        gid,
        Some(vec![parent]),
        vec![post.clone()],
    ));
    assert!(!app.rooms.contains_key(&ChannelId::new(21)));
    let mut old = post.clone();
    old.id = ChannelId::new(31);
    old.archived = true;
    let response = archive_response(&mut app, parent, &old);
    app.observe(response);
    app.dispatch(Action::Open(old.id));
    let (g, rooms) = convert::catalog(&server, mock::BOT);
    app.observe(AppEvent::Catalog(Box::new(g), rooms));
    assert!(app.rooms.contains_key(&post.id) && app.rooms.contains_key(&old.id));
    assert!(
        !app.rooms.contains_key(&ChannelId::new(21)),
        "stale cache resurrected a removed thread"
    );
    assert_eq!(app.channel, Some(old.id));

    let role = server.roles.get_mut(&RoleId::new(1)).unwrap();
    role.permissions
        .remove(Permissions::SEND_MESSAGES_IN_THREADS);
    let (g, rooms) = convert::catalog(&server, mock::BOT);
    app.observe(AppEvent::Catalog(Box::new(g), rooms));
    assert!(!app.rooms[&post.id].writable());
    assert!(!app.rooms[&old.id].writable());
    let delayed = archive_response(&mut app, parent, &old);
    server.channels.remove(&parent);
    let (g, rooms) = convert::catalog(&server, mock::BOT);
    app.observe(AppEvent::Catalog(Box::new(g), rooms));
    assert!(!app.rooms.contains_key(&post.id) && !app.rooms.contains_key(&old.id));
    app.observe(delayed);
    assert!(
        !app.rooms.contains_key(&old.id),
        "late archive result after access loss"
    );
}

#[test]
fn voice_text_is_cleared_if_connect_is_revoked() {
    let mut app = mock::demo();
    app.dispatch(Action::Open(mock::VOICE));
    let gid = app.guild.unwrap();
    let g = app.guilds.remove(&gid).unwrap();
    let mut rooms: Vec<_> = app
        .rooms
        .values()
        .filter(|r| r.guild == Some(gid))
        .cloned()
        .collect();
    rooms
        .iter_mut()
        .find(|r| r.id == mock::VOICE)
        .unwrap()
        .permissions
        .remove(Permissions::CONNECT);
    app.observe(AppEvent::Catalog(Box::new(g), rooms));
    assert!(!app.rooms[&mock::VOICE].history());
    assert!(app.chat().is_none_or(|c| c.messages.is_empty()));
}

#[test]
fn temporary_outage_closes_voice_and_revalidates_access_before_restoring_a_draft() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    let id = mock::GENERAL;
    app.dispatch(Action::Voice(VoiceAction::Join(mock::VOICE)));
    app.dispatch(Action::Open(id));
    app.dispatch(Action::Input(Edit::Insert("still composing".into())));
    let late = app.chat().unwrap().current().unwrap().clone();
    let effects = app.observe(AppEvent::GuildUnavailable(gid));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Voice(discord_tui::voice::VoiceCommand::Leave)))
    );
    assert!(app.call.channel.is_none());
    assert!(!app.room().unwrap().writable());
    assert!(app.chat().unwrap().messages.is_empty());
    assert!(app.dispatch(Action::Send).is_empty());
    app.observe(AppEvent::Sent(1, late.clone()));
    app.observe(AppEvent::Incoming(late));
    assert!(app.chat().unwrap().messages.is_empty());

    let mut data = mock::demo();
    let g = data.guilds.remove(&gid).unwrap();
    let rooms = data
        .rooms
        .into_values()
        .filter(|r| r.guild == Some(gid))
        .collect();
    let effects = app.observe(AppEvent::GuildLoaded(Box::new(g), rooms));
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Discord(Command::History{channel,before:None, ..}) if *channel==id)
    ));
    assert_eq!(app.channel, Some(id));
    assert!(app.room().unwrap().writable());
    assert_eq!(app.chat().unwrap().draft.text, "still composing");
    assert!(app.call.channel.is_none());
    app.observe(AppEvent::GuildRemoved(gid));
    assert!(!app.guilds.contains_key(&gid));
    assert!(!app.chats.contains_key(&id));
}

#[test]
fn fresh_ready_discards_departed_servers_only_on_its_own_shard() {
    let mut app = mock::demo();
    let mut other = mock::demo().guilds.remove(&GuildId::new(2)).unwrap();
    other.id = GuildId::new(1 << 22);
    let other_id = other.id;
    app.observe(AppEvent::GuildLoaded(Box::new(other), vec![]));
    app.observe(AppEvent::GuildList {
        shard: 0,
        total: 2,
        guilds: [GuildId::new(2)].into(),
    });
    assert!(app.guilds.contains_key(&GuildId::new(2)));
    assert!(app.guilds.contains_key(&other_id));
    assert_eq!(app.guilds.len(), 2);
    assert!(!app.rooms.contains_key(&mock::GENERAL));
    assert!(!app.chats.contains_key(&mock::GENERAL));
}

#[test]
fn reconnect_refreshes_messages_without_overwriting_new_gateway_edits() {
    let mut app = mock::demo();
    let channel = mock::GENERAL;
    let mut latest = app.chat().unwrap().current().unwrap().clone();
    let id = latest.id;
    latest.edited = true;
    latest.body = "edited during outage".into();
    app.observe(AppEvent::Connected(false));
    app.observe(AppEvent::Connected(true));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chat().unwrap().loading.unwrap(),
        channel,
        messages: vec![latest.clone()],
        more: true,
    });
    assert_eq!(
        app.chat().unwrap().messages[&id].body,
        "edited during outage"
    );
    app.observe(AppEvent::Connected(false));
    app.observe(AppEvent::Connected(true));
    app.observe(AppEvent::MessagePatch {
        channel,
        id,
        body: Some("newer than history".into()),
        attachments: None,
        reactions: None,
    });
    app.observe(AppEvent::HistoryLoaded {
        request: app.chat().unwrap().loading.unwrap(),
        channel,
        messages: vec![latest],
        more: true,
    });
    assert_eq!(app.chat().unwrap().messages[&id].body, "newer than history");
}

#[test]
fn reconnect_also_refreshes_dms_and_inactive_conversations_on_next_open() {
    let mut app = mock::demo();
    let id = ChannelId::new(901);
    app.dispatch(Action::Open(id));
    app.observe(AppEvent::Connected(false));
    app.observe(AppEvent::Connected(true));
    let effects = app.dispatch(Action::Open(mock::GENERAL));
    assert!(
        matches!(effects.as_slice(),[Effect::Discord(Command::History{channel, before:None,..})] if *channel==mock::GENERAL)
    );
    app.observe(AppEvent::HistoryLoaded {
        request: app.chat().unwrap().loading.unwrap(),
        channel: mock::GENERAL,
        messages: vec![],
        more: false,
    });
    assert!(app.chat().unwrap().messages.is_empty());
    app.guilds.clear();
    app.dispatch(Action::Open(id));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chat().unwrap().loading.unwrap(),
        channel: id,
        messages: vec![],
        more: false,
    });
    app.observe(AppEvent::Connected(false));
    let effects = app.observe(AppEvent::Connected(true));
    assert!(
        matches!(effects.as_slice(),[Effect::Discord(Command::History{channel,before:None,..})] if *channel==id)
    );
}
