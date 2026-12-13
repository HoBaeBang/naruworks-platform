use super::*;

#[derive(serde::Serialize)]
pub struct Replacement {
    pub query: String,
    pub replacement: String,
    pub all: bool,
    pub start: Option<i32>,
    pub cell: Option<[usize; 2]>,
    pub sources: bool,
}

impl Replacement {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.query.is_empty()
            || self.query == self.replacement
            || [&self.query, &self.replacement]
                .iter()
                .any(|s| s.len() > 65536 || s.contains(['\0', '\r', '\n']))
            || self.all == self.start.is_some()
            || (self.all && self.cell.is_some())
            || self.start.is_some_and(|s| s < 0)
        {
            return Err(invalid());
        }
        Ok(())
    }

    // 원문에서 겹치지 않는 일치만 찾는다. 바꾼 문자열을 다시 검색하지 않는다.
    pub fn apply(
        &self,
        text: &mut String,
        marks: &mut Vec<InlineMark>,
    ) -> Result<bool, DomainError> {
        if self.query.len() > text.len() {
            return Ok(false);
        }
        self.validate()?;
        let mut offsets = Vec::new();
        let mut out = String::new();
        let mut last = 0;
        let mut units = 0;
        let width = self.query.encode_utf16().count() as i32;
        for (index, _) in text.match_indices(&self.query) {
            units += text[last..index].encode_utf16().count() as i32;
            out.push_str(&text[last..index]);
            if self.start.is_none_or(|pos| pos == units) {
                if out.len() + self.replacement.len() > 65536 {
                    return Err(invalid());
                }
                offsets.push(units);
                out.push_str(&self.replacement);
            } else {
                out.push_str(&self.query);
            }
            last = index + self.query.len();
            units += width;
        }
        if offsets.is_empty() {
            return Ok(false);
        }
        out.push_str(&text[last..]);
        if out.len() > 65536 {
            return Err(invalid());
        }
        *text = out;

        // 각 서식의 양 끝만 이동한다. 일치 한 건마다 전체 서식 목록을 복제하지 않는다.
        let inserted = self.replacement.encode_utf16().count() as i32;
        let delta = inserted - width;
        let completed = |pos: i32| offsets.partition_point(|&s| s + width <= pos);
        let map = |pos: i32, left: bool| {
            let n = completed(pos);
            let shift = n as i32 * delta;
            if let Some(&start) = offsets.get(n)
                && start < pos
            {
                start + shift + if left { inserted } else { 0 }
            } else {
                pos + shift
            }
        };
        marks.retain_mut(|mark| {
            if mark.is_mention()
                && offsets
                    .get(completed(mark.start))
                    .is_some_and(|&s| s < mark.end)
            {
                return false;
            }
            mark.start = map(mark.start, true);
            mark.end = map(mark.end, false);
            mark.start < mark.end
        });
        *marks = clean(std::mem::take(marks));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacements_follow_single_edit_formatting() {
        let text = "🌊가나가나가나";
        for replacement in ["", "가나가나", "🚤"] {
            let op = Replacement {
                query: "가나".into(),
                replacement: replacement.into(),
                all: true,
                start: None,
                cell: None,
                sources: false,
            };
            for start in 2..8 {
                for end in start + 1..=8 {
                    for kind in ["bold", "page"] {
                        let mut marks = vec![InlineMark {
                            start,
                            end,
                            kind: kind.into(),
                            value: None,
                        }];
                        let mut expected = marks.clone();
                        for pos in [6, 4, 2] {
                            expected = splice(
                                expected,
                                TextRange {
                                    start: pos,
                                    end: pos + 2,
                                },
                                replacement.encode_utf16().count() as i32,
                            );
                        }
                        let mut body = text.to_owned();
                        assert!(op.apply(&mut body, &mut marks).unwrap());
                        assert_eq!(body, text.replace("가나", replacement));
                        assert_eq!(marks, expected);
                    }
                }
            }
        }
    }
}
