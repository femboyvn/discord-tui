# Discord TUI — Desktop-Style Discord Client for Ratatui

## 1. Project overview

Build a native Rust terminal application called `discord-tui` that follows the Discord desktop GUI, allowing you to operate your organization's official Discord bot account.

The application will support **real-time messaging, moderation, direct messages, full member lists, and two-way voice chat**.

### Confirmed requirements

| Feature | Decision |
|---|---|
| Account | Official organization bot account |
| Interface | Discord desktop-inspired dark theme |
| Framework | Rust + Ratatui |
| Controls | Keyboard and mouse |
| Conversations | All conversations accessible to the bot |
| Members | Full member list with live presence |
| Moderation | Delete, timeout, kick and ban |
| Confirmation | Simple Yes/No dialog |
| Voice chat | Listen and speak using local audio devices |
| Push-to-talk | Hold keyboard key or on-screen button |
| DM persistence | Store channel and recipient IDs only |
| Deployment | Local desktop computer |

## 2. Desktop-style interface

### Main screen

```text
┌──────┬──────────────────────┬──────────────────────────────────────────────────┬────────────────────┐
│      │ My Organization    ⌄ │ # general  │ General discussion        ☰  ⌕  👥 │ MEMBERS — 128      │
│  ◉   ├──────────────────────┼──────────────────────────────────────────────────┤                    │
│ ──── │                      │                                                  │ ADMIN — 2          │
│      │ ⌄ INFORMATION        │             ─── December 19, 2026 ───            │ ● Alice            │
│▌ MO  │   # rules            │                                                  │ ● Charlie          │
│      │   # announcements    │  (A) Alice                              10:24 AM │                    │
│  RS  │                      │      Hey everyone!                               │ MODERATOR — 1      │
│      │ ⌄ TEXT CHANNELS      │                                                  │ ◐ Daniel           │
│  GH  │  ▌# general          │  (B) Bob                                10:25 AM │                    │
│      │   # development    3 │      Can someone help me?                        │ ONLINE — 23        │
│  DX  │   # support          │                                                  │ ● Bob              │
│      │   # off-topic        │  (O) Official  APP                      10:26 AM │ ● Emily            │
│      │                      │      Of course! What do you need?                │ ● Frank            │
│      │ ⌄ VOICE CHANNELS     │                                                  │ ⊖ George           │
│      │   🔊 General         │  ─────────────────── NEW ─────────────────────── │                    │
│      │      ● Alice  )))    │                                                  │ OFFLINE — 102      │
│      │      ● Bob           │  (B) Bob                                10:27 AM │ ○ Henry            │
│      │      ● Official      │      Thanks!                                     │ ○ Jack             │
│      │   🔊 Meeting Room    │                                                  │ ○ Kate             │
│      ├──────────────────────┤                                                  │                    │
│      │ ▂▄▆ Voice Connected  │                                                  │                    │
│      │ General          [✕] │                                                  │                    │
│      │ [Hold to Talk]       │                                                  │                    │
│      ├──────────────────────┤ ┌──────────────────────────────────────────────┐ │                    │
│      │ ● Official    APP    │ │ Message #general...                        ↵ │ │                    │
│      │   🎙   🎧   ⚙         │ └──────────────────────────────────────────────┘ │                    │
└──────┴──────────────────────┴──────────────────────────────────────────────────┴────────────────────┘
  Tab Focus   Ctrl+K Switch   i Compose   m Moderate   F8 Talk   ? Help   Ctrl+C Quit
```

The actual interface will use colored backgrounds, subtle separators and highlighting to reproduce Discord's visual hierarchy without excessive terminal borders.

### Interface components

| Component | Features |
|---|---|
| Server rail | Server initials, selection indicators, unread badges |
| Home button | Direct messages and recent conversations |
| Channel sidebar | Collapsible categories, channels, threads and voice participants |
| Chat header | Channel name, topic, search and member toggle |
| Message timeline | Usernames, timestamps, replies, Markdown and attachments |
| Composer | Multiline input, drafts, editing and reply previews |
| Member sidebar | Role groups, presence indicators, profiles and moderation |
| Voice panel | Connection quality, active channel, talking and disconnect controls |
| Account panel | Bot identity, microphone, headphones and settings |
| Status bar | Context-sensitive shortcuts and notifications |

