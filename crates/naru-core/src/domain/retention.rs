use chrono::{DateTime, Days, NaiveTime, TimeZone, Utc};
use chrono_tz::Asia::Seoul;

const RETENTION_DAYS: u64 = 30;

/// 휴지통·탈퇴 30일 보관 만료 경계 계산 (01-SPEC.md §2.1, §2.4):
/// - Asia/Seoul 자정을 경계로 하며, 시작일을 1일째로 산입한다.
/// - 즉 시작일(KST 날짜) + 30일의 00:00:00 KST가 되는 순간 만료된다.
pub fn retention_expires_at(started_at: DateTime<Utc>) -> DateTime<Utc> {
    let start_kst_date = started_at.with_timezone(&Seoul).date_naive();
    let expiry_kst_date = start_kst_date
        .checked_add_days(Days::new(RETENTION_DAYS))
        .expect("date overflow when computing 30-day retention");
    let expiry_naive = expiry_kst_date.and_time(NaiveTime::MIN);
    Seoul
        .from_local_datetime(&expiry_naive)
        .single()
        .expect("Asia/Seoul has no DST ambiguity")
        .with_timezone(&Utc)
}

/// 이 시각보다 앞서 보관을 시작한 행만 만료 후보로 조회한다.
pub fn expired_before(now: DateTime<Utc>) -> DateTime<Utc> {
    let first_retained = now
        .with_timezone(&Seoul)
        .date_naive()
        .checked_sub_days(Days::new(RETENTION_DAYS - 1))
        .expect("보관 대상 날짜 범위 초과");
    Seoul
        .from_local_datetime(&first_retained.and_time(NaiveTime::MIN))
        .single()
        .expect("한국 자정 변환 실패")
        .with_timezone(&Utc)
}

pub fn is_retention_expired(started_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now >= retention_expires_at(started_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn expires_at_kst_midnight_after_30_calendar_days() {
        // 2026-12-07 23:59:59 KST (= 2026-12-07 14:59:59 UTC) -> 1일째: 12/07, 30일째: 01/05
        // 만료 경계: 2027-01-06 00:00:00 KST (= 2027-01-05 15:00:00 UTC)
        let started = Utc.with_ymd_and_hms(2026, 12, 7, 14, 59, 59).unwrap();
        let before_midnight = Utc.with_ymd_and_hms(2027, 1, 5, 14, 59, 59).unwrap();
        let exact_midnight = Utc.with_ymd_and_hms(2027, 1, 5, 15, 0, 0).unwrap();

        assert!(!is_retention_expired(started, before_midnight));
        assert!(is_retention_expired(started, exact_midnight));
    }
}
