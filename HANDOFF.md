# Project handoff

**2026-12-21 · Local branch `discord-tui-release` · Live acceptance pending**

The Rust 2024 client implements the first release in [PLAN.md](PLAN.md).
Start with [README.md](README.md) and try `cargo run --locked -- --demo`.
For a machine without native audio libraries use
`cargo run --locked --no-default-features -- --demo`.
The demo uses synthetic data and simulated calls. No token is needed.

## Milestones

| Phase | Implemented |
| --- | --- |
| 1 | CLI, validated preferences, terminal setup, event loop and cleanup |
| 2–3 | Responsive Ratatui layout, keyboard, mouse, dialogs, demo and screen snapshots |
| 4–5 | Official bot login, Gateway and REST, messaging, threads, posts, bot-scoped DM index and drafts |
| 6–7 | Member chunking, presence, profiles, permission checks and default-No moderation confirmations |
| 8–10 | Songbird with DAVE, CPAL capture and playback, per-user mixing, device controls and guarded push-to-talk |
| 11 | Roster batching, reconnection and delayed-response checks, builds, [CI](.github/workflows/ci.yml) and guides |

See [CODEBASE.md](CODEBASE.md) for data flow, [TECHSTACK.md](TECHSTACK.md)
for dependencies and [Rust checks](CODING_CONVENTION.md#rust-checks) for
repeatable commands.

## Verification

- Linux with Rust 1.100.1 passed formatting, compiler checks and strict
  Clippy. The default configuration passed 111 Rust tests, the text-only
  configuration passed 100, and each passed 11 Unix terminal checks.
- Two separate loopback REST tests and a synthetic ALSA device check
  passed. Four terminal scenarios also passed through
  `cargo run --locked -- --demo`.
- The Windows x86-64 GNU release cross-build with voice succeeded. The
  executable imports only system DLLs. The Apple Silicon text-only
  configuration passed `cargo check` using Darwin headers on Linux.
  Linking a macOS executable requires the macOS system libraries.
- The [screen tests](tests/screens.rs) cover 13 synthetic snapshots in
  two time zones. Recovery cases include a 20,000-member roster, stale
  history and send responses, lost permissions, interrupted shards, input
  release, resize and device failure.
- The [workflow](.github/workflows/ci.yml) targets Linux, macOS and
  Windows. It was linted locally. Hosted CI and native execution on macOS
  and Windows remain unverified.

## Next milestone

Complete [section 11](PLAN.md#11-testing-and-acceptance-criteria) on an
authorized test server and a desktop with audio devices. The workspace
has no `/dev/snd`. No live login, messages, moderation or calls were used.
Keep credentials, message contents, drafts, audio and live payloads out
of files, logs and fixtures.

1. Sign in as the organization's bot with the [required intents](TECHSTACK.md#discord-integration).
   Compare the visible channels, private and archived threads, posts,
   roster and presence against the bot's access. Repeat with reduced
   permissions.
2. Check live delivery, editing, replies, reactions, pagination and draft
   isolation. Restart and verify DM restoration, forgetting and disabled
   persistence. Only account-scoped ID pairs belong in the index.
3. Use designated test targets. Verify cancellation first, then exercise
   approved actions and verify history preservation on a ban. Change role
   order and permissions between opening and submitting a confirmation.
4. With other test participants, check concurrent playback, gains and
   Stage permissions. Calls start muted. Switch focus away and back before
   F5. Verify F8 and mouse release, focus loss, deafen, moving between
   chats, leaving and switching calls. The GW indicator measures the
   Gateway heartbeat.
5. Interrupt the connection and audio devices. Check that transmission
   stays off until a new unmute, text remains usable without hardware,
   and terminal settings return on exit.
