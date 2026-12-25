use super::{ChannelId, Draft, Message, MessageId, Reaction, UserId};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Bound::{Excluded, Included, Unbounded},
    time::Instant,
};

// Gateway changes during a REST request take precedence over its
// response. Keep only changes for the lifetime of that request.
#[derive(Default)]
struct PendingPage {
    before: Option<MessageId>,
    live: HashSet<MessageId>,
    changes: HashMap<MessageId, Vec<MessageChange>>,
}

impl PendingPage {
    fn apply_changes(&mut self, msg: &mut Message) {
        if let Some(changes) = self.changes.remove(&msg.id) {
            for change in changes {
                change.apply(msg);
            }
        }
    }
}

#[derive(Clone)]
pub(crate) enum MessageChange {
    Patch {
        body: Option<String>,
        attachments: Option<Vec<(String, String)>>,
        reactions: Option<Vec<Reaction>>,
    },
    Reaction {
        emoji: Option<String>,
        add: Option<bool>,
        mine: bool,
    },
}

impl MessageChange {
    fn apply(self, m: &mut Message) {
        match self {
            Self::Patch {
                body,
                attachments,
                reactions,
            } => {
                if let Some(text) = body {
                    m.edited = true;
                    m.body = text;
                }
                if let Some(files) = attachments {
                    m.attachments = files;
                }
                if let Some(reactions) = reactions {
                    m.reactions = reactions;
                }
            }
            Self::Reaction { emoji, add, mine } => match (emoji, add) {
                (None, _) => m.reactions.clear(),
                (Some(emoji), None) => m.reactions.retain(|r| r.emoji != emoji),
                (Some(emoji), Some(add)) => {
                    if let Some(r) = m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                        if !mine || r.mine != add {
                            r.count = if add {
                                r.count.saturating_add(1)
                            } else {
                                r.count.saturating_sub(1)
                            };
                        }
                        if mine {
                            r.mine = add;
                        }
                        m.reactions.retain(|r| r.count != 0);
                    } else if add {
                        m.reactions.push(Reaction {
                            emoji,
                            count: 1,
                            mine,
                        });
                    }
                }
            },
        }
    }
}

#[derive(Default)]
pub struct Timeline {
    pub messages: BTreeMap<MessageId, Message>,
    pub deleted: HashSet<MessageId>,
    pub loaded: bool,
    pub loading: Option<u64>,
    /// Pagination follows the REST cursor, even across a gap in the cache.
    pub(crate) before: Option<MessageId>,
    pub(crate) visited: bool,
    page: Option<PendingPage>,
    pub exhausted: bool,
    pub unread: u32,
    pub first_unread: Option<MessageId>,
    pub selected: Option<MessageId>,
    pub offset: u16,
    pub draft: Draft,
    pub sending: Option<(u64, Draft)>,
    pub suspended: Option<Draft>,
    pub last_typing: Option<Instant>,
    pub typing: HashMap<UserId, (String, Instant)>,
}

impl Timeline {
    pub(crate) fn incoming(&mut self, mut msg: Message, unread: bool, limit: u8) {
        let id = msg.id;
        if self.deleted.contains(&id) || self.messages.contains_key(&id) {
            return;
        }
        // A busy server should not retain every message body in channels
        // never opened. Keep enough for the initial view, plus unread counts.
        if !self.visited && !self.loaded && self.messages.len() >= usize::from(limit) {
            if self
                .messages
                .first_key_value()
                .is_some_and(|(&first, _)| id < first)
            {
                return;
            }
            self.messages.pop_first();
        }
        self.typing.remove(&msg.author.id);
        if unread {
            if self.unread == 0 {
                self.first_unread = Some(id);
            }
            self.unread = self.unread.saturating_add(1);
        }
        if let Some(page) = &mut self.page {
            page.apply_changes(&mut msg);
            page.live.insert(id);
        }
        self.messages.insert(id, msg);
    }

