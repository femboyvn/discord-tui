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
        std::panic::set_hook(Box::new(|_| {
            restore();
            eprintln!("Unexpected failure. Closing the terminal session.");
        }));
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
        if terminal::supports_keyboard_enhancement().unwrap_or(false) {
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

    pub fn keyboard_release(&self) -> bool {
        ENHANCED.load(Ordering::Acquire)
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