### Color scheme

Follow Discord's familiar dark appearance.

| Element | Hex |
|---|---|
| Server rail | `#1E1F22` |
| Channel sidebar | `#2B2D31` |
| Chat background | `#313338` |
| Message input | `#383A40` |
| Selected channel | `#404249` |
| Discord blurple | `#5865F2` |
| Primary text | `#DBDEE1` |
| Secondary text | `#949BA4` |
| Online / connected | `#23A55A` |
| Idle | `#F0B232` |
| Busy / danger | `#F23F43` |

Provide true-color, 256-color and Unicode fallback support without requiring custom fonts.

### Responsive behavior

- **120+ columns** — Full four-panel layout.
- **90–119 columns** — Collapsible member sidebar.
- **60–89 columns** — Chat-focused layout with navigation overlays.
- **Smaller terminals** — Resize notification.

Voice connection controls remain accessible in compact layouts.

## 3. Account and conversations

### Official bot account

Authenticate using a bot token supplied through `DISCORD_BOT_TOKEN` or a masked login prompt.

Your bot will retain its configured Discord name, avatar and APP/BOT designation. Messages, moderation actions and voice participation will use this identity.

### Supported conversations

| Conversation type | Support |
|---|---|
| Server text channels | Yes |
| Announcement channels | Yes |
| Private channels | When permitted |
| Public threads | Yes |
| Private threads | When accessible |
| Archived threads | Browse permitted archives |
| Forum posts | Yes |
| Media channel posts | Yes |
| Voice channel text chat | When permitted |
| One-to-one bot DMs | Yes |
| Group DMs | Unavailable to Discord bots |

Discord's [bot account restrictions](https://docs.discord.com/developers/topics/oauth2#bot-users) and [thread permissions](https://docs.discord.com/developers/topics/threads) determine which conversations are accessible.

### Direct message screen

```text
┌──────┬─────────────────────────┬───────────────────────────────────────────────┐
│      │ Find a conversation...  │ @ Alice                              ● Online │
│▌ ◉   ├─────────────────────────┼───────────────────────────────────────────────┤
│ ──── │                         │                                               │
│      │ DIRECT MESSAGES       + │  (A) Alice                           10:24 AM │
│  MO  │                         │      Hello, I need some help.                 │
│      │ ▌● Alice                │                                               │
│  RS  │  ● Bob                2 │  (O) Official  APP                   10:25 AM │
│      │  ◐ Charlie              │      Sure! How can I help you?                │
│  GH  │  ○ Daniel               │                                               │
│      │  ● Emily                │                                               │
│      │                         │                                               │
│      ├─────────────────────────┤ ┌───────────────────────────────────────────┐ │
│      │ ● Official       APP    │ │ Message @Alice...                         │ │
│      │   🎙   🎧   ⚙            │ └───────────────────────────────────────────┘ │
└──────┴─────────────────────────┴───────────────────────────────────────────────┘
```

Discord's bot API does not provide a complete historical DM inbox at startup. The application will therefore:

- Discover conversations through incoming DM events.
- Allow opening an existing DM through a known recipient.
- Remember DM channel IDs and recipient IDs locally, separated by bot identity.
- Fetch current message history when opening a conversation.
- Provide a command to forget locally remembered conversations.
- Keep message contents out of persistent storage.

### Messaging features

- Real-time incoming messages.
- Send, reply, edit and delete messages.
- Paginated history, initially loading 50 messages.
- Automatic loading of older messages.
- Basic Markdown and syntax-highlighted code blocks.
- User, role and channel mention rendering.
- Emoji and custom emoji text representations.
- Attachment names and URLs.
- Reaction display and toggling where permitted.
- Unread counters and jump-to-latest controls.
- Per-conversation drafts.
- Typing indicators.
- Quick conversation switching.
- Message search within loaded history.

