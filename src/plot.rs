//! Function graphs for the Math mode (MATH Keys' graphing keyboard): cartesian y = f(x), polar
//! r = f(θ), parametric x(t); y(t) and 3D surfaces z = f(x, y), drawn as vector shapes and text
//! in the graph's own box (0, 0 at its top left, y down), clipped to it.

use kurbo::{BezPath, Point, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlotKind {
    #[default]
    Cartesian,
    Polar,
    Parametric,
    Surface,
}

impl PlotKind {
    pub const ALL: [(PlotKind, &'static str); 4] = [(PlotKind::Cartesian, "Cartesiana"), (PlotKind::Polar, "Polar"), (PlotKind::Parametric, "Paramétrica"), (PlotKind::Surface, "Superficie 3D")];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlotFn {
    pub expr: String,
    pub color: [u8; 4],
    pub width: f64,
    pub dashed: bool,
    pub visible: bool,
}

impl Default for PlotFn {
    fn default() -> Self {
        PlotFn { expr: "sin(x)".into(), color: [0x2F, 0x6F, 0xE4, 255], width: 1.6, dashed: false, visible: true }
    }
}

/// The colours new functions take, in turn.
pub const COLORS: [[u8; 4]; 6] = [[0x2F, 0x6F, 0xE4, 255], [0xE4, 0x57, 0x2E, 255], [0x2A, 0x9D, 0x8F, 255], [0x9B, 0x5D, 0xE5, 255], [0xF3, 0xA7, 0x12, 255], [0x1D, 0x35, 0x57, 255]];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plot {
    pub kind: PlotKind,
    pub w: f64,
    pub h: f64,
    pub x: [f64; 2],
    pub y: [f64; 2],
    pub z: [f64; 2],
    pub t: [f64; 2],
    pub functions: Vec<PlotFn>,
    pub grid: bool,
    pub axes: bool,
    pub numbers: bool,
    pub arrows: bool,
    pub x_label: String,
    pub y_label: String,
    pub yaw: f64,
    pub pitch: f64,
    pub font_size: f64,
    pub ink: [u8; 4],
    pub grid_ink: [u8; 4],
    pub background: Option<[u8; 4]>,
}

impl Default for Plot {
    fn default() -> Self {
        Plot {
            kind: PlotKind::Cartesian,
            w: 320.0,
            h: 240.0,
            x: [-6.0, 6.0],
            y: [-4.0, 4.0],
            z: [0.0, 0.0],
            t: [0.0, std::f64::consts::TAU],
            functions: vec![PlotFn::default()],
            grid: true,
            axes: true,
            numbers: true,
            arrows: true,
            x_label: "x".into(),
            y_label: "y".into(),
            yaw: 35.0,
            pitch: 25.0,
            font_size: 9.0,
            ink: [0x1D, 0x1D, 0x1F, 255],
            grid_ink: [0xD8, 0xDB, 0xE2, 255],
            background: Some([255, 255, 255, 255]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct PlotText {
    pub text: String,
    pub at: Point,
    pub size: f64,
    pub color: [u8; 4],
    pub align: Align,
}

#[derive(Default)]
pub struct PlotPrims {
    pub fills: Vec<(BezPath, [u8; 4])>,
    pub lines: Vec<(BezPath, [u8; 4], f64, bool)>,
    pub texts: Vec<PlotText>,
}

// ---------------------------------------------------------------------------------------------
// Expressions

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Var(char),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

const FUNCS: [&str; 27] = ["arcsin", "arccos", "arctan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "sin", "cos", "tan", "cot", "sec", "csc", "exp", "ln", "log2", "log", "sqrt", "cbrt", "abs", "floor", "ceil", "round", "sign", "max"];
const FUNCS2: [&str; 1] = ["min"];

/// Plain text from what may be LaTeX: \frac{a}{b} → (a)/(b), \sqrt{x} → sqrt(x), commands
/// without their backslash, braces as brackets.
fn delatex(s: &str) -> String {
    let mut s = s.replace("\\left", "").replace("\\right", "").replace("\\cdot", "*").replace("\\times", "*").replace("\\div", "/").replace("\\,", "").replace("\\;", "").replace("\\!", "");
    // \frac{a}{b} and \sqrt[n]{x}, innermost first.
    for _ in 0..32 {
        let Some(i) = s.find("\\frac{").or_else(|| s.find("\\dfrac{")) else { break };
        let open = s[i..].find('{').map(|k| i + k).unwrap_or(i);
        let (a, after_a) = braced(&s, open);
        let open_b = s[after_a..].find('{').map(|k| after_a + k).unwrap_or(after_a);
        let (b, after_b) = braced(&s, open_b);
        s = format!("{}(({})/({})){}", &s[..i], a, b, &s[after_b..]);
    }
    for _ in 0..32 {
        let Some(i) = s.find("\\sqrt") else { break };
        let mut j = i + 5;
        let mut index = None;
        if s[j..].starts_with('[') {
            let close = s[j..].find(']').map(|k| j + k).unwrap_or(j);
            index = Some(s[j + 1..close].to_string());
            j = close + 1;
        }
        let (body, after) = if s[j..].starts_with('{') { braced(&s, j) } else { (String::new(), j) };
        let rep = match index {
            Some(n) => format!("(({})^(1/({})))", body, n),
            None => format!("sqrt({body})"),
        };
        s = format!("{}{}{}", &s[..i], rep, &s[after..]);
    }
    s.replace('\\', "").replace('{', "(").replace('}', ")")
}

/// The text inside the braces opening at `open`, and the index after the closing one.
fn braced(s: &str, open: usize) -> (String, usize) {
    let b = s.as_bytes();
    let mut depth = 0;
    for (k, &c) in b.iter().enumerate().skip(open) {
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return (s[open + 1..k].to_string(), k + 1);
            }
        }
    }
    (s.get(open + 1..).unwrap_or("").to_string(), s.len())
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Id(String),
    Op(char),
}

fn tokens(src: &str) -> Result<Vec<Tok>, String> {
    let src = delatex(src);
    let mut out = vec![];
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || ((c == '.' || c == ',') && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || ((cs[i] == '.' || cs[i] == ',') && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit()))) {
                i += 1;
            }
            let t: String = cs[start..i].iter().collect::<String>().replace(',', ".");
            out.push(Tok::Num(t.parse().map_err(|_| format!("Número no válido: {t}"))?));
        } else if c.is_alphabetic() || c == 'π' || c == 'θ' {
            let start = i;
            while i < cs.len() && (cs[i].is_alphabetic() || cs[i].is_ascii_digit()) {
                i += 1;
            }
            out.push(Tok::Id(cs[start..i].iter().collect()));
        } else {
            let op = match c {
                '−' | '–' => '-',
                '×' | '·' | '⋅' => '*',
                '÷' => '/',
                '√' => {
                    out.push(Tok::Id("sqrt".into()));
                    i += 1;
                    continue;
                }
                '²' | '³' => {
                    out.push(Tok::Op('^'));
                    out.push(Tok::Num(if c == '²' { 2.0 } else { 3.0 }));
                    i += 1;
                    continue;
                }
                '[' => '(',
                ']' => ')',
                c => c,
            };
            if !"+-*/^(),|;=".contains(op) {
                return Err(format!("No se entiende «{c}»."));
            }
            out.push(Tok::Op(op));
            i += 1;
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Result<Expr, String> {
        let mut a = self.product()?;
        loop {
            if self.eat('+') {
                a = Expr::Bin('+', Box::new(a), Box::new(self.product()?));
            } else if self.eat('-') {
                a = Expr::Bin('-', Box::new(a), Box::new(self.product()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn starts_factor(&self) -> bool {
        matches!(self.peek(), Some(Tok::Num(_) | Tok::Id(_) | Tok::Op('(')))
    }
    fn product(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            if self.eat('*') {
                a = Expr::Bin('*', Box::new(a), Box::new(self.unary()?));
            } else if self.eat('/') {
                a = Expr::Bin('/', Box::new(a), Box::new(self.unary()?));
            } else if self.starts_factor() {
                // Implicit: 2x, 2(x+1), x sin x.
                a = Expr::Bin('*', Box::new(a), Box::new(self.power()?));
            } else {
                return Ok(a);
            }
        }
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<Expr, String> {
        let base = self.atom()?;
        if self.eat('^') {
            let e = self.unary()?;
            return Ok(Expr::Bin('^', Box::new(base), Box::new(e)));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Num(v)) => {
                self.i += 1;
                Ok(Expr::Num(v))
            }
            Some(Tok::Op('(')) => {
                self.i += 1;
                let e = self.sum()?;
                if !self.eat(')') {
                    return Err("Falta cerrar un paréntesis.".into());
                }
                Ok(e)
            }
            Some(Tok::Op('|')) => {
                self.i += 1;
                let e = self.sum()?;
                if !self.eat('|') {
                    return Err("Falta cerrar un valor absoluto.".into());
                }
                Ok(Expr::Call("abs".into(), vec![e]))
            }
            Some(Tok::Id(id)) => {
                self.i += 1;
                self.ident(&id)
            }
            Some(Tok::Op(c)) => Err(format!("Falta algo antes de «{c}».")),
            None => Err("La expresión está incompleta.".into()),
        }
    }
    /// A name: a function (with or without brackets), a constant, a variable, or several
    /// letters run together (xy = x·y).
    fn ident(&mut self, id: &str) -> Result<Expr, String> {
        let lower = id.to_lowercase();
        let name = match lower.as_str() {
            "asin" => "arcsin",
            "acos" => "arccos",
            "atan" => "arctan",
            "sen" => "sin",
            "tg" => "tan",
            n => n,
        }
        .to_string();
        if FUNCS.contains(&name.as_str()) || FUNCS2.contains(&name.as_str()) {
            // f^2(x): a power of the function.
            let mut pow = None;
            if self.eat('^') {
                pow = Some(self.atom()?);
            }
            let args = if self.eat('(') {
                let mut a = vec![self.sum()?];
                while self.eat(',') || self.eat(';') {
                    a.push(self.sum()?);
                }
                if !self.eat(')') {
                    return Err("Falta cerrar un paréntesis.".into());
                }
                a
            } else {
                vec![self.power()?]
            };
            let call = Expr::Call(name, args);
            return Ok(match pow {
                Some(p) => Expr::Bin('^', Box::new(call), Box::new(p)),
                None => call,
            });
        }
        match lower.as_str() {
            "pi" | "π" => return Ok(Expr::Num(std::f64::consts::PI)),
            "e" => return Ok(Expr::Num(std::f64::consts::E)),
            "theta" | "θ" | "t" => return Ok(Expr::Var('t')),
            "x" | "y" => return Ok(Expr::Var(lower.chars().next().unwrap())),
            _ => {}
        }
        // Letters run together: each one a factor (xy, 2xt).
        let mut out: Option<Expr> = None;
        for c in id.chars() {
            let f = match c {
                'x' | 'y' | 't' | 'θ' => Expr::Var(if c == 'θ' { 't' } else { c }),
                'π' => Expr::Num(std::f64::consts::PI),
                'e' => Expr::Num(std::f64::consts::E),
                c if c.is_ascii_digit() => Expr::Num(c.to_digit(10).unwrap_or(0) as f64),
                c => return Err(format!("No se conoce «{c}»: usa x, y, t o θ.")),
            };
            out = Some(match out {
                Some(o) => Expr::Bin('*', Box::new(o), Box::new(f)),
                None => f,
            });
        }
        out.ok_or_else(|| "La expresión está incompleta.".into())
    }
}

/// An expression from what was written (a leading `y =`, `r =`, `z =` or `f(x) =` is left out).
pub fn parse(src: &str) -> Result<Expr, String> {
    let mut s = src.trim().to_string();
    if let Some(eq) = s.find('=') {
        let left = s[..eq].trim().to_lowercase();
        if matches!(left.as_str(), "y" | "r" | "z" | "f(x)" | "g(x)" | "h(x)" | "f(x,y)" | "r(θ)" | "r(t)" | "f" | "x" | "y(x)") {
            s = s[eq + 1..].to_string();
        }
    }
    let t = tokens(&s)?;
    if t.is_empty() {
        return Err("Escribe una expresión.".into());
    }
    let mut p = P { t, i: 0 };
    let e = p.sum()?;
    if p.i < p.t.len() {
        return Err("Sobra algo al final de la expresión.".into());
    }
    Ok(e)
}

pub fn eval(e: &Expr, x: f64, y: f64, t: f64) -> f64 {
    match e {
        Expr::Num(v) => *v,
        Expr::Var('x') => x,
        Expr::Var('y') => y,
        Expr::Var(_) => t,
        Expr::Neg(a) => -eval(a, x, y, t),
        Expr::Bin(op, a, b) => {
            let (a, b) = (eval(a, x, y, t), eval(b, x, y, t));
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                _ => {
                    // Odd roots of negative numbers stay real: (−8)^(1/3) = −2.
                    if a < 0.0 && b.fract() != 0.0 {
                        let inv = 1.0 / b;
                        if (inv.round() - inv).abs() < 1e-9 && (inv.round() as i64) % 2 != 0 {
                            return -(-a).powf(b);
                        }
                    }
                    a.powf(b)
                }
            }
        }
        Expr::Call(f, args) => {
            let a = args.first().map(|a| eval(a, x, y, t)).unwrap_or(f64::NAN);
            let b = args.get(1).map(|b| eval(b, x, y, t)).unwrap_or(f64::NAN);
            match f.as_str() {
                "sin" => a.sin(),
                "cos" => a.cos(),
                "tan" => a.tan(),
                "cot" => 1.0 / a.tan(),
                "sec" => 1.0 / a.cos(),
                "csc" => 1.0 / a.sin(),
                "arcsin" => a.asin(),
                "arccos" => a.acos(),
                "arctan" => a.atan(),
                "sinh" => a.sinh(),
                "cosh" => a.cosh(),
                "tanh" => a.tanh(),
                "exp" => a.exp(),
                "ln" => a.ln(),
                "log" => a.log10(),
                "log2" => a.log2(),
                "sqrt" => a.sqrt(),
                "cbrt" => a.cbrt(),
                "abs" => a.abs(),
                "floor" => a.floor(),
                "ceil" => a.ceil(),
                "round" => a.round(),
                "sign" => a.signum(),
                "max" => a.max(b),
                "min" => a.min(b),
                _ => f64::NAN,
            }
        }
    }
}

/// Each function's mistake, if it has one.
pub fn check(p: &Plot) -> Vec<Option<String>> {
    p.functions.iter().map(|f| parts(p.kind, &f.expr).err()).collect()
}

/// The expressions a function has (two for a parametric one: x(t); y(t)).
fn parts(kind: PlotKind, src: &str) -> Result<Vec<Expr>, String> {
    if kind == PlotKind::Parametric {
        let mut v = vec![];
        for s in src.split(';') {
            v.push(parse(s)?);
        }
        if v.len() != 2 {
            return Err("Escribe x(t); y(t), separadas por «;».".into());
        }
        Ok(v)
    } else {
        Ok(vec![parse(src)?])
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing

/// Nice tick steps: 1, 2 or 5 × 10ᵏ, about `n` of them across `span`.
pub fn nice_step(span: f64, n: f64) -> f64 {
    let raw = (span.abs() / n.max(1.0)).max(1e-12);
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    let k = if m < 1.5 { 1.0 } else if m < 3.5 { 2.0 } else if m < 7.5 { 5.0 } else { 10.0 };
    k * p
}

/// A number as Spanish writes it: decimal comma, a true minus, no trailing zeros.
pub fn number(v: f64, step: f64) -> String {
    let dec = if step >= 1.0 { 0 } else { (-step.log10()).ceil().max(0.0) as usize };
    let mut s = format!("{:.*}", dec, v);
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if s == "-0" {
        s = "0".into();
    }
    s.replace('.', ",").replace('-', "−")
}

fn rgba(c: [u8; 4], a: f64) -> [u8; 4] {
    [c[0], c[1], c[2], ((c[3] as f64) * a).round() as u8]
}

/// Lines clipped to the box: a polyline split where it leaves it.
fn clipped(pts: &[Option<Point>], w: f64, h: f64) -> BezPath {
    let inside = |p: Point| (-0.5..=w + 0.5).contains(&p.x) && (-0.5..=h + 0.5).contains(&p.y);
    let mut b = BezPath::new();
    let mut pen = false;
    for pair in pts.windows(2) {
        let (Some(a), Some(c)) = (pair[0], pair[1]) else {
            pen = false;
            continue;
        };
        // Clip the segment to the box (Liang–Barsky).
        let d = c - a;
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let mut ok = true;
        for (p, q) in [(-d.x, a.x), (d.x, w - a.x), (-d.y, a.y), (d.y, h - a.y)] {
            if p.abs() < 1e-12 {
                if q < 0.0 {
                    ok = false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        if !ok || t0 > t1 {
            pen = false;
            continue;
        }
        let (s, e) = (a + d * t0, a + d * t1);
        if !pen || t0 > 0.0 || !inside(a) {
            b.move_to(s);
        }
        b.line_to(e);
        pen = t1 >= 1.0;
    }
    b
}

/// The graph as shapes and text, in its own box.
pub fn build(p: &Plot) -> PlotPrims {
    let mut out = PlotPrims::default();
    let (w, h) = (p.w.max(20.0), p.h.max(20.0));
    if let Some(bg) = p.background {
        out.fills.push((kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, w, h), 0.1), bg));
    }
    if p.kind == PlotKind::Surface {
        surface(p, w, h, &mut out);
        return out;
    }
    let (x0, x1) = (p.x[0].min(p.x[1] - 1e-9), p.x[1]);
    let (y0, y1) = (p.y[0].min(p.y[1] - 1e-9), p.y[1]);
    let sx = w / (x1 - x0);
    let sy = h / (y1 - y0);
    let to = |x: f64, y: f64| Point::new((x - x0) * sx, h - (y - y0) * sy);
    let (stx, sty) = (nice_step(x1 - x0, w / 48.0), nice_step(y1 - y0, h / 40.0));
    // The grid.
    if p.grid {
        let mut g = BezPath::new();
        let mut v = (x0 / stx).ceil() * stx;
        while v <= x1 + 1e-9 {
            g.move_to(to(v, y0));
            g.line_to(to(v, y1));
            v += stx;
        }
        let mut v = (y0 / sty).ceil() * sty;
        while v <= y1 + 1e-9 {
            g.move_to(to(x0, v));
            g.line_to(to(x1, v));
            v += sty;
        }
        out.lines.push((g, p.grid_ink, 0.5, false));
    }
    // The axes through 0 (or along the edges), their ticks, numbers and arrows.
    if p.axes {
        let ax = if (y0..=y1).contains(&0.0) { 0.0 } else { y0 };
        let ay = if (x0..=x1).contains(&0.0) { 0.0 } else { x0 };
        let mut a = BezPath::new();
        a.move_to(to(x0, ax));
        a.line_to(to(x1, ax));
        a.move_to(to(ay, y0));
        a.line_to(to(ay, y1));
        let mut v = (x0 / stx).ceil() * stx;
        let fs = p.font_size.max(4.0);
        while v <= x1 + 1e-9 {
            let q = to(v, ax);
            a.move_to(q + Vec2::new(0.0, -2.5));
            a.line_to(q + Vec2::new(0.0, 2.5));
            if p.numbers && v.abs() > stx * 1e-6 && q.x > fs && q.x < w - fs {
                out.texts.push(PlotText { text: number(v, stx), at: Point::new(q.x, (q.y + fs + 3.0).min(h - 2.0)), size: fs, color: p.ink, align: Align::Center });
            }
            v += stx;
        }
        let mut v = (y0 / sty).ceil() * sty;
        while v <= y1 + 1e-9 {
            let q = to(ay, v);
            a.move_to(q + Vec2::new(-2.5, 0.0));
            a.line_to(q + Vec2::new(2.5, 0.0));
            if p.numbers && v.abs() > sty * 1e-6 && q.y > fs && q.y < h - fs * 0.5 {
                out.texts.push(PlotText { text: number(v, sty), at: Point::new((q.x - 4.0).max(fs * 1.5), q.y + fs * 0.35), size: fs, color: p.ink, align: Align::Right });
            }
            v += sty;
        }
        out.lines.push((a, p.ink, 0.9, false));
        if p.arrows {
            let tip = |at: Point, dir: Vec2| -> BezPath {
                let n = Vec2::new(-dir.y, dir.x);
                let mut b = BezPath::new();
                b.move_to(at);
                b.line_to(at - dir * 7.0 + n * 3.2);
                b.line_to(at - dir * 7.0 - n * 3.2);
                b.close_path();
                b
            };
            out.fills.push((tip(to(x1, ax), Vec2::new(1.0, 0.0)), p.ink));
            out.fills.push((tip(to(ay, y1), Vec2::new(0.0, -1.0)), p.ink));
        }
        let fs = p.font_size.max(4.0);
        if !p.x_label.is_empty() {
            out.texts.push(PlotText { text: p.x_label.clone(), at: Point::new(w - 4.0, (to(x1, ax).y - 5.0).max(fs)), size: fs * 1.1, color: p.ink, align: Align::Right });
        }
        if !p.y_label.is_empty() {
            out.texts.push(PlotText { text: p.y_label.clone(), at: Point::new(to(ay, y1).x + 8.0, fs * 1.2), size: fs * 1.1, color: p.ink, align: Align::Left });
        }
    }
    // The functions.
    for f in p.functions.iter().filter(|f| f.visible) {
        let Ok(ex) = parts(p.kind, &f.expr) else { continue };
        let mut pts: Vec<Option<Point>> = vec![];
        match p.kind {
            PlotKind::Cartesian => {
                let n = (w * 2.0).max(400.0) as usize;
                let mut last: Option<f64> = None;
                for i in 0..=n {
                    let x = x0 + (x1 - x0) * i as f64 / n as f64;
                    let y = eval(&ex[0], x, 0.0, x);
                    // A jump across the view (tan x, 1/x): the line breaks there.
                    let jump = last.is_some_and(|l| (y - l).abs() > (y1 - y0) * 1.5 && (y.signum() != l.signum() || (y - l).abs() > (y1 - y0) * 4.0));
                    if !y.is_finite() || jump {
                        pts.push(None);
                    }
                    pts.push(y.is_finite().then(|| to(x, y.clamp(y0 - (y1 - y0) * 4.0, y1 + (y1 - y0) * 4.0))));
                    last = y.is_finite().then_some(y);
                }
            }
            PlotKind::Polar | PlotKind::Parametric => {
                let (t0, t1) = (p.t[0], p.t[1]);
                let n = 1200;
                for i in 0..=n {
                    let t = t0 + (t1 - t0) * i as f64 / n as f64;
                    let (x, y) = if p.kind == PlotKind::Polar {
                        let r = eval(&ex[0], 0.0, 0.0, t);
                        (r * t.cos(), r * t.sin())
                    } else {
                        (eval(&ex[0], 0.0, 0.0, t), eval(&ex[1], 0.0, 0.0, t))
                    };
                    pts.push((x.is_finite() && y.is_finite()).then(|| to(x, y)));
                }
            }
            PlotKind::Surface => {}
        }
        out.lines.push((clipped(&pts, w, h), f.color, f.width.max(0.2), f.dashed));
    }
    out
}

/// A surface z = f(x, y): shaded quads, back to front, in a light box with its axes.
fn surface(p: &Plot, w: f64, h: f64, out: &mut PlotPrims) {
    let Some(f) = p.functions.iter().find(|f| f.visible) else { return };
    let Ok(ex) = parse(&f.expr) else { return };
    let n = 36usize;
    let (x0, x1, y0, y1) = (p.x[0], p.x[1].max(p.x[0] + 1e-9), p.y[0], p.y[1].max(p.y[0] + 1e-9));
    let mut zs = vec![vec![f64::NAN; n + 1]; n + 1];
    let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
    for (i, row) in zs.iter_mut().enumerate() {
        for (j, z) in row.iter_mut().enumerate() {
            let (x, y) = (x0 + (x1 - x0) * i as f64 / n as f64, y0 + (y1 - y0) * j as f64 / n as f64);
            let v = eval(&ex, x, y, 0.0);
            if v.is_finite() {
                *z = v;
                zmin = zmin.min(v);
                zmax = zmax.max(v);
            }
        }
    }
    if p.z[1] > p.z[0] {
        zmin = p.z[0];
        zmax = p.z[1];
    }
    if !(zmin.is_finite() && zmax.is_finite()) {
        return;
    }
    if zmax - zmin < 1e-9 {
        zmax = zmin + 1.0;
    }
    // Into a unit cube, then turned and seen from the front.
    let (yaw, pitch) = (p.yaw.to_radians(), p.pitch.to_radians());
    let proj = |u: f64, v: f64, z: f64| -> (f64, f64, f64) {
        let (a, b, c) = (u - 0.5, v - 0.5, (z - zmin) / (zmax - zmin) - 0.5);
        let (x1, y1) = (a * yaw.cos() - b * yaw.sin(), a * yaw.sin() + b * yaw.cos());
        let (y2, z2) = (y1 * pitch.cos() - c * pitch.sin(), y1 * pitch.sin() + c * pitch.cos());
        (x1, z2, y2)
    };
    let scale = w.min(h) * 0.62;
    let place = |q: (f64, f64, f64)| Point::new(w / 2.0 + q.0 * scale, h / 2.0 - q.1 * scale);
    // The box's back edges and axes first.
    let mut frame = BezPath::new();
    for (a, b) in [((0.0, 0.0, 0), (1.0, 0.0, 0)), ((0.0, 0.0, 0), (0.0, 1.0, 0)), ((0.0, 0.0, 0), (0.0, 0.0, 1))] {
        let za = if a.2 == 0 { zmin } else { zmax };
        let zb = if b.2 == 0 { zmin } else { zmax };
        frame.move_to(place(proj(a.0, a.1, za)));
        frame.line_to(place(proj(b.0, b.1, zb)));
    }
    out.lines.push((frame, p.ink, 0.9, false));
    let mut quads: Vec<(f64, BezPath, [u8; 4])> = vec![];
    let ramp = |t: f64| -> [u8; 4] {
        let stops = [(0.0, [0x2F, 0x6F, 0xE4]), (0.5, [0x2A, 0x9D, 0x8F]), (1.0, [0xF3, 0xD0, 0x12])];
        let t = t.clamp(0.0, 1.0);
        let (a, b) = if t < 0.5 { (stops[0], stops[1]) } else { (stops[1], stops[2]) };
        let k = (t - a.0) / (b.0 - a.0);
        [0, 1, 2].map(|i| (a.1[i] as f64 + (b.1[i] as f64 - a.1[i] as f64) * k).round() as u8).into_iter().chain(std::iter::once(255)).collect::<Vec<u8>>().try_into().unwrap_or([0, 0, 0, 255])
    };
    for i in 0..n {
        for j in 0..n {
            let c = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            if c.iter().any(|(a, b)| !zs[*a][*b].is_finite()) {
                continue;
            }
            let q: Vec<(f64, f64, f64)> = c.iter().map(|(a, b)| proj(*a as f64 / n as f64, *b as f64 / n as f64, zs[*a][*b].clamp(zmin, zmax))).collect();
            let depth = q.iter().map(|v| v.2).sum::<f64>() / 4.0;
            let mut b = BezPath::new();
            b.move_to(place(q[0]));
            for v in &q[1..] {
                b.line_to(place(*v));
            }
            b.close_path();
            // Shade by the slope towards the light.
            let zc = c.iter().map(|(a, b)| zs[*a][*b]).sum::<f64>() / 4.0;
            let (dzx, dzy) = (zs[i + 1][j] - zs[i][j], zs[i][j + 1] - zs[i][j]);
            let light = (0.75 - (dzx - dzy) / (zmax - zmin) * 3.0).clamp(0.45, 1.0);
            let base = ramp((zc - zmin) / (zmax - zmin));
            let col = [(base[0] as f64 * light) as u8, (base[1] as f64 * light) as u8, (base[2] as f64 * light) as u8, 255];
            quads.push((depth, b, col));
        }
    }
    quads.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, b, c) in quads {
        out.fills.push((b.clone(), c));
        out.lines.push((b, rgba([0x1D, 0x35, 0x57, 255], 0.35), 0.3, false));
    }
}

/// Zooms the view by `factor` (above 1: closer) about a point of the box.
pub fn zoom(p: &mut Plot, factor: f64, about: Point) {
    let f = factor.clamp(0.05, 20.0);
    if p.kind == PlotKind::Surface {
        for r in [&mut p.x, &mut p.y] {
            let c = (r[0] + r[1]) / 2.0;
            let half = (r[1] - r[0]) / 2.0 / f;
            *r = [c - half, c + half];
        }
        return;
    }
    let (w, h) = (p.w.max(1.0), p.h.max(1.0));
    let ax = p.x[0] + (p.x[1] - p.x[0]) * (about.x / w);
    let ay = p.y[1] - (p.y[1] - p.y[0]) * (about.y / h);
    p.x = [ax + (p.x[0] - ax) / f, ax + (p.x[1] - ax) / f];
    p.y = [ay + (p.y[0] - ay) / f, ay + (p.y[1] - ay) / f];
}

/// Moves the view by a drag in the box (a surface turns instead).
pub fn pan(p: &mut Plot, d: Vec2) {
    if p.kind == PlotKind::Surface {
        p.yaw = (p.yaw - d.x * 0.6) % 360.0;
        p.pitch = (p.pitch + d.y * 0.4).clamp(-89.0, 89.0);
        return;
    }
    let (w, h) = (p.w.max(1.0), p.h.max(1.0));
    let dx = -d.x / w * (p.x[1] - p.x[0]);
    let dy = d.y / h * (p.y[1] - p.y[0]);
    p.x = [p.x[0] + dx, p.x[1] + dx];
    p.y = [p.y[0] + dy, p.y[1] + dy];
}

#[cfg(test)]
mod tests {
    use super::*;

    fn val(s: &str, x: f64) -> f64 {
        eval(&parse(s).unwrap(), x, 0.0, x)
    }

    #[test]
    fn expressions() {
        assert!((val("2x+1", 3.0) - 7.0).abs() < 1e-12);
        assert!((val("y = x^2", 3.0) - 9.0).abs() < 1e-12);
        assert!((val("x²+1", 2.0) - 5.0).abs() < 1e-12);
        assert!((val("sin x", 1.0) - 1f64.sin()).abs() < 1e-12);
        assert!((val("3sin(x)", 1.0) - 3.0 * 1f64.sin()).abs() < 1e-12);
        assert!((val("\\frac{1}{x}", 4.0) - 0.25).abs() < 1e-12);
        assert!((val("\\sqrt{x}", 9.0) - 3.0).abs() < 1e-12);
        assert!((val("(x+1)(x-1)", 3.0) - 8.0).abs() < 1e-12);
        assert!((val("0,5x", 4.0) - 2.0).abs() < 1e-12);
        assert!((val("|x|", -2.0) - 2.0).abs() < 1e-12);
        assert!((val("2π", 0.0) - std::f64::consts::TAU).abs() < 1e-12);
        assert!((val("x^(1/3)", -8.0) + 2.0).abs() < 1e-9);
        assert!(parse("2+").is_err() && parse("(x").is_err() && parse("q").is_err());
    }

    #[test]
    fn drawing() {
        let mut p = Plot { functions: vec![PlotFn { expr: "tan(x)".into(), ..Default::default() }], ..Default::default() };
        let b = build(&p);
        assert!(!b.lines.is_empty() && !b.texts.is_empty());
        // tan x: no stretch of its line runs across most of the box (no spikes at its asymptotes).
        let curve = &b.lines.last().unwrap().0;
        let mut last: Option<Point> = None;
        for el in curve.elements() {
            match el {
                kurbo::PathEl::MoveTo(q) => last = Some(*q),
                kurbo::PathEl::LineTo(q) => {
                    if let Some(l) = last {
                        assert!((q.y - l.y).abs() < p.h * 0.9, "spike");
                    }
                    last = Some(*q);
                }
                _ => {}
            }
        }
        for kind in [PlotKind::Polar, PlotKind::Parametric, PlotKind::Surface] {
            p.kind = kind;
            p.functions[0].expr = match kind {
                PlotKind::Parametric => "cos(t); sin(t)".into(),
                PlotKind::Surface => "sin(x) cos(y)".into(),
                _ => "1 + cos(t)".into(),
            };
            let b = build(&p);
            assert!(b.lines.len() + b.fills.len() > 2, "{kind:?}");
        }
        assert_eq!(number(-2.5, 0.5), "−2,5");
        assert_eq!(nice_step(12.0, 6.0), 2.0);
        let mut q = Plot::default();
        zoom(&mut q, 2.0, Point::new(160.0, 120.0));
        assert!((q.x[1] - 3.0).abs() < 1e-9);
    }
}
