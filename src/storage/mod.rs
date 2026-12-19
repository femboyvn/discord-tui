//! The only types that cross the file boundary are preferences and ID pairs.
use crate::{
    app::AppEvent,
    config::Config,
    models::{ChannelId, UserId},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tokio::{sync::mpsc, task::JoinHandle};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DmIds {
    pub channel_id: ChannelId,
    pub recipient_id: UserId,
}

pub enum StorageCommand {
    Load(UserId),
    Remember(UserId, DmIds),
    Forget(UserId, ChannelId),
    Save(Box<Config>),
}

pub fn data_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|p| p.join("discord-tui"))
}

pub struct StorageService {
    commands: mpsc::UnboundedSender<StorageCommand>,
    worker: JoinHandle<()>,
}

impl StorageService {
    pub fn spawn(
        root: Option<PathBuf>,
        preferences: Option<PathBuf>,
        events: mpsc::Sender<AppEvent>,
    ) -> Self {
        let (commands, mut rx) = mpsc::unbounded_channel();
        // A single ordered writer prevents an older save racing a forget.
        let worker = tokio::task::spawn_blocking(move || {
            while let Some(command) = rx.blocking_recv() {
                let result = execute(root.as_deref(), preferences.as_deref(), command).unwrap_or({
                    Some(AppEvent::Notice(
                        "Local storage error · check data and config files",
                    ))
                });
                if let Some(event) = result {
                    let _ = events.blocking_send(event);
                }
            }
        });
        Self { commands, worker }
    }

    pub fn submit(&self, command: StorageCommand) {
        let _ = self.commands.send(command);
    }

    pub async fn shutdown(self) {
        drop(self.commands);
        let _ = self.worker.await;
    }
}

fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn execute(
    root: Option<&Path>,
    preferences: Option<&Path>,
    cmd: StorageCommand,
) -> io::Result<Option<AppEvent>> {
    use StorageCommand::*;
    let bot = match cmd {
        Save(config) => {
            config.validate().map_err(io::Error::other)?;
            let path = preferences.ok_or(io::ErrorKind::NotFound)?;
            let data = toml::to_string_pretty(&*config).map_err(io::Error::other)?;
            atomic(path, data.as_bytes())?;
            return Ok(Some(AppEvent::Notice("Settings saved")));
        }
        Load(bot) | Remember(bot, _) | Forget(bot, _) => bot,
    };
    let path = root
        .ok_or(io::ErrorKind::NotFound)?
        .join("accounts")
        .join(bot.to_string())
        .join("dm-index.json");
    let mut entries: Vec<DmIds> = match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    match cmd {
        Load(bot) => return Ok(Some(AppEvent::Remembered(bot, entries))),
        Remember(_, dm) => {
            if entries.contains(&dm) {
                return Ok(None);
            }
            entries.retain(|e| e.channel_id != dm.channel_id && e.recipient_id != dm.recipient_id);
            entries.push(dm);
        }
        Forget(_, id) => entries.retain(|e| e.channel_id != id),
        Save(_) => unreachable!(),
    }
    atomic(&path, &serde_json::to_vec(&entries)?)?;
    Ok(None)
}
