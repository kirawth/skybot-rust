//! Durations as people write them.

use std::time::Duration;

/// Reads text such as `10m`, `2h 30m` or `1w`.
pub fn parse(text: &str) -> Option<Duration> {
    let mut rest = text.trim();
    let mut total = 0;
    while !rest.is_empty() {
        let digits = rest.find(|char: char| !char.is_ascii_digit())?;
        let (amount, after) = rest.split_at_checked(digits)?;
        let after = after.trim_start();
        let mut chars = after.chars();
        let unit = match chars.next()?.to_ascii_lowercase() {
            'm' => 60,
            'h' => 60 * 60,
            'd' => 24 * 60 * 60,
            'w' => 7 * 24 * 60 * 60,
            _ => return None,
        };
        // Six digits are more than any command allows, and cannot overflow.
        if amount.len() > 6 {
            return None;
        }
        total += amount.parse::<u64>().ok()? * unit;
        rest = chars.as_str().trim_start();
    }
    (total > 0).then_some(Duration::from_secs(total))
}

/// Reads a duration that may not be longer than `max`.
pub fn parse_up_to(text: &str, max: Duration) -> Option<Duration> {
    parse(text).filter(|&duration| duration <= max)
}

pub const fn days(days: u64) -> Duration {
    Duration::from_secs(days * 24 * 60 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_write() {
        for (text, seconds) in [("10m", 600), ("1h 30m", 5400), (" 2D ", 172_800), ("1w2d", 777_600), ("5 m", 300)] {
            assert_eq!(parse(text), Some(Duration::from_secs(seconds)), "{text}");
        }
        for text in ["", "0m", "10", "m", "10m please", "-5m", "1.5h", "9999999m", "10µ"] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(parse_up_to("29d", days(28)), None);
    }
}
