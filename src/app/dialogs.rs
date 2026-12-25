use super::*;
use crate::models::*;
use ModerationKind as Mod;
use nucleo_matcher::{
    Matcher,
    pattern::{CaseMatching, Normalization, Pattern},
};

// Remote names and previews occupy exactly one line. Reserve a separate
// row for trusted IDs so long names cannot push them out of a small dialog.
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct Item {
    pub label: String,
    pub action: Action,
    pub enabled: bool,
}

impl Item {
    pub fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action,
            enabled: true,
        }
    }
    pub(super) fn when(mut self, ok: bool) -> Self {
        self.enabled = ok;
        self
    }
}

impl AsRef<str> for Item {
    fn as_ref(&self) -> &str {
        &self.label
    }
}

#[derive(Clone, Copy)]
pub enum Query {
    Switch,
    Search,
    Posts,
    Dm,
    React(MessageId),
}

pub enum Dialog {
    Audio(Box<AudioSettings>),
    Volume {
        user: UserId,
        name: String,
    },
    List {
        title: String,
        subtitle: String,
        items: Vec<Item>,
        index: usize,
        filter: Option<(Query, Draft)>,
    },
    Confirm {
        request: Moderation,
        description: String,
        yes: bool,
    },
}

impl AppState {
    pub fn accepts_text(&self) -> bool {
        match &self.dialog {
            Some(Dialog::List {
                filter: Some(_), ..
            }) => true,
            None => self.focus == Focus::Composer,
            _ => false,
        }
    }

    pub(super) fn dialog_action(&mut self, action: Action) -> Vec<Effect> {
        match action {
            Action::Step(n) => {
                if let Some(Dialog::List { items, index, .. }) = &mut self.dialog {
                    *index = index
                        .saturating_add_signed(n as isize)
                        .min(items.len().saturating_sub(1));
                }
            }
            Action::Horizontal(_) => {
                if let Some(Dialog::Confirm { yes, .. }) = &mut self.dialog {
                    *yes = !*yes;
                }
            }
            Action::Activate | Action::Choose(_) => {
                let Some(d) = &self.dialog else {
                    return vec![];
                };
                let pick = if let Action::Choose(index) = action {
                    Some(index)
                } else {
                    None
                };
                match d {
                    Dialog::Audio(_) | Dialog::Volume { .. } => {
                        return self.settings_action(action);
                    }
                    Dialog::Confirm { yes, .. } => {
                        return self.dispatch(Action::Confirm(pick.map_or(*yes, |i| i == 0)));
                    }
                    Dialog::List { index, items, .. } => {
                        if let Some(item) = items.get(pick.unwrap_or(*index))
                            && item.enabled
                        {
                            let choice = item.action.clone();
                            self.dialog = None;
                            return self.dispatch(choice);
                        }
                    }
                }
            }
            Action::Confirm(approved) => {
                if let Some(Dialog::Confirm { request, .. }) = self.dialog.take()
                    && approved
                {
                    if self.permitted(request) {
                        return vec![Effect::Discord(Command::Moderate(request))];
                    }
                    self.status = "Action unavailable · permissions or target changed".into();
                }
            }
            Action::Ask(request) => {
                if self.permitted(request) {
                    let description = self.describe(request);
                    self.dialog = Some(Dialog::Confirm {
                        request,
                        description,
                        yes: false,
                    });
                } else {
                    self.status = "Action unavailable for this target".into();
                }
            }
            Action::Help => self.help(),
            Action::Settings => self.preferences(None),
            Action::TogglePreference(setting) => self.preferences(Some(setting)),
            Action::SavePreferences => {
                if self.demo {
                    self.status = "Demo settings applied for this session".into();
                }
                return self.save_config();
            }
            Action::Profile(id) => self.profile(id),
            Action::Context => self.context_menu(),
            Action::Timeout(target) => self.list(
                "Timeout Member",
                &self.name(target.user),
                TIMEOUTS
                    .iter()
                    .map(|&(secs, label)| {
                        Item::new(
                            label,
                            Action::Ask(Moderation {
                                target,
                                kind: Mod::Timeout(secs),
                            }),
                        )
                    })
                    .collect(),
            ),
            Action::Move(target) => {
                let items = self.moves(target);
                self.list("Move Participant", &self.name(target.user), items);
            }
            Action::Delete => {
                if let (Some(m), Some(channel)) =
                    (self.chat().and_then(Timeline::current), self.channel)
                {
                    return self.dispatch(Action::Ask(Moderation {
                        target: Target {
                            user: m.author.id,
                            channel: Some(channel),
                            guild: self.guild,
                        },
                        kind: Mod::Delete(m.id),
                    }));
                }
            }
            Action::Switch => self.filter(Query::Switch, Draft::default()),
            Action::Search => {
                let query = if self.room().is_some_and(|r| r.kind.posts()) {
                    Query::Posts
                } else {
                    Query::Search
                };
                self.filter(query, Draft::default());
            }
            Action::NewDm => self.filter(Query::Dm, Draft::default()),
            Action::React(id) => {
                if self
                    .chat()
                    .is_some_and(|chat| chat.messages.contains_key(&id))
                {
                    self.filter(Query::React(id), Draft::default());
                } else {
                    self.status = "Message no longer available".into();
                }
            }
            Action::Input(edit) => {
                if let Some(Dialog::List {
                    filter: Some((query, mut draft)),
                    ..
                }) = self.dialog.take()
                {
                    draft.change(edit, 100);
                    self.filter(query, draft);
                }
            }
            _ => {}
        }
        vec![]
    }

