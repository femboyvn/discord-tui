use super::{
    Controls, VoiceBridge, VoiceEvent,
    devices::Audio,
    processor::RATE,
    receive::{Link, Receiver},
    service::{Context, Settings, Target},
};
use crate::{app::AppEvent, discord::convert, models::*};
use serenity::all::{ConnectionStage, ShardId};
use songbird::{Call, Driver, input::RawAdapter};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, mpsc, watch},
    time::{sleep, timeout},
};

const OFFLINE: &str = "Voice unavailable · check the Discord connection";
const FAILED: &str = "Voice connection lost · join again to retry";
const NO_DEVICE: &str = "No audio output · check F9 settings and device access";
type Result<T> = std::result::Result<T, &'static str>;

pub async fn run(bridge: VoiceBridge, events: mpsc::Sender<AppEvent>) {
    let mut requests = bridge.target.clone();
    loop {
        let request = requests.borrow_and_update().clone();
        let Some(target) = request else {
            if requests.changed().await.is_err() {
                break;
            }
            continue;
        };
        let session = target.session;
        // Replacing the requested channel cancels even a pending join.
        // Teardown runs before starting the next call, including across guilds.
        let result = tokio::select! {
            result = connect(&bridge, &events, target.clone()) => Some(result),
            _ = requests.changed() => None,
            _ = events.closed() => None,
        };
        target.gate.fault();
        if let Some(call) = bridge.manager.get(target.guild) {
            {
                let mut call = call.lock().await;
                Driver::mute(&mut call, true);
                call.stop();
                call.remove_all_global_events();
            }
            let _ = bridge.manager.remove(target.guild).await;
        }
        if events.is_closed() || requests.has_changed().is_err() {
            break;
        }
        if let Some(result) = result {
            let reason = result.err().unwrap_or("Voice disconnected");
            let _ = events
                .send(AppEvent::Voice(VoiceEvent::Left { session, reason }))
                .await;
            if requests.changed().await.is_err() {
                break;
            }
        }
    }
}

impl Context {
    fn room(&self, target: &Target) -> Option<Room> {
        let guild = self.cache.guild(target.guild)?;
        convert::visible_room(&guild, self.bot, guild.channels.get(&target.channel)?)
    }

    fn present(&self, target: &Target, speaking: bool) -> bool {
        self.cache.guild(target.guild).is_some_and(|g| {
            g.voice_states.get(&self.bot).is_some_and(|v| {
                v.channel_id == Some(target.channel)
                    && (!speaking || !(v.suppress || v.deaf || v.mute))
            })
        })
    }

    async fn heartbeat(&self, target: &Target) -> Result<Option<u32>> {
        let manager = self.shards.upgrade().ok_or(OFFLINE)?;
        let shard = ShardId(target.guild.shard_id(&self.cache));
        let runners = manager.runners.lock().await;
        let runner = runners
            .get(&shard)
            .filter(|s| s.stage == ConnectionStage::Connected)
            .ok_or(OFFLINE)?;
        Ok(runner
            .latency
            .map(|d| d.as_millis().min(u128::from(u32::MAX)) as u32))
    }
}

async fn connect(
    bridge: &VoiceBridge,
    events: &mpsc::Sender<AppEvent>,
    target: Target,
) -> Result<()> {
    let ctx = bridge.context.get().ok_or(OFFLINE)?;
    let online = bridge.online.subscribe();
    if !*online.borrow() {
        return Err(OFFLINE);
    }
    ctx.heartbeat(&target).await?;
    if !ctx
        .room(&target)
        .is_some_and(|r| r.kind.voice() && r.permissions.connect())
    {
        return Err("Missing voice channel access");
    }

    let settings = target.settings.borrow().clone();
    let mut audio = Audio::open(settings.devices.clone(), target.gate.clone(), false)
        .await
        .map_err(|_| NO_DEVICE)?;
    let call = bridge.manager.get_or_insert(target.guild);
    let (rx, link) = Receiver::new(ctx.bot, target.gate.clone());
    rx.playout.lock().map_err(|_| FAILED)?.output = audio.output.take();
    {
        let mut call = call.lock().await;
        call.remove_all_global_events();
        rx.install(&mut call);
        call.mute(true).await.map_err(|_| OFFLINE)?;
    }
    // Songbird needs the Call lock for its two Gateway handshake events.
    timeout(
        Duration::from_secs(40),
        bridge.manager.join(target.guild, target.channel),
    )
    .await
    .map_err(|_| "Voice join timed out")?
    .map_err(|_| "Voice join failed · check access and channel capacity")?;
    let mut state = Connection {
        bridge,
        ctx,
        events,
        target,
        call,
        rx,
        audio: Some(audio),
        settings,
        playing: None,
    };
    state.ready().await?;
    state.listen(online, link).await
}

