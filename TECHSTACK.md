# Technology stack

These are the planned choices from [PLAN.md](PLAN.md) sections 4 and 7–9.
Versions below are targets. No dependency resolution has been performed yet.

## Rust application

Use Rust edition 2024 for the `discord-tui` binary. Commit `Cargo.lock` with
the application. The plan leaves versions open where none are shown.

| Component | Purpose |
| --- | --- |
| Ratatui 0.30, Crossterm 0.29 | Terminal rendering, keyboard, mouse and focus events |
| Tokio | Asynchronous runtime and channels |
| Serenity 0.12 | Discord Gateway and REST |
| Songbird 0.6.1 | Serenity voice integration with receive support and DAVE encryption |
| CPAL, Rubato, Ringbuf | Device I/O, resampling and bounded buffers |
| Clap | CLI parsing |
| Serde, TOML, Serde JSON | Preference serialization and DM index |
| Tracing | Diagnostics with sensitive fields excluded |
| Nucleo-matcher, Unicode-width | Fuzzy matching and terminal cell measurement |
| Thiserror, Anyhow | Typed errors and application error context |

## Runtime modes

The following CLI options are planned. See [HANDOFF.md](HANDOFF.md) for
implementation status.

| Invocation or option | Intended behavior |
| --- | --- |
| `discord-tui` | Authenticate the bot from `DISCORD_BOT_TOKEN` or a masked prompt |
| `--demo` | Explore the offline interface without credentials from phase 3 |
| `--guild <GUILD_ID>` | Select a server, optionally with `--channel <CHANNEL_ID>` |
| `--config <PATH>` | Read a specified TOML file |
| `--no-voice` | Use messaging and moderation without voice |
| `--list-audio-devices` | Enumerate local audio devices |
| `--help` | Display CLI usage |

## Discord integration

The plan calls for these Gateway intents. Enable the three privileged intents
in the Developer Portal and obtain approval where required.

| Capability | Intents |
| --- | --- |
| Guild structure and voice | `GUILDS`, `GUILD_VOICE_STATES` |
| Messages | `GUILD_MESSAGES`, `DIRECT_MESSAGES` |
| Reactions | `GUILD_MESSAGE_REACTIONS`, `DIRECT_MESSAGE_REACTIONS` |
| Typing | `GUILD_MESSAGE_TYPING`, `DIRECT_MESSAGE_TYPING` |
| Privileged content, roster and presence | `MESSAGE_CONTENT`, `GUILD_MEMBERS`, `GUILD_PRESENCES` |

Request bot permissions by enabled feature using the list in section 9 of
[PLAN.md](PLAN.md). Check effective channel access independently of intents.
Disable unavailable operations while preserving permitted ones.

## Local data

| Linux path | Contents |
| --- | --- |
| `~/.config/discord-tui/config.toml` | UI, chat, voice and storage preferences |
| `~/.local/share/discord-tui/accounts/<bot_id>/dm-index.json` | DM channel and recipient IDs only |

Use equivalent platform directories on Windows and macOS. Section 8 of
[PLAN.md](PLAN.md) gives the example configuration, including disabled mass
mentions, 50-message pages and `remember_dm_ids`. Keep tokens, messages,
drafts and audio in memory only.

## Voice pipeline

Process audio internally at 48 kHz with bounded buffers and separate
callbacks. Capture via CPAL, resample with Rubato, apply mute and transmission
controls, then send through Songbird/Opus. On receive, mix per-user streams
with individual gain before CPAL playback. Keep recording out of scope.

Verify library compatibility and feature flags during integration. Live
two-way validation requires local audio hardware and a second Discord participant.
