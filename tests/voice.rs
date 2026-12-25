mod common;
use common::*;
use crossterm::event::{
    Event, KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use discord_tui::{
    app::*,
    config::InputMode,
    input, mock,
    models::*,
    ui::{Control, Hit, View},
    voice::{Capabilities, VoiceCommand, VoiceEvent},
};

fn call() -> AppState {
    let mut app = mock::demo();
    app.capabilities = Capabilities {
        keyboard: true,
        mouse: true,
        focus: true,
    };
    let out = app.dispatch(Action::Voice(VoiceAction::Join(mock::VOICE)));
    assert!(matches!(
        out.as_slice(),
        [Effect::Voice(VoiceCommand::Join { .. })]
    ));
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session: app.call.session,
        microphone: true,
    }));
    assert!(app.call.connected);
    assert!(!app.call.unmuted && !app.call.transmitting && app.call.gate.ticket().is_none());
    key(&mut app, F(5));
    app
}

fn release(app: &mut AppState) {
    input::handle(
        app,
        &View::default(),
        Event::Key(KeyEvent::new_with_kind(
            F(8),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
    );
}

#[test]
fn only_an_observed_f8_release_enables_keyboard_talk() {
    let mut app = call();
    app.capabilities.keyboard = false;
    input::handle(
        &mut app,
        &View::default(),
        Event::Key(KeyEvent::new_with_kind(
            F(5),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
    );
    assert!(!app.can_hold(Hold::Key));
    key(&mut app, F(8));
    assert!(app.call.gate.ticket().is_none());
    release(&mut app);
    assert!(app.can_hold(Hold::Key));
    assert!(app.call.gate.ticket().is_none());
    key(&mut app, F(8));
    assert!(app.call.gate.ticket().is_some());
    release(&mut app);
    assert!(app.call.gate.ticket().is_none());
}

#[test]
fn ptt_stops_in_dialog_and_cannot_restart_from_auto_repeat() {
    let mut app = call();
    key(&mut app, F(8));
    assert!(app.call.transmitting && app.call.gate.ticket().is_some());
    key(&mut app, F(1));
    release(&mut app);
    assert!(!app.call.transmitting && app.call.gate.ticket().is_none());
    key(&mut app, Esc);
    input::handle(
        &mut app,
        &View::default(),
        Event::Key(KeyEvent::new_with_kind(
            F(8),
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        )),
    );
    assert!(!app.call.transmitting);
}

#[test]
fn focus_loss_mute_deafen_disconnect_and_device_failures_close_the_actual_gate() {
    for reason in 0..7 {
        let mut app = call();
        key(&mut app, F(8));
        let gate = app.call.gate.clone();
        assert!(gate.ticket().is_some());
        match reason {
            0 => {
                input::handle(&mut app, &View::default(), Event::FocusLost);
            }
            1 => {
                key(&mut app, F(5));
            }
            2 => {
                key(&mut app, F(6));
            }
            3 => {
                key(&mut app, F(7));
            }
            4 => {
                app.observe(AppEvent::Connected(false));
            }
            5 => {
                app.observe(AppEvent::Voice(VoiceEvent::Interrupted {
                    session: app.call.session,
                    reason: "Device failed",
                }));
            }
            _ => {
                key(&mut app, Char('i'));
                ctrl(&mut app, 'c');
            }
        }
        assert!(
            !app.call.transmitting && gate.ticket().is_none(),
            "reason {reason}"
        );
        release(&mut app);
        assert!(gate.ticket().is_none());
    }
}

#[test]
fn no_assumed_release_or_focus_support() {
    let mut app = call();
    app.capabilities.keyboard = false;
    key(&mut app, F(8));
    assert!(!app.call.transmitting);
    app.capabilities.mouse = false;
    click(&mut app, Hit::Control(Control::Talk), MouseButton::Left);
    assert!(!app.call.transmitting);
    app.capabilities.keyboard = true;
    app.capabilities.focus = false;
    key(&mut app, F(8));
    assert!(!app.call.transmitting);
}

#[test]
fn compact_mouse_hold_survives_text_navigation_and_stops_on_release_anywhere() {
    let mut app = call();
    let (view, _) = draw(&app, 60, 17);
    let r = view
        .regions
        .iter()
        .find(|(_, hit)| *hit == Hit::Control(Control::Talk))
        .unwrap()
        .0;
    mouse(
        &mut app,
        &view,
        r.x,
        r.y,
        MouseEventKind::Down(MouseButton::Left),
    );
    assert!(app.call.transmitting);
    app.dispatch(Action::Open(ChannelId::new(201)));
    assert!(app.call.transmitting);
    assert_eq!(app.call.channel, Some(mock::VOICE));
    key(&mut app, F(9));
    mouse(&mut app, &view, 0, 0, MouseEventKind::Up(MouseButton::Left));
    assert!(!app.call.transmitting);
}

#[test]
fn new_call_and_stale_callbacks_cannot_reopen_old_microphone() {
    let mut app = call();
    key(&mut app, F(8));
    let old = app.call.gate.clone();
    let previous = app.call.session;
    app.dispatch(Action::Voice(VoiceAction::Join(ChannelId::new(208))));
    assert!(old.ticket().is_none());
    assert_eq!(app.call.channel, Some(ChannelId::new(208)));
    assert!(!app.call.connected && !app.call.unmuted);
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session: previous,
        microphone: true,
    }));
    assert!(!app.call.connected);
    assert!(app.call.gate.ticket().is_none());
}

#[test]
fn stage_is_listen_only_until_gateway_grants_speaker_status() {
    let mut app = call();
    let stage = ChannelId::new(109);
    app.dispatch(Action::Voice(VoiceAction::Join(stage)));
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session: app.call.session,
        microphone: true,
    }));
    key(&mut app, F(5));
    key(&mut app, F(8));
    assert!(!app.call.transmitting);
    let mut me = Participant {
        channel: stage,
        muted: false,
        deaf: false,
        server_mute: false,
        server_deaf: false,
        suppressed: false,
    };
    app.observe(AppEvent::Participant(GuildId::new(1), mock::BOT, Some(me)));
    key(&mut app, F(5));
    key(&mut app, F(8));
    assert!(app.call.transmitting);
    me.suppressed = true;
    app.observe(AppEvent::Participant(GuildId::new(1), mock::BOT, Some(me)));
    assert!(!app.call.transmitting && app.call.gate.ticket().is_none());
}

