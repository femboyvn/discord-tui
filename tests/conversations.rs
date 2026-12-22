mod common;
use common::*;
use crossterm::event::{KeyCode::*, MouseButton};
use discord_tui::{app::*, mock, models::*, ui::Hit};

fn msg(ch: ChannelId, id: u64, body: &str) -> Message {
    mock::message(ch, id, User::unnamed(UserId::new(20)), body.into())
}

#[test]
fn first_page_then_older_pages_are_deduplicated_without_stealing_focus() {
    let mut app = mock::demo();
    let ch = mock::GENERAL;
    app.chats.remove(&ch);
    let effects = app.dispatch(Action::Open(ch));
    assert!(
        matches!(effects.as_slice(),[Effect::Discord(Command::History{channel,before:None,limit:50,..})] if *channel==ch)
    );
    assert!(app.dispatch(Action::Open(ch)).is_empty());
    app.observe(AppEvent::Incoming(msg(ch, 30, "new")));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: vec![msg(ch, 30, "old"), msg(ch, 20, "second")],
        more: true,
    });
    assert_eq!(app.chat().unwrap().messages.len(), 2);
    assert_eq!(app.chat().unwrap().current().unwrap().body, "new");
    let effects = key(&mut app, PageUp);
    assert!(
        matches!(effects.as_slice(),[Effect::Discord(Command::History{before:Some(before),..})] if *before==MessageId::new(20))
    );
    assert!(key(&mut app, Up).is_empty());
    app.dispatch(Action::Open(ChannelId::new(102)));
    app.observe(AppEvent::Deleted(ch, MessageId::new(19)));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: vec![
            msg(ch, 20, "overlap"),
            msg(ch, 19, "removed"),
            msg(ch, 18, "older"),
        ],
        more: false,
    });
    assert_eq!(app.channel, Some(ChannelId::new(102)));
    assert_eq!(app.chats[&ch].messages.len(), 3);
    assert!(app.chats[&ch].exhausted);
}

#[test]
fn live_duplicates_do_not_inflate_unread_or_override_edits() {
    let mut app = mock::demo();
    let ch = ChannelId::new(110);
    app.observe(AppEvent::Incoming(msg(ch, 11, "line")));
    app.observe(AppEvent::Updated(msg(ch, 11, "edited")));
    app.observe(AppEvent::Incoming(msg(ch, 11, "line")));
    let timeline = &app.chats[&ch];
    assert_eq!(timeline.unread, 1);
    assert_eq!(timeline.current().unwrap().body, "edited");
    app.dispatch(Action::Open(ch));
    assert_eq!(app.chat().unwrap().unread, 0);
    key(&mut app, Up);
    app.observe(AppEvent::Incoming(msg(ch, 12, "later")));
    assert_eq!(app.chat().unwrap().unread, 1);
    key(&mut app, End);
    assert_eq!(app.chat().unwrap().unread, 0);
    assert_eq!(app.chat().unwrap().current().unwrap().body, "later");
}

fn complete(app: &mut AppState, commands: Vec<Effect>) {
    for effect in commands {
        if let Effect::Discord(cmd) = effect {
            for event in mock::respond(app, cmd) {
                app.observe(event);
            }
        }
    }
}

#[test]
fn demo_supports_send_edit_reaction_and_confirmed_delete() {
    let mut app = mock::demo();
    type_text(&mut app, "ifirst post");
    let sent = key(&mut app, Enter);
    assert!(key(&mut app, Enter).is_empty());
    complete(&mut app, sent);
    assert_eq!(app.chat().unwrap().current().unwrap().body, "first post");
    key(&mut app, Esc);
    key(&mut app, Char('e'));
    type_text(&mut app, "!");
    let edit = key(&mut app, Enter);
    complete(&mut app, edit);
    let last = app.chat().unwrap().current().unwrap();
    assert_eq!(last.body, "first post!");
    assert!(last.edited);
    key(&mut app, Esc);
    key(&mut app, Char('+'));
    let emoji = key(&mut app, Enter);
    complete(&mut app, emoji);
    let last = app.chat().unwrap().current().unwrap();
    assert!(last.reactions[0].mine);
    let id = last.id;
    key(&mut app, Delete);
    let yes = click(&mut app, Hit::Option(0), MouseButton::Left);
    complete(&mut app, yes);
    assert!(!app.chat().unwrap().messages.contains_key(&id));
}

