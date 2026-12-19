# Working on discord-tui

Build a local Rust terminal client for an organization's official Discord bot.
The first release includes messaging, members, moderation and two-way voice.

## Start here

1. Read [HANDOFF.md](HANDOFF.md) for the last verified state and next milestone.
   Check the working tree with `git status --short` before editing.
2. Use [PLAN.md](PLAN.md) as the product specification. Sections 2–6 define
   behavior, section 10 orders the work and section 11 defines acceptance.
   Keep future enhancements outside the current release unless requested.
3. Consult [CODEBASE.md](CODEBASE.md) for ownership and data flow,
   [TECHSTACK.md](TECHSTACK.md) for dependency and runtime choices, and
   [CODING_CONVENTION.md](CODING_CONVENTION.md) for implementation and tests.

## Constraints to preserve

- Authenticate only as an official bot via `DISCORD_BOT_TOKEN` or masked
  input. Keep credentials, message bodies, drafts and audio out of files,
  logs and test fixtures derived from live sessions.
- Scope remembered DM channel and recipient IDs to the authenticated bot.
  Respect the forget command and the preference to disable persistence.
- Check effective permissions, role hierarchy and target eligibility. Require
  explicit Yes for destructive moderation. Default to No and preserve message
  history on bans by default.
- Keep one owner of `AppState`. Use asynchronous channels for services.
  Keep rendering independent of network requests and audio callbacks.
- Allow one voice connection. Start muted with push-to-talk. Stop transmission
  on release, focus loss, mute, disconnect or device failure. Disable controls
  that cannot reliably detect the required events.
- Keep text and moderation usable without audio. Restore terminal settings
  on exit, including failure paths.

## Before handing off

Run checks appropriate to the change. For documentation, verify relative links
and compare claims with the plan and working tree. Once Cargo is initialized,
use the [Rust checks](CODING_CONVENTION.md#rust-checks) and relevant behavioral
tests. Use synthetic data for offline work. Identify any live checks still needed.

Keep changes scoped to the task. Update the affected guides when architecture,
dependencies or practices change. Record milestone progress, verification and
remaining work in [HANDOFF.md](HANDOFF.md). Distinguish implemented features
from planned ones.
