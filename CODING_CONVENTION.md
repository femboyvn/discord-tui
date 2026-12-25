# Coding conventions

These are Rust practices for maintaining [PLAN.md](PLAN.md)'s client.
The plan defines product behavior. [CODEBASE.md](CODEBASE.md) describes
module responsibilities.

## Rust style

- Use Rust 2024 and standard rustfmt formatting. Use `snake_case` for files,
  modules, functions and variables, `UpperCamelCase` for types and variants,
  and `SCREAMING_SNAKE_CASE` for constants.
- Keep items private until another module needs them. Prefer typed IDs for
  guilds, channels, users and messages so they cannot be confused.
- Name actions for intent, such as `Action::Open`, and events for observations,
  such as `HistoryLoaded`. Include the relevant IDs in asynchronous results.
- Use `Result` for fallible operations. Use thiserror for errors callers can
  handle and anyhow for startup and application context. Avoid panics on
  user input, remote data, missing devices or closed channels.
- Explain invariants and unusual decisions in comments. Keep diagnostic
  fields explicit. Never log raw Discord payloads, credentials or audio.

## State, rendering and input

- Apply state transitions in the application loop. Keep I/O in services.
  Avoid holding locks across `.await` or blocking on a request during a frame.
- Derive mouse hit regions and widgets from the same layout. Measure terminal
  cells with Unicode-width. Provide true-color, 256-color and Unicode fallbacks.
- Route keyboard and mouse through shared actions. Respect dialog and composer
  focus so typing a shortcut letter cannot trigger a moderation action.
  Bind menu actions to IDs when the menu opens. Always handle transmission
  stop events, even with an overlay open. Block hidden actions at the resize
  notice.
- Use the bindings in section 6 of [PLAN.md](PLAN.md). Confirm destructive
  actions with Yes/No. Start on No, let arrows select and Enter activate,
  support mouse clicks, confirm with Y and cancel with N or Esc.
- Keep terminal restoration in one cleanup path. Cover normal exit, Ctrl+C,
  initialization failure after terminal changes and unexpected failures.

## Voice and storage

- Keep audio callbacks independent of rendering. Use bounded buffers, avoid
  blocking work in callbacks and test empty and full buffer behavior.
- Gate transmission in the audio path. Start muted in push-to-talk mode.
  For F8 or the on-screen Talk button, require reliable press and release
  events. Stop on release, focus loss, mute, connection loss or device error.
- Serialize explicit preference and DM index types. Never serialize all of
  `AppState`. Test the saved fields and isolation between bot accounts.

## Test design

Place focused unit tests beside their modules and cross-module scenarios in
`tests/`. Use synthetic fixtures, simulated services and temporary storage.
Keep the default suite runnable without a token, network or audio device.

| Area | Cases to cover |
| --- | --- |
| Rendering | Snapshot the resize notice at 59 columns, chat overlays at 60 and 89, collapsible members at 90 and 119, and all four panels at 120 |
| Input | Focus cycling, composer shortcuts, mouse hit detection, compact voice controls, F8 release and Ctrl+C immediately after a full input buffer |
| Conversations | Overlapping pages, partial edits during loading, revoked private membership, draft changes, DM forget and restart |
| Moderation | Missing permissions, higher roles, invalid targets, default No, cancellation and single submission |
| Voice | Synthetic mixing and resampling, buffer limits, unreliable release events, every stop condition, delayed leave confirmation and same-name device recovery |
| Recovery | Network reconnect, device loss, continued text use and terminal cleanup |

## Rust checks

Run from the repository root using stable Rust with rustfmt and Clippy.

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo clippy --locked --all-targets --no-default-features -- -D warnings
cargo test --locked --all-targets --no-default-features
python3 tests/docs.py
```

The default tests run offline. The ignored tests below use a loopback REST
server and a synthetic Linux ALSA device. They do not use Discord credentials
or physical audio. Run them separately where those facilities are available.

```sh
cargo test --locked --lib loopback_tests -- --ignored
ALSA_CONFIG_PATH="$PWD/tests/alsa-null.conf" cargo test --locked --lib synthetic_alsa -- --ignored
```

For interactive changes, exercise `cargo run --locked -- --demo` in a
terminal. On Unix, `python3 tests/terminal.py` tests the last debug binary.
Build and check the release executable separately.

```sh
cargo build --locked --release
python3 tests/terminal.py target/release/discord-tui
```

The [screen tests](tests/screens.rs) render only synthetic data. After an
intentional UI change, run
`UPDATE_SNAPSHOTS=1 cargo test --locked --test screens`, inspect every
changed [snapshot](tests/snapshots/) and run the tests again without the
environment variable. The demo uses UTC for stable screenshots. Live chat
uses the local time zone.

Track authorized live Discord and audio validation separately in
[HANDOFF.md](HANDOFF.md).
