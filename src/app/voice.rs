use super::*;
use crate::{
    config::InputMode,
    models::*,
    voice::{Controls, VoiceCommand as Cmd, VoiceEvent},
};

impl AppState {
    pub fn speaking(&self, user: UserId) -> bool {
        self.guild == self.call.guild
            && self.call.connected
            && (self.call.speaking.contains(&user)
                || self.call.transmitting && self.me.as_ref().is_some_and(|me| me.id == user))
    }

    pub fn can_speak(&self) -> bool {
        let Some(room) = self.call.channel.and_then(|id| self.rooms.get(&id)) else {
            return false;
        };
        let Some(me) = self.me.as_ref() else {
            return false;
        };
        let Some(g) = room.guild.and_then(|id| self.guilds.get(&id)) else {
            return false;
        };
        let state = g.voice.get(&me.id).filter(|v| v.channel == room.id);
        self.connected
            && self.call.connected
            && self.call.microphone
            && room
                .permissions
                .contains(Permissions::CONNECT | Permissions::SPEAK)
            && !state.is_some_and(|v| v.server_mute || v.server_deaf || v.suppressed)
            && (room.kind != Kind::Stage || state.is_some())
    }

    pub fn can_hold(&self, source: Hold) -> bool {
        self.focused
            && self.capabilities.focus
            && self.call.mode == InputMode::PushToTalk
            && match source {
                Hold::Key => self.capabilities.keyboard,
                Hold::Mouse => self.capabilities.mouse && self.config.ui.mouse,
            }
    }

    pub(super) fn sync(&self) -> Effect {
        Effect::Voice(Cmd::Sync {
            session: self.call.session,
            controls: Controls {
                muted: !self.call.unmuted,
                deaf: self.call.deaf,
                ticket: self.call.gate.ticket(),
            },
        })
    }

    pub(super) fn silence(&mut self, mute: bool) {
        self.call.gate.stop();
        self.call.held = None;
        self.call.transmitting = false;
        if mute {
            self.call.unmuted = false;
        }
    }

    pub(super) fn focus_changed(&mut self, focused: bool) -> Vec<Effect> {
        self.focused = focused;
        if !focused {
            self.capabilities.focus = true;
            self.silence(true);
            let mut out = vec![];
            self.stop_test(&mut out);
            if self.call.channel.is_some() {
                out.push(self.sync());
            }
            return out;
        }
        vec![]
    }

    /// A terminal that cannot show the controls cannot show consent or
    /// microphone state either. Keep the draft and require a fresh unmute.
    pub fn suspend_controls(&mut self) -> Vec<Effect> {
        if matches!(self.dialog, Some(Dialog::Confirm { .. })) {
            self.dialog = None;
        }
        let mut out = vec![];
        self.stop_test(&mut out);
        if self.call.unmuted || self.call.transmitting {
            self.silence(true);
            out.push(self.sync());
        }
        out
    }

    pub(super) fn hold(&mut self, source: Hold, pressed: bool) -> Vec<Effect> {
        if !pressed {
            if self.call.held == Some(source) {
                self.silence(false);
                return vec![self.sync()];
            }
            return vec![];
        }
        if !self.can_hold(source) {
            self.status = if !self.capabilities.focus {
                "Switch focus away and back"
            } else if source == Hold::Key && !self.capabilities.keyboard {
                "Hold unavailable · tap F8 once"
            } else {
                "Hold unavailable · check release support and input mode"
            }
            .into();
        } else if self.call.held.is_none()
            && self.can_speak()
            && self.call.unmuted
            && !self.call.deaf
            && self.call.gate.start()
        {
            self.call.transmitting = true;
            self.call.held = Some(source);
            return vec![self.sync()];
        } else if !self.call.unmuted {
            self.status = "Muted · F5 to unmute".into();
        }
        vec![]
    }

    pub(super) fn end_call(&mut self) {
        if matches!(self.dialog, Some(Dialog::Volume { .. })) {
            self.dialog = None;
        }
        self.call.gate.fault();
        let next = self.call.session.wrapping_add(1);
        self.call = Call {
            session: next,
            ..Call::default()
        };
    }