struct Connection<'a> {
    bridge: &'a VoiceBridge,
    ctx: &'a Context,
    events: &'a mpsc::Sender<AppEvent>,
    target: Target,
    call: Arc<Mutex<Call>>,
    rx: Receiver,
    audio: Option<Audio>,
    settings: Settings,
    playing: Option<u64>,
}

impl Connection<'_> {
    async fn notify(&mut self, event: VoiceEvent) -> Result<()> {
        self.events
            .send(AppEvent::Voice(event))
            .await
            .map_err(|_| OFFLINE)
    }

    async fn pause(&mut self, reason: &'static str) -> Result<()> {
        self.target.gate.fault();
        self.playing = None;
        {
            let mut call = self.call.lock().await;
            Driver::mute(&mut call, true);
            call.stop();
            if !call.is_mute() {
                let _ = call.mute(true).await;
            }
        }
        self.notify(VoiceEvent::Interrupted {
            session: self.target.session,
            reason,
        })
        .await
    }

    async fn ready(&mut self) -> Result<()> {
        let audio = self.audio.as_ref().ok_or(NO_DEVICE)?;
        if audio.levels.failed() {
            return Err(NO_DEVICE);
        }
        // Never reuse a pre-interruption press. Until the UI processes
        // Ready, stale commands still have the previous gate generation.
        if *self.bridge.online.borrow() {
            self.target.gate.recover();
        }
        self.rx.playout.lock().map_err(|_| FAILED)?.last_tick = Instant::now();
        self.notify(VoiceEvent::Ready {
            session: self.target.session,
            microphone: audio.tap.is_some(),
        })
        .await
    }

    async fn controls(&mut self, controls: Controls) -> Result<()> {
        let audio = self.audio.as_mut().ok_or(NO_DEVICE)?;
        audio.levels.set_deaf(controls.deaf);
        let allowed = !controls.muted
            && !controls.deaf
            && audio.tap.is_some()
            && *self.bridge.online.borrow()
            && self.ctx.heartbeat(&self.target).await.is_ok()
            && !audio.levels.failed()
            && self.ctx.present(&self.target, true)
            && self
                .ctx
                .room(&self.target)
                .is_some_and(|r| r.permissions.connect() && r.permissions.speak());
        let ticket = controls
            .ticket
            .filter(|t| allowed && self.target.gate.ticket() == Some(*t));
        let mut call = self.call.lock().await;
        if ticket != self.playing || ticket.is_none() {
            Driver::mute(&mut call, true);
            call.stop();
            self.playing = None;
        }
        if call.is_deaf() != controls.deaf {
            call.deafen(controls.deaf).await.map_err(|_| FAILED)?;
        }
        if call.is_mute() == allowed {
            call.mute(!allowed).await.map_err(|_| FAILED)?;
        }
        if let (Some(ticket), Some(tap)) = (ticket, &audio.tap) {
            if self.playing != Some(ticket) && self.target.gate.ticket() == Some(ticket) {
                call.play_only_input(RawAdapter::new(tap.stream(ticket), RATE, 1).into());
                Driver::mute(&mut call, false);
                self.playing = Some(ticket);
            }
        } else {
            Driver::mute(&mut call, true);
        }
        if !allowed && !controls.muted {
            self.target.gate.stop();
            drop(call);
            let microphone = audio.tap.is_some();
            self.notify(VoiceEvent::Ready {
                session: self.target.session,
                microphone,
            })
            .await?;
        }
        Ok(())
    }

    async fn reset_devices(&mut self) -> Result<()> {
        self.pause("Reopening audio devices · muted").await?;
        self.rx.playout.lock().map_err(|_| FAILED)?.output = None;
        self.audio = None;
        let mut attempts = 0;
        loop {
            let settings = self.settings.devices.clone();
            match Audio::open(settings, self.target.gate.clone(), false).await {
                Ok(mut audio) if !audio.levels.failed() => {
                    audio.levels.set_deaf(self.settings.controls.deaf);
                    self.rx.playout.lock().map_err(|_| FAILED)?.output = audio.output.take();
                    self.audio = Some(audio);
                    return self.ready().await;
                }
                _ if attempts < 3 && self.settings.devices.auto_reconnect => {
                    attempts += 1;
                    sleep(Duration::from_secs(attempts)).await;
                }
                _ => return Err(NO_DEVICE),
            }
        }
    }

    async fn update(&mut self) -> Result<()> {
        let settings = self.target.settings.borrow_and_update().clone();
        let change = self.settings.devices.input_device != settings.devices.input_device
            || self.settings.devices.output_device != settings.devices.output_device;
        let sync = self.settings.controls != settings.controls;
        if self.settings.gains != settings.gains {
            self.rx
                .playout
                .lock()
                .map_err(|_| FAILED)?
                .volumes
                .clone_from(&settings.gains);
        }
        self.settings = settings;
        if change {
            return self.reset_devices().await;
        }
        if let Some(audio) = &self.audio {
            audio.levels.update(&self.settings.devices);
        }
        if sync {
            self.controls(self.settings.controls).await?;
        }
        Ok(())
    }

    async fn resume(&mut self, link: Link, online: &mut watch::Receiver<bool>) -> Result<()> {
        self.pause("Reconnecting voice · muted").await?;
        if !self.settings.devices.auto_reconnect {
            return Err(FAILED);
        }
        if !*online.borrow() {
            online.wait_for(|ok| *ok).await.map_err(|_| OFFLINE)?;
        }
        if !self.ctx.present(&self.target, false) {
            return Err(FAILED);
        }
        if link == Link::Disconnected {
            timeout(
                Duration::from_secs(35),
                self.bridge
                    .manager
                    .join(self.target.guild, self.target.channel),
            )
            .await
            .map_err(|_| FAILED)?
            .map_err(|_| FAILED)?;
        }
        self.ready().await
    }

    async fn listen(
        &mut self,
        mut online: watch::Receiver<bool>,
        mut link: watch::Receiver<Link>,
    ) -> Result<()> {
        let mut meter = tokio::time::interval(Duration::from_millis(80));
        meter.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut heartbeat = tokio::time::interval(Duration::from_secs(5));
        let mut speaking = HashSet::new();
        let mut level = None;
        let session = self.target.session;
        loop {
            tokio::select! {
                result = self.target.settings.changed() => {
                    result.map_err(|_| OFFLINE)?;
                    self.update().await?;
                }
                result = online.changed() => {
                    result.map_err(|_| OFFLINE)?;
                    self.resume(Link::Online, &mut online).await?;
                }
                result = link.changed() => {
                    result.map_err(|_| FAILED)?;
                    let state = *link.borrow_and_update();
                    self.resume(state, &mut online).await?;
                }
                _ = heartbeat.tick() => {
                    match self.ctx.heartbeat(&self.target).await {
                        Ok(Some(ms)) => {
                            let _ = self.events.try_send(AppEvent::Voice(VoiceEvent::Latency { session, ms }));
                        }
                        Ok(None) => {}
                        // The independent Gateway monitor handles recovery.
                        Err(_) => self.pause("Gateway unavailable · muted").await?,
                    }
                }
                _ = meter.tick() => {
                    let audio = self.audio.as_ref().ok_or(NO_DEVICE)?;
                    if audio.levels.failed() {
                        if !self.settings.devices.auto_reconnect {
                            return Err(NO_DEVICE);
                        }
                        self.reset_devices().await?;
                        continue;
                    }
                    let value = audio.levels.meter();
                    let event = VoiceEvent::Level { session, value };
                    if level != Some(value) && self.events.try_send(AppEvent::Voice(event)).is_ok() {
                        level = Some(value);
                    }
                    let stalled = {
                        let state = self.rx.playout.lock().map_err(|_| FAILED)?;
                        if state.speaking != speaking {
                            let event = VoiceEvent::Speaking { session, users: state.speaking.clone() };
                            if self.events.try_send(AppEvent::Voice(event)).is_ok() {
                                speaking.clone_from(&state.speaking);
                            }
                        }
                        state.last_tick.elapsed() > Duration::from_secs(2)
                    };
                    if stalled {
                        self.resume(Link::Disconnected, &mut online).await?;
                    }
                }
            }
        }
    }
}