#[test]
fn reconnect_replaces_an_inflight_page_and_ignores_the_previous_result() {
    let mut app = mock::demo();
    app.observe(AppEvent::Connected(false));
    let Effect::Discord(old) = app.observe(AppEvent::Connected(true)).remove(0) else {
        panic!("expected history")
    };
    let failure = old.failure();
    let stale = mock::respond(&app, old);
    app.observe(AppEvent::Connected(false));
    let fresh = app.observe(AppEvent::Connected(true));
    assert!(matches!(
        fresh.as_slice(),
        [Effect::Discord(Command::History { before: None, .. })]
    ));
    app.observe(failure);
    app.observe_batch(stale);
    assert_eq!(app.chat().unwrap().messages.len(), 6);
    assert!(app.status.is_empty());
    complete(&mut app, fresh);
    assert!(app.chat().unwrap().messages.is_empty());
}

#[test]
fn old_send_responses_cannot_complete_a_new_send_after_access_returns() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    type_text(&mut app, "iretry");
    let Effect::Discord(old) = key(&mut app, Enter).remove(0) else {
        panic!("expected send")
    };
    let failure = old.failure();
    let stale = mock::respond(&app, old);
    app.observe(AppEvent::GuildUnavailable(gid));
    let mut restored = mock::demo();
    let guild = restored.guilds.remove(&gid).unwrap();
    let rooms = restored
        .rooms
        .into_values()
        .filter(|r| r.guild == Some(gid))
        .collect();
    app.observe(AppEvent::GuildLoaded(Box::new(guild), rooms));
    let fresh = app.dispatch(Action::Send);
    assert!(matches!(
        fresh.as_slice(),
        [Effect::Discord(Command::Send { .. })]
    ));
    app.observe_batch(stale);
    app.observe(failure);
    assert_eq!(app.chat().unwrap().draft.text, "retry");
    assert!(app.chat().unwrap().messages.is_empty());
    assert!(app.dispatch(Action::Send).is_empty());
    complete(&mut app, fresh);
    assert!(app.chat().unwrap().draft.text.is_empty());
}

#[test]
fn older_pages_refresh_missed_edits_and_deletions_only_within_their_range() {
    let mut app = mock::demo();
    let ch = mock::GENERAL;
    app.observe(AppEvent::Connected(false));
    app.observe(AppEvent::Connected(true));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: (100..150).map(|id| msg(ch, id, "recent")).collect(),
        more: true,
    });
    app.dispatch(Action::Step(-46));
    app.observe(AppEvent::MessagePatch {
        channel: ch,
        id: MessageId::new(6),
        body: Some("newer live edit".into()),
        attachments: None,
        reactions: None,
    });
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: vec![
            msg(ch, 100, "outside the requested page"),
            msg(ch, 6, "cached edit"),
            msg(ch, 5, "edited while offline"),
            msg(ch, 3, "older"),
        ],
        more: true,
    });
    let messages = &app.chats[&ch].messages;
    assert_eq!(messages[&MessageId::new(5)].body, "edited while offline");
    assert!(!messages.contains_key(&MessageId::new(4)));
    assert!(messages.contains_key(&MessageId::new(2)));
    assert_eq!(messages[&MessageId::new(6)].body, "newer live edit");
    assert_eq!(messages[&MessageId::new(100)].body, "recent");
}

#[test]
fn partial_edits_arriving_before_the_first_page_are_merged_in_order() {
    let mut app = mock::demo();
    let ch = mock::GENERAL;
    let id = MessageId::new(50);
    app.chats.remove(&ch);
    app.dispatch(Action::Open(ch));
    for (body, attachments) in [
        (Some("live body".into()), None),
        (
            None,
            Some(vec![(
                "sample.txt".into(),
                "https://example.invalid/file".into(),
            )]),
        ),
    ] {
        app.observe(AppEvent::MessagePatch {
            channel: ch,
            id,
            body,
            attachments,
            reactions: None,
        });
    }
    app.observe(AppEvent::Reaction {
        channel: ch,
        message: id,
        emoji: Some("🧭".into()),
        add: Some(true),
        mine: true,
    });
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: vec![msg(ch, 50, "before edit")],
        more: false,
    });
    let message = &app.chats[&ch].messages[&id];
    assert_eq!(message.body, "live body");
    assert!(message.edited && message.reactions[0].mine);
    assert_eq!(message.attachments[0].0, "sample.txt");
}

#[test]
fn cursor_movement_during_send_does_not_leave_a_duplicate_ready_to_send() {
    let mut app = mock::demo();
    type_text(&mut app, "ihello");
    let sent = key(&mut app, Enter);
    key(&mut app, Left);
    complete(&mut app, sent);
    assert!(app.chat().unwrap().draft.text.is_empty());
    assert!(key(&mut app, Enter).is_empty());
}

