# Codebase map

[PLAN.md](PLAN.md) section 7 proposes the following architecture. This is a
target layout. See [HANDOFF.md](HANDOFF.md) for what exists today.

## Ownership

| Planned path | Responsibility |
| --- | --- |
| `src/main.rs` | Parse startup options, initialize the terminal and runtime, coordinate shutdown and cleanup |
| `src/app/state.rs` | Own navigation, conversations, members, drafts, overlays and visible service status in `AppState` |
| `src/app/event.rs` | Represent terminal, network, device and timer updates as `AppEvent` |
| `src/app/action.rs` | Represent user intent and interface commands as `Action` |
| `src/input/` | Translate keyboard, focus and mouse events using the active context |
| `src/ui/` | Render panels, dialogs and status from state and compute their screen regions |
| `src/models/` | Define shared conversation, message, member and voice data |
| `src/discord/` | Run `DiscordService` for authentication, Gateway events, REST requests and permissions |
| `src/voice/` | Run `VoiceService` for the active call and local audio pipeline |
| `src/config/` | Load and validate preferences and CLI overrides |
| `src/storage/` | Implement `StorageService` for preferences and per-bot DM IDs |
| `src/mock/` | Supply offline demo data and simulated events |
| `tests/` | Exercise behavior across modules with synthetic inputs |

## Event flow

The application loop alone mutates `AppState`. It interprets events, applies
actions, issues asynchronous service commands and renders the resulting state.
Services return events to the loop. Audio samples stay in the voice pipeline.

```text
Crossterm → input → AppEvent → application loop → AppState → Ratatui
                                  ↑       │
                           events │       │ commands
                                  │       ↓
                         Discord / Voice / Storage
```

### Opening a conversation

1. A click or keyboard selection produces the same action. Keep the previous
   conversation's draft in memory and change the active conversation ID.
2. Request the first 50 messages by default. Merge older pages and live
   events by conversation and message ID. A late response for another
   conversation must leave the current selection intact.
3. For DMs, discover channels through incoming events or a known recipient.
   Load remembered IDs for the current bot and fetch history on open.
   The plan assumes no complete historical inbox at startup. Group DMs
   are outside scope.

### Moderating a member

Open the context menu from the member or message. Bind the confirmation to
the intended target and guild. On Yes, validate permissions and hierarchy
before dispatch. Return success or failure through the event loop.
Cancellation sends no moderation command.

### Switching channels during a call

Keep the voice connection separate from the selected text conversation.
Changing the chat view leaves the call active. Device or connection failures
stop transmission immediately and report status to the UI.

## Where to make changes

- **Layout and appearance** — `ui/layout.rs` and `ui/theme.rs` own sizing and
  colors. Panel files cover servers, channels, chat, members, composer, voice
  and settings. Shared overlays live in `ui/dialogs/`.
- **Discord behavior** — `discord/client.rs` and `gateway.rs` handle connection
  and events. Split operations across `messages.rs`, `members.rs`,
  `permissions.rs` and `moderation.rs` under the same directory.
- **Audio** — `voice/connection.rs` manages the call. Keep hardware selection
  in `devices.rs`, input in `capture.rs`, participant mixing in `mixer.rs`
  and output in `playback.rs` under `voice/`.

See [TECHSTACK.md](TECHSTACK.md) for runtime boundaries and
[CODING_CONVENTION.md](CODING_CONVENTION.md) for tests.
