//! View renderers. Day and Week share the timeline column renderer in
//! [`timeline`]; Month and Year are grid views.

pub mod day;
pub mod month;
pub mod timeline;
pub mod week;
pub mod year;

pub use day::render_day_view;
pub use month::render_month_view;
pub use week::render_week_view;
pub use year::render_year_view;

use super::app::App;
use ratatui::style::Color;

/// Parses a config color: a named terminal color or `#rrggbb`.
pub fn parse_color(name: &str) -> Color {
    let name = name.trim();
    if let Some(hex) = name.strip_prefix('#')
        && hex.len() >= 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[0..2], 16),
            u8::from_str_radix(&hex[2..4], 16),
            u8::from_str_radix(&hex[4..6], 16),
        )
    {
        return Color::Rgb(r, g, b);
    }
    match name.to_ascii_lowercase().as_str() {
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" | "purple" => Color::Magenta,
        "cyan" => Color::Cyan,
        "white" => Color::White,
        "gray" | "grey" => Color::Gray,
        "lightred" => Color::LightRed,
        "lightgreen" => Color::LightGreen,
        "lightyellow" => Color::LightYellow,
        "lightblue" => Color::LightBlue,
        "lightmagenta" => Color::LightMagenta,
        "lightcyan" => Color::LightCyan,
        _ => Color::Cyan,
    }
}

/// Display color of a calendar.
pub fn calendar_color(app: &App, calendar_id: &str) -> Color {
    app.store
        .config
        .calendar(calendar_id)
        .map_or(Color::Cyan, |c| parse_color(&c.color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#ff8800"), Color::Rgb(255, 136, 0));
        assert_eq!(parse_color("#FF8800FF"), Color::Rgb(255, 136, 0));
        assert_eq!(parse_color("Magenta"), Color::Magenta);
        assert_eq!(parse_color("#zz0000"), Color::Cyan);
    }
}
