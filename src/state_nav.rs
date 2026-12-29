use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::state::{
    Alarm, App, Effect, Focus, LeftEntry, MenuItem, Modal, ALARM_ACTION_LABELS, TIMER_PRESETS_SECS,
};

pub const TIMER_START_PAUSE_ROW: usize = 5;

impl App {
    pub(crate) fn clamp_panel_index(&mut self) {
        let max = self.panel_item_count().saturating_sub(1);
        self.panel_index = self.panel_index.min(max);
        if self.current_menu() == MenuItem::Alarms && self.panel_index < self.alarms.len() {
            self.last_selected_alarm = self.panel_index;
        }
    }

    pub(crate) fn enter_panel(&mut self) {
        if LeftEntry::from_index(self.left_index).menu_item().is_some() {
            self.focus = Focus::Panel;
            self.clamp_panel_index();
        }
    }

    fn select_left_index(&mut self, index: usize) {
        let clamped = index.min(LeftEntry::ALL.len() - 1);
        if clamped != self.left_index {
            self.left_index = clamped;
            if let Some(menu) = LeftEntry::from_index(clamped).menu_item() {
                self.selected_menu = menu;
                // Fresh panel selection stays in-bounds for the newly displayed panel.
                self.panel_index = 0;
            }
        }
    }

    pub(crate) fn move_up(&mut self) {
        if self.focus == Focus::Menu {
            self.select_left_index(self.left_index.saturating_sub(1));
        } else {
            self.panel_index = self.panel_index.saturating_sub(1);
            self.clamp_panel_index();
        }
    }

    pub(crate) fn move_down(&mut self) {
        if self.focus == Focus::Menu {
            self.select_left_index(self.left_index + 1);
        } else {
            self.panel_index =
                (self.panel_index + 1).min(self.panel_item_count().saturating_sub(1));
            self.clamp_panel_index();
        }
    }

    pub(crate) fn reset_current_tool(&mut self) {
        match self.current_menu() {
            MenuItem::Timer => self.timer.reset(),
            MenuItem::Stopwatch => self.stopwatch.reset(),
            MenuItem::Alarms => {}
        }
    }

    pub(crate) fn activate(&mut self, now: Instant, is_enter: bool) -> Vec<Effect> {
        if self.focus == Focus::Menu {
            return self.activate_left();
        }
        self.activate_panel(now, is_enter)
    }

    fn activate_left(&mut self) -> Vec<Effect> {
        match LeftEntry::from_index(self.left_index) {
            LeftEntry::Alarms | LeftEntry::Stopwatch | LeftEntry::Timer => {
                self.selected_menu = LeftEntry::from_index(self.left_index)
                    .menu_item()
                    .unwrap_or(MenuItem::Alarms);
                self.enter_panel();
                Vec::new()
            }
            LeftEntry::UiMode => self.switch_ui_mode(),
            LeftEntry::ClockOnly => self.toggle_clock_only(),
            LeftEntry::Help => {
                self.modal = Modal::Help;
                Vec::new()
            }
        }
    }

    fn activate_panel(&mut self, now: Instant, is_enter: bool) -> Vec<Effect> {
        match self.current_menu() {
            MenuItem::Timer => self.activate_timer(now, is_enter),
            MenuItem::Stopwatch => self.activate_stopwatch(now, is_enter),
            MenuItem::Alarms => self.activate_alarms(is_enter),
        }
    }

    fn activate_timer(&mut self, now: Instant, is_enter: bool) -> Vec<Effect> {
        if !is_enter {
            self.status_msg = None;
            self.timer.toggle(now);
            return Vec::new();
        }
        match self.panel_index {
            0 => {
                let total = self.timer.duration.as_secs();
                self.modal = Modal::TimerEditor {
                    hours: ((total / 3600) % 24) as u32,
                    minutes: ((total % 3600) / 60) as u32,
                    seconds: (total % 60) as u32,
                    field: 0,
                };
            }
            1..=4 => {
                let secs = TIMER_PRESETS_SECS[self.panel_index - 1];
                self.timer.load_duration(Duration::from_secs(secs));
                self.set_status(
                    format!("Loaded {}s timer — press Space to start", secs),
                    now,
                );
            }
            TIMER_START_PAUSE_ROW => {
                self.status_msg = None;
                self.timer.toggle(now);
            }
            _ => {
                self.status_msg = None;
                self.timer.reset();
            }
        }
        Vec::new()
    }

    fn activate_stopwatch(&mut self, now: Instant, is_enter: bool) -> Vec<Effect> {
        self.status_msg = None;
        if !is_enter {
            self.stopwatch.toggle(now);
            return Vec::new();
        }
        match self.panel_index {
            0 => self.stopwatch.toggle(now),
            1 => self.stopwatch.reset(),
            _ => self.stopwatch.lap(now),
        }
        Vec::new()
    }

    fn new_alarm_modal(&self) -> Modal {
        Modal::AlarmEditor {
            existing: None,
            hour: self.local_hour.min(23),
            minute: 0,
            field: 1,
        }
    }

    fn activate_alarms(&mut self, is_enter: bool) -> Vec<Effect> {
        let n = self.alarms.len();
        if !is_enter {
            self.status_msg = None;
            if self.panel_index < n {
                self.alarms[self.panel_index].enabled = !self.alarms[self.panel_index].enabled;
            }
            return Vec::new();
        }

        if self.panel_index < n {
            self.last_selected_alarm = self.panel_index;
            self.modal = Modal::AlarmActions {
                index: self.panel_index,
                selected: 0,
            };
        } else if self.panel_index == n {
            self.modal = self.new_alarm_modal();
        } else if n > 0 {
            // `[ Edit selected ]` opens the time editor directly (matches label).
            let idx = self.last_selected_alarm.min(n - 1);
            self.modal = Modal::AlarmEditor {
                existing: Some(idx),
                hour: self.alarms[idx].hour,
                minute: self.alarms[idx].minute,
                field: 0,
            };
        } else {
            self.modal = self.new_alarm_modal();
        }
        Vec::new()
    }

