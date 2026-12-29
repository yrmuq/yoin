use std::time::{Duration, Instant};

pub struct Part {
    pub name: String,
    pub upstream: String,
    pub detail: String,
    pub url: String,
}

pub fn parts() -> Vec<Part> {
    include_str!("components.md")
        .lines()
        .filter_map(|line| {
            let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
            if cells.len() != 4 {
                return None;
            }
            let (upstream, url) = cells[1].strip_prefix('[')?.split_once("](")?;
            Some(Part {
                name: cells[0].replace('`', ""),
                upstream: upstream.into(),
                detail: cells[3].replace('`', ""),
                url: url.strip_suffix(')')?.into(),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct LogoTaps {
    times: std::collections::VecDeque<Instant>,
}

impl LogoTaps {
    pub fn push(&mut self, now: Instant) -> bool {
        while self
            .times
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) > Duration::from_secs(2))
        {
            self.times.pop_front();
        }
        self.times.push_back(now);
        if self.times.len() == 5 {
            self.times.clear();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_matches_the_documentation() {
        let readme = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"),
        )
        .unwrap();
        for row in include_str!("components.md").lines() {
            assert!(readme.lines().any(|line| line == row));
        }
        let rows = parts();
        assert!(rows.iter().any(|r| r.name == "iced_exwlshell"));
        assert!(rows.iter().any(|r| r.name == "Breeze icons"));
        assert!(rows.iter().all(|r| r.url.starts_with("https://")));
    }

    #[test]
    fn five_taps_after_one_early_tap_still_count() {
        let mut taps = LogoTaps::default();
        let now = Instant::now();
        for ms in [0, 1500, 1650, 1800, 2150, 2250] {
            assert_eq!(taps.push(now + Duration::from_millis(ms)), ms == 2250);
        }
    }

    #[test]
    fn five_quick_logo_taps_toggle_and_a_pause_restarts_the_count() {
        let start = Instant::now();
        let mut taps = LogoTaps::default();
        assert!(!taps.push(start));
        for step in 0..4 {
            assert!(!taps.push(start + Duration::from_millis(2500 + step * 200)));
        }
        assert!(taps.push(start + Duration::from_millis(3300)));
        assert!(!taps.push(start + Duration::from_millis(3500)));
    }
}
