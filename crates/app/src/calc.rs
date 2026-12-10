// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sums in number boxes: type `90-20.3`, `3*25+2`, `(200-10)/4` and the box
//! takes the answer.

/// A number box that understands sums (see [`parse`]).
pub fn drag<Num: egui::emath::Numeric>(value: &mut Num) -> egui::DragValue<'_> {
    egui::DragValue::new(value).custom_parser(parse)
}

/// Works out a typed sum: `+ - * /`, `x` or `×` for times, `^` for powers,
/// brackets, and a decimal comma. Units typed after it (`mm`, `%`, `°`,
/// `mm/min`) are ignored. `None` if it isn't a sum.
pub fn parse(text: &str) -> Option<f64> {
    let text = strip_unit(text.trim());
    let tokens = tokens(&text)?;
    if tokens.is_empty() {
        return None;
    }
    let mut p = Parser { t: &tokens, i: 0 };
    let v = p.sum()?;
    (p.i == tokens.len() && v.is_finite()).then_some(v)
}

fn strip_unit(s: &str) -> String {
    let mut s = s.to_string();
    loop {
        let before = s.len();
        let t = s.trim_end_matches(|c: char| {
            c.is_alphabetic() && c != 'x' && c != 'X' || "%°µ\"' ".contains(c)
        });
        // Letters were cut: a "/" before them was part of the unit (mm/min).
        let cut = t.len() < s.len();
        let t = if cut { t.trim_end_matches('/') } else { t };
        s = t.trim_end().to_string();
        if s.len() == before {
            break;
        }
    }
    // A trailing x (as in "3x") is not a unit.
    s
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
}

fn tokens(s: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '_' => i += 1,
            '0'..='9' | '.' | ',' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',')
                {
                    i += 1;
                }
                let mut n: String = chars[start..i].iter().collect();
                n = n.replace(',', ".");
                // 1e3
                if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                    let mut j = i + 1;
                    if j < chars.len() && (chars[j] == '-' || chars[j] == '+') {
                        j += 1;
                    }
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        while j < chars.len() && chars[j].is_ascii_digit() {
                            j += 1;
                        }
                        n.extend(&chars[i..j]);
                        i = j;
                    }
                }
                out.push(Tok::Num(n.parse().ok()?));
            }
            '+' | '-' | '*' | '/' | '(' | ')' | '^' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '−' | '–' => {
                out.push(Tok::Op('-'));
                i += 1;
            }
            'x' | 'X' | '×' | '·' => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '÷' | ':' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Tok> {
        self.t.get(self.i).copied()
    }

    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.product()?;
            } else if self.eat('-') {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        loop {
            if self.eat('*') {
                v *= self.power()?;
            } else if self.eat('/') {
                let d = self.power()?;
                if d == 0.0 {
                    return None;
                }
                v /= d;
            } else if matches!(self.peek(), Some(Tok::Op('('))) {
                // 2(3+4)
                v *= self.power()?;
            } else {
                return Some(v);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.eat('^') {
            let e = self.power()?;
            return Some(base.powf(e));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        if self.eat('-') {
            return Some(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        match self.peek()? {
            Tok::Num(n) => {
                self.i += 1;
                Some(n)
            }
            Tok::Op('(') => {
                self.i += 1;
                let v = self.sum()?;
                // A missing ")" at the end is forgiven.
                let _ = self.eat(')');
                Some(v)
            }
            Tok::Op(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-9)
    }

    #[test]
    fn sums() {
        assert!(close(parse("90-20.3"), 69.7));
        assert!(close(parse("3*25+2"), 77.0));
        assert!(close(parse("(200-10)/4"), 47.5));
        assert!(close(parse("2^3"), 8.0));
        assert!(close(parse("-5 + 2"), -3.0));
        assert!(close(parse("12,5"), 12.5));
        assert!(close(parse("3x4"), 12.0));
        assert!(close(parse("2(3+4)"), 14.0));
        assert!(close(parse("10 mm"), 10.0));
        assert!(close(parse("100+50 mm/min"), 150.0));
        assert!(close(parse("50%"), 50.0));
        assert!(close(parse("1e3"), 1000.0));
        assert!(close(parse("(1+2"), 3.0));
        assert_eq!(parse(""), None);
        assert_eq!(parse("abc"), None);
        assert_eq!(parse("1/0"), None);
        assert_eq!(parse("2*"), None);
    }
}