#[test]
fn launch_and_rejoin_always_require_an_explicit_unmute() {
    let mut app = mock::demo();
    app.config.voice.start_muted = false;
    app.config.voice.input_mode = InputMode::OpenMicrophone;
    app.dispatch(Action::Voice(VoiceAction::Join(mock::VOICE)));
    assert!(matches!(app.call.mode, InputMode::PushToTalk));
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session: app.call.session,
        microphone: true,
    }));
    key(&mut app, F(8));
    assert!(!app.call.transmitting && !app.call.unmuted);
    key(&mut app, F(7));
    app.config.voice.enabled = false;
    assert!(
        app.dispatch(Action::Voice(VoiceAction::Join(mock::VOICE)))
            .is_empty()
    );
    assert!(app.call.channel.is_none());
}

#[test]
fn permission_updates_and_channel_deletion_end_media_even_while_browsing() {
    let mut app = call();
    key(&mut app, F(8));
    app.dispatch(Action::Open(ChannelId::new(201)));
    let id = GuildId::new(1);
    let g = app.guilds.remove(&id).unwrap();
    app.rooms
        .get_mut(&mock::VOICE)
        .unwrap()
        .permissions
        .remove(Permissions::SPEAK);
    let rooms = app
        .rooms
        .values()
        .filter(|r| r.guild == Some(id))
        .cloned()
        .collect();
    let effects = app.observe(AppEvent::Catalog(Box::new(g), rooms));
    assert!(app.call.gate.ticket().is_none() && !app.call.unmuted);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Voice(VoiceCommand::Sync { .. })))
    );
    let effects = app.observe(AppEvent::RoomRemoved(mock::VOICE));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Voice(VoiceCommand::Leave)))
    );
    assert!(app.call.channel.is_none());
}

#[test]
fn real_button_release_and_focus_events_enable_only_the_mouse() {
    let mut app = mock::demo();
    assert!(!app.can_hold(Hold::Mouse));
    mouse(
        &mut app,
        &View::default(),
        1,
        1,
        MouseEventKind::Up(MouseButton::Left),
    );
    input::handle(&mut app, &View::default(), Event::FocusLost);
    assert!(!app.can_hold(Hold::Mouse));
    input::handle(&mut app, &View::default(), Event::FocusGained);
    assert!(app.can_hold(Hold::Mouse));
    assert!(!app.can_hold(Hold::Key));
}

fn perform(app: &mut AppState, action: VoiceAction) {
    for effect in app.dispatch(Action::Voice(action)) {
        if let Effect::Voice(cmd) = effect {
            for event in mock::voice(app, cmd) {
                app.observe(event);
            }
        }
    }
}

