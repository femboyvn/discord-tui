use super::*;
use crate::app::Hold;

impl Canvas<'_, '_> {
    pub(super) fn servers(&mut self, r: Rect, app: &AppState) {
        if r.is_empty() {
            return;
        }
        let t = self.t;
        self.fill(r, t.rail);
        self.hit(r, Hit::Panel(Focus::Servers));
        let mut unread = std::collections::HashSet::new();
        for (id, chat) in &app.chats {
            if chat.unread > 0
                && let Some(room) = app.rooms.get(id)
            {
                unread.insert(room.guild);
            }
        }
        let start = start_index(app.server_index(), app.guilds.len() + 1, r.height / 3);
        for (i, gid) in app
            .servers()
            .enumerate()
            .skip(start)
            .take((r.height / 3) as usize)
        {
            let active = gid == app.guild;
            let focused = app.focus == Focus::Servers && app.server_cursor == gid;
            let label = gid
                .map(|id| {
                    app.guilds[&id]
                        .name
                        .split_whitespace()
                        .filter_map(|s| s.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase()
                })
                .unwrap_or_else(|| "◉".into());
            let slot = region(r, 0, ((i - start) * 3) as u16, r.width, 3);
            let line = row(slot, 1);
            self.fill(
                inset(line, 1),
                if active || focused { t.accent } else { t.chat },
            );
            self.centered(
                inset(line, 1),
                &label,
                if active { Color::White } else { t.text },
            );
            if active || focused {
                self.bold(line, if focused { "›" } else { "▌" }, Color::White);
            }
            if unread.contains(&gid) {
                self.text(region(line, 5, 0, 1, 1), "●", t.danger);
            }
            self.hit(slot, Hit::Server(gid));
        }
    }

    pub(super) fn channels(&mut self, r: Rect, app: &AppState) {
        if r.is_empty() {
            return;
        }
        let t = self.t;
        self.fill(r, t.side);
        self.hit(r, Hit::Panel(Focus::Channels));
        self.bold(
            inset(row(r, 1), 2),
            app.server().map_or("Direct Messages", |g| g.name.as_str()),
            t.text,
        );
        self.text(region(r, r.width - 3, 1, 2, 1), "⌄", t.muted);
        self.hit(region(r, 0, 0, r.width, 3), Hit::Control(Control::Switch));
        let account_h = 3;
        let voice_h = if app.call.channel.is_some() { 6 } else { 0 };
        let list = region(r, 0, 3, r.width, r.height - 3 - account_h - voice_h);
        let rows = app.nav_rows();
        let cursor = app.nav_index(&rows);
        let start = start_index(cursor, rows.len(), list.height);
        for (i, nav) in rows
            .into_iter()
            .enumerate()
            .skip(start)
            .take(list.height as usize)
        {
            let line = row(list, (i - start) as u16);
            let focused = app.focus == Focus::Channels
                && i == cursor
                && app.nav_cursor.is_none_or(|row| row == nav);
            if focused {
                self.fill(inset(line, 1), t.selected);
            }
            self.hit(line, Hit::Nav(nav));
            match nav {
                NavRow::NewDm => {
                    self.bold(inset(line, 2), "+  New message", t.link);
                }
                NavRow::Participant(id) => {
                    let v = app.server().and_then(|g| g.voice.get(&id));
                    let state = if v.is_some_and(|p| p.deaf) {
                        "[D]"
                    } else if v.is_some_and(|p| p.muted || p.suppressed) {
                        "[M]"
                    } else if app.speaking(id) {
                        ")))"
                    } else {
                        ""
                    };
                    self.text(
                        region(line, 5, 0, 2, 1),
                        "●",
                        if state == ")))" { t.good } else { t.muted },
                    );
                    self.text(region(line, 7, 0, r.width - 11, 1), &app.name(id), t.text);
                    self.text(region(line, r.width - 4, 0, 3, 1), state, t.good);
                }
                NavRow::Room(id) => {
                    let room = &app.rooms[&id];
                    let active = app.channel == Some(id);
                    let unread = app.chats.get(&id).map_or(0, |chat| chat.unread);
                    if active {
                        self.fill(inset(line, 1), t.selected);
                    }
                    if room.kind == Kind::Category {
                        let arrow = if app.collapsed.contains(&id) {
                            "›"
                        } else {
                            "⌄"
                        };
                        self.bold(
                            inset(line, 1),
                            &format!("{arrow} {}", room.name.to_uppercase()),
                            t.muted,
                        );
                    } else {
                        let prefix = if room.kind == Kind::Thread { 4 } else { 2 };
                        let badge = if unread > 0 {
                            unread.min(999).to_string()
                        } else if room.kind.voice() {
                            let n = app.server().map_or(0, |g| {
                                g.voice.values().filter(|v| v.channel == id).count()
                            });
                            if room.limit > 0 {
                                format!("{n}/{}", room.limit)
                            } else {
                                n.to_string()
                            }
                        } else if room.archived {
                            "arc".to_owned()
                        } else {
                            String::new()
                        };
                        let end = r.width.saturating_sub(badge.len() as u16 + 2);
                        let fg = if active || focused || unread > 0 {
                            t.text
                        } else {
                            t.muted
                        };
                        if let Some(presence) = room.recipient.and_then(|id| app.dm_presence(id)) {
                            let (symbol, color) = t.presence(presence);
                            self.text(region(line, prefix, 0, 1, 1), symbol, color);
                            self.text(
                                region(line, prefix + 2, 0, end.saturating_sub(prefix + 2), 1),
                                &room.name,
                                fg,
                            );
                        } else {
                            self.text(
                                region(line, prefix, 0, end.saturating_sub(prefix), 1),
                                &room.label(),
                                fg,
                            );
                        }
                        self.bold(
                            region(line, end, 0, r.width - end, 1),
                            &badge,
                            if unread > 0 { t.danger } else { t.muted },
                        );
                    }
                }
            }
            if focused {
                self.bold(line, "›", t.link);
            }
        }
        if voice_h > 0 {
            self.voice_panel(
                region(r, 0, r.height - voice_h - account_h, r.width, voice_h),
                app,
            );
        }
        let user = region(r, 0, r.height - 3, r.width, 3);
        self.fill(user, t.rail);
        self.text(
            region(user, 1, 0, 1, 1),
            "●",
            if app.connected { t.good } else { t.idle },
        );
        self.bold(
            region(user, 3, 0, r.width - 9, 1),
            app.me.as_ref().map_or("Connecting…", |u| u.name.as_str()),
            t.text,
        );
        self.styled(
            region(user, r.width - 6, 0, 5, 1),
            " APP ",
            Style::new().bg(t.accent).fg(Color::White),
        );
        if !app.voice_enabled() {
            self.button(
                inset(row(user, 1), 1),
                "F2  Settings",
                t.text,
                t.rail,
                Control::Settings,
            );
            return;
        }
        let w = (r.width - 2) / 3;
        for (i, (label, c, control)) in [
            (
                if app.call.unmuted { "Mic" } else { "Muted" },
                if app.call.unmuted { t.good } else { t.danger },
                Control::Mute,
            ),
            (
                if app.call.deaf { "Deaf" } else { "Audio" },
                if app.call.deaf { t.danger } else { t.text },
                Control::Deafen,
            ),
            ("⚙ F2", t.text, Control::Settings),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                region(user, 1 + i as u16 * w, 1, w, 1),
                label,
                c,
                t.rail,
                control,
            );
        }
    }

