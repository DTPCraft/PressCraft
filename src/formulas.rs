//! Formulas in table cells, as Numbers and Excel write them: a cell that starts with «=» shows
//! what it computes. Numbers (with a decimal comma or point), cells (A1, $B$2) and ranges
//! (A1:C3), + − × ÷ ^, percentages, comparisons, text in quotes and the usual functions in Spanish
//! or English: SUMA/SUM, PROMEDIO/AVERAGE, MIN, MAX, CONTAR/COUNT, CONTARA/COUNTA,
//! PRODUCTO/PRODUCT, REDONDEAR/ROUND, ABS, RAIZ/SQRT, POTENCIA/POWER, ENTERO/INT,
//! RESIDUO/MOD, SI/IF, Y/AND, O/OR, CONCATENAR/CONCAT, PI. Arguments are separated by «;» (or «,»
//! between non-numbers). Errors read #REF!, #DIV/0!, #NOMBRE?, #VALOR! and #CICLO!.

use crate::model::TableData;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
    Bool(bool),
}

impl Val {
    fn num(&self) -> Result<f64, String> {
        match self {
            Val::Num(v) => Ok(*v),
            Val::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Val::Text(t) if t.trim().is_empty() => Ok(0.0),
            Val::Text(t) => crate::chart::parse_number(t).ok_or_else(|| "#VALOR!".to_string()),
        }
    }
    fn truth(&self) -> Result<bool, String> {
        match self {
            Val::Bool(b) => Ok(*b),
            Val::Num(v) => Ok(*v != 0.0),
            Val::Text(t) => match t.to_lowercase().as_str() {
                "verdadero" | "true" => Ok(true),
                "falso" | "false" | "" => Ok(false),
                _ => Err("#VALOR!".into()),
            },
        }
    }
    fn text(&self) -> String {
        match self {
            Val::Num(v) => fmt_num(*v),
            Val::Text(t) => t.clone(),
            Val::Bool(b) => if *b { "VERDADERO" } else { "FALSO" }.into(),
        }
    }
}

/// A number as a cell shows it: up to four decimals, a decimal comma, no thousands marks.
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "#NUM!".into();
    }
    let mut d = 0;
    while d < 4 && ((v * 10f64.powi(d)).round() - v * 10f64.powi(d)).abs() > 1e-9 * 10f64.powi(d).max(1.0) {
        d += 1;
    }
    crate::chart::plain(v, d as usize, false, false)
}

