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

    fn compare(&mut self) -> Option<()> {
        self.binary(&[&["=", "<>", "<", ">", "<=", ">="], &["+", "-"], &["*", "/"]])
    }

    fn binary(&mut self, levels: &[&[&str]]) -> Option<()> {
        let Some((signs, rest)) = levels.split_first() else { return self.primary() };
        self.binary(rest)?;
        while let Some(sign) = self.sign(signs) {
            self.formula.text += &sign;
            self.binary(rest)?;
        }
        Some(())
    }

    /// `A1:B2`, only where a function takes a range.
    fn range(&mut self) -> Option<bool> {
        let [Token::Cell(from, top, left), Token::Sign(colon), Token::Cell(to, bottom, right), ..] =
            &self.tokens[self.at..]
        else {
            return Some(false);
        };
        if colon != ":" {
            return Some(false);
        }
        self.formula.text += &format!("{from}:{to}");
        self.formula.reads.push((*top.min(bottom), *top.max(bottom), *left.min(right), *left.max(right)));
        self.at += 3;
        Some(true)
    }

    fn call(&mut self, name: &str) -> Option<()> {
        let many = matches!(name, "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT");
        let (least, most) = match name {
            "IF" => (2, 3),
            "ROUND" => (1, 2),
            _ if many => (1, 200),
            _ => return None,
        };
        self.formula.text += name;
        self.need("(")?;
        let mut count = 0;
        loop {
            if !(many && self.range()?) {
                self.compare()?;
            }
            count += 1;
            if self.sign(&[",", ";"]).is_none() {
                break;
            }
            self.formula.text.push(',');
        }
        // A spreadsheet wants the number of places said.
        if name == "ROUND" && count == 1 {
            self.formula.text += ",0";
        }
        (least..=most).contains(&count).then_some(())?;
        self.need(")")
    }

    fn primary(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= 60).then_some(())?;
        if let Some(sign) = self.sign(&["-", "+"]) {
            self.formula.text += &sign;
            self.primary()?;
        } else if self.sign(&["("]).is_some() {
            self.formula.text.push('(');
            self.compare()?;
            self.need(")")?;
        } else {
            let token = self.tokens.get(self.at)?;
            self.at += 1;
            match token {
                Token::Number(text) | Token::Words(text) => self.formula.text += &text.clone(),
                Token::Cell(text, row, column) => {
                    let (text, row, column) = (text.clone(), *row, *column);
                    self.formula.text += &text;
                    self.formula.reads.push((row, row, column, column));
                }
                Token::Name(name) if name == "TRUE" || name == "FALSE" => self.formula.text += &name.clone(),
                Token::Name(name) => self.call(&name.clone())?,
                Token::Sign(_) => return None,
            }
        }
        self.depth -= 1;
        Some(())
    }
}

/// The formula a cell holds, when it is one that can be taken along.
pub(super) fn read(cell: &str) -> Option<Formula> {
    let source = cell.strip_prefix('=').filter(|source| source.len() <= 2000)?;
    let formula = Formula { text: String::new(), reads: vec![] };
    let mut reader = Reader { tokens: tokens(source)?, at: 0, depth: 0, formula };
    reader.compare()?;
    (reader.at == reader.tokens.len()).then_some(reader.formula)
}