#[test]
fn delayed_send_or_failure_does_not_erase_newer_input() {
    let mut app = mock::demo();
    type_text(&mut app, "ihello");
    let sent = key(&mut app, Enter);
    type_text(&mut app, " world");
    complete(&mut app, sent);
    assert_eq!(app.chat().unwrap().draft.text, "hello world");
    assert!(!key(&mut app, Enter).is_empty());
    app.observe(AppEvent::SendFailed(
        app.chat().unwrap().sending.as_ref().unwrap().0,
        mock::GENERAL,
    ));
    assert_eq!(app.chat().unwrap().draft.text, "hello world");
    assert!(!key(&mut app, Enter).is_empty());
}

#[test]
fn moderation_reaches_only_the_confirmed_user() {
    let mut app = mock::demo();
    let target = Target {
        guild: app.guild,
        user: UserId::new(3),
        channel: None,
    };
    app.dispatch(Action::Ask(Moderation {
        target,
        kind: ModerationKind::Ban,
    }));
    let no = click(&mut app, Hit::Option(1), MouseButton::Left);
    assert!(no.is_empty());
    app.dispatch(Action::Ask(Moderation {
        target,
        kind: ModerationKind::Ban,
    }));
    let yes = key(&mut app, Char('Y'));
    complete(&mut app, yes);
    assert!(!app.server().unwrap().members.contains_key(&target.user));
    assert_eq!(app.server().unwrap().members.len(), 17);
    assert_eq!(app.chat().unwrap().messages.len(), 6);
}

#[test]
fn oversized_paste_is_not_silently_sent_as_a_truncated_message() {
    let mut app = mock::demo();
    key(&mut app, Char('i'));
    input_paste(&mut app, "🌐".repeat(1001));
    assert!(app.chat().unwrap().draft.text.is_empty());
    assert!(app.status.contains("2000"));
    assert!(key(&mut app, Enter).is_empty());
    input_paste(&mut app, "🌐".repeat(1000));
    assert_eq!(app.chat().unwrap().draft.text.encode_utf16().count(), 2000);
    input_paste(&mut app, " extra".into());
    assert_eq!(app.chat().unwrap().draft.text.encode_utf16().count(), 2000);
}

fn input_paste(app: &mut AppState, value: String) {
    discord_tui::input::handle(
        app,
        &Default::default(),
        crossterm::event::Event::Paste(value),
    );
}

#[test]
fn stale_dm_response_does_not_open_over_another_conversation() {
    let mut app = mock::demo();
    let id = UserId::new(1234);
    let effects = app.dispatch(Action::Dm(id));
    app.dispatch(Action::Open(ChannelId::new(102)));
    complete(&mut app, effects);
    assert_eq!(app.channel, Some(ChannelId::new(102)));
    assert!(app.rooms.values().any(|r| r.recipient == Some(id)));
}

#[test]
fn context_menu_actions_stay_with_original_message_across_live_updates() {
    for label in ["Reply", "React", "Edit Message"] {
        let mut app = mock::demo();
        let original = mock::message(
            mock::GENERAL,
            31,
            app.me.clone().unwrap(),
            "original".into(),
        );
        app.observe(AppEvent::Incoming(original));
        key(&mut app, Char('m'));
        let Some(Dialog::List { items, .. }) = &app.dialog else {
            panic!("no menu")
        };
        let index = items.iter().position(|i| i.label == label).unwrap();
        app.observe(AppEvent::Incoming(msg(mock::GENERAL, 32, "newer")));
        app.dispatch(Action::Choose(index));
        let expected = MessageId::new(31);
        let draft = &app.chat().unwrap().draft;
        match label {
            "Reply" => assert_eq!(draft.reply, Some(expected)),
            "React" => assert!(
                matches!(app.dialog, Some(Dialog::List{filter:Some((Query::React(id),_)),..}) if id==expected)
            ),
            _ => assert_eq!(draft.edit, Some(expected)),
        }
    }
}

#[test]
fn deleting_a_menu_target_never_redirects_to_another_message() {
    let mut app = mock::demo();
    key(&mut app, Char('m'));
    let Some(Dialog::List { items, .. }) = &app.dialog else {
        panic!("no menu")
    };
    let index = items.iter().position(|i| i.label == "Reply").unwrap();
    app.observe(AppEvent::Deleted(mock::GENERAL, MessageId::new(6)));
    app.dispatch(Action::Choose(index));
    assert!(app.chat().unwrap().draft.reply.is_none());
}

