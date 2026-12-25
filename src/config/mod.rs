use std::{
    fs,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use clap::Parser;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Live mode uses DISCORD_BOT_TOKEN or a masked prompt. Enable the Message Content, Server Members and Presence intents for your official bot."
)]
pub struct Cli {
    /// Use synthetic data only, without signing in
    #[arg(long)]
    pub demo: bool,
    /// Select the initial server
    #[arg(long, value_name = "GUILD_ID")]
    pub guild: Option<NonZeroU64>,
    /// Select the initial conversation in the specified server
    #[arg(long, requires = "guild", value_name = "CHANNEL_ID")]
    pub channel: Option<NonZeroU64>,
    /// Read preferences from a specific TOML file
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Disable voice connections and local audio
    #[arg(long)]
    pub no_voice: bool,
    /// Print local audio inputs and outputs, then exit
    #[arg(long)]
    pub list_audio_devices: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub ui: Ui,
    pub chat: Chat,
    pub voice: Voice,
    pub storage: Storage,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    pub theme: String,
    pub mouse: bool,
    pub show_members: bool,
    pub show_channel_sidebar: bool,
    pub time_format: String,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: "discord-dark".into(),
            mouse: true,
            show_members: true,
            show_channel_sidebar: true,
            time_format: "24h".into(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Chat {
    pub history_page_size: u8,
    pub group_messages: bool,
    pub show_timestamps: bool,
    pub allow_mass_mentions: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            history_page_size: 50,
            group_messages: true,
            show_timestamps: true,
            allow_mass_mentions: false,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    PushToTalk,
    OpenMicrophone,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Voice {
    pub enabled: bool,
    pub input_device: String,
    pub output_device: String,
    pub input_volume: f32,
    pub output_volume: f32,
    pub input_mode: InputMode,
    pub push_to_talk_key: String,
    pub start_muted: bool,
    pub auto_reconnect: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            enabled: true,
            input_device: "default".into(),
            output_device: "default".into(),
            input_volume: 0.7,
            output_volume: 0.85,
            input_mode: InputMode::PushToTalk,
            push_to_talk_key: "F8".into(),
            start_muted: true,
            auto_reconnect: true,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Storage {
    pub remember_dm_ids: bool,
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            remember_dm_ids: true,
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Could not read the config file")]
    Read,
    #[error("Invalid config file. Check TOML syntax and supported options.")]
    Parse,
    #[error("Invalid config value for {0}")]
    Value(&'static str),
}

pub fn default_path() -> Option<PathBuf> {
    dirs::config_dir().map(|p| p.join("discord-tui").join("config.toml"))
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let Some(file) = path.map(Path::to_owned).or_else(default_path) else {
            return Ok(Self::default());
        };
        let data = match fs::read_to_string(file) {
            Ok(data) => data,
            Err(e) if path.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(_) => return Err(ConfigError::Read),
        };
        // TOML diagnostics can include arbitrary lines of user input.
        let config: Self = toml::from_str(&data).map_err(|_| ConfigError::Parse)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        for (valid, field) in [
            (self.ui.theme == "discord-dark", "ui.theme"),
            (
                matches!(self.ui.time_format.as_str(), "12h" | "24h"),
                "ui.time_format",
            ),
            (
                (1..=100).contains(&self.chat.history_page_size),
                "chat.history_page_size",
            ),
            (
                (0.0..=1.0).contains(&self.voice.input_volume),
                "voice.input_volume",
            ),
            (
                (0.0..=1.0).contains(&self.voice.output_volume),
                "voice.output_volume",
            ),
            (
                self.voice.push_to_talk_key == "F8",
                "voice.push_to_talk_key",
            ),
            (
                !self.voice.input_device.trim().is_empty(),
                "voice.input_device",
            ),
            (
                !self.voice.output_device.trim().is_empty(),
                "voice.output_device",
            ),
        ] {
            if !valid {
                return Err(ConfigError::Value(field));
            }
        }
        Ok(())
    }
}
