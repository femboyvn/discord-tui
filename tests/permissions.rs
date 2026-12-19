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
