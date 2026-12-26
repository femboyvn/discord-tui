# Project handoff

**2026-12-26 · Live acceptance pending**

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
| 11 | Roster batching, reconnection and delayed-response checks, [CI and release automation](.github/workflows/ci.yml) and guides |

See [CODEBASE.md](CODEBASE.md) for data flow, [TECHSTACK.md](TECHSTACK.md)
for dependencies and [Rust checks](CODING_CONVENTION.md#rust-checks) for
repeatable commands.

## Release automation

- A manual Actions run builds downloadable archives without publishing.
  Pushing a new matching version tag runs the same checks and publishes
  the three native binaries, SHA-256 checksums and generated notes.
  See [publishing instructions](README.md#publish-a-release).
- [v0.1.0](https://github.com/femboyvn/discord-tui/releases/tag/v0.1.0)
  was published from `e0421f5`. All three native jobs passed in the
  [tag run](https://github.com/femboyvn/discord-tui/actions/runs/51982361301).
  GitHub blocked the publish job before startup due to billing or spending
  limits. The tested archives were published directly with the GitHub CLI.
  All three downloads matched the Actions digests and `SHA256SUMS`.
  The extracted Linux binary passed all 16 terminal checks.
- [Main at bd4c4c7](https://github.com/femboyvn/discord-tui/actions/runs/51982775551)
  passed all native jobs and uses the full tag ref for annotated tags.
  The lookup was verified against `refs/tags/v0.1.0`. Before the next tag,
  check Actions billing and availability. Automatic publication still
  needs an end-to-end run.
- Local verification with Rust 1.101.0 passed formatting, compiler checks,
  strict Clippy, 136 tests with voice, 121 without voice and the Linux
  release build. The workflow passed actionlint with ShellCheck. Simulated
  releases checked both archive formats, stable and prerelease flags, and
  rejection of mismatched versions, moved tags and missing archives.

## Review fixes

- Gateway recovery now handles disappearing shard runners and repeated
  Ready events. Server snapshots use current access, owner and name.
  A new login drops cached private archives. Late archive responses
  cannot reverse membership loss.
- History pages reconcile missed edits and deletions within their own
  range. Live changes survive delayed loads. Moving the cursor during a
  send no longer leaves a duplicate ready to submit. Eligible live edits
  and deletes work without a separate history read.
- A call switch waits for confirmation that the bot left the previous
  room. The active server and room remain visible while browsing.
  Keyboard talk needs an observed F8 release. F9 Save retries a missing
  microphone while preserving playback and keeping transmission off.
- The Unix terminal reader drains pending input after a resize or a full
  buffer. Ctrl+C and F8 release no longer need another keystroke to take
  effect. Startup requests enhanced events without waiting for the
  terminal to answer a capability query.

## Verification

- Linux with Rust 1.100.1 passed formatting, compiler checks and strict
  Clippy. Debug and release each passed all 136 Rust tests with voice and
  all 121 without it. Totals include five loopback REST tests in each
  build and two synthetic ALSA tests in the voice build. The text-only
  release has no ALSA or Opus dependency.
- All four Linux builds passed 16 [terminal checks](tests/terminal.py).
  An additional 250 runs covered partial startup replies, resizing,
  quitting, F8 release and keyboards that send only key presses.
  Another 49 cases checked seven ways to stop transmission after pastes
  of varying lengths in a simulated call.
- Two stress runs covered 3,600 inputs and 240 resizes with terminal
  restoration and unchanged preferences. In 30 demo restart checks,
  opening a DM and saving settings left the configuration unchanged and
  created no DM index. Six scenarios passed through
  `cargo run --locked -- --demo`.
- Valgrind reported zero errors and zero definitely lost bytes in 15
  voice tests. It classified 2,468 bytes as possibly lost at exit. The
  allocation traces led to ALSA configuration, the Rust thread runtime
  and the shared codec registry.
- The Windows x86-64 GNU release cross-build with voice passed strict
  Clippy and linked the client and all 13 test executables. The client
  imports only system DLLs.
- Both Apple Silicon configurations passed `cargo check` using Clang and
  Zig's Darwin headers on Linux. With voice enabled, all targets passed
  strict Clippy. Linking a macOS executable requires the macOS system
  libraries.
- The [screen tests](tests/screens.rs) cover 14 synthetic snapshots in
  two time zones. Recovery cases include a 20,000-member roster, stale
  history and send responses, lost permissions, interrupted shards, input
  release, resize and device failure.

## Next milestone

Complete [section 11](PLAN.md#11-testing-and-acceptance-criteria) on an
authorized test server and a desktop with audio devices. The workspace
has no `/dev/snd`. No live login, messages, moderation or calls were used.
Keep credentials, message contents, drafts, audio and live payloads out
of files, logs and fixtures.

1. Sign in as the organization's bot with the [required intents](TECHSTACK.md#discord-integration).
   Compare the visible channels, private and archived threads, posts,
   roster and presence against the bot's access. Repeat with reduced
   permissions and after removing the bot from a private archive.
2. Check live delivery, editing, replies, reactions, pagination and draft
   isolation. Restart and verify DM restoration, forgetting and disabled
   persistence. Only account-scoped ID pairs belong in the index.
   Exercise live edits and deletes in a channel without history access.
3. Use designated test targets. Verify cancellation first, then exercise
   approved actions and verify history preservation on a ban. Change role
   order and permissions between opening and submitting a confirmation.
4. With other test participants, check concurrent playback, gains and
   Stage permissions. Calls start muted. Switch focus away and back before
   F5. Tap F8 once and release it to enable keyboard talk. Verify F8 and
   mouse release, focus loss, deafen, moving between chats, leaving and
   switching calls within and between servers. The GW indicator measures
   the Gateway heartbeat.
5. Interrupt the connection and audio devices. Check that transmission
   stays off until a new unmute, text remains usable without hardware,
   and terminal settings return on exit. Reconnect the same microphone
   and use F9 Save to check input recovery while listening.
