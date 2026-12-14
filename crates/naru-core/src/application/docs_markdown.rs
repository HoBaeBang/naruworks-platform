use super::{
    TextRange,
    inline::{self, InlineMark},
    invalid,
};
use crate::domain::error::DomainError;

pub struct Conversion {
    pub kind: String,
    pub checked: bool,
    pub text: String,
    pub marks: Vec<InlineMark>,
}

// 공백까지 승인된 문단 접두사만 바꾼다. 목록에서 체크 항목으로 이어 쓰기도 허용한다.
fn block(marker: &str) -> Option<(&'static str, bool)> {
    Some(match marker {
        "# " => ("heading1", false),
        "## " => ("heading2", false),
        "### " => ("heading3", false),
        "#### " => ("heading4", false),
        "- " | "+ " | "* " => ("bullet", false),
        "1. " | "1) " => ("numbered", false),
        "> " => ("quote", false),
        "[] " | "[ ] " => ("checklist", false),
        "[x] " | "[X] " => ("checklist", true),
        _ => return None,
    })
}

pub fn convert(
    kind: &str,
    checked: bool,
    text: String,
    marks: Vec<InlineMark>,
    marker: &str,
    range: TextRange,
) -> Result<Conversion, DomainError> {
    if super::is_source(kind) || matches!(kind, "divider" | "toc" | "table") {
        return Err(invalid());
    }
    if let Some((next, done)) = block(marker) {
        if !(kind == "paragraph" || (kind == "bullet" && next == "checklist"))
            || range.start != 0
            || range.end != marker.len() as i32
            || !text.starts_with(marker)
        {
            return Err(invalid());
        }
        return Ok(Conversion {
            kind: next.into(),
            checked: done,
            text: range.splice(text, "")?,
            marks: inline::splice(marks, range, 0),
        });
    }
    let style = match marker {
        "**" | "__" => "bold",
        "*" | "_" => "italic",
        "~~" => "strike",
        "`" => "code",
        _ => return Err(invalid()),
    };
    // 브라우저의 UTF-16 위치를 검증한 뒤 닫는 기호부터 제거해 앞쪽 위치를 보존한다.
    let size = marker.len() as i32;
    if range.start < 0
        || range.end > 65536
        || range.end <= range.start
        || range.end - range.start <= 2 * size
    {
        return Err(invalid());
    }
    let units: Vec<_> = text.encode_utf16().collect();
    let selected = units
        .get(range.start as usize..range.end as usize)
        .ok_or_else(invalid)?;
    let literal = String::from_utf16(selected).map_err(|_| invalid())?;
    let inner = literal
        .strip_prefix(marker)
        .and_then(|s| s.strip_suffix(marker))
        .ok_or_else(invalid)?;
    if inner.trim() != inner
        || inner.contains(['\n', '\r'])
        || marks.iter().any(|m| {
            m.start < range.end
                && m.end > range.start
                && matches!(m.kind.as_str(), "date" | "page" | "code")
        })
    {
        return Err(invalid());
    }
    let close = TextRange {
        start: range.end - size,
        end: range.end,
    };
    let open = TextRange {
        start: range.start,
        end: range.start + size,
    };
    let text = open.splice(close.splice(text, "")?, "")?;
    let marks = inline::splice(inline::splice(marks, close, 0), open, 0);
    let mark = InlineMark {
        start: range.start,
        end: range.end - 2 * size,
        kind: style.into(),
        value: None,
    };
    let marks = inline::format(&text, marks, mark, false)?;
    Ok(Conversion {
        kind: kind.into(),
        checked,
        text,
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn apply(text: &str, marker: &str, start: i32) -> Result<Conversion, DomainError> {
        let end = if block(marker).is_some() {
            marker.len() as i32
        } else {
            text.encode_utf16().count() as i32
        };
        convert(
            "paragraph",
            false,
            text.into(),
            vec![],
            marker,
            TextRange { start, end },
        )
    }

    #[test]
    fn block_markers() {
        for (marker, expected) in [
            ("# ", "heading1"),
            ("## ", "heading2"),
            ("### ", "heading3"),
            ("#### ", "heading4"),
            ("- ", "bullet"),
            ("* ", "bullet"),
            ("+ ", "bullet"),
            ("1. ", "numbered"),
            ("1) ", "numbered"),
            ("> ", "quote"),
            ("[] ", "checklist"),
            ("[ ] ", "checklist"),
            ("[X] ", "checklist"),
            ("[x] ", "checklist"),
        ] {
            let result = apply(&format!("{marker}회의"), marker, 0).unwrap();
            assert_eq!(result.kind, expected);
            assert_eq!(result.text, "회의");
            assert_eq!(result.checked, marker.eq_ignore_ascii_case("[x] "));
        }
        assert!(apply("앞 # ", "# ", 2).is_err());
        assert!(apply("##### ", "##### ", 0).is_err());
    }
    #[test]
    fn inline_delimiters() {
        for (token, style) in [
            ("**", "bold"),
            ("__", "bold"),
            ("*", "italic"),
            ("_", "italic"),
            ("~~", "strike"),
            ("`", "code"),
        ] {
            let result = apply(&format!("🚤 {token}검토🚤{token}"), token, 3).unwrap();
            assert_eq!(result.text, "🚤 검토🚤");
            assert_eq!(result.marks[0].kind, style);
            assert_eq!((result.marks[0].start, result.marks[0].end), (3, 7));
        }
        for raw in ["****", "** 앞**", "**끝 **", "**두\n줄**", "**여는 기호만"] {
            assert!(apply(raw, "**", 0).is_err());
        }
        assert!(apply("🚤**검토**", "**", 1).is_err());
    }
}
