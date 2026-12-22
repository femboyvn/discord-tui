use super::*;
use crate::models::*;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

impl Draft {
    pub(super) fn change(&mut self, edit: Edit, limit: usize) -> bool {
        // Byte offsets always point at UTF-8 boundaries. Use grapheme clusters
        // when moving and erasing so combining marks stay with their base.
        let text = &mut self.text;
        let cursor = self.cursor;
        let left = || {
            text[..cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || cursor + text[cursor..].graphemes(true).next().map_or(0, str::len);
        let start = || text[..cursor].rfind('\n').map_or(0, |i| i + 1);
        let end = || text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
        match edit {
            Edit::Left => self.cursor = left(),
            Edit::Right => self.cursor = right(),
            Edit::Backspace => {
                self.cursor = left();
                text.drain(self.cursor..cursor);
            }
            Edit::Delete => {
                text.drain(cursor..right());
            }
            Edit::Home => self.cursor = start(),
            Edit::End => self.cursor = end(),
            Edit::Up | Edit::Down => {
                let first = start();
                let target = if matches!(edit, Edit::Up) && first > 0 {
                    text[..first - 1].rfind('\n').map_or(0, |i| i + 1)
                } else if matches!(edit, Edit::Down) && end() < text.len() {
                    end() + 1
                } else {
                    return true;
                };
                let n = text[first..cursor].graphemes(true).count();
                self.cursor = target
                    + text[target..]
                        .split('\n')
                        .next()
                        .unwrap_or_default()
                        .graphemes(true)
                        .take(n)
                        .map(str::len)
                        .sum::<usize>();
            }
            Edit::Insert(s) => {
                let mut available = limit.saturating_sub(text.encode_utf16().count());
                let mut value = String::new();
                for ch in s.chars().filter(|c| *c == '\n' || !c.is_control()) {
                    if ch.len_utf16() > available {
                        return false;
                    }
                    available -= ch.len_utf16();
                    value.push(ch);
                }
                text.insert_str(cursor, &value);
                self.cursor += value.len();
            }
        }
        true
    }
}

impl AppState {
    pub(super) fn compose(&mut self, action: Action) -> Option<Effect> {
        let room = self.room()?;
        let channel = room.id;
        let editing = matches!(action, Action::EditOwn(_))
            || self.chat().is_some_and(|c| c.draft.edit.is_some());
        let replying = matches!(action, Action::Reply(_))
            || self.chat().is_some_and(|c| c.draft.reply.is_some());
        if !room.writable() || (editing && !room.editable()) || (replying && !room.can_reply()) {
            self.status = "Read-only conversation".into();
            return None;
        }
        let chat = self.chats.entry(channel).or_default();
        match action {
            Action::Reply(id) | Action::EditOwn(id) if !chat.messages.contains_key(&id) => {
                self.status = "Message no longer available".into();
            }
            Action::Input(edit) => {
                let typed = matches!(edit, Edit::Insert(_));
                if !chat.draft.change(edit, 2000) {
                    self.status = "Message limit is 2000 UTF-16 units · input unchanged".into();
                    return None;
                }
                if typed
                    && !self.demo
                    && self.connected
                    && chat
                        .last_typing
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(8))
                {
                    chat.last_typing = Some(Instant::now());
                    return Some(Effect::Discord(Command::Typing(channel)));
                }
            }
            Action::Reply(id) => {
                if let Some(saved) = chat.suspended.take() {
                    chat.draft = saved;
                }
                chat.draft.reply = Some(id);
                self.focus = Focus::Composer;
            }
            Action::EditOwn(id) => {
                let msg = chat.messages.get(&id)?;
                if msg.id != id || msg.channel != channel || msg.author.id != self.me.as_ref()?.id {
                    self.status = "Select one of your own messages to edit".into();
                    return None;
                }
                let draft = Draft {
                    text: msg.body.clone(),
                    cursor: msg.body.len(),
                    edit: Some(msg.id),
                    reply: None,
                };
                if chat.suspended.is_none() {
                    chat.suspended = Some(chat.draft.clone());
                }
                chat.draft = draft;
                self.focus = Focus::Composer;
            }
            Action::Send => {
                if !self.connected {
                    self.status = "Offline · draft kept".into();
                    return None;
                }
                if chat.sending.is_some() || chat.draft.text.trim().is_empty() {
                    return None;
                }
                if let Some(id) = chat.draft.edit
                    && !chat.messages.get(&id).is_some_and(|msg| {
                        msg.id == id
                            && msg.channel == channel
                            && self.me.as_ref().is_some_and(|me| me.id == msg.author.id)
                    })
                {
                    self.status = "Cannot verify the original message · edit kept".into();
                    return None;
                }
                let draft = chat.draft.clone();
                self.request_sequence = self.request_sequence.wrapping_add(1);
                chat.sending = Some((self.request_sequence, draft.clone()));
                return Some(Effect::Discord(Command::Send {
                    request: self.request_sequence,
                    channel,
                    draft,
                    allow_mass_mentions: self.config.chat.allow_mass_mentions,
                }));
            }
            _ => self.focus = Focus::Composer,
        }
        None
    }

    pub(super) fn stop_composing(&mut self) {
        if let Some(chat) = self.channel.and_then(|id| self.chats.get_mut(&id)) {
            if let Some(saved) = chat.suspended.take() {
                chat.draft = saved;
            } else {
                chat.draft.reply = None;
            }
        }
        self.focus = Focus::Chat;
    }
}
