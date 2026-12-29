use std::time::{Duration, Instant};

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;
use ratatui::Terminal;

use crate::state::{
    AlertKind, App, Effect, Focus, LeftEntry, MenuItem, Modal, TimerStatus, UiMode,
};
use crate::ui;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn press(app: &mut App, code: KeyCode, now: Instant) -> Vec<Effect> {
    app.handle_key(key(code), now)
}

fn wc(hour: u32, minute: u32, second: u32) -> ui::WallClock {
    ui::WallClock {
        hour,
        minute,
        second,
    }
}

fn buffer_string(terminal: &Terminal<TestBackend>) -> String {
    let buf = terminal.backend().buffer();
    let area = buf.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell((x, y)) {
                out.push_str(cell.symbol());
            }
        }
        out.push('\n');
    }
    out
}

fn go_to_menu(app: &mut App, item: MenuItem, now: Instant) {
    app.handle_key(key(KeyCode::Left), now);
    let target_idx = match item {
        MenuItem::Alarms => 0,
        MenuItem::Stopwatch => 1,
        MenuItem::Timer => 2,
    };
    while app.left_index > target_idx {
        press(app, KeyCode::Up, now);
    }
    while app.left_index < target_idx {
        press(app, KeyCode::Down, now);
    }
}

#[test]
fn timer_arrow_workflow_counts_down_and_rings_once() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);

    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Down, t0);
    assert_eq!(app.selected_menu, MenuItem::Timer);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.focus, Focus::Panel);

    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.timer.duration.as_secs(), 60);
    press(&mut app, KeyCode::Char(' '), t0);
    assert_eq!(app.timer.status, TimerStatus::Running);

    app.timer.load_duration(Duration::from_secs(2));
    press(&mut app, KeyCode::Char(' '), t0);
    let e1 = app.tick(t0 + Duration::from_secs(1), 12, 0, 100);
    assert!(e1.is_empty());
    assert_eq!(
        app.timer.remaining(t0 + Duration::from_secs(1)).as_secs(),
        1
    );

    let e2 = app.tick(t0 + Duration::from_secs(2), 12, 0, 100);
    assert_eq!(e2, vec![Effect::StartRinging]);
    assert!(app.sound_ringing);
    assert!(matches!(
        app.active_alert().map(|a| &a.kind),
        Some(AlertKind::TimerDone)
    ));
    assert_eq!(app.timer.status, TimerStatus::Done);

    let e3 = app.tick(t0 + Duration::from_secs(3), 12, 0, 100);
    assert!(
        e3.is_empty(),
        "Done alert must not re-trigger on subsequent ticks"
    );

    let e4 = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(4));
    assert_eq!(e4, vec![Effect::StopRinging]);
    assert!(app.active_alert().is_none());
    assert!(!app.sound_ringing);
}

#[test]
fn alert_ring_timeout_stops_sound_and_ui_flag_synced() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.alarms[0].enabled = true;

    app.tick(t0, 7, 0, 10);
    assert!(app.sound_ringing);
    assert!(app
        .active_alert()
        .unwrap()
        .is_ringing(t0 + Duration::from_secs(29)));

    // At 30s (still 07:00, same minute stamp) alert stops ringing once.
    let fx = app.tick(t0 + Duration::from_secs(30), 7, 0, 10);
    assert_eq!(fx, vec![Effect::StopRinging]);
    assert!(!app.sound_ringing);
    assert!(!app
        .active_alert()
        .unwrap()
        .is_ringing(t0 + Duration::from_secs(30)));

    // Further ticks in same minute do not re-emit StopRinging or re-fire alarm.
    let fx2 = app.tick(t0 + Duration::from_secs(31), 7, 0, 10);
    assert!(fx2.is_empty());
}

