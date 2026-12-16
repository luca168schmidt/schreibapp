//! Rechen-Kern: Ausdrücke wie `2·sin(pi/4)^2`, `e^(-t)` oder `sqrt(2)*3,5`
//! parsen und auswerten (für Taschenrechner-Feld und Funktionsplotter).
//!
//! Unterstützt: Zahlen mit Punkt oder Komma, `+ - * / ^`, `·` und `×` als Mal,
//! `:` und `÷` als Geteilt, Klammern, Vorzeichen, implizite Multiplikation
//! (`2x`, `3(x+1)`, `2pi`), Konstanten `pi`/`π`, `e`, Variablen (z. B. `x`, `t`)
//! und Funktionen `sin cos tan asin acos atan sinh cosh tanh exp ln log lg
//! log2 sqrt abs floor ceil round sign`. Winkel im Bogenmaß.

use std::collections::HashMap;
use std::fmt;

/// Fehler beim Parsen oder Auswerten (Meldung auf Deutsch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcError(pub String);

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CalcError {}

fn err<T>(msg: impl Into<String>) -> Result<T, CalcError> {
    Err(CalcError(msg.into()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Exp,
    Ln,
    Log10,
    Log2,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Sign,
}

impl Func {
    fn from_name(n: &str) -> Option<Self> {
        Some(match n {
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "tan" => Self::Tan,
            "asin" | "arcsin" => Self::Asin,
            "acos" | "arccos" => Self::Acos,
            "atan" | "arctan" => Self::Atan,
            "sinh" => Self::Sinh,
            "cosh" => Self::Cosh,
            "tanh" => Self::Tanh,
            "exp" => Self::Exp,
            "ln" => Self::Ln,
            "log" | "lg" => Self::Log10,
            "log2" | "ld" => Self::Log2,
            "sqrt" | "wurzel" => Self::Sqrt,
            "abs" | "betrag" => Self::Abs,
            "floor" => Self::Floor,
            "ceil" => Self::Ceil,
            "round" => Self::Round,
            "sign" | "sgn" => Self::Sign,
            _ => return None,
        })
    }

    fn apply(self, v: f64) -> f64 {
        match self {
            Self::Sin => v.sin(),
            Self::Cos => v.cos(),
            Self::Tan => v.tan(),
            Self::Asin => v.asin(),
            Self::Acos => v.acos(),
            Self::Atan => v.atan(),
            Self::Sinh => v.sinh(),
            Self::Cosh => v.cosh(),
            Self::Tanh => v.tanh(),
            Self::Exp => v.exp(),
            Self::Ln => v.ln(),
            Self::Log10 => v.log10(),
            Self::Log2 => v.log2(),
            Self::Sqrt => v.sqrt(),
            Self::Abs => v.abs(),
            Self::Floor => v.floor(),
            Self::Ceil => v.ceil(),
            Self::Round => v.round(),
            Self::Sign => {
                if v == 0.0 {
                    0.0
                } else {
                    v.signum()
                }
            }
        }
    }
}

/// Geparster Ausdruck (schnell mehrfach auswertbar, z. B. beim Plotten).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Var(String),
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Call(FuncRef, Box<Expr>),
}

/// Funktionsverweis (gekapselt, damit die Aufzählung privat bleibt).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FuncRef(Func);

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, CalcError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit()
            || ((c == '.' || c == ',') && chars.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() {
                    i += 1;
                } else if (d == '.' || d == ',')
                    && !seen_dot
                    && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            // Exponent: 1e-3, 2,5E4
            if i < chars.len()
                && (chars[i] == 'e' || chars[i] == 'E')
                && chars.get(i + 1).is_some_and(|n| {
                    n.is_ascii_digit()
                        || ((*n == '-' || *n == '+')
                            && chars.get(i + 2).is_some_and(char::is_ascii_digit))
                })
            {
                i += 2;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = chars[start..i]
                .iter()
                .map(|&c| if c == ',' { '.' } else { c })
                .collect();
            let v: f64 = text
                .parse()
                .map_err(|_| CalcError(format!("Zahl „{text}“ nicht lesbar")))?;
            out.push(Tok::Num(v));
            continue;
        }
        if c.is_alphabetic() || c == 'π' || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == 'π')
            {
                i += 1;
            }
            out.push(Tok::Ident(
                chars[start..i].iter().collect::<String>().to_lowercase(),
            ));
            continue;
        }
        let op = match c {
            '+' | '-' | '*' | '/' | '^' => c,
            '·' | '×' | '⋅' => '*',
            ':' | '÷' => '/',
            '−' => '-',
            '(' | '[' => {
                out.push(Tok::LParen);
                i += 1;
                continue;
            }
            ')' | ']' => {
                out.push(Tok::RParen);
                i += 1;
                continue;
            }
            _ => return err(format!("Unbekanntes Zeichen „{c}“")),
        };
        out.push(Tok::Op(op));
        i += 1;
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    // sum := product (('+'|'-') product)*
    fn sum(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.product()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.product()?;
            lhs = if op == '+' {
                Expr::Add(Box::new(lhs), Box::new(rhs))
            } else {
                Expr::Sub(Box::new(lhs), Box::new(rhs))
            };
        }
        Ok(lhs)
    }

    // product := unary (('*'|'/'| implizit) unary)*
    fn product(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.pos += 1;
                    let rhs = self.unary()?;
                    lhs = Expr::Mul(Box::new(lhs), Box::new(rhs));
                }
                Some(Tok::Op('/')) => {
                    self.pos += 1;
                    let rhs = self.unary()?;
                    lhs = Expr::Div(Box::new(lhs), Box::new(rhs));
                }
                // Implizite Multiplikation: 2x, 2(…), (…)(…), 2 pi
                Some(Tok::Num(_) | Tok::Ident(_) | Tok::LParen) => {
                    let rhs = self.power()?;
                    lhs = Expr::Mul(Box::new(lhs), Box::new(rhs));
                }
                _ => return Ok(lhs),
            }
        }
    }

    // unary := '-' unary | '+' unary | power
    fn unary(&mut self) -> Result<Expr, CalcError> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Expr::Neg(Box::new(self.unary()?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    // power := atom ('^' unary)?   (rechtsassoziativ, -2^2 = -4)
    fn power(&mut self) -> Result<Expr, CalcError> {
        let base = self.atom()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.unary()?;
            return Ok(Expr::Pow(Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Expr, CalcError> {
        match self.next() {
            Some(Tok::Num(v)) => Ok(Expr::Num(v)),
            Some(Tok::LParen) => {
                let e = self.sum()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(e),
                    _ => err("Schließende Klammer fehlt"),
                }
            }
            Some(Tok::Ident(name)) => {
                if let Some(f) = Func::from_name(&name) {
                    // sin(x) oder sin x (dann nur das nächste Element)
                    let arg = if let Some(Tok::LParen) = self.peek() {
                        self.atom()?
                    } else {
                        self.power()?
                    };
                    return Ok(Expr::Call(FuncRef(f), Box::new(arg)));
                }
                match name.as_str() {
                    "pi" | "π" => Ok(Expr::Num(std::f64::consts::PI)),
                    "e" => Ok(Expr::Num(std::f64::consts::E)),
                    _ => Ok(Expr::Var(name)),
                }
            }
            Some(Tok::RParen) => err("Unerwartete Klammer"),
            Some(Tok::Op(o)) => err(format!("Unerwartetes „{o}“")),
            None => err("Ausdruck ist unvollständig"),
        }
    }
}

/// Parst einen Ausdruck.
///
/// # Errors
/// Bei ungültiger Eingabe, mit deutscher Meldung.
pub fn parse(src: &str) -> Result<Expr, CalcError> {
    let toks = tokenize(src)?;
    if toks.is_empty() {
        return err("Leerer Ausdruck");
    }
    let mut p = Parser { toks, pos: 0 };
    let e = p.sum()?;
    if p.pos < p.toks.len() {
        return err("Ausdruck hat überzählige Zeichen");
    }
    Ok(e)
}

impl Expr {
    /// Wertet mit Variablen aus. Unbekannte Variablen sind ein Fehler.
    ///
    /// # Errors
    /// Wenn eine Variable fehlt.
    pub fn eval(&self, vars: &HashMap<String, f64>) -> Result<f64, CalcError> {
        Ok(match self {
            Self::Num(v) => *v,
            Self::Var(n) => match vars.get(n) {
                Some(v) => *v,
                None => return err(format!("Unbekannte Variable „{n}“")),
            },
            Self::Neg(a) => -a.eval(vars)?,
            Self::Add(a, b) => a.eval(vars)? + b.eval(vars)?,
            Self::Sub(a, b) => a.eval(vars)? - b.eval(vars)?,
            Self::Mul(a, b) => a.eval(vars)? * b.eval(vars)?,
            Self::Div(a, b) => a.eval(vars)? / b.eval(vars)?,
            Self::Pow(a, b) => a.eval(vars)?.powf(b.eval(vars)?),
            Self::Call(f, a) => f.0.apply(a.eval(vars)?),
        })
    }

    /// Schnelle Auswertung mit genau einer Variablen (Plotter).
    #[must_use]
    pub fn eval_with(&self, name: &str, value: f64) -> f64 {
        match self {
            Self::Num(v) => *v,
            Self::Var(n) => {
                if n == name {
                    value
                } else {
                    f64::NAN
                }
            }
            Self::Neg(a) => -a.eval_with(name, value),
            Self::Add(a, b) => a.eval_with(name, value) + b.eval_with(name, value),
            Self::Sub(a, b) => a.eval_with(name, value) - b.eval_with(name, value),
            Self::Mul(a, b) => a.eval_with(name, value) * b.eval_with(name, value),
            Self::Div(a, b) => a.eval_with(name, value) / b.eval_with(name, value),
            Self::Pow(a, b) => a.eval_with(name, value).powf(b.eval_with(name, value)),
            Self::Call(f, a) => f.0.apply(a.eval_with(name, value)),
        }
    }

    /// Alle vorkommenden Variablennamen (sortiert, ohne Doppelte).
    #[must_use]
    pub fn variables(&self) -> Vec<String> {
        fn walk(e: &Expr, out: &mut Vec<String>) {
            match e {
                Expr::Num(_) => {}
                Expr::Var(n) => out.push(n.clone()),
                Expr::Neg(a) | Expr::Call(_, a) => walk(a, out),
                Expr::Add(a, b)
                | Expr::Sub(a, b)
                | Expr::Mul(a, b)
                | Expr::Div(a, b)
                | Expr::Pow(a, b) => {
                    walk(a, out);
                    walk(b, out);
                }
            }
        }
        let mut v = Vec::new();
        walk(self, &mut v);
        v.sort();
        v.dedup();
        v
    }
}

/// Rechnet einen Ausdruck ohne Variablen aus.
///
/// # Errors
/// Bei ungültiger Eingabe, Variablen oder nicht endlichem Ergebnis.
pub fn evaluate(src: &str) -> Result<f64, CalcError> {
    let v = parse(src)?.eval(&HashMap::new())?;
    if v.is_nan() {
        return err("Ergebnis ist nicht definiert");
    }
    if v.is_infinite() {
        return err("Ergebnis ist unendlich (z. B. Division durch 0)");
    }
    Ok(v)
}

/// Ergebnis lesbar formatieren: deutsches Komma, höchstens 10 gültige
/// Nachkommastellen, sehr große/kleine Werte wissenschaftlich.
#[must_use]
pub fn format_result(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let s = if !(1e-6..1e12).contains(&a) {
        let s = format!("{v:.6e}");
        // 1.234500e3 → 1,2345·10^3
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.');
        format!("{m}·10^{e}")
    } else {
        let digits = (9 - a.log10().floor() as i32).clamp(0, 12) as usize;
        let s = format!("{v:.digits$}");
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s
        }
    };
    s.replace('.', ",").replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> f64 {
        match evaluate(s) {
            Ok(v) => v,
            Err(e) => panic!("{s}: {e}"),
        }
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert!((ev("1 + 2 * 3") - 7.0).abs() < 1e-12);
        assert!((ev("(1 + 2) * 3") - 9.0).abs() < 1e-12);
        assert!((ev("2^3^2") - 512.0).abs() < 1e-9);
        assert!((ev("-2^2") + 4.0).abs() < 1e-12);
        assert!((ev("2,5 · 4") - 10.0).abs() < 1e-12);
        assert!((ev("10 : 4") - 2.5).abs() < 1e-12);
        assert!((ev("1e3 + 1,5E-1") - 1000.15).abs() < 1e-9);
        assert!((ev("−3 + 5") - 2.0).abs() < 1e-12);
    }

    #[test]
    fn functions_constants_implicit() {
        assert!((ev("sin(pi/2)") - 1.0).abs() < 1e-12);
        assert!((ev("2pi") - std::f64::consts::TAU).abs() < 1e-12);
        assert!((ev("sqrt(16) + abs(-2)") - 6.0).abs() < 1e-12);
        assert!((ev("ln(e^2)") - 2.0).abs() < 1e-12);
        assert!((ev("log(1000)") - 3.0).abs() < 1e-12);
        assert!((ev("3(2+1)") - 9.0).abs() < 1e-12);
        assert!((ev("sin pi") - 0.0).abs() < 1e-12);
    }

    #[test]
    fn variables_and_plotting() {
        let e = parse("e^(-t) * sin(2t)");
        let Ok(e) = e else { panic!("parse") };
        assert_eq!(e.variables(), vec!["t".to_owned()]);
        let v = e.eval_with("t", 1.0);
        assert!((v - (-1.0f64).exp() * 2.0f64.sin()).abs() < 1e-12);
        let q = parse("x^2 - 2x + 1");
        let Ok(q) = q else { panic!("parse") };
        assert!(q.eval_with("x", 1.0).abs() < 1e-12);
        assert!(q.eval_with("y", 1.0).is_nan());
    }

    #[test]
    fn errors_are_reported() {
        assert!(evaluate("1 +").is_err());
        assert!(evaluate("(1 + 2").is_err());
        assert!(evaluate("1 / 0").is_err());
        assert!(evaluate("x + 1").is_err());
        assert!(evaluate("3 $ 4").is_err());
        assert!(evaluate("").is_err());
    }

    #[test]
    fn result_formatting() {
        assert_eq!(format_result(2.5), "2,5");
        assert_eq!(format_result(-3.0), "−3");
        assert_eq!(format_result(1.0 / 3.0), "0,3333333333");
        assert_eq!(format_result(0.0), "0");
        assert!(format_result(1.5e15).contains("·10^15"));
    }
}
