// 입력과 각 연산 결과를 소수점 아래 12자리로 반올림한다. 이진 부동소수점은 사용하지 않는다.
use num_bigint::{BigInt, Sign};

const SCALE: i64 = 1_000_000_000_000;
const LIMIT: &str = "#RANGE!";
type Number = Result<BigInt, &'static str>;

fn bounded(value: BigInt) -> Number {
    if value.magnitude().to_str_radix(10).len() > 140 {
        Err(LIMIT)
    } else {
        Ok(value)
    }
}

fn rounded(n: BigInt, d: BigInt) -> Number {
    if d.sign() == Sign::NoSign {
        return Err("#DIV/0!");
    }
    let mut q = &n / &d;
    if (&n % &d).magnitude() * 2u8 >= *d.magnitude() {
        q += if n.sign() == d.sign() { 1 } else { -1 };
    }
    bounded(q)
}

fn decimal(input: &str) -> Number {
    let unsigned = input.strip_prefix('-').unwrap_or(input);
    let (whole, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if unsigned.len() > 141
        || whole.is_empty()
        || unsigned.ends_with('.')
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return Err(LIMIT);
    }
    let mut value = whole.parse::<BigInt>().map_err(|_| LIMIT)? * SCALE;
    let digits = &frac[..frac.len().min(12)];
    if !digits.is_empty() {
        value += digits.parse::<i64>().map_err(|_| LIMIT)? * 10_i64.pow(12 - digits.len() as u32);
    }
    if frac.as_bytes().get(12).is_some_and(|v| *v >= b'5') {
        value += 1;
    }
    bounded(if input.starts_with('-') {
        -value
    } else {
        value
    })
}

fn display(value: BigInt) -> String {
    let digits = format!("{:0>13}", value.magnitude().to_str_radix(10));
    let (whole, frac) = digits.split_at(digits.len() - 12);
    let frac = frac.trim_end_matches('0');
    let sign = if value.sign() == Sign::Minus { "-" } else { "" };
    if frac.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac}")
    }
}

enum Token {
    Constant(BigInt),
    Input(usize),
    Op(u8),
}
pub(super) struct Formula(Vec<Token>);
struct Parser<'a> {
    rest: &'a [u8],
    tokens: Vec<Token>,
    used: Vec<bool>,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self.rest.first() == Some(&b' ') {
            self.rest = &self.rest[1..];
        }
        self.rest.first().copied()
    }

    // 허용된 숫자, 참조와 연산자만 후위 표기로 변환한다.
    fn parse(&mut self, depth: usize, precedence: u8) -> Option<()> {
        if depth > 16 || self.tokens.len() >= 128 {
            return None;
        }
        let first = self.peek()?;
        match first {
            b'(' => {
                self.rest = &self.rest[1..];
                self.parse(depth + 1, 0)?;
                if self.peek()? != b')' {
                    return None;
                }
                self.rest = &self.rest[1..];
            }
            b'-' | b'+' => {
                self.rest = &self.rest[1..];
                self.tokens.push(Token::Constant(0.into()));
                self.parse(depth + 1, 3)?;
                self.tokens.push(Token::Op(first));
            }
            _ => {
                let reference = first == b'$';
                if reference {
                    self.rest = &self.rest[1..];
                }
                let size = self
                    .rest
                    .iter()
                    .take_while(|c| c.is_ascii_digit() || (!reference && **c == b'.'))
                    .count();
                let text = std::str::from_utf8(&self.rest[..size]).ok()?;
                self.rest = &self.rest[size..];
                self.tokens.push(if reference {
                    let index = text.parse::<usize>().ok()?.checked_sub(1)?;
                    *self.used.get_mut(index)? = true;
                    Token::Input(index)
                } else {
                    Token::Constant(decimal(text).ok()?)
                });
            }
        }
        while let Some(op) = self.peek() {
            let level = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                _ => break,
            };
            if level < precedence {
                break;
            }
            self.rest = &self.rest[1..];
            self.parse(depth + 1, level + 1)?;
            self.tokens.push(Token::Op(op));
        }
        Some(())
    }
}

