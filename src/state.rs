use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const RING_DURATION: Duration = Duration::from_secs(30);
pub const STATUS_MESSAGE_DURATION: Duration = Duration::from_secs(4);
pub const TIMER_PRESETS_SECS: [u64; 4] = [60, 300, 600, 1500];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UiMode {
    #[default]
    Immersive,
    Simple,
}

impl UiMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Immersive => "Immersive",
            Self::Simple => "Simple",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    Alarms,
    Stopwatch,
    Timer,
}

impl MenuItem {
    pub fn title(self) -> &'static str {
        match self {
            Self::Alarms => "Alarms",
            Self::Stopwatch => "Stopwatch",
            Self::Timer => "Timer",
        }
    }
}

/// Single source of truth for the 6 arrow-selectable rows in the left menu column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftEntry {
    Alarms,
    Stopwatch,
    Timer,
    UiMode,
    ClockOnly,
    Help,
}

impl LeftEntry {
    pub const ALL: [LeftEntry; 6] = [
        LeftEntry::Alarms,
        LeftEntry::Stopwatch,
        LeftEntry::Timer,
        LeftEntry::UiMode,
        LeftEntry::ClockOnly,
        LeftEntry::Help,
    ];

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(LeftEntry::Help)
    }

    pub fn menu_item(self) -> Option<MenuItem> {
        match self {
            Self::Alarms => Some(MenuItem::Alarms),
            Self::Stopwatch => Some(MenuItem::Stopwatch),
            Self::Timer => Some(MenuItem::Timer),
            Self::UiMode | Self::ClockOnly | Self::Help => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Menu,
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerStatus {
    Idle,
    Running,
    Paused,
    Done,
}

impl TimerStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Ready",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Done => "Done!",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TimerModel {
    pub duration: Duration,
    pub remaining_base: Duration,
    pub status: TimerStatus,
    pub started_at: Option<Instant>,
}

impl TimerModel {
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            remaining_base: duration,
            status: TimerStatus::Idle,
            started_at: None,
        }
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        match (self.status, self.started_at) {
            (TimerStatus::Running, Some(start)) => self
                .remaining_base
                .saturating_sub(now.saturating_duration_since(start)),
            _ => self.remaining_base,
        }
    }

    pub fn is_running(&self) -> bool {
        self.status == TimerStatus::Running
    }

    pub fn load_duration(&mut self, duration: Duration) {
        self.duration = duration;
        self.remaining_base = duration;
        self.status = TimerStatus::Idle;
        self.started_at = None;
    }

    pub fn toggle(&mut self, now: Instant) {
        match self.status {
            TimerStatus::Running => {
                self.remaining_base = self.remaining(now);
                self.status = TimerStatus::Paused;
                self.started_at = None;
            }
            TimerStatus::Paused | TimerStatus::Idle => {
                if self.remaining_base.is_zero() {
                    self.remaining_base = self.duration;
                }
                self.status = TimerStatus::Running;
                self.started_at = Some(now);
            }
            TimerStatus::Done => {
                self.remaining_base = self.duration;
                self.status = TimerStatus::Running;
                self.started_at = Some(now);
            }
        }
    }

    pub fn reset(&mut self) {
        self.remaining_base = self.duration;
        self.status = TimerStatus::Idle;
        self.started_at = None;
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if self.status == TimerStatus::Running && self.remaining(now).is_zero() {
            self.remaining_base = Duration::ZERO;
            self.status = TimerStatus::Done;
            self.started_at = None;
            return true;
        }
        false
    }

    pub fn progress(&self, now: Instant) -> f64 {
        if self.duration.is_zero() {
            return 0.0;
        }
        let rem = self.remaining(now).as_secs_f64();
        (1.0 - rem / self.duration.as_secs_f64()).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct StopwatchModel {
    pub accumulated: Duration,
    pub started_at: Option<Instant>,
    pub laps: Vec<Duration>,
}

impl StopwatchModel {
    pub fn elapsed(&self, now: Instant) -> Duration {
        match self.started_at {
            Some(start) => self.accumulated + now.saturating_duration_since(start),
            None => self.accumulated,
        }
    }

    pub fn is_running(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn toggle(&mut self, now: Instant) {
        match self.started_at.take() {
            Some(start) => {
                self.accumulated += now.saturating_duration_since(start);
            }
            None => self.started_at = Some(now),
        }
    }

    pub fn reset(&mut self) {
        self.accumulated = Duration::ZERO;
        self.started_at = None;
        self.laps.clear();
    }

    pub fn lap(&mut self, now: Instant) {
        self.laps.push(self.elapsed(now));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alarm {
    pub hour: u32,
    pub minute: u32,
    pub label: String,
    pub enabled: bool,
    pub last_fired_stamp: Option<i64>,
}

impl Alarm {
    pub fn new(hour: u32, minute: u32) -> Self {
        Self {
            hour: hour.min(23),
            minute: minute.min(59),
            label: "Alarm".to_string(),
            enabled: true,
            last_fired_stamp: None,
        }
    }

    pub fn matches(&self, hour: u32, minute: u32, stamp: i64) -> bool {
        self.enabled
            && self.hour == hour
            && self.minute == minute
            && self.last_fired_stamp != Some(stamp)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertKind {
    TimerDone,
    Alarm {
        hour: u32,
        minute: u32,
        label: String,
    },
}

#[derive(Debug, Clone)]
pub struct Alert {
    pub kind: AlertKind,
    pub started_at: Instant,
    /// Whether this alert's sound ring window is active (or pending its turn).
    pub ringing: bool,
}

impl Alert {
    pub fn is_ringing(&self, now: Instant) -> bool {
        self.ringing && now.saturating_duration_since(self.started_at) < RING_DURATION
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    TimerEditor {
        hours: u32,
        minutes: u32,
        seconds: u32,
        field: usize,
    },
    AlarmEditor {
        existing: Option<usize>,
        hour: u32,
        minute: u32,
        field: usize,
    },
    AlarmActions {
        index: usize,
        selected: usize,
    },
    Help,
}

impl Modal {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

pub const ALARM_ACTION_LABELS: [&str; 4] = ["Edit time", "Toggle ON/OFF", "Delete", "Close"];

pub fn format_hms(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

pub fn format_hms_tenths(d: Duration) -> String {
    let total_tenths = d.as_millis() / 100;
    let secs = total_tenths / 10;
    format!(
        "{:02}:{:02}:{:02}.{}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60,
        total_tenths % 10
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Quit,
    ModeChanged,
    SaveConfig { include_ui_mode: bool },
    StartRinging,
    StopRinging,
}

pub struct App {
    pub ui_mode: UiMode,
    pub fullscreen_in_simple: bool,
    pub hour_12: bool,
    pub left_index: usize,
    pub selected_menu: MenuItem,
    pub focus: Focus,
    pub panel_index: usize,
    pub last_selected_alarm: usize,
    pub timer: TimerModel,
    pub stopwatch: StopwatchModel,
    pub alarms: Vec<Alarm>,
    pub alerts: VecDeque<Alert>,
    pub sound_ringing: bool,
    pub modal: Modal,
    pub status_msg: Option<(String, Instant)>,
    pub local_hour: u32,
    /// Set by main loop so UI knows Simple is drawn in an inline box (1 prompt row reserved above).
    pub inline_viewport: bool,
    pub clock_only: bool,
}

impl App {
    pub fn new(ui_mode: UiMode, fullscreen_in_simple: bool, hour_12: bool) -> Self {
        let mut sample = Alarm::new(7, 0);
        sample.enabled = false;
        sample.label = "Wake up".to_string();
        Self {
            ui_mode,
            fullscreen_in_simple,
            hour_12,
            left_index: 0,
            selected_menu: MenuItem::Alarms,
            focus: Focus::Menu,
            panel_index: 0,
            last_selected_alarm: 0,
            timer: TimerModel::new(Duration::from_secs(300)),
            stopwatch: StopwatchModel::default(),
            alarms: vec![sample],
            alerts: VecDeque::new(),
            sound_ringing: false,
            modal: Modal::None,
            status_msg: None,
            local_hour: 0,
            inline_viewport: false,
            clock_only: false,
        }
    }

    pub fn current_menu(&self) -> MenuItem {
        self.selected_menu
    }

    pub fn active_alert(&self) -> Option<&Alert> {
        self.alerts.front()
    }

    pub fn panel_item_count(&self) -> usize {
        match self.current_menu() {
            MenuItem::Timer => 7,
            MenuItem::Stopwatch => 3,
            MenuItem::Alarms => self.alarms.len() + 2,
        }
    }

    pub(crate) fn set_status(&mut self, msg: impl Into<String>, now: Instant) {
        self.status_msg = Some((msg.into(), now));
    }

    pub fn status_text(&self, now: Instant) -> Option<&str> {
        self.status_msg
            .as_ref()
            .filter(|(_, at)| now.saturating_duration_since(*at) < STATUS_MESSAGE_DURATION)
            .map(|(m, _)| m.as_str())
    }

    pub fn switch_ui_mode(&mut self) -> Vec<Effect> {
        self.ui_mode = match self.ui_mode {
            UiMode::Immersive => UiMode::Simple,
            UiMode::Simple => UiMode::Immersive,
        };
        vec![Effect::ModeChanged]
    }

    pub fn toggle_clock_only(&mut self) -> Vec<Effect> {
        self.clock_only = !self.clock_only;
        vec![Effect::ModeChanged]
    }

    pub fn tick(&mut self, now: Instant, hour: u32, minute: u32, stamp: i64) -> Vec<Effect> {
        self.local_hour = hour;
        let mut new_alerts: Vec<AlertKind> = Vec::new();
        if self.timer.tick(now) {
            new_alerts.push(AlertKind::TimerDone);
        }
        for alarm in &mut self.alarms {
            if alarm.matches(hour, minute, stamp) {
                alarm.last_fired_stamp = Some(stamp);
                new_alerts.push(AlertKind::Alarm {
                    hour: alarm.hour,
                    minute: alarm.minute,
                    label: alarm.label.clone(),
                });
            }
        }

        let mut effects = Vec::new();
        for kind in new_alerts {
            self.alerts.push_back(Alert {
                kind,
                started_at: now,
                ringing: true,
            });
        }

        // 1) Stop current ring if the front alert's sound window has expired.
        if self.sound_ringing {
            let expired = self
                .active_alert()
                .map(|a| !a.is_ringing(now))
                .unwrap_or(true);
            if expired {
                if let Some(front) = self.alerts.front_mut() {
                    front.ringing = false;
                }
                self.sound_ringing = false;
                effects.push(Effect::StopRinging);
            }
        }

        // 2) Promote the first alert that still wants ringing to the front and sound it.
        // Expired reminder banners stay queued behind it (never block new alarms/timers).
        if !self.sound_ringing {
            if let Some(pos) = self.alerts.iter().position(|a| a.ringing) {
                if let Some(mut next) = self.alerts.remove(pos) {
                    next.started_at = now;
                    next.ringing = true;
                    self.alerts.push_front(next);
                    self.sound_ringing = true;
                    effects.push(Effect::StartRinging);
                }
            }
        }
        effects
    }

    pub fn dismiss_alert(&mut self, now: Instant) -> Vec<Effect> {
        if self.alerts.pop_front().is_none() {
            return Vec::new();
        }
        if let Some(next) = self.alerts.front_mut() {
            if next.ringing {
                // Pending fresh alert: ring it now with a full window.
                next.started_at = now;
                self.sound_ringing = true;
                return vec![Effect::StartRinging];
            }
            // Already-expired reminder banner revealed after a newer alert: show statically, no re-ring.
            let was_ringing = self.sound_ringing;
            self.sound_ringing = false;
            if was_ringing {
                return vec![Effect::StopRinging];
            }
            return Vec::new();
        }
        let was_ringing = self.sound_ringing;
        self.sound_ringing = false;
        if was_ringing {
            vec![Effect::StopRinging]
        } else {
            Vec::new()
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent, now: Instant) -> Vec<Effect> {
        // Ctrl+C always quits; other Ctrl-modified keys are never treated as plain letters.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return if key.code == KeyCode::Char('c') || key.code == KeyCode::Char('C') {
                vec![Effect::Quit]
            } else {
                Vec::new()
            };
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return Vec::new();
        }

        // `q` quits from any screen, matching docs.
        if key.code == KeyCode::Char('q') {
            return vec![Effect::Quit];
        }

        // Alert silencing works even while an editor/help dialog is open (Space or Esc).
        if self.active_alert().is_some() {
            if key.code == KeyCode::Char(' ') || key.code == KeyCode::Esc {
                return self.dismiss_alert(now);
            }
            if !self.modal.is_open() && key.code == KeyCode::Enter {
                return self.dismiss_alert(now);
            }
            // Don't exit clock-only via Backspace while an alert banner still needs dismissing.
            if self.clock_only && key.code == KeyCode::Backspace {
                return Vec::new();
            }
        }

        if self.modal.is_open() {
            return self.handle_modal_key(key, now);
        }

        // Clock-only view: no Back button on screen — only Esc or Backspace exits back to menu
        // (plus optional z toggle). Timers/alarms keep running and can still alert above the clock.
        if self.clock_only {
            return match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('z') => self.toggle_clock_only(),
                _ => Vec::new(),
            };
        }

        match key.code {
            KeyCode::Char('z') => self.toggle_clock_only(),
            KeyCode::Char('?') => {
                self.modal = Modal::Help;
                Vec::new()
            }
            KeyCode::Char('v') => self.switch_ui_mode(),
            KeyCode::Char('t') => {
                self.hour_12 = !self.hour_12;
                vec![Effect::SaveConfig {
                    include_ui_mode: false,
                }]
            }
            KeyCode::Char('r') if self.focus == Focus::Panel => {
                self.reset_current_tool();
                Vec::new()
            }
            KeyCode::Left => {
                if self.focus == Focus::Panel {
                    self.focus = Focus::Menu;
                }
                Vec::new()
            }
            KeyCode::Right => {
                if self.focus == Focus::Menu {
                    self.enter_panel();
                }
                Vec::new()
            }
            KeyCode::Up => {
                self.move_up();
                Vec::new()
            }
            KeyCode::Down => {
                self.move_down();
                Vec::new()
            }
            KeyCode::Enter => self.activate(now, true),
            KeyCode::Char(' ') => self.activate(now, false),
            _ => Vec::new(),
        }
    }
}
