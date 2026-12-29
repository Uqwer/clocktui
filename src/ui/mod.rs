pub mod immersive;
pub mod simple;

use std::time::{Duration, Instant};

use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::digits::{block_lines, block_width};

use crate::state::{
    format_hms, format_hms_tenths, AlertKind, App, Focus, LeftEntry, MenuItem, Modal, TimerStatus,
    ALARM_ACTION_LABELS,
};

pub const IMMERSIVE_MIN_WIDTH: u16 = 72;
pub const IMMERSIVE_MIN_HEIGHT: u16 = 16;
pub const SIMPLE_MIN_WIDTH: u16 = 56;
pub const SIMPLE_MIN_HEIGHT: u16 = 14;

#[derive(Debug, Clone, Copy)]
pub struct WallClock {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub fancy: bool,
    pub accent: Color,
    pub muted: Color,
    pub ok: Color,
    pub warn: Color,
    pub danger: Color,
    pub highlight_bg: Color,
    pub highlight_fg: Color,
}

impl Theme {
    pub fn immersive() -> Self {
        Self {
            fancy: true,
            accent: Color::Cyan,
            muted: Color::DarkGray,
            ok: Color::Green,
            warn: Color::Yellow,
            danger: Color::Red,
            highlight_bg: Color::DarkGray,
            highlight_fg: Color::Cyan,
        }
    }

    pub fn simple() -> Self {
        Self {
            fancy: false,
            accent: Color::Reset,
            muted: Color::Reset,
            ok: Color::Reset,
            warn: Color::Reset,
            danger: Color::Reset,
            highlight_bg: Color::Reset,
            highlight_fg: Color::Reset,
        }
    }

    pub fn pointer(&self) -> &'static str {
        if self.fancy {
            "▸ "
        } else {
            "> "
        }
    }

    pub fn border_type(&self) -> BorderType {
        if self.fancy {
            BorderType::Rounded
        } else {
            BorderType::Plain
        }
    }

    pub fn selected_style(&self, focused: bool) -> Style {
        if !self.fancy {
            return if focused {
                Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                Style::default()
            };
        }
        if focused {
            Style::default()
                .fg(self.highlight_fg)
                .bg(self.highlight_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(self.accent)
        }
    }

    pub fn focused_border(&self, focused: bool) -> Style {
        if !self.fancy {
            Style::default()
        } else if focused {
            Style::default().fg(self.accent)
        } else {
            Style::default().fg(self.muted)
        }
    }
}

pub fn render(frame: &mut Frame, app: &App, now: Instant, clock: WallClock) {
    let area = frame.area();
    let is_simple = app.ui_mode == crate::state::UiMode::Simple;
    let theme = if is_simple {
        Theme::simple()
    } else {
        Theme::immersive()
    };

    if app.clock_only {
        if area.width < 36 || area.height < 6 {
            render_too_small(frame, area, &theme, 36, 6);
            return;
        }
        render_clock_only(frame, area, app, now, clock, &theme);
    } else {
        let (min_w, min_h) = if is_simple {
            (SIMPLE_MIN_WIDTH, SIMPLE_MIN_HEIGHT)
        } else {
            (IMMERSIVE_MIN_WIDTH, IMMERSIVE_MIN_HEIGHT)
        };
        if area.width < min_w || area.height < min_h {
            if is_simple && app.inline_viewport {
                render_too_small_label(
                    frame,
                    area,
                    &theme,
                    format!("Min {}x{} (inline)", min_w, min_h + 1),
                );
            } else {
                render_too_small(frame, area, &theme, min_w, min_h);
            }
            return;
        }

        if is_simple {
            simple::render(frame, app, now, clock, theme);
        } else {
            immersive::render(frame, app, now, clock, theme);
        }
    }

    if app.modal.is_open() {
        render_modal(frame, area, app, &theme);
    }
    if let Some(alert) = app.active_alert() {
        render_alert_banner(frame, area, alert, app.modal.is_open(), now, &theme);
    }
}