## 4. Voice chat

Voice chat will be a core feature of the first release.

### Voice channel interface

```text
┌──────────────────────────────┐
│ ⌄ VOICE CHANNELS             │
│                              │
│ ▌🔊 General            3/10  │
│     ● Alice          )))     │
│     ● Bob             [M]    │
│     ● Official  APP   )))    │
│                              │
│  🔊 Meeting Room       0/10  │
│  🔊 Gaming             2/10  │
│     ● Charlie                │
│     ● Daniel                 │
├──────────────────────────────┤
│ ▂▄▆ Voice Connected    42ms  │
│ General / My Organization    │
│                              │
│ [Mute] [Deafen] [Disconnect] │
│                              │
│      [ Hold to Talk ]        │
│      ▂▃▅▆▇▆▃▂                │
└──────────────────────────────┘
```

### Voice capabilities

- Join and leave server voice channels.
- Listen to multiple participants simultaneously.
- Speak through a local microphone.
- Push-to-talk and optional open-microphone mode.
- Self-mute and self-deafen.
- Live speaking indicators.
- Microphone input level meter.
- Input and output device selection.
- Microphone and playback volume adjustment.
- Individual participant playback volume.
- Connection latency indicator.
- Automatic voice reconnection.
- Continue voice communication while browsing other conversations.
- Join Stage channels as a listener and speak when authorized.

Only one active voice connection will be allowed at a time to prevent microphone audio reaching multiple servers.

### Push-to-talk behavior

- Hold `F8` to transmit audio while the TUI is focused.
- Alternatively, hold the on-screen Talk button.
- Release the key or button to stop transmitting.
- Stop transmission immediately when focus is lost, the connection drops, the microphone is muted or a device fails.
- Detect terminal keyboard-release support and disable keyboard push-to-talk when reliable release events are unavailable.
- Disable hold-to-talk controls where the terminal cannot reliably report the required input events.

The microphone will start muted, with push-to-talk as the default transmission mode.

### Voice settings

```text
┌────────────────── Voice & Audio Settings ──────────────────┐
│                                                            │
│ INPUT DEVICE                                               │
│ [ Default Microphone                               ▼ ]     │
│                                                            │
│ INPUT VOLUME                                               │
│ ████████████████████░░░░░░░░░░                 70%         │
│                                                            │
│ OUTPUT DEVICE                                              │
│ [ Default Headphones                               ▼ ]     │
│                                                            │
│ OUTPUT VOLUME                                              │
│ █████████████████████████░░░░░                 85%         │
│                                                            │
│ INPUT MODE                                                 │
│ (●) Push to Talk        ( ) Open Microphone                │
│                                                            │
│ SHORTCUT                                                   │
│ [ F8 ]                                                     │
│                                                            │
│ [ Test Microphone ]                      [ Save ] [ Back ] │
└────────────────────────────────────────────────────────────┘
```

### Voice implementation

