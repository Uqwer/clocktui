# How to Use `clocktui`

`clocktui` is a keyboard-driven terminal app that puts a **live clock**, **alarms**, a **stopwatch**, and a **countdown timer** in one screen — controllable **entirely with the Arrow keys, Enter, and Space** (letter shortcuts are optional extras).

---

## 1. Screenshots at a Glance

| Mode / Feature | Preview |
|---|---|
| **Immersive UI** — Timer running with block digits, progress bar, presets, and live clock | ![Immersive timer](screenshots/immersive-timer.png) |
| **Alarms panel** — ON/OFF states, Add and Edit rows | ![Immersive alarms](screenshots/immersive-alarms.png) |
| **Stopwatch** — elapsed tenths and lap history | ![Immersive stopwatch](screenshots/immersive-stopwatch.png) |
| **Simple UI** — plain monochrome inline UI (scrollback-friendly, zero flashing) | ![Simple mode](screenshots/simple-mode.png) |

---

## 2. Install & Launch

### Requirements

- A terminal emulator (Linux, macOS, or Windows via a modern terminal; works over SSH too).
- For sound alerts: an audio playback command on your `PATH` (`paplay`, `pw-play`, `aplay`, `ffplay`, or `play` on Linux; `afplay` on macOS). If none is available or audio fails, `clocktui` falls back to terminal bell + on-screen banners automatically.
- To build from source: **Rust / Cargo** (edition 2021, built and tested on Rust 1.97).

### Public APT repository install (easiest on Debian 13+ / Ubuntu 24.04+)

