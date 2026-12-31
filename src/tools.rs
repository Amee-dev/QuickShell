//! Local answers are data only. No expression ever goes through a shell.
pub struct Answer {
    pub label: &'static str,
    pub value: String,
    pub valid: bool,
}
impl Answer {
    pub fn new(label: &'static str, value: Option<String>) -> Self {
        Self {
            label,
            valid: value.is_some(),
            value: value.unwrap_or_else(|| "Check the expression or number".into()),
        }
    }
    pub fn parse(text: &str, dev: bool) -> Option<Self> {
        let text = text.trim();
        if let Some((label, v)) = convert(text) {
            return Some(Self::new(label, v.map(format_number)));
        }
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
        }
        if dev || text.starts_with('=') {
            let text = text.trim_start_matches('=');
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
            || !explicit
                && !expr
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
        Some(Self::new("CALCULATOR", value.map(format_number)))
    }
}

fn format_number(n: f64) -> String {
    if n == 0. {
        "0".into()
    } else if n.abs() < 1e-10 || n.abs() >= 1e16 {
        format!("{n:e}")
    } else {
        format!("{n:.12}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

// Scale to a base unit, then convert to the requested unit. No network lookup.
fn unit(s: &str) -> Option<(u8, f64, f64)> {
    Some(match s {
        "mm" => (1, 0.001, 0.),
        "cm" => (1, 0.01, 0.),
        "m" => (1, 1., 0.),
        "km" => (1, 1000., 0.),
        "in" => (1, 0.0254, 0.),
        "ft" => (1, 0.3048, 0.),
        "mi" => (1, 1609.344, 0.),
        "yd" => (1, 0.9144, 0.),
        "c" | "°c" => (2, 1., 0.),
        "f" | "°f" => (2, 5. / 9., -32. * 5. / 9.),
        "k" => (2, 1., -273.15),
        "ms" => (3, 0.001, 0.),
        "s" | "sec" => (3, 1., 0.),
        "min" => (3, 60., 0.),
        "h" | "hr" => (3, 3600., 0.),
        "d" | "day" => (3, 86400., 0.),
        "b" => (4, 1., 0.),
        "kb" => (4, 1e3, 0.),
        "mb" => (4, 1e6, 0.),
        "gb" => (4, 1e9, 0.),
        "tb" => (4, 1e12, 0.),
        "kib" => (4, 1024., 0.),
        "mib" => (4, 1048576., 0.),
        "gib" => (4, 1073741824., 0.),
        "tib" => (4, 1099511627776., 0.),
        "g" => (5, 1., 0.),
        "kg" => (5, 1000., 0.),
        "lb" | "lbs" => (5, 453.59237, 0.),
        "oz" => (5, 28.349523125, 0.),
        _ => return None,
    })
}
fn convert(s: &str) -> Option<(&'static str, Option<f64>)> {
    let (left, right) = s.trim_start_matches('=').split_once(" to ")?;
    let n = left.find(|c: char| !c.is_ascii_digit() && !".+-".contains(c))?;
    let v = left[..n].parse::<f64>().ok()?;
    let (a, f, x) = unit(&left[n..].trim().to_ascii_lowercase())?;
    let (b, g, y) = unit(&right.trim().to_ascii_lowercase())?;
    let result = (v * f + x - y) / g;
    Some((
        "CONVERSION",
        (a == b && result.is_finite()).then_some(result),
    ))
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
            b'a'..=b'z' => {
                let n = self.0.iter().take_while(|b| b.is_ascii_lowercase()).count();
                let func = &self.0[..n];
                self.0 = &self.0[n..];
                match func {
                    b"pi" => std::f64::consts::PI,
                    b"e" => std::f64::consts::E,
                    _ => {
                        if self.peek()? != b'(' {
                            return None;
                        }
                        self.0 = &self.0[1..];
                        let v = self.expression(0, depth + 1)?;
                        if self.peek()? != b')' {
                            return None;
                        }
                        self.0 = &self.0[1..];
                        match func {
                            b"sqrt" => v.sqrt(),
                            b"abs" => v.abs(),
                            b"sin" => v.sin(),
                            b"cos" => v.cos(),
                            b"tan" => v.tan(),
                            b"log" => v.log10(),
                            b"ln" => v.ln(),
                            b"round" => v.round(),
                            _ => return None,
                        }
                    }
                }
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
            // Preserve the existing binary remainder operator (7%3).
            if op == b'%'
                && !self.0[1..]
                    .iter()
                    .find(|b| **b != b' ')
                    .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'('))
            {
                self.0 = &self.0[1..];
                left /= 100.;
                continue;
            }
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
        ("=sqrt(81)+sin(pi/2)", "10"),
        ("=15%*200", "30"),
        ("=7%3", "1"),
        ("32 F to C", "0"),
        ("1 GiB to MiB", "1024"),
        ("2h to min", "120"),
        ("1km to m", "1000"),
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
