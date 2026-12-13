use super::{TextRange, invalid};
use crate::domain::error::DomainError;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InlineMark {
    pub start: i32,
    pub end: i32,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

fn clean(mut marks: Vec<InlineMark>) -> Vec<InlineMark> {
    marks.retain(|m| m.start < m.end);
    marks.sort_by(|a, b| (&a.kind, a.start).cmp(&(&b.kind, b.start)));
    let mut result: Vec<InlineMark> = Vec::new();
    for m in marks {
        if let Some(prev) = result.last_mut()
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
    match (mark.kind.as_str(), mark.value.as_deref(), remove) {
        ("bold" | "italic" | "underline" | "strike" | "code", None, _) => (),
        ("link" | "color" | "highlight", None, true) => (),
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
    let mut result = Vec::new();
    for m in marks {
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
