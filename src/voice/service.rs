use super::{
    Controls, DeviceList, Gate, Voice, VoiceCommand, VoiceEvent, connection, devices::Audio,
};
use crate::{
    app::AppEvent,
    models::{ChannelId, GuildId, Participant, Room, UserId},
};
use serenity::all::{Cache, Client, ShardManager};
use songbird::{
    Songbird,
    driver::{Channels, DecodeConfig, DecodeMode, SampleRate},
};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock, Weak},
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
};

#[derive(Clone)]
pub(super) struct Settings {
    pub devices: Voice,
    pub device_request: u64,
    pub controls: Controls,
    pub gains: HashMap<UserId, f32>,
}

#[derive(Clone)]
pub(super) struct Target {
    pub session: u64,
    pub guild: GuildId,
    pub channel: ChannelId,
    pub gate: Gate,
    pub settings: watch::Receiver<Settings>,
}

pub(super) struct Context {
    pub bot: UserId,
    pub cache: Arc<Cache>,
    pub shards: Weak<ShardManager>,
}

/// Serenity owns the Gateway. Share its Songbird instance and read-only
/// cache with the voice worker without retaining the client on shutdown.
#[derive(Clone)]
pub struct VoiceBridge {
    pub(crate) manager: Arc<Songbird>,
    pub(super) context: Arc<OnceLock<Context>>,
    pub(super) target: watch::Receiver<Option<Target>>,
    pub(super) online: watch::Sender<bool>,
    pub(super) leaving: watch::Sender<Option<GuildId>>,
}

impl VoiceBridge {
    pub(crate) fn bind(&self, client: &Client, bot: UserId) {
        let _ = self.context.set(Context {
            bot,
            cache: client.cache.clone(),
            shards: Arc::downgrade(&client.shard_manager),
        });
    }

    pub(crate) fn gateway(&self, online: bool) {
        if !online && let Some(active) = self.target.borrow().as_ref() {
            active.gate.fault();
        }
        self.online.send_if_modified(|value| {
            let changed = *value != online;
            *value = online;
            changed
        });
    }

    pub(crate) fn participant(&self, guild: GuildId, state: Option<Participant>) {
        if state.is_none() {
            self.leaving.send_if_modified(|pending| {
                if *pending != Some(guild) {
                    return false;
                }
                *pending = None;
                true
            });
        }
        if let Some(active) = self.target.borrow().as_ref()
            && active.guild == guild
            && state.is_none_or(|v| {
                v.channel != active.channel || v.server_mute || v.server_deaf || v.suppressed
            })
        {
            active.gate.stop();
        }
    }

    pub(crate) fn permissions(&self, guild: GuildId, rooms: &[Room]) {
        if let Some(active) = self.target.borrow().as_ref()
            && active.guild == guild
            && !rooms
                .iter()
                .any(|r| r.id == active.channel && r.permissions.speak() && r.permissions.connect())
        {
            active.gate.stop();
        }
    }
}

/// Joining, leaving and all controls are latest-value channels. A slow
/// connection cannot queue up presses or delay cancellation of a join.
pub struct VoiceService {
    bridge: VoiceBridge,
    events: mpsc::Sender<AppEvent>,
    target: watch::Sender<Option<Target>>,
    settings: Option<(u64, watch::Sender<Settings>)>,
    handle: Option<JoinHandle<()>>,
    test: Option<JoinHandle<()>>,
    listing: Option<JoinHandle<()>>,
}

impl VoiceService {
    pub fn spawn(events: mpsc::Sender<AppEvent>) -> Self {
        let (target, rx) = watch::channel(None);
        let config = songbird::Config::default().decode_mode(DecodeMode::Decode(
            DecodeConfig::new(Channels::Mono, SampleRate::Hz48000),
        ));
        let bridge = VoiceBridge {
            manager: Songbird::serenity_from_config(config),
            context: Default::default(),
            target: rx,
            online: watch::channel(false).0,
            leaving: watch::channel(None).0,
        };
        let handle = tokio::spawn(connection::run(bridge.clone(), events.clone()));
        Self {
            bridge,
            events,
            target,
            settings: None,
            handle: Some(handle),
            test: None,
            listing: None,
        }
    }

    pub fn bridge(&self) -> VoiceBridge {
        self.bridge.clone()
    }

    fn revoke(&mut self) {
        if let Some(active) = self.target.borrow().as_ref() {
            active.gate.fault();
        }
        self.settings = None;
        if let Some(test) = self.test.take() {
            test.abort();
        }
    }

    fn update(&self, session: u64, apply: impl FnOnce(&mut Settings)) {
        if let Some((current, tx)) = &self.settings
            && session == *current
        {
            tx.send_modify(apply);
        }
    }

