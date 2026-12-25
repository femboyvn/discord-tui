mod common;
use common::*;
use crossterm::event::{KeyCode, KeyCode::*, MouseButton, MouseEventKind};
use discord_tui::{
    app::{Command, Effect, Focus, NavRow},
    mock,
    models::*,
    ui::{Control, Hit},
};

#[test]
fn focus_and_collapsible_navigation_work_with_both_inputs() {
    let mut app = mock::demo();
    key(&mut app, Tab);
    assert_eq!(app.focus, Focus::Members);
    key(&mut app, BackTab);
    assert_eq!(app.focus, Focus::Chat);
    let category = Hit::Nav(NavRow::Room(ChannelId::new(130)));
    click(&mut app, category.clone(), MouseButton::Left);
    assert!(!app.nav_rows().contains(&NavRow::Room(mock::GENERAL)));
    click(&mut app, category, MouseButton::Left);
    click(
        &mut app,
        Hit::Nav(NavRow::Room(ChannelId::new(102))),
        MouseButton::Left,
    );
    assert_eq!(app.channel, Some(ChannelId::new(102)));
    let old_selection = app.channel;
    let (view, _) = draw(&app, 120, 32);
    mouse(&mut app, &view, 110, 10, MouseEventKind::ScrollDown);
    assert_eq!(app.channel, old_selection);
    assert!(app.member_index > 1);
    ctrl(&mut app, 'b');
    ctrl(&mut app, 'u');
    let (_, text) = draw(&app, 100, 22);
    assert!(!text.contains("Northstar Lab"));
    assert!(!text.contains("MEMBERS"));
}

#[test]
fn shortcuts_are_literal_while_composing_and_unicode_edits_are_per_conversation() {
    let mut app = mock::demo();
    key(&mut app, Char('i'));
    type_text(&mut app, "mjrkié");
    key(&mut app, Left);
    key(&mut app, Backspace);
    ctrl(&mut app, 'j');
    assert_eq!(app.chat().unwrap().draft.text, "mjrk\né");
    assert!(app.dialog.is_none());
    key(&mut app, Esc);
    click(
        &mut app,
        Hit::Nav(NavRow::Room(ChannelId::new(102))),
        MouseButton::Left,
    );
    assert_eq!(app.chat().unwrap().draft.text, "");
    ctrl(&mut app, 'k');
    type_text(&mut app, "Northstar general");
    key(&mut app, Enter);
    assert_eq!(app.channel, Some(mock::GENERAL));
    assert_eq!(app.chat().unwrap().draft.text, "mjrk\né");
}

#[test]
fn search_selects_loaded_message_and_reply_carries_the_same_id() {
    let mut app = mock::demo();
    ctrl(&mut app, 'f');
    type_text(&mut app, "preview");
    key(&mut app, Enter);
    assert_eq!(app.chat().unwrap().selected, Some(MessageId::new(2)));
    key(&mut app, Char('r'));
    type_text(&mut app, "looks good");
    let out = key(&mut app, Enter);
    assert!(
        matches!(out.as_slice(),[Effect::Discord(Command::Send{channel,draft,..})] if *channel==mock::GENERAL && draft.reply==Some(MessageId::new(2)) && draft.text=="looks good")
    );
}

#[test]
fn confirmation_defaults_to_no_and_only_submits_once() {
    let mut app = mock::demo();
    for cancel in [Enter, Esc, Char('n')] {
        key(&mut app, Delete);
        let (_, screen) = draw(&app, 95, 23);
        assert!(
            screen.contains("Delete Message") && screen.contains("No") && screen.contains("Yes"),
            "{screen}"
        );
        assert!(key(&mut app, cancel).is_empty());
        assert!(app.dialog.is_none());
    }
    key(&mut app, Delete);
    key(&mut app, KeyCode::Left);
    let out = key(&mut app, Enter);
    assert!(matches!(
        out.as_slice(),
        [Effect::Discord(Command::Moderate(_))]
    ));
    assert!(key(&mut app, Char('Y')).is_empty());
}

