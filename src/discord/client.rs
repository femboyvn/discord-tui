use super::{convert, gateway::Gateway, intents, requests::Rest};
use crate::app::{AppEvent, Command};
use serenity::all::{ClientBuilder, GatewayError, Http};
use std::sync::Arc;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
    time::{Duration, timeout},
};

pub struct DiscordService {
    commands: mpsc::Sender<Command>,
    handle: JoinHandle<()>,
}

impl DiscordService {
    pub fn spawn(
        token: String,
        events: mpsc::Sender<AppEvent>,
        #[cfg(feature = "voice")] voice: Option<crate::voice::VoiceBridge>,
    ) -> Self {
        let (commands, rx) = mpsc::channel(128);
        let handle = tokio::spawn(async move {
            if let Err(error) = run(
                token,
                events.clone(),
                rx,
                #[cfg(feature = "voice")]
                voice,
            )
            .await
            {
                let _ = events.send(AppEvent::Fatal(error)).await;
            }
        });
        Self { commands, handle }
    }

    pub fn submit(&self, cmd: Command) -> Option<AppEvent> {
        self.commands
            .try_send(cmd)
            .err()
            .map(|e| e.into_inner().failure())
    }

    pub async fn shutdown(mut self) {
        drop(self.commands);
        if timeout(Duration::from_secs(2), &mut self.handle)
            .await
            .is_err()
        {
            self.handle.abort();
        }
    }
}

fn bot_http(token: &str) -> Result<Http, &'static str> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) || token.len() > 512 {
        return Err("Invalid bot token format");
    }
    Ok(Http::new(&format!("Bot {token}")))
}

fn classify(error: serenity::Error) -> &'static str {
    match error {
        serenity::Error::Gateway(
            GatewayError::DisallowedGatewayIntents | GatewayError::InvalidGatewayIntents,
        ) => {
            "Discord rejected the intents. Enable Server Members, Presence and Message Content for the bot."
        }
        serenity::Error::Gateway(GatewayError::InvalidAuthentication) => {
            "Discord rejected the bot token"
        }
        serenity::Error::Http(err) if err.status_code().is_some_and(|c| c.as_u16() == 401) => {
            "Discord rejected the bot token"
        }
        _ => "Discord connection failed. Check the network and the bot configuration.",
    }
}

async fn run(
    token: String,
    events: mpsc::Sender<AppEvent>,
    commands: mpsc::Receiver<Command>,
    #[cfg(feature = "voice")] voice: Option<crate::voice::VoiceBridge>,
) -> Result<(), &'static str> {
    let http = bot_http(&token)?;
    drop(token);
    let me = timeout(Duration::from_secs(25), http.get_current_user())
        .await
        .map_err(|_| "Discord login timed out")?
        .map_err(classify)?;
    if !me.bot {
        return Err("Only official bot accounts are supported");
    }
    let bot = me.id;
    if events
        .send(AppEvent::Authenticated(convert::user(&me)))
        .await
        .is_err()
    {
        return Ok(());
    }
    tracing::info!(target: "discord_tui", "Bot authenticated");
    let handler = Arc::new(Gateway {
        #[cfg(feature = "voice")]
        voice: voice.clone(),
        events: events.clone(),
        bot,
        links: Default::default(),
        awaiting_bot: Default::default(),
    });
    let builder = ClientBuilder::new_with_http(http, intents()).event_handler_arc(handler.clone());
    #[cfg(feature = "voice")]
    let builder = if let Some(voice) = &voice {
        use songbird::SerenityInit;
        builder.register_songbird_with(voice.manager.clone())
    } else {
        builder
    };
    let mut client = builder.await.map_err(classify)?;
    #[cfg(feature = "voice")]
    if let Some(v) = &voice {
        v.bind(&client, bot);
    }
    let rest = Rest {
        http: client.http.clone(),
        cache: client.cache.clone(),
        bot,
    };
    let shards = client.shard_manager.clone();
    tokio::select! {
        result = client.start_autosharded() => {
            result.map_err(classify)?;
            return Err("Discord session closed");
        }
        () = worker(rest, events, commands) => shards.shutdown_all().await,
        () = handler.monitor(&shards) => return Err("Gateway monitor stopped"),
    }
    Ok(())
}

async fn worker(rest: Rest, events: mpsc::Sender<AppEvent>, mut commands: mpsc::Receiver<Command>) {
    let mut requests = JoinSet::new();
    loop {
        tokio::select! {
            () = events.closed() => break,
            Some(result) = requests.join_next(), if !requests.is_empty() => {
                if result.is_err() {
                    let _ = events.send(AppEvent::Fatal("Discord worker stopped unexpectedly")).await;
                    break;
                }
            }
            command = commands.recv(), if requests.len() < 8 => {
                let Some(command) = command else { break };
                let rest = rest.clone();
                let events = events.clone();
                requests.spawn(async move {
                    let failure = command.failure();
                    if let Some(event) = rest.execute(command).await.unwrap_or(Some(failure)) {
                        let _ = events.send(event).await;
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bot_authorization_can_be_constructed() {
        let client = bot_http("synthetic").unwrap();
        assert_eq!(client.token(), "Bot synthetic");
        for input in ["", "Bearer synthetic", "Bot synthetic", "x\ny", "𝕥𝕠𝕜𝕖𝕟"] {
            assert!(bot_http(input).is_err());
        }
    }
    #[test]
    fn service_errors_never_include_response_content() {
        assert!(!classify(serenity::Error::Other("synthetic-private-payload")).contains("private"));
        assert!(
            classify(serenity::Error::Gateway(
                GatewayError::DisallowedGatewayIntents
            ))
            .contains("intents")
        );
    }
}
