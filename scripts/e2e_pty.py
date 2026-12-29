#!/usr/bin/env python3
"""End-to-end PTY + terminal regression suite for clocktui.

Run after `cargo build --release`:
    python3 -m venv /tmp/clocktui-venv && /tmp/clocktui-venv/bin/pip install pyte
    /tmp/clocktui-venv/bin/python scripts/e2e_pty.py

Uses a VT100 emulator with real xterm ?1049 alternate-buffer save/restore, keeps a
duplicate PTY slave fd to verify termios (ICANON/ECHO) restoration, runs the app
under a realistic shell parent (non-session-leader), and uses isolated temp dirs
and fake audio players on controlled PATHs so results never depend on host audio.
"""

import copy
import fcntl
import os
import pty
import select
import shutil
import signal
import struct
import subprocess
import tempfile
import termios
import time
from datetime import datetime, timedelta

import pyte

BIN = os.environ.get(
    "CLOCKTUI_BIN",
    os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "target/release/clocktui"),
)
UP = b"\x1b[A"
DOWN = b"\x1b[B"
RIGHT = b"\x1b[C"
LEFT = b"\x1b[D"
ENTER = b"\r"
SPACE = b" "
BEL = b"\x07"
ALT_ENTER = b"\x1b[?1049h"
ALT_LEAVE = b"\x1b[?1049l"


class XtermScreen(pyte.HistoryScreen):
    """pyte.HistoryScreen extended with real xterm ?1049 alternate-screen semantics."""

    def __init__(self, columns, lines):
        super().__init__(columns, lines, history=5000)
        self._saved_normal = None
        self.in_alt = False
        self.alt_enters = 0
        self.alt_leaves = 0

    def set_mode(self, *modes, **kwargs):
        modes = list(modes)
        if kwargs.get("private") and 1049 in modes:
            modes.remove(1049)
            if not self.in_alt:
                self._saved_normal = (copy.deepcopy(self.buffer), self.cursor.x, self.cursor.y)
                pyte.Screen.erase_in_display(self, 2)
                self.cursor.x = 0
                self.cursor.y = 0
                self.in_alt = True
                self.alt_enters += 1
        if modes:
            super().set_mode(*modes, **kwargs)

    def reset_mode(self, *modes, **kwargs):
        modes = list(modes)
        if kwargs.get("private") and 1049 in modes:
            modes.remove(1049)
            if self.in_alt and self._saved_normal is not None:
                self.buffer, x, y = self._saved_normal
                self.cursor.x = min(x, self.columns - 1)
                self.cursor.y = min(y, self.lines - 1)
                self.in_alt = False
                self._saved_normal = None
                self.alt_leaves += 1
        if modes:
            super().reset_mode(*modes, **kwargs)