#[test]
fn simultaneous_alerts_are_queued_not_overwritten_or_thrashing() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    // Two alarms at 07:00 plus a timer finishing at the exact same instant.
    app.alarms.push(crate::state::Alarm::new(7, 0));
    app.alarms[0].enabled = true;
    app.alarms[1].enabled = true;
    app.timer.load_duration(Duration::from_secs(1));
    app.timer.toggle(t0);

    let fx = app.tick(t0 + Duration::from_secs(1), 7, 0, 777);
    assert_eq!(
        fx,
        vec![Effect::StartRinging],
        "exactly one StartRinging per batch (no Stop+Start churn)"
    );
    assert_eq!(app.alerts.len(), 3, "TimerDone + 2 alarms all queued");

    // First banner is TimerDone and is visible until dismissed.
    assert!(matches!(
        app.active_alert().map(|a| &a.kind),
        Some(AlertKind::TimerDone)
    ));
    let d1 = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(2));
    assert_eq!(
        d1,
        vec![Effect::StartRinging],
        "advances sound to next queued alert"
    );
    assert_eq!(app.alerts.len(), 2);
    assert!(matches!(
        app.active_alert().map(|a| &a.kind),
        Some(AlertKind::Alarm { .. })
    ));

    press(&mut app, KeyCode::Enter, t0 + Duration::from_secs(3));
    assert_eq!(app.alerts.len(), 1);
    let last = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(4));
    assert_eq!(last, vec![Effect::StopRinging]);
    assert!(app.alerts.is_empty());
    assert!(app.active_alert().is_none());
}

#[test]
fn stopwatch_pause_resume_lap_and_reset() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    go_to_menu(&mut app, MenuItem::Stopwatch, t0);
    press(&mut app, KeyCode::Enter, t0);

    press(&mut app, KeyCode::Char(' '), t0);
    assert!(app.stopwatch.is_running());
    let t1 = t0 + Duration::from_millis(2500);
    assert_eq!(app.stopwatch.elapsed(t1).as_millis(), 2500);

    press(&mut app, KeyCode::Char(' '), t1);
    assert_eq!(
        app.stopwatch
            .elapsed(t1 + Duration::from_secs(10))
            .as_millis(),
        2500
    );

    press(&mut app, KeyCode::Char(' '), t1 + Duration::from_secs(10));
    let t3 = t1 + Duration::from_secs(11);
    assert_eq!(app.stopwatch.elapsed(t3).as_millis(), 3500);

    press(&mut app, KeyCode::Down, t3);
    press(&mut app, KeyCode::Down, t3);
    press(&mut app, KeyCode::Enter, t3);
    assert_eq!(app.stopwatch.laps.len(), 1);

    press(&mut app, KeyCode::Up, t3);
    press(&mut app, KeyCode::Enter, t3);
    assert_eq!(app.stopwatch.elapsed(t3), Duration::ZERO);
    assert!(app.stopwatch.laps.is_empty());
}

#[test]
fn alarm_toggle_and_once_per_minute_dedup() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    press(&mut app, KeyCode::Enter, t0);
    assert!(!app.alarms[0].enabled);
    press(&mut app, KeyCode::Char(' '), t0);
    assert!(app.alarms[0].enabled);

    let fired = app.tick(t0, 7, 0, 5000);
    assert_eq!(fired, vec![Effect::StartRinging]);
    press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(2));
    assert!(app.active_alert().is_none());

    let again = app.tick(t0 + Duration::from_secs(20), 7, 0, 5000);
    assert!(again.is_empty());
    assert!(app.active_alert().is_none());

    let next_day = app.tick(t0 + Duration::from_secs(60), 7, 0, 6440);
    assert_eq!(next_day, vec![Effect::StartRinging]);

    press(&mut app, KeyCode::Esc, t0 + Duration::from_secs(61));
    press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(62));
    assert!(!app.alarms[0].enabled);
    assert!(app
        .tick(t0 + Duration::from_secs(120), 7, 0, 9999)
        .is_empty());
}

