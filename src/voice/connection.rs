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
const LEAVE_FAILED: &str = "Muted · leave unconfirmed · check the connection and retry";
const NO_DEVICE: &str = "No audio output · check F9 settings and device access";
type Result<T> = std::result::Result<T, &'static str>;

pub async fn run(bridge: VoiceBridge, events: mpsc::Sender<AppEvent>) {
    let mut requests = bridge.target.clone();
    let mut retry_leave = None;
    loop {
        let request = requests.borrow_and_update().clone();
        let Some(target) = request else {
            if requests.changed().await.is_err() {
                break;
            }
            continue;
        };
        let session = target.session;
        if let Some(guild) = retry_leave {
            if let Err(reason) = retry_teardown(&bridge, guild).await {
                target.gate.fault();
                let _ = events
                    .send(AppEvent::Voice(VoiceEvent::Left { session, reason }))
                    .await;
                if requests.changed().await.is_err() {
                    break;
                }
                continue;
            }
            retry_leave = None;
            if requests.has_changed().unwrap_or(true) {
                continue;
            }
        }
        // Replacing the requested channel cancels even a pending join.
        // Teardown runs before starting the next call, including across guilds.
        let result = tokio::select! {
            result = connect(&bridge, &events, target.clone()) => Some(result),
            _ = requests.changed() => None,
            _ = events.closed() => None,
        };
        target.gate.fault();
        let cleanup = teardown(&bridge, target.guild).await;
        if events.is_closed() || requests.has_changed().is_err() {
            break;
        }
        if let Err(reason) = cleanup {
            retry_leave = Some(target.guild);
            // Cancel the latest replacement too. Only a new, explicit
            // request may retry the failed departure.
            let event = match requests.borrow_and_update().as_ref() {
                Some(next) => {
                    next.gate.fault();
                    AppEvent::Voice(VoiceEvent::Left {
                        session: next.session,
                        reason,
                    })
                }
                None => AppEvent::Notice(reason),
            };
            let _ = events.send(event).await;
        } else if let Some(result) = result {
            let reason = result.err().unwrap_or("Voice disconnected");
            let _ = events
                .send(AppEvent::Voice(VoiceEvent::Left { session, reason }))
                .await;
        } else {
            continue;
        }
        if requests.changed().await.is_err() {
            break;
        }
    }
}

async fn teardown(bridge: &VoiceBridge, guild: GuildId) -> Result<()> {
    if let Some(call) = bridge.manager.get(guild) {
        let mut leaving = bridge.leaving.subscribe();
        {
            let mut call = call.lock().await;
            Driver::mute(&mut call, true);
            call.stop();
            call.remove_all_global_events();
            if call.current_channel().is_some() {
                bridge.leaving.send_replace(Some(guild));
            }
        }
        // Songbird removes the local Call after queuing a leave. Discord's
        // later null voice state would clear a replacement Call for the
        // same guild, even if it was already joining a different room.
        bridge
            .manager
            .remove(guild)
            .await
            .map_err(|_| LEAVE_FAILED)?;
        timeout(Duration::from_secs(8), leaving.wait_for(Option::is_none))
            .await
            .map_err(|_| LEAVE_FAILED)?
            .map_err(|_| LEAVE_FAILED)?;
    }
    Ok(())
}