#[test]
fn browsing_home_tracks_the_selected_recipient_when_another_dm_arrives() {
    let mut app = mock::demo();
    app.dispatch(Action::Server(None));
    assert_eq!(app.channel, Some(ChannelId::new(901)));
    key(&mut app, Down);
    let latest = ChannelId::new(905);
    app.observe(AppEvent::Incoming(msg(latest, 21, "new arrival")));
    key(&mut app, Enter);
    assert_eq!(app.channel, Some(ChannelId::new(903)));
}

#[test]
fn a_participant_join_does_not_move_a_voice_channel_selection() {
    let mut app = mock::demo();
    let stage = ChannelId::new(109);
    app.dispatch(Action::Open(stage));
    app.dispatch(Action::Focus(Focus::Channels));
    let joined = app.server().unwrap().voice[&UserId::new(3)];
    app.observe(AppEvent::Participant(
        app.guild.unwrap(),
        UserId::new(6),
        Some(joined),
    ));
    key(&mut app, Enter);
    assert_eq!(app.call.channel, Some(stage));
}

#[test]
fn a_fully_deleted_history_page_still_allows_pagination() {
    let mut app = mock::demo();
    let ch = mock::GENERAL;
    app.chats.remove(&ch);
    app.dispatch(Action::Open(ch));
    app.observe(AppEvent::Deleted(ch, MessageId::new(100)));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: vec![msg(ch, 100, "removed")],
        more: true,
    });
    assert!(app.chat().unwrap().messages.is_empty());
    let effects = key(&mut app, PageUp);
    assert!(
        matches!(effects.as_slice(), [Effect::Discord(Command::History{before:Some(id),..})] if *id==MessageId::new(100))
    );
}

#[test]
fn home_shows_shared_presence_and_places_recent_direct_messages_first() {
    let mut app = mock::demo();
    let latest = ChannelId::new(905);
    app.observe(AppEvent::Incoming(msg(latest, 21, "hello")));
    app.dispatch(Action::Server(None));
    assert_eq!(app.channel, Some(latest));
    let text = draw(&app, 100, 22).1;
    assert!(
        text.contains("◐ Ellis") && text.contains("◐ Idle"),
        "{text}"
    );
    assert!(text.contains("● Avery Chen"), "{text}");
    app.observe(AppEvent::Presence(
        GuildId::new(1),
        UserId::new(5),
        Presence::Busy,
    ));
    assert!(draw(&app, 100, 22).1.contains("⊖ Do not disturb"));
}

#[test]
fn an_unvisited_channel_keeps_one_page_but_counts_the_entire_burst() {
    let mut app = mock::demo();
    let channel = ChannelId::new(110);
    app.chats.remove(&channel);
    let burst = (101..=2_100).map(|id| AppEvent::Incoming(msg(channel, id, "incoming")));
    app.observe_batch(burst);
    let chat = &app.chats[&channel];
    assert_eq!(chat.unread, 2_000);
    assert_eq!(chat.messages.len(), 50);
    app.observe(AppEvent::Incoming(msg(channel, 102, "replayed")));
    assert_eq!(app.chats[&channel].unread, 2_000);
    let history = app.dispatch(Action::Open(channel));
    assert!(matches!(
        &history[..],
        [Effect::Discord(Command::History {
            before: None,
            limit: 50,
            ..
        })]
    ));
    assert_eq!(
        app.chat().unwrap().current().unwrap().id,
        MessageId::new(2_100)
    );
}

#[test]
fn a_missed_page_after_reconnect_is_fetched_before_the_oldest_cached_message() {
    let mut app = mock::demo();
    let ch = mock::GENERAL;
    app.observe(AppEvent::Connected(false));
    app.observe(AppEvent::Connected(true));
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: (100..150).map(|id| msg(ch, id, "missed")).collect(),
        more: true,
    });
    let effects = app.dispatch(Action::Step(-46));
    assert!(
        matches!(effects.as_slice(), [Effect::Discord(Command::History{before:Some(id),..})] if *id==MessageId::new(100))
    );
    app.observe(AppEvent::HistoryLoaded {
        request: app.chats[&ch].loading.unwrap(),
        channel: ch,
        messages: (50..100).map(|id| msg(ch, id, "older")).collect(),
        more: true,
    });
    assert_eq!(
        app.chat().unwrap().current().unwrap().id,
        MessageId::new(103)
    );
    let effects = app.dispatch(Action::Step(-51));
    assert!(
        matches!(effects.as_slice(), [Effect::Discord(Command::History{before:Some(id),..})] if *id==MessageId::new(50))
    );
}
