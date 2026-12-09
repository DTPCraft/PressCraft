//! Formulas edited where they are, on the Lienzo (MATH Keys' way): typing builds the formula in
//! place, the keys of the options insert structures with empty slots (fractions, powers, roots,
//! sums, integrals, matrices...), and the caret moves through them with the arrows and Tab.
//!
//! The formula is a tree of rows; it is written out as LaTeX (what the object keeps and draws),
//! and while it's edited with marks the layout places: a zero-width mark at every place the caret
//! can stand (so the caret and clicks know where they are) and a box for every empty slot.

/// An empty slot (drawn as a small box while the formula is edited).
pub const SLOT: char = '\u{E000}';
/// The first caret mark: mark `k` is `STOP0 + k`.
pub const STOP0: u32 = 0xE100;
/// How many caret marks there can be.
pub const STOPS: u32 = 0x0E00;

/// Whether `c` is an editing mark (a caret stop or an empty slot).
pub fn is_mark(c: char) -> bool {
    let u = c as u32;
    c == SLOT || (STOP0..STOP0 + STOPS).contains(&u)
}

/// A caret stop's number, for its mark.
pub fn stop_of(c: char) -> Option<usize> {
    let u = c as u32;
    (STOP0..STOP0 + STOPS).contains(&u).then(|| (u - STOP0) as usize)
}

pub type Row = Vec<El>;

/// One piece of a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum El {
    /// A letter, digit, operator or symbol.
    Ch(char),
    /// A command with no arguments (\alpha, \le, \infty, \sin...), with its backslash.
    Cmd(String),
    Frac(Row, Row),
    /// A binomial coefficient (n over k in brackets).
    Binom(Row, Row),
    Sup(Row),
    Sub(Row),
    /// A root: its index (none: a square root) and what is under it.
    Sqrt(Option<Row>, Row),
    /// Brackets that grow with what they hold: left, right (\left( … \right)).
    Fence(String, String, Row),
    /// A big operator with limits below and (when it has one) above: \sum, \int, \lim...
    Big(String, Row, Option<Row>),
    /// A matrix-like environment (pmatrix, bmatrix, vmatrix, matrix, cases), row by row.
    Matrix(String, Vec<Vec<Row>>),
    /// Upright text: \text{...} or \mathrm{...} (chemistry's elements).
    Text(String, Row),
    /// An accent over (or a line under) what it holds: \vec, \hat, \bar, \dot, \overline...
    Accent(String, Row),
    /// Something written that isn't edited piece by piece, kept as it was written.
    Raw(String),
}

impl El {
    /// Its slots, in the order the caret goes through them.
    pub fn slots(&self) -> Vec<&Row> {
        match self {
            El::Frac(a, b) | El::Binom(a, b) => vec![a, b],
            El::Sup(r) | El::Sub(r) | El::Fence(_, _, r) | El::Text(_, r) | El::Accent(_, r) => vec![r],
            El::Sqrt(i, r) => i.iter().chain(std::iter::once(r)).collect(),
            El::Big(_, lo, hi) => std::iter::once(lo).chain(hi.iter()).collect(),
            El::Matrix(_, rows) => rows.iter().flat_map(|r| r.iter()).collect(),
            _ => vec![],
        }
    }
    pub fn slots_mut(&mut self) -> Vec<&mut Row> {
        match self {
            El::Frac(a, b) | El::Binom(a, b) => vec![a, b],
            El::Sup(r) | El::Sub(r) | El::Fence(_, _, r) | El::Text(_, r) | El::Accent(_, r) => vec![r],
            El::Sqrt(i, r) => i.iter_mut().chain(std::iter::once(r)).collect(),
            El::Big(_, lo, hi) => std::iter::once(lo).chain(hi.iter_mut()).collect(),
            El::Matrix(_, rows) => rows.iter_mut().flat_map(|r| r.iter_mut()).collect(),
            _ => vec![],
        }
    }
    fn is_script(&self) -> bool {
        matches!(self, El::Sup(_) | El::Sub(_))
    }
    /// All its slots are empty.
    fn hollow(&self) -> bool {
        self.slots().iter().all(|r| r.is_empty())
    }
}

/// Where the caret is: the slots it went into (element, slot) and its place in that row.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cursor {
    pub path: Vec<(usize, usize)>,
    pub pos: usize,
}

pub fn row_at<'a>(root: &'a Row, path: &[(usize, usize)]) -> Option<&'a Row> {
    let mut r = root;
    for &(e, s) in path {
        r = r.get(e)?.slots().into_iter().nth(s)?;
    }
    Some(r)
}

pub fn row_at_mut<'a>(root: &'a mut Row, path: &[(usize, usize)]) -> Option<&'a mut Row> {
    let mut r = root;
    for &(e, s) in path {
        r = r.get_mut(e)?.slots_mut().into_iter().nth(s)?;
    }
    Some(r)
}

/// Every place the caret can stand, in the order of the formula (and of its LaTeX).
pub fn stops(root: &Row) -> Vec<Cursor> {
    fn walk(row: &Row, path: &mut Vec<(usize, usize)>, out: &mut Vec<Cursor>) {
        for i in 0..=row.len() {
            out.push(Cursor { path: path.clone(), pos: i });
            if let Some(el) = row.get(i) {
                for (s, sub) in el.slots().into_iter().enumerate() {
                    path.push((i, s));
                    walk(sub, path, out);
                    path.pop();
                }
            }
        }
    }
    let mut out = vec![];
    walk(root, &mut vec![], &mut out);
    out
}

// ---------------------------------------------------------------------------------------------
// Writing it out

fn escape(c: char, out: &mut String) {
    match c {
        '{' | '}' | '#' | '%' | '&' | '$' => {
            out.push('\\');
            out.push(c);
        }
        '\\' => out.push_str("\\backslash "),
        _ => out.push(c),
    }
}

/// How a formula is written out: plain (what the object keeps) or with the editing marks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Marks {
    None,
    Edit,
}