#[test]
fn offline_voice_moves_the_bot_between_rooms_and_leaves_without_hardware() {
    let mut app = mock::demo();
    app.capabilities.focus = true;
    perform(&mut app, VoiceAction::Join(mock::VOICE));
    assert!(app.call.connected);
    assert!(app.server().unwrap().voice[&mock::BOT].muted);
    perform(&mut app, VoiceAction::Mute);
    assert!(!app.server().unwrap().voice[&mock::BOT].muted);
    perform(&mut app, VoiceAction::Join(ChannelId::new(208)));
    assert!(!app.guilds[&GuildId::new(1)].voice.contains_key(&mock::BOT));
    assert!(app.server().unwrap().voice[&mock::BOT].muted);
    perform(&mut app, VoiceAction::Disconnect);
    assert!(
        app.guilds
            .values()
            .all(|g| !g.voice.contains_key(&mock::BOT))
    );
}

#[test]
fn saving_the_same_settings_offers_a_muted_microphone_retry() {
    let mut app = call();
    let session = app.call.session;
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session,
        microphone: false,
    }));
    assert!(app.status.contains("F9"));
    assert!(!app.call.unmuted && app.call.connected && !app.can_speak());
    key(&mut app, F(9));
    let actions = app.dispatch(Action::Choose(7));
    assert!(actions.iter().any(|e| matches!(
        e, Effect::Voice(VoiceCommand::Configure { session: id, settings })
            if *id == session && settings.input_device == "default"
    )));
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session,
        microphone: true,
    }));
    key(&mut app, F(8));
    assert!(app.can_speak() && !app.call.unmuted && app.call.gate.ticket().is_none());
}

#[test]
fn voice_settings_are_usable_at_minimum_size_and_cancel_discards_changes() {
    let mut app = call();
    key(&mut app, F(8));
    perform(&mut app, VoiceAction::Settings);
    assert!(!app.call.unmuted && app.call.gate.ticket().is_none());
    for (w, h) in [(60, 14), (89, 26), (120, 38)] {
        let (view, screen) = draw(&app, w, h);
        for label in [
            "Voice & Audio",
            "Input device",
            "Output volume",
            "Push to Talk",
            "Test microphone",
            "Save",
            "Back",
        ] {
            assert!(
                screen.contains(label),
                "missing {label} at {w}x{h}\n{screen}"
            );
        }
        assert!(
            view.regions
                .iter()
                .any(|(_, hit)| *hit == Hit::Slider(1, 0))
        );
        assert!(
            view.regions
                .iter()
                .any(|(_, hit)| *hit == Hit::Slider(3, 100))
        );
    }
    key(&mut app, Right);
    assert!(draw(&app, 120, 30).1.contains("Demo microphone"));
    click(&mut app, Hit::Slider(1, 0), MouseButton::Left);
    click(&mut app, Hit::Slider(3, 100), MouseButton::Left);
    key(&mut app, Esc);
    assert_eq!(app.config.voice.input_volume, 0.7);
    assert_eq!(app.config.voice.output_volume, 0.85);
    assert_eq!(app.config.voice.input_device, "default");
}

#[test]
fn explicit_open_mic_is_muted_until_unmute_and_loses_permission_on_focus_loss() {
    let mut app = call();
    perform(&mut app, VoiceAction::Settings);
    app.dispatch(Action::Choose(4));
    app.dispatch(Action::Adjust(1, 30));
    app.dispatch(Action::Adjust(3, 75));
    let effects = app.dispatch(Action::Choose(7));
    assert!(!effects.iter().any(|e| matches!(e, Effect::Storage(_))));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Voice(VoiceCommand::Configure { .. })))
    );
    assert_eq!(app.config.voice.input_volume, 0.3);
    assert_eq!(app.config.voice.output_volume, 0.75);
    assert!(app.dialog.is_none());
    assert!(matches!(app.call.mode, InputMode::OpenMicrophone));
    assert!(!app.call.transmitting && app.call.gate.ticket().is_none());
    key(&mut app, F(5));
    assert!(app.call.transmitting && app.call.gate.ticket().is_some());
    input::handle(&mut app, &View::default(), Event::FocusLost);
    input::handle(&mut app, &View::default(), Event::FocusGained);
    assert!(!app.call.transmitting && app.call.gate.ticket().is_none());
}

#[test]
fn local_microphone_test_cannot_transmit_and_stops_on_dismissal_or_focus_loss() {
    for closed in [
        Action::Back,
        Action::Escape,
        Action::Focused(false),
        Action::Choose(7),
    ] {
        let mut app = call();
        perform(&mut app, VoiceAction::Settings);
        app.dispatch(Action::Choose(0));
        let effects = app.dispatch(Action::Choose(5));
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Voice(VoiceCommand::Test {
                settings: Some(_),
                ..
            })
        )));
        key(&mut app, F(5));
        key(&mut app, F(8));
        assert!(app.call.gate.ticket().is_none() && !app.call.unmuted);
        let effects = app.dispatch(closed);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Voice(VoiceCommand::Test { settings: None, .. })))
        );
    }
}

