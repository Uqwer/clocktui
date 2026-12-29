use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::fsutil::atomic_write;
use crate::state::RING_DURATION;

const SAMPLE_RATE: u32 = 44_100;

#[derive(Debug, Clone)]
pub struct RingParams {
    pub ring_duration: Duration,
    pub repeat_every: Duration,
    pub cancel_poll: Duration,
    pub bell_interval_simple: Duration,
    pub bell_interval_immersive: Duration,
    /// Optional explicit PATH directory list (used by tests; None = process PATH).
    pub player_dirs: Option<Vec<PathBuf>>,
}

impl Default for RingParams {
    fn default() -> Self {
        Self {
            ring_duration: RING_DURATION,
            repeat_every: Duration::from_secs(2),
            cancel_poll: Duration::from_millis(20),
            bell_interval_simple: Duration::from_secs(5),
            bell_interval_immersive: Duration::from_secs(2),
            player_dirs: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayerSpec {
    pub program: PathBuf,
    pub args_prefix: Vec<&'static str>,
}

/// Always synthesize and atomically write a fresh chime WAV on startup so a pre-placed
/// file in a writable cache directory can never be substituted or trusted blindly.
pub fn ensure_chime() -> io::Result<PathBuf> {
    let dir = crate::config::verified_cache_dir()?;
    let path = dir.join("chime.wav");
    let bytes = build_chime_wav_bytes();
    atomic_write(&path, &bytes)?;
    Ok(path)
}

pub fn build_chime_wav_bytes() -> Vec<u8> {
    let samples = synthesize_chime_samples();
    let data_len = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in &samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

pub fn synthesize_chime_samples() -> Vec<i16> {
    let notes: [(f32, f32); 3] = [(880.0, 0.24), (1108.73, 0.24), (1318.51, 0.42)];
    let mut samples = Vec::new();
    for (freq, secs) in notes {
        let count = (SAMPLE_RATE as f32 * secs) as usize;
        for i in 0..count {
            let t = i as f32 / SAMPLE_RATE as f32;
            let progress = i as f32 / count as f32;
            let attack = (progress / 0.06).min(1.0);
            let release = ((1.0 - progress) / 0.35).min(1.0);
            let envelope = attack.min(release).max(0.0);
            let wave = (2.0 * std::f32::consts::PI * freq * t).sin()
                + 0.25 * (4.0 * std::f32::consts::PI * freq * t).sin();
            let value = wave * envelope * 0.45 * f32::from(i16::MAX);
            samples.push(value.clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16);
        }
    }
    let tail_len = samples.len() + (SAMPLE_RATE as usize) / 10;
    samples.resize(tail_len, 0);
    samples
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn find_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|d| d.join(name))
        .find(|p| is_executable_file(p))
}

pub fn find_player_in(dirs: Option<&[PathBuf]>) -> Option<PlayerSpec> {
    let owned;
    let dir_slice: &[PathBuf] = match dirs {
        Some(d) => d,
        None => {
            owned = env::var_os("PATH")
                .map(|p| env::split_paths(&p).collect::<Vec<_>>())
                .unwrap_or_default();
            &owned
        }
    };

    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[
            ("afplay", &[]),
            ("paplay", &[]),
            ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ]
    } else {
        &[
            ("paplay", &[]),
            ("pw-play", &[]),
            ("aplay", &["-q"]),
            ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
            ("play", &["-q"]),
            ("afplay", &[]),
        ]
    };

    for (name, prefix) in candidates {
        if let Some(program) = find_in_dirs(name, dir_slice) {
            return Some(PlayerSpec {
                program,
                args_prefix: prefix.to_vec(),
            });
        }
    }
    None
}

fn spawn_player(spec: &PlayerSpec, wav: &Path) -> io::Result<Child> {
    Command::new(&spec.program)
        .args(&spec.args_prefix)
        .arg(wav)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn ring_bell_stdout() {
    let mut stdout = io::stdout();
    let _ = stdout.write_all(b"\x07");
    let _ = stdout.flush();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayOutcome {
    Success,
    Failed,
    Cancelled,
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn play_child_until_done(
    child: &mut Child,
    cancel: &AtomicBool,
    deadline: Instant,
    poll: Duration,
) -> PlayOutcome {
    loop {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            kill_and_reap(child);
            return PlayOutcome::Cancelled;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return PlayOutcome::Success;
                }
                return PlayOutcome::Failed;
            }
            Ok(None) => {
                let now = Instant::now();
                let remaining = deadline.saturating_duration_since(now);
                thread::sleep(poll.min(remaining.max(Duration::from_millis(1))));
            }
            Err(_) => {
                kill_and_reap(child);
                return PlayOutcome::Failed;
            }
        }
    }
}

pub fn run_ring_loop(
    wav: Option<&Path>,
    simple: bool,
    params: &RingParams,
    cancel: &AtomicBool,
    bell: &mut dyn FnMut(),
) {
    let started = Instant::now();
    let deadline = started + params.ring_duration;
    let player = if wav.is_some() {
        find_player_in(params.player_dirs.as_deref())
    } else {
        None
    };
    let bell_interval = if simple {
        params.bell_interval_simple
    } else {
        params.bell_interval_immersive
    };
    let mut last_bell: Option<Instant> = None;

    while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
        let attempt_started = Instant::now();
        let mut played_ok = false;
        let mut cancelled = false;

        if let (Some(spec), Some(wav_path)) = (&player, wav) {
            if let Ok(mut child) = spawn_player(spec, wav_path) {
                match play_child_until_done(&mut child, cancel, deadline, params.cancel_poll) {
                    PlayOutcome::Success => played_ok = true,
                    PlayOutcome::Failed => played_ok = false,
                    PlayOutcome::Cancelled => {
                        cancelled = true;
                        played_ok = false;
                    }
                }
            }
        }

        if cancelled || cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return;
        }

        if !played_ok {
            let due = last_bell
                .map(|t| t.elapsed() >= bell_interval)
                .unwrap_or(true);
            if due {
                bell();
                last_bell = Some(Instant::now());
            }
        }

        // Space attempts by `repeat_every` measured from attempt start (prevents tight loops).
        let next_repeat = attempt_started + params.repeat_every;
        while Instant::now() < next_repeat {
            if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
                return;
            }
            let now = Instant::now();
            let wait = next_repeat
                .saturating_duration_since(now)
                .min(params.cancel_poll)
                .max(Duration::from_millis(1));
            thread::sleep(wait.min(deadline.saturating_duration_since(now)));
        }
    }
}