#[test]
fn alert_silence_works_inside_modal_without_closing_it_and_footer_accurate() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.alarms[0].enabled = true;

    go_to_menu(&mut app, MenuItem::Timer, t0);
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Enter, t0); // open timer duration editor
    assert!(matches!(app.modal, Modal::TimerEditor { .. }));

    app.tick(t0, 7, 0, 12345);
    assert!(app.active_alert().is_some());

    // Both Space AND Esc silence alert while modal stays open.
    let fx = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(1));
    assert_eq!(fx, vec![Effect::StopRinging]);
    assert!(app.active_alert().is_none());
    assert!(matches!(app.modal, Modal::TimerEditor { .. }));

    press(&mut app, KeyCode::Esc, t0 + Duration::from_secs(2));
    assert_eq!(app.modal, Modal::None);

    // Render check: banner is NOT hidden behind Help modal and footer hint is accurate.
    app.tick(t0 + Duration::from_secs(60), 7, 0, 9999);
    app.modal = Modal::Help;
    let backend = TestBackend::new(80, 24);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| ui::render(f, &app, t0 + Duration::from_secs(61), wc(7, 0, 1)))
        .unwrap();
    let text = buffer_string(&term);
    assert!(
        text.contains("ALARM 07:00"),
        "alert banner visible above Help modal on 80x24"
    );
    assert!(
        text.contains("Space/Esc silences"),
        "footer hint matches modal behavior"
    );
}

#[test]
fn menu_navigation_keeps_panel_index_valid_and_highlighted() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);

    // Select Timer row 5 (Start/Pause), back to menu, move to Stopwatch.
    go_to_menu(&mut app, MenuItem::Timer, t0);
    press(&mut app, KeyCode::Enter, t0);
    for _ in 0..5 {
        press(&mut app, KeyCode::Down, t0);
    }
    assert_eq!(app.panel_index, 5);
    press(&mut app, KeyCode::Left, t0);
    press(&mut app, KeyCode::Up, t0); // to Stopwatch

    assert_eq!(app.current_menu(), MenuItem::Stopwatch);
    assert!(
        app.panel_index < app.panel_item_count(),
        "panel_index stays in bounds"
    );
    assert_eq!(app.panel_index, 0);

    // Right enters Stopwatch at same row as Enter (row 0 = Start / Pause).
    press(&mut app, KeyCode::Right, t0);
    assert_eq!(app.focus, Focus::Panel);
    assert_eq!(app.panel_index, 0);

    // Left back, Down to Timer -> consistent with Enter.
    press(&mut app, KeyCode::Left, t0);
    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Right, t0);
    let via_right = app.panel_index;
    press(&mut app, KeyCode::Left, t0);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(
        app.panel_index, via_right,
        "Enter and Right enter at same row"
    );
}

#[test]
fn alarm_crud_details_delete_and_edit_selected_and_off_status() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    press(&mut app, KeyCode::Enter, t0); // Alarms panel

    // Add a second alarm via + Add Alarm.
    press(&mut app, KeyCode::Down, t0); // + Add row (index 1)
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Enter, t0); // save default
    assert_eq!(app.alarms.len(), 2);

    // Highlight index 1 alarm and delete it -> cursor lands on remaining alarm (index 0), not + Add.
    press(&mut app, KeyCode::Enter, t0); // actions on idx 1
    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Down, t0); // Delete
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.alarms.len(), 1);
    assert_eq!(
        app.panel_index, 0,
        "selection lands on remaining alarm, not + Add Alarm"
    );

    // [ Edit selected ] (row n+1 = 2) opens AlarmEditor directly, not AlarmActions.
    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Down, t0);
    assert_eq!(app.panel_index, 2);
    press(&mut app, KeyCode::Enter, t0);
    assert!(matches!(
        app.modal,
        Modal::AlarmEditor {
            existing: Some(0),
            ..
        }
    ));

    // Edit an OFF alarm -> status reports actual (OFF), not (ON).
    app.alarms[0].enabled = false;
    press(&mut app, KeyCode::Enter, t0); // save
    let status = app.status_text(t0).unwrap_or("").to_string();
    assert!(status.contains("(OFF)"), "honest OFF status, got: {status}");
    assert!(!app.alarms[0].enabled);
}

