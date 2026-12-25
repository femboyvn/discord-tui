use super::{Gate, mixer::Mixer, playback::Output, processor::FRAME};
use crate::models::UserId;
use songbird::{CoreEvent, Event, EventContext, EventHandler};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::watch;

pub struct Playout {
    me: UserId,
    users: HashMap<u32, UserId>,
    pub volumes: HashMap<UserId, f32>,
    pub speaking: HashSet<UserId>,
    pub last_tick: Instant,
    pub output: Option<Output>,
    mixer: Mixer,
}

impl Playout {
    fn new(me: UserId) -> Self {
        Self {
            me,
            users: HashMap::new(),
            volumes: HashMap::new(),
            speaking: HashSet::new(),
            last_tick: Instant::now(),
            output: None,
            mixer: Mixer::default(),
        }
    }

    fn identify(&mut self, ssrc: u32, user: u64) {
        if user != 0 {
            self.users.insert(ssrc, UserId::new(user));
        }
    }

    fn disconnect(&mut self, user: u64) {
        self.users.retain(|_, id| id.get() != user);
        self.speaking.retain(|id| id.get() != user);
    }

    // Songbird aligns the streams on its playout clock. Opus packets can
    // span multiple frames. Keep each block within the 120 ms output bound.
    fn mix<'a>(&mut self, input: impl IntoIterator<Item = (u32, &'a [i16]), IntoIter: Clone>) {
        self.last_tick = Instant::now();
        self.speaking.clear();
        let input = input.into_iter();
        let mut offset = 0;
        loop {
            let mut next = false;
            self.mixer.clear();
            for (ssrc, data) in input.clone() {
                let Some(&id) = self.users.get(&ssrc) else {
                    continue;
                };
                if id == self.me || data.len() <= offset {
                    continue;
                }
                self.speaking.insert(id);
                self.mixer.add(
                    &data[offset..],
                    self.volumes.get(&id).copied().unwrap_or(1.),
                );
                next |= data.len() > offset + FRAME;
            }
            if let Some(output) = &mut self.output {
                output.write(self.mixer.finish());
            }
            offset += FRAME;
            if !next || offset >= 6 * FRAME {
                break;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Online,
    Reconnected,
    Disconnected,
}

#[derive(Clone)]
pub struct Receiver {
    pub playout: Arc<Mutex<Playout>>,
    gate: Gate,
    link: watch::Sender<Link>,
}

impl Receiver {
    pub fn new(me: UserId, gate: Gate) -> (Self, watch::Receiver<Link>) {
        let (link, rx) = watch::channel(Link::Online);
        (
            Self {
                playout: Arc::new(Mutex::new(Playout::new(me))),
                gate,
                link,
            },
            rx,
        )
    }

    pub fn install(&self, call: &mut songbird::Call) {
        use CoreEvent::*;
        for event in [
            SpeakingStateUpdate,
            ClientDisconnect,
            VoiceTick,
            DriverReconnect,
            DriverDisconnect,
        ] {
            call.add_global_event(Event::Core(event), self.clone());
        }
    }
}

#[serenity::async_trait]
impl EventHandler for Receiver {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        use EventContext::*;
        match ctx {
            DriverReconnect(_) | DriverDisconnect(_) => {
                self.gate.fault();
                self.link
                    .send_replace(if matches!(ctx, DriverReconnect(_)) {
                        Link::Reconnected
                    } else {
                        Link::Disconnected
                    });
            }
            _ => {
                // Only the Songbird event task and voice service share this
                // short critical section. Hardware callbacks use ring buffers.
                let Ok(mut state) = self.playout.lock() else {
                    self.gate.fault();
                    self.link.send_replace(Link::Disconnected);
                    return Some(Event::Cancel);
                };
                match ctx {
                    SpeakingStateUpdate(s) => {
                        if let Some(id) = s.user_id {
                            state.identify(s.ssrc, id.0);
                        }
                    }
                    ClientDisconnect(d) => state.disconnect(d.user_id.0),
                    VoiceTick(tick) => state.mix(
                        tick.speaking
                            .iter()
                            .filter_map(|(&ssrc, d)| Some((ssrc, d.decoded_voice.as_deref()?))),
                    ),
                    _ => {}
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        playback::playback,
        processor::{Levels, RATE},
    };
    use super::*;
    use crate::config::Voice;

    #[test]
    fn voice_ticks_respect_speaker_identity_local_gains_and_disconnects() {
        let levels = Levels::new(&Voice {
            output_volume: 1.,
            ..Voice::default()
        });
        let (sink, mut speakers) = playback(RATE, 1, levels).unwrap();
        let me = UserId::new(1);
        let alice = UserId::new(2);
        let bob = UserId::new(3);
        let mut rx = Playout::new(me);
        rx.output = Some(sink);
        rx.identify(80, me.get());
        rx.identify(81, alice.get());
        rx.identify(82, bob.get());
        rx.volumes.insert(alice, 0.5);
        let samples = [16384; FRAME];
        rx.mix([(80, &samples[..]), (81, &samples[..]), (82, &samples[..])]);
        let mut buffer = [0f32; FRAME];
        speakers.fill(&mut buffer);
        assert_eq!(buffer, [0.75; FRAME]);
        assert_eq!(rx.speaking, HashSet::from([alice, bob]));
        rx.disconnect(bob.get());
        assert!(!rx.users.contains_key(&82));
        rx.identify(81, bob.get());
        rx.volumes.insert(bob, 0.);
        rx.mix([(81, &samples[..])]);
        speakers.fill(&mut buffer);
        assert_eq!(buffer, [0.; FRAME]);
        assert_eq!(rx.speaking, HashSet::from([bob]));
        rx.mix([]);
        assert!(rx.speaking.is_empty());
    }
}
