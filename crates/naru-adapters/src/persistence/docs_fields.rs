use chrono::NaiveDate;
use url::Url;

pub(super) fn supported(kind: &str) -> bool {
    matches!(
        kind,
        "date" | "dateRange" | "url" | "email" | "phone" | "location" | "place"
    )
}

pub(super) fn valid(kind: &str, text: &str) -> bool {
    match kind {
        "date" => date(text),
        "dateRange" => text
            .split_once('/')
            .is_some_and(|(start, end)| date(start) && date(end) && start <= end),
        "url" => web_url(text),
        "email" => email(text),
        "phone" => phone(text),
        "location" => coordinates(text),
        "place" => {
            let (name, pair) = text
                .split_once('\n')
                .map_or((text, None), |(n, p)| (n, Some(p)));
            !name.trim().is_empty()
                && name.chars().count() <= 200
                && !name.contains(char::is_control)
                && pair.is_none_or(coordinates)
        }
        _ => false,
    }
}

fn coordinates(pair: &str) -> bool {
    fn within(raw: &str, limit: u16) -> bool {
        let unsigned = raw.strip_prefix('-').unwrap_or(raw);
        let (integer, fraction) = unsigned.split_once('.').map_or((unsigned, "0"), |p| p);
        if !(1..=3).contains(&integer.len())
            || !(1..=20).contains(&fraction.len())
            || !integer
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return false;
        }
        // 경계값에 붙은 작은 소수도 반올림하지 않는다.
        integer
            .parse::<u16>()
            .is_ok_and(|n| n < limit || n == limit && fraction.bytes().all(|b| b == b'0'))
    }
    pair.split_once(',')
        .is_some_and(|(lat, lon)| within(lat, 90) && within(lon, 180))
}

fn date(text: &str) -> bool {
    text.len() == 10
        && !text.starts_with("0000")
        && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok_and(|value| value.to_string() == text)
}

fn domain(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn web_url(text: &str) -> bool {
    if text.chars().count() > 2048
        || text.contains(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '\\' | '\u{feff}' | '<' | '>' | '"')
        })
    {
        return false;
    }
    // 파서가 빈 호스트나 빈 사용자 정보를 정규화하기 전에 원문에서 거부한다.
    let Some((scheme, rest)) = text.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !host.is_empty()
        && !host.contains('@')
        && !host.ends_with(':')
        && Url::parse(text).is_ok_and(|url| match url.host() {
            Some(url::Host::Domain(name)) => domain(name),
            Some(_) => true,
            None => false,
        })
}

fn email(text: &str) -> bool {
    let Some((local, host)) = text.split_once('@') else {
        return false;
    };
    text.len() <= 254
        && (1..=64).contains(&local.len())
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&c))
        && host.contains('.')
        && domain(host)
}

fn phone(text: &str) -> bool {
    let body = text.strip_prefix('+').unwrap_or(text);
    if text.len() > 40
        || !body.starts_with(|c: char| c.is_ascii_digit() || c == '(')
        || !body.ends_with(|c: char| c.is_ascii_digit())
    {
        return false;
    }
    let mut digits = 0;
    let mut group = None;
    for c in body.bytes() {
        match c {
            b'0'..=b'9' => digits += 1,
            b'(' if group.is_none() => group = Some(digits),
            b')' if group.is_some_and(|start| start < digits) => group = None,
            b'-' | b'.' | b' ' if group.is_none() => (),
            _ => return false,
        }
    }
    group.is_none() && (3..=15).contains(&digits)
}
