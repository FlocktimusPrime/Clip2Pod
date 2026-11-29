# CLAUDE.md

Guidance for AI agents working in this repository.

## Two modes, two cores

Clip2Pod has two modes behind a tab bar:

- **NARRATE** — text → Edge TTS → MP3. Logic in `src-tauri/crates/clip2pod-core/`
  (AGPL-3.0-only).
- **RIP** — video URL → `yt-dlp` → MP3. Logic in `src-tauri/crates/clip2pod-rip/`
  (GPL-3.0-only).

The shell (`src-tauri/src/`) wires both: one capture listener (`:4737`, routes by
`clip2pod_rip::ytdlp::rippable_host` or the extension's `override_hint`), one feed
server (`:4738`, `/tts/*` + `/video/*`), two independent workers/queues. Rip config
and log live in `<config dir>/Clip2Pod/rip/`, separate from the narrate ones.

App-wide settings (theme, startup behaviour, LAN sharing) are the shell's
`settings.json` (`src-tauri/src/settings.rs`). All config and log file I/O is
`src-tauri/src/store.rs`; the mode crates define only the types.

Captures require the paired extension: `/hello` HMAC challenge-response, then
`X-Clip2Pod-Auth` on `/capture` (`extension/*/pairing.js` mirrors the Rust side;
both test suites share one vector). The feed port is open only while LAN sharing
is on.

**Licensing:** the combined binary links a GPL-3.0 crate into an AGPL-3.0 program.
AGPLv3 §13 permits this; the effective licence of the whole is AGPL-3.0. Keep
`clip2pod-rip` marked GPL-3.0-only.

Event names and IPC commands: narrate keeps its bare names; rip is prefixed
(`rip:*` events, `rip_*` commands). Same for TS types (`RipJob`, `RipConfigView`, …).

## Agent skills

### Issue tracker

Issues and specs are tracked as GitHub issues in `FlocktimusPrime/Clip2Pod` (via the `gh` CLI). See `docs/agents/issue-tracker.md`.

### Domain docs

Single-context: one `CONTEXT.md` and `docs/adr/` at the repo root (created lazily by `/domain-modeling`). See `docs/agents/domain.md`.