    pub(crate) fn begin_page(&mut self, request: u64, before: Option<MessageId>) {
        self.loading = Some(request);
        self.page = Some(PendingPage {
            before,
            ..PendingPage::default()
        });
    }

    pub(crate) fn live_message(&mut self, id: MessageId) -> Option<&mut Message> {
        if let Some(page) = &mut self.page {
            page.live.insert(id);
            page.changes.remove(&id);
        }
        self.messages.get_mut(&id)
    }

    pub(crate) fn change(&mut self, id: MessageId, change: MessageChange) {
        if self.deleted.contains(&id) {
            return;
        }
        let current = self.messages.get_mut(&id);
        if let Some(page) = &mut self.page
            && !page.live.contains(&id)
            && page.before.is_none_or(|end| id < end)
        {
            // Replay changes against the returned body even if this is
            // the first time we will see the complete message.
            if let Some(msg) = current {
                change.clone().apply(msg);
            }
            page.changes.entry(id).or_default().push(change);
        } else if let Some(msg) = current {
            change.apply(msg);
        }
    }

    pub(crate) fn finish_page(&mut self, channel: ChannelId, messages: Vec<Message>, more: bool) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        let mut oldest = None;
        for mut msg in messages {
            if msg.channel != channel || page.before.is_some_and(|end| msg.id >= end) {
                continue;
            }
            oldest = Some(oldest.map_or(msg.id, |id: MessageId| id.min(msg.id)));
            if !self.deleted.contains(&msg.id) && page.live.insert(msg.id) {
                page.apply_changes(&mut msg);
                self.messages.insert(msg.id, msg);
            }
        }
        // Only this page's range is authoritative. An exhausted page
        // extends to the start of history, even when it is empty.
        if !more || oldest.is_some() {
            let start = oldest.filter(|_| more).map_or(Unbounded, Included);
            let end = page.before.map_or(Unbounded, Excluded);
            let missing: Vec<_> = self
                .messages
                .range((start, end))
                .map(|(&id, _)| id)
                .filter(|id| !page.live.contains(id) && !page.changes.contains_key(id))
                .collect();
            for id in missing {
                self.remove_message(id);
            }
        }
        self.loaded = true;
        self.loading = None;
        self.before = oldest;
        self.exhausted = !more || oldest.is_none();
    }

    pub(crate) fn fail_page(&mut self) {
        self.loading = None;
        self.page = None;
    }

    pub(crate) fn remove_message(&mut self, id: MessageId) {
        self.deleted.insert(id);
        if let Some(page) = &mut self.page {
            page.changes.remove(&id);
        }
        let removed = self.messages.remove(&id);
        if self.selected == Some(id) {
            self.selected = self.messages.range(..id).next_back().map(|(k, _)| *k);
            self.offset = 0;
        }
        if self.draft.edit == Some(id) {
            self.draft = self.suspended.take().unwrap_or_default();
        }
        for draft in std::iter::once(&mut self.draft).chain(&mut self.suspended) {
            if draft.reply == Some(id) {
                draft.reply = None;
            }
        }
        if removed.is_some() && self.first_unread.is_some_and(|first| id >= first) {
            self.unread = self.unread.saturating_sub(1);
            if self.first_unread == Some(id) {
                self.first_unread = self.messages.range(id..).next().map(|(k, _)| *k);
            }
        }
    }

    /// Never keep received history or an edit of a received message after
    /// access loss. A suspended local draft is still owned by the operator.
    pub(crate) fn clear_history(&mut self) {
        let mut draft = self
            .suspended
            .take()
            .unwrap_or_else(|| std::mem::take(&mut self.draft));
        draft.reply = None;
        *self = Timeline {
            draft,
            visited: self.visited,
            ..Timeline::default()
        };
    }

    pub fn current(&self) -> Option<&Message> {
        self.selected
            .and_then(|id| self.messages.get(&id))
            .or_else(|| self.messages.last_key_value().map(|(_, msg)| msg))
    }
}
