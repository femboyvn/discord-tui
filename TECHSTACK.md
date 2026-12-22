# Technology stack

[Cargo.toml](Cargo.toml) defines the Rust 2024 package and its optional
`voice` feature, enabled by default. [Cargo.lock](Cargo.lock) pins the
resolved dependencies. Use `--locked` for builds and tests. See
[README.md](README.md) for the CLI and [HANDOFF.md](HANDOFF.md) for the
platforms checked.

## Rust application

| Component | Use |
| --- | --- |
| Ratatui 0.30.2, Crossterm 0.29.0 | Terminal drawing, event stream, focus, mouse, bracketed paste and enhanced key events |
| Tokio, futures-util, signal-hook | Service tasks, bounded event queues, latest-value controls and shutdown |
| Serenity 0.12.5 | Bot authentication, Gateway, Discord cache and REST with rustls |
| Songbird 0.6.1 | Serenity integration, voice transport, DAVE support and decoded voice reception |
| CPAL 0.16, Rubato 0.16, Ringbuf 0.4, Symphonia 0.5 | Local audio, sample-rate conversion, bounded queues and PCM stream adaptation |
| Clap, Serde, TOML, Serde JSON, dirs, tempfile | Launch options, validated preferences, platform directories and atomic DM index writes |
| Nucleo-matcher, Unicode-width, Unicode-segmentation, Chrono | Fuzzy selection, terminal cell width, grapheme editing and time formatting |
| Base64 | OSC 52 clipboard request for a user ID |
| Thiserror, Anyhow, Tracing | Typed config errors, application errors and a credential-free authentication event |

On Unix, Crossterm's `use-dev-tty` feature selects level-triggered
polling through `filedescriptor`. The reader keeps checking for unread
input after a resize or a full buffer. This lets F8 release and Ctrl+C
take effect without waiting for another keystroke. The client requests
enhanced keyboard events directly so a missing device reply cannot stall
startup in raw mode. Windows uses native key events. Keyboard talk
requires an observed F8 release on both platforms. The
[terminal tests](tests/terminal.py) cover partial replies and full buffers.

The default Linux build needs ALSA development headers. Install the Opus
development package or use a CMake toolchain for the bundled library.
`--no-voice` skips live audio at runtime. `--no-default-features` omits
the audio dependencies at build time. Both builds have an offline demo
with simulated voice controls. `--demo --no-voice` disables those controls.

## Discord integration

Serenity requests the following Gateway intents. Configure [privileged
intents](https://docs.discord.com/developers/events/gateway#privileged-intents)
in the Developer Portal. The app verifies the bot identity before starting
the Gateway and checks the Gateway identity against the same bot ID.

| Capability | Intents |
| --- | --- |
| Guild structure and voice | `GUILDS`, `GUILD_VOICE_STATES` |
| Messaging | `GUILD_MESSAGES`, `DIRECT_MESSAGES` |
| Reactions | `GUILD_MESSAGE_REACTIONS`, `DIRECT_MESSAGE_REACTIONS` |
| Typing | `GUILD_MESSAGE_TYPING`, `DIRECT_MESSAGE_TYPING` |
| Privileged content, roster and presence | `MESSAGE_CONTENT`, `GUILD_MEMBERS`, `GUILD_PRESENCES` |

Grant only the [permissions](https://docs.discord.com/developers/topics/permissions)
needed in each server and channel. The app checks permission overwrites,
role hierarchy and eligibility again for destructive actions.

| Capability | Permissions to consider |
| --- | --- |
| Read and write | View Channels, Read Message History, Send Messages, Add Reactions |
| Threads and posts | Send Messages in Threads, plus access to the parent and private thread membership where applicable |
| Delete others' messages | Manage Messages |
| Timeout, kick or ban | Moderate Members, Kick Members, Ban Members respectively |
| Voice and voice-channel text | Connect, plus Speak for transmitting and text permissions for chat |
| Voice moderation | Mute Members, Deafen Members, Move Members and access to the destination |

[Thread access](https://docs.discord.com/developers/topics/threads) follows
the parent channel. Manage Threads allows broader private archive access.
The app handles forum and media parents as lists of thread conversations.
A bot cannot enumerate a complete historical DM inbox at startup.

## Local data

The paths below are relative to the platform directories reported by `dirs`.

| Platform | Preferences root | Data root |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME` or `~/.config` | `$XDG_DATA_HOME` or `~/.local/share` |
| macOS | `~/Library/Application Support` | `~/Library/Application Support` |
| Windows | `%APPDATA%` | `%LOCALAPPDATA%` |

- Preferences use `discord-tui/config.toml` under the preferences root,
  unless `--config` selects a file. The [example](examples/config.toml)
  contains all fields. Unknown keys and invalid values fail without
  echoing file contents. Supported page sizes range from 1 to 100.
- The index uses `discord-tui/accounts/<bot_id>/dm-index.json` under the
  data root. Only `channel_id` and `recipient_id` are serialized per record.
  `remember_dm_ids = false` skips index operations. A malformed index is
  left untouched.
- No log subscriber or recording service is installed. Credentials, message
  bodies, drafts and audio have no application storage format.

## Voice pipeline

Songbird handles Discord's [voice connection and DAVE protocol](https://docs.discord.com/developers/topics/voice-connections).
The driver receives mono PCM at 48 kHz. Playout uses speaking events to map
stream identifiers to users. It applies local gains, sums speakers, clamps
the result, resamples for the output device and fills a bounded 120 ms
queue. An underrun produces silence. The output callback drains audio on
deafen.

CPAL input is downmixed to mono. While transmission is enabled the client
resamples to 48 kHz and queues up to four 20 ms frames. Each press has its
own generation. Release, mute, focus loss, teardown or failure invalidates
queued samples. A separate microphone test uses a closed gate or the
active call's muted level meter. `GW` measures the Discord Gateway heartbeat.

Voice devices stay on their own thread. Device or connection recovery
requires a fresh unmute. Selecting a different chat leaves the one active
voice connection in place. [CODEBASE.md](CODEBASE.md) describes ownership
and communication between tasks.
