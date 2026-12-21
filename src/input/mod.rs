use crate::{
    app::*,
    models::Kind,
    ui::{Control, Hit, View},
};
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

pub fn handle(state: &mut AppState, view: &View, event: Event) -> Vec<Effect> {
    if let Event::Resize(width, height) = event
        && !crate::ui::fits(width, height)
    {
        return state.suspend_controls();
    }
    // Mouse reporting is an opt-in protocol with no portable probe. Enable
    // hold only after a real left-button release has reached this terminal.
    if let Event::Mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        ..
    }) = &event
    {
        state.capabilities.mouse = state.config.ui.mouse;
    }
    // Some terminals answer the enhancement probe but ignore the request
    // for release events. Calibrate on the actual talk key on every OS.
    if matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::F(8),
            kind: KeyEventKind::Release,
            ..
        })
    ) && state.focused
    {
        state.capabilities.keyboard = true;
    }
    let action = match event {
        Event::FocusLost => Some(Action::Focused(false)),
        Event::FocusGained => Some(Action::Focused(true)),
        Event::Mouse(m) => mouse(state, view, m),
        Event::Key(k) => key(state, k),
        Event::Paste(s) if state.accepts_text() => Some(Action::Input(Edit::Insert(s))),
        _ => None,
    };
    let Some(action) = action else {
        return vec![];
    };
    if view.resize_notice
        && !matches!(
            action,
            Action::Quit
                | Action::Escape
                | Action::Focused(_)
                | Action::Hold(_, false)
                | Action::Voice(VoiceAction::Disconnect)
        )
    {
        return vec![];
    }
    let distance = match &action {
        Action::Page(n) => n * 5,
        Action::Scroll(Focus::Chat, n) => *n,
        Action::Step(n) if state.focus == Focus::Chat => *n,
        _ => 0,
    };
    if distance != 0
        && state.dialog.is_none()
        && let Some(chat) = state.chat()
    {
        let old = chat.offset.min(view.overflow);
        let new = old
            .saturating_add_signed(distance as i16)
            .min(view.overflow);
        if old != new {
            return state.dispatch(Action::ScrollLines(new));
        }
    }
    state.dispatch(action)
}

fn key(state: &AppState, k: KeyEvent) -> Option<Action> {
    use KeyCode::*;
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let press = k.kind == KeyEventKind::Press;
    // Stop events take precedence even when a modal owns the keyboard.
    if k.code == F(8) {
        return match k.kind {
            KeyEventKind::Release => Some(Action::Hold(Hold::Key, false)),
            KeyEventKind::Press if state.dialog.is_none() => Some(Action::Hold(Hold::Key, true)),
            _ => None,
        };
    }
    if k.kind == KeyEventKind::Release {
        return None;
    }
    match k.code {
        Char('c' | 'C') if ctrl => return Some(Action::Quit),
        F(5) if press => return Some(Action::Voice(VoiceAction::Mute)),
        F(6) if press => return Some(Action::Voice(VoiceAction::Deafen)),
        F(7) if press => return Some(Action::Voice(VoiceAction::Disconnect)),
        Esc if press => return Some(Action::Escape),
        _ => {}
    }
    if state.dialog.is_none() {
        match k.code {
            Char('k') if ctrl => return Some(Action::Switch),
            Char('b') if ctrl && press => return Some(Action::ToggleChannels),
            Char('u') if ctrl && press => return Some(Action::ToggleMembers),
            Char('f') if ctrl => return Some(Action::Search),
            F(1) => return Some(Action::Help),
            F(2) => return Some(Action::Settings),
            F(9) => return Some(Action::Voice(VoiceAction::Settings)),
            Tab => {
                return Some(Action::ChangeFocus(
                    k.modifiers.contains(KeyModifiers::SHIFT),
                ));
            }
            BackTab => return Some(Action::ChangeFocus(true)),
            PageUp => return Some(Action::Page(-1)),
            PageDown => return Some(Action::Page(1)),
            _ => {}
        }
    }
    if matches!(state.dialog, Some(Dialog::Confirm { .. })) {
        return match k.code {
            Char('y' | 'Y') if !ctrl && press => Some(Action::Confirm(true)),
            Char('n' | 'N') if !ctrl && press => Some(Action::Confirm(false)),
            Up | Down | Left | Right | Tab | BackTab if press => Some(Action::Horizontal(1)),
            Enter if press => Some(Action::Activate),
            _ => None,
        };
    }
    let composing = state.dialog.is_none() && state.focus == Focus::Composer;
    if state.accepts_text() {
        let edit = match k.code {
            Char('j') if ctrl && composing => Some(Edit::Insert("\n".into())),
            Enter
                if composing
                    && k.modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::SHIFT) =>
            {
                Some(Edit::Insert("\n".into()))
            }
            Char(ch) if !ctrl && !k.modifiers.contains(KeyModifiers::ALT) => {
                Some(Edit::Insert(ch.to_string()))
            }
            Backspace => Some(Edit::Backspace),
            Delete => Some(Edit::Delete),
            Left => Some(Edit::Left),
            Right => Some(Edit::Right),
            Home => Some(Edit::Home),
            End => Some(Edit::End),
            Up if composing => Some(Edit::Up),
            Down if composing => Some(Edit::Down),
            _ => None,
        };
        if let Some(e) = edit {
            return Some(Action::Input(e));
        }
    }
    if ctrl || k.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    match k.code {
        Up | Char('k') => Some(Action::Step(-1)),
        Down | Char('j') => Some(Action::Step(1)),
        Left => Some(Action::Horizontal(-1)),
        Right => Some(Action::Horizontal(1)),
        Enter if press => Some(Action::Activate),
        _ if state.dialog.is_some() || !press => None,
        End => Some(Action::Latest),
        Char('i') => Some(Action::Compose),
        Char('m') => Some(Action::Context),
        Char('r') => Some(Action::Reply(state.chat()?.current()?.id)),
        Char('e') => Some(Action::EditOwn(state.chat()?.current()?.id)),
        Char('+') => Some(Action::React(state.chat()?.current()?.id)),
        Char('?') => Some(Action::Help),
        Char('a') => state.channel.map(Action::Archives),
        Char('d') => Some(Action::NewDm),
        Char('f') if state.guild.is_none() => Some(Action::Forget),
        Delete => Some(Action::Delete),
        _ => None,
    }
}