#[test]
fn right_click_binds_a_member_and_the_backdrop_does_not_click_through() {
    let mut app = mock::demo();
    click(&mut app, Hit::Member(UserId::new(3)), MouseButton::Right);
    let (view, text) = draw(&app, 120, 34);
    assert!(
        text.contains("View Profile") && text.contains("Ban Member"),
        "{text}"
    );
    mouse(
        &mut app,
        &view,
        2,
        1,
        MouseEventKind::Down(MouseButton::Left),
    );
    assert!(app.dialog.is_none());
    assert_eq!(app.guild, Some(GuildId::new(1)));
    click(&mut app, Hit::Control(Control::Help), MouseButton::Left);
    assert!(draw(&app, 60, 16).1.contains("Shortcuts"));
}

#[test]
fn page_down_can_reveal_the_end_of_an_oversized_message() {
    use crossterm::event::{Event, KeyEvent, KeyModifiers};
    let mut app = mock::demo();
    let msg = app
        .chats
        .get_mut(&mock::GENERAL)
        .unwrap()
        .messages
        .last_entry()
        .unwrap()
        .into_mut();
    msg.body = format!("{}last-visible-line", "middle\n".repeat(34));
    let mut found = false;
    for _ in 0..12 {
        let (v, s) = draw(&app, 65, 17);
        if s.contains("last-visible-line") {
            found = true;
            break;
        }
        discord_tui::input::handle(
            &mut app,
            &v,
            Event::Key(KeyEvent::new(PageDown, KeyModifiers::NONE)),
        );
    }
    assert!(found);
}

#[test]
fn long_remote_roles_and_many_lines_cannot_overflow_a_profile() {
    use discord_tui::app::Action;
    let mut app = mock::demo();
    let guild = app.guild.unwrap();
    app.guilds
        .get_mut(&guild)
        .unwrap()
        .roles
        .get_mut(&RoleId::new(14))
        .unwrap()
        .name = "Team\n".repeat(20);
    app.dispatch(Action::Profile(UserId::new(3)));
    let (_, screen) = draw(&app, 60, 14);
    assert!(
        screen.contains("ID 3") && screen.contains("Copy User ID"),
        "{screen}"
    );
}

#[test]
fn confirmation_does_not_treat_a_repeated_enter_or_paste_as_consent() {
    use crossterm::event::{Event, KeyEvent, KeyEventKind, KeyModifiers};
    let mut app = mock::demo();
    key(&mut app, Delete);
    key(&mut app, Left);
    let repeat = Event::Key(KeyEvent::new_with_kind(
        Enter,
        KeyModifiers::NONE,
        KeyEventKind::Repeat,
    ));
    for e in [repeat, Event::Paste("y".into())] {
        assert!(discord_tui::input::handle(&mut app, &Default::default(), e).is_empty());
        assert!(app.dialog.is_some());
    }
    assert!(key(&mut app, Esc).is_empty());
}

