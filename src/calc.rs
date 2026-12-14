//! Arithmetic in the note: typing "=" behind a calculation ("12*3+4 =") appends its result.
//! Only runs for that one key, so ordinary typing never pays for it.

/// The result for the calculation a line ends in (`line` is the text in front of the typed
/// "="), or None if there is none. Text in front of the calculation is fine ("Rent: 450+120").
pub fn result_for(line: &str) -> Option<String> {
    let line = line.trim_end();
    let tail = line.chars().rev().take_while(|c| c.is_ascii_digit() || "+-*/^()., ".contains(*c)).count();
    let mut start = line.len() - tail; // every counted character is ASCII, so this is a byte offset
    // A calculation glued to a word ("A4+1") starts after the next space instead.
    if line[..start].chars().next_back().is_some_and(|c| c.is_alphanumeric()) {
        start += line[start..].find(' ')?;
    }
    // Longest candidate first, then shorter ones starting after a space ("2. 5+3" is a list item).
    let mut candidate = &line[start..];
    loop {
        let expression = candidate.trim_start();
        if !is_date(expression) {
            if let Some(value) = evaluate(expression) {
                return format_value(value, expression.contains(','));
            }
        }
        let skip = expression.find(' ')?;
        candidate = &expression[skip..];
    }
}

/// "2026-12-14" and "12/14/2026" are dates, not sums.
fn is_date(text: &str) -> bool {
    ['-', '/'].iter().any(|&separator| {
        let parts: Vec<&str> = text.split(separator).collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn format_value(value: f64, comma: bool) -> Option<String> {
    if !value.is_finite() || value.abs() >= 1e15 {
        return None;
    }
    let mut text = format!("{value:.10}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if text == "-0" {
        text = "0".into();
    }
    Some(if comma { text.replace('.', ",") } else { text })
}

/// Value of an expression with + - * / ^, brackets and a decimal point or comma.
/// None unless it is a complete calculation with at least one operator.
fn evaluate(text: &str) -> Option<f64> {
    let mut parser = Parser { bytes: text.as_bytes(), at: 0, operators: 0, depth: 0 };
    let value = parser.sum()?;
    parser.spaces();
    (parser.at == parser.bytes.len() && parser.operators > 0).then_some(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    operators: usize,
    depth: usize,
}

impl Parser<'_> {
    fn spaces(&mut self) {
        while self.bytes.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.spaces();
        self.bytes.get(self.at).copied()
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.at += 1;
            self.operators += 1;
            let right = self.product()?;
            value = if op == b'+' { value + right } else { value - right };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.signed()?;
        while let Some(op @ (b'*' | b'/')) = self.peek() {
            self.at += 1;
            self.operators += 1;
            let right = self.signed()?;
            value = if op == b'*' { value * right } else { value / right };
        }
        Some(value)
    }

    /// A leading minus binds weaker than a power: -2^2 is -4. It has to touch its number,
    /// so the dash of a list item ("- 3*7") is not taken for one.
    fn signed(&mut self) -> Option<f64> {
        if self.peek() == Some(b'-') && self.bytes.get(self.at + 1) != Some(&b' ') {
            self.at += 1;
            return Some(-self.signed()?);
        }
        let base = self.atom()?;
        if self.peek() == Some(b'^') {
            self.at += 1;
            self.operators += 1;
            return Some(base.powf(self.signed()?));
        }
        Some(base)
    }

    fn atom(&mut self) -> Option<f64> {
        if self.peek()? == b'(' {
            self.at += 1;
            self.depth += 1;
            if self.depth > 32 {
                return None;
            }
            let value = self.sum()?;
            self.depth -= 1;
            if self.peek()? != b')' {
                return None;
            }
            self.at += 1;
            return Some(value);
        }
        let digits = |parser: &mut Self| {
            let from = parser.at;
            while parser.bytes.get(parser.at).is_some_and(|b| b.is_ascii_digit()) {
                parser.at += 1;
            }
            parser.at - from
        };
        let from = self.at;
        let whole = digits(self);
        let mut number = String::from_utf8_lossy(&self.bytes[from..self.at]).into_owned();
        // A point or comma only counts as the decimal mark with digits behind it.
        if matches!(self.bytes.get(self.at), Some(b'.' | b',')) && self.bytes.get(self.at + 1).is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
            let fraction_from = self.at;
            digits(self);
            number.push('.');
            number.push_str(&String::from_utf8_lossy(&self.bytes[fraction_from..self.at]));
            // "1.000,50" or "14.12.2026": not a plain number.
            if matches!(self.bytes.get(self.at), Some(b'.' | b',')) {
                return None;
            }
        } else if whole == 0 {
            return None;
        }
        number.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(line: &str) -> Option<String> {
        result_for(line)
    }

    #[test]
    fn sums_follow_the_usual_rules() {
        assert_eq!(result("12*3+4 "), Some("40".into()));
        assert_eq!(result("(1+2)*3"), Some("9".into()));
        assert_eq!(result("2^3^2"), Some("512".into()));
        assert_eq!(result("-2^2"), Some("-4".into()));
        assert_eq!(result("10/4"), Some("2.5".into()));
        assert_eq!(result("1/3"), Some("0.3333333333".into()));
        assert_eq!(result("0.1+0.2"), Some("0.3".into()));
        assert_eq!(result("5-5"), Some("0".into()));
    }

    #[test]
    fn a_comma_in_the_sum_gives_a_comma_in_the_result() {
        assert_eq!(result("1,5*3"), Some("4,5".into()));
        assert_eq!(result("19,99 + 0,01"), Some("20".into()));
    }

    #[test]
    fn text_in_front_of_the_sum_is_left_alone() {
        assert_eq!(result("Miete: 450+120 "), Some("570".into()));
        assert_eq!(result("Zimmer 3 + 4"), Some("7".into()));
        assert_eq!(result("2. 5+3"), Some("8".into()));
        assert_eq!(result("- 3*7"), Some("21".into()));
    }

    #[test]
    fn no_result_where_there_is_no_sum() {
        assert_eq!(result("a "), None);
        assert_eq!(result("42"), None);
        assert_eq!(result("x == "), None);
        assert_eq!(result("5/0"), None);
        assert_eq!(result("3 +"), None);
        assert_eq!(result("(1+2"), None);
        assert_eq!(result("2026-12-14"), None);
        assert_eq!(result("12/14/2026"), None);
        assert_eq!(result("14.12.2026"), None);
        assert_eq!(result("1.000,50+1"), None);
        assert_eq!(result(""), None);
    }
}