fn render_clock_only(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    _now: Instant,
    clock: WallClock,
    theme: &Theme,
) {
    // Pure centered layout: only the clock (and date) plus a single Back option — no footer clutter.
    let mut clock_lines: Vec<Line> = Vec::new();
    if theme.fancy {
        let (hour, minute, second) = (clock.hour, clock.minute, clock.second);
        let hhmm = if app.hour_12 {
            let h12 = match hour % 12 {
                0 => 12,
                other => other,
            };
            format!("{:02}:{:02}", h12, minute)
        } else {
            format!("{:02}:{:02}", hour, minute)
        };
        let fits_hms = area.width as usize >= block_width("00:00:00") + 4;
        let big_text = if fits_hms {
            format_clock(clock, app.hour_12)
        } else {
            hhmm
        };
        clock_lines.extend(block_lines(&big_text, theme.accent));
        let mut meta = Vec::new();
        if !fits_hms {
            meta.push(format!("sec {:02}", second));
        }
        if app.hour_12 {
            meta.push(if hour >= 12 {
                "PM".to_string()
            } else {
                "AM".to_string()
            });
        }
        if !meta.is_empty() {
            clock_lines.push(Line::from(Span::styled(
                meta.join("  ·  "),
                Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
            )));
        }
    } else {
        clock_lines.push(Line::from(Span::styled(
            format_clock(clock, app.hour_12),
            Style::default().add_modifier(Modifier::BOLD),
        )));
    }

    // Vertical stack: clock lines, date, spacer, Back button — all centered in the screen.
    let mut lines = clock_lines;
    lines.push(Line::from(Span::styled(
        immersive::format_date(),
        if theme.fancy {
            Style::default().fg(Color::White)
        } else {
            Style::default()
        },
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "[ Back ]",
        theme.selected_style(true),
    )));

    let content_h = lines.len() as u16;
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(content_h),
            Constraint::Min(0),
        ])
        .split(area);
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), v[1]);
}

fn render_too_small(frame: &mut Frame, area: Rect, theme: &Theme, min_w: u16, min_h: u16) {
    render_too_small_label(frame, area, theme, format!("Min {min_w}x{min_h}"));
}

fn render_too_small_label(frame: &mut Frame, area: Rect, theme: &Theme, label: String) {
    let block = Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_type(theme.border_type());
    let text = Paragraph::new(vec![Line::from("Terminal too small"), Line::from(label)])
        .block(block)
        .alignment(Alignment::Center);
    frame.render_widget(text, area);
}

pub fn format_clock(clock: WallClock, hour_12: bool) -> String {
    let (hour, minute, second) = (clock.hour, clock.minute, clock.second);
    if !hour_12 {
        return format!("{:02}:{:02}:{:02}", hour, minute, second);
    }
    let suffix = if hour >= 12 { "PM" } else { "AM" };
    let h12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{:02}:{:02}:{:02} {}", h12, minute, second, suffix)
}

pub fn format_short_time(hour: u32, minute: u32, hour_12: bool) -> String {
    if !hour_12 {
        return format!("{:02}:{:02}", hour, minute);
    }
    let suffix = if hour >= 12 { "PM" } else { "AM" };
    let h12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{}:{:02} {}", h12, minute, suffix)
}

