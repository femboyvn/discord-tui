# Codebase map

[PLAN.md](PLAN.md) is the product specification. The application is a
binary and a library in one Rust package. [HANDOFF.md](HANDOFF.md) records
verification and remaining live work.

## Ownership

| Path | Responsibility |
| --- | --- |
| [main.rs](src/main.rs) | CLI, Tokio runtime, terminal loop, effect routing and shutdown |
| [terminal.rs](src/terminal.rs) | Terminal guard, capability detection, masked login and failure handling |
| [app/state.rs](src/app/state.rs) | One `AppState` with navigation, timelines, dialogs, members, capabilities and call state |
| [app/action.rs](src/app/action.rs) | User intent, typed moderation targets and duration presets |
| [app/event.rs](src/app/event.rs) | Service observations, Discord commands and outgoing effects |
| [app/navigation.rs](src/app/navigation.rs) | Action dispatch, focus, channel selection and pagination |
| [app/update.rs](src/app/update.rs) | Ordered service events, roster batching, message changes and connection status |
| [app/](src/app/) | Guild reconciliation, DM discovery, composer editing, dialogs, preferences and voice rules |
| [input/](src/input/) | Keyboard, focus, paste, mouse and resize events translated into shared actions |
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
   A full server snapshot initializes visible channels and threads. Role
   and channel changes recompute access. Thread lists use visible parents
   and private thread membership. Member chunks and presence changes
   rebuild each affected roster at most once per batch. After an outage,
   every interrupted shard must report Ready or Resume before the client
   reports a restored connection.
2. `app/navigation.rs` keeps the selected server and sidebar row by ID as
   lists reorder. Opening a room requests up to 50 recent messages by
   default. `discord/client.rs` limits concurrent requests.
   `discord/requests.rs` checks the current channel before fetching
   history, sending, editing or reacting. The app matches send and history
   results to pending request IDs, even if the room has been reopened.
3. `Timeline` merges by message ID. A refresh tracks messages eligible for
   replacement so live edits take precedence. Older pages use Discord's
   cursor, including after a gap. Unopened conversations keep one page of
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
the operation. No cancellation path submits a moderation command.

## Voice and audio

`app/voice.rs` owns the visible call. Its channel stays independent of
the current text conversation. `voice/service.rs` connects the Serenity
client to one Songbird manager. Watch channels carry the latest target
and settings. `voice/connection.rs` tears down an old call before joining
another and ignores obsolete controls using a session number.

`voice/devices.rs` owns CPAL streams on a separate thread. The capture and
playback callbacks communicate through bounded audio buffers. The atomic
gate invalidates an old transmission on release or failure. Its generation
is checked both on capture and when Songbird reads from the microphone.
Voice samples never travel through `AppEvent` or persistence. See the
[voice pipeline](TECHSTACK.md#voice-pipeline) and
[test conventions](CODING_CONVENTION.md#test-design).
