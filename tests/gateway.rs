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
