use crate::domain::error::DomainError;

/// 표시 이름 규칙 (01-SPEC.md §2.2):
/// - 한글(가-힣)·영문(A-Z, a-z)·숫자(0-9)만 허용 (공백·특수문자·이모지 불가)
/// - 길이 가중치 합계: 한글 1자 = 2, 영문·숫자 1자 = 1
/// - 허용 범위: 2 이상 20 이하, 빈 값 불가
pub fn validate_display_name(raw: &str) -> Result<(), DomainError> {
    if raw.is_empty() {
        return Err(DomainError::Unprocessable {
            code: "INVALID_DISPLAY_NAME",
            message: "표시 이름은 비워 둘 수 없습니다.".to_string(),
        });
    }

    let mut weight: usize = 0;
    for ch in raw.chars() {
        if ('가'..='힣').contains(&ch) {
            weight += 2;
        } else if ch.is_ascii_alphanumeric() {
            weight += 1;
        } else {
            return Err(DomainError::Unprocessable {
                code: "INVALID_DISPLAY_NAME",
                message: "표시 이름은 한글, 영문, 숫자만 사용할 수 있습니다.".to_string(),
            });
        }
    }

    if !(2..=20).contains(&weight) {
        return Err(DomainError::Unprocessable {
            code: "INVALID_DISPLAY_NAME",
            message: "표시 이름 길이는 가중치 기준 2~20자여야 합니다.".to_string(),
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_display_names_pass() {
        assert!(validate_display_name("나루").is_ok()); // weight 4
        assert!(validate_display_name("가").is_ok()); // weight 2
        assert!(validate_display_name("ab").is_ok()); // weight 2
        assert!(validate_display_name("NaruWorks2026").is_ok()); // weight 13
        assert!(validate_display_name("가나다라마바사아자차").is_ok()); // weight 20
        assert!(validate_display_name("abcdefghijklmnopqrst").is_ok()); // weight 20
    }

    #[test]
    fn invalid_display_names_fail() {
        assert!(validate_display_name("").is_err());
        assert!(validate_display_name("a").is_err()); // weight 1
        assert!(validate_display_name("나루 웍스").is_err()); // space
        assert!(validate_display_name("naru_works").is_err()); // underscore
        assert!(validate_display_name("naru!").is_err()); // punctuation
        assert!(validate_display_name("가나다라마바사아자차카").is_err()); // weight 22
        assert!(validate_display_name("ㄱㄴㄷ").is_err()); // incomplete jamo
    }
}