    pub(super) fn list(&mut self, title: &str, subtitle: &str, items: Vec<Item>) {
        self.dialog = Some(Dialog::List {
            title: title.into(),
            subtitle: subtitle.into(),
            items,
            index: 0,
            filter: None,
        });
    }

    fn help(&mut self) {
        self.list(
            "Shortcuts",
            "Esc   Close   ·   Up / Down   Scroll",
            [
                "Tab / Shift+Tab   Cycle panels",
                "j / k   Move down / up     Enter   Select",
                "Ctrl+K   Quick switch     Ctrl+F   Find message",
                "Ctrl+B   Channels     Ctrl+U   Members",
                "i   Compose     Ctrl+J   New line     Enter   Send",
                "r   Reply     e   Edit own     +   React",
                "PageUp / PageDown   Scroll     End   Latest",
                "m / Right-click   Menu     Delete   Confirm",
                "a   Archives     d   Open DM     f   Forget DM",
                "F2   Settings     F9   Voice & Audio",
                "Enter   Join voice     Right-click   Voice chat",
                "F5   Mute     F6   Deafen     F7   Disconnect",
                "Tap F8 once to enable key release, then hold to talk",
                "Ctrl+C   Quit safely",
            ]
            .into_iter()
            .map(|label| Item::new(label, Action::Back))
            .collect(),
        );
    }

