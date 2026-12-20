use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_discord-tui"))
        .env_remove("DISCORD_BOT_TOKEN")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_is_usable_without_a_terminal_or_credentials() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--demo",
        "--no-voice",
        "--list-audio-devices",
        "--guild",
        "--channel",
        "--config",
    ] {
        assert!(help.contains(flag), "missing {flag} in {help}");
    }
    assert!(!help.contains("--token"));
}

#[test]
fn rejects_unscoped_and_invalid_snowflakes() {
    for args in [
        vec!["--channel", "12"],
        vec!["--guild", "0"],
        vec!["--guild", "1", "--channel", "-1"],
    ] {
        assert_eq!(run(&args).status.code(), Some(2));
    }
}

#[test]
fn invalid_configuration_never_echoes_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    for config in [
        "[chat]\nhistory_page_size = 0",
        "[chat]\nhistory_page_size = 101",
        "[voice]\ninput_volume = -0.1",
        "[voice]\noutput_volume = nan",
        "token = 'sensitive-example'",
        "malformed = {sensitive-example",
    ] {
        std::fs::write(&path, config).unwrap();
        let out = run(&["--demo", "--config", path.to_str().unwrap()]);
        assert!(!out.status.success(), "accepted {config}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("config"), "{error}");
        assert!(!error.contains("sensitive-example"));
    }
}

#[test]
fn redirected_input_never_prompts_for_a_secret() {
    let out = run(&[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("terminal"));
    assert!(out.stdout.is_empty());
}

#[test]
fn device_listing_needs_neither_login_nor_terminal() {
    let out = run(&["--list-audio-devices"]);
    assert!(out.status.success());
    let screen = String::from_utf8_lossy(&out.stdout);
    assert!(
        screen.contains("Inputs") && screen.contains("Outputs"),
        "{screen}"
    );
    assert!(!screen.contains('\x1b'));
}