impl Formula {
    pub(super) fn compile(expr: &str, inputs: usize) -> Option<Self> {
        if expr.len() > 512 || inputs > 16 {
            return None;
        }
        let mut parser = Parser {
            rest: expr.as_bytes(),
            tokens: Vec::new(),
            used: vec![false; inputs],
        };
        parser.parse(0, 0)?;
        (parser.rest.is_empty() && parser.tokens.len() <= 128 && parser.used.iter().all(|b| *b))
            .then_some(Self(parser.tokens))
    }

    fn eval(&self, inputs: &[&str]) -> Number {
        let mut stack: Vec<BigInt> = vec![];
        for token in &self.0 {
            let result = match token {
                Token::Constant(v) => v.clone(),
                Token::Input(i) => decimal(inputs.get(*i).ok_or("#REF!")?)?,
                Token::Op(op) => {
                    let b = stack.pop().ok_or("#REF!")?;
                    let a = stack.pop().ok_or("#REF!")?;
                    match op {
                        b'+' => bounded(a + b)?,
                        b'-' => bounded(a - b)?,
                        b'*' => rounded(a * b, SCALE.into())?,
                        b'/' => rounded(a * SCALE, b)?,
                        _ => return Err("#REF!"),
                    }
                }
            };
            stack.push(result);
        }
        stack.pop().ok_or("#REF!")
    }
}

pub(super) fn evaluate(formula: Option<&Formula>, op: &str, inputs: &[&str]) -> String {
    if let Some(err) = inputs.iter().find(|s| s.starts_with('#')) {
        return (*err).into();
    }
    let result = if let Some(formula) = formula {
        if inputs.contains(&"") {
            return String::new();
        }
        formula.eval(inputs)
    } else if op == "count" {
        return inputs.len().to_string();
    } else {
        let values = inputs
            .iter()
            .filter(|v| !v.is_empty())
            .map(|v| decimal(v))
            .collect::<Result<Vec<_>, _>>();
        let Ok(values) = values else {
            return LIMIT.into();
        };
        let n = values.len();
        if n == 0 && op != "sum" {
            return String::new();
        }
        match op {
            "sum" => bounded(values.into_iter().sum()),
            "average" => rounded(values.into_iter().sum(), n.into()),
            "min" => values.into_iter().min().ok_or("#REF!"),
            "max" => values.into_iter().max().ok_or("#REF!"),
            _ => Err("#REF!"),
        }
    };
    result.map(display).unwrap_or_else(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_and_precedence() {
        let eval = |expr: &str, inputs: &[&str]| {
            evaluate(
                Some(&Formula::compile(expr, inputs.len()).unwrap()),
                "",
                inputs,
            )
        };
        assert_eq!(eval("($1 + 0.1) * 3 - 4 / 2", &["0.2"]), "-1.1");
        assert_eq!(eval("9007199254740993.2 + 0.1", &[]), "9007199254740993.3");
        assert_eq!(eval("-1/2000000000000", &[]), "-0.000000000001");
        assert_eq!(eval("3 / 0", &[]), "#DIV/0!");
        assert_eq!(eval("$1 + 1", &[""]), "");
        assert_eq!(eval("$1 * $1", &[&"9".repeat(128)]), LIMIT);
        assert_eq!(
            evaluate(None, "average", &["", "1", "1", "0"]),
            "0.666666666667"
        );
        assert_eq!(evaluate(None, "sum", &[]), "0");
        assert_eq!(evaluate(None, "min", &[]), "");
    }

    #[test]
    fn restricted_syntax_and_work() {
        for expr in [
            "", "1..2", "1.", "1;2", "1e9", "$0", "($1", "$1 +", "+", "abs(1)", "$1()", "한글",
            "1 2", "$999",
        ] {
            assert!(Formula::compile(expr, 0).is_none());
        }
        assert!(Formula::compile("1", 1).is_none());
        assert!(Formula::compile(&format!("{}1{}", "(".repeat(17), ")".repeat(17)), 0).is_none());
        assert!(Formula::compile(&("1+".repeat(70) + "1"), 0).is_none());
        assert!(Formula::compile(&" ".repeat(513), 0).is_none());
        assert!(Formula::compile("1", 17).is_none());
    }
}
