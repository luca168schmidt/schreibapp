//! Boolesche Ausdrücke für Wahrheitstabelle, KV-Diagramm und Zeitdiagramm.
//!
//! Schreibweisen (gemischt erlaubt):
//! - NICHT: `!A`, `~A`, `¬A`, `not A`, `A'`
//! - UND: `A & B`, `A * B`, `A · B`, `A ∧ B`, `A and B`, `A B` (nebeneinander)
//! - ODER: `A | B`, `A + B`, `A ∨ B`, `A or B`
//! - XOR: `A ^ B`, `A ⊕ B`, `A xor B`
//! - Konstanten `0` und `1`, Klammern.
//!
//! Rangfolge: NICHT > UND > XOR > ODER.

use std::fmt;

/// Höchstzahl der Variablen (Wahrheitstabelle mit 64 Zeilen).
pub const MAX_VARS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicError(pub String);

impl fmt::Display for LogicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LogicError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoolExpr {
    Const(bool),
    /// Index in [`Formula::vars`].
    Var(usize),
    Not(Box<BoolExpr>),
    And(Box<BoolExpr>, Box<BoolExpr>),
    Or(Box<BoolExpr>, Box<BoolExpr>),
    Xor(Box<BoolExpr>, Box<BoolExpr>),
}

impl BoolExpr {
    /// Auswerten; `values[i]` ist der Wert von Variable `i`.
    #[must_use]
    pub fn eval(&self, values: &[bool]) -> bool {
        match self {
            Self::Const(b) => *b,
            Self::Var(i) => values.get(*i).copied().unwrap_or(false),
            Self::Not(a) => !a.eval(values),
            Self::And(a, b) => a.eval(values) && b.eval(values),
            Self::Or(a, b) => a.eval(values) || b.eval(values),
            Self::Xor(a, b) => a.eval(values) != b.eval(values),
        }
    }
}

/// Ein geparster Ausdruck mit seinen Variablen (in Reihenfolge des ersten Auftretens,
/// danach alphabetisch sortiert).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    pub vars: Vec<String>,
    pub expr: BoolExpr,
}

impl Formula {
    /// Variablenwerte der Zeile `row` (Variable 0 ist das höchstwertige Bit).
    #[must_use]
    pub fn row_values(&self, row: usize) -> Vec<bool> {
        let n = self.vars.len();
        (0..n).map(|i| (row >> (n - 1 - i)) & 1 == 1).collect()
    }