/// The formula as LaTeX. With `Marks::Edit`, a mark at every caret stop (except right before a
/// power or an index, which would lose its base) and a box in every empty slot.
pub fn latex(root: &Row, marks: Marks) -> String {
    let mut out = String::new();
    let mut k = 0usize;
    emit_row(root, marks, &mut out, &mut k);
    out
}

fn emit_row(row: &Row, marks: Marks, out: &mut String, k: &mut usize) {
    let edit = marks == Marks::Edit;
    if edit && row.is_empty() {
        out.push(char::from_u32(STOP0 + (*k as u32).min(STOPS - 1)).unwrap_or(SLOT));
        *k += 1;
        out.push(SLOT);
        return;
    }
    for i in 0..=row.len() {
        if edit {
            // Right before a power or an index the mark would take the base away from it.
            if !row.get(i).is_some_and(El::is_script) {
                out.push(char::from_u32(STOP0 + (*k as u32).min(STOPS - 1)).unwrap_or(SLOT));
            }
            *k += 1;
        }
        if let Some(el) = row.get(i) {
            // A power or an index with nothing before it gets an empty base.
            if el.is_script() && i == 0 {
                out.push_str("{}");
            }
            emit_el(el, marks, out, k);
        }
    }
}

fn group(row: &Row, marks: Marks, out: &mut String, k: &mut usize) {
    out.push('{');
    emit_row(row, marks, out, k);
    out.push('}');
}

fn emit_el(el: &El, marks: Marks, out: &mut String, k: &mut usize) {
    match el {
        El::Ch(c) => escape(*c, out),
        El::Cmd(c) => {
            out.push_str(c);
            if c.chars().last().is_some_and(|l| l.is_ascii_alphabetic()) {
                out.push(' ');
            }
        }
        El::Frac(a, b) => {
            out.push_str("\\frac");
            group(a, marks, out, k);
            group(b, marks, out, k);
        }
        El::Binom(a, b) => {
            out.push_str("\\binom");
            group(a, marks, out, k);
            group(b, marks, out, k);
        }
        El::Sup(r) => {
            out.push('^');
            group(r, marks, out, k);
        }
        El::Sub(r) => {
            out.push('_');
            group(r, marks, out, k);
        }
        El::Sqrt(i, r) => {
            out.push_str("\\sqrt");
            if let Some(i) = i {
                out.push('[');
                emit_row(i, marks, out, k);
                out.push(']');
            }
            group(r, marks, out, k);
        }
        El::Fence(l, r, body) => {
            out.push_str("\\left");
            out.push_str(l);
            out.push(' ');
            emit_row(body, marks, out, k);
            out.push_str("\\right");
            out.push_str(r);
            out.push(' ');
        }
        El::Big(c, lo, hi) => {
            out.push_str(c);
            let edit = marks == Marks::Edit;
            if !lo.is_empty() || edit {
                out.push('_');
                group(lo, marks, out, k);
            }
            if let Some(hi) = hi {
                if !hi.is_empty() || edit {
                    out.push('^');
                    group(hi, marks, out, k);
                }
            }
            out.push(' ');
        }
        El::Matrix(env, rows) => {
            out.push_str(&format!("\\begin{{{env}}}"));
            for (ri, row) in rows.iter().enumerate() {
                if ri > 0 {
                    out.push_str(" \\\\ ");
                }
                for (ci, cell) in row.iter().enumerate() {
                    if ci > 0 {
                        out.push_str(" & ");
                    }
                    emit_row(cell, marks, out, k);
                }
            }
            out.push_str(&format!("\\end{{{env}}}"));
        }
        El::Text(cmd, r) => {
            out.push_str(cmd);
            group(r, marks, out, k);
        }
        El::Accent(cmd, r) => {
            out.push_str(cmd);
            group(r, marks, out, k);
        }
        El::Raw(s) => out.push_str(s),
    }
}

/// The formula in Typst's math notation.
pub fn typst(root: &Row) -> String {
    let mut out = String::new();
    typst_row(root, &mut out);
    out.trim().to_string()
}

fn typst_row(row: &Row, out: &mut String) {
    for el in row {
        typst_el(el, out);
    }
}

fn typst_group(row: &Row) -> String {
    let mut s = String::new();
    typst_row(row, &mut s);
    let s = s.trim().to_string();
    if s.chars().count() <= 1 { s } else { format!("({s})") }
}

fn typst_cmd(c: &str) -> String {
    let name = c.trim_start_matches('\\');
    let map: &[(&str, &str)] = &[
        ("le", "<="), ("leq", "<="), ("ge", ">="), ("geq", ">="), ("ne", "!="), ("neq", "!="), ("pm", "plus.minus"), ("mp", "minus.plus"),
        ("times", "times"), ("div", "div"), ("cdot", "dot.op"), ("infty", "infinity"), ("to", "->"), ("rightarrow", "->"), ("leftarrow", "<-"),
        ("Rightarrow", "=>"), ("Longrightarrow", "==>"), ("Leftrightarrow", "<=>"), ("rightleftharpoons", "harpoons.rtlb"), ("approx", "approx"),
        ("equiv", "equiv"), ("in", "in"), ("notin", "in.not"), ("subset", "subset"), ("subseteq", "subset.eq"), ("cup", "union"), ("cap", "sect"),
        ("emptyset", "emptyset"), ("forall", "forall"), ("exists", "exists"), ("neg", "not"), ("land", "and"), ("lor", "or"), ("partial", "diff"),
        ("nabla", "nabla"), ("hbar", "planck.reduce"), ("ldots", "dots"), ("cdots", "dots.c"), ("prime", "'"), ("circ", "compose"), ("propto", "prop"),
        ("mathbb{R}", "RR"), ("langle", "angle.l"), ("rangle", "angle.r"), ("uparrow", "arrow.t"), ("downarrow", "arrow.b"), ("sim", "tilde.op"),
    ];
    map.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string()).unwrap_or_else(|| name.to_string())
}