    pub(super) fn voice(&mut self, action: VoiceAction) -> Vec<Effect> {
        if !self.voice_enabled() {
            self.status = "Voice disabled".into();
            return vec![];
        }
        match action {
            VoiceAction::Join(id) => {
                let Some(room) = self.rooms.get(&id) else {
                    return vec![];
                };
                let Some(guild) = room.guild else {
                    return vec![];
                };
                if !self.connected
                    || !room.kind.voice()
                    || !room
                        .permissions
                        .contains(Permissions::VIEW_CHANNEL | Permissions::CONNECT)
                {
                    self.status = "Cannot connect to this voice channel".into();
                    return vec![];
                }
                if self.call.channel == Some(id) {
                    return self.dispatch(Action::Open(id));
                }
                self.end_call();
                self.call.channel = Some(id);
                self.call.guild = Some(guild);
                self.status = "Connecting to voice…".into();
                let mut effects = self.dispatch(Action::Open(id));
                effects.push(Effect::Voice(Cmd::Join {
                    session: self.call.session,
                    guild,
                    channel: id,
                    gate: self.call.gate.clone(),
                    settings: self.config.voice.clone(),
                }));
                effects
            }
            VoiceAction::Disconnect => {
                if self.call.channel.is_none() {
                    return vec![];
                }
                self.end_call();
                self.status = "Voice disconnected".into();
                vec![Effect::Voice(Cmd::Leave)]
            }
            VoiceAction::Settings => self.open_settings(),
            VoiceAction::Volume(user) => self.open_volume(user),
            VoiceAction::Mute if matches!(self.dialog, Some(Dialog::Audio(_))) => vec![],
            _ if self.call.channel.is_none() => {
                self.status = "Join a voice channel first".into();
                vec![]
            }
            VoiceAction::Mute => {
                if self.call.unmuted {
                    self.silence(true);
                } else if !self.can_speak() || self.call.deaf {
                    self.status =
                        "Listen only · check microphone, deafen and Speak permission".into();
                    return vec![];
                } else if !self.focused || !self.capabilities.focus {
                    self.status = "Switch focus away and back first".into();
                    return vec![];
                } else {
                    self.call.unmuted = true;
                    if self.call.mode == InputMode::OpenMicrophone {
                        self.call.transmitting = self.call.gate.start();
                        self.call.unmuted = self.call.transmitting;
                    }
                }
                vec![self.sync()]
            }
            VoiceAction::Deafen => {
                self.call.deaf = !self.call.deaf;
                self.silence(true);
                vec![self.sync()]
            }
        }
    }

    pub(super) fn voice_event(&mut self, ev: VoiceEvent) {
        use VoiceEvent::*;
        let id = self.call.session;
        match ev {
            Devices(list) => {
                if let Some(Dialog::Audio(panel)) = &mut self.dialog {
                    panel.devices = list;
                }
            }
            TestLevel { request, value } if self.active_test == Some(request) => {
                if let Some(Dialog::Audio(panel)) = &mut self.dialog {
                    panel.test_level = value;
                    if value.is_none() {
                        panel.testing = false;
                        panel.test_failed = true;
                        self.active_test = None;
                    }
                }
            }
            Ready {
                session,
                microphone,
            } if session == id && self.call.channel.is_some() => {
                self.silence(true);
                self.call.connected = true;
                self.call.microphone = microphone;
                self.status = if microphone {
                    "Connected · muted · F5 to enable microphone"
                } else {
                    "Listen only · no microphone · F9 Save to retry"
                }
                .into();
            }
            Interrupted { session, reason } if session == id => {
                self.silence(true);
                self.call.connected = false;
                self.call.level = 0;
                self.call.speaking.clear();
                self.status = reason.into();
            }
            Left { session, reason } if session == id => {
                self.end_call();
                self.status = reason.into();
            }
            Speaking { session, users } if session == id => self.call.speaking = users,
            Level { session, value } if session == id => self.call.level = value.min(100),
            Latency { session, ms } if session == id => self.call.latency = Some(ms),
            _ => {}
        }
    }
}
