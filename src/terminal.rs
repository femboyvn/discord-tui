use std::{
    env,
    io::{self, IsTerminal, Stdout},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, bail, ensure};
use crossterm::{
    cursor::{Hide, Show},
    event::{
        DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
        EnableFocusChange, EnableMouseCapture, Event, EventStream, KeyCode, KeyEventKind,
        KeyModifiers, KeyboardEnhancementFlags as Flags, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::StreamExt;
use ratatui::{Terminal, backend::CrosstermBackend, widgets::Paragraph};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static ENHANCED: AtomicBool = AtomicBool::new(false);
static WORKER_FAILED: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn install_panic_hook() {
    let owner = std::thread::current().id();
    std::panic::set_hook(Box::new(move |_| {
        if std::thread::current().id() == owner {
            restore();
            eprintln!("Unexpected failure. Closing the terminal session.");
        } else {
            // Tokio can catch task panics. Never restore echo from a
            // background thread while the owner is still processing input.
            WORKER_FAILED.notify_one();
        }
    }));
}

pub async fn worker_failure() -> Result<()> {
    WORKER_FAILED.notified().await;
    bail!("Background service failed. Closing the terminal session.")
}

/// Owns raw mode even during partial initialization. Never include a panic
/// payload in diagnostics, since third-party errors may contain user data.
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        restore();
    }
}

fn restore() {
    if ACTIVE.swap(false, Ordering::AcqRel) {
        let mut stdout = io::stdout();
        if ENHANCED.swap(false, Ordering::AcqRel) {
            let _ = execute!(stdout, PopKeyboardEnhancementFlags);
        }
        let _ = execute!(
            stdout,
            DisableMouseCapture,
            DisableBracketedPaste,
            DisableFocusChange
        );
        let _ = execute!(stdout, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

pub struct Session {
    pub screen: Terminal<CrosstermBackend<Stdout>>,
    pub input: EventStream,
    _restore: Restore,
}

impl Session {
    pub fn open(mouse: bool) -> Result<Self> {
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "An interactive terminal is required"
        );
        install_panic_hook();
        terminal::enable_raw_mode()?;
        ACTIVE.store(true, Ordering::Release);
        let guard = Restore;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            Hide,
            EnableBracketedPaste,
            EnableFocusChange
        )?;
        if mouse {
            execute!(stdout, EnableMouseCapture)?;
        }
        // A multiplexer may forward keyboard flags but drop the device
        // attributes reply, blocking Crossterm's capability query in raw
        // mode. Request events directly on Unix. Only a received F8 release
        // enables keyboard talk. Windows supplies native key events.
        if cfg!(unix) {
            execute!(
                stdout,
                PushKeyboardEnhancementFlags(
                    Flags::DISAMBIGUATE_ESCAPE_CODES | Flags::REPORT_EVENT_TYPES
                )
            )?;
            ENHANCED.store(true, Ordering::Release);
        }
        let screen = Terminal::new(CrosstermBackend::new(stdout))?;
        Ok(Self {
            screen,
            input: EventStream::new(),
            _restore: guard,
        })
    }

    pub async fn token(&mut self) -> Result<Option<String>> {
        match env::var("DISCORD_BOT_TOKEN") {
            Ok(token) if !token.trim().is_empty() => return validate(token).map(Some),
            Err(env::VarError::NotUnicode(_)) => bail!("Invalid DISCORD_BOT_TOKEN"),
            _ => {}
        }
        let mut secret = String::new();
        loop {
            self.screen.draw(|frame| {
                let area = frame.area();
                frame.render_widget(
                    Paragraph::new(format!("\n  discord-tui    Official bot login\n\n  Bot token   {}\n\n  Enter  Sign in     Ctrl+C  Quit", "*".repeat(secret.chars().count().min(64)))),
                    area,
                );
            })?;
            match self.next().await? {
                Event::Key(k) if k.kind != KeyEventKind::Release => match k.code {
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(None);
                    }
                    KeyCode::Enter if !secret.trim().is_empty() => {
                        return validate(secret).map(Some);
                    }
                    KeyCode::Backspace => {
                        secret.pop();
                    }
                    KeyCode::Char(c) if !c.is_control() && secret.len() < 512 => secret.push(c),
                    _ => {}
                },
                Event::Paste(text) if secret.len() + text.len() <= 512 => {
                    secret.push_str(text.trim())
                }
                _ => {}
            }
        }
    }

    pub async fn next(&mut self) -> Result<Event> {
        self.input
            .next()
            .await
            .context("Terminal input closed")?
            .context("Terminal read failed")
    }
}

fn validate(value: String) -> Result<String> {
    let token = value.trim();
    ensure!(
        token.len() <= 512 && token.bytes().all(|b| b.is_ascii_graphic()),
        "Invalid bot token format"
    );
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn background_panics_wake_the_owner_without_exposing_the_payload() {
        let original = std::panic::take_hook();
        install_panic_hook();
        let worker = std::thread::spawn(|| panic!("synthetic private data"));
        let _ = worker.join();
        std::panic::set_hook(original);
        let error = tokio::time::timeout(std::time::Duration::from_secs(1), worker_failure())
            .await
            .expect("the owner must close the terminal")
            .unwrap_err();
        assert!(!error.to_string().contains("synthetic"));
    }
}
