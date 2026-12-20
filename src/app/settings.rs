use super::*;
use crate::{
    config::{InputMode, Voice},
    models::UserId,
    storage::StorageCommand,
    voice::{DeviceList, VoiceCommand as Cmd},
};

pub struct AudioSettings {
    pub draft: Voice,
    pub devices: DeviceList,
    pub index: usize,
    pub testing: bool,
    pub test_level: Option<u8>,
    pub test_failed: bool,
}

fn cycle(current: &mut String, devices: &[String], step: i32) {
    let mut options = vec!["default"];
    options.extend(
        devices
            .iter()
            .map(String::as_str)
            .filter(|s| *s != "default"),
    );
    let i = options.iter().position(|d| *d == current).unwrap_or(0);
    *current = options[(i as i32 + step).rem_euclid(options.len() as i32) as usize].to_owned();
}

impl AppState {
    pub(super) fn preferences(&mut self, setting: Option<Preference>) {
        use Preference::*;
        let ui = &mut self.config.ui;
        let chat = &mut self.config.chat;
        match setting {
            Some(Channels) => ui.show_channel_sidebar = !ui.show_channel_sidebar,
            Some(Members) => ui.show_members = !ui.show_members,
            Some(Clock) => {
                ui.time_format = if ui.time_format == "24h" {
                    "12h"
                } else {
                    "24h"
                }
                .into()
            }
            Some(Timestamps) => chat.show_timestamps = !chat.show_timestamps,
            Some(GroupMessages) => chat.group_messages = !chat.group_messages,
            None => {}
        }
        let toggle = |label: &str, value: bool, setting| {
            let state = if value { "On" } else { "Off" };
            Item::new(
                format!("{label:<25} {state}"),
                Action::TogglePreference(setting),
            )
        };
        let items = vec![
            Item::new("Voice & Audio", Action::Voice(VoiceAction::Settings))
                .when(!self.voice_disabled && self.config.voice.enabled),
            toggle("Channel sidebar", ui.show_channel_sidebar, Channels),
            toggle("Member sidebar", ui.show_members, Members),
            Item::new(
                format!("{:<25} {}", "Clock", ui.time_format),
                Action::TogglePreference(Clock),
            ),
            toggle("Show timestamps", chat.show_timestamps, Timestamps),
            toggle("Group messages", chat.group_messages, GroupMessages),
            Item::new("Keyboard shortcuts", Action::Help),
            Item::new(
                if self.demo {
                    "Save for this session"
                } else {
                    "Save preferences"
                },
                Action::SavePreferences,
            ),
        ];
        let selected = items
            .iter()
            .position(|item| matches!(item.action, Action::TogglePreference(p) if Some(p)==setting))
            .unwrap_or(0);
        self.list(
            "Settings",
            if self.demo {
                "Demo · changes last until you quit"
            } else {
                "Changes apply now · Save to keep them next time"
            },
            items,
        );
        if let Some(Dialog::List { index, .. }) = &mut self.dialog {
            *index = selected;
        }
    }

    pub(super) fn open_settings(&mut self) -> Vec<Effect> {
        let mut effects = vec![];
        if self.call.channel.is_some() {
            self.silence(true);
            effects.push(self.sync());
        }
        let mut draft = self.config.voice.clone();
        draft.start_muted = true;
        draft.input_mode = self.call.mode;
        self.dialog = Some(Dialog::Audio(Box::new(AudioSettings {
            draft,
            index: 0,
            devices: DeviceList::default(),
            testing: false,
            test_level: None,
            test_failed: false,
        })));
        effects.push(Effect::Voice(Cmd::Devices));
        effects
    }

    pub(super) fn open_volume(&mut self, user: UserId) -> Vec<Effect> {
        if self
            .call
            .guild
            .and_then(|id| self.guilds.get(&id))
            .and_then(|g| g.voice.get(&user))
            .is_some_and(|v| Some(v.channel) == self.call.channel)
            && !self.me.as_ref().is_some_and(|me| me.id == user)
        {
            self.dialog = Some(Dialog::Volume {
                user,
                name: self.name(user),
            });
        }
        vec![]
    }

    pub(super) fn stop_test(&mut self, out: &mut Vec<Effect>) {
        if let Some(Dialog::Audio(panel)) = &mut self.dialog {
            panel.testing = false;
            panel.test_level = None;
        }
        if let Some(request) = self.active_test.take() {
            out.push(Effect::Voice(Cmd::Test {
                request,
                settings: None,
            }));
        }
    }

