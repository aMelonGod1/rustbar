//! Inline calculator and unit converter for the rustbar omni-launcher.
//!
//! Supports arithmetic expressions (`+`, `-`, `*`, `/`, `%`, `^`, parentheses,
//! unary minus, decimals), hex (`0x...`) and binary (`0b...`) literals, and
//! common unit conversions (`km`/`mi`, `kg`/`lb`, `c`/`f`, `tb`/`gb`/`mb`,
//! `cm`/`in`). Never panics on malformed input, division by zero, or overflow.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcResult {
    pub expression: String,
    pub display: String,
    pub copy_value: String,
}

/// Evaluates a launcher query as a math expression or unit conversion.
///
/// Returns `None` for ordinary app/search text (such as `"chrome"` or `"2026"`)
/// unless there is a leading `=`, an operator, parentheses, a `0x`/`0b` literal,
/// or a recognized unit conversion.
pub fn evaluate_query(query: &str) -> Option<CalcResult> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }

    let (forced, body) = if let Some(rest) = trimmed.strip_prefix('=') {
        (true, rest.trim())
    } else {
        (false, trimmed)
    };
    if body.is_empty() {
        return None;
    }

    // 1. Try unit conversion first (e.g. "100 km to mi", "72f in c", "2.5 gb to mb").
    if let Some(conv) = try_unit_conversion(body) {
        return Some(conv);
    }

    // 2. Check trigger heuristic unless forced with '='.
    if !forced && !looks_like_math(body) {
        return None;
    }

    // 3. Tokenize and evaluate arithmetic expression.
    let tokens = tokenize(body)?;
    if tokens.is_empty() {
        return None;
    }

    // If not forced, require at least one operator, paren, or radix literal so plain
    // numbers like "2026" don't hijack app search.
    if !forced
        && !tokens.iter().any(|t| {
            matches!(
                t,
                Token::Plus
                    | Token::Minus
                    | Token::Star
                    | Token::Slash
                    | Token::Percent
                    | Token::Caret
                    | Token::LParen
                    | Token::RadixNumber(_)
            )
        })
    {
        return None;
    }

    let mut parser = Parser::new(&tokens);
    let value = parser.parse_expr(0)?;
    if parser.pos != tokens.len() || !value.is_finite() {
        return None;
    }

    let formatted = format_number(value)?;
    Some(CalcResult {
        expression: body.to_string(),
        display: format!("= {}", formatted),
        copy_value: formatted,
    })
}

fn looks_like_math(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("0x") || lower.starts_with("0b") {
        return true;
    }
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    let has_op = s
        .bytes()
        .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'^' | b'(' | b')'));
    has_digit && has_op
}

