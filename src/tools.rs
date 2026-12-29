//! Local answers are data only. No expression ever goes through a shell.
pub struct Answer {
    pub label: &'static str,
    pub value: String,
    pub valid: bool,
}
impl Answer {
    fn new(label: &'static str, value: Option<String>) -> Self {
        Self {
            label,
            valid: value.is_some(),
            value: value.unwrap_or_else(|| "Check the expression or number".into()),
        }
    }
    pub fn parse(text: &str, dev: bool) -> Option<Self> {
        let text = text.trim();
        if dev {
            if text == "uuid" {
                let mut guid = windows_sys::core::GUID::default();
                let ok = unsafe { windows_sys::Win32::System::Com::CoCreateGuid(&mut guid) } >= 0;
                let d = guid.data4;
                return Some(Self::new("UUID",ok.then(||format!("{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",guid.data1,guid.data2,guid.data3,d[0],d[1],d[2],d[3],d[4],d[5],d[6],d[7]))));
            }
            if text == "unix now" {
                return Some(Self::new(
                    "UNIX TIME",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs().to_string()),
                ));
            }
            if let Some(n) = text.strip_prefix("hex ") {
                return Some(Self::new(
                    "HEXADECIMAL",
                    n.trim().parse::<u64>().ok().map(|v| format!("0x{v:X}")),
                ));
            }
            if let Some(n) = text.strip_prefix("dec ") {
                return Some(Self::new(
                    "DECIMAL",
                    u64::from_str_radix(n.trim().trim_start_matches("0x"), 16)
                        .ok()
                        .map(|v| v.to_string()),
                ));
            }
        }
        let expr = text.strip_prefix('=').unwrap_or(text);
        let explicit = text.starts_with('=');
        if expr.len() > 512
            || !expr
                .bytes()
                .all(|b| b.is_ascii_digit() || b" .+-*/%^()".contains(&b))
        {
            return None;
        }
        if !explicit
            && (!expr.contains(['+', '-', '*', '/', '^', '%'])
                || !expr.bytes().any(|b| b.is_ascii_digit())
                || expr.starts_with('*'))
        {
            return None;
        }
        let mut parser = Parser(expr.as_bytes());
        let value = parser.expression(0, 0).filter(|_| parser.peek().is_none());
        if !explicit
            && value.is_none()
            && ((expr.contains('*') && !expr.contains('/')) || expr.contains('-'))
        {
            return None;
        }
        Some(Self::new(
            "CALCULATOR",
            value.map(|n| {
                if n == 0. {
                    "0".to_owned()
                } else if n.abs() < 1e-10 || n.abs() >= 1e16 {
                    format!("{n:e}")
                } else {
                    format!("{n:.12}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned()
                }
            }),
        ))
    }
}

struct Parser<'a>(&'a [u8]);
impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self.0.first() == Some(&b' ') {
            self.0 = &self.0[1..];
        }
        self.0.first().copied()
    }
    fn expression(&mut self, min: u8, depth: u8) -> Option<f64> {
        if depth > 40 {
            return None;
        }
        let op = self.peek()?;
        let mut left = match op {
            b'+' | b'-' => {
                self.0 = &self.0[1..];
                self.expression(3, depth + 1)? * if op == b'-' { -1. } else { 1. }
            }
            b'(' => {
                self.0 = &self.0[1..];
                let v = self.expression(0, depth + 1)?;
                if self.peek()? != b')' {
                    return None;
                }
                self.0 = &self.0[1..];
                v
            }
            _ => {
                let n = self
                    .0
                    .iter()
                    .take_while(|&&b| b.is_ascii_digit() || b == b'.')
                    .count();
                let v = std::str::from_utf8(&self.0[..n]).ok()?.parse().ok()?;
                self.0 = &self.0[n..];
                v
            }
        };
        while let Some(op) = self.peek() {
            let prec = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' | b'%' => 2,
                b'^' => 3,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.0 = &self.0[1..];
            let right = self.expression(prec + u8::from(op != b'^'), depth + 1)?;
            left = match op {
                b'+' => left + right,
                b'-' => left - right,
                b'*' => left * right,
                b'/' => left / right,
                b'%' => left % right,
                _ => left.powf(right),
            };
            if !left.is_finite() {
                return None;
            }
        }
        left.is_finite().then_some(left)
    }
}

#[test]
fn precedence_errors_and_literals() {
    for (s, v) in [
        ("250*4+15", "1015"),
        ("2^3^2", "512"),
        ("=-2^2", "-4"),
        ("1/(2 + 2)", "0.25"),
        ("hex 255", "0xFF"),
        ("dec ff", "255"),
    ] {
        assert_eq!(Answer::parse(s, true).unwrap().value, v);
    }
    assert!(!Answer::parse("=1/0", false).unwrap().valid);
    for s in ["*.pdf", "*2026*", "test-1", "hex 255", "cmd echo 1+1", "42"] {
        assert!(Answer::parse(s, false).is_none());
    }
    assert_eq!(Answer::parse("uuid", true).unwrap().value.len(), 36);
    assert!(
        !Answer::parse(&format!("={}1", "-".repeat(99)), true)
            .unwrap()
            .valid
    );
}
