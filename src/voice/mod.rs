mod gate;
use crate::{config::Voice, models::*};
pub use gate::Gate;
use std::collections::HashSet;

#[derive(Clone, Default)]
pub struct DeviceList {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

impl DeviceList {
    pub fn available() -> Self {
        #[cfg(feature = "voice")]
        {
            devices::list()
        }
        #[cfg(not(feature = "voice"))]
        {
            Self::default()
        }
    }
}

#[cfg(feature = "voice")]
mod devices;

#[derive(Default, Clone, Copy)]
pub struct Capabilities {
    pub keyboard: bool,
    pub mouse: bool,
    pub focus: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Controls {
    pub muted: bool,
    pub deaf: bool,
    pub ticket: Option<u64>,
}

pub enum VoiceCommand {
    Devices,
    Test {
        request: u64,
        settings: Option<Voice>,
    },
    Configure {
        session: u64,
        settings: Voice,
    },
    Volume {
        session: u64,
        user: UserId,
        value: u8,
    },
    Join {
        session: u64,
        guild: GuildId,
        channel: ChannelId,
        gate: Gate,
        settings: Voice,
    },
    Leave,
    Sync {
        session: u64,
        controls: Controls,
    },
}

pub enum VoiceEvent {
    Devices(DeviceList),
    TestLevel {
        request: u64,
        value: Option<u8>,
    },
    Ready {
        session: u64,
        microphone: bool,
    },
    Interrupted {
        session: u64,
        reason: &'static str,
    },
    Left {
        session: u64,
        reason: &'static str,
    },
    Speaking {
        session: u64,
        users: HashSet<UserId>,
    },
    Level {
        session: u64,
        value: u8,
    },
    Latency {
        session: u64,
        ms: u32,
    },
}

#[cfg(all(test, feature = "voice"))]
mod audio_tests;

#[cfg(feature = "voice")]
mod capture;

#[cfg(feature = "voice")]
mod playback;

#[cfg(feature = "voice")]
mod mixer;

#[cfg(feature = "voice")]
mod processor;

#[cfg(feature = "voice")]
mod receive;

#[cfg(feature = "voice")]
mod service;
#[cfg(feature = "voice")]
pub use service::{VoiceBridge, VoiceService};
#[cfg(feature = "voice")]
mod connection;