pub fn left_menu_lines(app: &App, now: Instant, theme: &Theme) -> Vec<Line<'static>> {
    let in_menu_focus = app.focus == Focus::Menu;
    let mut lines: Vec<Line> = Vec::with_capacity(6);
    for (i, entry) in LeftEntry::ALL.iter().enumerate() {
        let Some(item) = entry.menu_item() else { break };
        let selected = app.left_index == i;
        let pointer = if selected { theme.pointer() } else { "  " };
        let badge = match item {
            MenuItem::Alarms => format!("{} on", app.alarms.iter().filter(|a| a.enabled).count()),
            MenuItem::Stopwatch => {
                if app.stopwatch.is_running() || !app.stopwatch.accumulated.is_zero() {
                    format_hms(app.stopwatch.elapsed(now))
                } else {
                    String::new()
                }
            }
            MenuItem::Timer => {
                if app.timer.is_running() || app.timer.status == TimerStatus::Paused {
                    format_hms(app.timer.remaining(now))
                } else {
                    String::new()
                }
            }
        };
        let text = if badge.is_empty() {
            format!("{}{}", pointer, item.title())
        } else {
            format!("{}{:<10} {}", pointer, item.title(), badge)
        };
        let style = theme
            .selected_style(selected && in_menu_focus)
            .add_modifier(if selected {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        lines.push(Line::from(Span::styled(text, style)));
    }

    let muted_style = Style::default()
        .fg(theme.muted)
        .add_modifier(if theme.fancy {
            Modifier::DIM
        } else {
            Modifier::empty()
        });
    lines.push(Line::from(Span::styled(
        if theme.fancy {
            "──────────────"
        } else {
            "--------------"
        },
        muted_style,
    )));

    for (i, entry) in LeftEntry::ALL
        .iter()
        .enumerate()
        .filter(|(_, e)| e.menu_item().is_none())
    {
        let selected = app.left_index == i;
        let label = match entry {
            LeftEntry::UiMode => format!("[UI: {}]", app.ui_mode.label()),
            LeftEntry::ClockOnly => "[Hide left pane]".to_string(),
            LeftEntry::Help => "[? Help]".to_string(),
            _ => continue,
        };
        let pointer = if selected { theme.pointer() } else { "  " };
        lines.push(Line::from(Span::styled(
            format!("{}{}", pointer, label),
            theme.selected_style(selected && in_menu_focus),
        )));
    }
    lines
}

pub fn timer_button_rows(app: &App) -> Vec<String> {
    let mut rows = vec![format!("[Duration: {}]", format_hms(app.timer.duration))];
    for secs in crate::state::TIMER_PRESETS_SECS {
        rows.push(format!("[Preset: {}]", format_preset(secs)));
    }
    let start_label = match app.timer.status {
        TimerStatus::Running => "Pause",
        TimerStatus::Paused => "Resume",
        TimerStatus::Done => "Restart",
        TimerStatus::Idle => "Start",
    };
    rows.push(format!("[ {} ]", start_label));
    rows.push("[ Reset ]".to_string());
    rows
}

fn format_preset(secs: u64) -> String {
    if secs.is_multiple_of(60) {
        format!("{} min", secs / 60)
    } else {
        format!("{}s", secs)
    }
}

pub fn stopwatch_button_rows() -> Vec<String> {
    vec![
        "[ Start / Pause ]".to_string(),
        "[ Reset ]".to_string(),
        "[ Lap ]".to_string(),
    ]
}

pub fn alarm_rows(app: &App) -> Vec<String> {
    let mut rows: Vec<String> = app
        .alarms
        .iter()
        .map(|a| {
            let state = if a.enabled { "ON " } else { "OFF" };
            format!(
                "[{}] {}  {}",
                state,
                format_short_time(a.hour, a.minute, app.hour_12),
                a.label
            )
        })
        .collect();
    rows.push("[ + Add Alarm ]".to_string());
    rows.push("[ Edit selected ]".to_string());
    rows
}

pub fn selectable_lines(
    rows: Vec<String>,
    selected_idx: usize,
    focus: Focus,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let focused = focus == Focus::Panel;
    rows.into_iter()
        .enumerate()
        .map(|(i, text)| {
            let is_sel = i == selected_idx;
            let prefix = if is_sel { theme.pointer() } else { "  " };
            Line::from(Span::styled(
                format!("{}{}", prefix, text),
                theme.selected_style(is_sel && focused),
            ))
        })
        .collect()
}

pub fn visible_window(len: usize, selected: usize, max_rows: usize) -> (usize, usize) {
    if max_rows == 0 || len == 0 {
        return (0, 0);
    }
    if len <= max_rows {
        return (0, len);
    }
    let half = max_rows / 2;
    let start = selected.saturating_sub(half).min(len - max_rows);
    (start, start + max_rows)
}

pub fn render_footer(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    let text = if app.active_alert().is_some() {
        let hint = if app.modal.is_open() {
            " ALERT active — Space/Esc silences (dialog stays open)"
        } else {
            " ALERT! Press Space or Enter to dismiss"
        };
        let style = if theme.fancy {
            Style::default()
                .fg(theme.danger)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        Line::from(Span::styled(hint.to_string(), style))
    } else if let Some(msg) = app.status_text(now) {
        let style = if theme.fancy {
            Style::default().fg(theme.ok).add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        };
        Line::from(Span::styled(format!(" {}", msg), style))
    } else {
        let hint = match &app.modal {
            Modal::TimerEditor { .. } | Modal::AlarmEditor { .. } => {
                " ↑↓ value · ←→ field · Enter save · Esc cancel · q quit"
            }
            Modal::AlarmActions { .. } => " ↑↓ choose · Enter select · Esc close · q quit",
            Modal::Help => " Enter / Space / Esc close help · q quit",
            Modal::None if app.focus == Focus::Menu => {
                " ↑↓ menu · Enter/→ open · Space select · q quit · ? help"
            }
            Modal::None => match app.current_menu() {
                MenuItem::Timer => " ↑↓ choose · Space start/pause · Enter apply · ← menu",
                MenuItem::Stopwatch => " ↑↓ button · Space start/pause · Enter press · ← menu",
                MenuItem::Alarms => " ↑↓ alarm · Space ON/OFF · Enter actions · ← menu",
            },
        };
        Line::from(Span::styled(
            hint.to_string(),
            Style::default().fg(if theme.fancy {
                theme.muted
            } else {
                Color::Reset
            }),
        ))
    };
    frame.render_widget(Paragraph::new(text), area);
}

fn render_alert_banner(
    frame: &mut Frame,
    area: Rect,
    alert: &crate::state::Alert,
    modal_open: bool,
    now: Instant,
    theme: &Theme,
) {
    let ringing = alert.is_ringing(now);
    let action_hint = if modal_open {
        "press Space/Esc to silence"
    } else {
        "press Space/Enter to dismiss"
    };
    let msg = match &alert.kind {
        AlertKind::TimerDone => format!("TIMER FINISHED — {action_hint}"),
        AlertKind::Alarm {
            hour,
            minute,
            label,
        } => {
            format!("ALARM {:02}:{:02} ({label}) — {action_hint}", hour, minute)
        }
    };

    let highlight = if theme.fancy && ringing {
        let ticks = now.saturating_duration_since(alert.started_at).as_millis() / 450;
        if ticks.is_multiple_of(2) {
            theme.danger
        } else {
            theme.warn
        }
    } else if theme.fancy {
        theme.accent
    } else {
        Color::Reset
    };

    let banner_height = 3.min(area.height);
    let banner_width = area.width.saturating_sub(4).min(76);
    let x = area.x + (area.width.saturating_sub(banner_width)) / 2;
    let rect = Rect::new(x, area.y, banner_width, banner_height);

    let mut block = Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_type(theme.border_type())
        .title(" Alert ");
    if theme.fancy {
        block = block.border_style(Style::default().fg(highlight));
    } else {
        block = block.style(Style::default().add_modifier(Modifier::REVERSED));
    }
    let p = Paragraph::new(Line::from(Span::styled(
        msg,
        if theme.fancy {
            Style::default().fg(highlight).add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        },
    )))
    .alignment(Alignment::Center)
    .block(block);
    frame.render_widget(Clear, rect);
    frame.render_widget(p, rect);
}

fn modal_rect(area: Rect, width: u16, height: u16, top_reserve: u16) -> Rect {
    let max_h = area.height.saturating_sub(top_reserve + 1).max(3);
    let w = width.min(area.width.saturating_sub(2)).max(10);
    let h = height.min(max_h).max(3.min(max_h));
    let avail = area.height.saturating_sub(top_reserve + 1);
    let y = area.y + top_reserve + avail.saturating_sub(h) / 2;
    Rect::new(area.x + (area.width.saturating_sub(w)) / 2, y, w, h)
}

fn render_modal(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    // Reserve top 3 rows for alert banner when one is active so they never overlap.
    let top_reserve = if app.active_alert().is_some() { 3 } else { 0 };
    match &app.modal {
        Modal::TimerEditor {
            hours,
            minutes,
            seconds,
            field,
        } => {
            let rect = modal_rect(area, 52, 9, top_reserve);
            let lines = vec![
                Line::from(Span::styled(
                    " ←→ field  ↑↓ value  Enter save  Esc cancel",
                    Style::default().fg(theme.muted),
                )),
                Line::from(""),
                time_fields_line(*hours, *minutes, *seconds, *field, true, theme),
                field_labels_line(*field, true, theme),
                Line::from(""),
                Line::from(Span::styled(
                    " [ Save & Apply ]",
                    theme.selected_style(true),
                )),
            ];
            frame.render_widget(Clear, rect);
            frame.render_widget(
                Paragraph::new(lines).block(modal_block(" Set Timer Duration ", theme)),
                rect,
            );
        }
        Modal::AlarmEditor {
            existing,
            hour,
            minute,
            field,
        } => {
            let rect = modal_rect(area, 48, 9, top_reserve);
            let btn_label = if existing.is_some() {
                " [ Save Changes ]"
            } else {
                " [ Save & Enable Alarm ]"
            };
            let lines = vec![
                Line::from(Span::styled(
                    " ←→ field  ↑↓ value  Enter save  Esc cancel",
                    Style::default().fg(theme.muted),
                )),
                Line::from(""),
                time_fields_line(*hour, *minute, 0, *field, false, theme),
                field_labels_line(*field, false, theme),
                Line::from(""),
                Line::from(Span::styled(btn_label, theme.selected_style(true))),
            ];
            let title = if existing.is_some() {
                " Edit Alarm "
            } else {
                " Add Alarm "
            };
            frame.render_widget(Clear, rect);
            frame.render_widget(Paragraph::new(lines).block(modal_block(title, theme)), rect);
        }
        Modal::AlarmActions { index, selected } => {
            let label = app
                .alarms
                .get(*index)
                .map(|a| format!(" Alarm {:02}:{:02} ", a.hour, a.minute))
                .unwrap_or_else(|| " Alarm ".to_string());
            let mut lines: Vec<Line> = ALARM_ACTION_LABELS
                .iter()
                .enumerate()
                .map(|(i, action)| {
                    let pointer = if i == *selected {
                        theme.pointer()
                    } else {
                        "  "
                    };
                    Line::from(Span::styled(
                        format!(" {}{}", pointer, action),
                        theme.selected_style(i == *selected),
                    ))
                })
                .collect();
            lines.push(Line::from(Span::styled(
                " ↑↓ choose · Enter run · Esc close",
                Style::default().fg(theme.muted),
            )));
            let desired_h = lines.len() as u16 + 2;
            let rect = modal_rect(area, 40, desired_h, top_reserve);
            frame.render_widget(Clear, rect);
            frame.render_widget(
                Paragraph::new(lines).block(modal_block(&label, theme)),
                rect,
            );
        }
        Modal::Help => {
            let lines = help_lines(theme);
            let desired_h = lines.len() as u16 + 3; // +1 pinned close row
            let rect = modal_rect(area, 68, desired_h, top_reserve);
            frame.render_widget(Clear, rect);
            let block = modal_block(" Help — Keyboard Controls ", theme);
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            if inner.height > 0 {
                // Pin the close row at the bottom so it is never clipped on small terminals.
                let body_h = inner.height.saturating_sub(1);
                let body_area = Rect::new(inner.x, inner.y, inner.width, body_h);
                frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), body_area);
                if inner.height >= 1 {
                    let close_area = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
                    frame.render_widget(
                        Paragraph::new(Line::from(Span::styled(
                            "[ Close — Enter, Space, or Esc ]",
                            theme.selected_style(true),
                        ))),
                        close_area,
                    );
                }
            }
        }
        Modal::None => {}
    }
}

