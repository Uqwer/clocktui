# clocktui

A keyboard-first terminal **clock + alarms + stopwatch + timer** written in Rust with
[`ratatui`](https://ratatui.rs) + `crossterm`. Compiles to a **single native binary** (~1.3 MB)
with no runtime dependencies.

- **Clock on the right** — always visible and ticking, plus live status of timers, stopwatch, and alarms.
- **Menu on the left** — **Alarms**, **Stopwatch**, and **Timer**, each doing what its name says.
- **Sound on timer & alarm** — synthesized chime played through system audio players; terminal bell + visual alert fallback if audio fails or is unavailable.
- **Arrow keys + Enter + Space control everything** — letter shortcuts are optional extras only.
- **Immersive and Simple UI modes** — switchable on launch, live in-app without pausing timers, and remembered in a config file.

## Screenshots

| Immersive UI — Timer running | Simple UI — inline, monochrome |
|---|---|
| ![Immersive timer running with block digits and clock](docs/screenshots/immersive-timer.png) | ![Simple mode inline plain text UI](docs/screenshots/simple-mode.png) |

| Immersive UI — Alarms ON/OFF | Immersive UI — Stopwatch with laps |
|---|---|
| ![Alarms panel with ON and OFF alarms](docs/screenshots/immersive-alarms.png) | ![Stopwatch running with lap list](docs/screenshots/immersive-stopwatch.png) |

**Clock-only view** (only a centered clock — no Back button or footer hints; press **Esc** or **Backspace** to exit; timers/alarms still run and alert):

![Clock-only view showing just the centered clock](docs/screenshots/clock-only.png)

📖 **[Read the full How to Use guide](docs/HOW_TO_USE.md)** — step-by-step arrow/Enter/Space walkthroughs for every feature, alert & sound behavior, UI modes, configuration, accessibility tips, and troubleshooting.

## Public Signed APT Repository & `.deb` (Debian 13+ / Ubuntu 24.04+)

### Option 1 — Install via signed APT repository (auto-updates with `apt upgrade`)

`clocktui` is available from a **public, GPG-signed APT repository** on GitHub Pages (**[landing page](https://uqwer.github.io/clocktui/)**). APT verifies the signature and package hashes — **no `trusted=yes` or insecure flags needed**.

```bash
# 1. Download and install the signing public key
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://uqwer.github.io/clocktui/key.gpg | sudo tee /etc/apt/keyrings/clocktui.gpg > /dev/null

# 2. Add the signed APT repository
echo "deb [signed-by=/etc/apt/keyrings/clocktui.gpg] https://uqwer.github.io/clocktui stable main" | sudo tee /etc/apt/sources.list.d/clocktui.list

# 3. Install
sudo apt update
sudo apt install clocktui

# Run it (man clocktui for the manual page):
clocktui

# Uninstall later (optionally remove repo & key too):
sudo apt remove clocktui
sudo rm -f /etc/apt/sources.list.d/clocktui.list /etc/apt/keyrings/clocktui.gpg
```

**Key fingerprint (verify out-of-band if desired):**
`9A57C7385827CA9AAD91CD7DF96FD65410470DFA` — check with `gpg --show-keys /etc/apt/keyrings/clocktui.gpg`.

- **Compatibility:** prebuilt binaries require `glibc ≥ 2.39` (**Debian 13 (trixie)** / **Ubuntu 24.04+**). On older distros build from source (below) — takes seconds with Rust/Cargo.
- Verified end-to-end with real `apt-get` in an isolated sandbox with empty trusted keyrings: correct `signed-by` key passes with zero warnings; wrong `signed-by` key is rejected (`InRelease is not signed`). Manual release/publish approvals do **not** change signature validity — signing happens at publish time in CI after any approval gate.

### Option 2 — Direct `.deb` download from GitHub Releases

Download `clocktui_*.deb` from the public **[GitHub Releases](https://github.com/Uqwer/clocktui/releases)** page (or the `.deb` link on the landing page) and install with `apt`:

```bash
sudo apt install ./clocktui_*.deb
```

### Build the `.deb` yourself (no root needed to build)

`clocktui` ships a reproducible Debian packaging script (`packaging/build-deb.sh`):

```bash
packaging/build-deb.sh
```

This builds a release binary, stages FHS-compliant files (stripped binary, gzipped man page, docs, desktop launcher, Debian copyright & changelog), computes exact versioned shared-library `Depends` via `dpkg-shlibdeps` (plus `Recommends` for audio players so `apt` offers chime support out of the box), and outputs:

```text
target/debian/clocktui_0.1.1-1_amd64.deb
```

### Install / remove with APT

On Debian 13 (trixie) or Ubuntu with `apt`:

```bash
# From inside the clocktui repo directory — apt resolves dependencies automatically:
sudo apt install ./target/debian/clocktui_*.deb

# Then run it:
clocktui

# Remove later:
sudo apt remove clocktui
```

### Repository maintenance (signed updates)

Publishing a GitHub Release or running the **Update signed APT repository** workflow manually builds the `.deb` on CI, imports the signing key from GitHub Actions Secrets (`APT_GPG_PRIVATE_KEY` armored + `APT_GPG_PASSPHRASE`, never committed or printed), signs `InRelease` and `Release.gpg` (SHA-256), and updates the `gh-pages` branch. Signing runs after any GitHub Environment/release approval gate, so manual approvals never invalidate signatures. `packaging/build-apt-repo.sh` is also usable standalone for local/private repos.

## Build & Run

Requires Rust (built and tested with Rust 1.97, edition 2021).

```bash
cargo build --release
./target/release/clocktui
```

Install to `~/.cargo/bin/clocktui` so you can run `clocktui` from anywhere:

```bash
cargo install --path .
clocktui
```

### CLI Options

| Flag | Effect |
|------|--------|
| *(none)* | Launch in saved mode (default: Immersive) |
| `--ui immersive` / `--immersive` | Launch in Immersive UI for this run |
| `--ui simple` / `--simple` | Launch in Simple UI for this run |
| `--fullscreen` | Use fullscreen alternate screen even for Simple mode (this run) |
| `--clock-only` | Start in clock-only view — **centered clock only, no Back button** (**Esc** or **Backspace** exits) |
| `--test-sound` | Play the chime once via audio player (or bell fallback) and exit |
| `-V`, `--version` | Print version number and exit |
| `-h`, `--help` | Print help |

**Launch-only flags:** `--ui` / `--simple` / `--immersive` / `--fullscreen` / `--clock-only` never overwrite your saved `ui_mode`, `fullscreen`, or `clock_only` in `config.toml` — even if you later press `t` to change 12/24h format. Your saved `ui_mode` only changes when you explicitly switch modes inside the app (`[UI]` button or `v`). (Toggling 12/24h with `t` does save `hour_12`, merged with the existing config file on disk.)

## Controls

Every feature works with **arrows, Enter, and Space** alone:

| Key | What it does |
|-----|--------------|
| `↑` / `↓` | Move menu selection, panel row/button, or change field value in time editors |
| `Enter` | Open menu item (moves focus into its panel), press button, or save editor |
| `→` / `←` | Outside dialogs: `→` enter panel from menu, `←` return to menu. **In time editors:** switch field (hour/min/sec) |
| `Space` | **Timer / Stopwatch panel:** start / pause / resume. **Alarms panel (on alarm row):** toggle ON/OFF. **When alert active:** silence & dismiss alert. |
| `Esc` | Cancel editor without saving / close dialog. **When alert active:** silence & dismiss alert (leaves an open editor open). |
| `q` / `Ctrl+C` | **Quit from any screen** (including open editors/dialogs), restoring terminal state |

Optional convenience shortcuts: `v` switch UI mode, `z` toggle clock-only view, `t` toggle 12/24-hour format, `r` reset timer/stopwatch when its panel is focused, `?` help overlay. `Ctrl`-modified keys other than `Ctrl+C` (e.g. `Ctrl+Q`, `Ctrl+W`, `Ctrl+T`) are ignored so they never trigger plain-letter actions. Signals (`SIGTERM`, `SIGHUP`, external `SIGINT`) also restore your terminal cleanly before exiting.

### Clock-only view (hide left side)

Want just a big clean clock on screen without the menu/panel? Toggle **clock-only mode**:

- **Enter:** highlight **`[Hide left pane]`** in the left menu (below `[UI: ...]`) with `↑`/`↓` and press `Enter` or `Space` (or press `z`, or launch `clocktui --clock-only`).
- **Exit:** **no Back button is shown** — clock-only mode displays **only the centered clock** (and date), with all buttons/footer hints hidden. Press **`Esc`** or the **`Backspace`** key to exit clock-only and return to the full menu. (`z` also toggles; `Space`/`Enter` do nothing.)
- **Works everywhere:** available in Immersive (centered block clock) and Simple (centered plain clock, inline box automatically shrinks to compact height!). Timers and alarms keep running in the background and still show alert banners and play sound while left side is hidden. Explicit in-app toggles save `clock_only` to config; `--clock-only` is a launch-only flag.

### Left Menu Buttons

Below **Alarms / Stopwatch / Timer** (separated by a divider) are three arrow-selectable buttons:

- **`[UI: Immersive]` / `[UI: Simple]`** — switch UI modes with `Enter` or `Space`. Running timers, stopwatches, and alarms **keep running uninterrupted**.
- **`[Hide left pane]`** — enter clock-only view (centered clock only; `Esc` / `Backspace` exits).
- **`[? Help]`** — open keyboard help (`Enter`, `Space`, `Esc`, or `←` closes it).

## Features

### Alarms
- **`+ Add Alarm`** (`Enter`): time editor opens with **current hour** and minute selected; adjust with `↑/↓` and `←/→`, save with `Enter` (new alarms are enabled ON).
- **`[ Edit selected ]`** (`Enter`): opens the time editor directly for your last-highlighted alarm.
- **Alarm row:** `Space` toggles ON/OFF; `Enter` opens actions (`Edit time`, `Toggle ON/OFF`, `Delete`, `Close`).
- Editing an existing OFF alarm keeps it OFF and honestly reports `Saved alarm HH:MM (OFF)` (it never claims `(ON)` when it isn't). Deleting an alarm lands selection on the adjacent remaining alarm.
- Fires once per matching `HH:MM` minute. Alarms work even while you're viewing Timer/Stopwatch or have an editor open.

### Timer (countdown)
- Presets (`1 min`, `5 min`, `10 min`, `25 min`) and custom `HH:MM:SS` editor (must be ≥ 1 second).
- Large Unicode block-digit countdown (Immersive, with progress bar) or plain status text (Simple).
- At `00:00` rings chime and displays `TIMER FINISHED` banner until dismissed.

### Stopwatch (count up)
- Tenths precision (`HH:MM:SS.d`), `Space` start/pause/resume, `Reset` and `Lap` buttons (`Enter`).

## Multiple Simultaneous Alerts

If a timer finishes and an alarm fires at the same moment (or two alarms share a time), alerts are **queued rather than overwritten**: each alert's banner is shown and sounds in turn. A new alert never kills-and-restarts an already ringing alert mid-tick.

**Undismissed expired banners never silence later alarms:** if an alarm rings 30s and stops with its banner still on screen (e.g. you slept through it), a **new alarm or timer** will still ring and take over the banner position. Expired reminder banners stay queued behind it so you can still see that the earlier alarm fired — after you dismiss the newer alert, the older reminder banner is shown **statically without re-ringing the old sound**. When multiple alerts are already queued, the next one also starts ringing automatically as soon as the current one's 30s ring window ends (no keypress needed).

## Immersive vs Simple UI

Both modes share the **same left menu**, **same right clock**, and **identical keybindings**:

| | Immersive | Simple |
|---|---|---|
| Screen buffer | Fullscreen alternate screen | Inline `Fixed` viewport on your normal terminal — shell scrollback stays visible above and on exit |
| Digits | Large Unicode block digits (`█` — no special font needed) | Plain `HH:MM:SS` text |
| Colors & motion | Accent theme, progress bar, pulsing alert border while ringing | Monochrome terminal-default colors, static alert banner — **zero flashing/strobing** |
| Best for | Ambient display, focus sessions | Minimalists, SSH, screen readers (hardware cursor kept on footer), reduced-motion users |

**Minimum comfortable terminal sizes:** Immersive `72×16`, Simple **fullscreen** `56×14`, Simple **inline** `56×15` (14-row UI box + 1 row above for your shell prompt; notice shows `Min 56x15 (inline)`). Clock-only view fits tiny windows (**36×6** fullscreen / **36×7** inline)! Below minimum, a clean resize notice is drawn instead of clipping buttons.

**Inline placement & resize safety:**
- Simple inline mode reserves 1 row above the box for the prompt and anchors strictly below it. When space below the prompt is insufficient, it scrolls the screen up by the exact number of lines **from the bottom row** — history/prompt lines move into terminal **scrollback**, never overwritten or erased in place (verified across prompt rows `0..23` on 24-row terminals and `0..15` on 16-row terminals).
- Horizontal window resizes keep the box anchored at the same row and leave all scrollback/history above untouched. Vertical shrinks scroll displaced lines into scrollback rather than erasing them.
- Inline redraws never issue `ESC[6n` cursor-position queries (only a single anchor query at inline entry, with safe Immersive fullscreen fallback if the terminal doesn't answer), so resizes cannot stall on a 2s cursor-report timeout and never exit the app on failure.

## Sound & Alerts

- **Chime:** synthesized in pure Rust (`A5 → C#6 → E6` 3-note WAV) and **atomically regenerated on every launch** into `$XDG_CACHE_HOME/clocktui/chime.wav` (or `~/.cache/clocktui/`), so a pre-placed file can never be substituted.
- **Playback:** non-blocking worker thread; child player stdout/stderr/stdin are `Stdio::null()` so nothing leaks into the TUI screen.
- **Player discovery:** `paplay` → `pw-play` → `aplay` → `ffplay` → `play` on Linux (`afplay` first on macOS, also tried on Linux).
- **Failure fallback:** if no player is found **or the player exits non-zero / fails**, terminal bell (`\x07`) rings alongside the visual alert (BEL throttled to once per 5s in Simple mode, 2s in Immersive).
- **Bounded ring & clean shutdown:** sound repeats up to **30 seconds** max (even if a player hangs — hung child processes are killed at the deadline), and stops immediately when dismissed (`Space`/`Esc`, or `Enter` when no dialog is open). The visual banner stays until dismissed. Quitting or dismissing **joins the sound worker and kills/reaps child processes before exit** — no orphaned audio players keep playing after `clocktui` closes.

### Checking sound

```bash
clocktui --test-sound
```

On Linux without an audio player on `PATH`, install `pulseaudio-utils` (`paplay`), PipeWire's `pw-play`, or `alsa-utils` (`aplay`).

## Terminal Safety & File Safety

- **Startup errors** (e.g. stdout write failure after raw mode enabled) clean up raw mode and alternate screen before exiting non-zero.
- **External signals & panics** restore termios, leave alternate screen, and show cursor before exiting/reporting. Handled signals exit with conventional `128 + signal` codes after terminal restoration (`143` SIGTERM, `130` SIGINT, `129` SIGHUP). A **watchdog thread** (active from before terminal entry until clean teardown) gives the main loop 500ms to exit and restore normally, then restores termios + non-blocking raw ANSI via direct fd `write` (bypassing `io::stdout()` mutex entirely in case `write()` is wedged) and calls `_exit(code)` — so `kill <pid>` always works even under full-pipe backpressure.

*Known non-blocking note:* crossterm's one-shot cursor-position query (`ESC[6n`) at inline-mode entry buffers any keys typed in that ~1–5ms window into its own reader queue rather than our `/dev/tty` parser, so a key typed at that exact millisecond during a live UI-mode switch could be ignored. Normal operation never uses crossterm's reader.
- **Terminal hangup (closing window / dropping SSH) exits in milliseconds, never spins CPU:** input is read via our own `poll(2)` + `read(2)` loop on `/dev/tty` (`src/input.rs`) instead of `crossterm::event` (crossterm 0.29's Unix event loop never breaks out on `EOF`/`EIO` from a closed PTY master). `POLLHUP` / `EOF` / `EIO` and unwritable-screen errors trigger immediate clean shutdown (sound worker joined, child players killed/reaped, termios restored best-effort, clean exit). Teardown and `Terminal` drop run under `catch_unwind` so `eprintln!` inside `Drop` can never turn a dead-stderr EIO into a panic exit.
- **Atomic writes:** config and WAV files are written to a fresh temp file and `rename`d into place — never half-written on interruption, and **symlinks at target paths are replaced rather than followed** (so a symlink can't redirect writes into another file).
- **Private fallback dirs when XDG/`HOME` unset:** uses `clocktui-uid-<real geteuid()>` under the system temp dir (never spoofable `$USER`) and verifies **both** the base directory and inner `clocktui` directory via `symlink_metadata`: must be a real directory (symlinks **rejected**, never followed), owned by our real effective UID, and `chmod 0700` with verified mode. If a planted symlink or foreign-owned dir is found, config/cache writes fail safely (config keeps running in memory; chime falls back to terminal bell) instead of writing into an attacker's directory. Malformed `config.toml` falls back to defaults with an on-screen notice.

## Configuration

Path: `$XDG_CONFIG_HOME/clocktui/config.toml` or `~/.config/clocktui/config.toml`.

```toml
ui_mode = "immersive" # or "simple"
hour_12 = false
fullscreen = false
clock_only = false
```

## Testing

```bash
cargo test                                 # 43 unit, parser, state-machine, sound-process & render tests
cargo clippy --all-targets -- -D warnings  # zero lint warnings
cargo build --release
```

### End-to-end PTY regression suite

Uses real key sequences in a pseudo-terminal with a `pyte.HistoryScreen`-based emulator (real `?1049` alternate-buffer save/restore and scrollback tracking), direct termios inspection (`ICANON`/`ECHO`), realistic non-session-leader shell parentage, and controlled fake audio players. All child processes are cleaned up even when a test fails.

```bash
python3 -m venv /tmp/clocktui-venv && /tmp/clocktui-venv/bin/pip install pyte
/tmp/clocktui-venv/bin/python scripts/e2e_pty.py
```

Covers:
- Startup stdout failure (`/dev/full` ENOSPC) termios recovery
- `SIGTERM` / `SIGINT` / `SIGHUP` terminal restoration and conventional `128+sig` exit codes
- Terminal hangup (closing PTY master without keys or signals) in Immersive direct session leader, Simple inline session leader, and shell-parent modes: clean exit in milliseconds, no leftover process, zero CPU spin
- Watchdog force-termination when `SIGTERM` arrives while main thread is blocked in an unanswered `ESC[6n` query (exit code `143` in ~0.5s)
- Honest inline minimum-size notice (`Min 56x15 (inline)` at 56×14 inline vs full Simple UI at 56×15)
- Clock-only view (`--clock-only`, `[Hide left pane]` button, no Back button rendered — **Esc** and **Backspace** exit while `Space`/`Enter` do not, height & horizontal centering assertions, `z` shortcut, config persistence, background timer alerts while hidden)
- Repeated Immersive↔Simple round trips (no stacked/duplicate inline frames; prompt lands below preserved UI frame on exit)
- Prompt-row sweep (`0, 4, 8..20, 22, 23` on 24-row terminals and `0..15` on 16-row terminals) for **both** direct `--simple` launch and live Immersive→Simple switches — zero lost prompt/history lines (screen or scrollback), zero overlap
- Bell fallback when an on-`PATH` `paplay` exits non-zero (checks actual `0x07` bytes)
- Zero orphaned audio player processes on `q` or `Ctrl+C` quit under non-session-leader shell parent (checks child PID gone immediately on exit)
- Horizontal resize on Simple inline keeping shell scrollback above the box; resize while `ESC[6n` goes unanswered (no timeout exit); vertical shrink `30→13→30` keeping history in scrollback with zero stale border fragments
- Alert banner visible over Help + Space silencing without closing dialog + `--simple` not leaking into config on `t`
- Live alarm firing in current minute, spawning audio player **exactly once** at trigger, minute dedup after dismiss
- Core stopwatch / alarm `Space` workflows

## Source Layout

- `src/main.rs` — terminal lifecycle (`Fullscreen` alternate screen vs `Fixed` inline rect), signal/watchdog handling, event loop, side-effect execution
- `src/input.rs` — `poll(2)`/`read(2)` input loop on `/dev/tty` with explicit hangup (`POLLHUP`/`EOF`/`EIO`) detection, pure arrow/Enter/Space/Esc/Ctrl key parser with unit tests
- `src/state.rs` / `src/state_nav.rs` — pure `App` state (`LeftEntry` model, timer/stopwatch/alarm models, alert queue), key routing & modal editors
- `src/sound.rs` — WAV synthesis, audio player discovery, cancellable & deadline-bounded joined ring worker, bell fallback
- `src/fsutil.rs` / `src/config.rs` — atomic writes, safe XDG/temp paths, TOML config load/save/merge
- `src/digits.rs` — zero-font-dependency Unicode block digits
- `src/ui/` — shared theme/helpers, `immersive.rs` and `simple.rs` renderers over one shared `App` state