Use [Songbird 0.6.1](https://github.com/serenity-rs/songbird/releases) with Serenity, voice reception enabled, and Discord's required DAVE voice encryption support. Use [CPAL](https://docs.rs/cpal/latest/cpal/) for local microphone capture and audio playback.

```text
                       OUTGOING AUDIO

Microphone → CPAL → Resampling → Mute/PTT Control
                                      │
                                      ▼
                              Songbird / Opus
                                      │
                                      ▼
                              Discord Voice


                       INCOMING AUDIO

Discord Voice → Songbird → Per-user Audio Streams
                                      │
                                      ▼
                         Volume Control and Mixing
                                      │
                                      ▼
                            CPAL → Headphones
```

Use 48 kHz internal audio processing, bounded audio buffers and separate audio callbacks to prevent UI rendering from interrupting playback.

Incoming and outgoing voice audio will remain in memory. No recording or audio storage will be implemented.

If audio hardware is unavailable, text chat and moderation will remain fully usable.

## 5. Moderation system

### Context menu

Right-click a member or message, or press `m`.

```text
┌──────────────────────────┐
│ ● Alice                  │
│ @alice                   │
├──────────────────────────┤
│   View Profile           │
│   Message                │
│   Copy User ID           │
├──────────────────────────┤
│   Timeout Member         │
│   Remove Timeout         │
│   Kick Member            │
│   Ban Member             │
└──────────────────────────┘
```

### Yes/No confirmation

Every destructive moderation action will display a simple confirmation box.

```text
┌──────────────────────────────────────────┐
│              Ban Member                  │
│                                          │
│ Are you sure you want to ban Alice       │
│ from My Organization?                    │
│                                          │
│          [ Yes ]       [ No ]            │
└──────────────────────────────────────────┘
```

```text
┌──────────────────────────────────────────┐
│            Delete Message                │
│                                          │
│ Delete this message from Bob?            │
│                                          │
│ "This is the selected message..."        │
│                                          │
│          [ Yes ]       [ No ]            │
└──────────────────────────────────────────┘
```

- Default selection is **No**.
- `Y` confirms.
- `N` or `Esc` cancels.
- Arrow keys change selection.
- `Enter` activates the selected button.
- Mouse clicks activate buttons.
- No mandatory reason or typed username.

### Supported actions

| Action | Permission |
|---|---|
| Delete own message | Message ownership |
| Delete another user's message | Manage Messages |
| Timeout member | Moderate Members |
| Remove timeout | Moderate Members |
| Kick member | Kick Members |
| Ban member | Ban Members |
| Server mute | Mute Members |
| Server deafen | Deafen Members |
| Move voice participant | Move Members |
| Disconnect voice participant | Move Members |

Timeout presets will include 1 minute, 5 minutes, 10 minutes, 1 hour, 1 day and 1 week.

Validate bot permissions, applicable role hierarchy and target eligibility before executing actions. Preserve message history when banning by default.

## 6. Keyboard and mouse controls

### General navigation

| Shortcut | Action |
|---|---|
| `Tab` / `Shift+Tab` | Switch panel focus |
| `↑` `↓` / `j` `k` | Navigate |
| `Enter` | Select or open |
| `Esc` | Return or close dialog |
| `Ctrl+K` | Quick switcher |
| `Ctrl+B` | Toggle channel sidebar |
| `Ctrl+U` | Toggle member sidebar |
| `Ctrl+F` | Search |
| `F1` | Help |
| `F2` | Settings |
| `Ctrl+C` | Quit safely |

### Messaging

| Shortcut | Action |
|---|---|
| `i` | Focus composer |
| `Enter` | Send |
| `Ctrl+J` | Insert newline |
| `r` | Reply |
| `e` | Edit own message |
| `Delete` | Delete confirmation |
| `m` | Moderation menu |
| `PageUp` / `PageDown` | Scroll history |
| `End` | Jump to latest message |

### Voice

| Shortcut | Action |
|---|---|
| `Enter` on voice channel | Join voice |
| `F5` | Mute microphone |
| `F6` | Deafen |
| `F7` | Disconnect voice |
| `F8` held | Push-to-talk |
| `F9` | Voice settings |

### Mouse

- Left-click to select channels, servers, users and controls.
- Right-click to open context menus.
- Scroll independently within each panel.
- Click category headings to expand or collapse.
- Hold the Talk button to transmit.
- Click volume sliders to adjust levels.

## 7. Technical stack

| Technology | Responsibility |
|---|---|
| Rust 2024 edition | Application language |
| Ratatui 0.30 | Terminal UI |
| Crossterm 0.29 | Terminal events and input |
| Tokio | Asynchronous runtime |
| Serenity 0.12 | Discord Gateway and REST API |
| Songbird 0.6.1 | Discord voice transport and audio processing |
| CPAL | Microphone and speaker access |
| Rubato | Audio resampling |
| Ringbuf | Bounded audio buffers |
| Clap | CLI arguments |
| Serde + TOML | Configuration |
| Serde JSON | Local DM ID index |
| Tracing | Diagnostic logging |
| Nucleo-matcher | Fuzzy search |
| Unicode-width | Terminal text measurement |
| Thiserror + Anyhow | Error handling |

Commit the Cargo lockfile to ensure reproducible builds.

### Architecture

```text
┌──────────────────────────────────────────────────────────────┐
│                         Ratatui UI                           │
│  Servers │ Channels │ Chat │ Members │ Voice │ Dialogs       │
└─────────────────────────────┬────────────────────────────────┘
                              │
                    Application State
                              │
                        Event Loop
                              │
        ┌─────────────────────┼─────────────────────┐
        │                     │                     │
        ▼                     ▼                     ▼
  Input Handler        Discord Service        Voice Service
        │                     │                     │
    Crossterm          Serenity Gateway          Songbird
                       Discord REST                CPAL
                              │                     │
                              ▼                     ▼
                         Discord API          Local Hardware
```

Use a single application state owner with asynchronous event and command channels.

- `AppState` — Navigation, conversations, members, drafts and overlays.
- `AppEvent` — Terminal, network, device and timer events.
- `Action` — User intentions and interface commands.
- `DiscordService` — Authentication, messaging, member synchronization and moderation.
- `VoiceService` — Connections, microphone, playback and voice controls.
- `StorageService` — Preferences and remembered DM IDs.

Network and voice processing will operate independently of UI rendering.

### Proposed project structure

```text
discord-tui/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── src/
│   ├── main.rs
│   ├── app/
│   │   ├── state.rs
│   │   ├── event.rs
│   │   └── action.rs
│   ├── ui/
│   │   ├── layout.rs
│   │   ├── theme.rs
│   │   ├── servers.rs
│   │   ├── channels.rs
│   │   ├── chat.rs
│   │   ├── members.rs
│   │   ├── composer.rs
│   │   ├── voice.rs
│   │   ├── settings.rs
│   │   └── dialogs/
│   ├── discord/
│   │   ├── client.rs
│   │   ├── gateway.rs
│   │   ├── messages.rs
│   │   ├── members.rs
│   │   ├── permissions.rs
│   │   └── moderation.rs
│   ├── voice/
│   │   ├── connection.rs
│   │   ├── capture.rs
│   │   ├── playback.rs
│   │   ├── mixer.rs
│   │   └── devices.rs
│   ├── input/
│   ├── models/
│   ├── storage/
│   ├── config/
│   └── mock/
└── tests/
```

## 8. Configuration and CLI

### Launch commands

```bash
discord-tui
discord-tui --demo
discord-tui --guild <GUILD_ID>
discord-tui --guild <GUILD_ID> --channel <CHANNEL_ID>
discord-tui --config <PATH>
discord-tui --no-voice
discord-tui --list-audio-devices
discord-tui --help
```

### Configuration example

```toml
[ui]
theme = "discord-dark"
mouse = true
show_members = true
show_channel_sidebar = true
time_format = "24h"

[chat]
history_page_size = 50
group_messages = true
show_timestamps = true
allow_mass_mentions = false

[voice]
enabled = true
input_device = "default"
output_device = "default"
input_volume = 0.7
output_volume = 0.85
input_mode = "push_to_talk"
push_to_talk_key = "F8"
start_muted = true
auto_reconnect = true

[storage]
remember_dm_ids = true
```

### Local data

```text
~/.config/discord-tui/
└── config.toml

~/.local/share/discord-tui/
└── accounts/
    └── <bot_id>/
        └── dm-index.json
```

Use equivalent platform-specific directories on Windows and macOS.

Never persist bot tokens, message contents, voice audio or microphone recordings.

## 9. Discord API requirements

### Gateway intents

| Intent | Purpose |
|---|---|
| `GUILDS` | Servers, channels, roles and threads |
| `GUILD_MESSAGES` | Server messages |
| `DIRECT_MESSAGES` | Direct messages |
| `MESSAGE_CONTENT` | Message content |
| `GUILD_MEMBERS` | Complete member lists |
| `GUILD_PRESENCES` | Live presence |
| `GUILD_VOICE_STATES` | Voice connections and participants |
| `GUILD_MESSAGE_REACTIONS` | Server reactions |
| `DIRECT_MESSAGE_REACTIONS` | DM reactions |
| `GUILD_MESSAGE_TYPING` | Server typing indicators |
| `DIRECT_MESSAGE_TYPING` | DM typing indicators |

Message Content, Server Members and Presence must be enabled as [privileged intents](https://docs.discord.com/developers/events/gateway#privileged-intents) in the Discord Developer Portal, with approval where required.

### Bot permissions

- View Channels
- Read Message History
- Send Messages
- Send Messages in Threads
- Add Reactions
- Manage Messages
- Moderate Members
- Kick Members
- Ban Members
- Connect
- Speak
- Mute Members
- Deafen Members
- Move Members

Request permissions according to enabled functionality. The application will remain usable with limited bot permissions and disable unavailable actions.

## 10. Implementation roadmap

| Phase | Deliverable |
|---|---|
| **1. Foundation** | Rust toolchain, project initialization, dependencies, event loop and terminal cleanup |
| **2. Desktop GUI** | Complete Discord-inspired layout, colors, panels and responsive rendering |
| **3. Interaction** | Keyboard, mouse, context menus, dialogs and offline demo |
| **4. Discord connection** | Authentication, Gateway events, server discovery and permissions |
| **5. Conversations** | Messaging, DMs, threads, forums, history, reactions and drafts |
| **6. Members** | Full roster, presence updates, profiles and role grouping |
| **7. Moderation** | Permission checks, moderation actions and Yes/No confirmations |
| **8. Voice foundation** | Songbird integration, encrypted connections and voice state synchronization |
| **9. Audio engine** | CPAL capture, playback, mixing, device selection and push-to-talk |
| **10. Voice interface** | Voice panel, speaking indicators, volume controls and audio settings |
| **11. Release preparation** | Testing, performance optimization, documentation and cross-platform builds |

An interactive `--demo` mode will be available after Phase 3, allowing the complete interface to be explored without Discord credentials.

## 11. Testing and acceptance criteria

### Automated tests

- Terminal rendering snapshots across multiple screen sizes.
- Navigation, keyboard shortcuts and mouse hit detection.
- Message history pagination and event deduplication.
- DM ID persistence and account separation.
- Permission checks and role hierarchy.
- Yes/No confirmation cancellation and submission.
- Audio mixing, resampling and buffer handling with synthetic audio.
- Push-to-talk release, focus-loss and mute behavior.
- Network reconnection and device failure simulation.
- Rust formatting, Clippy and CI builds.

### Final acceptance checklist

- [ ] Launch without credentials in demo mode.
- [ ] Log in as the organization's official bot.
- [ ] Browse all accessible servers and conversations.
- [ ] Send and receive real-time messages.
- [ ] Remember DM conversations across launches.
- [ ] Display the complete member list with live presence.
- [ ] Moderate members through Yes/No confirmation boxes.
- [ ] Join and leave voice channels.
- [ ] Hear multiple participants simultaneously.
- [ ] Speak through a local microphone.
- [ ] Use keyboard and mouse push-to-talk.
- [ ] Mute, deafen and adjust volume.
- [ ] Continue talking while switching conversations.
- [ ] Recover from network and audio device interruptions.
- [ ] Restore terminal settings when exiting.

Live voice validation will require a local computer with audio hardware and a second Discord participant. At planning time, the development workspace had no audio device or installed Rust toolchain.

### Future enhancements

- Inline terminal image rendering.
- File uploads.
- Custom themes and configurable shortcuts.
- Multiple official bot profiles.
- Server and role management.
- Video and screen-sharing support, subject to Discord API capabilities.