/// A formula's cell references after rows (`rows`) or columns were inserted (`delta` +1) or
/// deleted (−1) at `at`, as spreadsheets do: references past it move with their cells, a range
/// grows or shrinks, and a reference to a deleted cell becomes #REF!. Text that isn't a formula
/// is kept as it is.
pub fn shift_refs(f: &str, rows: bool, at: usize, delta: i32) -> String {
    if !f.starts_with('=') {
        return f.to_string();
    }
    let s: Vec<char> = f.chars().collect();
    let mut out = String::with_capacity(f.len() + 4);
    let mut i = 0;
    let mut in_str = false;
    while i < s.len() {
        let ch = s[i];
        if in_str {
            out.push(ch);
            in_str = ch != '"';
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        let boundary = i == 0 || !(s[i - 1].is_alphanumeric() || s[i - 1] == '$' || s[i - 1] == '_');
        if boundary && (ch == '$' || ch.is_ascii_alphabetic()) {
            if let Some((end, cabs, col, rabs, row)) = parse_ref(&s, i) {
                let range_end = i > 0 && s[i - 1] == ':';
                let range_start = s.get(end) == Some(&':');
                let idx = if rows { row } else { col };
                let moved = if delta > 0 {
                    Some(if idx >= at { idx + 1 } else { idx })
                } else if idx > at {
                    Some(idx - 1)
                } else if idx < at {
                    Some(idx)
                } else if range_start {
                    // The first cell of a range was deleted: the next one slides into its place.
                    Some(idx)
                } else if range_end {
                    idx.checked_sub(1)
                } else {
                    None
                };
                match moved {
                    Some(n) => {
                        let (c2, r2) = if rows { (col, n) } else { (n, row) };
                        if cabs {
                            out.push('$');
                        }
                        out.push_str(&col_name(c2));
                        if rabs {
                            out.push('$');
                        }
                        out.push_str(&(r2 + 1).to_string());
                    }
                    None => out.push_str("#REF!"),
                }
                i = end;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// A formula's references to single cells after the table's rows were reordered (sorted):
/// `map` gives each old row its new one. Ranges (A1:B3) are kept as they are, as spreadsheets
/// keep them when sorting.
pub fn remap_rows(f: &str, map: &dyn Fn(usize) -> Option<usize>) -> String {
    if !f.starts_with('=') {
        return f.to_string();
    }
    let s: Vec<char> = f.chars().collect();
    let mut out = String::with_capacity(f.len() + 4);
    let mut i = 0;
    let mut in_str = false;
    while i < s.len() {
        let ch = s[i];
        if in_str {
            out.push(ch);
            in_str = ch != '"';
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        let boundary = i == 0 || !(s[i - 1].is_alphanumeric() || s[i - 1] == '$' || s[i - 1] == '_');
        if boundary && (ch == '$' || ch.is_ascii_alphabetic()) {
            if let Some((end, cabs, col, rabs, row)) = parse_ref(&s, i) {
                let in_range = (i > 0 && s[i - 1] == ':') || s.get(end) == Some(&':');
                let row = if in_range { row } else { map(row).unwrap_or(row) };
                if cabs {
                    out.push('$');
                }
                out.push_str(&col_name(col));
                if rabs {
                    out.push('$');
                }
                out.push_str(&(row + 1).to_string());
                i = end;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// A cell reference starting at `i` (A1, $B$12): where it ends, and whether its column is
/// fixed, the column, whether its row is fixed, the row.
fn parse_ref(s: &[char], i: usize) -> Option<(usize, bool, usize, bool, usize)> {
    let mut j = i;
    let cabs = s.get(j) == Some(&'$');
    if cabs {
        j += 1;
    }
    let (mut col, mut letters) = (0usize, 0);
    while let Some(ch) = s.get(j) {
        if !ch.is_ascii_alphabetic() {
            break;
        }
        col = col * 26 + (ch.to_ascii_uppercase() as u8 - b'A') as usize + 1;
        letters += 1;
        j += 1;
    }
    if letters == 0 || letters > 3 {
        return None;
    }
    let rabs = s.get(j) == Some(&'$');
    if rabs {
        j += 1;
    }
    let (mut row, mut digits) = (0usize, 0);
    while let Some(ch) = s.get(j) {
        if !ch.is_ascii_digit() {
            break;
        }
        row = row * 10 + (*ch as u8 - b'0') as usize;
        digits += 1;
        j += 1;
    }
    if digits == 0 || row == 0 || s.get(j).is_some_and(|c| c.is_alphanumeric() || *c == '(') {
        return None;
    }
    Some((j, cabs, col - 1, rabs, row - 1))
}

/// The column letters of column `c` (0: A, 25: Z, 26: AA).
pub fn col_name(c: usize) -> String {
    let mut n = c + 1;
    let mut s = vec![];
    while n > 0 {
        let k = (n - 1) % 26;
        s.push((b'A' + k as u8) as char);
        n = (n - 1) / 26;
    }
    s.iter().rev().collect()
}

/// What a cell shows: its text, or what its formula computes.
pub fn display(t: &TableData, r: usize, c: usize) -> String {
    let raw = t.cell(r, c);
    if !raw.starts_with('=') {
        return raw.to_string();
    }
    let mut stack = vec![];
    match eval_cell(t, r, c, &mut stack) {
        Ok(v) => v.text(),
        Err(e) => e,
    }
}

fn eval_cell(t: &TableData, r: usize, c: usize, stack: &mut Vec<(usize, usize)>) -> Result<Val, String> {
    if r >= t.rows || c >= t.cols {
        return Err("#REF!".into());
    }
    if stack.contains(&(r, c)) {
        return Err("#CICLO!".into());
    }
    let raw = t.cell(r, c);
    if let Some(f) = raw.strip_prefix('=') {
        stack.push((r, c));
        let mut p = Parser { s: f.chars().collect(), i: 0, t, stack };
        let v = p.comparison();
        let rest = p.peek_non_space();
        let out = match (v, rest) {
            (Ok(v), None) => Ok(v),
            (Ok(_), Some(_)) => Err("#VALOR!".into()),
            (Err(e), _) => Err(e),
        };
        p.stack.pop();
        return out;
    }
    if raw.trim().is_empty() {
        return Ok(Val::Num(0.0));
    }
    Ok(match crate::chart::parse_number(raw) {
        Some(v) => Val::Num(v),
        None => Val::Text(raw.to_string()),
    })
}

struct Parser<'a> {
    s: Vec<char>,
    i: usize,
    t: &'a TableData,
    stack: &'a mut Vec<(usize, usize)>,
}

/// An argument: one value, or the values of a range.
enum Arg {
    One(Val),
    Many(Vec<Val>),
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.s.get(self.i).copied()
    }
    fn peek_non_space(&mut self) -> Option<char> {
        self.peek()
    }
    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(ch) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn comparison(&mut self) -> Result<Val, String> {
        let a = self.expr()?;
        self.skip();
        let rest: String = self.s[self.i..].iter().take(2).collect();
        let op = if rest.starts_with("<=") || rest.starts_with(">=") || rest.starts_with("<>") {
            Some(&rest[..2])
        } else if rest.starts_with('<') || rest.starts_with('>') || rest.starts_with('=') {
            Some(&rest[..1])
        } else {
            None
        };
        let Some(op) = op.map(|o| o.to_string()) else { return Ok(a) };
        self.i += op.chars().count();
        let b = self.expr()?;
        let r = match (&a, &b) {
            (Val::Text(x), Val::Text(y)) => {
                let (x, y) = (x.to_lowercase(), y.to_lowercase());
                match op.as_str() {
                    "=" => x == y,
                    "<>" => x != y,
                    "<" => x < y,
                    ">" => x > y,
                    "<=" => x <= y,
                    _ => x >= y,
                }
            }
            _ => {
                let (x, y) = (a.num()?, b.num()?);
                match op.as_str() {
                    "=" => (x - y).abs() < 1e-12,
                    "<>" => (x - y).abs() >= 1e-12,
                    "<" => x < y,
                    ">" => x > y,
                    "<=" => x <= y,
                    _ => x >= y,
                }
            }
        };
        Ok(Val::Bool(r))
    }
    fn expr(&mut self) -> Result<Val, String> {
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                let b = self.term()?;
                v = Val::Num(v.num()? + b.num()?);
            } else if self.eat('-') {
                let b = self.term()?;
                v = Val::Num(v.num()? - b.num()?);
            } else if self.eat('&') {
                let b = self.term()?;
                v = Val::Text(v.text() + &b.text());
            } else {
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<Val, String> {
        let mut v = self.power()?;
        loop {
            if self.eat('*') || self.eat('×') {
                let b = self.power()?;
                v = Val::Num(v.num()? * b.num()?);
            } else if self.eat('/') || self.eat('÷') {
                let b = self.power()?.num()?;
                if b == 0.0 {
                    return Err("#DIV/0!".into());
                }
                v = Val::Num(v.num()? / b);
            } else {
                return Ok(v);
            }
        }
    }
    fn power(&mut self) -> Result<Val, String> {
        let v = self.unary()?;
        if self.eat('^') {
            let e = self.power()?.num()?;
            return Ok(Val::Num(v.num()?.powf(e)));
        }
        Ok(v)
    }
    fn unary(&mut self) -> Result<Val, String> {
        if self.eat('-') {
            return Ok(Val::Num(-self.unary()?.num()?));
        }
        if self.eat('+') {
            return self.unary();
        }
        let mut v = self.primary()?;
        while self.eat('%') {
            v = Val::Num(v.num()? / 100.0);
        }
        Ok(v)
    }
    fn primary(&mut self) -> Result<Val, String> {
        match self.arg()? {
            Arg::One(v) => Ok(v),
            Arg::Many(_) => Err("#VALOR!".into()),
        }
    }
    /// A cell reference at the cursor (A1, $B$12): its row and column.
    fn cell_ref(&mut self) -> Option<(usize, usize)> {
        let start = self.i;
        let mut j = self.i;
        if self.s.get(j) == Some(&'$') {
            j += 1;
        }
        let mut col = 0usize;
        let mut letters = 0;
        while let Some(ch) = self.s.get(j) {
            if ch.is_ascii_alphabetic() {
                col = col * 26 + (ch.to_ascii_uppercase() as u8 - b'A') as usize + 1;
                letters += 1;
                j += 1;
            } else {
                break;
            }
        }
        if letters == 0 || letters > 3 {
            self.i = start;
            return None;
        }
        if self.s.get(j) == Some(&'$') {
            j += 1;
        }
        let mut row = 0usize;
        let mut digits = 0;
        while let Some(ch) = self.s.get(j) {
            if ch.is_ascii_digit() {
                row = row * 10 + (*ch as u8 - b'0') as usize;
                digits += 1;
                j += 1;
            } else {
                break;
            }
        }
        // A function name follows with «(», not digits.
        if digits == 0 || row == 0 || self.s.get(j).is_some_and(|c| c.is_alphanumeric()) {
            self.i = start;
            return None;
        }
        self.i = j;
        Some((row - 1, col - 1))
    }
    fn value_at(&mut self, r: usize, c: usize) -> Result<Val, String> {
        eval_cell(self.t, r, c, self.stack)
    }
    fn arg(&mut self) -> Result<Arg, String> {
        self.skip();
        let Some(ch) = self.s.get(self.i).copied() else { return Err("#VALOR!".into()) };
        if ch == '(' {
            self.i += 1;
            let v = self.comparison()?;
            if !self.eat(')') {
                return Err("#VALOR!".into());
            }
            return Ok(Arg::One(v));
        }
        if ch == '"' {
            self.i += 1;
            let mut out = String::new();
            while let Some(c) = self.s.get(self.i).copied() {
                self.i += 1;
                if c == '"' {
                    if self.s.get(self.i) == Some(&'"') {
                        out.push('"');
                        self.i += 1;
                        continue;
                    }
                    return Ok(Arg::One(Val::Text(out)));
                }
                out.push(c);
            }
            return Err("#VALOR!".into());
        }
        if ch.is_ascii_digit() || ch == '.' || ch == ',' {
            // A number: digits with a decimal point or comma between digits.
            let start = self.i;
            let mut j = self.i;
            let mut seen_sep = false;
            while let Some(c) = self.s.get(j).copied() {
                if c.is_ascii_digit() {
                    j += 1;
                } else if (c == '.' || c == ',') && !seen_sep && self.s.get(j + 1).is_some_and(|d| d.is_ascii_digit()) && j > start {
                    seen_sep = true;
                    j += 1;
                } else {
                    break;
                }
            }
            if j == start {
                return Err("#VALOR!".into());
            }
            let txt: String = self.s[start..j].iter().collect::<String>().replace(',', ".");
            self.i = j;
            // An exponent (1E3).
            if matches!(self.s.get(self.i), Some('E') | Some('e')) && self.s.get(self.i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                let mut k = self.i + 1;
                if matches!(self.s.get(k), Some('-') | Some('+')) {
                    k += 1;
                }
                while self.s.get(k).is_some_and(|d| d.is_ascii_digit()) {
                    k += 1;
                }
                let e: String = self.s[self.i + 1..k].iter().collect();
                self.i = k;
                let v: f64 = txt.parse().map_err(|_| "#VALOR!".to_string())?;
                let e: i32 = e.parse().map_err(|_| "#VALOR!".to_string())?;
                return Ok(Arg::One(Val::Num(v * 10f64.powi(e))));
            }
            return txt.parse::<f64>().map(|v| Arg::One(Val::Num(v))).map_err(|_| "#VALOR!".to_string());
        }
        if ch.is_alphabetic() || ch == '$' {
            // A cell or a range.
            if let Some((r0, c0)) = self.cell_ref() {
                if self.eat(':') {
                    let Some((r1, c1)) = self.cell_ref() else { return Err("#REF!".into()) };
                    let mut out = vec![];
                    for r in r0.min(r1)..=r0.max(r1) {
                        for c in c0.min(c1)..=c0.max(c1) {
                            out.push(self.value_at(r, c)?);
                        }
                    }
                    return Ok(Arg::Many(out));
                }
                return self.value_at(r0, c0).map(Arg::One);
            }
            // A function or a constant.
            let start = self.i;
            while self.s.get(self.i).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '.') {
                self.i += 1;
            }
            let name: String = self.s[start..self.i].iter().collect::<String>().to_uppercase();
            if !self.eat('(') {
                return match name.as_str() {
                    "VERDADERO" | "TRUE" => Ok(Arg::One(Val::Bool(true))),
                    "FALSO" | "FALSE" => Ok(Arg::One(Val::Bool(false))),
                    _ => Err("#NOMBRE?".into()),
                };
            }
            let mut args: Vec<Arg> = vec![];
            if !self.eat(')') {
                loop {
                    let a = match self.arg_full()? {
                        Arg::One(v) => Arg::One(v),
                        many => many,
                    };
                    args.push(a);
                    if self.eat(';') || self.eat(',') {
                        continue;
                    }
                    if self.eat(')') {
                        break;
                    }
                    return Err("#VALOR!".into());
                }
            }
            return call(&name, args).map(Arg::One);
        }
        Err("#VALOR!".into())
    }
    /// A function's argument: a range, or a whole expression.
    fn arg_full(&mut self) -> Result<Arg, String> {
        let save = self.i;
        self.skip();
        // A range on its own.
        if let Some(_) = self.cell_ref() {
            if self.peek() == Some(':') {
                self.i = save;
                self.skip();
                return self.arg();
            }
        }
        self.i = save;
        self.comparison().map(Arg::One)
    }
}

fn nums(args: &[Arg]) -> Vec<f64> {
    let mut out = vec![];
    for a in args {
        match a {
            Arg::One(v) => {
                if let Ok(x) = v.num() {
                    out.push(x);
                }
            }
            // In a range, only the numbers count (Excel's way).
            Arg::Many(vs) => {
                for v in vs {
                    if let Val::Num(x) = v {
                        out.push(*x);
                    }
                }
            }
        }
    }
    out
}

fn one(args: &[Arg], i: usize) -> Result<&Val, String> {
    match args.get(i) {
        Some(Arg::One(v)) => Ok(v),
        _ => Err("#VALOR!".into()),
    }
}

fn call(name: &str, args: Vec<Arg>) -> Result<Val, String> {
    let n = |v: f64| Ok(Val::Num(v));
    match name {
        "SUMA" | "SUM" => n(nums(&args).iter().sum()),
        "PROMEDIO" | "AVERAGE" => {
            let v = nums(&args);
            if v.is_empty() {
                Err("#DIV/0!".into())
            } else {
                n(v.iter().sum::<f64>() / v.len() as f64)
            }
        }
        "MIN" => n(nums(&args).into_iter().fold(f64::INFINITY, f64::min)).map(|v| if let Val::Num(x) = v { Val::Num(if x.is_finite() { x } else { 0.0 }) } else { v }),
        "MAX" => n(nums(&args).into_iter().fold(f64::NEG_INFINITY, f64::max)).map(|v| if let Val::Num(x) = v { Val::Num(if x.is_finite() { x } else { 0.0 }) } else { v }),
        "CONTAR" | "COUNT" => n(nums(&args).len() as f64),
        "CONTARA" | "COUNTA" => {
            let mut k = 0;
            for a in &args {
                match a {
                    Arg::One(v) => k += (!v.text().is_empty()) as usize,
                    Arg::Many(vs) => k += vs.iter().filter(|v| !matches!(v, Val::Num(x) if *x == 0.0) && !v.text().is_empty()).count(),
                }
            }
            n(k as f64)
        }
        "PRODUCTO" | "PRODUCT" => n(nums(&args).iter().product()),
        "REDONDEAR" | "ROUND" => {
            let v = one(&args, 0)?.num()?;
            let d = args.get(1).map(|_| one(&args, 1).and_then(|x| x.num())).transpose()?.unwrap_or(0.0) as i32;
            let m = 10f64.powi(d);
            n((v * m).round() / m)
        }
        "ABS" => n(one(&args, 0)?.num()?.abs()),
        "RAIZ" | "SQRT" => {
            let v = one(&args, 0)?.num()?;
            if v < 0.0 {
                Err("#NUM!".into())
            } else {
                n(v.sqrt())
            }
        }
        "POTENCIA" | "POWER" => n(one(&args, 0)?.num()?.powf(one(&args, 1)?.num()?)),
        "ENTERO" | "INT" => n(one(&args, 0)?.num()?.floor()),
        "RESIDUO" | "MOD" => {
            let (a, b) = (one(&args, 0)?.num()?, one(&args, 1)?.num()?);
            if b == 0.0 {
                Err("#DIV/0!".into())
            } else {
                n(a - b * (a / b).floor())
            }
        }
        "PI" => n(std::f64::consts::PI),
        "SI" | "IF" => {
            let c = one(&args, 0)?.truth()?;
            if c {
                Ok(one(&args, 1).cloned().unwrap_or(Val::Bool(true)))
            } else {
                Ok(one(&args, 2).cloned().unwrap_or(Val::Bool(false)))
            }
        }
        "Y" | "AND" => {
            let mut all = true;
            for a in &args {
                if let Arg::One(v) = a {
                    all &= v.truth()?;
                }
            }
            Ok(Val::Bool(all))
        }
        "O" | "OR" => {
            let mut any = false;
            for a in &args {
                if let Arg::One(v) = a {
                    any |= v.truth()?;
                }
            }
            Ok(Val::Bool(any))
        }
        "CONCATENAR" | "CONCAT" => {
            let mut s = String::new();
            for a in &args {
                match a {
                    Arg::One(v) => s.push_str(&v.text()),
                    Arg::Many(vs) => {
                        for v in vs {
                            s.push_str(&v.text());
                        }
                    }
                }
            }
            Ok(Val::Text(s))
        }
        _ => Err("#NOMBRE?".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(cells: &[&str], cols: usize) -> TableData {
        let rows = cells.len() / cols;
        let mut t = TableData::new(100.0, 100.0, rows, cols);
        for (i, c) in cells.iter().enumerate() {
            t.set_cell(i / cols, i % cols, c);
        }
        t
    }

    #[test]
    fn references_follow_their_cells() {
        assert_eq!(super::shift_refs("=SUMA(A2:A5)+B3", true, 2, 1), "=SUMA(A2:A6)+B4");
        assert_eq!(super::shift_refs("=SUMA(A2:A5)+B3", true, 2, -1), "=SUMA(A2:A4)+#REF!");
        assert_eq!(super::shift_refs("=$C$1*D1", false, 2, 1), "=$D$1*E1");
        assert_eq!(super::shift_refs("=\"A1\"&A1", true, 0, 1), "=\"A1\"&A2");
        assert_eq!(super::shift_refs("Texto A1", true, 0, 1), "Texto A1");
        assert_eq!(super::shift_refs("=SUMA(A1:A3)", true, 0, -1), "=SUMA(A1:A2)");
    }

    #[test]
    fn formulas_compute() {
        let t = table(&["2", "3", "=A1+B1*2", "1,5", "=SUMA(A1:B2)", "=PROMEDIO(A1;B1)", "=SI(A1>1;\"sí\";\"no\")", "=C1/0", "=E1"], 3);
        assert_eq!(display(&t, 0, 2), "8");
        assert_eq!(display(&t, 1, 1), "#CICLO!");
        assert_eq!(display(&t, 1, 2), "2,5");
        assert_eq!(display(&t, 2, 0), "sí");
        assert_eq!(display(&t, 2, 1), "#DIV/0!");
        assert_eq!(display(&t, 2, 2), "#REF!");
        let u = table(&["4", "=A1*2", "=SUMA(A1:B1)+10%", "=A1"], 4);
        assert_eq!(display(&u, 0, 1), "8");
        assert_eq!(display(&u, 0, 2), "12,1");
        let cyc = table(&["=B1", "=A1"], 2);
        assert_eq!(display(&cyc, 0, 0), "#CICLO!");
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(27), "AB");
    }
}
