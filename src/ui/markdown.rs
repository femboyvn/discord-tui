use super::*;
use ratatui::{
    text::{Line, Span},
    widgets::Wrap,
};

fn mention(token: &str, app: &AppState) -> Option<String> {
    if let Some(rest) = token.strip_prefix(':').or_else(|| token.strip_prefix("a:")) {
        let (name, id) = rest.split_once(':')?;
        id.parse::<std::num::NonZeroU64>().ok()?;
        return Some(format!(":{name}:"));
    }
    if let Some(s) = token.strip_prefix("@&") {
        let id = s.parse::<RoleId>().ok()?;
        return Some(format!(
            "@{}",
            app.server()
                .and_then(|g| g.roles.get(&id))
                .map_or(s, |r| &r.name)
        ));
    }
    if let Some(s) = token.strip_prefix('@') {
        let id = s.trim_start_matches('!').parse::<UserId>().ok()?;
        return Some(format!("@{}", app.name(id)));
    }
    if let Some(s) = token.strip_prefix('#') {
        let id = s.parse::<ChannelId>().ok()?;
        return Some(format!("#{}", app.rooms.get(&id).map_or(s, |r| &r.name)));
    }
    None
}

fn token(out: &mut Vec<Span<'static>>, text: &str, style: Style, t: Theme) {
    if !text.is_empty() {
        out.push(Span::styled(t.clean(text).into_owned(), style));
    }
}

/// Bounded nesting for emphasis, inline code, quotes, mentions and links.
/// Keep unknown syntax readable and never emit terminal escape sequences.
fn inline(
    out: &mut Vec<Span<'static>>,
    mut s: &str,
    style: Style,
    app: &AppState,
    t: Theme,
    depth: u8,
) {
    if depth == 0 {
        return token(out, s, style, t);
    }
    let mut plain = String::new();
    'scan: while !s.is_empty() {
        if let Some(rest) = s.strip_prefix('\\')
            && let Some(ch) = rest.chars().next()
            && ch.is_ascii_punctuation()
        {
            plain.push(ch);
            s = &rest[ch.len_utf8()..];
            continue;
        }
        if let Some(rest) = s.strip_prefix('<')
            && let Some((expr, tail)) = rest.split_once('>')
            && let Some(m) = mention(expr, app)
        {
            token(out, &plain, style, t);
            plain.clear();
            token(out, &m, style.fg(t.link), t);
            s = tail;
            continue;
        }
        if s.starts_with("https://") || s.starts_with("http://") {
            let n = s.find(char::is_whitespace).unwrap_or(s.len());
            token(out, &plain, style, t);
            plain.clear();
            token(
                out,
                &s[..n],
                style.fg(t.link).add_modifier(Modifier::UNDERLINED),
                t,
            );
            s = &s[n..];
            continue;
        }
        for (marker, modifier) in [
            ("`", Modifier::empty()),
            ("**", Modifier::BOLD),
            ("__", Modifier::UNDERLINED),
            ("~~", Modifier::CROSSED_OUT),
            ("*", Modifier::ITALIC),
            ("_", Modifier::ITALIC),
        ] {
            if let Some(rest) = s.strip_prefix(marker)
                && let Some((inner, tail)) = rest.split_once(marker)
                && !inner.is_empty()
                && !inner.starts_with(' ')
                && !inner.ends_with(' ')
            {
                token(out, &plain, style, t);
                plain.clear();
                if marker == "`" {
                    token(out, inner, style.bg(t.rail), t);
                } else {
                    inline(out, inner, style.add_modifier(modifier), app, t, depth - 1);
                }
                s = tail;
                continue 'scan;
            }
        }
        let Some(ch) = s.chars().next() else {
            break;
        };
        plain.push(ch);
        s = &s[ch.len_utf8()..];
    }
    token(out, &plain, style, t);
}

fn code(out: &mut Vec<Span<'static>>, mut s: &str, t: Theme) {
    let basic = Style::new().bg(t.rail).fg(t.text);
    token(out, "  ", basic, t);
    while let Some(first) = s.chars().next() {
        let (len, fg) = if s.starts_with("//") || s.starts_with('#') {
            (s.len(), t.muted)
        } else if first == '"' || first == '\'' {
            (s[1..].find(first).map_or(s.len(), |i| i + 2), t.good)
        } else if first.is_alphanumeric() || first == '_' {
            let end = s
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(s.len());
            let color = match &s[..end] {
                "let" | "mut" | "fn" | "const" | "async" | "class" | "def" | "if" | "match"
                | "else" | "for" | "while" | "use" | "import" | "return" | "true" | "false"
                | "pub" | "struct" | "var" | "function" => t.link,
                _ if first.is_numeric() => t.idle,
                _ => t.text,
            };
            (end, color)
        } else {
            (first.len_utf8(), t.text)
        };
        token(out, &s[..len], basic.fg(fg), t);
        s = &s[len..];
    }
}

pub(super) fn message(msg: &Message, app: &AppState, t: Theme) -> Paragraph<'static> {
    let mut lines = vec![];
    let mut fence = false;
    for raw in msg.body.split('\n') {
        let mut spans = vec![];
        if let Some(language) = raw.trim_start().strip_prefix("```") {
            fence = !fence;
            if !fence || language.is_empty() {
                continue;
            }
            token(&mut spans, language, Style::new().fg(t.muted).bg(t.rail), t);
        } else if fence {
            code(&mut spans, raw, t);
        } else {
            let mut style = Style::new().fg(t.text);
            let raw = if let Some(quote) = raw.strip_prefix("> ") {
                style = style.fg(t.muted);
                token(&mut spans, "│ ", style, t);
                quote
            } else if let Some(heading) = raw
                .strip_prefix("# ")
                .or_else(|| raw.strip_prefix("## "))
                .or_else(|| raw.strip_prefix("### "))
            {
                style = style.add_modifier(Modifier::BOLD);
                heading
            } else {
                raw
            };
            inline(&mut spans, raw, style, app, t, 4);
        }
        lines.push(Line::from(spans));
    }
    if msg.edited
        && let Some(last) = lines.last_mut()
    {
        last.push_span(Span::styled(" (edited)", Style::new().fg(t.muted)));
    }
    for (name, url) in &msg.attachments {
        for value in [name, url] {
            lines.push(Line::styled(
                t.clean(value).into_owned(),
                Style::new().fg(t.link),
            ));
        }
    }
    Paragraph::new(lines).wrap(Wrap { trim: false })
}
