use super::*;
use crate::app::Dialog;

impl Canvas<'_, '_> {
    pub(super) fn modal(&mut self, area: Rect, width: u16, height: u16, title: &str) -> Rect {
        let t = self.t;
        let w = width.min(area.width - 4);
        let h = height.min(area.height - 2);
        let r = region(area, (area.width - w) / 2, (area.height - h) / 2, w, h);
        self.view.regions.clear();
        self.hit(area, Hit::Backdrop);
        self.hit(r, Hit::Modal);
        if area.width - w < 10 || area.height - h < 4 {
            self.fill(area, t.rail);
        }
        self.fill(
            region(area, r.x - area.x + 1, r.y - area.y + 1, w, h),
            t.rail,
        );
        self.fill(r, t.side);
        self.fill(row(r, 0), t.accent);
        self.bold(inset(row(r, 1), 2), title, Color::White);
        self.button(
            region(r, w - 5, 1, 4, 1),
            "×",
            t.muted,
            t.side,
            Control::Cancel,
        );
        r
    }

    pub(super) fn dialog(&mut self, area: Rect, dialog: &Dialog, app: &AppState) {
        let t = self.t;
        match dialog {
            Dialog::Audio(panel) => self.audio_settings(area, app, panel),
            Dialog::Volume { user, name } => self.volume(
                area,
                name,
                app.call.volumes.get(user).copied().unwrap_or(100),
            ),
            Dialog::List {
                title,
                subtitle,
                items,
                index,
                filter,
            } => {
                let extra = if filter.is_some() {
                    2
                } else {
                    subtitle.lines().take(3).count() as u16
                };
                let top = 3 + extra;
                let r = self.modal(area, 62, top + items.len().clamp(1, 16) as u16 + 2, title);
                if let Some((_, draft)) = filter {
                    let field = inset(row(r, 3), 2);
                    self.fill(field, t.rail);
                    self.text(field, "›", t.link);
                    let before = &draft.text[..draft.cursor];
                    let mut start = 0;
                    while before[start..].width() > usize::from(field.width - 4) {
                        start += before[start..].chars().next().map_or(1, char::len_utf8);
                    }
                    self.text(
                        region(field, 2, 0, field.width - 3, 1),
                        &draft.text[start..],
                        t.text,
                    );
                    let x = t
                        .clean(&before[start..])
                        .width()
                        .min(usize::from(field.width - 3)) as u16;
                    self.frame.set_cursor_position((field.x + 2 + x, field.y));
                } else {
                    for (i, l) in subtitle.lines().take(3).enumerate() {
                        self.text(inset(row(r, 2 + i as u16), 2), l, t.muted);
                    }
                }
                let capacity = r.height.saturating_sub(top + 2);
                if items.is_empty() {
                    self.text(inset(row(r, top), 2), "No results", t.muted);
                }
                let start = start_index(*index, items.len(), capacity);
                for (i, item) in items.iter().enumerate().skip(start).take(capacity as usize) {
                    let line = inset(row(r, top + (i - start) as u16), 1);
                    if i == *index {
                        self.fill(line, t.selected);
                        self.bold(line, "›", t.link);
                    }
                    self.text(
                        inset(line, 2),
                        &item.label,
                        if item.enabled { t.text } else { t.muted },
                    );
                    if !item.enabled {
                        self.text(region(line, line.width - 10, 0, 10, 1), "Disabled", t.muted);
                    }
                    self.hit(line, Hit::Option(i));
                }
                let help = if items.len() > capacity as usize {
                    format!(
                        "{} / {}      ↑ ↓ Navigate     Enter Select     Esc Close",
                        index + 1,
                        items.len()
                    )
                } else {
                    "Enter Select    Esc Close".into()
                };
                self.text(inset(row(r, r.height - 1), 2), &help, t.muted);
            }
            Dialog::Confirm {
                request,
                description,
                yes,
            } => {
                let r = self.modal(area, 60, 12, request.kind.label());
                for (y, l) in description.lines().take(3).enumerate() {
                    self.text(inset(row(r, y as u16 + 2), 2), l, t.text);
                }
                let target = request.target;
                self.text(
                    inset(row(r, 5), 2),
                    &format!("User ID {}", target.user),
                    t.muted,
                );
                if let Some(id) = target.guild {
                    self.text(inset(row(r, 6), 2), &format!("Server ID {id}"), t.muted);
                }
                match request.kind {
                    crate::app::ModerationKind::Move(id) => {
                        self.text(
                            inset(row(r, 7), 2),
                            &format!("Destination ID {id}"),
                            t.muted,
                        );
                    }
                    crate::app::ModerationKind::Delete(id) => {
                        self.text(inset(row(r, 7), 2), &format!("Message ID {id}"), t.muted);
                    }
                    _ => {}
                }
                for (i, label) in ["Yes", "No"].into_iter().enumerate() {
                    let selected = (i == 0) == *yes;
                    let rect = region(r, r.width / 2 - 14 + i as u16 * 16, 8, 12, 1);
                    self.fill(
                        rect,
                        if !selected {
                            t.input
                        } else if *yes {
                            t.danger
                        } else {
                            t.accent
                        },
                    );
                    if selected {
                        self.centered(rect, &format!("› {label}"), Color::White);
                    } else {
                        self.centered(rect, label, t.text);
                    }
                    self.hit(rect, Hit::Option(i));
                }
                self.centered(
                    row(r, 10),
                    "Y Yes    N / Esc Cancel    ← → Select    Enter OK",
                    t.muted,
                );
            }
        }
    }
}
