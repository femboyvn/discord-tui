use crate::app::{AppState, Focus};
use ratatui::layout::Rect;

pub struct Layout {
    pub rail: Rect,
    pub sidebar: Rect,
    pub members: Rect,
    pub chat: Rect,
    pub status: Rect,
    pub compact: bool,
    pub overlay: bool,
}

pub fn fits(width: u16, height: u16) -> bool {
    width >= 60 && height >= 14
}

pub fn region(area: Rect, x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect::new(
        area.x.saturating_add(x),
        area.y.saturating_add(y),
        w.min(area.width.saturating_sub(x)),
        h.min(area.height.saturating_sub(y)),
    )
}

impl Layout {
    pub fn new(area: Rect, app: &AppState) -> Option<Self> {
        let (w, h) = (area.width, area.height);
        if !fits(w, h) {
            return None;
        }
        let compact = w < 90;
        let narrow = w < 120;
        let show_nav = !compact && app.config.ui.show_channel_sidebar;
        let show_members = !compact && app.config.ui.show_members && app.guild.is_some();
        let overlay_nav = !show_nav && matches!(app.focus, Focus::Channels | Focus::Servers);
        let overlay_members = !show_members && app.focus == Focus::Members && app.guild.is_some();
        let rail_w = if compact && !overlay_nav { 0 } else { 6 };
        let nav_w = if show_nav || overlay_nav {
            if narrow && !compact { 21 } else { 26 }
        } else {
            0
        };
        let members_w = if show_members || overlay_members {
            if narrow && !compact { 19 } else { 23 }
        } else {
            0
        };
        let start = if overlay_nav { 0 } else { rail_w + nav_w };
        let end = if overlay_members { w } else { w - members_w };
        Some(Self {
            rail: region(area, 0, 0, rail_w, h - 1),
            sidebar: region(area, rail_w, 0, nav_w, h - 1),
            members: region(area, w - members_w, 0, members_w, h - 1),
            chat: region(area, start, 0, end - start, h - 1),
            status: region(area, 0, h - 1, w, 1),
            compact: compact || !show_nav,
            overlay: overlay_nav || overlay_members,
        })
    }
}
