use super::*;
use crate::{
    app::{AudioSettings, Hold},
    config::InputMode,
};

impl Canvas<'_, '_> {
    fn slider(&mut self, r: Rect, index: usize, value: u8, max: u8) {
        let t = self.t;
        let width = r.width.saturating_sub(7);
        let n = u16::from(value) * width / u16::from(max);
        let marker = if t.ascii { "=" } else { "━" };
        self.text(
            region(r, 0, 0, width, 1),
            &marker.repeat(usize::from(width)),
            t.muted,
        );
        self.text(
            region(r, 0, 0, width, 1),
            &marker.repeat(usize::from(n)),
            t.link,
        );
        let x = u16::from(value) * (width - 1) / u16::from(max);
        self.bold(region(r, x, 0, 1, 1), "●", Color::White);
        self.bold(
            region(r, width + 1, 0, 6, 1),
            &format!("{value:3}%"),
            t.text,
        );
        for i in 0..width {
            let v = (i * u16::from(max) + (width - 1) / 2) / (width - 1);
            self.hit(region(r, i, 0, 1, 1), Hit::Slider(index, v as u8));
        }
    }

    pub(super) fn volume(&mut self, area: Rect, name: &str, value: u8) {
        let t = self.t;
        let r = self.modal(area, 54, 10, "Playback volume");
        self.text(inset(row(r, 2), 2), name, t.text);
        self.slider(inset(row(r, 4), 3), 0, value, 200);
        let reset = region(r, r.width / 2 - 7, 6, 14, 1);
        self.fill(reset, t.input);
        self.centered(reset, "Reset to 100%", t.text);
        self.hit(reset, Hit::Option(1));
        self.centered(row(r, 8), "← → Adjust    Enter Close", t.muted);
    }

    pub(super) fn audio_settings(&mut self, area: Rect, app: &AppState, panel: &AudioSettings) {
        let t = self.t;
        let r = self.modal(area, 68, 21, "Voice & Audio Settings");
        let tall = r.height >= 20;
        let cfg = &panel.draft;
        let test = if panel.testing {
            "Stop test"
        } else {
            "Test microphone"
        };
        let labels = [
            "Input device",
            "Input volume",
            "Output device",
            "Output volume",
            "Input mode",
            test,
            "Auto reconnect",
        ];
        for (i, label) in labels.into_iter().enumerate() {
            let y = if tall { 3 + i as u16 * 2 } else { 2 + i as u16 };
            let line = inset(row(r, y), 1);
            self.hit(line, Hit::Option(i));
            if panel.index == i {
                self.fill(line, t.selected);
                self.bold(line, "›", t.link);
            }
            self.text(
                inset(line, 2),
                label,
                if panel.index == i {
                    Color::White
                } else {
                    t.text
                },
            );
            let input = region(line, 19, 0, line.width - 20, 1);
            match i {
                1 | 3 => {
                    let gain = if i == 1 {
                        cfg.input_volume
                    } else {
                        cfg.output_volume
                    };
                    self.slider(input, i, (gain * 100.).round() as u8, 100);
                }
                5 if panel.testing => {
                    let level = if app.active_test.is_none() {
                        Some(app.call.level)
                    } else {
                        panel.test_level
                    };
                    if let Some(value) = level {
                        let n = u16::from(value) * (input.width - 7) / 100;
                        self.text(input, &"|".repeat(n as usize), t.good);
                        self.bold(
                            region(input, input.width - 6, 0, 6, 1),
                            &format!("{value:3}%"),
                            t.good,
                        );
                    } else {
                        self.text(input, "Opening microphone…", t.muted);
                    }
                }
                _ => {
                    let value = match i {
                        0 => cfg.input_device.as_str(),
                        2 => cfg.output_device.as_str(),
                        4 if app.call.channel.is_none() => "Push to Talk · join to change",
                        4 if cfg.input_mode == InputMode::OpenMicrophone => {
                            "Open Microphone · this call"
                        }
                        4 if app.can_hold(Hold::Key) => "Push to Talk · F8",
                        4 => "Push to Talk · F8 unavailable",
                        5 if panel.test_failed => "Input unavailable · retry",
                        5 if app.demo => "Demo · simulated level",
                        5 => "Local only · never sent",
                        6 if cfg.auto_reconnect => "On",
                        _ => "Off",
                    };
                    let color = if i == 5 {
                        if panel.test_failed { t.danger } else { t.muted }
                    } else {
                        t.link
                    };
                    self.text(input, value, color);
                    if matches!(i, 0 | 2) {
                        self.text(region(input, input.width - 1, 0, 1, 1), "›", t.link);
                    }
                }
            }
        }
        let buttons = if tall { 17 } else { r.height - 3 };
        for (i, label) in ["Save", "Back"].into_iter().enumerate() {
            let r = region(r, r.width / 2 - 14 + i as u16 * 16, buttons, 12, 1);
            self.fill(
                r,
                if panel.index == i + 7 {
                    t.accent
                } else {
                    t.input
                },
            );
            self.centered(
                r,
                label,
                if panel.index == i + 7 {
                    Color::White
                } else {
                    t.text
                },
            );
            self.hit(r, Hit::Option(i + 7));
        }
        self.centered(
            row(r, buttons + 2),
            "↑ ↓ Navigate   ← → Change   Enter Select   Esc Back",
            t.muted,
        );
    }
}
