//! The formulas of a table page, written for a spreadsheet. Only the small language of the app's own
//! tables passes: numbers, words, cells of the same sheet, arithmetic, comparisons and seven functions.
//! Nothing in it can reach outside the sheet, so anything else stays words.

use std::sync::LazyLock;

use regex::Regex;

/// Cells a formula reads: top, bottom, left, right, counted from nothing.
pub(super) type Area = (usize, usize, usize, usize);

#[derive(Debug, PartialEq)]
pub(super) struct Formula {
    /// As the file holds it, without the leading `=`.
    pub text: String,
    pub reads: Vec<Area>,
    pub expr: Expr,
}

/// A formula as it is worked out.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Expr {
    Value(Value),
    Cell(usize, usize),
    Range(Area),
    Minus(Box<Expr>),
    Two(String, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Number(f64),
    Words(String),
    Truth(bool),
    Empty,
}

impl Value {
    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Truth(truth) => Some(f64::from(u8::from(*truth))),
            Self::Words(words) => words.trim().parse().ok().filter(|n: &f64| n.is_finite()),
            Self::Empty => Some(0.0),
        }
    }
}

/// As a spreadsheet orders values: numbers, then words without capitals, then false and true.
fn compare(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    let rank = |value: &Value| match value {
        Value::Number(_) | Value::Empty => 0,
        Value::Words(_) => 1,
        Value::Truth(_) => 2,
    };
    match (left, right) {
        (Value::Words(a), Value::Words(b)) => Some(a.to_lowercase().cmp(&b.to_lowercase())),
        (Value::Words(a), Value::Empty) => Some(a.as_str().cmp("")),
        (Value::Empty, Value::Words(b)) => Some("".cmp(b.as_str())),
        _ if rank(left) != rank(right) => Some(rank(left).cmp(&rank(right))),
        _ => left.number()?.partial_cmp(&right.number()?),
    }
}

/// Fifteen digits, as a spreadsheet keeps them, so that 0.1 and 0.2 make 0.3.
fn number(value: f64) -> Option<Value> {
    let value: f64 = format!("{value:.14e}").parse().ok()?;
    value.is_finite().then_some(Value::Number(value))
}