    pub(crate) fn handle_modal_key(&mut self, key: KeyEvent, now: Instant) -> Vec<Effect> {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Left
                ) {
                    self.modal = Modal::None;
                } else {
                    self.modal = Modal::Help;
                }
                Vec::new()
            }
            Modal::TimerEditor {
                hours,
                minutes,
                seconds,
                field,
            } => self.modal_timer_editor(key, now, hours, minutes, seconds, field),
            Modal::AlarmEditor {
                existing,
                hour,
                minute,
                field,
            } => self.modal_alarm_editor(key, now, existing, hour, minute, field),
            Modal::AlarmActions { index, selected } => {
                self.modal_alarm_actions(key, now, index, selected)
            }
            Modal::None => Vec::new(),
        }
    }

    fn modal_timer_editor(
        &mut self,
        key: KeyEvent,
        now: Instant,
        mut hours: u32,
        mut minutes: u32,
        mut seconds: u32,
        mut field: usize,
    ) -> Vec<Effect> {
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Left => field = field.saturating_sub(1),
            KeyCode::Right => field = (field + 1).min(2),
            KeyCode::Up => match field {
                0 => hours = (hours + 1) % 24,
                1 => minutes = (minutes + 1) % 60,
                _ => seconds = (seconds + 1) % 60,
            },
            KeyCode::Down => match field {
                0 => hours = (hours + 23) % 24,
                1 => minutes = (minutes + 59) % 60,
                _ => seconds = (seconds + 59) % 60,
            },
            KeyCode::Enter => {
                let total = u64::from(hours) * 3600 + u64::from(minutes) * 60 + u64::from(seconds);
                if total == 0 {
                    self.set_status("Timer duration must be at least 1 second", now);
                    self.modal = Modal::TimerEditor {
                        hours,
                        minutes,
                        seconds,
                        field,
                    };
                    return Vec::new();
                }
                self.timer.load_duration(Duration::from_secs(total));
                self.focus = Focus::Panel;
                self.panel_index = TIMER_START_PAUSE_ROW;
                return Vec::new();
            }
            _ => {}
        }
        self.modal = Modal::TimerEditor {
            hours,
            minutes,
            seconds,
            field,
        };
        Vec::new()
    }

    fn modal_alarm_editor(
        &mut self,
        key: KeyEvent,
        now: Instant,
        existing: Option<usize>,
        mut hour: u32,
        mut minute: u32,
        mut field: usize,
    ) -> Vec<Effect> {
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Left => field = 0,
            KeyCode::Right => field = 1,
            KeyCode::Up => {
                if field == 0 {
                    hour = (hour + 1) % 24;
                } else {
                    minute = (minute + 1) % 60;
                }
            }
            KeyCode::Down => {
                if field == 0 {
                    hour = (hour + 23) % 24;
                } else {
                    minute = (minute + 59) % 60;
                }
            }
            KeyCode::Enter => {
                let target_index = match existing {
                    Some(idx) if idx < self.alarms.len() => {
                        self.alarms[idx].hour = hour;
                        self.alarms[idx].minute = minute;
                        self.alarms[idx].last_fired_stamp = None;
                        idx
                    }
                    _ => {
                        self.alarms.push(Alarm::new(hour, minute));
                        self.alarms.len() - 1
                    }
                };
                self.panel_index = target_index;
                self.last_selected_alarm = target_index;
                self.focus = Focus::Panel;
                let state = if self.alarms[target_index].enabled {
                    "ON"
                } else {
                    "OFF"
                };
                self.set_status(
                    format!("Saved alarm {:02}:{:02} ({state})", hour, minute),
                    now,
                );
                return Vec::new();
            }
            _ => {}
        }
        self.modal = Modal::AlarmEditor {
            existing,
            hour,
            minute,
            field,
        };
        Vec::new()
    }

    fn modal_alarm_actions(
        &mut self,
        key: KeyEvent,
        now: Instant,
        index: usize,
        mut selected: usize,
    ) -> Vec<Effect> {
        if index >= self.alarms.len() {
            return Vec::new();
        }
        match key.code {
            KeyCode::Esc | KeyCode::Left => return Vec::new(),
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => {
                selected = (selected + 1).min(ALARM_ACTION_LABELS.len() - 1);
            }
            KeyCode::Enter => match selected {
                0 => {
                    self.modal = Modal::AlarmEditor {
                        existing: Some(index),
                        hour: self.alarms[index].hour,
                        minute: self.alarms[index].minute,
                        field: 0,
                    };
                    return Vec::new();
                }
                1 => {
                    self.alarms[index].enabled = !self.alarms[index].enabled;
                }
                2 => {
                    self.alarms.remove(index);
                    // Land on the adjacent remaining alarm, not the + Add Alarm row.
                    self.panel_index = index.min(self.alarms.len().saturating_sub(1));
                    self.clamp_panel_index();
                    self.set_status("Deleted alarm", now);
                    return Vec::new();
                }
                _ => return Vec::new(),
            },
            _ => {}
        }
        self.modal = Modal::AlarmActions { index, selected };
        Vec::new()
    }
}
