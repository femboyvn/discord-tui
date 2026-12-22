use super::*;
use chrono::Local;

fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut lines = vec![];
    for line in text.split('\n') {
        let (mut value, mut len) = (String::new(), 0);
        for ch in line.graphemes(true) {
            if len + ch.width() > width && len > 0 {
                lines.push(std::mem::take(&mut value));
                len = 0;
            }
            len += ch.width();
            value.push_str(ch);
        }
        lines.push(value);
    }
    lines
}

impl Canvas<'_, '_> {
    pub(super) fn chat(&mut self, r: Rect, app: &AppState, compact: bool) {
        let t = self.t;
        self.hit(r, Hit::Panel(Focus::Chat));
        let header = region(r, 0, 0, r.width, 3);
        self.fill(header, t.chat);
        let line = row(header, 1);
        let mut start = 2;
        if compact {
            self.compact_call(row(header, 0), app);
            self.button(
                region(line, 1, 0, 4, 1),
                "☰",
                t.link,
                t.chat,
                Control::Channels,
            );
            start = 6;
        }
        let mut end = r.width - 1;
        if app.guild.is_some() {
            end -= 9;
            self.button(
                region(line, end, 0, 9, 1),
                "Members",
                t.muted,
                t.chat,
                Control::Members,
            );
        }
        end -= 8;
        self.button(
            region(line, end, 0, 8, 1),
            "Search",
            t.text,
            t.rail,
            Control::Search,
        );
        if let Some(room) = app.room() {
            // A compact view has no server sidebar. Identify both sides
            // when browsing a different server from the active call.
            if compact
                && app.call.guild.is_some()
                && app.call.guild != room.guild
                && let Some(server) = app.server()
            {
                let width = (end - start - 4) / 2;
                start += self.bold(region(line, start, 0, width, 1), &server.name, t.text);
                self.text(region(line, start, 0, 3, 1), " / ", t.muted);
                start += 3;
            }
            let used = self.bold(
                region(line, start, 0, end - start - 1, 1),
                &room.label(),
                t.text,
            );
            start += used + 1;
            if let Some(presence) = room.recipient.and_then(|id| app.dm_presence(id)) {
                let (symbol, color) = t.presence(presence);
                self.text(
                    region(line, start, 0, end.saturating_sub(start), 1),
                    &format!("{symbol} {}", presence.label()),
                    color,
                );
            } else if end > start + 6 && !room.topic.is_empty() {
                self.text(
                    region(line, start, 0, end - start - 1, 1),
                    &format!("│ {}", room.topic),
                    t.muted,
                );
            }
        } else {
            self.bold(
                region(line, start, 0, end - start, 1),
                if app.guild.is_none() {
                    "Direct Messages"
                } else {
                    "Conversations"
                },
                t.text,
            );
        }
        self.text(row(header, 2), &"─".repeat(r.width as usize), t.side);
        let mut bottom = r.height;
        if compact {
            bottom -= 1;
            self.compact_controls(row(r, bottom), app);
        }
        let Some(room) = app.room() else {
            self.centered(
                row(r, r.height / 2),
                if !app.connected {
                    "Connecting to Discord…"
                } else {
                    "Ctrl+K   Choose a conversation"
                },
                t.muted,
            );
            return;
        };
        if room.kind.posts() {
            self.posts(region(r, 0, 3, r.width, bottom - 3), app, room);
            return;
        }
        let chat = app.chat();
        let draft = chat.map(|c| &c.draft);
        let raw = draft.map_or("", |d| d.text.as_str());
        let width = r.width - 10;
        let lines = wrap(raw, width);
        // Leave four timeline rows for reply, author, body and reactions.
        let visible = usize::from(bottom.saturating_sub(10).clamp(1, 4));
        let height = lines.len().min(visible) as u16 + 2;
        bottom -= height;
        let compose = inset(region(r, 0, bottom, r.width, height), 2);
        self.fill(compose, t.input);
        self.hit(compose, Hit::Control(Control::Compose));
        if !room.writable() {
            self.text(
                region(compose, 2, 1, width, 1),
                "Read-only conversation",
                t.muted,
            );
        } else {
            let before = draft.and_then(|d| raw.get(..d.cursor)).unwrap_or("");
            let cursor_lines = wrap(before, width);
            let first = cursor_lines.len().saturating_sub(visible);
            if raw.is_empty() {
                self.text(
                    region(compose, 2, 1, width, 1),
                    &format!("Message {}{}…", room.kind.icon(), room.name),
                    t.muted,
                );
            } else {
                for (i, l) in lines.iter().skip(first).take(visible).enumerate() {
                    self.text(region(compose, 2, i as u16 + 1, width, 1), l, t.text);
                }
            }
            if app.focus == Focus::Composer && app.dialog.is_none() {
                let x = cursor_lines.last().map_or(0, |l| l.width()) as u16;
                self.frame.set_cursor_position((
                    compose.x + 2 + x.min(width),
                    compose.y + (cursor_lines.len() - first) as u16,
                ));
            }
            self.button(
                region(compose, compose.width - 4, 1, 3, 1),
                "→",
                t.link,
                t.input,
                Control::Send,
            );
        }
        bottom -= 1;
        let detail = inset(row(r, bottom), 2);
        if let Some(chat) = chat {
            if let Some(id) = chat.draft.edit.or(chat.draft.reply) {
                let action = if chat.draft.edit.is_some() {
                    "Editing"
                } else {
                    "Reply to"
                };
                let preview = chat
                    .messages
                    .get(&id)
                    .map_or(String::new(), |m| format!("{}   {}", m.author.name, m.body));
                self.text(
                    region(detail, 0, 0, detail.width - 4, 1),
                    &format!("{action}  {preview}"),
                    t.link,
                );
                self.button(
                    region(detail, detail.width - 3, 0, 3, 1),
                    "×",
                    t.danger,
                    t.chat,
                    Control::Cancel,
                );
            } else if chat.selected.is_some() {
                self.button(
                    detail,
                    "End   Jump to latest",
                    Color::White,
                    t.accent,
                    Control::Latest,
                );
            } else if let Some((name, _)) = chat.typing.values().next() {
                self.text(detail, &format!("{name} is typing…"), t.muted);
            } else if room.kind.voice() && app.call.channel == Some(room.id) {
                self.button(
                    detail,
                    "F9  Voice & Audio",
                    t.link,
                    t.chat,
                    Control::VoiceSettings,
                );
            } else if room.kind.voice() && app.voice_enabled() && room.permissions.connect() {
                self.button(
                    detail,
                    if room.kind == Kind::Stage {
                        "Join Stage as listener"
                    } else {
                        "Join voice"
                    },
                    t.good,
                    t.chat,
                    Control::Join,
                );
            } else if room.kind == Kind::Dm {
                self.button(
                    region(detail, detail.width - 12, 0, 12, 1),
                    "Forget DM",
                    t.muted,
                    t.chat,
                    Control::Forget,
                );
            }
        }
        let body = region(r, 0, 3, r.width, bottom.saturating_sub(3));
        if let Some(chat) = chat.filter(|c| !c.messages.is_empty()) {
            self.timeline(body, app, chat);
        } else {
            let info = if chat.is_some_and(|c| c.loading.is_some()) {
                "Loading messages…"
            } else if !room.history() {
                "History unavailable"
            } else {
                "Start of this conversation"
            };
            self.centered(row(body, body.height / 2), info, t.muted);
        }
    }