fn typst_el(el: &El, out: &mut String) {
    let sp = |out: &mut String| {
        if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    };
    match el {
        El::Ch(c) => {
            if c.is_ascii_alphabetic() && out.chars().last().is_some_and(|l| l.is_ascii_alphabetic()) {
                out.push(' ');
            }
            match c {
                '*' => out.push_str(" * "),
                '/' => out.push_str(" slash "),
                _ => out.push(*c),
            }
        }
        El::Cmd(c) => {
            sp(out);
            out.push_str(&typst_cmd(c));
            out.push(' ');
        }
        El::Frac(a, b) => {
            sp(out);
            out.push_str(&format!("{}/{} ", typst_group(a), typst_group(b)));
        }
        El::Binom(a, b) => {
            sp(out);
            let (mut x, mut y) = (String::new(), String::new());
            typst_row(a, &mut x);
            typst_row(b, &mut y);
            out.push_str(&format!("binom({}, {}) ", x.trim(), y.trim()));
        }
        El::Sup(r) => out.push_str(&format!("^{} ", typst_group(r))),
        El::Sub(r) => out.push_str(&format!("_{} ", typst_group(r))),
        El::Sqrt(None, r) => {
            sp(out);
            out.push_str(&format!("sqrt({}) ", typst_group(r).trim_start_matches('(').trim_end_matches(')')));
        }
        El::Sqrt(Some(i), r) => {
            sp(out);
            let mut a = String::new();
            typst_row(i, &mut a);
            let mut b = String::new();
            typst_row(r, &mut b);
            out.push_str(&format!("root({}, {}) ", a.trim(), b.trim()));
        }
        El::Fence(l, r, body) => {
            let mut b = String::new();
            typst_row(body, &mut b);
            let (l, r) = (l.trim_start_matches('\\'), r.trim_start_matches('\\'));
            let (l, r) = match (l, r) {
                ("|", "|") => ("abs(", ")"),
                ("{", "}") => ("{", "}"),
                ("langle", "rangle") => ("angle.l ", " angle.r"),
                (l, r) => (l, r),
            };
            out.push_str(&format!("{l}{}{r}", b.trim()));
        }
        El::Big(c, lo, hi) => {
            sp(out);
            out.push_str(&typst_cmd(match c.as_str() {
                "\\int" => "integral",
                "\\iint" => "integral.double",
                "\\oint" => "integral.cont",
                "\\prod" => "product",
                c => c,
            }));
            if !lo.is_empty() {
                out.push_str(&format!("_{}", typst_group(lo)));
            }
            if let Some(hi) = hi.as_ref().filter(|h| !h.is_empty()) {
                out.push_str(&format!("^{}", typst_group(hi)));
            }
            out.push(' ');
        }
        El::Matrix(env, rows) => {
            sp(out);
            let cells: Vec<String> = rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| {
                            let mut s = String::new();
                            typst_row(c, &mut s);
                            s.trim().to_string()
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .collect();
            if env == "cases" {
                out.push_str(&format!("cases({}) ", cells.join(", ")));
            } else {
                let delim = match env.as_str() {
                    "bmatrix" => "delim: \"[\", ",
                    "vmatrix" => "delim: \"|\", ",
                    "matrix" => "delim: #none, ",
                    _ => "",
                };
                out.push_str(&format!("mat({delim}{}) ", cells.join("; ")));
            }
        }
        El::Text(_, r) => {
            let t: String = r.iter().map(|e| if let El::Ch(c) = e { *c } else { ' ' }).collect();
            sp(out);
            if t.chars().count() <= 2 && t.chars().all(|c| c.is_ascii_alphabetic()) {
                out.push_str(&format!("upright({t}) "));
            } else {
                out.push_str(&format!("\"{t}\" "));
            }
        }
        El::Accent(c, r) => {
            sp(out);
            let f = match c.as_str() {
                "\\vec" | "\\overrightarrow" => "arrow",
                "\\hat" | "\\widehat" => "hat",
                "\\bar" | "\\overline" => "overline",
                "\\underline" => "underline",
                "\\dot" => "dot",
                "\\ddot" => "dot.double",
                "\\tilde" => "tilde",
                _ => "accent",
            };
            let mut b = String::new();
            typst_row(r, &mut b);
            out.push_str(&format!("{f}({}) ", b.trim()));
        }
        El::Raw(s) => out.push_str(s),
    }
}

// ---------------------------------------------------------------------------------------------
// Reading LaTeX

struct Reader {
    s: Vec<char>,
    i: usize,
}

const BIG: [&str; 13] = ["\\sum", "\\prod", "\\coprod", "\\int", "\\iint", "\\iiint", "\\oint", "\\bigcup", "\\bigcap", "\\bigoplus", "\\lim", "\\limsup", "\\liminf"];
const ACCENTS: [&str; 11] = ["\\vec", "\\hat", "\\bar", "\\dot", "\\ddot", "\\tilde", "\\overline", "\\underline", "\\widehat", "\\overrightarrow", "\\check"];

impl Reader {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }
    fn starts(&self, t: &str) -> bool {
        let t: Vec<char> = t.chars().collect();
        self.s.get(self.i..self.i + t.len()).is_some_and(|w| w == t.as_slice())
    }
    /// A command's name after its backslash (letters, or one other character).
    fn command(&mut self) -> String {
        self.i += 1;
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        if self.i == start && self.peek().is_some() {
            self.i += 1;
        }
        format!("\\{}", self.s[start..self.i].iter().collect::<String>())
    }
    fn arg(&mut self) -> Row {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.i += 1;
                let r = self.row(&['}']);
                if self.peek() == Some('}') {
                    self.i += 1;
                }
                r
            }
            Some('\\') => {
                let mut r = vec![];
                self.element(&mut r);
                r
            }
            Some(c) => {
                self.i += 1;
                vec![El::Ch(c)]
            }
            None => vec![],
        }
    }
    fn delimiter(&mut self) -> String {
        self.skip_ws();
        match self.peek() {
            Some('\\') => self.command(),
            Some(c) => {
                self.i += 1;
                c.to_string()
            }
            None => ".".into(),
        }
    }
    /// A row, up to (not taking) one of `ends`, `&`, `\\`, `\right` or `\end`.
    fn row(&mut self, ends: &[char]) -> Row {
        let mut r = vec![];
        loop {
            self.skip_ws();
            match self.peek() {
                None => break,
                Some(c) if ends.contains(&c) => break,
                Some('&') => break,
                _ if self.starts("\\\\") || self.starts("\\right") || self.starts("\\end") => break,
                _ => self.element(&mut r),
            }
        }
        r
    }
    fn element(&mut self, r: &mut Row) {
        self.skip_ws();
        let Some(c) = self.peek() else { return };
        match c {
            '{' => {
                self.i += 1;
                let g = self.row(&['}']);
                if self.peek() == Some('}') {
                    self.i += 1;
                }
                r.extend(g);
            }
            '}' => self.i += 1,
            '^' => {
                self.i += 1;
                r.push(El::Sup(self.arg()));
            }
            '_' => {
                self.i += 1;
                r.push(El::Sub(self.arg()));
            }
            '\\' => {
                let cmd = self.command();
                match cmd.as_str() {
                    "\\frac" | "\\dfrac" | "\\tfrac" | "\\cfrac" => {
                        let a = self.arg();
                        let b = self.arg();
                        r.push(El::Frac(a, b));
                    }
                    "\\binom" | "\\dbinom" | "\\tbinom" => {
                        let a = self.arg();
                        let b = self.arg();
                        r.push(El::Binom(a, b));
                    }
                    "\\sqrt" => {
                        self.skip_ws();
                        let idx = if self.peek() == Some('[') {
                            self.i += 1;
                            let i = self.row(&[']']);
                            if self.peek() == Some(']') {
                                self.i += 1;
                            }
                            Some(i)
                        } else {
                            None
                        };
                        let rad = self.arg();
                        r.push(El::Sqrt(idx, rad));
                    }
                    "\\left" => {
                        let l = self.delimiter();
                        let body = self.row(&[]);
                        let rr = if self.starts("\\right") {
                            self.command();
                            self.delimiter()
                        } else {
                            ".".into()
                        };
                        r.push(El::Fence(l, rr, body));
                    }
                    "\\begin" => {
                        let env: String = {
                            let a = self.arg();
                            a.iter().map(|e| if let El::Ch(c) = e { *c } else { ' ' }).collect()
                        };
                        let mut rows: Vec<Vec<Row>> = vec![vec![]];
                        loop {
                            let cell = self.row(&[]);
                            rows.last_mut().unwrap().push(cell);
                            if self.peek() == Some('&') {
                                self.i += 1;
                            } else if self.starts("\\\\") {
                                self.i += 2;
                                rows.push(vec![]);
                            } else if self.starts("\\end") {
                                self.command();
                                self.arg();
                                break;
                            } else {
                                break;
                            }
                        }
                        rows.retain(|r| !r.is_empty() && !(r.len() == 1 && r[0].is_empty()));
                        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
                        for row in &mut rows {
                            row.resize(cols, vec![]);
                        }
                        r.push(El::Matrix(env.trim().to_string(), rows));
                    }
                    "\\text" | "\\mathrm" | "\\textrm" | "\\operatorname" | "\\mathbf" | "\\textbf" | "\\mathit" => {
                        let a = self.arg();
                        r.push(El::Text(cmd, a));
                    }
                    "\\limits" | "\\nolimits" | "\\displaystyle" | "\\textstyle" => {}
                    c if ACCENTS.contains(&c) => {
                        let a = self.arg();
                        r.push(El::Accent(cmd, a));
                    }
                    c if BIG.contains(&c) => {
                        // Its limits, in either order.
                        let (mut lo, mut hi) = (None, None);
                        loop {
                            self.skip_ws();
                            if self.starts("\\limits") || self.starts("\\nolimits") {
                                self.command();
                                continue;
                            }
                            match self.peek() {
                                Some('_') if lo.is_none() => {
                                    self.i += 1;
                                    lo = Some(self.arg());
                                }
                                Some('^') if hi.is_none() => {
                                    self.i += 1;
                                    hi = Some(self.arg());
                                }
                                _ => break,
                            }
                        }
                        match (lo, hi) {
                            (None, None) => r.push(El::Cmd(cmd)),
                            (lo, hi) => {
                                let one = c.starts_with("\\lim");
                                r.push(El::Big(cmd, lo.unwrap_or_default(), if one { hi } else { Some(hi.unwrap_or_default()) }));
                            }
                        }
                    }
                    _ => r.push(El::Cmd(cmd)),
                }
            }
            c => {
                self.i += 1;
                if !is_mark(c) {
                    r.push(El::Ch(c));
                }
            }
        }
    }
}