pub struct RingHandle {
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl RingHandle {
    pub fn start(wav: Option<PathBuf>, simple: bool) -> Self {
        Self::start_with(wav, simple, RingParams::default(), ring_bell_stdout)
    }

    pub fn start_with<F>(
        wav: Option<PathBuf>,
        simple: bool,
        params: RingParams,
        mut bell: F,
    ) -> Self
    where
        F: FnMut() + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let thread_flag = Arc::clone(&cancel);
        let worker = thread::spawn(move || {
            run_ring_loop(wav.as_deref(), simple, &params, &thread_flag, &mut bell);
        });
        Self {
            cancel,
            worker: Some(worker),
        }
    }

    /// Signal cancellation and block until the worker has killed and reaped any player child.
    pub fn stop(mut self) {
        self.join_worker();
    }

    fn join_worker(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RingHandle {
    fn drop(&mut self) {
        self.join_worker();
    }
}

pub fn test_sound_once() -> String {
    match ensure_chime() {
        Ok(wav) => match find_player_in(None) {
            Some(spec) => {
                let program_name = spec
                    .program
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "audio player".to_string());
                match spawn_player(&spec, &wav).and_then(|mut child| child.wait()) {
                    Ok(status) if status.success() => format!(
                        "Played chime via {program_name}. If you heard nothing, check system volume/mute."
                    ),
                    _ => {
                        ring_bell_stdout();
                        format!(
                            "{program_name} failed to play audio (exit error or missing audio device); rang terminal bell instead."
                        )
                    }
                }
            }
            None => {
                ring_bell_stdout();
                "No audio player found on PATH (looked for paplay, pw-play, aplay, ffplay, play). \
                 Rang terminal bell. For sound install pipewire-pulse/pulseaudio-utils (paplay) or alsa-utils (aplay)."
                    .to_string()
            }
        },
        Err(e) => format!("Could not write chime.wav: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, AtomicUsize};
    use std::time::Duration;

    static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct FakeEnv {
        dir: PathBuf,
        wav: PathBuf,
        pidfile: PathBuf,
    }

    impl Drop for FakeEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn make_fake_player(script_after_paplay: &str) -> FakeEnv {
        let n = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            env::temp_dir().join(format!("clocktui-player-test-{}-{}", std::process::id(), n));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("paplay");
        fs::write(&script, format!("#!/bin/sh\n{script_after_paplay}\n")).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();
        let wav = dir.join("test-chime.wav");
        fs::write(&wav, build_chime_wav_bytes()).unwrap();
        let pidfile = dir.join("child.pid");
        FakeEnv { dir, wav, pidfile }
    }

    fn wait_for_pid(pidfile: &Path, timeout: Duration) -> u32 {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Ok(text) = fs::read_to_string(pidfile) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    return pid;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for child pidfile");
    }

    fn pid_running(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    #[test]
    fn wav_bytes_valid() {
        let bytes = build_chime_wav_bytes();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + 44_100 * 2);
    }

    #[test]
    fn bell_rings_when_player_on_path_exits_nonzero() {
        let env = make_fake_player("exit 1");
        let params = RingParams {
            player_dirs: Some(vec![env.dir.clone()]),
            repeat_every: Duration::from_millis(120),
            ..RingParams::default()
        };
        let bells = Arc::new(AtomicUsize::new(0));
        let b2 = Arc::clone(&bells);
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = Arc::clone(&cancel);
        let wav = env.wav.clone();

        let handle = thread::spawn(move || {
            run_ring_loop(Some(&wav), false, &params, &c2, &mut || {
                b2.fetch_add(1, Ordering::Relaxed);
            });
        });
        thread::sleep(Duration::from_millis(350));
        cancel.store(true, Ordering::Relaxed);
        handle.join().unwrap();
        assert!(
            bells.load(Ordering::Relaxed) >= 1,
            "bell must ring when paplay fails"
        );
    }

    #[test]
    fn stop_joins_worker_and_kills_child_before_returning() {
        let env = make_fake_player("sleep 30");
        fs::write(
            env.dir.join("paplay"),
            format!(
                "#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n",
                env.pidfile.display()
            ),
        )
        .unwrap();

        let params = RingParams {
            player_dirs: Some(vec![env.dir.clone()]),
            ..RingParams::default()
        };
        let handle = RingHandle::start_with(Some(env.wav.clone()), false, params, || {});
        let pid = wait_for_pid(&env.pidfile, Duration::from_secs(2));
        assert!(pid_running(pid));

        handle.stop(); // blocks until child killed & reaped
        assert!(
            !pid_running(pid),
            "child player {pid} must be dead and reaped after stop()"
        );
    }

    #[test]
    fn hung_player_is_killed_at_ring_deadline_without_manual_dismiss() {
        let env = make_fake_player("sleep 30");
        fs::write(
            env.dir.join("paplay"),
            format!(
                "#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n",
                env.pidfile.display()
            ),
        )
        .unwrap();

        let params = RingParams {
            ring_duration: Duration::from_millis(300),
            player_dirs: Some(vec![env.dir.clone()]),
            ..RingParams::default()
        };
        let handle = RingHandle::start_with(Some(env.wav.clone()), false, params, || {});
        let pid = wait_for_pid(&env.pidfile, Duration::from_secs(2));
        assert!(pid_running(pid));

        // Do NOT call stop — wait for natural 300ms ring deadline.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) && pid_running(pid) {
            thread::sleep(Duration::from_millis(25));
        }
        assert!(
            !pid_running(pid),
            "hung player must be killed at ring deadline"
        );
        assert!(handle.worker.as_ref().unwrap().is_finished());
        handle.stop();
    }
}
