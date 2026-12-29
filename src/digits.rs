use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

const DIGIT_WIDTH: usize = 4;

fn glyph(ch: char) -> &'static [&'static str; 5] {
    match ch {
        '0' => &["████", "█  █", "█  █", "█  █", "████"],
        '1' => &["  █ ", " ██ ", "  █ ", "  █ ", " ███"],
        '2' => &["████", "   █", "████", "█   ", "████"],
        '3' => &["████", "   █", " ███", "   █", "████"],
        '4' => &["█  █", "█  █", "████", "   █", "   █"],
        '5' => &["████", "█   ", "████", "   █", "████"],
        '6' => &["████", "█   ", "████", "█  █", "████"],
        '7' => &["████", "   █", "  █ ", "  █ ", "  █ "],
        '8' => &["████", "█  █", "████", "█  █", "████"],
        '9' => &["████", "█  █", "████", "   █", "████"],
        ':' => &[" ", "█", " ", "█", " "],
        _ => &["    ", "    ", "    ", "    ", "    "],
    }
}

pub fn block_width(text: &str) -> usize {
    let mut total = 0;
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            total += 1;
        }
        total += if ch == ':' { 1 } else { DIGIT_WIDTH };
    }
    total
}

pub fn block_lines(text: &str, color: Color) -> Vec<Line<'static>> {
    let mut rows: Vec<String> = vec![String::new(); 5];
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            for row in &mut rows {
                row.push(' ');
            }
        }
        let g = glyph(ch);
        for (r, row) in rows.iter_mut().enumerate() {
            row.push_str(g[r]);
        }
    }
    rows.into_iter()
        .map(|r| Line::from(Span::styled(r, Style::default().fg(color))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_dimensions_are_exact() {
        for ch in "0123456789".chars() {
            for row in glyph(ch) {
                assert_eq!(row.chars().count(), 4, "glyph {ch} row '{row}'");
            }
        }
        for row in glyph(':') {
            assert_eq!(row.chars().count(), 1);
        }
    }

    #[test]
    fn width_and_lines_match() {
        let lines = block_lines("12:34", Color::Cyan);
        assert_eq!(lines.len(), 5);
        assert_eq!(block_width("12:34"), 21);
        for line in &lines {
            let chars: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
            assert_eq!(chars, 21);
        }
    }
}
