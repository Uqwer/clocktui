use crate::state::UiMode;

pub const USAGE: &str = "\
clocktui — terminal clock, alarms, stopwatch, and timer

USAGE:
    clocktui [OPTIONS]

OPTIONS:
    --ui <immersive|simple>   Choose UI mode for this launch
    --simple                  Shorthand for --ui simple
    --immersive               Shorthand for --ui immersive
    --fullscreen              Use fullscreen alternate screen even in Simple mode
    --clock-only              Start in clock-only view (centered clock + Back option; Enter/Esc goes back)
    --test-sound              Play the alert chime once and exit (no TUI)
    -V, --version             Print version and exit
    -h, --help                Print this help

CONTROLS (arrows + Enter + Space work everywhere):
    Up/Down     Move selection or change field value in editors
    Left/Right  Enter panel (->) / back to menu (<-); switch field in editors
    Enter       Open / confirm / save (dismiss alert when no dialog open)
    Space       Start/Pause timer or stopwatch, toggle alarm ON/OFF, silence alert
    Esc         Cancel editor / close dialog / silence ringing alert
    q, Ctrl+C   Quit from ANY screen (restores terminal; SIGTERM/SIGHUP also safe)
";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CliOverrides {
    pub ui_mode: Option<UiMode>,
    pub fullscreen: bool,
    pub clock_only: bool,
    pub test_sound: bool,
    pub version: bool,
    pub help: bool,
}

pub fn parse_from<I, S>(args: I) -> Result<CliOverrides, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut out = CliOverrides::default();
    let mut iter = args.into_iter().map(Into::into);

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--ui" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--ui requires a value: immersive or simple".to_string())?;
                out.ui_mode = Some(parse_ui_mode(&value)?);
            }
            "--simple" => out.ui_mode = Some(UiMode::Simple),
            "--immersive" => out.ui_mode = Some(UiMode::Immersive),
            "--fullscreen" => out.fullscreen = true,
            "--clock-only" => out.clock_only = true,
            "--test-sound" => out.test_sound = true,
            "-V" | "--version" => out.version = true,
            "-h" | "--help" => out.help = true,
            other => {
                return Err(format!(
                    "unknown argument '{other}'\n\nRun 'clocktui --help' for usage."
                ));
            }
        }
    }

    Ok(out)
}

fn parse_ui_mode(value: &str) -> Result<UiMode, String> {
    match value.to_ascii_lowercase().as_str() {
        "immersive" => Ok(UiMode::Immersive),
        "simple" => Ok(UiMode::Simple),
        _ => Err(format!(
            "invalid UI mode '{value}': expected 'immersive' or 'simple'"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_empty_overrides() {
        let parsed = parse_from(Vec::<String>::new()).unwrap();
        assert_eq!(parsed, CliOverrides::default());
    }

    #[test]
    fn parses_modes_and_flags() {
        assert_eq!(
            parse_from(["--simple"]).unwrap().ui_mode,
            Some(UiMode::Simple)
        );
        assert_eq!(
            parse_from(["--ui", "immersive"]).unwrap().ui_mode,
            Some(UiMode::Immersive)
        );
        assert_eq!(
            parse_from(["--ui", "SIMPLE"]).unwrap().ui_mode,
            Some(UiMode::Simple)
        );
        let both = parse_from(["--ui", "simple", "--fullscreen", "--test-sound"]).unwrap();
        assert_eq!(both.ui_mode, Some(UiMode::Simple));
        assert!(both.fullscreen && both.test_sound);
        assert!(parse_from(["--version"]).unwrap().version);
        assert!(parse_from(["-V"]).unwrap().version);
        assert!(!CliOverrides::default().version);
        assert!(parse_from(["--clock-only"]).unwrap().clock_only);
    }

    #[test]
    fn last_mode_flag_wins() {
        assert_eq!(
            parse_from(["--simple", "--immersive"]).unwrap().ui_mode,
            Some(UiMode::Immersive)
        );
    }

    #[test]
    fn rejects_invalid_input() {
        assert!(parse_from(["--ui"]).is_err());
        assert!(parse_from(["--ui", "fancy"]).is_err());
        assert!(parse_from(["--bogus"]).is_err());
    }
}