async fn retry_teardown(bridge: &VoiceBridge, guild: GuildId) -> Result<()> {
    if bridge.manager.get(guild).is_some() {
        // A send failure leaves the old Call in Songbird.
        return teardown(bridge, guild).await;
    }
    if bridge.leaving.borrow().is_none() {
        return Ok(());
    }
    // After a lost acknowledgement, a fresh explicit join may use the
    // recovered Gateway's cache to confirm that the bot has already left.
    let ctx = bridge.context.get().ok_or(OFFLINE)?;
    if !*bridge.online.borrow()
        || ctx
            .cache
            .guild(guild)
            .is_some_and(|g| g.voice_states.contains_key(&ctx.bot))
    {
        return Err(LEAVE_FAILED);
    }
    bridge.leaving.send_replace(None);
    Ok(())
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
        let retry = self.settings.device_request != settings.device_request
            && self.audio.as_ref().is_some_and(|audio| audio.tap.is_none());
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
        if retry {
            self.pause("Retrying microphone · muted").await?;
            self.audio
                .as_mut()
                .ok_or(NO_DEVICE)?
                .retry_input(self.settings.devices.input_device.clone())
                .await
                .map_err(|_| NO_DEVICE)?;
            self.ready().await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::VoiceService;
    use serenity::{futures::channel::mpsc::unbounded, gateway::VoiceGatewayManager};

    #[cfg(target_os = "linux")]
    #[tokio::test]
    #[ignore = "run with ALSA_CONFIG_PATH set to tests/alsa-null.conf"]
    async fn synthetic_alsa_save_retries_a_returned_input_without_changing_its_name() {
        use crate::{
            config::Voice,
            voice::{Gate, VoiceCommand},
        };
        let path = std::env::var_os("ALSA_CONFIG_PATH").unwrap();
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            include_str!("../../tests/alsa-null.conf")
        );
        let (tx, _rx) = mpsc::channel(10);
        let mut service = VoiceService::spawn(tx);
        let bridge = service.bridge();
        bridge.gateway(true);
        let gate = Gate::default();
        let devices = Voice::default();
        let guild = GuildId::new(1);
        let bot = UserId::new(2);
        // Simulate opening the selected device while its input is absent.
        let mut audio = Audio::open(
            Voice {
                input_device: "unplugged".into(),
                ..devices.clone()
            },
            gate.clone(),
            false,
        )
        .await
        .unwrap();
        assert!(audio.tap.is_none() && audio.output.is_some());
        service.submit(VoiceCommand::Join {
            session: 1,
            guild,
            channel: ChannelId::new(3),
            gate: gate.clone(),
            settings: devices.clone(),
        });
        let target = bridge.target.borrow().clone().unwrap();
        let settings = target.settings.borrow().clone();
        let (rx, _link) = Receiver::new(bot, gate.clone());
        rx.playout.lock().unwrap().output = audio.output.take();
        let ctx = Context {
            bot,
            cache: Default::default(),
            shards: Default::default(),
        };
        let (events, mut reports) = mpsc::channel(8);
        let mut connection = Connection {
            bridge: &bridge,
            ctx: &ctx,
            events: &events,
            target,
            rx,
            call: Arc::new(Mutex::new(Call::standalone(guild, bot))),
            audio: Some(audio),
            settings,
            playing: None,
        };
        service.submit(VoiceCommand::Configure {
            session: 1,
            settings: devices,
        });
        connection.update().await.unwrap();
        assert!(connection.audio.as_ref().unwrap().tap.is_some());
        assert!(connection.rx.playout.lock().unwrap().output.is_some());
        assert!(gate.ticket().is_none() && connection.playing.is_none());
        let mut ready = false;
        while let Ok(event) = reports.try_recv() {
            ready |= matches!(
                event,
                AppEvent::Voice(VoiceEvent::Ready {
                    session: 1,
                    microphone: true
                })
            );
        }
        assert!(ready);
        service.shutdown().await;
    }

    #[tokio::test]
    async fn switch_waits_for_the_old_guilds_leave_before_starting_another_call() {
        let (events, _rx) = mpsc::channel(10);
        let service = VoiceService::spawn(events);
        let bridge = service.bridge();
        let (sender, mut shard) = unbounded();
        let guild = GuildId::new(12);
        let channel = ChannelId::new(34);
        bridge.manager.initialise(1, UserId::new(1)).await;
        bridge.manager.register_shard(0, sender).await;
        let call = bridge.manager.get_or_insert(guild);
        // Complete only Songbird's Gateway handshake, with no network or driver.
        {
            let mut call = call.lock().await;
            let pending = call.join_gateway(channel).await.unwrap();
            call.update_state("test".into(), Some(channel));
            call.update_server("test.invalid".into(), "synthetic".into());
            pending.await.unwrap();
        }
        assert!(shard.try_recv().is_ok());
        let leave = teardown(&bridge, guild);
        tokio::pin!(leave);
        assert!(
            futures_util::poll!(&mut leave).is_pending(),
            "leave queued but not acknowledged"
        );
        assert!(shard.try_recv().is_ok());
        assert!(bridge.manager.get(guild).is_none());
        bridge.participant(GuildId::new(13), None);
        assert!(futures_util::poll!(&mut leave).is_pending());
        bridge.participant(guild, None);
        assert_eq!(leave.await, Ok(()));
        service.shutdown().await;
    }

    #[tokio::test]
    async fn a_failed_leave_is_not_reported_as_a_successful_switch() {
        let (events, _rx) = mpsc::channel(10);
        let service = VoiceService::spawn(events);
        let bridge = service.bridge();
        let (sender, shard) = unbounded();
        let guild = GuildId::new(12);
        bridge.manager.initialise(1, UserId::new(1)).await;
        bridge.manager.register_shard(0, sender).await;
        bridge.manager.get_or_insert(guild);
        drop(shard);
        assert!(teardown(&bridge, guild).await.is_err());
        service.shutdown().await;
    }
}