    pub fn submit(&mut self, cmd: VoiceCommand) {
        match cmd {
            VoiceCommand::Join {
                session,
                guild,
                channel,
                gate,
                settings,
            } => {
                self.revoke();
                let (tx, settings) = watch::channel(Settings {
                    devices: settings,
                    device_request: 0,
                    controls: Controls {
                        muted: true,
                        deaf: false,
                        ticket: None,
                    },
                    gains: HashMap::new(),
                });
                self.settings = Some((session, tx));
                self.target.send_replace(Some(Target {
                    session,
                    guild,
                    channel,
                    gate,
                    settings,
                }));
            }
            VoiceCommand::Leave => {
                self.revoke();
                self.target.send_replace(None);
            }
            VoiceCommand::Sync { session, controls } => {
                self.update(session, |s| s.controls = controls)
            }
            VoiceCommand::Configure { session, settings } => self.update(session, |s| {
                s.devices = settings;
                s.device_request = s.device_request.wrapping_add(1);
            }),
            VoiceCommand::Volume {
                session,
                user,
                value,
            } => self.update(session, |s| {
                s.gains.insert(user, f32::from(value.min(200)) / 100.);
            }),
            VoiceCommand::Devices => {
                if self.listing.as_ref().is_none_or(|t| t.is_finished()) {
                    let events = self.events.clone();
                    self.listing = Some(tokio::spawn(async move {
                        let list = tokio::task::spawn_blocking(DeviceList::available)
                            .await
                            .unwrap_or_default();
                        let _ = events
                            .send(AppEvent::Voice(VoiceEvent::Devices(list)))
                            .await;
                    }));
                }
            }
            VoiceCommand::Test { request, settings } => {
                if let Some(task) = self.test.take() {
                    task.abort();
                }
                if let Some(settings) = settings {
                    self.test = Some(tokio::spawn(test_input(
                        settings,
                        request,
                        self.events.clone(),
                    )));
                }
            }
        }
    }

    pub async fn shutdown(mut self) {
        let handle = self.handle.take();
        drop(self);
        if let Some(mut task) = handle
            && tokio::time::timeout(Duration::from_secs(3), &mut task)
                .await
                .is_err()
        {
            task.abort();
        }
    }
}

impl Drop for VoiceService {
    fn drop(&mut self) {
        self.revoke();
        if let Some(task) = self.listing.take() {
            task.abort();
        }
    }
}

async fn test_input(settings: Voice, request: u64, events: mpsc::Sender<AppEvent>) {
    // A separate, permanently closed gate makes a local test incapable of
    // supplying any samples to the call, including while changing devices.
    if let Ok(audio) = Audio::open(settings, Gate::default(), true).await {
        let mut interval = tokio::time::interval(Duration::from_millis(80));
        while !audio.levels.failed() && !events.is_closed() {
            interval.tick().await;
            let _ = events.try_send(AppEvent::Voice(VoiceEvent::TestLevel {
                request,
                value: Some(audio.levels.meter()),
            }));
        }
    }
    let _ = events
        .send(AppEvent::Voice(VoiceEvent::TestLevel {
            request,
            value: None,
        }))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(session: u64, gate: &Gate) -> VoiceCommand {
        VoiceCommand::Join {
            session,
            guild: GuildId::new(session),
            channel: ChannelId::new(session + 100),
            gate: gate.clone(),
            settings: Voice::default(),
        }
    }

    #[tokio::test]
    async fn switching_and_shutdown_revoke_audio_before_async_cleanup() {
        let (events, _rx) = mpsc::channel(10);
        let mut service = VoiceService::spawn(events);
        let first = Gate::default();
        service.submit(request(1, &first));
        first.start();
        let second = Gate::default();
        service.submit(request(2, &second));
        assert!(first.ticket().is_none() && !first.start());
        service.submit(VoiceCommand::Sync {
            session: 1,
            controls: Controls {
                muted: false,
                deaf: false,
                ticket: Some(1),
            },
        });
        assert!(
            service
                .bridge
                .target
                .borrow()
                .as_ref()
                .unwrap()
                .settings
                .borrow()
                .controls
                .muted
        );
        assert!(second.start());
        service.bridge.gateway(false);
        assert!(second.ticket().is_none() && !second.start());
        second.recover();
        second.start();
        drop(service);
        assert!(second.ticket().is_none() && !second.start());
    }

    #[tokio::test]
    async fn safely_rejects_join_before_gateway_or_hardware_is_ready() {
        let (events, mut rx) = mpsc::channel(10);
        let mut service = VoiceService::spawn(events);
        service.submit(request(1, &Gate::default()));
        assert!(matches!(
            tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await,
            Ok(Some(AppEvent::Voice(VoiceEvent::Left { session: 1, .. })))
        ));
        service.shutdown().await;
    }
}