    fn filter(&mut self, query: Query, draft: Draft) {
        let s = draft.text.trim();
        let mut items = vec![];
        let title = match query {
            Query::Switch => {
                items.extend(
                    self.rooms
                        .values()
                        .filter(|r| r.kind != Kind::Category)
                        .map(|r| {
                            let group = r
                                .guild
                                .and_then(|id| self.guilds.get(&id))
                                .map_or("Direct", |g| &g.name);
                            Item::new(
                                format!("{}    ·    {}", r.label(), group),
                                Action::Open(r.id),
                            )
                        }),
                );
                items.extend(self.guilds.values().map(|g| {
                    Item::new(format!("Server    {}", g.name), Action::Server(Some(g.id)))
                }));
                items.push(Item::new("Home    Direct Messages", Action::Server(None)));
                "Quick switch"
            }
            Query::Posts => {
                items.extend(
                    self.posts()
                        .into_iter()
                        .map(|r| Item::new(r.label(), Action::Open(r.id))),
                );
                "Find a post"
            }
            Query::Search => {
                if let Some(chat) = self.chat() {
                    let needle = s.to_lowercase();
                    items.extend(
                        chat.messages
                            .values()
                            .rev()
                            .filter(|m| m.body.to_lowercase().contains(&needle))
                            .map(|m| {
                                Item::new(
                                    format!("{}    {}", m.author.name, m.body),
                                    Action::Jump(m.id),
                                )
                            }),
                    );
                }
                "Find in loaded history"
            }
            Query::Dm => {
                if let Ok(id) = s.parse::<std::num::NonZeroU64>() {
                    items.push(Item::new(
                        format!("Open DM with {id}"),
                        Action::Dm(UserId::new(id.get())),
                    ));
                } else {
                    let mut seen = std::collections::HashSet::new();
                    for g in self.guilds.values() {
                        for m in g
                            .members
                            .values()
                            .filter(|m| !m.user.bot && seen.insert(m.user.id))
                        {
                            items.push(Item::new(
                                format!("{}   @{}", m.user.name, m.user.handle),
                                Action::Dm(m.user.id),
                            ));
                        }
                    }
                    items.sort_by(|a, b| a.label.cmp(&b.label));
                }
                "Direct message · name or recipient ID"
            }
            Query::React(id) => {
                for emoji in if s.is_empty() {
                    vec!["👍", "❤️", "✨", "🎉", "✅", "👀", "🚀"]
                } else {
                    vec![s]
                } {
                    items.push(Item::new(emoji, Action::Reaction(id, emoji.into())));
                }
                "React · select or paste an emoji"
            }
        };
        if !s.is_empty() && matches!(query, Query::Switch | Query::Dm | Query::Posts) {
            let pattern = Pattern::parse(s, CaseMatching::Ignore, Normalization::Smart);
            items = pattern
                .match_list(items, &mut Matcher::new(nucleo_matcher::Config::DEFAULT))
                .into_iter()
                .map(|(item, _)| item)
                .collect();
        }
        self.dialog = Some(Dialog::List {
            title: title.into(),
            subtitle: String::new(),
            items,
            index: 0,
            filter: Some((query, draft)),
        });
    }

    fn profile(&mut self, id: UserId) {
        let member = self.server().and_then(|g| g.members.get(&id));
        let name = member
            .map(|m| m.user.name.clone())
            .unwrap_or_else(|| self.name(id));
        let mut info = format!("ID {id}");
        if let (Some(g), Some(m)) = (self.server(), member) {
            let roles = m
                .roles
                .iter()
                .filter_map(|r| g.roles.get(r))
                .map(|r| line(&r.name))
                .collect::<Vec<_>>()
                .join(", ");
            info = format!(
                "@{}   ·   {}   ·   {roles}\n{info}",
                line(&m.user.handle),
                g.presence(id).label()
            );
        }
        self.list(
            &name,
            &info,
            vec![
                Item::new("Message", Action::Dm(id)).when(!member.is_some_and(|m| m.user.bot)),
                Item::new("Copy User ID", Action::Copy(id)),
                Item::new("Back", Action::Back),
            ],
        );
    }

    fn moves(&self, target: Target) -> Vec<Item> {
        self.rooms
            .values()
            .filter(|room| room.guild == target.guild && room.kind.voice())
            .filter_map(|room| {
                let req = Moderation {
                    target,
                    kind: Mod::Move(room.id),
                };
                self.permitted(req)
                    .then(|| Item::new(room.name.clone(), Action::Ask(req)))
            })
            .collect()
    }

