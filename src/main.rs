mod cli;
mod config;
mod digits;
mod fsutil;
mod input;
mod sound;
mod state;
mod state_nav;
mod ui;

#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chrono::Timelike;
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::crossterm::cursor::{MoveTo, Show};
use ratatui::crossterm::style::{Attribute, ResetColor, SetAttribute};
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::crossterm::{execute, queue};
use ratatui::layout::{Position, Rect};
use ratatui::{Terminal, TerminalOptions, Viewport};

use config::Config;
use sound::{ensure_chime, test_sound_once, RingHandle};
use state::{App, Effect, UiMode};

const SIMPLE_VIEWPORT_HEIGHT: u16 = 16;
const POLL_INTERVAL_MS: i32 = 80;
const WATCHDOG_GRACE: Duration = Duration::from_millis(500);

type BackendTerm = Terminal<CrosstermBackend<io::Stdout>>;

struct SignalFlags {
    term: Arc<AtomicBool>,
    int: Arc<AtomicBool>,
    hup: Arc<AtomicBool>,
    winch: Arc<AtomicBool>,
}

impl SignalFlags {
    fn register() -> (Self, Vec<signal_hook::SigId>) {
        let flags = Self {
            term: Arc::new(AtomicBool::new(false)),
            int: Arc::new(AtomicBool::new(false)),
            hup: Arc::new(AtomicBool::new(false)),
            winch: Arc::new(AtomicBool::new(false)),
        };
        let mut ids = Vec::new();
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGWINCH};
        for (sig, flag) in [
            (SIGTERM, &flags.term),
            (SIGINT, &flags.int),
            (SIGHUP, &flags.hup),
            (SIGWINCH, &flags.winch),
        ] {
            if let Ok(id) = signal_hook::flag::register(sig, Arc::clone(flag)) {
                ids.push(id);
            }
        }
        (flags, ids)
    }

    fn exit_code(&self) -> Option<i32> {
        if self.term.load(Ordering::Relaxed) {
            Some(128 + 15)
        } else if self.int.load(Ordering::Relaxed) {
            Some(128 + 2)
        } else if self.hup.load(Ordering::Relaxed) {
            Some(128 + 1)
        } else {
            None
        }
    }

    fn take_winch(&self) -> bool {
        self.winch.swap(false, Ordering::Relaxed)
    }
}

struct TuiSession {
    terminal: BackendTerm,
    in_alternate_screen: Arc<AtomicBool>,
    /// Owned rectangle on the normal screen for Simple inline mode (None when on alternate screen).
    inline_rect: Option<Rect>,
}

fn wants_alternate_screen(app: &App) -> bool {
    app.ui_mode == UiMode::Immersive || app.fullscreen_in_simple
}

fn desired_inline_height(clock_only: bool, term_height: u16) -> u16 {
    if clock_only {
        // Compact clock-only inline box (clock + date + footer) reserving 1 prompt row above.
        return term_height.saturating_sub(1).clamp(4, 8);
    }
    // Full Simple UI box: reserve 1 row above for the shell prompt.
    term_height
        .saturating_sub(1)
        .clamp(1, SIMPLE_VIEWPORT_HEIGHT)
}

/// Clear exact screen rows via ANSI without cursor-position (`ESC[6n`) queries.
/// Resets SGR colors first so erased rows get default background, and leaves cursor at `(0, rect.y)`.
fn clear_rect_rows(rect: Rect) -> io::Result<()> {
    if rect.is_empty() {
        return Ok(());
    }
    let mut out = io::stdout();
    queue!(
        out,
        ResetColor,
        SetAttribute(Attribute::Reset),
        MoveTo(0, rect.y)
    )?;
    for y in rect.top()..rect.bottom() {
        queue!(out, MoveTo(0, y), Clear(ClearType::CurrentLine))?;
    }
    queue!(out, MoveTo(0, rect.y))?;
    out.flush()
}