fn try_unit_conversion(body: &str) -> Option<CalcResult> {
    let lower = body.to_ascii_lowercase();
    let lower = lower.trim();

    // Split on " to " or " in " or " -> "
    let (lhs, rhs) = if let Some(idx) = lower.find(" to ") {
        (lower[..idx].trim(), lower[idx + 4..].trim())
    } else if let Some(idx) = lower.find(" in ") {
        (lower[..idx].trim(), lower[idx + 4..].trim())
    } else if let Some(idx) = lower.find(" -> ") {
        (lower[..idx].trim(), lower[idx + 4..].trim())
    } else {
        return None;
    };

    if lhs.is_empty() || rhs.is_empty() {
        return None;
    }

    // Parse "<number><optional space><from_unit>"
    let split_idx = lhs
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map(|(i, _)| i)?;

    let num_str = lhs[..split_idx].trim();
    let from_raw = lhs[split_idx..].trim();
    let to_raw = rhs.trim();

    if num_str.is_empty() || from_raw.is_empty() || to_raw.is_empty() {
        return None;
    }

    let val: f64 = num_str.parse().ok()?;
    if !val.is_finite() {
        return None;
    }

    let from = normalize_unit(from_raw)?;
    let to = normalize_unit(to_raw)?;

    let (converted, to_label) = convert_units(val, from, to)?;
    if !converted.is_finite() {
        return None;
    }

    let num_fmt = format_number(converted)?;
    Some(CalcResult {
        expression: body.to_string(),
        display: format!("= {} {}", num_fmt, to_label),
        copy_value: num_fmt,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Km,
    Mi,
    Kg,
    Lb,
    C,
    F,
    Tb,
    Gb,
    Mb,
    Cm,
    In,
}

fn normalize_unit(s: &str) -> Option<Unit> {
    match s.trim().trim_start_matches('°') {
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => Some(Unit::Km),
        "mi" | "mile" | "miles" => Some(Unit::Mi),
        "kg" | "kilogram" | "kilograms" | "kgs" => Some(Unit::Kg),
        "lb" | "lbs" | "pound" | "pounds" => Some(Unit::Lb),
        "c" | "celsius" | "degc" => Some(Unit::C),
        "f" | "fahrenheit" | "degf" => Some(Unit::F),
        "tb" | "terabyte" | "terabytes" => Some(Unit::Tb),
        "gb" | "gigabyte" | "gigabytes" => Some(Unit::Gb),
        "mb" | "megabyte" | "megabytes" => Some(Unit::Mb),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Some(Unit::Cm),
        "in" | "inch" | "inches" => Some(Unit::In),
        _ => None,
    }
}

fn unit_label(u: Unit) -> &'static str {
    match u {
        Unit::Km => "km",
        Unit::Mi => "mi",
        Unit::Kg => "kg",
        Unit::Lb => "lb",
        Unit::C => "°C",
        Unit::F => "°F",
        Unit::Tb => "TB",
        Unit::Gb => "GB",
        Unit::Mb => "MB",
        Unit::Cm => "cm",
        Unit::In => "in",
    }
}

fn convert_units(val: f64, from: Unit, to: Unit) -> Option<(f64, &'static str)> {
    if from == to {
        return Some((val, unit_label(to)));
    }
    let result = match (from, to) {
        // Length
        (Unit::Km, Unit::Mi) => val * 0.621371192237334,
        (Unit::Mi, Unit::Km) => val / 0.621371192237334,
        (Unit::Cm, Unit::In) => val / 2.54,
        (Unit::In, Unit::Cm) => val * 2.54,
        (Unit::Km, Unit::Cm) => val * 100_000.0,
        (Unit::Cm, Unit::Km) => val / 100_000.0,
        (Unit::Mi, Unit::In) => val * 63_360.0,
        (Unit::In, Unit::Mi) => val / 63_360.0,
        (Unit::Km, Unit::In) => val * 100_000.0 / 2.54,
        (Unit::In, Unit::Km) => val * 2.54 / 100_000.0,
        (Unit::Mi, Unit::Cm) => val * 160_934.4,
        (Unit::Cm, Unit::Mi) => val / 160_934.4,
        // Mass
        (Unit::Kg, Unit::Lb) => val * 2.2046226218487757,
        (Unit::Lb, Unit::Kg) => val / 2.2046226218487757,
        // Temperature
        (Unit::C, Unit::F) => val * 9.0 / 5.0 + 32.0,
        (Unit::F, Unit::C) => (val - 32.0) * 5.0 / 9.0,
        // Data (Windows binary 1024-based)
        (Unit::Tb, Unit::Gb) => val * 1024.0,
        (Unit::Gb, Unit::Tb) => val / 1024.0,
        (Unit::Gb, Unit::Mb) => val * 1024.0,
        (Unit::Mb, Unit::Gb) => val / 1024.0,
        (Unit::Tb, Unit::Mb) => val * 1024.0 * 1024.0,
        (Unit::Mb, Unit::Tb) => val / (1024.0 * 1024.0),
        _ => return None,
    };
    Some((result, unit_label(to)))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    RadixNumber(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b'0' if i + 1 < bytes.len()
                && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B') =>
            {
                let is_hex = matches!(bytes[i + 1], b'x' | b'X');
                i += 2;
                let start = i;
                while i < bytes.len() {
                    let c = bytes[i];
                    let ok = if is_hex {
                        c.is_ascii_hexdigit() || c == b'_'
                    } else {
                        c == b'0' || c == b'1' || c == b'_'
                    };
                    if ok {
                        i += 1;
                    } else {
                        break;
                    }
                }
                let raw = input[start..i].replace('_', "");
                if raw.is_empty() {
                    return None;
                }
                let radix = if is_hex { 16 } else { 2 };
                let parsed = u64::from_str_radix(&raw, radix).ok()?;
                tokens.push(Token::RadixNumber(parsed as f64));
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut seen_dot = b == b'.';
                i += 1;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c.is_ascii_digit() || c == b'_' {
                        i += 1;
                    } else if c == b'.' && !seen_dot {
                        seen_dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let raw = input[start..i].replace('_', "");
                if raw == "." || raw.is_empty() {
                    return None;
                }
                let num: f64 = raw.parse().ok()?;
                if !num.is_finite() {
                    return None;
                }
                tokens.push(Token::Number(num));
            }
            _ => return None,
        }
    }

    Some(tokens)
}

const MAX_DEPTH: usize = 64;

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn parse_expr(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_term(depth + 1)?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.pos += 1;
                    let rhs = self.parse_term(depth + 1)?;
                    lhs += rhs;
                }
                Token::Minus => {
                    self.pos += 1;
                    let rhs = self.parse_term(depth + 1)?;
                    lhs -= rhs;
                }
                _ => break,
            }
            if !lhs.is_finite() {
                return None;
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_power(depth + 1)?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    let rhs = self.parse_power(depth + 1)?;
                    lhs *= rhs;
                }
                Token::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.pos += 1;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
            if !lhs.is_finite() {
                return None;
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let base = self.parse_unary(depth + 1)?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            // Right-associative exponentiation
            let exp = self.parse_power(depth + 1)?;
            let res = base.powf(exp);
            if !res.is_finite() {
                return None;
            }
            return Some(res);
        }
        Some(base)
    }

    fn parse_unary(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            Token::Plus => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            Token::Minus => {
                self.pos += 1;
                let v = self.parse_unary(depth + 1)?;
                Some(-v)
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            Token::Number(n) | Token::RadixNumber(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::LParen => {
                self.pos += 1;
                let inner = self.parse_expr(depth + 1)?;
                if !matches!(self.peek(), Some(Token::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            _ => None,
        }
    }
}

fn format_number(v: f64) -> Option<String> {
    if !v.is_finite() {
        return None;
    }
    let clean = if v.abs() < 1e-12 { 0.0 } else { v };

    // Clean integer display when exact (within float epsilon) and in safe range.
    if clean.abs() < 1e15 && (clean - clean.round()).abs() < 1e-9 {
        return Some(format!("{}", clean.round() as i64));
    }

    // Round to 6 decimal places to eliminate binary float artifacts like 0.30000000000000004.
    let s = format!("{:.6}", clean);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        Some("0".to_string())
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_non_math_queries() {
        assert!(evaluate_query("").is_none());
        assert!(evaluate_query("chrome").is_none());
        assert!(evaluate_query("2026").is_none());
        assert!(evaluate_query("rustbar settings").is_none());
    }

    #[test]
    fn evaluates_basic_arithmetic_and_precedence() {
        let r = evaluate_query("2 + 3 * 4").unwrap();
        assert_eq!(r.copy_value, "14");
        assert_eq!(r.display, "= 14");

        let r = evaluate_query("=(2 + 3) * 4").unwrap();
        assert_eq!(r.copy_value, "20");

        let r = evaluate_query("-5 + 12 / 3").unwrap();
        assert_eq!(r.copy_value, "-1");

        let r = evaluate_query("10 % 3").unwrap();
        assert_eq!(r.copy_value, "1");

        let r = evaluate_query("2 ^ 3 ^ 2").unwrap();
        assert_eq!(r.copy_value, "512");

        let r = evaluate_query("0.1 + 0.2").unwrap();
        assert_eq!(r.copy_value, "0.3");
    }

    #[test]
    fn evaluates_hex_and_binary() {
        let r = evaluate_query("0xff").unwrap();
        assert_eq!(r.copy_value, "255");

        let r = evaluate_query("0b1010").unwrap();
        assert_eq!(r.copy_value, "10");

        let r = evaluate_query("0x10 + 0b101").unwrap();
        assert_eq!(r.copy_value, "21");
    }

    #[test]
    fn evaluates_unit_conversions() {
        let r = evaluate_query("100 c to f").unwrap();
        assert_eq!(r.copy_value, "212");
        assert_eq!(r.display, "= 212 °F");

        let r = evaluate_query("-40 f in c").unwrap();
        assert_eq!(r.copy_value, "-40");

        let r = evaluate_query("2 gb to mb").unwrap();
        assert_eq!(r.copy_value, "2048");
        assert_eq!(r.display, "= 2048 MB");

        let r = evaluate_query("1 tb to gb").unwrap();
        assert_eq!(r.copy_value, "1024");

        let r = evaluate_query("2.54 cm to in").unwrap();
        assert_eq!(r.copy_value, "1");

        let r = evaluate_query("10 km to mi").unwrap();
        assert!(r.copy_value.starts_with("6.2137"));

        let r = evaluate_query("1 kg to lb").unwrap();
        assert!(r.copy_value.starts_with("2.2046"));
    }

    #[test]
    fn handles_errors_safely_without_panicking() {
        assert!(evaluate_query("1 / 0").is_none());
        assert!(evaluate_query("5 % 0").is_none());
        assert!(evaluate_query("((1 + 2)").is_none());
        assert!(evaluate_query("1 + * 2").is_none());
        assert!(evaluate_query("999 ^ 999").is_none());
        assert!(evaluate_query("10 km to kg").is_none());
        assert!(evaluate_query("0x").is_none());
    }
}
