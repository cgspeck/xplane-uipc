use std::path::PathBuf;
use std::sync::Mutex;

pub struct CaptureConfig {
    pub path: Option<PathBuf>,
    pub max: Option<usize>,
}

impl CaptureConfig {
    pub fn none() -> Self {
        Self {
            path: None,
            max: None,
        }
    }
}

pub struct CaptureState {
    pub enabled: bool,
    pub path: PathBuf,
    pub count: usize,
    pub max: usize,
}

pub static CAPTURE_STATE: std::sync::LazyLock<Mutex<Option<CaptureState>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

/// Timestamp for a capture file name: UTC, ISO 8601 with milliseconds and
/// `-` in place of `:`, e.g. `2026-05-22T10-30-45.123Z`.
pub fn file_timestamp(at: chrono::DateTime<chrono::Utc>) -> String {
    at.format("%Y-%m-%dT%H-%M-%S.%3fZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, TimeZone};

    #[test]
    fn file_timestamp_is_utc() {
        // 21:30:45.123 at UTC+11 is 10:30:45.123 UTC.
        let local = FixedOffset::east_opt(11 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 5, 22, 21, 30, 45)
            .unwrap()
            + chrono::Duration::milliseconds(123);
        assert_eq!(
            file_timestamp(local.with_timezone(&chrono::Utc)),
            "2026-05-22T10-30-45.123Z"
        );
    }
}