    fn voice_panel(&mut self, r: Rect, app: &AppState) {
        let t = self.t;
        self.fill(r, t.rail);
        let latency = app
            .call
            .latency
            .map(|ms| format!("GW {ms}ms"))
            .unwrap_or_default();
        let x = r.width.saturating_sub(latency.len() as u16 + 1);
        let status = if !app.call.connected {
            "Connecting…"
        } else if x > 16 {
            "Voice connected"
        } else {
            "Connected"
        };
        self.bold(
            region(r, 1, 0, x.saturating_sub(2), 1),
            status,
            if app.call.connected { t.good } else { t.idle },
        );
        self.text(region(r, x, 0, r.width, 1), &latency, t.muted);
        if let Some(server) = app.call.guild.and_then(|id| app.guilds.get(&id)) {
            self.bold(inset(row(r, 1), 1), &server.name, t.text);
        }
        if let Some(room) = app.call.channel.and_then(|id| app.rooms.get(&id)) {
            self.text(region(r, 1, 2, r.width - 7, 1), &room.label(), t.text);
        }
        self.button(
            region(r, r.width - 5, 2, 4, 1),
            "× F7",
            t.danger,
            t.rail,
            Control::Disconnect,
        );
        let mouse = app.can_hold(Hold::Mouse);
        let key = app.can_hold(Hold::Key);
        let (label, color) = if app.call.transmitting {
            ("Speaking", t.good)
        } else if !app.can_speak() {
            ("Listen only", t.input)
        } else if !app.capabilities.focus || !app.focused {
            ("Check focus", t.input)
        } else if app.call.mode == crate::config::InputMode::OpenMicrophone {
            ("Open mic · F5", t.input)
        } else if mouse {
            ("Hold to Talk", t.accent)
        } else if key {
            ("F8 Talk", t.input)
        } else if app.config.ui.mouse {
            ("Click to enable", t.input)
        } else {
            ("Hold unavailable", t.input)
        };
        self.button(
            inset(row(r, 3), 1),
            label,
            if color == t.input {
                t.muted
            } else {
                Color::White
            },
            color,
            Control::Talk,
        );
        let bar = region(r, 1, 4, r.width - 2, 1);
        self.text(bar, "IN", t.muted);
        let n = usize::from(app.call.level) * usize::from(bar.width - 3) / 100;
        self.text(region(bar, 3, 0, bar.width - 3, 1), &"|".repeat(n), t.good);
        self.button(
            inset(row(r, 5), 1),
            "F9  Voice & Audio",
            t.link,
            t.rail,
            Control::VoiceSettings,
        );
    }