    fn context_menu(&mut self) {
        let message = if self.focus == Focus::Chat {
            self.chat().and_then(Timeline::current)
        } else {
            None
        };
        let uid = match self.focus {
            Focus::Members => self.member_selected(),
            Focus::Channels => match self.selected_row() {
                Some(NavRow::Participant(id)) => Some(id),
                _ => None,
            },
            _ => message.map(|m| m.author.id),
        };
        let Some(user) = uid else {
            return;
        };
        let who = self
            .server()
            .and_then(|g| g.members.get(&user))
            .map(|m| &m.user)
            .or_else(|| message.map(|m| &m.author));
        let title = who.map_or_else(|| user.to_string(), |u| u.name.clone());
        let subtitle = who.map_or_else(String::new, |u| format!("@{}", u.handle));
        let mut items = vec![
            Item::new("View Profile", Action::Profile(user)),
            Item::new("Message", Action::Dm(user)).when(!who.is_some_and(|u| u.bot)),
            Item::new("Copy User ID", Action::Copy(user)),
        ];
        let target = Target {
            guild: self.guild,
            user,
            channel: None,
        };
        if let Some(m) = message {
            let req = Moderation {
                target: Target {
                    channel: self.channel,
                    ..target
                },
                kind: Mod::Delete(m.id),
            };
            items.push(
                Item::new("Reply", Action::Reply(m.id))
                    .when(self.room().is_some_and(Room::can_reply)),
            );
            items.push(
                Item::new("React", Action::React(m.id)).when(
                    self.room()
                        .is_some_and(|r| r.can_react(!m.reactions.is_empty())),
                ),
            );
            if self.me.as_ref().is_some_and(|me| me.id == user) {
                items.push(
                    Item::new("Edit Message", Action::EditOwn(m.id))
                        .when(self.room().is_some_and(Room::editable)),
                );
            }
            items.push(Item::new(req.kind.label(), Action::Ask(req)).when(self.permitted(req)));
        }
        if let Some(g) = self.server() {
            for kind in [Mod::Timeout(60), Mod::RemoveTimeout, Mod::Kick, Mod::Ban] {
                let req = Moderation { target, kind };
                let action = if matches!(kind, Mod::Timeout(_)) {
                    Action::Timeout(target)
                } else {
                    Action::Ask(req)
                };
                items.push(Item::new(kind.label(), action).when(self.permitted(req)));
            }
            if let Some(v) = g.voice.get(&user) {
                let target = Target {
                    channel: Some(v.channel),
                    ..target
                };
                for kind in [
                    Mod::Mute(!v.server_mute),
                    Mod::Deafen(!v.server_deaf),
                    Mod::Disconnect,
                ] {
                    let req = Moderation { target, kind };
                    items.push(Item::new(kind.label(), Action::Ask(req)).when(self.permitted(req)));
                }
                items.push(
                    Item::new("Move Participant", Action::Move(target))
                        .when(!self.moves(target).is_empty()),
                );
                if self.call.channel == Some(v.channel)
                    && !self.me.as_ref().is_some_and(|me| me.id == user)
                {
                    items.push(Item::new(
                        "Playback volume",
                        Action::Voice(VoiceAction::Volume(user)),
                    ));
                }
            }
        }
        self.list(&title, &subtitle, items);
    }

    fn describe(&self, req: Moderation) -> String {
        let target = req.target;
        if let Mod::Delete(id) = req.kind
            && let Some(m) = target
                .channel
                .and_then(|c| self.chats.get(&c))
                .and_then(|c| c.messages.get(&id))
        {
            return format!(
                "Delete this message from {}?\n“{}”",
                line(&m.author.name),
                line(&m.body).chars().take(100).collect::<String>()
            );
        }
        let who = line(&self.name(target.user));
        let guild = target
            .guild
            .and_then(|id| self.guilds.get(&id))
            .map_or_else(String::new, |g| line(&g.name));
        let prompt = match req.kind {
            Mod::Ban => format!("Ban {who}?"),
            Mod::Timeout(_) => format!("Timeout {who}?"),
            Mod::Move(_) => format!("Move {who}?"),
            other => format!("{} · {who}?", other.label()),
        };
        let detail = match req.kind {
            Mod::Timeout(n) => format!(
                "Duration   {}",
                TIMEOUTS
                    .iter()
                    .find(|(d, _)| *d == n)
                    .map_or("", |(_, l)| l)
            ),
            Mod::Move(id) => format!(
                "To   {}",
                self.rooms
                    .get(&id)
                    .map_or_else(String::new, |r| line(&r.name))
            ),
            Mod::Ban => "Ban and keep message history".into(),
            _ => String::new(),
        };
        format!("{prompt}\nServer   {guild}\n{detail}")
    }
}