    fn posts(&mut self, area: Rect, app: &AppState, room: &Room) {
        let t = self.t;
        let posts = app.posts();
        let selected = app.post_index(&posts);
        let capacity = area.height - 5;
        let start = start_index(selected, posts.len(), capacity);
        self.bold(
            inset(row(area, 1), 2),
            &format!("POSTS — {}", posts.len()),
            t.muted,
        );
        if posts.is_empty() {
            self.text(inset(row(area, 2), 2), "No visible posts", t.muted);
        }
        for (i, post) in posts.iter().enumerate().skip(start).take(capacity as usize) {
            let line = inset(row(area, 2 + (i - start) as u16), 1);
            if i == selected {
                self.fill(line, t.selected);
                self.bold(line, "›", t.link);
            }
            self.text(
                region(line, 2, 0, line.width - 13, 1),
                &post.label(),
                t.text,
            );
            let badge = region(line, line.width - 10, 0, 10, 1);
            if post.archived {
                self.text(badge, "Archived", t.muted);
            } else if let Some(chat) = app.chats.get(&post.id).filter(|c| c.unread > 0) {
                self.bold(badge, &format!("{} new", chat.unread.min(999)), t.danger);
            }
            self.hit(line, Hit::Post(post.id));
        }
        let footer = inset(region(area, 0, area.height - 3, area.width, 3), 2);
        self.fill(footer, t.input);
        if let Some(post) = posts.get(selected) {
            let open = region(footer, 2, 1, footer.width - 16, 1);
            self.bold(open, "Enter   Open post", t.text);
            self.hit(open, Hit::Post(post.id));
        }
        if room.permissions.read_message_history() {
            self.button(
                region(footer, footer.width - 12, 1, 11, 1),
                "a Archives",
                t.link,
                t.input,
                Control::Archives,
            );
        }
    }