/// Scroll the normal screen UP by exactly `lines` rows (pushing top lines into scrollback,
/// never erasing them in place), using newlines emitted strictly from the bottom row.
fn scroll_screen_up_from_bottom(lines: u16, term_height: u16) -> io::Result<()> {
    if lines == 0 {
        return Ok(());
    }
    let bottom_row = term_height.saturating_sub(1);
    let mut out = io::stdout();
    queue!(out, MoveTo(0, bottom_row))?;
    for _ in 0..lines {
        out.write_all(b"\n")?;
    }
    queue!(out, MoveTo(0, bottom_row))?;
    out.flush()
}

fn new_fixed_terminal(rect: Rect) -> io::Result<BackendTerm> {
    Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        TerminalOptions {
            viewport: Viewport::Fixed(rect),
        },
    )
}

fn new_fullscreen_terminal() -> io::Result<BackendTerm> {
    Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        TerminalOptions {
            viewport: Viewport::Fullscreen,
        },
    )
}

impl TuiSession {
    /// Enter terminal UI with cleanup on ANY failure so raw mode / alt screen can never leak (C1).
    fn enter(app: &mut App, flag: Arc<AtomicBool>) -> io::Result<Self> {
        enable_raw_mode()?;
        match Self::enter_inner(app, Arc::clone(&flag)) {
            Ok(session) => Ok(session),
            Err(err) => {
                emergency_cleanup(&flag);
                Err(err)
            }
        }
    }

    fn enter_inner(app: &mut App, flag: Arc<AtomicBool>) -> io::Result<Self> {
        if wants_alternate_screen(app) {
            Self::enter_fullscreen_alt(flag)
        } else {
            match Self::enter_inline_fixed(Arc::clone(&flag), app.clock_only) {
                Ok(session) => Ok(session),
                Err(_) => {
                    let session = Self::enter_fullscreen_alt(flag)?;
                    app.ui_mode = UiMode::Immersive;
                    app.fullscreen_in_simple = false;
                    app.set_status(
                        "Inline cursor query unsupported — using Immersive fullscreen",
                        Instant::now(),
                    );
                    Ok(session)
                }
            }
        }
    }

    fn enter_fullscreen_alt(flag: Arc<AtomicBool>) -> io::Result<Self> {
        execute!(
            io::stdout(),
            ResetColor,
            EnterAlternateScreen,
            Clear(ClearType::All)
        )?;
        flag.store(true, Ordering::Relaxed);
        let terminal = new_fullscreen_terminal()?;
        Ok(Self {
            terminal,
            in_alternate_screen: flag,
            inline_rect: None,
        })
    }

    /// Compute an on-screen inline rectangle starting BELOW the prompt line without ever
    /// overlapping or erasing shell prompt/history lines in place (H2 fix).
    fn compute_inline_rect(clock_only: bool) -> io::Result<Rect> {
        let (term_w, term_h) = ratatui::crossterm::terminal::size()?;
        let h = desired_inline_height(clock_only, term_h);

        {
            let mut out = io::stdout();
            write!(out, "\r\n")?;
            out.flush()?;
        }

        let mut probe = CrosstermBackend::new(io::stdout());
        let pos0 = probe.get_cursor_position()?; // exact row below prompt
        let avail = term_h.saturating_sub(pos0.y);

        let origin_y = if avail >= h {
            pos0.y.min(term_h.saturating_sub(h))
        } else {
            let missing = h - avail;
            let target_y = pos0.y.saturating_sub(missing);
            scroll_screen_up_from_bottom(missing, term_h)?;
            {
                let mut out = io::stdout();
                queue!(out, MoveTo(0, target_y))?;
                out.flush()?;
            }
            target_y.min(term_h.saturating_sub(h))
        };

        Ok(Rect::new(0, origin_y, term_w, h))
    }

    fn enter_inline_fixed(flag: Arc<AtomicBool>, clock_only: bool) -> io::Result<Self> {
        let rect = Self::compute_inline_rect(clock_only)?;
        clear_rect_rows(rect)?;
        let terminal = new_fixed_terminal(rect)?;
        Ok(Self {
            terminal,
            in_alternate_screen: flag,
            inline_rect: Some(rect),
        })
    }

