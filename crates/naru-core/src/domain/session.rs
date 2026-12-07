use chrono::{DateTime, Duration, Utc};

pub const SESSION_IDLE_DAYS: i64 = 7;
pub const SESSION_ABSOLUTE_DAYS: i64 = 30;
pub const MAX_UPLOAD_BYTES: u64 = 1_073_741_824; // 1 GiB

/// 세션 만료 시각 = min(last_activity_at + 7일, login_started_at + 30일)
pub fn session_expires_at(
    login_started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
) -> DateTime<Utc> {
    let idle_deadline = last_activity_at + Duration::days(SESSION_IDLE_DAYS);
    let absolute_deadline = login_started_at + Duration::days(SESSION_ABSOLUTE_DAYS);
    idle_deadline.min(absolute_deadline)
}

pub fn is_session_expired(
    login_started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> bool {
    now >= session_expires_at(login_started_at, last_activity_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_on_idle_7_days_or_absolute_30_days() {
        let start = DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let active_day_2 = start + Duration::days(2);
        // 유휴 7일 -> 9일차 만료
        assert!(!is_session_expired(
            start,
            active_day_2,
            start + Duration::days(8)
        ));
        assert!(is_session_expired(
            start,
            active_day_2,
            start + Duration::days(9)
        ));

        // 28일차 활동해도 절대 30일 경계에서 만료
        let active_day_28 = start + Duration::days(28);
        assert!(!is_session_expired(
            start,
            active_day_28,
            start + Duration::days(29)
        ));
        assert!(is_session_expired(
            start,
            active_day_28,
            start + Duration::days(30)
        ));
    }
}