fn mouse(app: &AppState, view: &View, m: MouseEvent) -> Option<Action> {
    use MouseEventKind::*;
    if matches!(m.kind, Up(MouseButton::Left)) {
        return Some(Action::Hold(Hold::Mouse, false));
    }
    if !app.config.ui.mouse {
        return None;
    }
    let hit = view.hit(m.column, m.row)?;
    if matches!(m.kind, ScrollUp | ScrollDown) {
        let n = if matches!(m.kind, ScrollDown) { 1 } else { -1 };
        if app.dialog.is_some() {
            return Some(Action::Step(n));
        }
        let focus = match hit {
            Hit::Panel(f) => *f,
            Hit::Server(_) => Focus::Servers,
            Hit::Nav(_) => Focus::Channels,
            Hit::Member(_) => Focus::Members,
            _ => Focus::Chat,
        };
        return Some(Action::Scroll(focus, n));
    }
    if let Hit::Slider(index, value) = hit
        && matches!(m.kind, Drag(MouseButton::Left) | Down(MouseButton::Left))
    {
        return Some(Action::Adjust(*index, *value));
    }
    let right = matches!(m.kind, Down(MouseButton::Right));
    if !right && m.kind != Down(MouseButton::Left) {
        return None;
    }
    match hit {
        Hit::Member(id) => Some(Action::Member(*id, right)),
        Hit::Message(id) => Some(Action::Message(*id, right)),
        Hit::Nav(NavRow::Participant(id)) => Some(Action::Member(*id, right)),
        Hit::Nav(NavRow::Room(id)) if right => app.rooms.get(id).and_then(|r| match r.kind {
            Kind::Voice | Kind::Stage => Some(Action::Open(*id)),
            Kind::Text | Kind::News | Kind::Media | Kind::Forum => Some(Action::Archives(*id)),
            _ => None,
        }),
        _ if right => None,
        Hit::Server(id) => Some(Action::Server(*id)),
        Hit::Post(id) => Some(Action::Open(*id)),
        Hit::Nav(NavRow::NewDm) => Some(Action::NewDm),
        Hit::Nav(NavRow::Room(id)) => app.nav_action(*id),
        Hit::Panel(focus) => Some(Action::Focus(*focus)),
        Hit::Reaction(id, emoji) => Some(Action::Reaction(*id, emoji.clone())),
        Hit::Option(index) => Some(Action::Choose(*index)),
        Hit::Modal => None,
        Hit::Backdrop => Some(Action::Back),
        Hit::Control(control) => Some(match control {
            Control::Channels => Action::ToggleChannels,
            Control::Members => Action::ToggleMembers,
            Control::Switch => Action::Switch,
            Control::Search => Action::Search,
            Control::Help => Action::Help,
            Control::Settings => Action::Settings,
            Control::VoiceSettings => Action::Voice(VoiceAction::Settings),
            Control::Mute => Action::Voice(VoiceAction::Mute),
            Control::Deafen => Action::Voice(VoiceAction::Deafen),
            Control::Disconnect => Action::Voice(VoiceAction::Disconnect),
            Control::Talk => Action::Hold(Hold::Mouse, true),
            Control::Compose => Action::Compose,
            Control::Send => Action::Send,
            Control::Latest => Action::Latest,
            Control::Cancel => Action::Escape,
            Control::Join => Action::Voice(VoiceAction::Join(app.channel?)),
            Control::Archives => Action::Archives(app.channel?),
            Control::Forget => Action::Forget,
        }),
        _ => None,
    }
}