    fn compact_call(&mut self, r: Rect, app: &AppState) {
        let Some(server) = app.call.guild.and_then(|id| app.guilds.get(&id)) else {
            return;
        };
        let Some(room) = app.call.channel.and_then(|id| app.rooms.get(&id)) else {
            return;
        };
        let t = self.t;
        self.fill(r, t.rail);
        let (label, color) = if app.call.connected {
            ("Voice", t.good)
        } else {
            ("Connecting", t.idle)
        };
        let x = 3 + self.bold(region(r, 1, 0, 10, 1), label, color);
        let mut end = r.width - 1;
        if let Some(ms) = app.call.latency {
            let latency = format!("GW {ms}ms");
            end -= latency.len() as u16;
            self.text(region(r, end, 0, r.width, 1), &latency, t.muted);
            end -= 1;
        }
        // Budget space for both names even when one is very long.
        let used = self.bold(region(r, x, 0, (end - x - 3) / 2, 1), &server.name, t.text);
        self.text(region(r, x + used, 0, 3, 1), " / ", t.muted);
        let x = x + used + 3;
        self.text(region(r, x, 0, end - x, 1), &room.name, t.text);
    }

    fn compact_controls(&mut self, r: Rect, app: &AppState) {
        let t = self.t;
        self.fill(r, t.rail);
        if !app.voice_enabled() {
            self.button(
                region(r, 0, 0, 14, 1),
                "F2 Settings",
                t.text,
                t.rail,
                Control::Settings,
            );
            self.text(region(r, 16, 0, 12, 1), "Text only", t.muted);
            return;
        }
        let key = app.can_hold(crate::app::Hold::Key);
        let mouse = app.can_hold(crate::app::Hold::Mouse);
        let mut x = 0;
        for (label, c, button) in [
            ("F2", t.text, Control::Settings),
            (
                if app.call.unmuted {
                    "F5 Mic"
                } else {
                    "F5 Muted"
                },
                if app.call.unmuted { t.good } else { t.danger },
                Control::Mute,
            ),
            (
                "F6 Deaf",
                if app.call.deaf { t.danger } else { t.text },
                Control::Deafen,
            ),
            ("F7 Leave", t.text, Control::Disconnect),
            (
                if app.call.transmitting {
                    "Speaking"
                } else if key {
                    "F8 Talk"
                } else if mouse {
                    "Hold"
                } else if app.call.mode == crate::config::InputMode::OpenMicrophone {
                    "Open mic"
                } else {
                    "Talk off"
                },
                if app.call.transmitting {
                    t.good
                } else if key || mouse {
                    t.link
                } else {
                    t.muted
                },
                Control::Talk,
            ),
            ("F9 Audio", t.text, Control::VoiceSettings),
        ] {
            let w = label.len() as u16 + 2;
            self.button(region(r, x, 0, w, 1), label, c, t.rail, button);
            x += w;
        }
    }

