mod terminal;

use anyhow::Result;
use clap::Parser;
use crossterm::event::{Event, KeyCode, KeyModifiers};
use discord_tui::config::{Cli, Config};
use ratatui::widgets::Paragraph;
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
    if !cli.demo && terminal.token().await?.is_none() {
        return Ok(());
    }
    loop {
        terminal.screen.draw(|frame| {
            frame.render_widget(Paragraph::new("discord-tui    Ctrl+C Quit"), frame.area());
        })?;
        if let Event::Key(k) = terminal.next().await?
            && k.code == KeyCode::Char('c')
            && k.modifiers.contains(KeyModifiers::CONTROL)
        {
            return Ok(());
        }
    }
}