/// The answer, or `None` when there is none. `cell` gives `None` for a cell that has no answer.
pub(super) fn value(expr: &Expr, cell: &dyn Fn(usize, usize) -> Option<Value>, rows: usize) -> Option<Value> {
    let one = |expr: &Expr| value(expr, cell, rows);
    match expr {
        Expr::Value(value) => Some(value.clone()),
        Expr::Cell(row, column) => cell(*row, *column),
        Expr::Range(_) => None,
        Expr::Minus(inner) => number(-one(inner)?.number()?),
        Expr::Two(sign, left, right) => {
            let (left, right) = (one(left)?, one(right)?);
            let both = || Some((left.number()?, right.number()?));
            let order = || compare(&left, &right);
            match sign.as_str() {
                "+" => both().and_then(|(a, b)| number(a + b)),
                "-" => both().and_then(|(a, b)| number(a - b)),
                "*" => both().and_then(|(a, b)| number(a * b)),
                "/" => both().and_then(|(a, b)| number(a / b)),
                "=" => Some(Value::Truth(order()?.is_eq())),
                "<>" => Some(Value::Truth(order()?.is_ne())),
                "<" => Some(Value::Truth(order()?.is_lt())),
                ">" => Some(Value::Truth(order()?.is_gt())),
                "<=" => Some(Value::Truth(order()?.is_le())),
                ">=" => Some(Value::Truth(order()?.is_ge())),
                _ => None,
            }
        }
        Expr::Call(name, parts) if name == "IF" => {
            let chosen = if one(parts.first()?)?.number()? != 0.0 { parts.get(1) } else { parts.get(2) };
            chosen.map_or(Some(Value::Truth(false)), one)
        }
        Expr::Call(name, parts) if name == "ROUND" => {
            let value = one(parts.first()?)?.number()?;
            let places = parts.get(1).map_or(Some(0.0), |part| one(part)?.number())?;
            let scale = 10f64.powi(places.clamp(-30.0, 30.0) as i32);
            // Halves go away from nothing, also those a computer holds a hair below the half.
            let scaled = value * scale;
            number((scaled + scaled * 1e-12).round() / scale)
        }
        Expr::Call(name, parts) => {
            let mut numbers = vec![];
            for part in parts {
                // A cell named on its own counts like one of a range, as in a spreadsheet.
                let area = match part {
                    Expr::Range(area) => Some(*area),
                    Expr::Cell(row, column) => Some((*row, *row, *column, *column)),
                    _ => None,
                };
                if let Some((top, bottom, left, right)) = area {
                    // Words and empty cells in a range do not count.
                    for row in top..rows.min(bottom + 1) {
                        for column in left..=right {
                            if let Value::Number(n) = cell(row, column)? {
                                numbers.push(n);
                            }
                        }
                    }
                } else {
                    numbers.push(one(part)?.number()?);
                }
            }
            let count = numbers.len() as f64;
            let sum: f64 = numbers.iter().sum();
            number(match name.as_str() {
                "SUM" => sum,
                "COUNT" => count,
                "AVERAGE" => sum / count,
                "MIN" => numbers.into_iter().reduce(f64::min).unwrap_or(0.0),
                "MAX" => numbers.into_iter().reduce(f64::max).unwrap_or(0.0),
                _ => return None,
            })
        }
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    Number(String),
    Words(String),
    Cell(String, usize, usize),
    Name(String),
    Sign(String),
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?:(\s+)|("(?:[^"]|"")*")|((?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?)|(\$?([A-Za-z]{1,3})\$?(\d{1,7}))|([A-Za-z_][A-Za-z\d_]*)|(<>|<=|>=|[-+*/()=<>,;:]))"#,
    )
    .expect("token")
});

fn tokens(mut source: &str) -> Option<Vec<Token>> {
    let mut out = vec![];
    while !source.is_empty() {
        let found = TOKEN.captures(source)?;
        let whole = found.get(0)?.as_str();
        source = &source[whole.len()..];
        if found.get(2).is_some() {
            (whole.len() <= 250).then(|| out.push(Token::Words(whole.into())))?;
        } else if found.get(3).is_some() {
            out.push(Token::Number(whole.into()));
        } else if found.get(4).is_some() {
            // A name that goes on, such as A1B, is no cell.
            if source.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            let column = found[5].to_ascii_uppercase().bytes().fold(0, |sum, letter| sum * 26 + usize::from(letter - b'A') + 1);
            let row: usize = found[6].parse().ok()?;
            (column <= 702 && (1..=1_000_000).contains(&row)).then_some(())?;
            out.push(Token::Cell(whole.to_ascii_uppercase(), row - 1, column - 1));
        } else if found.get(7).is_some() {
            out.push(Token::Name(whole.to_ascii_uppercase()));
        } else if found.get(8).is_some() {
            out.push(Token::Sign(whole.into()));
        }
    }
    Some(out)
}

struct Reader {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    formula: Formula,
}

impl Reader {
    fn sign(&mut self, wanted: &[&str]) -> Option<String> {
        let Some(Token::Sign(sign)) = self.tokens.get(self.at) else { return None };
        let found = wanted.contains(&sign.as_str()).then(|| sign.clone())?;
        self.at += 1;
        Some(found)
    }

    fn need(&mut self, sign: &str) -> Option<()> {
        self.sign(&[sign]).map(|_| self.formula.text += sign)
    }

    fn compare(&mut self) -> Option<Expr> {
        self.binary(&[&["=", "<>", "<", ">", "<=", ">="], &["+", "-"], &["*", "/"]])
    }

