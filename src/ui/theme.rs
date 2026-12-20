use crate::models::Presence;
use ratatui::style::Color;
use std::{borrow::Cow, env};

#[derive(Clone, Copy)]
pub struct Theme {
    pub rail: Color,
    pub side: Color,
    pub chat: Color,
    pub input: Color,
    pub selected: Color,
    pub accent: Color,
    pub text: Color,
    pub muted: Color,
    pub good: Color,
    pub idle: Color,
    pub danger: Color,
    pub link: Color,
    pub ascii: bool,
}

impl Theme {
    pub fn truecolor() -> Self {
        Self {
            rail: Color::Rgb(30, 31, 34),
            side: Color::Rgb(43, 45, 49),
            chat: Color::Rgb(49, 51, 56),
            input: Color::Rgb(56, 58, 64),
            selected: Color::Rgb(64, 66, 73),
            accent: Color::Rgb(88, 101, 242),
            text: Color::Rgb(219, 222, 225),
            muted: Color::Rgb(148, 155, 164),
            good: Color::Rgb(35, 165, 90),
            idle: Color::Rgb(240, 178, 50),
            danger: Color::Rgb(242, 63, 67),
            link: Color::Rgb(104, 186, 255),
            ascii: false,
        }
    }
    pub fn portable() -> Self {
        let c = Color::Indexed;
        Self {
            rail: c(234),
            side: c(236),
            chat: c(237),
            input: c(238),
            selected: c(240),
            accent: c(63),
            text: c(253),
            muted: c(247),
            good: c(35),
            idle: c(214),
            danger: c(203),
            link: c(75),
            ascii: true,
        }
    }
    pub fn detect() -> Self {
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|k| env::var(k).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default()
            .to_lowercase();
        let mut theme = match env::var("COLORTERM").as_deref() {
            Ok("truecolor" | "24bit") => Self::truecolor(),
            _ => Self::portable(),
        };
        theme.ascii = !(cfg!(windows) || locale.contains("utf-8") || locale.contains("utf8"));
        theme
    }
    pub fn presence(self, p: Presence) -> (&'static str, Color) {
        match p {
            Presence::Online => ("●", self.good),
            Presence::Idle => ("◐", self.idle),
            Presence::Busy => ("⊖", self.danger),
            Presence::Offline => ("○", self.muted),
        }
    }

    /// Escape sequences and bidi overrides in a remote display name must not
    /// reach the terminal, including inside menus and confirmation prompts.
    pub fn clean<'a>(self, text: &'a str) -> Cow<'a, str> {
        let unsafe_char = |c: char| {
            c.is_control()
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                || (self.ascii && !c.is_ascii())
        };
        if !text.chars().any(unsafe_char) {
            return Cow::Borrowed(text);
        }
        Cow::Owned(
            text.chars()
                .map(|ch| {
                    if !unsafe_char(ch) {
                        ch
                    } else {
                        match ch {
                            '●' | '◉' => '*',
                            '○' => 'o',
                            '◐' => '~',
                            '⊖' => '-',
                            '━' | '─' | '—' | '–' => '-',
                            '│' | '▌' => '|',
                            '←' => '<',
                            '↑' => '^',
                            '↓' => 'v',
                            '↳' | '▶' | '›' | '→' => '>',
                            '⌄' | '▼' => 'v',
                            '▴' => '^',
                            '♪' => 'V',
                            '☷' => '=',
                            '▧' => '#',
                            '·' => '-',
                            '⚙' => '@',
                            '×' => 'x',
                            '…' => '.',
                            c if c.is_control() => ' ',
                            _ => '?',
                        }
                    }
                })
                .collect(),
        )
    }
}