    fn apply_mode(&mut self, app: &mut App) -> io::Result<()> {
        let wants_alt = wants_alternate_screen(app);
        let currently_alt = self.in_alternate_screen.load(Ordering::Relaxed);
        if wants_alt == currently_alt {
            self.handle_resize(app)?;
            return Ok(());
        }

        if wants_alt {
            if let Some(old) = self.inline_rect.take() {
                let _ = clear_rect_rows(old);
                let _ = self.terminal.set_cursor_position(Position::new(0, old.y));
            }
            let _ = self.terminal.show_cursor();
            execute!(
                io::stdout(),
                ResetColor,
                EnterAlternateScreen,
                Clear(ClearType::All)
            )?;
            self.in_alternate_screen.store(true, Ordering::Relaxed);
            self.terminal = new_fullscreen_terminal()?;
        } else {
            let _ = self.terminal.show_cursor();
            execute!(io::stdout(), LeaveAlternateScreen, ResetColor)?;
            self.in_alternate_screen.store(false, Ordering::Relaxed);
            match Self::compute_inline_rect(app.clock_only).and_then(|rect| {
                clear_rect_rows(rect)?;
                Ok((new_fixed_terminal(rect)?, rect))
            }) {
                Ok((term, rect)) => {
                    self.terminal = term;
                    self.inline_rect = Some(rect);
                }
                Err(e) => {
                    execute!(
                        io::stdout(),
                        ResetColor,
                        EnterAlternateScreen,
                        Clear(ClearType::All)
                    )?;
                    self.in_alternate_screen.store(true, Ordering::Relaxed);
                    self.terminal = new_fullscreen_terminal()?;
                    app.ui_mode = UiMode::Immersive;
                    app.fullscreen_in_simple = false;
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// Resize handling for Fixed inline viewports: never clears outside our box, never queries
    /// ESC[6n, never overlaps prompt/history on vertical shrink (scrolls into scrollback instead).
    fn handle_resize(&mut self, app: &App) -> io::Result<()> {
        if self.in_alternate_screen.load(Ordering::Relaxed) {
            self.terminal.autoresize()?;
            return Ok(());
        }
        let Some(old) = self.inline_rect else {
            return Ok(());
        };

        let (term_w, term_h) = ratatui::crossterm::terminal::size()?;
        let new_h = desired_inline_height(app.clock_only, term_h);

        let (new_y, clear_from, clear_rows) = if old.y.saturating_add(new_h) <= term_h {
            let span_bottom = old.bottom().max(old.y.saturating_add(new_h)).min(term_h);
            (old.y, old.y, span_bottom.saturating_sub(old.y).max(1))
        } else {
            let missing = old.y.saturating_add(new_h).saturating_sub(term_h);
            scroll_screen_up_from_bottom(missing, term_h)?;
            let ny = old
                .y
                .saturating_sub(missing)
                .min(term_h.saturating_sub(new_h));
            let top_clear = ny.min(old.y.saturating_sub(missing));
            (ny, top_clear, term_h.saturating_sub(top_clear))
        };

        clear_rect_rows(Rect::new(0, clear_from, term_w, clear_rows))?;
        let rect = Rect::new(0, new_y, term_w, new_h);
        self.terminal = new_fixed_terminal(rect)?;
        self.inline_rect = Some(rect);
        Ok(())
    }

    fn restore(&mut self) {
        if self.in_alternate_screen.load(Ordering::Relaxed) {
            let _ = self.terminal.show_cursor();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, ResetColor);
            self.in_alternate_screen.store(false, Ordering::Relaxed);
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), Show);
            return;
        }

        let (_, term_h) = ratatui::crossterm::terminal::size().unwrap_or((80, 24));
        let mut has_free_row_below = false;
        if let Some(rect) = self.inline_rect {
            let below_y = rect.bottom().min(term_h.saturating_sub(1));
            let _ = self.terminal.set_cursor_position(Position::new(0, below_y));
            has_free_row_below = rect.bottom() < term_h;
        }
        let _ = self.terminal.show_cursor();
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), Show);
        if has_free_row_below {
            let _ = write!(io::stdout(), "\r");
        } else {
            let _ = write!(io::stdout(), "\r\n");
        }
        let _ = io::stdout().flush();
        self.inline_rect = None;
    }
}

fn emergency_cleanup(flag: &Arc<AtomicBool>) {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), ResetColor, LeaveAlternateScreen);
    flag.store(false, Ordering::Relaxed);
    let _ = execute!(io::stdout(), Show);
}

