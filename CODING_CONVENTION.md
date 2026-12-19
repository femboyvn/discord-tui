# Coding conventions

These are recommended Rust practices for implementing [PLAN.md](PLAN.md).
The plan defines product behavior. [CODEBASE.md](CODEBASE.md) describes
module responsibilities.

## Rust style

- Use Rust 2024 and standard rustfmt formatting. Use `snake_case` for files,
  modules, functions and variables, `UpperCamelCase` for types and variants,
  and `SCREAMING_SNAKE_CASE` for constants.
- Keep items private until another module needs them. Prefer typed IDs for
  guilds, channels, users and messages so they cannot be confused.
- Name actions for intent, such as `OpenChannel`, and events for observations,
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
  Always handle transmission stop events, even with an overlay open.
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
| Input | Focus cycling, composer shortcuts, mouse hit detection, compact voice controls |
| Conversations | Overlapping pages, duplicate events, late history, drafts, DM forget and restart |
| Moderation | Missing permissions, higher roles, invalid targets, default No, cancellation and single submission |
| Voice | Synthetic mixing and resampling, buffer limits, unreliable release events, every stop condition |
| Recovery | Network reconnect, device loss, continued text use and terminal cleanup |

## Rust checks

Run from the repository root once the manifest and lockfile exist and rustfmt
and Clippy are installed.

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

For interactive changes, also exercise the relevant behavior in a terminal.
From phase 3 onward, use `cargo run --locked -- --demo` for offline checks.
Track live Discord and audio validation separately in [HANDOFF.md](HANDOFF.md).