    fn timeline(&mut self, r: Rect, app: &AppState, chat: &Timeline) {
        let t = self.t;
        let mut bottom = r.height;
        let Some(last) = chat.current() else {
            return;
        };
        let mut iter = chat.messages.range(..=last.id).rev().peekable();
        // The demo uses a fixed UTC clock. Live dates and timestamps must
        // agree about which side of local midnight a message belongs to.
        let display_time = |message: &Message| {
            if app.demo {
                message.time.naive_utc()
            } else {
                message.time.with_timezone(&Local).naive_local()
            }
        };
        let mut date = display_time(last);
        while let Some((id, msg)) = iter.next() {
            if bottom == 0 {
                break;
            }
            let msg_date = display_time(msg);
            let day_break = iter
                .peek()
                .is_some_and(|(_, m)| display_time(m).date() != msg_date.date());
            let unread_break = chat.first_unread == Some(*id);
            let grouped = app.config.chat.group_messages
                && msg.reply.is_none()
                && !day_break
                && !unread_break
                && iter.peek().is_some_and(|(_, m)| {
                    m.author.id == msg.author.id
                        && (0..300).contains(&(msg.time - m.time).num_seconds())
                });
            let header = usize::from(msg.reply.is_some()) + usize::from(!grouped);
            if usize::from(bottom) <= header {
                break;
            }
            date = msg_date;
            let content = markdown::message(msg, app, t);
            let lines = content.line_count(r.width - 9).max(1);
            let count = lines + usize::from(!msg.reactions.is_empty()) + header;
            let height = count.min(usize::from(bottom)) as u16;
            let block = region(r, 0, bottom - height, r.width, height);
            let selected = chat.selected == Some(*id);
            if selected {
                self.fill(block, t.selected);
            }
            self.hit(block, Hit::Message(*id));
            let mut y = 0;
            if let Some(reply) = &msg.reply {
                self.text(
                    region(block, 3, y, r.width - 4, 1),
                    &format!("↳  {reply}"),
                    t.muted,
                );
                y += 1;
            }
            if !grouped {
                let c = if msg.author.bot {
                    t.link
                } else {
                    [t.text, t.idle, t.good, t.link][msg.author.id.get() as usize % 4]
                };
                let initial = msg.author.name.chars().next().unwrap_or('?');
                self.bold(region(block, 2, y, 4, 1), &format!("({initial})"), c);
                let timestamp = if app.config.chat.show_timestamps {
                    if app.config.ui.time_format == "12h" {
                        8
                    } else {
                        5
                    }
                } else {
                    0
                };
                let badge = if msg.author.bot { 6 } else { 0 };
                let name_width = r.width - 10 - timestamp - badge;
                let w = self.bold(region(block, 7, y, name_width, 1), &msg.author.name, c);
                if msg.author.bot {
                    self.styled(
                        region(block, 8 + w, y, 5, 1),
                        " APP ",
                        Style::new().fg(Color::White).bg(t.accent),
                    );
                }
                if app.config.chat.show_timestamps {
                    let fmt = if app.config.ui.time_format == "12h" {
                        "%I:%M %p"
                    } else {
                        "%H:%M"
                    };
                    let stamp = date.format(fmt).to_string();
                    self.text(
                        region(block, r.width - 2 - stamp.len() as u16, y, 9, 1),
                        &stamp,
                        t.muted,
                    );
                }
                y += 1;
            }
            let overflow = count
                .saturating_sub(usize::from(height))
                .min(u16::MAX as usize) as u16;
            let offset = if *id == last.id {
                self.view.overflow = overflow;
                chat.offset.min(overflow)
            } else {
                0
            };
            let available = height.saturating_sub(y);
            let shown = (lines.saturating_sub(offset as usize)).min(usize::from(available)) as u16;
            if shown != 0 {
                self.frame.render_widget(
                    content.scroll((offset, 0)),
                    region(block, 7, y, r.width - 9, shown),
                );
                if overflow > offset && *id == last.id {
                    self.bold(region(block, r.width - 2, height - 1, 1, 1), "↓", t.link);
                }
            }
            y += shown;
            let mut x = 7;
            for react in &msg.reactions {
                if x >= r.width - 1 {
                    break;
                }
                let label = format!(" {} {} ", react.emoji, react.count);
                let w = self.styled(
                    region(block, x, y, r.width - x - 1, 1),
                    &label,
                    Style::new()
                        .fg(t.text)
                        .bg(if react.mine { t.accent } else { t.input }),
                );
                self.hit(
                    region(block, x, y, w, 1),
                    Hit::Reaction(*id, react.emoji.clone()),
                );
                x += w + 1;
            }
            bottom -= height;
            if !grouped && bottom > 0 {
                bottom -= 1;
                if unread_break {
                    self.centered(row(r, bottom), "────  NEW  ────", t.danger);
                } else if day_break {
                    self.centered(
                        row(r, bottom),
                        &date.format("──  %B %-d, %Y  ──").to_string(),
                        t.muted,
                    );
                }
            }
        }
        if bottom > 0 {
            self.centered(
                row(r, bottom - 1),
                &date.format("──  %B %-d, %Y  ──").to_string(),
                t.muted,
            );
        }
    }
}