#[test]
fn general_settings_apply_visually_and_only_save_explicitly_in_live_mode() {
    use discord_tui::app::{Action, Dialog};
    use discord_tui::config::InputMode;
    use discord_tui::storage::StorageCommand;
    let mut app = mock::demo();
    let index = |app: &discord_tui::app::AppState, name: &str| {
        let Some(Dialog::List { items, .. }) = &app.dialog else {
            panic!("expected settings")
        };
        items
            .iter()
            .position(|i| i.label.starts_with(name))
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    key(&mut app, F(2));
    let clock = index(&app, "Clock");
    assert!(click(&mut app, Hit::Option(clock), MouseButton::Left).is_empty());
    assert_eq!(app.config.ui.time_format, "12h");
    let group = index(&app, "Group messages");
    assert!(app.dispatch(Action::Choose(group)).is_empty());
    assert!(!app.config.chat.group_messages);
    key(&mut app, Esc);
    assert!(draw(&app, 120, 34).1.contains("10:26 AM"));
    key(&mut app, F(2));
    let save = index(&app, "Save");
    assert!(app.dispatch(Action::Choose(save)).is_empty());
    app.demo = false;
    app.config.voice.input_mode = InputMode::OpenMicrophone;
    app.config.voice.start_muted = false;
    app.voice_disabled = true;
    key(&mut app, F(2));
    let voice = index(&app, "Voice & Audio");
    let Some(Dialog::List { items, .. }) = &app.dialog else {
        unreachable!()
    };
    assert!(!items[voice].enabled);
    let timestamps = index(&app, "Show timestamps");
    assert!(app.dispatch(Action::Choose(timestamps)).is_empty());
    let save = index(&app, "Save");
    let effects = app.dispatch(Action::Choose(save));
    let [Effect::Storage(StorageCommand::Save(config))] = effects.as_slice() else {
        panic!("expected a single config save")
    };
    assert!(!config.chat.show_timestamps);
    assert!(config.voice.enabled);
    assert!(config.voice.start_muted && config.voice.input_mode == InputMode::PushToTalk);
    assert!(!draw(&app, 120, 34).1.contains("10:26"));
}

#[test]
fn forum_and_media_post_lists_work_in_compact_chat_with_no_sidebar() {
    use discord_tui::app::{Action, AppEvent};
    for (parent, child, name) in [(104, 105, "New website"), (106, 107, "Field trip")] {
        let mut app = mock::demo();
        app.compact = true;
        let parent = ChannelId::new(parent);
        let child = ChannelId::new(child);
        let mut next = app.rooms[&child].clone();
        next.id = ChannelId::new(2026);
        next.name = "Newer post".into();
        app.observe(AppEvent::ThreadChanged(next));
        app.dispatch(Action::Open(parent));
        let (view, text) = draw(&app, 60, 14);
        assert!(
            text.contains(name) && text.contains("Newer post") && text.contains("Archives"),
            "{text}"
        );
        key(&mut app, Down);
        key(&mut app, Enter);
        assert_eq!(app.channel, Some(child));
        app.dispatch(Action::Open(parent));
        let y = text.lines().position(|l| l.contains(name)).unwrap() as u16;
        mouse(
            &mut app,
            &view,
            4,
            y,
            MouseEventKind::Down(MouseButton::Left),
        );
        assert_eq!(app.channel, Some(child));
        app.dispatch(Action::Open(parent));
        ctrl(&mut app, 'f');
        type_text(&mut app, "Newer");
        key(&mut app, Enter);
        assert_eq!(app.channel, Some(ChannelId::new(2026)));
    }
}

#[test]
fn text_only_mode_opens_voice_channel_chat_and_hides_inactive_call_controls() {
    let mut app = mock::demo();
    app.voice_disabled = true;
    click(
        &mut app,
        Hit::Nav(NavRow::Room(mock::VOICE)),
        MouseButton::Left,
    );
    assert_eq!(app.channel, Some(mock::VOICE));
    assert!(app.call.channel.is_none());
    for w in [60, 120] {
        let (v, text) = draw(&app, w, 25);
        assert!(text.contains("Message ♪Lounge"), "{text}");
        for control in [
            Control::Join,
            Control::Mute,
            Control::Talk,
            Control::Disconnect,
            Control::Deafen,
        ] {
            assert!(
                !v.regions
                    .iter()
                    .any(|(_, h)| matches!(h, Hit::Control(c) if *c==control))
            );
        }
    }
    key(&mut app, Char('i'));
    type_text(&mut app, "still here");
    assert!(matches!(
        key(&mut app, Enter).as_slice(),
        [Effect::Discord(Command::Send { .. })]
    ));
}

#[test]
fn a_tall_composer_does_not_hide_the_body_of_a_reply_at_minimum_size() {
    let mut app = mock::demo();
    let timeline = app.chats.get_mut(&mock::GENERAL).unwrap();
    let msg = timeline.messages.last_entry().unwrap().into_mut();
    msg.reply = Some("A previous message".into());
    msg.body = "Keep me in view".into();
    timeline.draft.text = "1\n2\n3\n4\n5".into();
    timeline.draft.cursor = 9;
    app.focus = Focus::Composer;
    let screen = draw(&app, 60, 14).1;
    assert!(screen.contains("Keep me in view"), "{screen}");
}

#[test]
fn resize_notice_cannot_confirm_an_invisible_prompt_or_send_a_blind_message() {
    use crossterm::event::{Event, KeyEvent, KeyModifiers};
    use discord_tui::{app::Action, input};
    let mut app = mock::demo();
    let (view, _) = draw(&app, 59, 20);
    let press = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
    app.dispatch(Action::Delete);
    assert!(app.dialog.is_some());
    assert!(input::handle(&mut app, &view, press(Char('y'))).is_empty());
    app.dispatch(Action::Escape);
    type_text(&mut app, "ipending");
    assert!(input::handle(&mut app, &view, press(Enter)).is_empty());
    assert!(app.chat().unwrap().sending.is_none());
    input::handle(
        &mut app,
        &view,
        Event::Key(KeyEvent::new(Char('c'), KeyModifiers::CONTROL)),
    );
    assert!(app.quit);
}
