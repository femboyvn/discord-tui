mod common;
use discord_tui::{
    app::{AppState, Focus},
    mock,
    ui::{self, Theme},
};
use ratatui::{Terminal, backend::TestBackend, style::Color};

fn render(app: &AppState, width: u16, height: u16) -> String {
    common::draw(app, width, height).1
}

#[test]
fn responsive_breakpoints() {
    for width in [59, 60, 89, 90, 119, 120] {
        let mut app = mock::demo();
        let screen = render(&app, width, 32);
        if width == 59 {
            assert!(screen.contains("Resize"));
            assert!(!screen.contains("# general"));
            continue;
        }
        assert!(screen.contains("# general"), "{screen}");
        assert!(screen.contains("Message #general"), "{screen}");
        assert!(screen.contains("Ctrl+C"), "{screen}");
        assert_eq!(screen.contains("Northstar Lab"), width >= 90, "{screen}");
        assert_eq!(screen.contains("MEMBERS"), width >= 90, "{screen}");
        if width < 90 {
            app.focus = Focus::Channels;
            assert!(render(&app, width, 32).contains("Northstar Lab"));
            app.focus = Focus::Members;
            assert!(render(&app, width, 32).contains("MEMBERS"));
        } else {
            app.config.ui.show_members = false;
            assert!(!render(&app, width, 32).contains("MEMBERS"));
        }
    }
}

#[test]
fn compact_labels_signal_clipping_and_keep_a_body_below_each_author() {
    let mut app = mock::demo();
    let compact = render(&app, 60, 18);
    let header = compact.lines().nth(1).unwrap();
    assert!(header.contains("…  Search"), "{header}");
    app.config.ui.show_members = false;
    let medium = render(&app, 90, 27);
    assert!(
        !medium.contains("(A)  Avery Chen") || medium.contains("Morning!"),
        "{medium}"
    );

    // The final full glyph must survive even if the next glyph is wide.
    app.rooms.get_mut(&mock::GENERAL).unwrap().topic = "界".repeat(30);
    let screen = render(&app, 60, 18);
    let header = screen.lines().nth(1).unwrap();
    assert!(header.contains("界…"), "{header}");
    assert!(header.trim_end().ends_with("Search  Members"), "{header}");
}

#[test]
fn small_screens_never_panic_or_expose_chat() {
    let app = mock::demo();
    for (w, h) in [(1, 1), (0, 0), (12, 4), (120, 5), (50, 50)] {
        assert!(!render(&app, w, h).contains("# general"));
    }
}

#[test]
fn panels_use_the_specified_colors_and_have_a_portable_fallback() {
    let app = mock::demo();
    let mut terminal = Terminal::new(TestBackend::new(120, 34)).unwrap();
    terminal
        .draw(|f| {
            ui::draw(f, &app, Theme::truecolor());
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 10)].bg, Color::Rgb(30, 31, 34));
    assert_eq!(buffer[(12, 15)].bg, Color::Rgb(43, 45, 49));
    assert_eq!(buffer[(70, 5)].bg, Color::Rgb(49, 51, 56));
    terminal
        .draw(|f| {
            ui::draw(f, &app, Theme::portable());
        })
        .unwrap();
    for cell in terminal.backend().buffer().content() {
        assert!(cell.symbol().is_ascii(), "{:?}", cell.symbol());
        assert!(!matches!(cell.bg, Color::Rgb(..)));
    }
}

#[test]
fn timeline_styles_markdown_and_expands_mentions_without_terminal_controls() {
    use ratatui::style::Modifier;
    let mut app = mock::demo();
    let msg = app
        .chats
        .get_mut(&mock::GENERAL)
        .unwrap()
        .messages
        .last_entry()
        .unwrap()
        .into_mut();
    msg.body="**bold** <@3> <@&14> <#102> <:wave:123>\n```rust\nlet n = 42;\n```\nunsafe\x1b]52;data\x07".into();
    msg.attachments
        .push(("photo.png".into(), "https://example.org/photo".into()));
    let screen = render(&app, 136, 35);
    for visible in [
        "bold @Noor @Design #development :wave:",
        "photo.png",
        "https://example.org/photo",
        "let n = 42;",
    ] {
        assert!(screen.contains(visible), "{screen}");
    }
    assert!(!screen.contains("**") && !screen.contains('\x1b') && !screen.contains('\x07'));
    let mut terminal = Terminal::new(TestBackend::new(136, 35)).unwrap();
    terminal
        .draw(|f| {
            ui::draw(f, &app, Theme::truecolor());
        })
        .unwrap();
    let at = |s: &str| {
        let (y, line) = screen
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(s))
            .unwrap();
        let x = line[..line.find(s).unwrap()].chars().count();
        &terminal.backend().buffer()[(x as u16, y as u16)]
    };
    assert!(at("bold").modifier.contains(Modifier::BOLD));
    assert_ne!(at("let n").fg, at("42;").fg);
}
