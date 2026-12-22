mod common;
use common::*;
use crossterm::event::KeyCode::*;
use discord_tui::{
    app::{
        Action, Command, Effect, Moderation,
        ModerationKind::{self, Ban, Kick, Mute, RemoveTimeout, Timeout},
        Target,
    },
    mock,
    models::*,
};

fn request(uid: u64, kind: discord_tui::app::ModerationKind) -> Moderation {
    Moderation {
        target: Target {
            guild: Some(GuildId::new(1)),
            user: UserId::new(uid),
            channel: None,
        },
        kind,
    }
}

#[test]
fn denies_self_owner_missing_member_and_higher_or_equal_roles() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    for id in [1, 10, 999] {
        assert!(!app.permitted(request(id, Ban)));
    }
    assert!(app.permitted(request(3, Kick)));
    let g = app.guilds.get_mut(&gid).unwrap();
    g.members
        .get_mut(&UserId::new(3))
        .unwrap()
        .roles
        .push(RoleId::new(13));
    assert!(!app.permitted(request(3, Ban)));
    app.guilds
        .get_mut(&gid)
        .unwrap()
        .members
        .get_mut(&UserId::new(3))
        .unwrap()
        .roles
        .push(RoleId::new(11));
    assert!(!app.permitted(request(3, Kick)));
}

#[test]
fn checks_timeout_eligibility_and_actual_voice_membership() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    assert!(!app.permitted(request(3, Timeout(0))));
    assert!(!app.permitted(request(3, RemoveTimeout)));
    assert!(app.permitted(request(3, Timeout(604800))));
    let g = app.guilds.get_mut(&gid).unwrap();
    g.roles.get_mut(&RoleId::new(14)).unwrap().permissions = Permissions::ADMINISTRATOR;
    assert!(!app.permitted(request(3, Timeout(60))));
    let mut mute = request(3, Mute(true));
    mute.target.channel = Some(mock::VOICE);
    assert!(app.permitted(mute));
    mute.target.user = UserId::new(5);
    assert!(!app.permitted(mute));
}

#[test]
fn revocation_during_confirmation_cancels_submission() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    app.dispatch(Action::Ask(request(3, Ban)));
    assert!(app.dialog.is_some());
    app.guilds
        .get_mut(&gid)
        .unwrap()
        .roles
        .get_mut(&RoleId::new(13))
        .unwrap()
        .permissions = Permissions::empty();
    assert!(key(&mut app, Char('Y')).is_empty());
    assert!(app.dialog.is_none());
}

#[test]
fn deletion_uses_author_and_effective_room_permissions() {
    let mut app = mock::demo();
    app.rooms.get_mut(&mock::GENERAL).unwrap().permissions = Permissions::VIEW_CHANNEL;
    key(&mut app, Delete);
    assert!(app.dialog.is_none());
    key(&mut app, Up);
    key(&mut app, Delete);
    let effects = key(&mut app, Char('y'));
    assert!(
        matches!(effects.as_slice(),[Effect::Discord(Command::Moderate(Moderation{kind:ModerationKind::Delete(id),..}))] if *id==MessageId::new(5))
    );
}

#[test]
fn active_locked_threads_restrict_sends_and_edits_but_permit_deletion() {
    use discord_tui::discord::permissions::can_delete;
    let mut app = mock::demo();
    let thread = ChannelId::new(103);
    let room = app.rooms.get_mut(&thread).unwrap();
    room.permissions.remove(Permissions::MANAGE_THREADS);
    room.locked = true;
    assert!(!room.writable());
    assert!(can_delete(mock::BOT, mock::BOT, room));
    room.archived = true;
    assert!(!can_delete(mock::BOT, mock::BOT, room));
    room.locked = false;
    assert!(room.writable());
    assert!(can_delete(mock::BOT, mock::BOT, room));
    room.permissions.remove(Permissions::VIEW_CHANNEL);
    assert!(!room.writable());
    assert!(!can_delete(mock::BOT, mock::BOT, room));
}

#[test]
fn replies_and_voice_channel_history_require_effective_access() {
    let mut app = mock::demo();
    app.rooms
        .get_mut(&mock::GENERAL)
        .unwrap()
        .permissions
        .remove(Permissions::READ_MESSAGE_HISTORY);
    key(&mut app, Char('r'));
    assert!(app.chat().unwrap().draft.reply.is_none());
    let voice = app.rooms.get_mut(&mock::VOICE).unwrap();
    voice.permissions.remove(Permissions::CONNECT);
    app.chats.remove(&mock::VOICE);
    let effects = app.dispatch(Action::Open(mock::VOICE));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Discord(Command::History { .. })))
    );
    assert!(!app.room().unwrap().writable());
}

#[test]
fn unknown_member_click_never_opens_the_previous_selection_for_moderation() {
    let mut app = mock::demo();
    app.dispatch(Action::Member(UserId::new(3), false));
    key(&mut app, Esc);
    app.dispatch(Action::Member(UserId::new(9999), true));
    assert!(app.dialog.is_none());
}

#[test]
fn compact_confirmation_keeps_action_user_and_destination_visible() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    let g = app.guilds.get_mut(&gid).unwrap();
    g.name = "Destination server ".repeat(9);
    let user = UserId::new(3);
    g.members.get_mut(&user).unwrap().user.name = "Malicious\n\n\n\n\n\n\nAlias".into();
    app.dispatch(Action::Ask(request(3, Ban)));
    let (_, screen) = draw(&app, 60, 14);
    for label in [
        "Ban Member",
        "User ID 3",
        "Server ID 1",
        "keep message history",
        "Yes",
        "No",
    ] {
        assert!(screen.contains(label), "missing {label}\n{screen}");
    }
    assert!(key(&mut app, Enter).is_empty());
    let mut transfer = request(3, ModerationKind::Move(ChannelId::new(109)));
    transfer.target.channel = Some(mock::VOICE);
    app.dispatch(Action::Ask(transfer));
    let (_, screen) = draw(&app, 60, 14);
    for label in ["User ID 3", "Town Hall", "109"] {
        assert!(screen.contains(label), "{screen}");
    }
    app.guilds.get_mut(&gid).unwrap().voice.remove(&user);
    assert!(key(&mut app, Char('y')).is_empty());
}

#[test]
fn deletion_confirmation_cannot_be_retargeted_by_an_incoming_message() {
    let mut app = mock::demo();
    let last = app.chat().unwrap().current().unwrap().id;
    key(&mut app, Delete);
    let other = mock::message(
        mock::GENERAL,
        999,
        User::unnamed(UserId::new(900)),
        "another synthetic message".into(),
    );
    app.observe(discord_tui::app::AppEvent::Incoming(other));
    let out = key(&mut app, Char('Y'));
    assert!(
        matches!(out.as_slice(),[Effect::Discord(Command::Moderate(req))] if req.kind==ModerationKind::Delete(last))
    );
}

#[test]
fn submitting_a_live_edit_rechecks_the_bound_message() {
    let mut app = mock::demo();
    let id = MessageId::new(5);
    app.rooms.get_mut(&mock::GENERAL).unwrap().permissions =
        Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES;
    app.dispatch(Action::EditOwn(id));
    assert_eq!(app.chat().unwrap().draft.edit, Some(id));
    app.chats
        .get_mut(&mock::GENERAL)
        .unwrap()
        .messages
        .get_mut(&id)
        .unwrap()
        .author
        .id = UserId::new(3);
    assert!(app.dispatch(Action::Send).is_empty());
}