    pub(super) fn members(&mut self, r: Rect, app: &AppState) {
        if r.is_empty() {
            return;
        }
        let Some(g) = app.server() else {
            return;
        };
        let t = self.t;
        self.fill(r, t.side);
        self.hit(r, Hit::Panel(Focus::Members));
        self.bold(
            inset(row(r, 1), 2),
            &format!("MEMBERS — {}", g.count),
            t.text,
        );
        let lines = r.height - 3;
        let start = start_index(app.member_index, g.roster.len(), lines);
        for (i, member_row) in g.roster.iter().enumerate().skip(start).take(lines as usize) {
            let line = row(r, (i - start) as u16 + 3);
            match member_row {
                MemberRow::Group(label, n) => {
                    self.bold(inset(line, 2), &format!("{label} — {n}"), t.muted);
                }
                MemberRow::Person(id) => {
                    let Some(m) = g.members.get(id) else {
                        continue;
                    };
                    let focused = app.focus == Focus::Members && app.member_index == i;
                    if focused {
                        self.fill(inset(line, 1), t.selected);
                        self.bold(line, "›", t.link);
                    }
                    let p = g.presence(*id);
                    let (symbol, c) = t.presence(p);
                    self.text(region(line, 2, 0, 1, 1), symbol, c);
                    let suffix = if m.user.bot {
                        " APP"
                    } else if app.speaking(*id) {
                        " )))"
                    } else {
                        ""
                    };
                    let w = self.text(
                        region(line, 4, 0, r.width - 5 - suffix.len() as u16, 1),
                        &m.user.name,
                        if p == Presence::Offline {
                            t.muted
                        } else {
                            t.text
                        },
                    );
                    self.text(region(line, 4 + w, 0, 5, 1), suffix, t.link);
                    self.hit(line, Hit::Member(*id));
                }
            }
        }
    }

    pub(super) fn status(&mut self, r: Rect, app: &AppState) {
        let t = self.t;
        self.fill(r, t.rail);
        let tag = if app.demo {
            " DEMO "
        } else if app.connected {
            " LIVE "
        } else {
            " WAIT "
        };
        self.styled(
            r,
            tag,
            Style::new().fg(Color::White).bg(if app.demo {
                t.accent
            } else if app.connected {
                t.good
            } else {
                t.idle
            }),
        );
        let hint = if !app.status.is_empty() {
            &app.status
        } else if app.focus == Focus::Composer && r.width < 68 {
            "Enter Send   Ctrl+J New line"
        } else if app.focus == Focus::Composer {
            "Enter Send   Ctrl+J New line   Esc Back"
        } else if app.room().is_some_and(|room| room.kind.posts()) {
            "↑ ↓ Browse   Ctrl+F Find post"
        } else if r.width >= 110 && !app.voice_enabled() {
            "Tab Focus   Ctrl+K Switch   i Compose   m Moderate   F2 Settings"
        } else if r.width >= 110 {
            "Tab Focus   Ctrl+K Switch   i Compose   m Moderate   F8 Talk   F9 Audio"
        } else if r.width >= 66 {
            "Tab Focus   i Compose   Ctrl+K Switch"
        } else {
            "Tab Focus   i Type   Ctrl+K Find"
        };
        self.text(
            region(r, 8, 0, r.width - 28, 1),
            hint,
            if app.status.is_empty() {
                t.muted
            } else {
                t.text
            },
        );
        self.button(
            region(r, r.width - 19, 0, 7, 1),
            "F1 Help",
            t.text,
            t.rail,
            Control::Help,
        );
        self.text(region(r, r.width - 11, 0, 11, 1), "Ctrl+C Quit", t.text);
    }
}
