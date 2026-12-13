use super::{TextRange, invalid};
#[path = "docs_replace.rs"]
mod replace;
use crate::domain::error::DomainError;
pub use replace::Replacement;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InlineMark {
    pub start: i32,
    pub end: i32,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl InlineMark {
    fn is_mention(&self) -> bool {
        matches!(self.kind.as_str(), "date" | "page")
    }
}

fn clean(mut marks: Vec<InlineMark>) -> Vec<InlineMark> {
    marks.retain(|m| m.start < m.end);
    marks.sort_by(|a, b| (&a.kind, a.start).cmp(&(&b.kind, b.start)));
    let mut result: Vec<InlineMark> = Vec::new();
    for m in marks {
        if let Some(prev) = result.last_mut()
            && !m.is_mention()
            && prev.kind == m.kind
            && prev.value == m.value
            && prev.end == m.start
        {
            prev.end = m.end;
            continue;
        }
        result.push(m);
    }
    result
}

fn validate_value(mark: &mut InlineMark, remove: bool) -> Result<(), DomainError> {
    match (mark.kind.as_str(), mark.value.as_deref(), remove) {
        ("bold" | "italic" | "underline" | "strike" | "code", None, _) => (),
        ("link" | "color" | "highlight" | "date" | "page", None, true) => (),
        ("color" | "highlight", Some("blue" | "red" | "green" | "amber"), false) => (),
        ("link", Some(value), false) => {
            if value.len() > 2048 || value.chars().any(char::is_control) {
                return Err(invalid());
            }
            let url = url::Url::parse(value).map_err(|_| invalid())?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.as_str().len() > 2048
            {
                return Err(invalid());
            }
            mark.value = Some(url.into());
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

// 제목 전체에 하나의 링크를 적용해 복제·이력·내보내기에서 같은 구조를 사용한다.
pub fn bookmark(title: String, url: String) -> Result<(String, Vec<InlineMark>), DomainError> {
    if title.chars().any(char::is_control) || url.chars().any(char::is_control) {
        return Err(invalid());
    }
    let title = title.trim().to_owned();
    let url = url.trim();
    if title.is_empty()
        || title.chars().count() > 300
        || !url.split_once("://").is_some_and(|(scheme, rest)| {
            matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
                && !rest.is_empty()
                && !rest.starts_with(['/', '?', '#'])
        })
        || url.contains('\\')
    {
        return Err(invalid());
    }
    let mut link = InlineMark {
        start: 0,
        end: title.encode_utf16().count() as i32,
        kind: "link".into(),
        value: Some(url.to_owned()),
    };
    validate_value(&mut link, false)?;
    Ok((title, vec![link]))
}

// 클립보드 서식은 삽입 문자열을 기준으로 한다. 주변 링크와 색이 붙여넣은 내용으로 번지지 않게 경계를 자른다.
pub fn paste(
    body: String,
    marks: Vec<InlineMark>,
    range: TextRange,
    text: &str,
    mut incoming: Vec<InlineMark>,
) -> Result<(String, Vec<InlineMark>), DomainError> {
    if text.is_empty() || text.contains(['\0', '\r']) || incoming.len() > 512 {
        return Err(invalid());
    }
    let body = range.splice(body, text)?;
    // 여러 서식이 같은 문자열을 공유하므로 UTF-16 경계는 한 번만 계산한다.
    let mut boundary = vec![true];
    for c in text.chars() {
        if c.len_utf16() == 2 {
            boundary.push(false);
        }
        boundary.push(true);
    }
    let valid = |pos: i32| boundary.get(pos as usize) == Some(&true);
    incoming.sort_by(|a, b| (&a.kind, a.start).cmp(&(&b.kind, b.start)));
    if incoming
        .windows(2)
        .any(|pair| pair[0].kind == pair[1].kind && pair[0].end > pair[1].start)
    {
        return Err(invalid());
    }
    for mark in &mut incoming {
        if mark.start >= mark.end || !valid(mark.start) || !valid(mark.end) {
            return Err(invalid());
        }
        validate_value(mark, false)?;
        mark.start += range.start;
        mark.end += range.start;
    }
    let (mut left, rest) = split(marks, range.start);
    let (_, mut right) = split(rest, range.end - range.start);
    for mark in &mut right {
        let shift = range.start + (boundary.len() - 1) as i32;
        mark.start += shift;
        mark.end += shift;
    }
    left.extend(incoming);
    left.extend(right);
    let result = clean(left);
    if result.len() > 512 {
        return Err(invalid());
    }
    Ok((body, result))
}

// 다른 종류의 서식은 겹칠 수 있다. 같은 종류만 선택 구간에서 교체하거나 해제한다.
pub fn format(
    text: &str,
    marks: Vec<InlineMark>,
    mut mark: InlineMark,
    remove: bool,
) -> Result<Vec<InlineMark>, DomainError> {
    if mark.start < 0 || mark.start >= mark.end {
        return Err(invalid());
    }
    TextRange {
        start: mark.start,
        end: mark.end,
    }
    .splice(text.to_owned(), "")?;
    validate_value(&mut mark, remove)?;
    let mut result = Vec::new();
    for m in marks {
        // 페이지 멘션과 외부 링크를 중첩하지 않는다. 멘션은 일부만 해제해도 평문으로 남긴다.
        if m.is_mention()
            && m.end > mark.start
            && m.start < mark.end
            && (m.kind == mark.kind || (mark.kind == "link" && !remove))
        {
            continue;
        }
        if m.kind != mark.kind || m.end <= mark.start || m.start >= mark.end {
            result.push(m);
            continue;
        }
        if m.start < mark.start {
            result.push(InlineMark {
                end: mark.start,
                ..m.clone()
            });
        }
        if m.end > mark.end {
            result.push(InlineMark {
                start: mark.end,
                ..m
            });
        }
    }
    if !remove {
        result.push(mark);
    }
    let result = clean(result);
    if result.len() > 512 {
        return Err(invalid());
    }
    Ok(result)
}

// 오프셋은 본문과 같은 UTF-16 단위다. 경계 바깥에 삽입한 글자에는 링크가 번지지 않는다.
pub fn splice(marks: Vec<InlineMark>, range: TextRange, inserted: i32) -> Vec<InlineMark> {
    let delta = inserted - (range.end - range.start);
    let mut result = Vec::new();
    for mut m in marks {
        if m.end <= range.start {
            result.push(m);
        } else if m.start >= range.end {
            m.start += delta;
            m.end += delta;
            result.push(m);
        } else if m.is_mention() {
            // 표시 문구를 직접 수정하면 원래 날짜나 페이지를 잘못 가리키지 않도록 연결을 끊는다.
            continue;
        } else if m.start <= range.start && range.end <= m.end {
            m.end += delta;
            result.push(m);
        } else if m.start < range.start {
            m.end = range.start;
            result.push(m);
        } else if m.end > range.end {
            m.start = range.start + inserted;
            m.end += delta;
            result.push(m);
        }
    }
    clean(result)
}

pub fn split(marks: Vec<InlineMark>, offset: i32) -> (Vec<InlineMark>, Vec<InlineMark>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for mut m in marks {
        if m.is_mention() && m.start < offset && offset < m.end {
            continue;
        }
        if m.start < offset {
            left.push(InlineMark {
                end: m.end.min(offset),
                ..m.clone()
            });
        }
        if m.end > offset {
            m.start = (m.start - offset).max(0);
            m.end -= offset;
            right.push(m);
        }
    }
    (left, right)
}

// 대상 페이지의 열람 권한과 제목 일치는 문서 트랜잭션에서 확인한다.
pub fn mention(
    text: String,
    marks: Vec<InlineMark>,
    range: TextRange,
    kind: String,
    value: String,
    label: &str,
) -> Result<(String, Vec<InlineMark>), DomainError> {
    if range.start < 0 || range.end < range.start || label.is_empty() || label.contains('\0') {
        return Err(invalid());
    }
    match kind.as_str() {
        "date"
            if value == label
                && value.len() == 10
                && !value.starts_with("0000")
                && chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                    .is_ok_and(|d| d.to_string() == value) => {}
        "page" if uuid::Uuid::parse_str(&value).is_ok_and(|id| id.to_string() == value) => {}
        _ => return Err(invalid()),
    }
    let text = range.splice(text, label)?;
    let units = label.encode_utf16().count() as i32;
    let mut marks = splice(marks, range, units);
    let end = range.start + units;
    // 링크 안에 삽입해도 새 멘션이 기존 주소를 물려받지 않는다.
    marks = format(
        &text,
        marks,
        InlineMark {
            kind: "link".into(),
            value: None,
            start: range.start,
            end,
        },
        true,
    )?;
    marks.push(InlineMark {
        kind,
        value: Some(value),
        start: range.start,
        end,
    });
    if marks.len() > 512 {
        return Err(invalid());
    }
    Ok((text, clean(marks)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bold(start: i32, end: i32) -> InlineMark {
        InlineMark {
            start,
            end,
            kind: "bold".into(),
            value: None,
        }
    }
    #[test]
    fn mention_inside_link_preserves_both_sides() {
        let link = InlineMark {
            start: 0,
            end: 4,
            kind: "link".into(),
            value: Some("https://example.org/".into()),
        };
        let date = "2028-02-29";
        let (text, marks) = mention(
            "가🚤나".into(),
            vec![link],
            TextRange { start: 1, end: 3 },
            "date".into(),
            date.into(),
            date,
        )
        .unwrap();
        assert_eq!(text, "가2028-02-29나");
        assert_eq!(
            marks
                .iter()
                .map(|m| (m.kind.as_str(), m.start, m.end))
                .collect::<Vec<_>>(),
            [("date", 1, 11), ("link", 0, 1), ("link", 11, 12)]
        );
        let edited = splice(marks, TextRange { start: 4, end: 5 }, 1);
        assert!(edited.iter().all(|m| m.kind == "link"));
    }

    #[test]
    fn adjacent_dates_are_independent() {
        let date = "2028-02-29";
        let add = |text, marks| {
            mention(
                text,
                marks,
                TextRange { start: 0, end: 0 },
                "date".into(),
                date.into(),
                date,
            )
            .unwrap()
        };
        let (text, marks) = add(String::new(), Vec::new());
        let (text, marks) = add(text, marks);
        assert_eq!(marks.len(), 2);
        let rest = format(
            &text,
            marks,
            InlineMark {
                kind: "date".into(),
                value: None,
                start: 0,
                end: 10,
            },
            true,
        )
        .unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].start, 10);
    }

    #[test]
    fn trim_and_rejoin_without_splitting_emoji() {
        let text = "A🚤한글";
        assert!(format(text, vec![], bold(0, 2), false).is_err());
        let trimmed = format(text, vec![bold(0, 5)], bold(1, 3), true).unwrap();
        assert_eq!(trimmed, [bold(0, 1), bold(3, 5)]);
        assert_eq!(
            format(text, trimmed, bold(1, 3), false).unwrap(),
            [bold(0, 5)]
        );
    }
    #[test]
    fn splice_and_split_ranges() {
        let marks = splice(vec![bold(1, 5)], TextRange { start: 2, end: 2 }, 2);
        assert_eq!(marks, [bold(1, 7)]);
        assert_eq!(split(marks, 3), (vec![bold(1, 3)], vec![bold(0, 4)]));
        assert_eq!(
            splice(vec![bold(1, 5)], TextRange { start: 0, end: 3 }, 1),
            [bold(1, 3)]
        );
        assert!(splice(vec![bold(1, 5)], TextRange { start: 1, end: 5 }, 0).is_empty());
    }
}
