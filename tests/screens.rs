mod common;

use common::draw;
use discord_tui::{app::*, mock, models::*};
use std::{fs, path::Path};

/// Snapshots come exclusively from the synthetic offline demo.
fn snapshot(name: &str, app: &AppState, w: u16, h: u16) {
    assert!(app.demo);
    let (_, text) = draw(app, w, h);
    let actual = text
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    let actual = format!("{}\n", actual.trim_end());
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let path = dir.join(format!("{name}-{w}x{h}.txt"));
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        fs::create_dir_all(dir).unwrap();
        fs::write(&path, &actual).unwrap();
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(expected.replace("\r\n", "\n"), actual, "{}", path.display());
}

#[test]
fn responsive_screens() {
    let mut app = mock::demo();
    snapshot("resize", &app, 59, 14);
    snapshot("chat", &app, 60, 18);
    app.focus = Focus::Channels;
    snapshot("navigation", &app, 60, 22);
    app.focus = Focus::Members;
    snapshot("members", &app, 89, 24);
    app.focus = Focus::Chat;
    app.dispatch(Action::ToggleMembers);
    snapshot("collapsed", &app, 90, 27);
    app.dispatch(Action::ToggleMembers);
    snapshot("members", &app, 119, 30);
    snapshot("desktop", &app, 120, 34);
    app.dispatch(Action::Open(ChannelId::new(104)));
    snapshot("forum", &app, 60, 14);
    app.dispatch(Action::Settings);
    snapshot("settings", &app, 60, 18);
}

#[test]
fn home_moderation_and_call_controls() {
    let mut app = mock::demo();
    app.dispatch(Action::Server(None));
    snapshot("home", &app, 100, 20);
    app.dispatch(Action::Open(mock::GENERAL));
    app.dispatch(Action::Delete);
    snapshot("delete", &app, 60, 14);
    app.dispatch(Action::Escape);
    for effect in app.dispatch(Action::Voice(VoiceAction::Join(mock::VOICE))) {
        if let Effect::Voice(cmd) = effect {
            app.observe_batch(mock::voice(&app, cmd));
        }
    }
    app.dispatch(Action::Open(mock::GENERAL));
    app.capabilities.focus = true;
    app.capabilities.mouse = true;
    mock::activity(&mut app, 11);
    snapshot("voice", &app, 120, 34);
    app.dispatch(Action::Open(ChannelId::new(208)));
    snapshot("voice", &app, 60, 14);
    app.dispatch(Action::Open(mock::GENERAL));
    app.dispatch(Action::Voice(VoiceAction::Settings));
    snapshot("audio", &app, 60, 14);
}

#[test]
fn grouping_respects_new_messages_and_local_midnight() {
    let mut app = mock::demo();
    let chat = app.chats.get_mut(&mock::GENERAL).unwrap();
    chat.messages.clear();
    let user = User::unnamed(UserId::new(25));
    for (i, t) in [
        "2026-12-19T23:59:00Z",
        "2026-12-20T00:01:00Z",
        "2026-12-20T00:02:00Z",
    ]
    .into_iter()
    .enumerate()
    {
        let mut msg = mock::message(mock::GENERAL, 21 + i as u64, user.clone(), "hello".into());
        msg.time = t.parse().unwrap();
        chat.messages.insert(msg.id, msg);
    }
    chat.first_unread = Some(MessageId::new(23));
    let screen = draw(&app, 120, 33).1;
    for label in [
        "December 19",
        "December 20",
        "23:59",
        "00:01",
        "00:02",
        "NEW",
    ] {
        assert!(screen.contains(label), "{screen}");
    }
}
