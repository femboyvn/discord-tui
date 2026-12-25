# Codebase map

[PLAN.md](PLAN.md) is the product specification. The application is a
binary and a library in one Rust package. [HANDOFF.md](HANDOFF.md) records
verification and remaining live work.

## Ownership

| Path | Responsibility |
| --- | --- |
| [main.rs](src/main.rs) | CLI, Tokio runtime, terminal loop, effect routing and shutdown |
| [terminal.rs](src/terminal.rs) | Terminal guard, input modes, masked login and failure handling |
| [app/state.rs](src/app/state.rs) | One `AppState` with navigation, timelines, dialogs, members, capabilities and call state |
| [app/action.rs](src/app/action.rs) | User intent, typed moderation targets and duration presets |
| [app/event.rs](src/app/event.rs) | Service observations, Discord commands and outgoing effects |
| [app/navigation.rs](src/app/navigation.rs) | Action dispatch, focus, channel selection and pagination |
| [app/update.rs](src/app/update.rs) | Ordered service events, roster batching, message changes and connection status |
| [app/](src/app/) | Guild reconciliation, DM discovery, composer editing, dialogs, preferences and voice rules |
| [input/](src/input/) | Keyboard and mouse release detection, focus, paste and resize events translated into shared actions |
| [ui/](src/ui/) | Ratatui drawing, layout, theme, panels, Markdown, composer, dialogs and mouse regions |
| [models/](src/models/) | Typed IDs, guild roster, room permissions, messages and in-memory timelines |
| [discord/](src/discord/) | Serenity Gateway, cache conversion, REST, permission checks and moderation |
| [voice/](src/voice/) | Songbird connections, local devices, transmit gate, resampling, mixing and playback |
| [config/](src/config/) | Clap options, strict preference schema, defaults and validation |
| [storage/](src/storage/) | Ordered writes of preferences and bot-scoped DM IDs |
| [mock/](src/mock/) | Synthetic servers, messages, moderation, calls and device levels for `--demo` |
| [tests/](tests/) | Cross-module behavior, snapshots and terminal integration |

## Event flow

`main::run` owns state. Services never borrow it. The main loop processes
effects from the previous update, draws when needed, then selects between
terminal input, a batch of service events and a timer. The timer expires
typing indicators and checks terminal size even without a resize event.

```text
Crossterm → input::handle → Action → AppState → ui::draw → View
                ↑                      ↑  │                 │
                └────── hit regions ───┼──┼─────────────────┘
                              AppEvent │  │ Effect
                                       │  ↓
                             Discord / Voice / Storage
```

The `View` contains the regions that were actually painted. Hit testing
starts with the last painted control. A modal replaces the hit map.
Stop events take precedence over composer and dialog shortcuts. When the
terminal cannot show the interface, the loop cancels confirmations, closes
the transmit gate and retains unsent drafts.

## Conversations

1. `discord/gateway.rs` converts Serenity events via `discord/convert.rs`.
   It reads the current server cache when the event queue has space.
   If the bot is missing, a member chunk must establish access before
   the first full snapshot. Server updates refresh the cached owner and
   name. Role and channel changes recompute access. Member and presence
   events rebuild each affected roster at most once per batch.
   The client checks runner state as well as Gateway callbacks. Every
   interrupted shard must report Ready or Resume before recovery.
2. `app/navigation.rs` keeps the selected server and sidebar row by ID as
   lists reorder. Opening a room requests up to 50 recent messages by
   default. `discord/client.rs` limits concurrent requests.
   `discord/requests.rs` checks the current channel before fetching
   history, sending, editing or reacting. Send, history and archive
   results must match a pending request ID. Private thread membership
   changes invalidate archive requests for the server. On a fresh login,
   private archives must be requested again.
3. [Timeline](src/models/timeline.rs) merges by message ID. Each page
   reconciles only its own range and replays live edits and reactions
   that arrived during loading. Older pages use Discord's cursor,
   including after a gap. Unopened conversations keep one page of
   bodies and a separate unread count. A temporary outage preserves unsent
   text and clears inaccessible history. Permanent removal discards the room.
4. `app/dms.rs` accepts remembered ID pairs only for the current bot. The
   REST worker verifies the private channel and recipient before opening
   history. A late lookup cannot undo Forget. `StorageService` serializes
   writes on a blocking worker and replaces files atomically.

## Moderation

The menu binds a target to its user, server and applicable channel or
message ID. `discord/permissions.rs` checks effective permissions, role
rank and target eligibility. `app/dialogs.rs` defaults to No and consumes
the dialog on submission. After Yes, the REST worker obtains current
target data and repeats the checks in `discord/moderation.rs` before issuing
the operation. For live edits and deletes the app verifies message identity
and author. The service also fetches the original message when the bot
has Read Message History. No cancellation path submits a moderation command.

## Voice and audio

`app/voice.rs` owns the visible call. Its channel stays independent of
the current text conversation. `voice/service.rs` connects the Serenity
client to one Songbird manager. Watch channels carry the latest target
and settings. `voice/connection.rs` revokes the old gate and waits for
the bot's departure from the previous server before joining another
channel. Failed departures cancel a pending switch. Session numbers
keep delayed controls from affecting a new call.

`voice/devices.rs` owns CPAL streams on a separate thread. F9 Save
retries a missing input while the current output continues to play.
The callbacks communicate through bounded audio buffers. The atomic
gate invalidates an old transmission on release or failure. Its generation
is checked both on capture and when Songbird reads from the microphone.
Voice samples never travel through `AppEvent` or persistence. See the
[voice pipeline](TECHSTACK.md#voice-pipeline) and
[test conventions](CODING_CONVENTION.md#test-design).
