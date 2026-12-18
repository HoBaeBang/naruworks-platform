use super::*;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;

pub struct Reminder {
    pub version: Uuid,
    pub at: Option<DateTime<Utc>>,
    pub time_zone: Option<String>,
    pub due: bool,
    pub read: bool,
}

pub struct Change {
    pub version: Uuid,
    pub schedule: Option<(DateTime<Utc>, String)>,
}

pub fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_REMINDER",
        message: "시간대와 미래 시각을 확인하세요. 건너뛰거나 반복되는 시각은 선택할 수 없습니다."
            .into(),
    }
}

impl Change {
    pub fn set(version: Uuid, local: &str, time_zone: String) -> Result<Self, DomainError> {
        let zone = time_zone.parse::<Tz>().map_err(|_| invalid())?;
        let time = NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M").map_err(|_| invalid())?;
        if local.len() != 16 || time.format("%Y-%m-%dT%H:%M").to_string() != local {
            return Err(invalid());
        }
        // 현지에서 존재하지 않거나 두 번 나타나는 시각은 임의의 오프셋으로 보정하지 않는다.
        let at = zone
            .from_local_datetime(&time)
            .single()
            .ok_or_else(invalid)?
            .with_timezone(&Utc);
        Ok(Self {
            version,
            schedule: Some((at, time_zone)),
        })
    }
}
