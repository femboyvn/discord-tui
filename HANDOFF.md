# Project handoff

**2026-12-19 · Planning complete · Next up is phase 1, Foundation**

The repository contains [README.md](README.md), [PLAN.md](PLAN.md) and
the five project guides, including this handoff. The Rust application has
not been initialized. There is no manifest, lockfile, source tree, test
suite or CI workflow. No launch mode is available yet.

## Start the next session

1. Review [AGENTS.md](AGENTS.md) and check `git status --short`. At this
   handoff, `PLAN.md` and `.agents/` were already untracked before the
   guides were created. Preserve them. Include the plan when sharing the
   guides so their source links resolve.
2. Set up a Rust toolchain supporting edition 2024 with rustfmt and Clippy.
   Check `rustc --version` and `cargo --version`.
3. If the root still has no manifest, initialize the binary in place with
   `cargo init --bin --edition 2024 --name discord-tui .`. Add foundation
   dependencies from [TECHSTACK.md](TECHSTACK.md), generate and commit
   `Cargo.lock` with the manifest.
4. Build the application loop described in [CODEBASE.md](CODEBASE.md).
   Start with a minimal terminal frame, input handling, safe quit and
   restoration on errors. This work needs no Discord credentials.
5. Run the [Rust checks](CODING_CONVENTION.md#rust-checks). Verify in a
   terminal that Ctrl+C and a simulated startup error both restore normal
   input, cursor visibility and the original screen.

## Milestones

All phases are pending. Use sections 10–11 of [PLAN.md](PLAN.md) for the
full roadmap and release acceptance checklist.

| Phase | Expected outcome |
| --- | --- |
| 1 | Rust foundation, event loop and terminal cleanup |
| 2–3 | Responsive desktop layout, keyboard and mouse interaction, dialogs and credential-free `--demo` |
| 4–5 | Bot authentication, Gateway, permissions, messaging, threads, forums and remembered DMs |
| 6–7 | Full member roster, presence, profiles and confirmed moderation |
| 8–10 | Encrypted voice, local audio, push-to-talk, voice controls and settings |
| 11 | Acceptance tests, performance review, documentation and cross-platform builds |

## Verification and limitations

- During the documentation pass, `rustc`, `cargo` and `rustup` were absent
  from PATH. No Rust build or tests were run.
- The workspace had no `/dev/snd`. Synthetic audio tests can cover the engine
  once implemented. Reserve live voice checks for a local machine with audio
  devices and a second Discord participant.
- Live bot behavior, privileged intents, permissions and voice support remain
  unverified. Keep credentials out of this handoff.

When updating this file, replace stale status, record the checks run and
their results, and identify the next unfinished step.
