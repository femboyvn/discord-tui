mod terminal;

use anyhow::Result;
use base64::Engine;
use clap::Parser;
use discord_tui::config::{Cli, Config};
use discord_tui::{
    app::AppState,
    mock,
    ui::{self, Theme},
};
use discord_tui::{
    app::{AppEvent, Effect},
    discord::DiscordService,
    input,
};
use std::{collections::VecDeque, io::Write, time::Duration};
use terminal::Session;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = Config::load(cli.config.as_deref())?;
    #[cfg(unix)]
    let shutdown = {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        // A signal-safe flag also works in sandboxes that block socket sends.
        let closing = Arc::new(AtomicBool::new(false));
        for signal in [SIGHUP, SIGINT, SIGTERM] {
            signal_hook::flag::register(signal, closing.clone())?;
        }
        async move {
            while !closing.load(Ordering::Acquire) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
    };
    #[cfg(not(unix))]
    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    tokio::select! {
        result = run(cli, config) => result,
        () = shutdown => Ok(()),
    }
}

async fn run(cli: Cli, config: Config) -> Result<()> {
    let mut terminal = Session::open(config.ui.mouse)?;
    let (events, mut incoming) = tokio::sync::mpsc::channel(512);
    let discord = if cli.demo {
        None
    } else {
        let Some(token) = terminal.token().await? else {
            return Ok(());
        };
        Some(DiscordService::spawn(token, events.clone()))
    };
    let storage = (!cli.demo).then(|| {
        discord_tui::storage::StorageService::spawn(
            discord_tui::storage::data_path(),
            cli.config
                .clone()
                .or_else(discord_tui::config::default_path),
            events.clone(),
        )
    });
    let mut app = if cli.demo {
        mock::demo()
    } else {
        AppState::new(Config::default())
    };
    app.config = config;
    let theme = Theme::detect();
    if cli.no_voice {
        app.config.voice.enabled = false;
    }
    let mut out = VecDeque::new();
    out.extend(app.start_at(
        cli.guild.map(|id| id.get().into()),
        cli.channel.map(|id| id.get().into()),
    ));
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut redraw = true;
    let mut view = ui::View::default();
    let mut last_size = ratatui::layout::Size::default();
    while !app.quit {
        while let Some(effect) = out.pop_front() {
            match effect {
                Effect::Discord(cmd) if cli.demo => {
                    for change in mock::respond(&app, cmd) {
                        out.extend(app.observe(change));
                    }
                }
                Effect::Discord(cmd) => {
                    if let Some(failure) = discord.as_ref().and_then(|d| d.submit(cmd)) {
                        out.extend(app.observe(failure));
                    }
                }
                Effect::Storage(cmd) => {
                    if let Some(s) = &storage {
                        s.submit(cmd);
                    }
                }
                Effect::Copy(user) => {
                    let value = base64::engine::general_purpose::STANDARD.encode(user.to_string());
                    let mut stdout = std::io::stdout().lock();
                    write!(stdout, "\x1b]52;c;{value}\x07")?;
                    stdout.flush()?;
                    app.status = format!("Requested clipboard copy · {user}");
                }
                _ => {}
            }
        }
        if redraw {
            terminal.screen.draw(|frame| {
                app.compact = frame.area().width < 90;
                last_size = frame.area().as_size();
                view = ui::draw(frame, &app, theme);
            })?;
        }
        tokio::select! {
            event=terminal.next()=>{
                out.extend(input::handle(&mut app,&view,event?));
                redraw=true;
            }
            Some(event)=incoming.recv()=>{
                if let AppEvent::Fatal(reason)=event {anyhow::bail!(reason);}
                out.extend(app.observe(event));
                redraw=true;
            }
            _=tick.tick()=>{
                redraw=app.tick() || terminal.screen.size()?!=last_size;
            }
        }
    }
    drop(terminal);
    drop(incoming);
    if let Some(s) = storage {
        s.shutdown().await;
    }
    if let Some(service) = discord {
        service.shutdown().await;
    }
    Ok(())
}
