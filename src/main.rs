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
    use clap::error::ErrorKind;
    let cli = Cli::try_parse().unwrap_or_else(|error| {
        // Clap normally repeats invalid values, which could include a token
        // accidentally pasted on the command line.
        let hint = match error.kind() {
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => error.exit(),
            ErrorKind::MissingRequiredArgument => "--channel requires --guild.",
            ErrorKind::ValueValidation => "Guild and channel IDs must be positive integers.",
            _ => "Invalid arguments. Supply a bot token through the environment or masked prompt.",
        };
        eprintln!("{hint} Run discord-tui --help for usage.");
        std::process::exit(2)
    });
    if cli.list_audio_devices {
        let list = discord_tui::voice::DeviceList::available();
        let theme = Theme::detect();
        for (kind, devices) in [("Inputs", list.inputs), ("Outputs", list.outputs)] {
            println!("{kind}");
            if devices.is_empty() {
                println!("  (none available)");
            }
            for device in devices {
                println!("  {}", theme.clean(&device));
            }
        }
        return Ok(());
    }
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
        failure = terminal::worker_failure() => failure,
        result = run(cli, config) => result,
        () = shutdown => Ok(()),
    }
}

async fn run(cli: Cli, config: Config) -> Result<()> {
    let mut terminal = Session::open(config.ui.mouse)?;
    let (events, mut incoming) = tokio::sync::mpsc::channel(512);
    let voice_disabled = cli.no_voice || (!cfg!(feature = "voice") && !cli.demo);
    #[cfg(feature = "voice")]
    let mut voice = (!cli.demo && !voice_disabled && config.voice.enabled)
        .then(|| discord_tui::voice::VoiceService::spawn(events.clone()));
    let discord = if cli.demo {
        None
    } else {
        let Some(token) = terminal.token().await? else {
            return Ok(());
        };
        Some(DiscordService::spawn(
            token,
            events.clone(),
            #[cfg(feature = "voice")]
            voice.as_ref().map(|service| service.bridge()),
        ))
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
    app.voice_disabled = voice_disabled;
    app.capabilities.keyboard = terminal.keyboard_release();
    let mut demo_tick = 0u64;
    let mut out = VecDeque::new();
    out.extend(app.start_at(
        cli.guild.map(|id| id.get().into()),
        cli.channel.map(|id| id.get().into()),
    ));
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut redraw = true;
    let mut view = ui::View::default();
    let mut last_size = ratatui::layout::Size::default();
    let mut batch = Vec::with_capacity(128);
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
                Effect::Voice(cmd) if cli.demo => {
                    for event in mock::voice(&app, cmd) {
                        out.extend(app.observe(event));
                    }
                }
                #[cfg(feature = "voice")]
                Effect::Voice(cmd) => {
                    if let Some(service) = &mut voice {
                        service.submit(cmd);
                    }
                }
                #[cfg(not(feature = "voice"))]
                Effect::Voice(_) => app.status = "Voice unavailable in this build".into(),
            }
        }
        if redraw {
            terminal.screen.draw(|frame| {
                app.compact = frame.area().width < 90;
                last_size = frame.area().as_size();
                view = ui::draw(frame, &app, theme);
            })?;
            // Some terminals report a new size only on the periodic poll.
            if view.resize_notice {
                out.extend(app.suspend_controls());
                if !out.is_empty() {
                    redraw = false;
                    continue;
                }
            }
        }
        tokio::select! {
            event = terminal.next() => {
                use crossterm::event::{Event, MouseEvent, MouseEventKind};
                let event = event?;
                redraw = !matches!(
                    event,
                    Event::Mouse(MouseEvent { kind: MouseEventKind::Moved, .. })
                );
                out.extend(input::handle(&mut app, &view, event));
            }
            count = incoming.recv_many(&mut batch, 128) => {
                if count == 0 {
                    break;
                }
                for event in &batch {
                    if let AppEvent::Fatal(reason) = event {
                        anyhow::bail!(*reason);
                    }
                }
                out.extend(app.observe_batch(batch.drain(..)));
                redraw = true;
            }
            _ = tick.tick() => {
                redraw = app.tick() || terminal.screen.size()? != last_size;
                if cli.demo && app.call.connected {
                    demo_tick = demo_tick.wrapping_add(1);
                    mock::activity(&mut app, demo_tick);
                    redraw = true;
                }
            }
        }
    }
    drop(terminal);
    drop(incoming);
    #[cfg(feature = "voice")]
    if let Some(service) = voice {
        service.shutdown().await;
    }
    if let Some(s) = storage {
        s.shutdown().await;
    }
    if let Some(service) = discord {
        service.shutdown().await;
    }
    Ok(())
}