#[test]
fn q_quits_from_modals_and_ctrl_c_everywhere() {
    let t0 = Instant::now();
    for modal in [
        Modal::TimerEditor {
            hours: 0,
            minutes: 1,
            seconds: 0,
            field: 0,
        },
        Modal::AlarmActions {
            index: 0,
            selected: 0,
        },
        Modal::Help,
    ] {
        let mut app = App::new(UiMode::Immersive, false, false);
        app.modal = modal;
        assert_eq!(press(&mut app, KeyCode::Char('q'), t0), vec![Effect::Quit]);
        assert_eq!(app.handle_key(ctrl('c'), t0), vec![Effect::Quit]);
    }

    let mut app = App::new(UiMode::Simple, false, false);
    for ch in ['q', 'w', 't', 'v', 'r'] {
        assert!(app.handle_key(ctrl(ch), t0).is_empty());
    }
    assert_eq!(app.ui_mode, UiMode::Simple);
}

#[test]
fn cli_mode_override_does_not_persist_on_hour_toggle() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Simple, false, false);
    let fx = press(&mut app, KeyCode::Char('t'), t0);
    assert_eq!(
        fx,
        vec![Effect::SaveConfig {
            include_ui_mode: false
        }]
    );
    let fx2 = press(&mut app, KeyCode::Char('v'), t0);
    assert_eq!(fx2, vec![Effect::ModeChanged]);
    assert_eq!(app.ui_mode, UiMode::Immersive);
}

#[test]
fn backup_alarm_rings_and_shows_banner_after_earlier_banner_expired_undismissed() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.alarms[0].enabled = true;
    let fx0 = app.tick(t0, 7, 0, 1000);
    assert_eq!(fx0, vec![Effect::StartRinging]);

    // 30s pass: user sleeps through it, never dismisses 07:00 banner; sound stops at 30s.
    let fx30 = app.tick(t0 + Duration::from_secs(30), 7, 0, 1000);
    assert_eq!(fx30, vec![Effect::StopRinging]);
    assert!(!app.sound_ringing);
    assert!(matches!(
        app.active_alert().map(|a| &a.kind),
        Some(AlertKind::Alarm {
            hour: 7,
            minute: 0,
            ..
        })
    ));

    // 30 minutes later backup 07:30 alarm fires WITHOUT any dismiss key ever pressed!
    let mut backup = crate::state::Alarm::new(7, 30);
    backup.label = "Backup".to_string();
    app.alarms.push(backup);
    let fx_backup = app.tick(t0 + Duration::from_secs(1800), 7, 30, 1030);
    assert_eq!(
        fx_backup,
        vec![Effect::StartRinging],
        "backup alarm MUST sound"
    );
    assert!(app.sound_ringing);
    assert!(
        matches!(
            app.active_alert().map(|a| &a.kind),
            Some(AlertKind::Alarm { hour: 7, minute: 30, label, .. }) if label == "Backup"
        ),
        "07:30 backup banner is now shown at front"
    );
    assert_eq!(
        app.alerts.len(),
        2,
        "old 07:00 banner retained behind for reference"
    );

    // Dismissing 07:30 reveals old 07:00 reminder statically WITHOUT re-ringing old alarm.
    let d1 = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(1805));
    assert_eq!(d1, vec![Effect::StopRinging]);
    assert!(!app.sound_ringing);
    assert!(
        matches!(
            app.active_alert().map(|a| &a.kind),
            Some(AlertKind::Alarm {
                hour: 7,
                minute: 0,
                ..
            })
        ),
        "07:00 reminder banner visible after dismissing 07:30"
    );
    assert!(!app
        .active_alert()
        .unwrap()
        .is_ringing(t0 + Duration::from_secs(1805)));

    let d2 = press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(1806));
    assert!(d2.is_empty());
    assert!(app.active_alert().is_none());
}