fn modal_block<'a>(title: &'a str, theme: &Theme) -> Block<'a> {
    Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_type(theme.border_type())
        .title(title.to_string())
        .border_style(if theme.fancy {
            Style::default().fg(theme.accent)
        } else {
            Style::default()
        })
}

fn time_fields_line(
    h: u32,
    m: u32,
    s: u32,
    field: usize,
    with_seconds: bool,
    theme: &Theme,
) -> Line<'static> {
    let seg_style = |active: bool| -> Style {
        if active {
            theme.selected_style(true)
        } else if theme.fancy {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        }
    };
    let mut spans = vec![
        Span::raw("     "),
        Span::styled(format!("{:02}", h), seg_style(field == 0)),
        Span::styled("  :  ", Style::default().fg(theme.muted)),
        Span::styled(format!("{:02}", m), seg_style(field == 1)),
    ];
    if with_seconds {
        spans.push(Span::styled("  :  ", Style::default().fg(theme.muted)));
        spans.push(Span::styled(format!("{:02}", s), seg_style(field == 2)));
    }
    Line::from(spans)
}

fn field_labels_line(field: usize, with_seconds: bool, theme: &Theme) -> Line<'static> {
    let lbl = |text: &str, active: bool| -> Span<'static> {
        Span::styled(
            text.to_string(),
            if active {
                theme.selected_style(true)
            } else {
                Style::default().fg(theme.muted)
            },
        )
    };
    let mut spans = vec![
        Span::raw("     "),
        lbl("HR", field == 0),
        Span::raw("      "),
        lbl("MIN", field == 1),
    ];
    if with_seconds {
        spans.push(Span::raw("     "));
        spans.push(lbl("SEC", field == 2));
    }
    Line::from(spans)
}

