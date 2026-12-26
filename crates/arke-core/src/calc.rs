/// Safe recursive-descent arithmetic expression evaluator for Arke Search instant calculator.
/// Supports `+ - * / % ^ ( )`, `0x` hex, `0b` binary, and functions `sqrt`, `abs`, `sin`, `cos`, `log2`.
pub fn eval_expression(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return None;
    }
    let has_op_or_fn = trimmed.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '('))
        || trimmed.starts_with("0x")
        || trimmed.starts_with("0X")
        || trimmed.starts_with("0b")
        || trimmed.starts_with("0B")
        || trimmed.contains("sqrt")
        || trimmed.contains("abs")
        || trimmed.contains("sin")
        || trimmed.contains("cos")
        || trimmed.contains("log2");
    if !has_op_or_fn {
        return None;
    }
    let mut parser = Parser {
        src: trimmed.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.src.len() || !val.is_finite() {
        return None;
    }
    Some(format_num(val))
}

fn format_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-10 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.8}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut v = self.parse_term()?;
        while let Some(b) = self.peek() {
            match b {
                b'+' => {
                    self.pos += 1;
                    v += self.parse_term()?;
                }
                b'-' => {
                    self.pos += 1;
                    v -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut v = self.parse_power()?;
        while let Some(b) = self.peek() {
            match b {
                b'*' => {
                    self.pos += 1;
                    v *= self.parse_power()?;
                }
                b'/' => {
                    self.pos += 1;
                    let d = self.parse_power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                b'%' => {
                    self.pos += 1;
                    let d = self.parse_power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v %= d;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'+' => {
                self.pos += 1;
                self.parse_unary()
            }
            b'-' => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        let b = self.peek()?;
        if b == b'(' {
            self.pos += 1;
            let v = self.parse_expr()?;
            if self.peek()? != b')' {
                return None;
            }
            self.pos += 1;
            return Some(v);
        }
        if b.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_alphanumeric() {
                self.pos += 1;
            }
            let ident = std::str::from_utf8(&self.src[start..self.pos]).ok()?.to_ascii_lowercase();
            if ident == "pi" {
                return Some(std::f64::consts::PI);
            }
            if ident == "e" {
                return Some(std::f64::consts::E);
            }
            if self.peek()? != b'(' {
                return None;
            }
            self.pos += 1;
            let arg = self.parse_expr()?;
            if self.peek()? != b')' {
                return None;
            }
            self.pos += 1;
            return match ident.as_str() {
                "sqrt" => Some(arg.sqrt()),
                "abs" => Some(arg.abs()),
                "sin" => Some(arg.sin()),
                "cos" => Some(arg.cos()),
                "log2" => Some(arg.log2()),
                _ => None,
            };
        }
        self.parse_number()
    }

    fn parse_number(&mut self) -> Option<f64> {
        self.skip_ws();
        let rem = &self.src[self.pos..];
        if rem.starts_with(b"0x") || rem.starts_with(b"0X") {
            self.pos += 2;
            let start = self.pos;
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_hexdigit() {
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.src[start..self.pos]).ok()?;
            return u64::from_str_radix(s, 16).ok().map(|n| n as f64);
        }
        if rem.starts_with(b"0b") || rem.starts_with(b"0B") {
            self.pos += 2;
            let start = self.pos;
            while self.pos < self.src.len() && matches!(self.src[self.pos], b'0' | b'1') {
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.src[start..self.pos]).ok()?;
            return u64::from_str_radix(s, 2).ok().map(|n| n as f64);
        }
        let start = self.pos;
        let mut saw_dot = false;
        while self.pos < self.src.len() {
            let c = self.src[self.pos];
            if c.is_ascii_digit() {
                self.pos += 1;
            } else if c == b'.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let s = std::str::from_utf8(&self.src[start..self.pos]).ok()?;
        s.parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_and_rejects_plain_text() {
        assert_eq!(eval_expression("2 + 3 * 4"), Some("14".into()));
        assert_eq!(eval_expression("(10 + 5) / 2"), Some("7.5".into()));
        assert_eq!(eval_expression("2^10"), Some("1024".into()));
        assert_eq!(eval_expression("0xff"), Some("255".into()));
        assert_eq!(eval_expression("0b1010"), Some("10".into()));
        assert_eq!(eval_expression("sqrt(144)"), Some("12".into()));
        assert_eq!(eval_expression("chrome"), None);
        assert_eq!(eval_expression("1/0"), None);
    }
}