/// A formula's tree from its LaTeX (what can't be read piece by piece is kept as written).
pub fn parse(src: &str) -> Row {
    let mut rd = Reader { s: src.chars().collect(), i: 0 };
    let mut out = vec![];
    let mut guard = 0;
    while rd.peek().is_some() && guard < 100_000 {
        guard += 1;
        let r = rd.row(&[]);
        out.extend(r);
        // Something left that a row doesn't take (a stray `&`, `\\`, `\right`, `\end`).
        if rd.peek().is_some() {
            let start = rd.i;
            if rd.starts("\\\\") {
                rd.i += 2;
            } else if rd.peek() == Some('\\') {
                rd.command();
            } else {
                rd.i += 1;
            }
            out.push(El::Raw(rd.s[start..rd.i].iter().collect()));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Editing

/// Words typed that become what they name (MATH Keys and other math editors do the same).
const WORDS: &[&str] = &[
    "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "sin", "cos", "tan", "cot", "sec", "csc", "log", "ln", "exp", "det", "max", "min", "gcd", "deg",
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu", "pi", "rho", "sigma", "tau", "upsilon",
    "phi", "chi", "psi", "omega", "Gamma", "Delta", "Theta", "Lambda", "Xi", "Pi", "Sigma", "Phi", "Psi", "Omega", "infty", "sqrt", "sum", "prod", "int", "lim", "nabla",
];

/// What a word typed becomes, and where the caret goes in it (its first slot).
fn word_element(w: &str) -> El {
    match w {
        "sqrt" => El::Sqrt(None, vec![]),
        "sum" | "prod" | "int" => El::Big(format!("\\{w}"), vec![], Some(vec![])),
        "lim" => El::Big("\\lim".into(), vec![], None),
        w => El::Cmd(format!("\\{w}")),
    }
}

/// The formula being edited and its caret.
#[derive(Clone, Debug, Default)]
pub struct Editor {
    /// The formula object.
    pub node: u64,
    pub root: Row,
    pub cur: Cursor,
    /// Where each caret stop is in the formula's own units: its baseline point and size.
    pub places: Vec<(f64, f64, f64)>,
    /// When the caret last moved (it shows steadily for a moment after).
    pub moved: f64,
}

impl Editor {
    pub fn new(node: u64, src: &str) -> Editor {
        let root = parse(src);
        let cur = Cursor { path: vec![], pos: root.len() };
        Editor { node, root, cur, places: vec![], moved: 0.0 }
    }
    fn row(&self) -> &Row {
        row_at(&self.root, &self.cur.path).unwrap_or(&self.root)
    }
    fn row_mut(&mut self) -> &mut Row {
        let path = self.cur.path.clone();
        if row_at(&self.root, &path).is_none() {
            self.cur = Cursor { path: vec![], pos: self.root.len() };
            return &mut self.root;
        }
        row_at_mut(&mut self.root, &path).unwrap()
    }
    /// The caret's number among the stops.
    pub fn stop_index(&self) -> usize {
        stops(&self.root).iter().position(|c| *c == self.cur).unwrap_or(0)
    }
    /// Puts the caret at stop `k`.
    pub fn go_to_stop(&mut self, k: usize) {
        if let Some(c) = stops(&self.root).into_iter().nth(k) {
            self.cur = c;
        }
    }
    /// Inserts `els` at the caret; the caret goes into the first empty slot they have (or
    /// after them).
    pub fn insert(&mut self, els: Row) {
        let n = els.len();
        let (path, pos) = (self.cur.path.clone(), self.cur.pos.min(self.row().len()));
        {
            let row = self.row_mut();
            for (k, e) in els.into_iter().enumerate() {
                row.insert(pos + k, e);
            }
        }
        // The first empty slot among what was inserted.
        let all = stops(&self.root);
        let first_slot = all.iter().find(|c| {
            c.path.len() > path.len() && c.path[..path.len()] == path[..] && (pos..pos + n).contains(&c.path[path.len()].0) && row_at(&self.root, &c.path).is_some_and(|r| r.is_empty())
        });
        self.cur = match first_slot {
            Some(c) => c.clone(),
            None => Cursor { path, pos: pos + n },
        };
    }
    /// Inserts LaTeX (a key's snippet, something pasted); empty groups become slots.
    pub fn insert_latex(&mut self, src: &str) {
        let els = parse(src);
        self.insert(els);
    }
    /// A character typed.
    pub fn type_char(&mut self, c: char) {
        if !c.is_alphabetic() {
            self.convert_word(false);
        } else if let Some(w) = self.waiting_word() {
            let more = format!("{w}{c}");
            if !WORDS.iter().any(|o| o.starts_with(more.as_str())) {
                self.convert_word(false);
            }
        }
        match c {
            '/' => self.fraction(),
            '^' | '_' => {
                // Into the power (or index) right before the caret, when there's one.
                let pos = self.cur.pos;
                let before = pos.checked_sub(1).and_then(|i| self.row().get(i)).cloned();
                match before {
                    Some(El::Sup(_)) if c == '^' => self.enter_end(pos - 1),
                    Some(El::Sub(_)) if c == '_' => self.enter_end(pos - 1),
                    _ => self.insert(vec![if c == '^' { El::Sup(vec![]) } else { El::Sub(vec![]) }]),
                }
            }
            '(' => self.insert(vec![El::Fence("(".into(), ")".into(), vec![])]),
            '[' => self.insert(vec![El::Fence("[".into(), "]".into(), vec![])]),
            '{' => self.insert(vec![El::Fence("\\{".into(), "\\}".into(), vec![])]),
            ')' | ']' | '}' => {
                // Out of the brackets the caret is in (when they close like this).
                if let Some(&(e, _)) = self.cur.path.last() {
                    let parent: Vec<(usize, usize)> = self.cur.path[..self.cur.path.len() - 1].to_vec();
                    if matches!(row_at(&self.root, &parent).and_then(|r| r.get(e)), Some(El::Fence(..))) && self.cur.pos == self.row().len() {
                        self.cur = Cursor { path: parent, pos: e + 1 };
                        return;
                    }
                }
                self.insert(vec![El::Ch(c)]);
            }
            '|' => self.insert(vec![El::Fence("|".into(), "|".into(), vec![])]),
            '*' => self.insert(vec![El::Cmd("\\cdot".into())]),
            ' ' => self.convert_word(false),
            c => {
                self.insert(vec![El::Ch(c)]);
                if c.is_alphabetic() {
                    self.convert_word(true);
                }
            }
        }
    }
    /// The letters right before the caret that name something become it (as soon as no
    /// longer name could follow, or when the word ends).
    fn convert_word(&mut self, typing: bool) {
        let pos = self.cur.pos;
        let row = self.row();
        let mut start = pos;
        while start > 0 && matches!(row.get(start - 1), Some(El::Ch(c)) if c.is_ascii_alphabetic()) {
            start -= 1;
        }
        let run: String = row[start..pos].iter().map(|e| if let El::Ch(c) = e { *c } else { ' ' }).collect();
        if run.is_empty() {
            return;
        }
        let mut words: Vec<&str> = WORDS.to_vec();
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        let Some(w) = words.into_iter().find(|w| run.ends_with(*w)) else { return };
        // While typing, a word that a longer one starts with waits (sin → sinh).
        if typing && WORDS.iter().any(|o| o.len() > w.len() && o.starts_with(w)) {
            return;
        }
        let from = pos - w.len();
        let el = word_element(w);
        let row = self.row_mut();
        row.drain(from..pos);
        self.cur.pos = from;
        self.insert(vec![el]);
    }
    /// The word right before the caret that waits for more letters (sin, before sinh), if any.
    fn waiting_word(&self) -> Option<&'static str> {
        let pos = self.cur.pos;
        let row = self.row();
        let mut start = pos;
        while start > 0 && matches!(row.get(start - 1), Some(El::Ch(c)) if c.is_ascii_alphabetic()) {
            start -= 1;
        }
        let run: String = row[start..pos].iter().map(|e| if let El::Ch(c) = e { *c } else { ' ' }).collect();
        let mut words: Vec<&'static str> = WORDS.to_vec();
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        words.into_iter().find(|w| !run.is_empty() && run.ends_with(*w))
    }

    /// A fraction with what's right before the caret on top (a number, a word, a bracket...).
    fn fraction(&mut self) {
        let pos = self.cur.pos;
        let row = self.row();
        let mut start = pos;
        // A run of letters and digits, or one structure.
        while start > 0 && matches!(row.get(start - 1), Some(El::Ch(c)) if c.is_alphanumeric() || *c == '.' || *c == ',') {
            start -= 1;
        }
        if start == pos && pos > 0 && !matches!(row.get(pos - 1), Some(El::Ch(_))) {
            start = pos - 1;
            // A structure with its powers and indices.
            while start > 0 && row.get(start).is_some_and(El::is_script) {
                start -= 1;
            }
        }
        let path = self.cur.path.clone();
        let num: Row = {
            let row = self.row_mut();
            row.drain(start..pos).collect()
        };
        let had = !num.is_empty();
        {
            let row = self.row_mut();
            row.insert(start, El::Frac(num, vec![]));
        }
        let mut p = path.clone();
        p.push((start, if had { 1 } else { 0 }));
        self.cur = Cursor { path: p, pos: 0 };
    }
    /// The caret at the end of the last slot of element `i` of its row.
    fn enter_end(&mut self, i: usize) {
        let n = self.row().get(i).map(|e| e.slots().len()).unwrap_or(0);
        if n == 0 {
            return;
        }
        let mut p = self.cur.path.clone();
        p.push((i, n - 1));
        let len = row_at(&self.root, &p).map(|r| r.len()).unwrap_or(0);
        self.cur = Cursor { path: p, pos: len };
    }
    pub fn left(&mut self) {
        let k = self.stop_index();
        if k > 0 {
            self.go_to_stop(k - 1);
            // Skip the stop right before a script's base break (the same place as inside it).
        }
    }
    pub fn right(&mut self) {
        let k = self.stop_index();
        self.go_to_stop(k + 1);
    }
    pub fn home(&mut self) {
        self.cur = Cursor { path: vec![], pos: 0 };
    }
    pub fn end(&mut self) {
        self.cur = Cursor { path: vec![], pos: self.root.len() };
    }
    /// To the next empty slot (or the next slot) after the caret; back with `back`.
    pub fn tab(&mut self, back: bool) {
        let all = stops(&self.root);
        let k = all.iter().position(|c| *c == self.cur).unwrap_or(0);
        let empty = |c: &Cursor| row_at(&self.root, &c.path).is_some_and(|r| r.is_empty());
        let order: Vec<usize> = if back { (0..k).rev().collect() } else { (k + 1..all.len()).collect() };
        if let Some(i) = order.iter().copied().find(|i| empty(&all[*i])) {
            self.cur = all[i].clone();
        } else if let Some(i) = order.iter().copied().find(|i| all[*i].path != self.cur.path && all[*i].pos == 0) {
            self.cur = all[i].clone();
        }
    }
    /// The caret to the stop nearest it up (or down), from where the stops are.
    pub fn vertical(&mut self, up: bool) {
        let k = self.stop_index();
        let Some(&(x, y, s)) = self.places.get(k) else { return };
        let mut best: Option<(f64, usize)> = None;
        for (i, &(px, py, _)) in self.places.iter().enumerate() {
            let dy = if up { y - py } else { py - y };
            if dy < s * 0.25 {
                continue;
            }
            let d = (px - x).abs() + dy * 0.5;
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, i));
            }
        }
        if let Some((_, i)) = best {
            self.go_to_stop(i);
        }
    }
    /// The stop nearest a point of the formula (its own units).
    pub fn nearest_stop(&self, p: (f64, f64)) -> Option<usize> {
        self.places.iter().enumerate().min_by(|a, b| {
            let da = (a.1 .0 - p.0).abs() + (a.1 .1 - a.1 .2 * 0.3 - p.1).abs() * 0.6;
            let db = (b.1 .0 - p.0).abs() + (b.1 .1 - b.1 .2 * 0.3 - p.1).abs() * 0.6;
            da.total_cmp(&db)
        }).map(|x| x.0)
    }
    pub fn backspace(&mut self) {
        let pos = self.cur.pos;
        if pos > 0 {
            let prev = self.row()[pos - 1].clone();
            if prev.slots().is_empty() || prev.hollow() {
                self.row_mut().remove(pos - 1);
                self.cur.pos = pos - 1;
            } else {
                // Into a structure first (its last slot), as math editors do.
                self.enter_end(pos - 1);
            }
            return;
        }
        // At the start of a slot: out of the structure; an empty one goes.
        let Some(&(e, _)) = self.cur.path.last() else { return };
        let parent: Vec<(usize, usize)> = self.cur.path[..self.cur.path.len() - 1].to_vec();
        let hollow = row_at(&self.root, &parent).and_then(|r| r.get(e)).is_some_and(|el| el.hollow());
        self.cur = Cursor { path: parent, pos: e };
        if hollow {
            self.row_mut().remove(e);
        } else {
            // A structure with something in it: what's in its first slot stays, the rest goes
            // only when it's all empty — so the caret just steps out before it.
        }
    }
    pub fn delete(&mut self) {
        let pos = self.cur.pos;
        let len = self.row().len();
        if pos < len {
            let next = self.row()[pos].clone();
            if next.slots().is_empty() || next.hollow() {
                self.row_mut().remove(pos);
            } else {
                self.right();
            }
        }
    }
    /// A matrix's rows or columns: adds one after the caret's cell (or takes it away).
    pub fn matrix_change(&mut self, add: bool, row: bool) {
        // The matrix the caret is in, nearest out.
        for depth in (0..self.cur.path.len()).rev() {
            let (e, slot) = self.cur.path[depth];
            let parent: Vec<(usize, usize)> = self.cur.path[..depth].to_vec();
            let Some(El::Matrix(_, rows)) = row_at_mut(&mut self.root, &parent).and_then(|r| r.get_mut(e)) else { continue };
            let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
            let (ri, ci) = (slot / cols, slot % cols);
            match (add, row) {
                (true, true) => rows.insert(ri + 1, vec![vec![]; cols]),
                (true, false) => rows.iter_mut().for_each(|r| r.insert(ci + 1, vec![])),
                (false, true) if rows.len() > 1 => {
                    rows.remove(ri);
                }
                (false, false) if cols > 1 => rows.iter_mut().for_each(|r| {
                    r.remove(ci);
                }),
                _ => {}
            }
            let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
            let n = rows.len() * cols;
            let mut p = parent;
            p.push((e, slot.min(n.saturating_sub(1))));
            self.cur = Cursor { path: p, pos: 0 };
            return;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The keyboards (MATH Keys' six: basic, pure maths, statistics, physics, chemistry and graphs)

/// A key: what it shows, what it inserts (LaTeX, `{}` for a slot) and its help.
pub struct Key {
    pub label: &'static str,
    pub latex: &'static str,
    pub help: &'static str,
}

const fn k(label: &'static str, latex: &'static str, help: &'static str) -> Key {
    Key { label, latex, help }
}

/// A keyboard: its name and its groups of keys.
pub struct Keyboard {
    pub name: &'static str,
    pub groups: &'static [(&'static str, &'static [Key])],
}

/// "/" inserts a fraction with what's before the caret on top.
pub const FRACTION: &str = "\\frac{}{}";

pub const KEYBOARDS: [Keyboard; 5] = [
    Keyboard {
        name: "Básico",
        groups: &[
            ("Trigonometría", &[k("sin", "\\sin", "Seno"), k("cos", "\\cos", "Coseno"), k("tan", "\\tan", "Tangente"), k("csc", "\\csc", "Cosecante"), k("sec", "\\sec", "Secante"), k("cot", "\\cot", "Cotangente"), k("θ", "\\theta", "Theta"), k("α", "\\alpha", "Alfa"), k("β", "\\beta", "Beta"), k("π", "\\pi", "Pi"), k("∩", "\\cap", "Intersección"), k("∪", "\\cup", "Unión")]),
            ("Operaciones", &[k("a/b", FRACTION, "Fracción (también con /)"), k("≤", "\\le", "Menor o igual"), k("≥", "\\ge", "Mayor o igual"), k("≠", "\\ne", "Distinto"), k("xₙ", "_{}", "Subíndice (también con _)"), k("xⁿ", "^{}", "Potencia (también con ^)"), k("ⁿ√", "\\sqrt[]{}", "Raíz enésima"), k("√", "\\sqrt{}", "Raíz cuadrada"), k("|x|", "\\left|\\right|", "Valor absoluto"), k("log", "\\log", "Logaritmo"), k("logₙ", "\\log_{}", "Logaritmo en base n"), k("ln", "\\ln", "Logaritmo natural"), k("⟹", "\\Longrightarrow", "Implica"), k("±", "\\pm", "Más o menos"), k("×", "\\times", "Por"), k("÷", "\\div", "Entre"), k("·", "\\cdot", "Producto (también con *)")]),
            ("Cálculo", &[k("Σ", "\\sum_{}^{}", "Sumatorio"), k("lim", "\\lim_{}", "Límite"), k("∫", "\\int", "Integral"), k("∫ₐᵇ", "\\int_{}^{}", "Integral definida"), k("∞", "\\infty", "Infinito"), k("∈", "\\in", "Pertenece"), k("d/dx", "\\frac{d}{dx}", "Derivada"), k("∂", "\\partial", "Derivada parcial"), k("( )", "\\begin{pmatrix}{}&{}\\\\{}&{}\\end{pmatrix}", "Matriz 2 × 2"), k("{ ", "\\begin{cases}{}&{}\\\\{}&{}\\end{cases}", "Función por partes")]),
        ],
    },
    Keyboard {
        name: "Matemática pura",
        groups: &[
            ("Conjuntos", &[k("ℕ", "\\mathbb{N}", "Naturales"), k("ℤ", "\\mathbb{Z}", "Enteros"), k("ℚ", "\\mathbb{Q}", "Racionales"), k("ℝ", "\\mathbb{R}", "Reales"), k("ℂ", "\\mathbb{C}", "Complejos"), k("∅", "\\emptyset", "Vacío"), k("⊂", "\\subset", "Subconjunto"), k("⊆", "\\subseteq", "Subconjunto o igual"), k("∉", "\\notin", "No pertenece"), k("∖", "\\setminus", "Diferencia")]),
            ("Lógica", &[k("∀", "\\forall", "Para todo"), k("∃", "\\exists", "Existe"), k("¬", "\\neg", "No"), k("∧", "\\land", "Y"), k("∨", "\\lor", "O"), k("⇒", "\\Rightarrow", "Implica"), k("⇔", "\\Leftrightarrow", "Si y solo si"), k("∴", "\\therefore", "Por lo tanto")]),
            ("Operadores", &[k("∘", "\\circ", "Composición"), k("⊕", "\\oplus", "Suma directa"), k("⊗", "\\otimes", "Producto tensorial"), k("≈", "\\approx", "Aproximadamente"), k("≡", "\\equiv", "Equivalente"), k("∝", "\\propto", "Proporcional"), k("⌊x⌋", "\\left\\lfloor\\right\\rfloor", "Parte entera"), k("⌈x⌉", "\\left\\lceil\\right\\rceil", "Techo"), k("n!", "!", "Factorial"), k("Π", "\\prod_{}^{}", "Productorio")]),
        ],
    },
    Keyboard {
        name: "Estadística",
        groups: &[
            ("Medidas", &[k("x̄", "\\bar{x}", "Media"), k("μ", "\\mu", "Media de la población"), k("σ", "\\sigma", "Desviación típica"), k("σ²", "\\sigma^{2}", "Varianza"), k("ρ", "\\rho", "Correlación"), k("x̂", "\\hat{}", "Estimador"), k("Σxᵢ", "\\sum_{i=1}^{n} x_{i}", "Suma de los datos")]),
            ("Probabilidad", &[k("P(A)", "P\\left(\\right)", "Probabilidad"), k("P(A|B)", "P\\left(A\\mid B\\right)", "Probabilidad condicionada"), k("E[X]", "E\\left[\\right]", "Esperanza"), k("Var", "\\operatorname{Var}\\left(\\right)", "Varianza"), k("(n k)", "\\binom{}{}", "Combinaciones"), k("χ²", "\\chi^{2}", "Ji cuadrado"), k("N(μ,σ²)", "N\\left(\\mu,\\sigma^{2}\\right)", "Normal")]),
        ],
    },
    Keyboard {
        name: "Física",
        groups: &[
            ("Vectores", &[k("v⃗", "\\vec{}", "Vector"), k("â", "\\hat{}", "Vector unitario"), k("ẋ", "\\dot{}", "Derivada en el tiempo"), k("ẍ", "\\ddot{}", "Segunda derivada"), k("‖v‖", "\\left\\|\\right\\|", "Módulo"), k("∇", "\\nabla", "Nabla"), k("×", "\\times", "Producto vectorial"), k("·", "\\cdot", "Producto escalar")]),
            ("Cuántica y constantes", &[k("ℏ", "\\hbar", "h barra"), k("⟨ψ|", "\\left\\langle\\right|", "Bra"), k("|ψ⟩", "\\left|\\right\\rangle", "Ket"), k("⟨φ|ψ⟩", "\\left\\langle\\mid\\right\\rangle", "Producto interno"), k("Δ", "\\Delta", "Delta"), k("Ω", "\\Omega", "Ohmio"), k("λ", "\\lambda", "Lambda"), k("ω", "\\omega", "Omega"), k("ε₀", "\\varepsilon_{0}", "Permitividad"), k("μ₀", "\\mu_{0}", "Permeabilidad"), k("∮", "\\oint", "Integral de línea")]),
        ],
    },
    Keyboard {
        name: "Química",
        groups: &[
            ("Elementos", &[k("H", "\\mathrm{H}", "Hidrógeno"), k("C", "\\mathrm{C}", "Carbono"), k("N", "\\mathrm{N}", "Nitrógeno"), k("O", "\\mathrm{O}", "Oxígeno"), k("Na", "\\mathrm{Na}", "Sodio"), k("Cl", "\\mathrm{Cl}", "Cloro"), k("S", "\\mathrm{S}", "Azufre"), k("P", "\\mathrm{P}", "Fósforo"), k("Fe", "\\mathrm{Fe}", "Hierro"), k("Ca", "\\mathrm{Ca}", "Calcio"), k("K", "\\mathrm{K}", "Potasio"), k("Mg", "\\mathrm{Mg}", "Magnesio")]),
            ("Reacciones", &[k("→", "\\rightarrow", "Da"), k("⇌", "\\rightleftharpoons", "Equilibrio"), k("↑", "\\uparrow", "Gas que se desprende"), k("↓", "\\downarrow", "Precipitado"), k("Δ", "\\Delta", "Calor"), k("(s)", "\\left(\\mathrm{s}\\right)", "Sólido"), k("(l)", "\\left(\\mathrm{l}\\right)", "Líquido"), k("(g)", "\\left(\\mathrm{g}\\right)", "Gas"), k("(aq)", "\\left(\\mathrm{aq}\\right)", "Disuelto en agua"), k("⁺", "^{+}", "Carga positiva"), k("⁻", "^{-}", "Carga negativa"), k("ₙ", "_{}", "Número de átomos")]),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_editing() {
        let src = "x = \\frac{-b \\pm \\sqrt{b^{2} - 4ac}}{2a}";
        let t = parse(src);
        let back = latex(&t, Marks::None);
        assert_eq!(parse(&back), t);
        let mut e = Editor::new(1, "");
        for c in "1/2".chars() {
            e.type_char(c);
        }
        assert_eq!(latex(&e.root, Marks::None), "\\frac{1}{2}");
        let mut e = Editor::new(1, "");
        for c in "x^2".chars() {
            e.type_char(c);
        }
        e.right();
        for c in "+alpha".chars() {
            e.type_char(c);
        }
        assert_eq!(latex(&e.root, Marks::None), "x^{2}+\\alpha ");
        // Editing marks: one per stop, a box per empty slot.
        let mut f = Editor::new(1, "");
        f.insert_latex(FRACTION);
        let m = latex(&f.root, Marks::Edit);
        assert_eq!(m.chars().filter(|c| *c == SLOT).count(), 2);
        assert_eq!(stops(&f.root).len(), 4);
        let mut g = Editor::new(1, "");
        for c in "sinx".chars() {
            g.type_char(c);
        }
        assert_eq!(latex(&g.root, Marks::None), "\\sin x");
        assert!(typst(&parse("\\frac{a}{b}+\\sqrt{x}")).contains("a/b"));
        // Matrices and cases come back as they were.
        let m = parse("\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}");
        assert!(matches!(&m[0], El::Matrix(env, rows) if env == "pmatrix" && rows.len() == 2 && rows[0].len() == 2));
    }
}