#[test]
fn queued_alert_promotes_automatically_when_front_expires_without_keypress() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.alarms.clear();
    let mut a1 = crate::state::Alarm::new(7, 0);
    a1.label = "First".to_string();
    let mut a2 = crate::state::Alarm::new(7, 0);
    a2.label = "Second".to_string();
    app.alarms.push(a1);
    app.alarms.push(a2);

    let fx1 = app.tick(t0, 7, 0, 500);
    assert_eq!(fx1, vec![Effect::StartRinging]);
    assert_eq!(app.alerts.len(), 2);

    // At 30s with ZERO dismiss keypresses, expired front stops and second alert starts ringing!
    let fx2 = app.tick(t0 + Duration::from_secs(30), 7, 0, 500);
    assert_eq!(fx2, vec![Effect::StopRinging, Effect::StartRinging]);
    assert!(app.sound_ringing);
    assert!(
        matches!(
            app.active_alert().map(|a| &a.kind),
            Some(AlertKind::Alarm { label, .. }) if label == "Second"
        ),
        "queued 'Second' alert banner is now displayed"
    );

    let fx3 = app.tick(t0 + Duration::from_secs(60), 7, 0, 500);
    assert_eq!(fx3, vec![Effect::StopRinging]);
    assert!(!app.sound_ringing);
}

#[test]
fn full_arrow_enter_space_workflow_without_letter_keys() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);

    go_to_menu(&mut app, MenuItem::Timer, t0);
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.timer.duration.as_secs(), 60);
    press(&mut app, KeyCode::Char(' '), t0);
    assert_eq!(app.timer.status, TimerStatus::Running);

    press(&mut app, KeyCode::Left, t0);
    press(&mut app, KeyCode::Down, t0); // UI Mode button
    assert_eq!(LeftEntry::from_index(app.left_index), LeftEntry::UiMode);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.ui_mode, UiMode::Simple);
    assert_eq!(app.timer.status, TimerStatus::Running);

    go_to_menu(&mut app, MenuItem::Alarms, t0);
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Down, t0); // + Add Alarm
    press(&mut app, KeyCode::Enter, t0);
    assert!(matches!(
        app.modal,
        Modal::AlarmEditor { existing: None, .. }
    ));

    for _ in 0..5 {
        press(&mut app, KeyCode::Up, t0);
    }
    press(&mut app, KeyCode::Left, t0);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.alarms.len(), 2);
    assert!(app.alarms[1].enabled);

    press(&mut app, KeyCode::Enter, t0); // actions
    press(&mut app, KeyCode::Down, t0);
    press(&mut app, KeyCode::Down, t0); // Delete
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.alarms.len(), 1);

    press(&mut app, KeyCode::Left, t0);
    for _ in 0..5 {
        press(&mut app, KeyCode::Down, t0);
    }
    assert_eq!(LeftEntry::from_index(app.left_index), LeftEntry::Help);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.modal, Modal::Help);
    press(&mut app, KeyCode::Enter, t0);
    assert_eq!(app.modal, Modal::None);
}

#[test]
fn timer_editor_rejects_zero_duration() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    go_to_menu(&mut app, MenuItem::Timer, t0);
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Enter, t0);
    press(&mut app, KeyCode::Right, t0);
    for _ in 0..5 {
        press(&mut app, KeyCode::Down, t0);
    }
    press(&mut app, KeyCode::Enter, t0);
    assert!(matches!(app.modal, Modal::TimerEditor { .. }));
    assert!(app.status_text(t0).unwrap().contains("at least 1 second"));
}

#[test]
fn hour_format_and_alarm_time_display() {
    assert_eq!(ui::format_clock(wc(15, 4, 9), false), "15:04:09");
    assert_eq!(ui::format_clock(wc(15, 4, 9), true), "03:04:09 PM");
    assert_eq!(ui::format_clock(wc(0, 5, 0), true), "12:05:00 AM");
    assert_eq!(ui::format_short_time(13, 5, true), "1:05 PM");
}

