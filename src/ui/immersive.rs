use std::time::Instant;

use chrono::Local;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph};
use ratatui::Frame;

use crate::digits::{block_lines, block_width};
use crate::state::{format_hms, App, Focus, MenuItem, TimerStatus};

use super::{
    alarm_rows, format_clock, format_stopwatch_big, format_stopwatch_text, format_timer_big,
    left_menu_lines, render_footer, selectable_lines, stopwatch_button_rows, timer_button_rows,
    visible_window, Theme, WallClock,
};

pub fn render(frame: &mut Frame, app: &App, now: Instant, clock: WallClock, theme: Theme) {
    let area = frame.area();
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(15), Constraint::Length(1)])
        .split(area);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(outer[0]);

    render_left(frame, cols[0], app, now, &theme);
    render_clock_pane(frame, cols[1], app, now, clock, &theme);
    render_footer(frame, outer[1], app, now, &theme);
}

fn render_left(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(9), Constraint::Min(6)])
        .split(area);

    let menu_block = Block::default()
        .title(" Menu ")
        .borders(Borders::ALL)
        .border_type(theme.border_type())
        .border_style(theme.focused_border(app.focus == Focus::Menu));
    frame.render_widget(
        Paragraph::new(left_menu_lines(app, now, theme)).block(menu_block),
        sections[0],
    );

    let title = format!(" {} ", app.current_menu().title());
    let panel_block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(theme.border_type())
        .border_style(theme.focused_border(app.focus == Focus::Panel));
    let inner = panel_block.inner(sections[1]);
    frame.render_widget(panel_block, sections[1]);

    match app.current_menu() {
        MenuItem::Timer => render_timer_panel(frame, inner, app, now, theme),
        MenuItem::Stopwatch => render_stopwatch_panel(frame, inner, app, now, theme),
        MenuItem::Alarms => render_alarms_panel(frame, inner, app, theme),
    }
}

fn render_timer_panel(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    if area.height == 0 || area.width < 10 {
        return;
    }
    let remaining = app.timer.remaining(now);
    let big_text = format_timer_big(remaining);
    let fits_big = area.height >= 10
        && area.width as usize >= block_width(&big_text) + 2
        && app.timer.duration.as_secs() < 3600;
    let status_color = match app.timer.status {
        TimerStatus::Idle => theme.accent,
        TimerStatus::Running => theme.ok,
        TimerStatus::Paused => theme.warn,
        TimerStatus::Done => theme.danger,
    };

    let (hero_h, show_gauge) = if fits_big {
        (8u16, true)
    } else {
        let compact = area.height < 7;
        let status_lines = if compact { 1u16 } else { 2u16 };
        (status_lines, false)
    };
    let hero_h = hero_h.min(area.height.saturating_sub(2).max(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(hero_h), Constraint::Min(1)])
        .split(area);

    let mut hero_lines = Vec::new();
    if fits_big {
        hero_lines.extend(block_lines(&big_text, status_color));
        hero_lines.push(Line::from(""));
        hero_lines.push(Line::from(Span::styled(
            format!(
                "{}  ·  {}% elapsed",
                app.timer.status.label(),
                (app.timer.progress(now) * 100.0).round() as u16
            ),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        )));
    } else {
        hero_lines.push(Line::from(Span::styled(
            format!("{}  {}", app.timer.status.label(), format_hms(remaining)),
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        )));
        if area.height >= 7 && hero_h >= 2 {
            hero_lines.push(Line::from(Span::styled(
                format!(
                    "Progress: {}%",
                    (app.timer.progress(now) * 100.0).round() as u16
                ),
                Style::default().fg(theme.muted),
            )));
        }
    }
    frame.render_widget(Paragraph::new(hero_lines), chunks[0]);

    let buttons_area = if show_gauge {
        let lower = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(1)])
            .split(chunks[1]);
        frame.render_widget(
            Gauge::default()
                .gauge_style(Style::default().fg(status_color))
                .ratio(app.timer.progress(now)),
            lower[0],
        );
        lower[1]
    } else {
        chunks[1]
    };

    render_windowed_rows(
        frame,
        buttons_area,
        timer_button_rows(app),
        app.panel_index,
        app.focus,
        theme,
    );
}

fn render_stopwatch_panel(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    if area.height == 0 || area.width < 10 {
        return;
    }
    let elapsed = app.stopwatch.elapsed(now);
    let big_text = format_stopwatch_big(elapsed);
    let fits_big = area.height >= 12
        && area.width as usize >= block_width(&big_text) + 2
        && elapsed.as_secs() < 3600;
    let hero_h = if fits_big { 9u16 } else { 2u16 }.min(area.height.saturating_sub(2).max(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(hero_h), Constraint::Min(1)])
        .split(area);

    let color = if app.stopwatch.is_running() {
        theme.ok
    } else {
        theme.accent
    };
    let mut hero_lines = Vec::new();
    if fits_big {
        hero_lines.extend(block_lines(&big_text, color));
    }
    hero_lines.push(Line::from(Span::styled(
        format!(
            "{} · {}",
            if app.stopwatch.is_running() {
                "Running"
            } else {
                "Stopped/Paused"
            },
            format_stopwatch_text(elapsed)
        ),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )));
    frame.render_widget(Paragraph::new(hero_lines), chunks[0]);

    let lower = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Min(0)])
        .split(chunks[1]);
    render_windowed_rows(
        frame,
        lower[0],
        stopwatch_button_rows(),
        app.panel_index,
        app.focus,
        theme,
    );

    if lower[1].height > 1 && !app.stopwatch.laps.is_empty() {
        let mut lap_lines = vec![Line::from(Span::styled(
            " Laps (latest first):",
            Style::default().fg(theme.muted),
        ))];
        for (i, lap) in app
            .stopwatch
            .laps
            .iter()
            .rev()
            .take((lower[1].height as usize).saturating_sub(1))
            .enumerate()
        {
            lap_lines.push(Line::from(format!(
                "  #{}  {}",
                app.stopwatch.laps.len() - i,
                format_stopwatch_text(*lap)
            )));
        }
        frame.render_widget(Paragraph::new(lap_lines), lower[1]);
    }
}