    /// Ausgabe für alle 2^n Zeilen.
    #[must_use]
    pub fn outputs(&self) -> Vec<bool> {
        (0..1usize << self.vars.len())
            .map(|r| self.expr.eval(&self.row_values(r)))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Const(bool),
    Not,
    PostNot,
    And,
    Or,
    Xor,
    LParen,
    RParen,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, LogicError> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let mut name = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_alphanumeric() || d == '_' {
                    name.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(match name.to_lowercase().as_str() {
                "not" | "nicht" => Tok::Not,
                "and" | "und" => Tok::And,
                "or" | "oder" => Tok::Or,
                "xor" => Tok::Xor,
                _ => Tok::Ident(name),
            });
            continue;
        }
        chars.next();
        out.push(match c {
            '0' => Tok::Const(false),
            '1' => Tok::Const(true),
            '!' | '~' | '¬' => Tok::Not,
            '\'' | '’' => Tok::PostNot,
            '&' | '*' | '·' | '∧' | '⋅' => Tok::And,
            '|' | '+' | '∨' => Tok::Or,
            '^' | '⊕' => Tok::Xor,
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            other => return Err(LogicError(format!("Unerwartetes Zeichen „{other}“"))),
        });
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    vars: Vec<String>,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn or(&mut self) -> Result<BoolExpr, LogicError> {
        let mut a = self.xor()?;
        while self.peek() == Some(&Tok::Or) {
            self.pos += 1;
            let b = self.xor()?;
            a = BoolExpr::Or(Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn xor(&mut self) -> Result<BoolExpr, LogicError> {
        let mut a = self.and()?;
        while self.peek() == Some(&Tok::Xor) {
            self.pos += 1;
            let b = self.and()?;
            a = BoolExpr::Xor(Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn and(&mut self) -> Result<BoolExpr, LogicError> {
        let mut a = self.not()?;
        loop {
            match self.peek() {
                Some(Tok::And) => {
                    self.pos += 1;
                }
                // Nebeneinander = UND.
                Some(Tok::Ident(_) | Tok::Const(_) | Tok::Not | Tok::LParen) => {}
                _ => break,
            }
            let b = self.not()?;
            a = BoolExpr::And(Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn not(&mut self) -> Result<BoolExpr, LogicError> {
        if self.peek() == Some(&Tok::Not) {
            self.pos += 1;
            let a = self.not()?;
            return Ok(BoolExpr::Not(Box::new(a)));
        }
        let mut a = self.atom()?;
        while self.peek() == Some(&Tok::PostNot) {
            self.pos += 1;
            a = BoolExpr::Not(Box::new(a));
        }
        Ok(a)
    }

    fn atom(&mut self) -> Result<BoolExpr, LogicError> {
        let tok = self.peek().cloned();
        self.pos += 1;
        match tok {
            Some(Tok::Const(b)) => Ok(BoolExpr::Const(b)),
            Some(Tok::Ident(name)) => {
                let i = match self.vars.iter().position(|v| *v == name) {
                    Some(i) => i,
                    None => {
                        self.vars.push(name);
                        self.vars.len() - 1
                    }
                };
                Ok(BoolExpr::Var(i))
            }
            Some(Tok::LParen) => {
                let e = self.or()?;
                if self.peek() != Some(&Tok::RParen) {
                    return Err(LogicError("Schließende Klammer fehlt".into()));
                }
                self.pos += 1;
                Ok(e)
            }
            Some(Tok::RParen) => Err(LogicError("Klammer ohne Inhalt".into())),
            None => Err(LogicError("Ausdruck endet unerwartet".into())),
            Some(_) => Err(LogicError("Operator ohne Operand".into())),
        }
    }
}

fn remap(e: BoolExpr, map: &[usize]) -> BoolExpr {
    let r = |b: Box<BoolExpr>| Box::new(remap(*b, map));
    match e {
        BoolExpr::Const(b) => BoolExpr::Const(b),
        BoolExpr::Var(i) => BoolExpr::Var(map.get(i).copied().unwrap_or(i)),
        BoolExpr::Not(a) => BoolExpr::Not(r(a)),
        BoolExpr::And(a, b) => BoolExpr::And(r(a), r(b)),
        BoolExpr::Or(a, b) => BoolExpr::Or(r(a), r(b)),
        BoolExpr::Xor(a, b) => BoolExpr::Xor(r(a), r(b)),
    }
}

/// Liest einen booleschen Ausdruck; `Y =` o. Ä. davor wird ignoriert.
/// Variablen werden alphabetisch sortiert (A, B, C …).
///
/// # Errors
/// Bei Syntaxfehlern oder mehr als [`MAX_VARS`] Variablen.
pub fn parse(src: &str) -> Result<Formula, LogicError> {
    let body = src.split_once('=').map_or(src, |(_, r)| r);
    let toks = tokenize(body)?;
    if toks.is_empty() {
        return Err(LogicError("Leerer Ausdruck".into()));
    }
    let mut p = Parser {
        toks,
        pos: 0,
        vars: Vec::new(),
    };
    let e = p.or()?;
    if p.pos < p.toks.len() {
        return Err(LogicError("Unerwarteter Rest im Ausdruck".into()));
    }
    if p.vars.len() > MAX_VARS {
        return Err(LogicError(format!(
            "Zu viele Variablen ({}, höchstens {MAX_VARS})",
            p.vars.len()
        )));
    }
    let mut sorted = p.vars.clone();
    sorted.sort();
    let map: Vec<usize> = p
        .vars
        .iter()
        .map(|v| sorted.iter().position(|s| s == v).unwrap_or(0))
        .collect();
    Ok(Formula {
        vars: sorted,
        expr: remap(e, &map),
    })
}

/// Name der Ausgabe: Text vor `=` oder „Y“.
#[must_use]
pub fn output_name(src: &str) -> String {
    match src.split_once('=') {
        Some((l, _)) if !l.trim().is_empty() => l.trim().to_owned(),
        _ => "Y".into(),
    }
}

/// Gray-Code der Länge `bits` (0, 1, 3, 2 …).
#[must_use]
pub fn gray(bits: usize) -> Vec<usize> {
    (0..1usize << bits).map(|i| i ^ (i >> 1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(src: &str) -> (Vec<String>, Vec<bool>) {
        match parse(src) {
            Ok(f) => (f.vars.clone(), f.outputs()),
            Err(e) => panic!("{src}: {e}"),
        }
    }

    #[test]
    fn operators_and_notations() {
        assert_eq!(table("A & B").1, [false, false, false, true]);
        assert_eq!(table("A + B").1, [false, true, true, true]);
        assert_eq!(table("A ⊕ B").1, [false, true, true, false]);
        assert_eq!(table("A B").1, table("A·B").1);
        assert_eq!(table("!A").1, [true, false]);
        assert_eq!(table("A'").1, [true, false]);
        assert_eq!(table("not (A or B)").1, [true, false, false, false]);
        // UND bindet stärker als ODER.
        assert_eq!(table("A + B C").1, table("A | (B & C)").1);
        assert_eq!(table("Y = 1").1, [true]);
    }

    #[test]
    fn variables_sorted_and_rows_msb_first() {
        let (vars, out) = table("C & !A");
        assert_eq!(vars, ["A", "C"]);
        // Zeilen: A C = 00, 01, 10, 11.
        assert_eq!(out, [false, true, false, false]);
        assert_eq!(output_name("Q = A"), "Q");
        assert_eq!(output_name("A"), "Y");
    }

    #[test]
    fn errors() {
        assert!(parse("").is_err());
        assert!(parse("A &").is_err());
        assert!(parse("(A").is_err());
        assert!(parse("A $ B").is_err());
        assert!(parse("A B C D E F G").is_err());
        assert_eq!(gray(2), [0, 1, 3, 2]);
    }
}