#[test]
fn render_minimum_supported_sizes_show_all_menu_buttons_and_panel_rows() {
    let t0 = Instant::now();
    // Immersive minimum: 72x16; Simple fullscreen minimum: 56x14.
    for (mode, w, h) in [
        (UiMode::Immersive, 72, 16),
        (UiMode::Simple, 56, 14),
        (UiMode::Immersive, 80, 24),
        (UiMode::Simple, 80, 16),
    ] {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        let mut app = App::new(mode, false, mode == UiMode::Immersive);
        app.hour_12 = false;

        for entry_idx in [0usize, 1, 2] {
            app.left_index = entry_idx;
            app.selected_menu = match entry_idx {
                1 => MenuItem::Stopwatch,
                2 => MenuItem::Timer,
                _ => MenuItem::Alarms,
            };
            app.focus = Focus::Menu;
            term.draw(|f| ui::render(f, &app, t0, wc(14, 32, 7)))
                .unwrap();
            let text = buffer_string(&term);
            assert!(text.contains("Alarms"), "{mode:?} {w}x{h} Alarms visible");
            assert!(text.contains("Stopwatch"), "{mode:?} Stopwatch visible");
            assert!(text.contains("Timer"), "{mode:?} Timer visible");
            assert!(
                text.contains("[UI:"),
                "{mode:?} {w}x{h} UI Mode button visible"
            );
            assert!(
                text.contains("[? Help]"),
                "{mode:?} {w}x{h} Help button visible"
            );
            assert!(
                text.contains("[Hide left pane]"),
                "{mode:?} {w}x{h} clock-only button visible"
            );
            // Panel must render content (not just borders).
            assert!(
                text.contains("["),
                "{mode:?} panel rows visible at min size"
            );
        }
    }
}

#[test]
fn below_minimum_sizes_show_clean_too_small_not_half_menus() {
    let t0 = Instant::now();
    for (mode, w, h) in [
        (UiMode::Immersive, 70, 15),
        (UiMode::Immersive, 71, 16),
        (UiMode::Simple, 55, 14),
        (UiMode::Simple, 56, 13),
        (UiMode::Immersive, 1, 1),
    ] {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        let app = App::new(mode, false, false);
        term.draw(|f| ui::render(f, &app, t0, wc(12, 0, 0)))
            .unwrap();
        let text = buffer_string(&term);
        if w >= 20 && h >= 6 {
            assert!(
                text.contains("Terminal too small"),
                "{mode:?} {w}x{h} shows honest notice"
            );
        }
        assert!(
            !text.contains("[? Help]"),
            "no clipped/invisible buttons rendered"
        );
    }
}

#[test]
fn simple_mode_has_no_colors_and_no_alert_motion() {
    let t0 = Instant::now();
    let backend = TestBackend::new(80, 16);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut app = App::new(UiMode::Simple, false, false);
    app.alarms[0].enabled = true;
    app.tick(t0, 7, 0, 42);

    terminal
        .draw(|f| ui::render(f, &app, t0, wc(7, 0, 0)))
        .unwrap();
    let buf_a = terminal.backend().buffer().clone();
    terminal
        .draw(|f| ui::render(f, &app, t0 + Duration::from_millis(600), wc(7, 0, 0)))
        .unwrap();
    let buf_b = terminal.backend().buffer().clone();

    let area = buf_a.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let ca = buf_a.cell((x, y)).unwrap();
            let cb = buf_b.cell((x, y)).unwrap();
            assert_eq!(ca.symbol(), cb.symbol());
            assert_eq!(ca.bg, cb.bg);
            assert_eq!(ca.fg, cb.fg);
            assert_eq!(
                ca.fg,
                Color::Reset,
                "Simple mode uses no theme foreground colors"
            );
        }
    }
}