`clocktui` is served from a public GPG-signed APT repository with automatic updates via `apt upgrade`:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://uqwer.github.io/clocktui/key.gpg | sudo tee /etc/apt/keyrings/clocktui.gpg > /dev/null
echo "deb [signed-by=/etc/apt/keyrings/clocktui.gpg] https://uqwer.github.io/clocktui stable main" | sudo tee /etc/apt/sources.list.d/clocktui.list
sudo apt update
sudo apt install clocktui
clocktui
```

Key fingerprint to verify: `9A57C7385827CA9AAD91CD7DF96FD65410470DFA`. Remove later with `sudo apt remove clocktui` (and optionally delete `/etc/apt/sources.list.d/clocktui.list` and `/etc/apt/keyrings/clocktui.gpg`).

### Direct `.deb` download

Grab `clocktui_*.deb` from [GitHub Releases](https://github.com/Uqwer/clocktui/releases) and run `sudo apt install ./clocktui_*.deb`.

### Build and run from source

```bash
cd clocktui
cargo build --release
./target/release/clocktui
```

### Install to your Cargo bin folder (run `clocktui` anywhere)

```bash
cargo install --path .
clocktui
```

### Launch options

| Command | What happens |
|---|---|
| `clocktui` | Opens in your saved UI mode (default: Immersive) |
| `clocktui --simple` | Opens in **Simple** UI for this run only |
| `clocktui --immersive` | Opens in **Immersive** UI for this run only |
| `clocktui --ui simple` / `--ui immersive` | Explicit UI mode for this run |
| `clocktui --fullscreen` | Fullscreen alternate screen even in Simple mode |
| `clocktui --clock-only` | Start in clock-only view (only centered clock; Esc/Backspace exits) |
| `clocktui --test-sound` | Synthesizes the chime, plays it once (or terminal bell), prints what happened, and exits — run this first to check sound! |
| `clocktui --help` | Prints command-line flags and key summary |

> **First-launch note:** the app starts with one sample alarm `07:00 Wake up` in the **OFF** state so you can see what an alarm row looks like. Toggle it ON with `Space`, edit it, or delete it — your alarms are session-only (not written to disk) for v1.

---

## 3. Layout & How Focus Works

Every screen has the same layout and mental model:

- **Left top box — `Menu`:** lists `Alarms`, `Stopwatch`, `Timer`, then (below a divider line) two buttons: `[UI: ...]` and `[? Help]`.
- **Left bottom box — Selected Tool Panel:** shows the controls for the currently highlighted tool (`Alarms`, `Stopwatch`, or `Timer`).
- **Right box — `Clock`:** always-live local clock, date line, and a **Status** summary of your timer, stopwatch, and enabled alarms.
- **Bottom line — Key bar:** tells you what keys do *right now*, or shows an alert prompt when an alarm/timer is ringing.

### Moving between Menu and Panel (no mouse, no typing needed)

1. **On the left menu:** press **`↑` / `↓`** to move between `Alarms`, `Stopwatch`, and `Timer`. The panel below updates **live** to preview that tool.
2. **Press `Enter`** on a menu item (or **`→`**) to move focus **into its panel** (the focused panel border turns bright cyan in Immersive).
3. **Inside a panel:** use **`↑` / `↓`** to move between rows/buttons.
4. **Press `←`** to go **back to the left menu**.

> `q` and `Ctrl+C` quit **from anywhere**, including inside editors or dialogs. `Ctrl` combinations other than `Ctrl+C` (like `Ctrl+W` or `Ctrl+Q`) are safely ignored.

---

## 4. Complete Key Reference

| Key | Where | Action |
|-----|-------|--------|
| `↑` / `↓` | Menu | Move between Alarms / Stopwatch / Timer, UI Mode button, Help button |
| `↑` / `↓` | Panel | Move selection between rows or buttons |
| `↑` / `↓` | Time editor | Increase / decrease hour, minute, or second (wraps around at limits) |
| `←` / `→` | Menu / Panel | `→` move into panel; `←` return to menu |
| `←` / `→` | Time editor | Move between Hour / Minute ( / Second) fields |
| `Enter` | Menu | Select highlighted tool and move focus into its panel; or press `[UI]` / open Help |
| `Enter` | Panel | Apply highlighted row (load preset, press button, open alarm actions, open editor) |
| `Enter` | Time editor | Save & close (or apply) the duration / alarm |
| `Space` | Timer or Stopwatch panel | **Start / Pause / Resume** (works from *any* row in that panel) |
| `Space` | Alarms panel (on an alarm row) | **Toggle that alarm ON / OFF** |
| `Space` | Menu (or UI Mode button) | Select highlighted item (same as `Enter`) |
| `Esc` | Time editor | Cancel without saving |
| `Esc` | Alarm actions / Help dialog | Close dialog |
| `Esc` | Panel (no dialog open) | Return to menu (or dismiss an active alert first — see § 9) |
| `Space` / `Esc` | Anywhere while alert active | **Silence & dismiss alert** (even when a dialog is open — dialog stays open) |
| `q` / `Ctrl+C` | Anywhere | Quit immediately and restore terminal state |

### Optional convenience shortcuts (never required)

| Key | Action |
|-----|--------|
| `v` | Switch between Immersive and Simple UI immediately |
| `z` | Toggle **clock-only view** (hide left menu / show menu again) |
| `t` | Toggle clock & alarm display between 24-hour and 12-hour (AM/PM) |
| `r` | Reset timer or stopwatch when its panel is focused |
| `?` | Open Help overlay |
| `Tab` | Not required for any action — pure arrow navigation covers everything |

---

## 5. Step-by-Step Guides

### A. Countdown Timer

![Immersive timer](screenshots/immersive-timer.png)

**Quick start with a preset (about 3 seconds):**
1. Press `↓` `↓` to highlight **`Timer`** in the left menu, then press `Enter` to enter the Timer panel.
2. Press `↓` to pick a preset: `1 min` (row 2), `5 min` (row 3), `10 min` (row 4), or `25 min` (row 5). Press `Enter` to load it.
   - *Shortcut:* the timer starts pre-set to **`05:00`** on launch, so you can skip this step for a 5-minute timer.
3. Press **`Space`** to start counting down.
4. Press **`Space`** again any time you want to **Pause** or **Resume**.
5. To **Reset** back to the full configured duration: press `↑`/`↓` to highlight **`[ Reset ]`** and press `Enter` (or press `r` while in the Timer panel).

**Set a custom duration (e.g., 1 minute 30 seconds):**
1. In the Timer panel, highlight **`[Duration: ...]`** (the top row — press `↑` until it is selected) and press `Enter`.
2. The **`Set Timer Duration`** dialog opens:
   - `←` / `→` moves the highlight between `HR`, `MIN`, `SEC`.
   - `↑` / `↓` changes the highlighted value (`00–23` hours, `00–59` minutes, `00–59` seconds).
3. Press `Enter` to **Save & Apply**. The dialog closes and selection lands directly on the Start button.
4. Press **`Space`** (or `Enter` on the button) to start.

*Rule:* duration must be at least **1 second** (`00:00:00` is rejected with a footer message and keeps the editor open).

**When time runs out:**
- The timer stops at `00:00`, status shows **`Done!`**, chime plays, and a top banner says **`TIMER FINISHED`**.
- Dismiss the banner with `Space` (or `Enter`/`Esc`).
- To run it again, press `Space` to **Restart** (or press `Enter` on the `[ Restart ]` button) and then adjust if needed.

### B. Stopwatch

![Immersive stopwatch](screenshots/immersive-stopwatch.png)

1. Press `↓` on the left menu to highlight **`Stopwatch`**, then `Enter` to enter its panel.
2. Press **`Space`** to start timing. Elapsed time updates in `HH:MM:SS.d` (tenths of a second), shown both as big block digits and an exact text line in Immersive.
3. Press **`Space`** to **Pause**, and `Space` again to **Resume** (accumulated time is preserved accurately with monotonic timing).
4. **Record a Lap:** press `↑`/`↓` to highlight **`[ Lap ]`** and press `Enter` (the stopwatch keeps running — lap does *not* pause it). Laps appear under **Laps (latest first)** showing the total elapsed time at each lap.
5. **Reset:** highlight **`[ Reset ]`** and press `Enter` (or press `r` when panel focused) to stop and clear elapsed time and all laps back to zero.

### C. Alarms

![Immersive alarms](screenshots/immersive-alarms.png)

Each alarm row shows `[ON ]` or `[OFF]`, the time, and a label (`Wake up` for the built-in sample, `Alarm` for ones you add). In Immersive, enabled alarms are green and OFF alarms are dimmed.

**Add a new alarm:**
1. Open **Alarms** in the left menu and press `Enter` to enter the Alarms panel.
2. Press `↑`/`↓` to highlight **`[ + Add Alarm ]`** and press `Enter`.
3. The **`Add Alarm`** editor opens preset to the **current hour** with **Minute** selected (`00`):
   - Press `↑`/`↓` to set minutes.
   - Press `←` to switch to **Hour** and `↑`/`↓` to set hour (`00–23`).
   - Press `→` to go back to minute if needed.
4. Press `Enter` to **Save**. New alarms are **enabled (ON) by default**, and the highlight lands on your new alarm so you can immediately verify or toggle it.
5. Press `Esc` at any point before saving to cancel without adding anything.

**Turn an alarm ON or OFF:**
- Highlight its row in the list and press **`Space`**. That's it — instant toggle.

**Edit an alarm's time, toggle, or delete it:**
1. Highlight the alarm row and press `Enter` to open the **Alarm actions** dialog with 4 choices:
   - `Edit time` — opens the `HH:MM` time editor. Press `Enter` to save. (Note: editing an OFF alarm keeps it OFF and reports the actual state, e.g. `Saved alarm 18:30 (OFF)`.)
   - `Toggle ON/OFF` — flips enabled state and closes the menu.
   - `Delete` — deletes the alarm. The highlight automatically moves to the neighboring remaining alarm (not onto `+ Add Alarm`).
   - `Close` — closes without changes.
2. Use `↑`/`↓` to choose and `Enter` to run (press `Esc` or `←` to close the menu directly).

**`[ Edit selected ]` row:**
- Sits at the bottom of the alarm list as a quick shortcut to open the **time editor directly** for the last alarm you highlighted, without going through the actions menu.

**What happens when an alarm hits:**
- When your local wall-clock time reaches an ON alarm's `HH:MM`, the chime plays, and a top banner appears: **`ALARM HH:MM (label)`**.
- It triggers **once per minute** — it will never machine-gun re-trigger 60 times during the same minute.
- Alarms are checked continuously in the background, even if you are looking at Timer, Stopwatch, or have an editor open.

---

## 6. Clock-Only View (Hide the Left Side)

Want just the clock on screen — no menu, no panels — e.g. as an ambient clock on a second monitor or in a tiny terminal corner?

![Clock-only view](screenshots/clock-only.png)

### Turn clock-only ON

Choose whichever is easiest:

1. **With arrows + Enter/Space (no shortcuts to memorize):** on the left menu press `↑`/`↓` to highlight **`[Hide left pane]`** (below `[UI: ...]`), then press **`Enter`** or **`Space`**.
2. **Optional letter shortcut:** press **`z`**.
3. **From the command line:** run `clocktui --clock-only` (launch-only flag; doesn't overwrite saved setting by itself).

### Turn clock-only OFF (bring the left menu back)

Clock-only mode displays **only the centered clock (and date)** — **no Back button is rendered**, and all footer hints/extra text are hidden:

- Press the **`Esc`** key or the **`Backspace`** key to exit clock-only and return to the full two-pane menu.
- Optional shortcut **`z`** toggles clock-only both ways; **`Space` / `Enter` do nothing** in clock-only mode.
- If an alert banner is showing (timer/alarm fired), press `Space` or `Esc` to dismiss the alert first; afterwards `Esc` or `Backspace` exits clock-only.
- `q` and `Ctrl+C` still quit the app cleanly from anywhere.

### Good to know in clock-only mode

- **Timers, stopwatch, and alarms keep running.** You can start a timer or arm an alarm, switch to clock-only view, and forget about the panels.
- **Alerts still reach you:** when a timer finishes or an alarm hits, sound plays and the alert banner appears on top of the clock. `Space` dismisses the alert *without* leaving clock-only mode — press `Space` again afterwards to bring back the menu.
- **Simple inline shrinks to fit:** in Simple UI, clock-only mode automatically makes the inline box compact (just clock, date, and hint line) instead of occupying the full tool panel height.
- **Saved preference:** toggling via the menu button or `z` saves `clock_only` to `config.toml` for next launch (in-app restore also saves `clock_only = false`). `--clock-only` is launch-only and never overwrites your saved file on its own.

---

## 7. Choosing Between Immersive and Simple UI

### Immersive UI (default)
- Takes over the **alternate screen** (your shell screen is hidden cleanly while running and restored when you quit).
- Large Unicode block digits (`█` — works in every font, no Nerd Font required), cyan accents, green running indicators, progress bar, pulsing alert border while sound rings.

### Simple UI
- Draws **inline in your normal terminal** just below your prompt (14-row UI box + 1 prompt row above = minimum terminal height **15 rows**). Your shell history stays visible above it, and quitting leaves a clean final frame with your next prompt below it. Use `--fullscreen` if you prefer Simple fullscreen (`56×14` minimum).
- Plain text digits, monochrome terminal-default colors, static alert banner — **no color themes, no animations, no flashing or strobing**. Ideal for SSH, low-distraction focus, photosensitivity/reduced-motion needs, and screen readers (keeps hardware cursor on the footer line).

### Ways to switch

| How | Effect on saved config |
|---|---|
| **In-app:** focus `[UI: Immersive]` / `[UI: Simple]` below the left menu with `↑`/`↓`, press `Enter` or `Space` | Switches immediately and **saves `ui_mode`** for next launch |
| **In-app shortcut:** press `v` | Same as above |
| **Launch flag:** `clocktui --simple`, `--immersive`, or `--ui ...` | **This launch only** — never overwrites saved `ui_mode` on disk (even if you later press `t`) |
| **Launch flag:** `--fullscreen` | This launch only (Simple uses alternate screen for that run) |

Switching UI modes **never resets, pauses, or drops** a running timer, stopwatch, or armed alarm.

---

## 8. Clock Display Format (12h vs 24h)

- Default is **24-hour** (`14:05:09`).
- Press **`t`** (when no dialog is open) to toggle between 24-hour and **12-hour AM/PM** (`02:05:09 PM`). This affects the right-side clock and alarm times shown in the list; the `HH:MM` editor remains 24-hour.
- Your `t` preference **is saved** to `hour_12 = true/false` in the config file. You can also set `hour_12` directly by editing the config file (see § 11).

---

## 9. Alerts, Sound & Dismissing

### What you hear and see

1. **Chime sound:** `clocktui` synthesizes a clean 3-note chime (`A5 → C#6 → E6`, ~1 second) into a WAV file in its cache folder at startup — no external sound downloads needed.
2. **Playback:** runs in a background thread so the clock, timer ticks, and keys never freeze. Audio player console output is silenced so it can't scribble on your screen.
3. **Repeat & max ring:** while an alert is ringing, the chime repeats roughly every 2 seconds for **up to 30 seconds**, then sound stops automatically so an ignored alarm doesn't ring forever.
4. **Banner stays until you acknowledge it:** even after the 30s sound stops, the visual banner remains on screen until you dismiss it (so you come back and see what fired).
5. **Fallback if audio fails:** if no player is on `PATH`, or the player runs but exits with an error (no sound server/device, SSH session, etc.), `clocktui` rings the **terminal bell (`\a`)** (throttled so it isn't harsh — once per 2s in Immersive, once per 5s in Simple) alongside the visual banner.

### How to silence / dismiss an alert

| Situation | Keys that silence & dismiss the alert |
|---|---|
| No dialog open | **`Space`**, **`Enter`**, or **`Esc`** |
| A dialog is open (e.g. Help, or you're editing timer/alarm time) | **`Space`** or **`Esc`** — silences the alert **without closing your dialog** so you don't lose half-edited values. Close the dialog afterwards normally. |

The alert banner is always drawn **above** dialogs and its text/footer tell you the exact keys for the current situation.

### Multiple alerts at once (queues & reminders)

- If a timer finishes and an alarm goes off at the same moment (or you set two alarms at the same time), they are **queued rather than overwriting each other**: each alert's banner is shown and sounds in turn.
- **A slept-through expired alarm never blocks a backup alarm:** if your `07:00` alarm rang 30s, stopped, and you never dismissed its banner, your `07:30` backup alarm **still rings loudly and takes over the screen**.
- After you dismiss the newer alert, the older missed banner is shown **statically without re-ringing the old chime**, so you can still see that `07:00` also fired. Press `Space` again to clear it.

### Testing & fixing sound

Run from your shell (no TUI):

```bash
clocktui --test-sound
```

- **"Played chime via paplay"**: an audio command accepted playback. If you still hear nothing, check your system volume/mute and speaker/Bluetooth output device.
- **"paplay failed to play audio ... rang terminal bell"**: a player exists but couldn't reach your sound server/device (common over SSH or in containers). Start/attach your audio session or use a desktop session.
- **"No audio player found on PATH"**: install one on Linux:
  - PipeWire / PulseAudio: `sudo apt install pulseaudio-utils` (`paplay`) or PipeWire `pw-play`
  - ALSA: `sudo apt install alsa-utils` (`aplay`)
  - FFmpeg / SoX also work (`ffplay` or `play`).

### `NO_COLOR` environment variable

`clocktui` uses `crossterm`, which respects the standard **`NO_COLOR`** convention: if `NO_COLOR` is set to a non-empty value in your environment, Immersive foreground/background colors are suppressed. Unset it (`unset NO_COLOR` or `NO_COLOR= clocktui` depending on shell — use `env -u NO_COLOR clocktui` to be certain) to see full Immersive colors. Simple UI is monochrome by design either way.

---

## 10. Quitting & Terminal Safety

- Press **`q`** or **`Ctrl+C`** at any time — even inside an editor, Help, alarm menu, or while an alert is ringing — to quit.
- `Esc` is **safe**: it only cancels dialogs/edits or silences alerts, never force-quits the app unexpectedly from menu/panel.
- On exit `clocktui`:
  - Leaves alternate screen (if Immersive/fullscreen) and shows cursor.
  - Restores cooked/canonical terminal input (`ICANON` and `ECHO` back on).
  - Places your next shell prompt cleanly **below** the final Simple inline frame.
  - Stops all sound and kills/reaps any running audio player process **before exiting** (no ghost chimes or orphaned processes after the app closes).
- **Closing the terminal window or dropping SSH:** `clocktui` detects terminal hangup (`POLLHUP`/`EOF`/`EIO`) and exits within milliseconds without spinning CPU. External `kill` (`SIGTERM`, `SIGINT`, `SIGHUP`) also restores terminal state and exits with conventional `128 + signal` codes, backed by a watchdog thread that guarantees termination even if the terminal stops responding mid-redraw.

---

## 11. Configuration File

Location (follows XDG Base Directory specification):

- `$XDG_CONFIG_HOME/clocktui/config.toml` (when `XDG_CONFIG_HOME` is set and absolute), or
- `~/.config/clocktui/config.toml` (otherwise).

Written **atomically** (safe against partial writes) and only when you change settings inside the app. Example contents:

```toml
ui_mode = "immersive" # "immersive" or "simple"
hour_12 = false       # false = 24h clock, true = 12h AM/PM
fullscreen = false    # true = run Simple mode in fullscreen alternate screen too
clock_only = false    # true = start with left menu hidden (clock-only view)
```

Notes:
- Hand-edit it while `clocktui` is closed. If the TOML has a typo, `clocktui` starts safely with defaults and shows a short footer notice (`Config file had invalid syntax — using defaults`).
- CLI flags (`--simple`, `--ui`, `--fullscreen`) always win **for that launch**, without permanently overwriting your file.

Alarms, timer duration, and stopwatch laps are **session-only** in v1 — quitting starts fresh next launch (only preferences above persist).

---

## 12. Terminal Size & Accessibility Tips

| Mode | Minimum comfortable size | What happens below minimum |
|---|---|---|
| Immersive | **72 × 16** columns × rows | Clean `"Terminal too small"` notice with exact minimum (no hidden buttons) |
| Simple inline | **56 × 15** (14-row UI + 1 prompt row) | Clean `"Min 56x15 (inline)"` notice inside reserved box |
| Simple fullscreen | **56 × 14** | Clean `"Min 56x14"` notice |
| Clock-only (fullscreen / inline) | **36 × 6** / **36 × 7** (1 prompt row above) | Clean `"Min 36x6"` notice |

Simply resize your terminal larger and the full UI reappears immediately — timers and alarms keep running while you resize.

**Accessibility notes:**
- Simple UI is designed for **screen readers and low vision**: monochrome, real text instead of block-art graphics, inverse-video selection bars, hardware cursor positioned on the footer line, and static non-flashing alert banners.
- Everything is reachable with **four arrow keys + Enter + Space** alone — useful with accessibility switch devices, on-screen keyboards, or one-handed keyboard use.

---

## 13. Quick Troubleshooting FAQ

| Question | Answer |
|---|---|
| Why are Immersive colors missing/gray? | Check `echo $NO_COLOR`. If non-empty, your shell/environment disables colors (`env -u NO_COLOR clocktui`). Verify you're running in a normal terminal emulator (`TERM=xterm-256color` or similar), not `dumb`. |
| Why does Simple mode open inside my shell screen instead of fullscreen? | That's intentional: Simple mode is an inline UI so scrollback stays visible. Pass `--fullscreen` if you prefer alternate-screen Simple. |
| Timer finished but sound didn't ring, or bell rang instead of chime | Run `clocktui --test-sound` and read its report; install `paplay`/`aplay` or check PulseAudio/PipeWire is running. Visual banner always shows regardless. |
| I pressed Space and nothing happened — why? | Check where focus is: if you're on the **menu** on an alarm or tool item, `Space` acts as select (opens panel); to start/pause a timer or toggle an alarm, press `←`/`→`/`Enter` to put focus in the **panel** first (bright border), or use the `[UI]` button / dismiss an active alert banner first. |
| Does switching tabs or UI modes pause my timer/stopwatch? | **Never.** Timer, stopwatch, and alarms all run concurrently in the background; watch their live status on the right pane. |
| How do I quit without leaving my terminal in raw mode? | Use `q` or `Ctrl+C`. All exit paths (including panics, signals, and SSH hangup) run terminal restoration. If your terminal is ever somehow stuck after an external crash, run `reset` or `stty sane`. |