fn install_panic_hook(alt_flag: Arc<AtomicBool>) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        emergency_cleanup(&alt_flag);
        default_hook(info);
    }));
}

/// Watchdog: if the main thread is wedged inside a blocking call (e.g. 2s cursor query on a stalled
/// terminal) and fails to exit within the grace window after a signal, force-exit cleanly via `_exit`.
fn spawn_signal_watchdog(
    signals: Arc<SignalFlags>,
    clean_exit_done: Arc<AtomicBool>,
    alt_flag: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        loop {
            if clean_exit_done.load(Ordering::Relaxed) {
                return;
            }
            if let Some(code) = signals.exit_code() {
                let start = Instant::now();
                while start.elapsed() < WATCHDOG_GRACE {
                    if clean_exit_done.load(Ordering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                if clean_exit_done.load(Ordering::Relaxed) {
                    return;
                }
                // Restore termios without touching io::stdout() mutex (main thread may be wedged in write()).
                let _ = disable_raw_mode();
                unsafe {
                    // SAFETY: fcntl/write on fd 1 with a static byte slice have no memory-safety
                    // preconditions; O_NONBLOCK ensures write never blocks even on a full pipe/tty;
                    // all errors ignored (tty may be hung up); _exit never returns and acquires no locks.
                    let cur_flags = libc::fcntl(1, libc::F_GETFL);
                    if cur_flags >= 0 {
                        libc::fcntl(1, libc::F_SETFL, cur_flags | libc::O_NONBLOCK);
                    }
                    let seq: &[u8] = if alt_flag.load(Ordering::Relaxed) {
                        b"\x1b[?1049l\x1b[?25h\x1b[0m"
                    } else {
                        b"\x1b[?25h\x1b[0m"
                    };
                    let _ = libc::write(1, seq.as_ptr() as *const libc::c_void, seq.len());
                    libc::_exit(code);
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let overrides = match cli::parse_from(args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("clocktui: {msg}");
            std::process::exit(2);
        }
    };

    if overrides.help {
        print!("{}", cli::USAGE);
        return;
    }

    if overrides.version {
        println!("clocktui {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if overrides.test_sound {
        println!("{}", test_sound_once());
        return;
    }

    let (mut cfg, cfg_invalid) = Config::load_with_status(&config::config_path());
    cfg.apply_overrides(&overrides);

    match run_app(cfg, cfg_invalid) {
        Ok(0) => {}
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("clocktui: {err}");
            std::process::exit(1);
        }
    }
}

fn run_app(cfg: Config, cfg_invalid: bool) -> io::Result<i32> {
    let alt_flag = Arc::new(AtomicBool::new(false));
    install_panic_hook(Arc::clone(&alt_flag));

    let (sig_flags, _signal_ids) = SignalFlags::register();
    let signals = Arc::new(sig_flags);

    let mut app = App::new(cfg.ui_mode, cfg.fullscreen, cfg.hour_12);
    app.clock_only = cfg.clock_only;
    if cfg_invalid {
        app.set_status(
            "Config file had invalid syntax — using defaults",
            Instant::now(),
        );
    }
    // Spawn watchdog BEFORE terminal enter so blocking startup cursor queries are also covered.
    let clean_exit_done = Arc::new(AtomicBool::new(false));
    let watchdog = spawn_signal_watchdog(
        Arc::clone(&signals),
        Arc::clone(&clean_exit_done),
        Arc::clone(&alt_flag),
    );
    let mut session = match TuiSession::enter(&mut app, Arc::clone(&alt_flag)) {
        Ok(session) => session,
        Err(err) => {
            clean_exit_done.store(true, Ordering::Relaxed);
            let _ = watchdog.join();
            return Err(err);
        }
    };

    let wav_path: Option<PathBuf> = ensure_chime().ok();
    let mut ring: Option<RingHandle> = None;

    let loop_result = event_loop(&mut app, &mut session, &wav_path, &mut ring, &signals);
    // Stand watchdog down BEFORE clean teardown so it never races session.restore().
    clean_exit_done.store(true, Ordering::Relaxed);
    let _ = watchdog.join();

    // Run all teardown and drop `session` inside catch_unwind: ratatui's `Drop for Terminal` calls
    // `eprintln!` if `show_cursor` fails, and `eprintln!` panics when stderr is a dead hung-up PTY.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(r) = ring.take() {
            r.stop(); // joins worker -> kills & reaps audio child BEFORE process exit
        }
        session.restore();
        drop(session);
    }));
    let exit_code = signals.exit_code().unwrap_or(0);
    loop_result.map(|_| exit_code)
}