#[test]
fn inline_too_small_notice_shows_56x15_and_clock_only_fits() {
    let t0 = Instant::now();
    // Inline viewport with box height 13 (terminal height 14 reserving 1 prompt row):
    let backend = TestBackend::new(56, 13);
    let mut term = Terminal::new(backend).unwrap();
    let mut app = App::new(UiMode::Simple, false, false);
    app.inline_viewport = true;
    term.draw(|f| ui::render(f, &app, t0, wc(12, 0, 0)))
        .unwrap();
    let text = buffer_string(&term);
    assert!(
        text.contains("Min 56x15"),
        "inline notice must state 56x15, got:\n{text}"
    );
    assert!(!text.contains("Min 56x14 (inline)"));

    // Fullscreen Simple at 14x56 renders full UI cleanly.
    let backend2 = TestBackend::new(56, 14);
    let mut term2 = Terminal::new(backend2).unwrap();
    let app2 = App::new(UiMode::Simple, true, false);
    term2
        .draw(|f| ui::render(f, &app2, t0, wc(12, 0, 0)))
        .unwrap();
    let text2 = buffer_string(&term2);
    assert!(
        text2.contains("[UI: Simple]"),
        "fullscreen 56x14 renders full UI"
    );
}

#[test]
fn clock_only_hides_left_and_restores_via_keys_while_timers_alert() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.timer.load_duration(Duration::from_secs(1));
    app.timer.toggle(t0);

    // Toggle clock-only via arrow-reachable [Hide left pane] menu button (index 4).
    for _ in 0..4 {
        press(&mut app, KeyCode::Down, t0);
    }
    assert_eq!(LeftEntry::from_index(app.left_index), LeftEntry::ClockOnly);
    let fx = press(&mut app, KeyCode::Enter, t0);
    assert_eq!(fx, vec![Effect::ModeChanged]);
    assert!(app.clock_only);

    let backend = TestBackend::new(80, 10);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| ui::render(f, &app, t0, wc(14, 32, 7)))
        .unwrap();
    let text = buffer_string(&term);
    assert!(!text.contains("Stopwatch"), "menu hidden in clock-only");
    assert!(!text.contains("[Hide left pane]"), "left buttons hidden");
    assert!(
        !text.contains("[ Back ]") && !text.contains("Back"),
        "Back button must not be shown on screen in clock-only"
    );
    assert!(
        !text.contains("show menu") && !text.contains("? help") && !text.contains("q quit"),
        "footer hints hidden in clock-only"
    );

    // Verify clock is horizontally centered in the 80-col area.
    let lines_vec: Vec<&str> = text.lines().collect();
    let clock_row = lines_vec
        .iter()
        .position(|l| l.chars().any(|c| c != ' '))
        .unwrap();
    let cchars: Vec<char> = lines_vec[clock_row].chars().collect();
    let clock_first_col = cchars.iter().position(|&c| c != ' ').unwrap();
    let clock_last_col = cchars.iter().rposition(|&c| c != ' ').unwrap();
    let clock_center = (clock_first_col + clock_last_col) as f64 / 2.0;
    assert!(
        (clock_center - 40.0).abs() <= 2.0,
        "clock not horizontally centered in 80-col area: center={clock_center}"
    );

    // Timer still runs in clock-only and fires alert banner above clock-only!
    app.tick(t0 + Duration::from_secs(1), 14, 32, 100);
    term.draw(|f| ui::render(f, &app, t0 + Duration::from_secs(1), wc(14, 32, 8)))
        .unwrap();
    let alert_text = buffer_string(&term);
    assert!(
        alert_text.contains("TIMER FINISHED"),
        "alert visible in clock-only"
    );
    assert!(app.clock_only, "alert does not exit clock-only view");

    // Space dismisses the alert first (standard alert priority), still in clock-only.
    press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(2));
    assert!(app.clock_only);
    assert!(app.active_alert().is_none());

    // Back button disabled -> Space / Enter no longer exit clock-only!
    assert!(press(&mut app, KeyCode::Char(' '), t0 + Duration::from_secs(3)).is_empty());
    assert!(press(&mut app, KeyCode::Enter, t0 + Duration::from_secs(3)).is_empty());
    assert!(app.clock_only);

    // Esc exits clock-only and brings left menu back.
    let fx2 = press(&mut app, KeyCode::Esc, t0 + Duration::from_secs(4));
    assert_eq!(fx2, vec![Effect::ModeChanged]);
    assert!(!app.clock_only);
    let backend2 = TestBackend::new(80, 20);
    let mut term2 = Terminal::new(backend2).unwrap();
    term2
        .draw(|f| ui::render(f, &app, t0 + Duration::from_secs(3), wc(14, 32, 10)))
        .unwrap();
    let restored = buffer_string(&term2);
    assert!(
        restored.contains("Stopwatch"),
        "menu visible after restoring"
    );

    // Optional z shortcut toggles both ways.
    press(&mut app, KeyCode::Char('z'), t0 + Duration::from_secs(4));
    assert!(app.clock_only);
    press(&mut app, KeyCode::Char('z'), t0 + Duration::from_secs(5));
    assert!(!app.clock_only);

    // Height centering: on a tall 80x24 screen with no alert, blank rows above and below
    // the clock-only content must be balanced within 1 row, and no Back button/footer shown.
    app.clock_only = true;
    let tall_backend = TestBackend::new(80, 24);
    let mut tall_term = Terminal::new(tall_backend).unwrap();
    tall_term
        .draw(|f| ui::render(f, &app, t0, wc(14, 32, 7)))
        .unwrap();
    let tall_text = buffer_string(&tall_term);
    let tall_lines: Vec<&str> = tall_text.lines().collect();
    let first_content_row = tall_lines
        .iter()
        .position(|l| l.chars().any(|c| c != ' '))
        .expect("non-empty clock-only content");
    let last_content_row = tall_lines
        .iter()
        .rposition(|l| l.chars().any(|c| c != ' '))
        .expect("non-empty clock-only content");
    let top_blank = first_content_row;
    let bottom_blank = (tall_lines.len() - 1).saturating_sub(last_content_row);
    assert!(
        (top_blank as i32 - bottom_blank as i32).abs() <= 1,
        "height not centered: top_blank={top_blank}, bottom_blank={bottom_blank}\n{tall_text}"
    );
    assert!(
        !tall_text.contains("[ Back ]") && !tall_text.contains("q quit"),
        "only centered clock shown — no Back button or footer hints"
    );

    // Backspace exits clock-only (currently on from height test), then z toggles both ways cleanly.
    assert_eq!(
        press(&mut app, KeyCode::Backspace, t0 + Duration::from_secs(6)),
        vec![Effect::ModeChanged]
    );
    assert!(!app.clock_only);
    press(&mut app, KeyCode::Char('z'), t0 + Duration::from_secs(7));
    assert!(app.clock_only);
    press(&mut app, KeyCode::Char('z'), t0 + Duration::from_secs(8));
    assert!(!app.clock_only);
}

#[test]
fn switch_ui_mode_preserves_all_running_tools() {
    let t0 = Instant::now();
    let mut app = App::new(UiMode::Immersive, false, false);
    app.timer.toggle(t0);
    app.stopwatch.toggle(t0);
    app.alarms[0].enabled = true;

    let t1 = t0 + Duration::from_secs(5);
    for _ in 0..4 {
        let fx = app.switch_ui_mode();
        assert!(fx.contains(&Effect::ModeChanged));
    }
    assert_eq!(app.ui_mode, UiMode::Immersive);
    assert_eq!(app.timer.status, TimerStatus::Running);
    assert_eq!(app.timer.remaining(t1).as_secs(), 295);
    assert!(app.stopwatch.is_running());
    assert_eq!(app.stopwatch.elapsed(t1).as_secs(), 5);
    assert!(app.alarms[0].enabled);
}