    pub(super) fn save_config(&self) -> Vec<Effect> {
        if self.demo {
            vec![]
        } else {
            let mut config = self.config.clone();
            // Opting into an open microphone is specific to the current call.
            config.voice.input_mode = InputMode::PushToTalk;
            config.voice.start_muted = true;
            vec![Effect::Storage(StorageCommand::Save(Box::new(config)))]
        }
    }

    pub(super) fn settings_action(&mut self, action: Action) -> Vec<Effect> {
        let mut out = vec![];
        if let Some(Dialog::Volume { user, .. }) = &self.dialog {
            let user = *user;
            let current = self.call.volumes.get(&user).copied().unwrap_or(100);
            let value = match action {
                Action::Horizontal(n) => current.saturating_add_signed((n * 5) as i8).min(200),
                Action::Adjust(0, v) => v.min(200),
                Action::Choose(1) => 100,
                Action::Activate | Action::Back | Action::Escape => {
                    self.dialog = None;
                    return out;
                }
                _ => return out,
            };
            self.call.volumes.insert(user, value);
            out.push(Effect::Voice(Cmd::Volume {
                session: self.call.session,
                user,
                value,
            }));
            return out;
        }
        let Some(Dialog::Audio(mut panel)) = self.dialog.take() else {
            return out;
        };
        let mut close = false;
        let mut adjust = 1;
        let mut exact = None;
        let index = match action {
            Action::Escape | Action::Back => 8,
            Action::Choose(i) => i,
            Action::Adjust(i, v) => {
                exact = Some(v.min(100));
                i
            }
            Action::Horizontal(n) => {
                adjust = n;
                panel.index
            }
            Action::Activate => panel.index,
            Action::Step(n) => {
                panel.index = panel.index.saturating_add_signed(n as isize).min(8);
                self.dialog = Some(Dialog::Audio(panel));
                return out;
            }
            _ => {
                self.dialog = Some(Dialog::Audio(panel));
                return out;
            }
        };
        panel.index = index.min(8);
        let mut stop = matches!(index, 0 | 1 | 7 | 8);
        let draft = &mut panel.draft;
        match index {
            0 => cycle(&mut draft.input_device, &panel.devices.inputs, adjust),
            2 => cycle(&mut draft.output_device, &panel.devices.outputs, adjust),
            1 | 3 => {
                let v = if index == 1 {
                    &mut draft.input_volume
                } else {
                    &mut draft.output_volume
                };
                *v = exact.map_or_else(
                    || (*v + 0.05 * adjust as f32).clamp(0., 1.),
                    |n| f32::from(n) / 100.,
                );
            }
            4 if self.call.channel.is_some() => {
                draft.input_mode = match draft.input_mode {
                    InputMode::PushToTalk => InputMode::OpenMicrophone,
                    InputMode::OpenMicrophone => InputMode::PushToTalk,
                };
            }
            5 if self.focused => {
                if panel.testing {
                    stop = true;
                } else {
                    panel.testing = true;
                    panel.test_failed = false;
                    // Reuse a live input meter when the selected device is
                    // already open, including on exclusive-mode backends.
                    if !self.call.connected
                        || !self.call.microphone
                        || draft.input_device != self.config.voice.input_device
                    {
                        self.test_sequence = self.test_sequence.wrapping_add(1);
                        let request = self.test_sequence;
                        self.active_test = Some(request);
                        out.push(Effect::Voice(Cmd::Test {
                            request,
                            settings: Some(draft.clone()),
                        }));
                    }
                }
            }
            6 => draft.auto_reconnect = !draft.auto_reconnect,
            7 => {
                self.silence(true);
                self.call.mode = draft.input_mode;
                self.config.voice = draft.clone();
                if self.call.channel.is_some() {
                    out.push(Effect::Voice(Cmd::Configure {
                        session: self.call.session,
                        settings: draft.clone(),
                    }));
                }
                out.extend(self.save_config());
                self.status = if self.demo {
                    "Demo settings applied"
                } else {
                    "Audio settings applied"
                }
                .into();
                close = true;
            }
            8 => close = true,
            _ => {}
        }
        self.dialog = Some(Dialog::Audio(panel));
        if stop {
            self.stop_test(&mut out);
        }
        if close {
            self.dialog = None;
        }
        out
    }
}