fn event_loop(
    app: &mut App,
    session: &mut TuiSession,
    wav_path: &Option<PathBuf>,
    ring: &mut Option<RingHandle>,
    signals: &SignalFlags,
) -> io::Result<()> {
    // Read input from our own /dev/tty fd via poll(2): crossterm 0.29's event reader spins on EIO/EOF.
    let mut tty_input = input::TtyInput::open()?;
    let mut key_buf: Vec<u8> = Vec::with_capacity(512);

    loop {
        if signals.exit_code().is_some() {
            return Ok(());
        }

        // Coalesced SIGWINCH handling (atomic swap collapses bursts of resize signals into one).
        if signals.take_winch() {
            if let Err(e) = session.handle_resize(app) {
                app.set_status(format!("Resize redraw deferred: {e}"), Instant::now());
            }
        }

        let now = Instant::now();
        let local = chrono::Local::now();
        let tick_fx = app.tick(now, local.hour(), local.minute(), local.timestamp() / 60);
        if handle_effects(app, session, wav_path, ring, tick_fx)? {
            return Ok(());
        }

        app.inline_viewport = session.inline_rect.is_some();
        let wall = ui::WallClock {
            hour: local.hour(),
            minute: local.minute(),
            second: local.second(),
        };
        if session
            .terminal
            .draw(|frame| ui::render(frame, app, now, wall))
            .is_err()
        {
            // Screen became unwritable (e.g. terminal hangup) -> run clean shutdown and exit.
            return Ok(());
        }

        let (keys, hangup) = tty_input.poll_keys(POLL_INTERVAL_MS, &mut key_buf)?;
        if hangup {
            // Terminal window closed / SSH dropped (POLLHUP / EOF / EIO): exit promptly and cleanly.
            return Ok(());
        }
        for key in keys {
            if signals.exit_code().is_some() {
                return Ok(());
            }
            let fx = app.handle_key(key, Instant::now());
            if handle_effects(app, session, wav_path, ring, fx)? {
                return Ok(());
            }
        }
    }
}

fn persist_config(app: &App, include_ui_mode: bool, include_clock_only: bool) -> io::Result<()> {
    let mut disk_cfg = Config::load_from(&config::config_path());
    disk_cfg.hour_12 = app.hour_12;
    if include_ui_mode {
        disk_cfg.ui_mode = app.ui_mode;
    }
    if include_clock_only {
        disk_cfg.clock_only = app.clock_only;
    }
    config::save_app_config(&disk_cfg)
}

fn handle_effects(
    app: &mut App,
    session: &mut TuiSession,
    wav_path: &Option<PathBuf>,
    ring: &mut Option<RingHandle>,
    effects: Vec<Effect>,
) -> io::Result<bool> {
    for effect in effects {
        match effect {
            Effect::Quit => {
                if let Some(r) = ring.take() {
                    r.stop();
                }
                return Ok(true);
            }
            Effect::ModeChanged => match session.apply_mode(app) {
                Ok(()) => {
                    if persist_config(app, true, true).is_err() {
                        app.set_status("Note: could not write config file", Instant::now());
                    }
                }
                Err(e) => app.set_status(format!("Could not switch UI view: {e}"), Instant::now()),
            },
            Effect::SaveConfig { include_ui_mode } => {
                if persist_config(app, include_ui_mode, false).is_err() {
                    app.set_status("Note: could not write config file", Instant::now());
                }
            }
            Effect::StartRinging => {
                if let Some(r) = ring.take() {
                    r.stop();
                }
                *ring = Some(RingHandle::start(
                    wav_path.clone(),
                    app.ui_mode == UiMode::Simple,
                ));
            }
            Effect::StopRinging => {
                if let Some(r) = ring.take() {
                    r.stop();
                }
            }
        }
    }
    Ok(false)
}
