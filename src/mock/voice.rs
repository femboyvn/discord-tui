use super::{AppState, BOT};
use crate::{
    app::AppEvent,
    models::*,
    voice::{DeviceList, VoiceCommand, VoiceEvent},
};

pub fn voice(app: &AppState, cmd: VoiceCommand) -> Vec<AppEvent> {
    let mut events = Vec::new();
    let mut leave = || {
        for guild in app.guilds.values().filter(|g| g.voice.contains_key(&BOT)) {
            events.push(AppEvent::Participant(guild.id, BOT, None));
        }
    };
    match cmd {
        VoiceCommand::Join {
            guild,
            channel,
            session,
            ..
        } => {
            leave();
            let suppressed = app
                .rooms
                .get(&channel)
                .is_some_and(|r| r.kind == Kind::Stage);
            events.push(AppEvent::Participant(
                guild,
                BOT,
                Some(Participant {
                    channel,
                    muted: true,
                    deaf: false,
                    server_mute: false,
                    server_deaf: false,
                    suppressed,
                }),
            ));
            events.push(AppEvent::Voice(VoiceEvent::Ready {
                session,
                microphone: true,
            }));
            events.push(AppEvent::Voice(VoiceEvent::Latency { session, ms: 42 }));
        }
        VoiceCommand::Leave => leave(),
        VoiceCommand::Sync { session, controls } if session == app.call.session => {
            if let Some(g) = app.call.guild.and_then(|id| app.guilds.get(&id))
                && let Some(me) = g.voice.get(&BOT)
            {
                let p = Participant {
                    muted: controls.muted,
                    deaf: controls.deaf,
                    ..*me
                };
                events.push(AppEvent::Participant(g.id, BOT, Some(p)));
            }
        }
        VoiceCommand::Devices => events.push(AppEvent::Voice(VoiceEvent::Devices(DeviceList {
            inputs: vec!["Demo microphone".into(), "USB headset".into()],
            outputs: vec!["Demo headphones".into(), "Desk speakers".into()],
        }))),
        VoiceCommand::Test {
            request,
            settings: Some(_),
        } => events.push(AppEvent::Voice(VoiceEvent::TestLevel {
            request,
            value: Some(63),
        })),
        _ => {}
    }
    events
}

pub fn activity(app: &mut AppState, tick: u64) {
    if !app.call.connected {
        return;
    }
    app.call.speaking.clear();
    if let Some(g) = app.call.guild.and_then(|gid| app.guilds.get(&gid)) {
        for (&id, v) in &g.voice {
            if Some(v.channel) == app.call.channel
                && id != BOT
                && !v.muted
                && !(tick / 8 + id.get()).is_multiple_of(3)
            {
                app.call.speaking.insert(id);
            }
        }
    }
    app.call.level = if app.call.transmitting {
        41 + ((tick * 71) % 52) as u8
    } else {
        0
    };
}