fn render_windowed_rows(
    frame: &mut Frame,
    area: Rect,
    rows: Vec<String>,
    panel_index: usize,
    focus: Focus,
    theme: &Theme,
) {
    let (start, end) = visible_window(rows.len(), panel_index, area.height as usize);
    let slice = rows.get(start..end).unwrap_or(&[]).to_vec();
    let lines = selectable_lines(slice, panel_index.saturating_sub(start), focus, theme);
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_alarms_panel(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if area.height == 0 {
        return;
    }
    let rows = alarm_rows(app);
    let (start, end) = visible_window(rows.len(), app.panel_index, area.height as usize);
    let slice = rows.get(start..end).unwrap_or(&[]);
    let mut lines: Vec<Line> = Vec::new();
    for (offset, text) in slice.iter().enumerate() {
        let real_idx = start + offset;
        let is_sel = real_idx == app.panel_index;
        let mut style = theme.selected_style(is_sel && app.focus == Focus::Panel);
        if !is_sel {
            style = if let Some(alarm) = app.alarms.get(real_idx) {
                Style::default().fg(if alarm.enabled { theme.ok } else { theme.muted })
            } else {
                Style::default().fg(theme.accent)
            };
        }
        let prefix = if is_sel { theme.pointer() } else { "  " };
        lines.push(Line::from(Span::styled(
            format!("{}{}", prefix, text),
            style,
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_clock_pane(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    now: Instant,
    clock: WallClock,
    theme: &Theme,
) {
    let block = Block::default()
        .title(" Clock ")
        .borders(Borders::ALL)
        .border_type(theme.border_type())
        .border_style(Style::default().fg(theme.accent));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 3 || inner.width < 8 {
        return;
    }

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
    let full_clock = format_clock(clock, app.hour_12);
    let fits_hms = inner.width as usize >= block_width("00:00:00") + 2;

    let mut lines: Vec<Line> = vec![Line::from("")];
    let big_text = if fits_hms { full_clock } else { hhmm };
    lines.extend(block_lines(&big_text, theme.accent));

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
        lines.push(Line::from(Span::styled(
            meta.join("  ·  "),
            Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format_date(),
        Style::default().fg(Color::White),
    )));
    lines.push(Line::from(Span::styled(
        format!(
            "12/24h: {}",
            if app.hour_12 { "12-hour" } else { "24-hour" }
        ),
        Style::default().fg(theme.muted),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " Status ",
        Style::default().fg(theme.muted),
    )));
    lines.push(Line::from(Span::styled(
        format!("  Timer:     {}", background_timer_text(app, now)),
        Style::default().fg(if app.timer.is_running() {
            theme.ok
        } else {
            theme.muted
        }),
    )));
    lines.push(Line::from(Span::styled(
        format!("  Stopwatch: {}", background_stopwatch_text(app, now)),
        Style::default().fg(if app.stopwatch.is_running() {
            theme.ok
        } else {
            theme.muted
        }),
    )));
    lines.push(Line::from(Span::styled(
        format!("  Alarms:    {}", background_alarms_text(app)),
        Style::default().fg(theme.muted),
    )));

    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), inner);
}

pub fn format_date() -> String {
    Local::now().format("%A, %B %e, %Y").to_string()
}

pub fn background_timer_text(app: &App, now: Instant) -> String {
    match app.timer.status {
        TimerStatus::Running => format!("{} left (running)", format_hms(app.timer.remaining(now))),
        TimerStatus::Paused => format!("{} left (paused)", format_hms(app.timer.remaining(now))),
        TimerStatus::Done => "finished!".to_string(),
        TimerStatus::Idle => format!("{} set", format_hms(app.timer.duration)),
    }
}

pub fn background_stopwatch_text(app: &App, now: Instant) -> String {
    if app.stopwatch.is_running() {
        format!("{} (running)", format_hms(app.stopwatch.elapsed(now)))
    } else if !app.stopwatch.accumulated.is_zero() {
        format!("{} (paused)", format_hms(app.stopwatch.elapsed(now)))
    } else {
        "idle".to_string()
    }
}

pub fn background_alarms_text(app: &App) -> String {
    let on: Vec<String> = app
        .alarms
        .iter()
        .filter(|a| a.enabled)
        .map(|a| format!("{:02}:{:02}", a.hour, a.minute))
        .collect();
    if on.is_empty() {
        "none enabled".to_string()
    } else {
        format!("{} ON ({})", on.len(), on.join(", "))
    }
}
