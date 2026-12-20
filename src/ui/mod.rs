mod chat;
mod dialogs;
mod layout;
mod markdown;
mod panels;
mod settings;
mod theme;

use crate::{
    app::{AppState, Focus, NavRow},
    models::*,
};
pub use layout::fits;
use layout::{Layout, region};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Clear, Paragraph},
};
pub use theme::Theme;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Control {
    Channels,
    Members,
    Switch,
    Search,
    Help,
    Settings,
    VoiceSettings,
    Mute,
    Deafen,
    Disconnect,
    Talk,
    Compose,
    Send,
    Latest,
    Cancel,
    Join,
    Archives,
    Forget,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Hit {
    Panel(Focus),
    Server(Option<GuildId>),
    Nav(NavRow),
    Post(ChannelId),
    Member(UserId),
    Message(MessageId),
    Reaction(MessageId, String),
    Control(Control),
    Option(usize),
    Slider(usize, u8),
    Backdrop,
    Modal,
}

#[derive(Default)]
pub struct View {
    pub regions: Vec<(Rect, Hit)>,
    pub overflow: u16,
    pub resize_notice: bool,
}

impl View {
    pub fn hit(&self, x: u16, y: u16) -> Option<&Hit> {
        self.regions
            .iter()
            .rev()
            .find(|(r, _)| r.contains(Position::new(x, y)))
            .map(|(_, h)| h)
    }
}

struct Canvas<'a, 'b> {
    frame: &'a mut Frame<'b>,
    t: Theme,
    view: View,
}

impl Canvas<'_, '_> {
    fn hit(&mut self, r: Rect, hit: Hit) {
        if !r.is_empty() {
            self.view.regions.push((r, hit));
        }
    }

    fn fill(&mut self, r: Rect, color: Color) {
        if r.is_empty() {
            return;
        }
        self.frame.render_widget(Clear, r);
        self.frame.render_widget(
            Block::default().style(Style::new().bg(color).fg(self.t.text)),
            r,
        );
    }

    fn styled(&mut self, r: Rect, s: &str, style: Style) -> u16 {
        if r.is_empty() {
            return 0;
        }
        let mut text = self.t.clean(s);
        let mut w = text.width();
        if w > usize::from(r.width) {
            let mut clipped = String::new();
            w = 0;
            for cluster in text.graphemes(true) {
                let next = w + cluster.width();
                if next >= usize::from(r.width) {
                    break;
                }
                clipped.push_str(cluster);
                w = next;
            }
            clipped.push(if self.t.ascii { '.' } else { '…' });
            w += 1;
            text = clipped.into();
        }
        self.frame.render_widget(
            Paragraph::new(text.as_ref()).style(style),
            region(r, 0, 0, r.width, 1),
        );
        w as u16
    }

    fn text(&mut self, r: Rect, s: &str, c: Color) -> u16 {
        self.styled(r, s, Style::new().fg(c))
    }

    fn bold(&mut self, r: Rect, s: &str, c: Color) -> u16 {
        self.styled(r, s, Style::new().fg(c).add_modifier(Modifier::BOLD))
    }

    fn centered(&mut self, r: Rect, s: &str, c: Color) {
        let x = r
            .width
            .saturating_sub(self.t.clean(s).width().min(u16::MAX as usize) as u16)
            / 2;
        self.bold(region(r, x, 0, r.width, 1), s, c);
    }

    fn button(&mut self, r: Rect, s: &str, c: Color, bg: Color, button: Control) {
        self.fill(r, bg);
        self.centered(r, s, c);
        self.hit(r, Hit::Control(button));
    }
}

pub fn draw(f: &mut Frame<'_>, app: &AppState, theme: Theme) -> View {
    let area = f.area();
    let mut canvas = Canvas {
        frame: f,
        t: theme,
        view: View::default(),
    };
    canvas.fill(area, theme.chat);
    let Some(l) = Layout::new(area, app) else {
        canvas.view.resize_notice = true;
        canvas.centered(
            region(area, 0, area.height / 2, area.width, 1),
            "Resize to at least 60 x 14",
            theme.text,
        );
        return canvas.view;
    };
    canvas.chat(l.chat, app, l.compact);
    if l.overlay {
        canvas
            .frame
            .buffer_mut()
            .set_style(l.chat, Style::new().fg(theme.muted).bg(theme.rail));
        canvas.hit(l.chat, Hit::Backdrop);
    }
    canvas.servers(l.rail, app);
    canvas.channels(l.sidebar, app);
    canvas.members(l.members, app);
    canvas.status(l.status, app);
    if let Some(dialog) = &app.dialog {
        canvas.dialog(area, dialog, app);
    }
    canvas.view
}

fn row(r: Rect, y: u16) -> Rect {
    region(r, 0, y, r.width, 1)
}

fn inset(r: Rect, n: u16) -> Rect {
    region(r, n, 0, r.width.saturating_sub(n * 2), r.height)
}

fn start_index(chosen: usize, len: usize, capacity: u16) -> usize {
    let cap = capacity as usize;
    chosen
        .saturating_sub(cap.saturating_sub(1))
        .min(len.saturating_sub(cap))
}
