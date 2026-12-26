# discord-tui

Operate an organization's **official Discord bot** from a local terminal.
Browse servers, threads, posts and direct messages, search loaded history,
check the roster, moderate members and join one two-way voice call.

## Try it offline

Use a recent stable Rust toolchain with edition 2024 support. The quickest
way to explore the interface needs no bot token, Discord session, audio
hardware or native audio libraries.

```sh
cargo run --locked --no-default-features -- --demo
```

In the demo, press `i`, type a message and press Enter. Press Esc, then
Ctrl+K, type `Lounge` and press Enter to open voice-channel text chat. Shift+Tab and
Enter join the simulated call. Press F9 to explore audio settings, F7 to
leave and Ctrl+C to quit. All demo actions stay local and disappear on exit.

Use a terminal at least **60 columns by 14 rows**. Below 90 columns,
Ctrl+B and Ctrl+U open navigation and member overlays. At 120 columns the
four panels have room to expand. See the [desktop](tests/snapshots/desktop-120x34.txt)
and [compact](tests/snapshots/chat-60x18.txt) text snapshots.

## Download a release

From [GitHub Releases](https://github.com/femboyvn/discord-tui/releases),
download `SHA256SUMS` and the archive for your CPU and operating system.
Compare the archive's SHA-256 digest with its entry in `SHA256SUMS` before
extracting it. Each archive contains the voice-enabled executable.

| Platform | Archive suffix | Check the digest |
| --- | --- | --- |
| Linux | `-unknown-linux-gnu.tar.gz` | `sha256sum <archive>` |
| macOS | `-apple-darwin.tar.gz` | `shasum -a 256 <archive>` |
| Windows | `-pc-windows-msvc.zip` | `Get-FileHash <archive> -Algorithm SHA256` in PowerShell |

Linux needs the ALSA and Opus runtime libraries. After extraction, run
`./discord-tui --demo` or `.\discord-tui.exe --demo` in PowerShell.

## Build with voice

The default build enables Songbird, Opus and CPAL. Install a C/C++ compiler
and CMake for native dependencies. On Debian or Ubuntu, install the audio
development packages too.

```sh
sudo apt-get install build-essential cmake pkg-config libasound2-dev libopus-dev
cargo run --locked -- --demo
cargo build --locked --release
```

Use Xcode Command Line Tools on macOS or the Visual Studio C++ build tools
and Rust MSVC toolchain on Windows. The executable is
`target/release/discord-tui` (`discord-tui.exe` on Windows). The remaining
examples assume it is on your PATH.

To build a text-only executable, use
`cargo build --locked --release --no-default-features`. To skip audio at
runtime in the default build, pass `--no-voice`.

## Connect your bot

1. In the [Discord Developer Portal](https://discord.com/developers/applications),
   open your organization's application. On the Bot page enable **Server
   Members**, **Presence** and **Message Content**. Obtain approval if Discord
   requires it for your app. See [privileged intents](https://docs.discord.com/developers/events/gateway#privileged-intents).
2. Install the bot in the intended server with the permissions you need.
   The [permission table](TECHSTACK.md#discord-integration) groups them by
   capability. Check channel overrides and the bot's role position before
   attempting moderation.
3. Run `discord-tui` and paste the bot token into the masked prompt. You
   can also inject `DISCORD_BOT_TOKEN` through a trusted environment.
   Keep the token out of shell arguments, config files, logs and Git.
   Only [bot accounts](https://docs.discord.com/developers/topics/oauth2#bot-users)
   are supported.

The **LIVE** indicator means commands use the bot's identity. Use `--demo`
to rehearse without sending anything to Discord.

| Command | Purpose |
| --- | --- |
| `discord-tui --guild GUILD_ID` | Start in a particular server |
| `discord-tui --guild GUILD_ID --channel CHANNEL_ID` | Open a conversation in that server |
| `discord-tui --config PATH` | Read preferences from an existing TOML file and save changes there |
| `discord-tui --no-voice` | Keep messaging and moderation available without audio |
| `discord-tui --list-audio-devices` | List input and output names without signing in |
| `discord-tui --help` | Show all options |

## Keyboard and mouse

| Task | Controls |
| --- | --- |
| Navigate | Tab or Shift+Tab cycles panels. ↑/↓ or `k`/`j` moves, Enter selects, Esc closes. Click a category to collapse it. Scroll over a panel to move within it. |
| Switch and search | Ctrl+K switches conversations. Ctrl+F finds messages in loaded history or posts in the current forum or media channel. |
| Compose | `i` enters the composer. Enter sends, Ctrl+J adds a line, Esc returns to chat. Unsent drafts stay with each conversation. |
| Read | PageUp and PageDown scroll. Moving near the oldest loaded message fetches older history. End jumps to the latest. |
| Act on a message | `r` replies, `e` edits your bot's message, `+` opens reactions and Delete asks for confirmation. Click an existing reaction to toggle it. |
| Browse posts | Enter opens the selected post. `a` or right-click on the parent channel requests permitted archives. |
| Direct messages | Select Home or press `d` to find a user by name or ID. Press `f` in a DM to forget it locally. |
| Inspect a member | Click the member for a profile. Right-click a member or message, or press `m`, for its menu. Copy User ID requests clipboard access via OSC 52 where supported. |
| Customize | F1 or `?` opens help. F2 changes display preferences. F9 opens voice settings. |
| Quit | Ctrl+C restores the previous terminal screen and input mode. |

Destructive actions open a **Yes / No** dialog with **No** selected. Check
the identity and IDs, then press Y, click Yes, or move the selection and
press Enter. N or Esc cancels. The client rechecks access before submission.
A ban preserves message history.

## Voice

1. Select a voice or Stage channel and press Enter, or left-click it.
   Right-click opens its text chat. Switching conversations leaves the
   current call running. Check the active server and room in the call
   panel or [compact header](tests/snapshots/voice-60x14.txt). Joining
   another call waits for Discord to confirm departure from the first.
   If the switch fails, check your connection and retry.
2. Calls start **muted in push-to-talk mode**. Switch focus away from the
   terminal and back once to prove that it reports focus changes. A left
   click and release enables the mouse hold control. **Tap F8 once** to
   demonstrate key release. The first press never starts transmission.
   Keyboard talk stays disabled if the terminal sends no F8 release.
3. Press F5 to unmute, then hold F8 or the on-screen Talk button. Release
   to stop. F6 deafens and mutes. F7 disconnects. A Stage starts in
   listen-only mode until Discord grants the bot speaker access.
4. F9 selects devices, adjusts gains, tests the microphone locally and
   controls reconnection. Use ↑/↓ to navigate and ←/→ to change a value,
   or click the sliders. To use an open microphone, explicitly select it
   during a call, save, then unmute. This choice lasts for that call.
   Right-click a participant to change their local playback volume.

Focus loss, an undersized terminal, connection loss or audio errors stop
transmission. After recovery, unmute again. `GW` is Discord Gateway latency,
which can differ from audio latency. If input is unavailable the bot can
listen with a working output device. After reconnecting a microphone,
press F9 and choose Save to retry the same input while listening. Use
F5 to unmute after it returns. If output is unavailable, text and moderation
still work.

## Preferences and privacy

Start with [examples/config.toml](examples/config.toml). F2 changes the
current display immediately. Save preferences to keep them across launches.
F9 Save also writes current preferences. Demo mode never writes settings.
Mass mentions are disabled by default. The initial history page is 50 messages.

Discord bots discover one-to-one DMs through incoming events and known
recipients. Home can restore previously remembered IDs and verifies them
before opening a conversation. The local index contains only channel and
recipient IDs under the authenticated bot's account. Forgetting a DM removes
its local entry. A subsequent incoming message can rediscover it.
Set `storage.remember_dm_ids = false` in TOML to skip loading and updating
the index. Disabling it leaves an existing index untouched.

The application keeps tokens, messages, drafts and audio in memory only.
See [local data paths](TECHSTACK.md#local-data) for all platforms.
Group DMs, uploads and video are outside this release.

## Development and verification

See the [codebase map](CODEBASE.md), [Rust checks](CODING_CONVENTION.md#rust-checks),
[CI workflow](.github/workflows/ci.yml) and [release handoff](HANDOFF.md).
The [product plan](PLAN.md) defines the live acceptance checks. Synthetic
tests cannot establish live server access or two-way audio quality.

## Publish a release

Run **Rust checks and releases** manually in GitHub Actions to test the
build and download all three archives without publishing. Branch pushes
and pull requests also run the checks but do not publish.

To publish, commit the intended version in [Cargo.toml](Cargo.toml) and
the corresponding [Cargo.lock](Cargo.lock) update. After acceptance checks,
tag the tested commit and push that tag. For version `0.1.0` at HEAD, run

```sh
git tag -a v0.1.0 -m "discord-tui v0.1.0"
git push origin refs/tags/v0.1.0
```

Only a new `v` tag matching the binary's version can publish. After all
three native jobs pass, the workflow checks that the tag still points to
the tested commit and creates a GitHub Release with generated notes,
the archives and `SHA256SUMS`. A version such as `0.2.0-rc.1` uses tag
`v0.2.0-rc.1` and publishes as a prerelease. The publish job uses the
repository's built-in GitHub token. No Discord credentials are needed.