    fn binary(&mut self, levels: &[&[&str]]) -> Option<Expr> {
        let Some((signs, rest)) = levels.split_first() else { return self.primary() };
        let mut left = self.binary(rest)?;
        while let Some(sign) = self.sign(signs) {
            self.formula.text += &sign;
            left = Expr::Two(sign, Box::new(left), Box::new(self.binary(rest)?));
        }
        Some(left)
    }

    /// `A1:B2`, only where a function takes a range.
    fn range(&mut self) -> Option<Expr> {
        let [Token::Cell(from, top, left), Token::Sign(colon), Token::Cell(to, bottom, right), ..] =
            &self.tokens[self.at..]
        else {
            return None;
        };
        if colon != ":" {
            return None;
        }
        self.formula.text += &format!("{from}:{to}");
        let area = (*top.min(bottom), *top.max(bottom), *left.min(right), *left.max(right));
        self.formula.reads.push(area);
        self.at += 3;
        Some(Expr::Range(area))
    }

    fn call(&mut self, name: &str) -> Option<Expr> {
        let many = matches!(name, "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT");
        let (least, most) = match name {
            "IF" => (2, 3),
            "ROUND" => (1, 2),
            _ if many => (1, 200),
            _ => return None,
        };
        self.formula.text += name;
        self.need("(")?;
        let mut parts = vec![];
        loop {
            let range = if many { self.range() } else { None };
            parts.push(match range {
                Some(range) => range,
                None => self.compare()?,
            });
            if self.sign(&[",", ";"]).is_none() {
                break;
            }
            self.formula.text.push(',');
        }
        // A spreadsheet wants the number of places said.
        if name == "ROUND" && parts.len() == 1 {
            self.formula.text += ",0";
        }
        (least..=most).contains(&parts.len()).then_some(())?;
        self.need(")")?;
        Some(Expr::Call(name.into(), parts))
    }

    fn primary(&mut self) -> Option<Expr> {
        self.depth += 1;
        (self.depth <= 60).then_some(())?;
        let expr = if let Some(sign) = self.sign(&["-", "+"]) {
            self.formula.text += &sign;
            let inner = self.primary()?;
            if sign == "-" { Expr::Minus(Box::new(inner)) } else { inner }
        } else if self.sign(&["("]).is_some() {
            self.formula.text.push('(');
            let inner = self.compare()?;
            self.need(")")?;
            inner
        } else {
            let token = self.tokens.get(self.at)?;
            self.at += 1;
            match token {
                Token::Number(text) => {
                    let value = text.parse().ok()?;
                    self.formula.text += &text.clone();
                    Expr::Value(Value::Number(value))
                }
                Token::Words(text) => {
                    let words = text[1..text.len() - 1].replace("\"\"", "\"");
                    self.formula.text += &text.clone();
                    Expr::Value(Value::Words(words))
                }
                Token::Cell(text, row, column) => {
                    let (text, row, column) = (text.clone(), *row, *column);
                    self.formula.text += &text;
                    self.formula.reads.push((row, row, column, column));
                    Expr::Cell(row, column)
                }
                Token::Name(name) if name == "TRUE" || name == "FALSE" => {
                    let truth = name == "TRUE";
                    self.formula.text += &name.clone();
                    Expr::Value(Value::Truth(truth))
                }
                Token::Name(name) => self.call(&name.clone())?,
                Token::Sign(_) => return None,
            }
        };
        self.depth -= 1;
        Some(expr)
    }
}

/// The formula a cell holds, when it is one that can be taken along.
pub(super) fn read(cell: &str) -> Option<Formula> {
    let source = cell.strip_prefix('=').filter(|source| source.len() <= 2000)?;
    let formula = Formula { text: String::new(), reads: vec![], expr: Expr::Value(Value::Empty) };
    let mut reader = Reader { tokens: tokens(source)?, at: 0, depth: 0, formula };
    let expr = reader.compare()?;
    (reader.at == reader.tokens.len()).then_some(Formula { expr, ..reader.formula })
}