#[test]
fn change_only_the_selected_participants_volume() {
    let mut app = call();
    let user = UserId::new(3);
    perform(&mut app, VoiceAction::Volume(user));
    assert!(draw(&app, 60, 14).1.contains("Playback volume"));
    let effects = click(&mut app, Hit::Slider(0, 200), MouseButton::Left);
    assert!(
        matches!(effects.as_slice(),[Effect::Voice(VoiceCommand::Volume{user:id,value:200,..})] if *id==user)
    );
    let effects = key(&mut app, Left);
    assert!(
        matches!(effects.as_slice(),[Effect::Voice(VoiceCommand::Volume{user:id,value:195,..})] if *id==user)
    );
    assert_eq!(app.config.voice.output_volume, 0.85);
}

#[test]
fn active_call_identifies_the_server_when_browsing_another_lounge() {
    let mut app = call();
    app.dispatch(Action::Open(ChannelId::new(208)));
    assert_eq!(app.room().unwrap().name, "Lounge");
    assert_eq!(app.server().unwrap().name, "Design Club");
    key(&mut app, F(8));
    for (w, h) in [(60, 14), (89, 22), (90, 14), (119, 27), (120, 34)] {
        let (view, screen) = draw(&app, w, h);
        assert!(
            screen.contains("Northstar Lab"),
            "no call server at {w}x{h}"
        );
        assert!(screen.contains("Design Club"), "no chat server at {w}x{h}");
        assert!(
            screen.matches("Lounge").count() >= 2,
            "no call room at {w}x{h}"
        );
        assert!(screen.contains("Speaking"));
        for button in [Control::Talk, Control::Disconnect, Control::VoiceSettings] {
            let expected = Hit::Control(button);
            assert!(
                view.regions
                    .iter()
                    .any(|(r, hit)| !r.is_empty() && *hit == expected)
            );
        }
    }
}

#[test]
fn indicators_explain_disabled_controls_and_report_gateway_latency_accurately() {
    let mut app = mock::demo();
    perform(&mut app, VoiceAction::Join(mock::VOICE));
    let panel = draw(&app, 120, 36).1;
    assert!(panel.contains("GW 42ms"), "{panel}");
    assert!(panel.contains("Check focus"), "{panel}");
    assert!(!panel.contains("Hold to Talk"));
    app.capabilities.focus = true;
    assert!(draw(&app, 120, 36).1.contains("Click to enable"));
    app.capabilities.mouse = true;
    assert!(draw(&app, 120, 36).1.contains("Hold to Talk"));
    assert!(!draw(&app, 60, 14).1.contains("F8 Talk"));
}

#[test]
fn interrupted_voice_and_resume_never_reenable_an_old_press() {
    let mut app = call();
    let session = app.call.session;
    key(&mut app, F(8));
    assert!(app.call.gate.ticket().is_some());
    let effects = app.observe(AppEvent::Connected(false));
    assert!(effects.iter().any(|e|matches!(e,Effect::Voice(VoiceCommand::Sync{controls,..}) if controls.muted && controls.ticket.is_none())));
    app.observe(AppEvent::Voice(VoiceEvent::Interrupted {
        session,
        reason: "Interrupted",
    }));
    app.observe(AppEvent::Connected(true));
    app.observe(AppEvent::Voice(VoiceEvent::Ready {
        session,
        microphone: true,
    }));
    assert!(!app.call.unmuted && app.call.gate.ticket().is_none());
    key(&mut app, F(8));
    assert!(app.call.gate.ticket().is_none());
    app.dispatch(Action::Open(ChannelId::new(201)));
    type_text(&mut app, "iNetwork recovered");
    assert_eq!(app.chat().unwrap().draft.text, "Network recovered");
}

#[test]
fn resize_notice_closes_open_gate_and_only_allows_safe_controls() {
    let mut app = call();
    key(&mut app, F(8));
    assert!(app.call.transmitting);
    let (view, _) = draw(&app, 120, 35);
    input::handle(&mut app, &view, Event::Resize(59, 20));
    assert!(app.call.gate.ticket().is_none() && !app.call.unmuted);
    let (tiny, _) = draw(&app, 59, 20);
    for code in [F(5), F(8)] {
        input::handle(
            &mut app,
            &tiny,
            Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
        );
    }
    assert!(app.call.gate.ticket().is_none() && !app.call.unmuted);
    input::handle(
        &mut app,
        &tiny,
        Event::Key(KeyEvent::new(F(7), KeyModifiers::NONE)),
    );
    assert!(app.call.channel.is_none());
}
