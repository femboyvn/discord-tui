#![allow(dead_code)]
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use discord_tui::{
    app::{AppState, Effect},
    input,
    ui::{self, Hit, Theme, View},
};
use ratatui::{Terminal, backend::TestBackend};
use unicode_width::UnicodeWidthStr;

pub fn keyboard(app: &mut AppState, code: KeyCode, mods: KeyModifiers) -> Vec<Effect> {
    input::handle(app, &View::default(), Event::Key(KeyEvent::new(code, mods)))
}
pub fn key(app: &mut AppState, code: KeyCode) -> Vec<Effect> {
    keyboard(app, code, KeyModifiers::NONE)
}
pub fn ctrl(app: &mut AppState, c: char) -> Vec<Effect> {
    keyboard(app, KeyCode::Char(c), KeyModifiers::CONTROL)
}
pub fn type_text(app: &mut AppState, s: &str) {
    for ch in s.chars() {
        key(app, KeyCode::Char(ch));
    }
}
pub fn draw(app: &AppState, w: u16, h: u16) -> (View, String) {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut v = View::default();
    terminal
        .draw(|f| {
            v = ui::draw(f, app, Theme::truecolor());
        })
        .unwrap();
    let buf = terminal.backend().buffer();
    let text = (0..h)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0;
            while x < w {
                let symbol = buf[(x, y)].symbol();
                line.push_str(symbol);
                x += symbol.width().max(1) as u16;
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n");
    (v, text)
}
pub fn click(app: &mut AppState, hit: Hit, button: MouseButton) -> Vec<Effect> {
    let (v, text) = draw(app, 120, 34);
    let rect = v
        .regions
        .iter()
        .rev()
        .find(|(_, h)| *h == hit)
        .unwrap_or_else(|| panic!("Missing control in {text}"))
        .0;
    mouse(app, &v, rect.x, rect.y, MouseEventKind::Down(button))
}
pub fn mouse(
    app: &mut AppState,
    v: &View,
    column: u16,
    row: u16,
    kind: MouseEventKind,
) -> Vec<Effect> {
    input::handle(
        app,
        v,
        Event::Mouse(MouseEvent {
            column,
            row,
            kind,
            modifiers: KeyModifiers::NONE,
        }),
    )
}