class PtyRunner:
    def __init__(
        self,
        args,
        rows=32,
        cols=100,
        config_dir=None,
        extra_env=None,
        history_preamble=False,
        prompt_row=None,
        raw_stdout_fd=None,
        direct_session_leader=False,
    ):
        self.answer_cpr = True
        self.rows = rows
        self.cols = cols
        self.screen = XtermScreen(cols, rows)
        self.stream = pyte.ByteStream(self.screen)
        self.raw_all = bytearray()
        self.bells = 0
        self.config_dir = config_dir or tempfile.mkdtemp(prefix="clocktui-e2e-cfg-")
        self.pidfile = os.path.join(self.config_dir, "app.pid")
        os.makedirs(self.config_dir, exist_ok=True)

        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        self.slave_fd = slave  # kept open so we can inspect termios after child exit

        env = dict(os.environ)
        env.pop("NO_COLOR", None)  # agent harness sets NO_COLOR=1; real terminals have colors enabled
        env["TERM"] = "xterm-256color"
        env["COLORTERM"] = "truecolor"
        env["XDG_CONFIG_HOME"] = os.path.join(self.config_dir, "config")
        env["XDG_CACHE_HOME"] = os.path.join(self.config_dir, "cache")
        env["APP_PID_FILE"] = self.pidfile
        if extra_env:
            env.update(extra_env)

        bash_script = '"$0" "$@" & pid=$!; echo "$pid" > "$APP_PID_FILE"; wait "$pid"'
        if prompt_row is not None:
            p = int(prompt_row)
            bash_script = (
                f'i=0; while [ "$i" -lt {p} ]; do printf "hist%02d\\n" "$i"; i=$((i+1)); done; '
                'printf "PROMPT> "\n'
                + bash_script
            )
        elif history_preamble:
            bash_script = 'printf "hist0\\nhist1\\nhist2\\nhist3\\n$ "\n' + bash_script

        def preexec():
            os.setsid()
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)

        stdout_target = raw_stdout_fd if raw_stdout_fd is not None else slave
        cmd = [BIN] + args if direct_session_leader else ["/bin/bash", "-c", bash_script, BIN] + args
        self.direct = direct_session_leader
        self.proc = subprocess.Popen(
            cmd,
            stdin=slave,
            stdout=stdout_target,
            stderr=slave,
            env=env,
            preexec_fn=preexec,
            close_fds=True,
        )
        self.master = master

    def app_pid(self, timeout=3.0):
        if self.direct:
            return self.proc.pid
        end = time.time() + timeout
        while time.time() < end:
            try:
                txt = open(self.pidfile).read().strip()
                if txt:
                    return int(txt)
            except (OSError, ValueError):
                pass
            self.pump(0.03)
        raise AssertionError("timed out waiting for child app pid file")

    def _feed(self, data: bytes):
        self.raw_all.extend(data)
        self.bells += data.count(BEL)
        # Handle ESC[6n cursor-position queries in order with pyte cursor state.
        parts = data.split(b"\x1b[6n")
        for idx, part in enumerate(parts):
            self.stream.feed(part)
            if idx < len(parts) - 1 and self.answer_cpr:
                y = self.screen.cursor.y + 1
                x = self.screen.cursor.x + 1
                try:
                    os.write(self.master, f"\x1b[{y};{x}R".encode("ascii"))
                except OSError:
                    pass

    def pump(self, seconds=0.25):
        end = time.time() + seconds
        while time.time() < end:
            timeout = max(0.0, min(0.05, end - time.time()))
            r, _, _ = select.select([self.master], [], [], timeout)
            if r:
                try:
                    data = os.read(self.master, 65536)
                except OSError:
                    break
                if not data:
                    break
                self._feed(data)

    def send(self, data: bytes, wait=0.1):
        os.write(self.master, data)
        self.pump(wait)

    def resize(self, rows, cols):
        self.rows, self.cols = rows, cols
        fcntl.ioctl(self.slave_fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        s = self.screen
        # Model real xterm/VTE resize: shrinking height pushes top lines into scrollback via native
        # HistoryScreen.scroll (unlike pyte's default resize which delete_lines top rows without history).
        s.resize(lines=s.lines, columns=cols)
        if rows < s.lines:
            drop = s.lines - rows
            old_cursor_y = s.cursor.y
            s.lines = rows  # update line count first so set_margins bounds to new height
            s.set_margins(1, rows)  # 1-based inclusive -> margins (0, rows-1)
            s.cursor.y = rows - 1
            for _ in range(drop):
                pyte.HistoryScreen.index(s)  # native: pushes top row to history.top and shifts up
            for k in list(s.buffer.keys()):
                if k >= rows:
                    del s.buffer[k]
            s.set_margins()
            s.cursor.y = max(0, min(rows - 1, old_cursor_y - drop))
            s.cursor.x = min(s.cursor.x, cols - 1)
            s.dirty.update(range(rows))
        elif rows > s.lines:
            s.resize(lines=rows, columns=cols)
        self.pump(0.4)

    def in_alt(self):
        return self.screen.in_alt

    def screen_text(self):
        return "\n".join(line.rstrip() for line in self.screen.display)

    def retained_text(self):
        """Visible normal-screen text PLUS scrollback lines (for ?1049 we read normal-screen text)."""
        lines = list(self.screen.display)
        for row in self.screen.history.top:
            lines.append("".join(row[k].data for k in sorted(row)).rstrip())
        return "\n".join(lines)

    def termios_flags(self):
        attrs = termios.tcgetattr(self.slave_fd)
        lflag = attrs[3]
        return {
            "ICANON": bool(lflag & termios.ICANON),
            "ECHO": bool(lflag & termios.ECHO),
        }

    def assert_termios_restored(self):
        flags = self.termios_flags()
        assert flags["ICANON"] and flags["ECHO"], f"terminal left non-canonical/echo-off: {flags}"
        assert not self.in_alt(), "terminal still in alternate screen"

    def assert_has(self, needle, context=""):
        s = self.screen_text()
        if needle not in s:
            raise AssertionError(f"Expected '{needle}' ({context}).\n--- SCREEN ---\n{s}\n--------------")

    def assert_not_has(self, needle, context=""):
        s = self.screen_text()
        if needle in s:
            raise AssertionError(f"Unexpected '{needle}' ({context}).\n--- SCREEN ---\n{s}\n--------------")

    def wait_exit(self, timeout=4.0):
        try:
            return self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            raise AssertionError("app failed to exit within timeout")

    def close(self):
        # Never leak child processes on failed tests: kill the app child and shell wrapper.
        try:
            if self.direct and self.proc.poll() is None:
                try:
                    os.kill(self.proc.pid, signal.SIGKILL)
                except OSError:
                    pass
            elif os.path.exists(self.pidfile):
                pid = int(open(self.pidfile).read().strip() or "0")
                if pid > 0 and os.path.exists(f"/proc/{pid}"):
                    try:
                        os.kill(pid, signal.SIGKILL)
                    except OSError:
                        pass
        except (OSError, ValueError):
            pass
        if self.proc.poll() is None:
            try:
                self.proc.kill()
                self.proc.wait(timeout=3)
            except Exception:
                pass
        if self.master >= 0:
            try:
                os.close(self.master)
            except OSError:
                pass
        try:
            os.close(self.slave_fd)
        except OSError:
            pass


def start_1s_timer(r):
    """Set a 1-second timer using ONLY arrow keys + Enter + Space and start it."""
    r.send(DOWN)
    r.send(DOWN)
    r.send(ENTER)  # Timer panel
    r.send(ENTER)  # duration editor (default 00:05:00, field=0)
    r.assert_has("Set Timer Duration")
    r.send(RIGHT)  # minute field (05)
    r.send(DOWN * 5, wait=0.25)  # minutes -> 0
    r.send(RIGHT)  # second field (00)
    r.send(UP, wait=0.1)  # seconds -> 1
    r.send(ENTER)  # save (focus -> Start/Pause row)
    r.assert_not_has("Set Timer Duration")
    r.send(SPACE, wait=0.2)  # start timer
    r.assert_has("Running", "timer started via arrows+Space")


def test_c1_stdout_failure_restores_termios(tmp):
    full = open("/dev/full", "wb", buffering=0)
    r = PtyRunner([], rows=24, cols=80, config_dir=tmp + "/c1", raw_stdout_fd=full)
    try:
        code = r.wait_exit(timeout=4.0)
        assert code != 0, f"expected non-zero exit on ENOSPC, got {code}"
        r.assert_termios_restored()
        print("PASS C1: startup stdout failure exits non-zero AND restores raw mode")
    finally:
        full.close()
        r.close()


def test_c2_external_signals_restore_terminal(tmp):
    for name, sig in [("SIGTERM", signal.SIGTERM), ("SIGINT", signal.SIGINT), ("SIGHUP", signal.SIGHUP)]:
        r = PtyRunner([], rows=24, cols=80, config_dir=f"{tmp}/c2_{name}")
        try:
            r.pump(0.5)
            pid = r.app_pid()
            assert r.in_alt(), f"{name}: should start in alt screen"
            assert not r.termios_flags()["ICANON"], f"{name}: raw mode active while running"
            os.kill(pid, sig)
            code = r.wait_exit(timeout=4.0)
            r.pump(0.2)
            expected = 128 + int(sig)
            assert code == expected, f"{name}: expected conventional exit {expected}, got {code}"
            r.assert_termios_restored()
            print(f"PASS C2 ({name}): signal restores termios + leaves alt screen, exit {code}")
        finally:
            r.close()


def test_h1_h2_roundtrip_frames_and_exit_cursor(tmp):
    # Small 80x24 screen with shell history above prompt.
    r = PtyRunner([], rows=24, cols=80, config_dir=f"{tmp}/h1h2", history_preamble=True)
    try:
        r.pump(0.6)
        assert r.in_alt()
        # Toggle via arrows-only UI button: left_index starts 0 -> Down x3 -> UI button.
        for _ in range(3):
            r.send(DOWN)
        # Perform 3 round trips Simple->Immersive->Simple->Immersive etc. ending in Simple.
        for round_num in range(4):
            r.send(SPACE, wait=0.35)  # Simple inline
            assert not r.in_alt(), f"round {round_num}: expected inline Simple (normal screen)"
            txt = r.screen_text()
            assert txt.count("[UI: Simple]") == 1, f"duplicated inline UI frames on round {round_num}:\n{txt}"
            r.assert_has("hist0", f"shell history preserved above inline box on round {round_num}")
            # Verify Simple box does not overlap history lines above.
            lines = r.screen.display
            ui_rows = [i for i, row in enumerate(lines) if "[UI: Simple]" in row]
            hist_rows = [i for i, row in enumerate(lines) if "hist0" in row]
            assert ui_rows and hist_rows and min(ui_rows) > max(hist_rows), (
                f"Simple box overlaps shell history rows {hist_rows} vs {ui_rows}:\n{txt}"
            )
            r.send(SPACE, wait=0.35)  # back to Immersive alt screen
            assert r.in_alt(), f"round {round_num}: expected Immersive alt screen"
            r.assert_has("[UI: Immersive]")

        # One last switch to Simple, open a modal? Just quit cleanly from Simple inline.
        r.send(SPACE, wait=0.35)
        assert not r.in_alt()
        r.assert_has("[UI: Simple]")
        r.send(b"q", wait=0.3)
        code = r.wait_exit(timeout=3.0)
        r.pump(0.3)
        assert code == 0, f"exit code {code}"
        r.assert_termios_restored()

        # Verify hardware cursor (where shell prompt will print) is BELOW the preserved UI frame.
        preserved_ui_rows = [i for i, row in enumerate(r.screen.display) if "[UI: Simple]" in row]
        assert preserved_ui_rows, "preserved Simple UI should remain readable above prompt"
        assert r.screen.cursor.y > max(preserved_ui_rows), (
            f"cursor row {r.screen.cursor.y} is NOT below preserved UI rows {preserved_ui_rows}:\n{r.screen_text()}"
        )
        # Also check no line combines prompt overwrite with box interior text.
        for row in r.screen.display:
            assert not ("[UI: Simple]" in row and "$" in row), f"prompt overwrote UI row: {row}"
        print("PASS H1+H2: repeated Immersive<->Simple roundtrips keep single clean frame & prompt lands below")
    finally:
        r.close()


def make_fake_bin(root, script_text, extra_files=None):
    fake_dir = os.path.join(root, "fakebin")
    os.makedirs(fake_dir, exist_ok=True)
    script_path = os.path.join(fake_dir, "paplay")
    with open(script_path, "w") as f:
        f.write("#!/bin/sh\n" + script_text + "\n")
    os.chmod(script_path, 0o755)
    wav = os.path.join(root, "dummy.wav")
    with open(wav, "wb") as f:
        f.write(b"RIFF0000WAVE")
    for name, content in (extra_files or {}).items():
        p = os.path.join(fake_dir, name)
        with open(p, "w") as f:
            f.write(content)
        os.chmod(p, 0o755)
    return fake_dir, script_path


def test_h3_bell_fallback_when_player_fails(tmp):
    fake_dir, _ = make_fake_bin(os.path.join(tmp, "h3"), "exit 1")
    # PATH contains ONLY fake dir: pw-play/aplay/ffplay are absent, paplay exists & fails.
    r = PtyRunner(
        [],
        rows=26,
        cols=100,
        config_dir=f"{tmp}/h3cfg",
        extra_env={"PATH": fake_dir},
    )
    try:
        r.pump(0.5)
        start_1s_timer(r)
        r.pump(1.4)  # let the 1-second timer actually reach zero and ring
        r.assert_has("TIMER FINISHED", "timer expired banner")
        # Raw PTY byte stream must contain terminal bell BEL (\x07) because paplay failed.
        assert BEL in bytes(r.raw_all), "expected BEL fallback bytes in TUI output when paplay exits 1"
        # Space dismisses alert & silences sound.
        r.send(SPACE, wait=0.3)
        r.assert_not_has("TIMER FINISHED —")
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        print("PASS H3: failing paplay (exit 1) triggers terminal bell BEL fallback in TUI")
    finally:
        r.close()


def test_h4_quit_kills_audio_player_process_no_orphan(tmp):
    sleep_abs = shutil.which("sleep") or "/usr/bin/sleep"
    pidfile = os.path.join(tmp, "h4_child.pid")
    script = f'echo $$ > "{pidfile}"\nexec "{sleep_abs}" 60'
    fake_dir, _ = make_fake_bin(os.path.join(tmp, "h4"), script)

    for quit_key, label in [(b"q", "q"), (b"\x03", "Ctrl+C")]:
        if os.path.exists(pidfile):
            os.remove(pidfile)
        r = PtyRunner(
            [],
            rows=26,
            cols=100,
            config_dir=f"{tmp}/h4cfg_{label}",
            extra_env={"PATH": fake_dir},
        )
        try:
            r.pump(0.5)
            start_1s_timer(r)
            # Wait for fake player child to start and write its PID.
            player_pid = None
            deadline = time.time() + 3.0
            while time.time() < deadline and player_pid is None:
                r.pump(0.05)
                try:
                    txt = open(pidfile).read().strip()
                    if txt:
                        player_pid = int(txt)
                except (OSError, ValueError):
                    pass
            assert player_pid is not None, "player child process never spawned"
            assert os.path.exists(f"/proc/{player_pid}"), "player process should be running before quit"

            r.send(quit_key, wait=0.1)
            code = r.wait_exit(timeout=4.0)
            # Check IMMEDIATELY on exit — no grace sleep that could mask orphans.
            still_running = os.path.exists(f"/proc/{player_pid}")
            assert code == 0, f"unexpected exit code {code}"
            assert not still_running, f"orphan audio player process {player_pid} still alive after {label} quit!"
            r.close()
        finally:
            r.close()
    print("PASS H4: quitting (q and Ctrl+C) kills & reaps audio child before app exits (no orphans)")


def test_h6_horizontal_resize_preserves_scrollback_and_anchor(tmp):
    r = PtyRunner(
        ["--simple"],
        rows=30,
        cols=100,
        config_dir=f"{tmp}/h6",
        history_preamble=True,
    )
    try:
        r.pump(0.6)
        assert not r.in_alt(), "Simple starts inline on normal screen"
        r.assert_has("hist0")
        r.resize(rows=30, cols=80)  # horizontal narrowing 100 -> 80
        r.assert_has("hist0", "shell history above box must not be wiped on horizontal resize")
        r.assert_has("hist3")
        r.assert_has("[UI: Simple]")
        lines = r.screen.display
        ui_rows = [i for i, row in enumerate(lines) if "[UI: Simple]" in row]
        hist_rows = [i for i, row in enumerate(lines) if "hist0" in row]
        assert ui_rows and hist_rows and min(ui_rows) > max(hist_rows), (
            f"box teleported to top row 0 over shell history: ui_rows={ui_rows} hist_rows={hist_rows}"
        )
        assert ui_rows[0] > 3, f"box y origin jumped to 0 instead of staying anchored: {ui_rows}"
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
        print("PASS H6: narrowing Simple inline 100->80 keeps shell scrollback and box anchor")
    finally:
        r.close()


def test_m3_alert_with_help_and_l4_cli_flag_not_persisted(tmp):
    r = PtyRunner(
        ["--simple"],
        rows=28,
        cols=90,
        config_dir=f"{tmp}/m3l4",
        extra_env={"PATH": "/nonexistent-path-empty"},
    )
    try:
        r.pump(0.5)
        start_1s_timer(r)
        r.pump(1.4)
        r.assert_has("TIMER FINISHED")

        # Open Help with '?' -> alert banner must remain visible and footer hint accurate.
        r.send(b"?")
        r.assert_has("Keyboard Controls")
        r.assert_has("TIMER FINISHED", "alert banner must not be hidden by Help modal")
        r.assert_has("Space/Esc")

        # Space silences alert while Help stays open.
        r.send(SPACE, wait=0.3)
        r.assert_not_has("TIMER FINISHED —")
        r.assert_has("Keyboard Controls", "Space dismissed alert without closing Help dialog")

        # Press 't' (hour format toggle) while in Simple CLI override -> must NOT persist simple to disk.
        r.send(ENTER)  # close Help
        r.send(b"t", wait=0.3)
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()

        cfg_text = open(f"{tmp}/m3l4/config/clocktui/config.toml").read()
        assert 'ui_mode = "immersive"' in cfg_text, (
            f"--simple launch override leaked into config.toml on 't':\n{cfg_text}"
        )
        assert "hour_12 = true" in cfg_text, f"hour_12 preference should still save:\n{cfg_text}"
        print("PASS M3 + L4: banner visible over Help, Space silences keeping Help open, --simple not persisted on 't'")
    finally:
        r.close()


def test_live_alarm_and_pure_arrow_smoke(tmp):
    # Remaining core interactive smoke checks (stopwatch, alarm toggle, help via arrows only).
    r = PtyRunner([], rows=30, cols=100, config_dir=f"{tmp}/core")
    try:
        r.pump(0.5)
        # Stopwatch via arrows: Down to Stopwatch, Enter into panel, Space start.
        r.send(DOWN)
        r.send(ENTER)
        r.send(SPACE, wait=0.4)
        r.assert_has("Running")
        r.send(LEFT)
        r.send(UP)  # Alarms
        r.send(ENTER)
        r.send(SPACE)  # toggle sample alarm ON
        r.assert_has("[ON ] 07:00")
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
        print("PASS: core stopwatch/alarm arrows+Space interaction and clean q quit")
    finally:
        r.close()


def test_live_alarm_fires_audio_player_once_and_dedups(tmp):
    # Avoid straddling a minute boundary while typing keys.
    now = datetime.now()
    if now.second >= 50:
        time.sleep((60 - now.second) + 0.25)
    target = datetime.now() + timedelta(seconds=2)
    th, tm = target.hour, target.minute

    log_file = os.path.join(tmp, "h_alarm_player.log")
    # Fake paplay logs each invocation and exits 0 (simulating successful playback).
    fake_dir, _ = make_fake_bin(
        os.path.join(tmp, "alarmbin"),
        f'echo run >> "{log_file}"\nexit 0',
    )

    r = PtyRunner(
        [],
        rows=30,
        cols=100,
        config_dir=f"{tmp}/alarmcfg",
        extra_env={"PATH": fake_dir},
    )
    try:
        r.pump(0.5)
        r.send(ENTER)  # Alarms panel (cursor starts on Alarms)
        r.send(DOWN)   # + Add Alarm row
        r.send(ENTER, wait=0.2)
        r.assert_has("Add Alarm")

        # Hour defaults to current local hour (= target hour). Set minute from 0 -> tm with minimal moves.
        down_min = (60 - tm) % 60
        up_min = tm
        if up_min <= down_min:
            if up_min > 0:
                r.send(UP * up_min, wait=0.3)
        else:
            r.send(DOWN * down_min, wait=0.3)
        r.send(ENTER, wait=0.3)  # save alarm ON

        banner = f"ALARM {th:02d}:{tm:02d}"
        r.assert_has(banner, f"live alarm {th:02d}:{tm:02d} fired in current minute")
        # Right after first trigger (~0.3s, before the 2s chime repeat), exactly ONE player was spawned.
        runs_initial = open(log_file).read().splitlines() if os.path.exists(log_file) else []
        assert len(runs_initial) == 1, (
            f"expected exactly 1 audio player spawn at trigger, got {len(runs_initial)}: {runs_initial}"
        )

        # Dismiss well before first 2s repeat, then pump past the 2s repeat mark:
        # no further spawns (worker stopped cleanly AND minute-dedup prevents re-trigger).
        r.send(SPACE, wait=0.3)
        r.assert_not_has("— press Space/Enter to dismiss")
        r.pump(2.5)
        runs_after = open(log_file).read().splitlines() if os.path.exists(log_file) else []
        assert len(runs_after) == len(runs_initial), (
            f"audio player spawned again after dismiss: initial={runs_initial} after={runs_after}"
        )

        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
        print("PASS live alarm: fires in current minute, spawns audio player exactly once, dedups, Space dismisses")
    finally:
        r.close()


def assert_history_and_prompt_intact(r, prompt_count, context=""):
    retained = r.retained_text()
    for i in range(prompt_count):
        token = f"hist{i:02d}"
        assert token in retained, (
            f"history line {token} permanently lost (neither on screen nor scrollback) {context}:\n{retained}"
        )
    assert "PROMPT>" in retained, f"shell prompt lost/erased {context}:\n{retained}"

    # On normal screen (non-alt), no visible history or prompt token may share a row with box borders `│`.
    if not r.in_alt():
        for row in r.screen.display:
            if "PROMPT>" in row or any(f"hist{i:02d}" in row for i in range(prompt_count)):
                assert "│" not in row, (
                    f"prompt/history row overlaps inline box border: '{row}' {context}"
                )


def test_high2_prompt_row_sweep_launch_and_switch(tmp):
    # A) Direct `--simple` launch across prompt rows including middle band 8..20 on 24-row terminals.
    for pr in [0, 4, 8, 10, 12, 15, 18, 20, 22, 23]:
        r = PtyRunner(
            ["--simple"], rows=24, cols=80, prompt_row=pr, config_dir=f"{tmp}/sweep_a_{pr}"
        )
        try:
            r.pump(0.45)
            assert r.proc.poll() is None, f"app exited early at prompt_row={pr}"
            assert not r.in_alt()
            assert_history_and_prompt_intact(r, pr, f"launch prompt_row={pr}")
            # Prompt on screen must sit ABOVE box top (never below or overlapping).
            lines = r.screen.display
            prompt_vis = [i for i, row in enumerate(lines) if "PROMPT>" in row]
            box_top = [i for i, row in enumerate(lines) if "┌" in row]
            if prompt_vis and box_top:
                assert prompt_vis[0] < box_top[0], (
                    f"box placed above/over prompt at row {prompt_vis[0]} vs box {box_top}:\n{r.screen_text()}"
                )
            r.send(b"q", wait=0.2)
            assert r.wait_exit(timeout=3.0) == 0
            r.assert_termios_restored()
        finally:
            r.close()
    print("PASS High#2 (launch): --simple sweep prompt_row 0,4,8..20,22,23 on 80x24 — zero history/prompt loss or overlap")

    # B) Live Immersive -> Simple switch on 24-row AND 16-row terminals across prompt rows.
    cases = [(24, pr) for pr in [8, 10, 15, 20, 23]] + [(16, pr) for pr in [0, 4, 8, 12, 14, 15]]
    for idx, (rows, pr) in enumerate(cases):
        r = PtyRunner([], rows=rows, cols=80, prompt_row=pr, config_dir=f"{tmp}/sweep_b_{idx}")
        try:
            r.pump(0.45)
            assert r.in_alt()
            r.send(DOWN)
            r.send(DOWN)
            r.send(DOWN)  # UI Mode button
            r.send(SPACE, wait=0.45)  # Immersive -> Simple
            assert not r.in_alt(), f"expected inline Simple after switch rows={rows} pr={pr}"
            assert_history_and_prompt_intact(r, pr, f"live switch rows={rows} pr={pr}")
            r.send(b"q", wait=0.2)
            assert r.wait_exit(timeout=3.0) == 0
            r.assert_termios_restored()
        finally:
            r.close()
    print("PASS High#2 (live switch): Immersive->Simple prompt-row sweep on 24-row and 16-row terminals")


def test_medium3_resize_cpr_unresponsive_and_vertical_shrink(tmp):
    # A) Resize while terminal does NOT answer ESC[6n -> app must keep running (no 2s timeout exit).
    r = PtyRunner(["--simple"], rows=30, cols=100, prompt_row=5, config_dir=f"{tmp}/m3a")
    try:
        r.pump(0.5)
        r.assert_has("[UI: Simple]")
        r.answer_cpr = False  # simulate hung terminal cursor queries
        r.resize(rows=30, cols=80)
        r.pump(0.5)
        assert r.proc.poll() is None, "app exited during resize when CPR unresponsive"
        r.assert_has("[UI: Simple]")
        r.assert_has("hist0")
        r.answer_cpr = True
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
        print("PASS Medium#3 (CPR hang): resize while ESC[6n unanswered keeps app alive and redraws cleanly")
    finally:
        r.close()

    # B) Vertical shrink 30 -> 13 -> 30 pushes history into scrollback (never erases in place).
    r = PtyRunner(["--simple"], rows=30, cols=90, prompt_row=5, config_dir=f"{tmp}/m3b")
    try:
        r.pump(0.5)
        r.assert_has("hist0")
        r.resize(rows=13, cols=90)
        assert r.proc.poll() is None
        assert_history_and_prompt_intact(r, 5, "vertical shrink to 13 rows")
        assert len(r.screen.history.top) > 0, "expected top lines in scrollback after vertical shrink"
        # Grow back -> full Simple UI redraws cleanly, all history/prompt still retained (screen or
        # scrollback), and zero stale box-border fragments left below the single fresh UI box.
        r.resize(rows=30, cols=90)
        r.assert_has("Menu /")
        assert_history_and_prompt_intact(r, 5, "after growing back to 30 rows")
        txt = r.screen_text()
        assert txt.count("Menu /") == 1, f"duplicate UI boxes after resize:\n{txt}"
        assert txt.count("┌") == 2 and txt.count("└") == 2, (
            f"leftover stale box borders after vertical shrink/grow:\n{txt}"
        )
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
        print("PASS Medium#3 (vertical shrink): 30->13->30 keeps prompt/history intact and redraws in place")
    finally:
        r.close()


def test_terminal_hangup_exits_cleanly_no_cpu_spin(tmp):
    configs = [
        ([], True, "Immersive direct session leader"),
        (["--simple"], True, "Simple inline direct session leader"),
        ([], False, "Immersive under shell parent"),
    ]
    for args, direct, label in configs:
        r = PtyRunner(
            args,
            rows=26,
            cols=90,
            config_dir=f"{tmp}/hangup_{abs(hash(label))}",
            direct_session_leader=direct,
        )
        try:
            r.pump(0.6)
            r.assert_has("Alarms")
            pid = r.app_pid()
            assert os.path.exists(f"/proc/{pid}")

            # Close PTY master (equivalent to closing terminal window / dropping SSH) — no keys, no signals.
            t0 = time.time()
            os.close(r.master)
            r.master = -1
            if direct:
                code = r.proc.wait(timeout=2.0)
                elapsed = time.time() - t0
                assert elapsed < 1.0, f"{label}: took {elapsed:.2f}s to exit after hangup (too slow / spin?)"
                assert code in (0, 129), f"{label}: expected clean exit 0/129, got {code}"
            else:
                # Under a shell parent, kernel SIGHUP kills bash itself (normal). Verify our clocktui
                # child exits promptly too (poll /proc/<pid> gone within 1s — no CPU-spinning survivors).
                deadline = time.time() + 1.0
                while time.time() < deadline and os.path.exists(f"/proc/{pid}"):
                    time.sleep(0.01)
                assert not os.path.exists(f"/proc/{pid}"), (
                    f"{label}: clocktui child {pid} survived master hangup (100% CPU spin?)"
                )
                try:
                    r.proc.wait(timeout=2.0)
                except Exception:
                    pass
                elapsed = time.time() - t0
                code = 0

            assert not os.path.exists(f"/proc/{pid}"), f"{label}: process {pid} still exists after exit"
            try:
                attrs = termios.tcgetattr(r.slave_fd)
                assert bool(attrs[3] & termios.ICANON) and bool(attrs[3] & termios.ECHO), (
                    f"{label}: termios not restored: ICANON/ECHO false"
                )
            except termios.error:
                pass
            print(f"PASS Hangup ({label}): exited cleanly in {elapsed*1000:.0f}ms (code {code}), zero spin")
        finally:
            r.close()


def test_watchdog_forces_exit_when_stuck_in_cursor_query(tmp):
    # Terminal NEVER answers ESC[6n: startup inline query blocks up to 2s inside crossterm.
    r = PtyRunner(
        ["--simple"],
        rows=26,
        cols=90,
        config_dir=f"{tmp}/wd1",
        direct_session_leader=True,
    )
    try:
        r.answer_cpr = False  # from before app starts reading queries
        time.sleep(0.2)       # let app enter blocking get_cursor_position
        pid = r.app_pid()
        assert os.path.exists(f"/proc/{pid}")
        t0 = time.time()
        os.kill(pid, signal.SIGTERM)
        code = r.proc.wait(timeout=2.0)
        elapsed = time.time() - t0
        assert code == 143, f"watchdog SIGTERM exit expected 143, got {code}"
        assert elapsed < 1.2, f"SIGTERM during blocked cursor query took {elapsed:.2f}s (>1.2s)"
        print(f"PASS Watchdog: SIGTERM during hung cursor query exited code {code} in {elapsed*1000:.0f}ms (<1.2s)")
    finally:
        r.close()


def test_inline_minimum_notice_and_clock_only(tmp):
    # At 56x14 inline: box gets 13 rows (< Simple min box 14), so notice says Min 56x15 (inline).
    r = PtyRunner(["--simple"], rows=14, cols=56, prompt_row=0, config_dir=f"{tmp}/m14")
    try:
        r.pump(0.5)
        r.assert_has("Min 56x15")
        r.assert_not_has("Min 56x14 (inline)")
        r.send(b"q", wait=0.2)
        assert r.wait_exit(timeout=3.0) == 0
        r.assert_termios_restored()
    finally:
        r.close()

    # At 56x15 inline: full Simple UI fits cleanly (14-row box + 1 prompt row above).
    r2 = PtyRunner(["--simple"], rows=15, cols=56, prompt_row=0, config_dir=f"{tmp}/m15")
    try:
        r2.pump(0.5)
        r2.assert_has("[UI: Simple]")
        r2.assert_has("PROMPT>")
        r2.send(b"q", wait=0.2)
        assert r2.wait_exit(timeout=3.0) == 0
        r2.assert_termios_restored()
        print("PASS Low: inline minimum notice honest Min 56x15 (inline) at 14 rows, full UI at 15 rows")
    finally:
        r2.close()

    # Clock-only view: no Back button shown; Esc and Backspace exit; Space/Enter do not exit.
    cfg_dir = f"{tmp}/clock-only-persist"
    r3 = PtyRunner(["--clock-only"], rows=24, cols=90, config_dir=cfg_dir)
    try:
        r3.pump(0.5)
        r3.assert_not_has("Stopwatch")
        r3.assert_not_has("Alarms")
        r3.assert_not_has("Back")
        r3.send(SPACE, wait=0.2)
        r3.assert_not_has("Stopwatch", "Space must not exit clock-only when Back button disabled")
        r3.send(ENTER, wait=0.2)
        r3.assert_not_has("Stopwatch", "Enter must not exit clock-only")
        # Backspace key (DEL byte 0x7f) exits clock-only back to menu.
        r3.send(b"\x7f", wait=0.35)
        r3.assert_has("Stopwatch")
        r3.assert_has("Alarms")
        # Turn clock-only back ON via menu button with pure arrows: Down x4 to [Hide left pane], Enter.
        r3.send(DOWN * 4, wait=0.2)
        r3.send(ENTER, wait=0.35)
        r3.assert_not_has("Stopwatch")
        # Quit while clock-only -> persists clock_only = true.
        r3.send(b"q", wait=0.2)
        assert r3.wait_exit(timeout=3.0) == 0
        r3.assert_termios_restored()
        cfg_text = open(f"{cfg_dir}/config/clocktui/config.toml").read()
        assert "clock_only = true" in cfg_text, f"clock_only not saved:\n{cfg_text}"
    finally:
        r3.close()

    # Plain launch with no flags restores saved clock-only mode from config; Esc exits clock-only.
    r4 = PtyRunner([], rows=24, cols=90, config_dir=cfg_dir)
    try:
        r4.pump(0.5)
        r4.assert_not_has("Stopwatch")
        r4.send(b"\x1b", wait=0.2)  # Esc (raw escape byte) -> exits clock-only back to menu
        r4.assert_has("Stopwatch")
        r4.send(b"q", wait=0.2)
        assert r4.wait_exit(timeout=3.0) == 0
        print("PASS clock-only: no Back button, Space/Enter do not exit, Backspace & Esc exit, config persistence")
    finally:
        r4.close()


if __name__ == "__main__":
    if not os.path.isfile(BIN):
        raise SystemExit(f"Binary not found at {BIN} — run `cargo build --release` first.")
    with tempfile.TemporaryDirectory(prefix="clocktui-e2e-") as tmp:
        test_c1_stdout_failure_restores_termios(tmp)
        test_c2_external_signals_restore_terminal(tmp)
        test_terminal_hangup_exits_cleanly_no_cpu_spin(tmp)
        test_watchdog_forces_exit_when_stuck_in_cursor_query(tmp)
        test_inline_minimum_notice_and_clock_only(tmp)
        test_h1_h2_roundtrip_frames_and_exit_cursor(tmp)
        test_high2_prompt_row_sweep_launch_and_switch(tmp)
        test_h3_bell_fallback_when_player_fails(tmp)
        test_h4_quit_kills_audio_player_process_no_orphan(tmp)
        test_h6_horizontal_resize_preserves_scrollback_and_anchor(tmp)
        test_medium3_resize_cpr_unresponsive_and_vertical_shrink(tmp)
        test_m3_alert_with_help_and_l4_cli_flag_not_persisted(tmp)
        test_live_alarm_fires_audio_player_once_and_dedups(tmp)
        test_live_alarm_and_pure_arrow_smoke(tmp)
    print("\nALL CLOCKTUI E2E REGRESSION TESTS PASSED")
