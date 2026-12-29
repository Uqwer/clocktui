use std::time::Instant;

use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::state::{format_hms, App, Focus, MenuItem};

use super::{
    alarm_rows, format_clock, format_stopwatch_text, immersive::background_alarms_text,
    immersive::background_stopwatch_text, immersive::background_timer_text, left_menu_lines,
    render_footer, selectable_lines, stopwatch_button_rows, timer_button_rows, visible_window,
    Theme, WallClock,
};

pub fn render(frame: &mut Frame, app: &App, now: Instant, clock: WallClock, theme: Theme) {
    let area = frame.area();
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(13), Constraint::Length(1)])
        .split(area);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(outer[0]);

    render_left(frame, cols[0], app, now, &theme);
    render_right_clock(frame, cols[1], app, now, clock, &theme);
    render_footer(frame, outer[1], app, now, &theme);

    // Absolute screen coordinates: put cursor on the footer line (area.y is non-zero for inline).
    let cursor_y = area.y + area.height.saturating_sub(1);
    frame.set_cursor_position(Position::new(area.x, cursor_y));
}

fn render_left(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    let title = format!("Menu / {} ", app.current_menu().title());
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(theme.border_type())
        .border_style(theme.focused_border(app.focus == Focus::Menu));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 10 {
        return;
    }

    // At minimum height (14 total -> inner >= 11): menu 7 + divider 1 + panel >= 3 rows.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(7.min(inner.height)),
            Constraint::Length(1.min(inner.height.saturating_sub(7))),
            Constraint::Min(3.min(inner.height.saturating_sub(8))),
        ])
        .split(inner);

    frame.render_widget(Paragraph::new(left_menu_lines(app, now, theme)), chunks[0]);
    if chunks[1].height > 0 {
        frame.render_widget(
            Paragraph::new(Line::from("--------------------------------")),
            chunks[1],
        );
    }
    if chunks[2].height == 0 {
        return;
    }

    match app.current_menu() {
        MenuItem::Timer => render_timer(frame, chunks[2], app, now, theme),
        MenuItem::Stopwatch => render_stopwatch(frame, chunks[2], app, now, theme),
        MenuItem::Alarms => render_alarms(frame, chunks[2], app, theme),
    }
}

fn render_timer(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    let h = area.height as usize;
    let pct = (app.timer.progress(now) * 100.0).round() as u16;
    let header = vec![Line::from(Span::styled(
        format!(
            "Timer: {} [{}] ({}%)",
            format_hms(app.timer.remaining(now)),
            app.timer.status.label(),
            pct
        ),
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    frame.render_widget(Paragraph::new(header), area);

    if h <= 1 {
        return;
    }
    let btn_area = Rect {
        x: area.x,
        y: area.y + 1,
        width: area.width,
        height: (h - 1) as u16,
    };
    render_windowed(frame, btn_area, timer_button_rows(app), app, theme);
}

fn render_stopwatch(frame: &mut Frame, area: Rect, app: &App, now: Instant, theme: &Theme) {
    let h = area.height as usize;
    let elapsed = app.stopwatch.elapsed(now);
    let header = vec![Line::from(Span::styled(
        format!(
            "Stopwatch: {} ({})",
            format_stopwatch_text(elapsed),
            if app.stopwatch.is_running() {
                "Running"
            } else {
                "Stopped"
            }
        ),
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    frame.render_widget(Paragraph::new(header), area);

    if h <= 1 {
        return;
    }
    let btn_area = Rect {
        x: area.x,
        y: area.y + 1,
        width: area.width,
        height: (h - 1) as u16,
    };
    render_windowed(frame, btn_area, stopwatch_button_rows(), app, theme);
}

fn render_alarms(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    render_windowed(frame, area, alarm_rows(app), app, theme);
}

fn render_windowed(frame: &mut Frame, area: Rect, rows: Vec<String>, app: &App, theme: &Theme) {
    let (start, end) = visible_window(rows.len(), app.panel_index, area.height as usize);
    let slice = rows.get(start..end).unwrap_or(&[]).to_vec();
    let lines = selectable_lines(
        slice,
        app.panel_index.saturating_sub(start),
        app.focus,
        theme,
    );
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_right_clock(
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
        .border_type(theme.border_type());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 8 {
        return;
    }

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format_clock(clock, app.hour_12),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(super::immersive::format_date()),
        Line::from(""),
        Line::from("Background:"),
        Line::from(format!("  Timer: {}", background_timer_text(app, now))),
        Line::from(format!(
            "  Stopwatch: {}",
            background_stopwatch_text(app, now)
        )),
        Line::from(format!("  Alarms: {}", background_alarms_text(app))),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}