fn help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let body = if theme.fancy {
        Style::default().fg(Color::Gray)
    } else {
        Style::default()
    };
    let rows = [
        "Arrows + Enter + Space control EVERYTHING:",
        "  ↑/↓      Move selection / change value",
        "  Enter    Open item (into panel) / press button / save",
        "  → / ←    Enter panel / back to menu (←→ switches field in editors)",
        "  Space    Timer/Stopwatch: Start/Pause · Alarms: ON/OFF",
        "  Space/Esc with alert: Silence alert (even inside dialogs)",
        "  Esc      Cancel editor without saving / close dialog",
        "  q/Ctrl+C Quit from ANY screen (always restores terminal)",
        "",
        "Buttons: [UI] switch Immersive/Simple · [Hide left pane] clock-only · [? Help]",
        "In clock-only: Space / Enter / Esc (or arrows) bring the menu back.",
        "Timers & alarms always run in background and still alert you.",
        "",
        "Optional keys: v = UI, z = clock-only, t = 12/24h, r = reset, ? = help.",
    ];
    rows.iter()
        .map(|r| Line::from(Span::styled((*r).to_string(), body)))
        .collect()
}

pub fn format_timer_big(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 3600 {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    } else {
        format_hms(d)
    }
}

pub fn format_stopwatch_big(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 3600 {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    } else {
        format_hms(d)
    }
}

pub fn format_stopwatch_text(d: Duration) -> String {
    format_hms_tenths(d)
}
