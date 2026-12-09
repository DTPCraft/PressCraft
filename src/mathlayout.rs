//! Math formulas: a LaTeX-like source is parsed into a list of atoms and laid out the way TeX
//! does it (the rules of Appendix G of *The TeXbook*), into glyphs, rules and filled paths the
//! app draws as vectors.
//!
//! Only glyph advances and ink extents come from the font. Everything else (the math axis,
//! fraction and script shifts, spacing between atoms, radical signs, stretched delimiters and
//! accents) is computed here, so a formula looks the same whichever font draws its letters.

use kurbo::{Affine, BezPath, Point, Rect, Vec2};

/// Glyph metrics the layout needs, in em units of the font (1 em = the font size).
pub trait MathFont {
    /// Advance width of `ch` in the given style.
    fn advance(&self, ch: char, style: GlyphStyle) -> f64;
    /// Ink extent of `ch` above and below the baseline (positive numbers), for tight boxes.
    fn extent(&self, ch: char, style: GlyphStyle) -> (f64, f64);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GlyphStyle {
    #[default]
    Italic,
    Upright,
    Bold,
    BoldItalic,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MathItem {
    /// A character with its baseline's left end at (x, y) (y grows downward), `size` in points.
    Glyph { ch: char, x: f64, y: f64, size: f64, style: GlyphStyle },
    /// A filled rectangle (fraction bars, radical vinculum, overlines).
    Rule { rect: Rect },
    /// A shape drawn filled (radical signs, stretched delimiters, big operators if no glyph
    /// fits, accents like \vec arrows), in the same coordinates.
    Fill { path: BezPath },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct MathBox {
    pub items: Vec<MathItem>,
    /// Width, and height above / depth below the baseline at y = 0 (points).
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
}

/// Lays out `src` at `size` points; the formula's baseline is y = 0, x from 0.
pub fn layout(src: &str, size: f64, font: &dyn MathFont) -> Result<MathBox, String> {
    let list = Parser::new(src).parse()?;
    let size = if size.is_finite() && size > 0.0 { size } else { 12.0 };
    let lay = Layout { font, size, p: Params::from_font(font) };
    let bx = lay.hlist(&list, Style::DISPLAY, None);
    Ok(MathBox { items: bx.items, width: bx.w, ascent: bx.h, descent: bx.d })
}

/// Ready-made snippets for the editor's buttons: (label shown, text inserted, where the caret
/// goes as a char offset from the snippet's start).
pub fn templates() -> Vec<(&'static str, &'static str, usize)> {
    vec![
        ("Fracción", "\\frac{}{}", 6),
        ("Superíndice", "^{}", 2),
        ("Subíndice", "_{}", 2),
        ("Raíz cuadrada", "\\sqrt{}", 6),
        ("Raíz n-ésima", "\\sqrt[]{}", 6),
        ("Paréntesis ajustables", "\\left(  \\right)", 7),
        ("Corchetes ajustables", "\\left[  \\right]", 7),
        ("Llaves ajustables", "\\left\\{  \\right\\}", 8),
        ("Valor absoluto", "\\left|  \\right|", 7),
        ("Sumatoria", "\\sum_{i=1}^{n} ", 15),
        ("Productoria", "\\prod_{i=1}^{n} ", 16),
        ("Integral", "\\int  \\, dx", 5),
        ("Integral definida", "\\int_{a}^{b}  \\, dx", 13),
        ("Integral doble", "\\iint_{D}  \\, dA", 10),
        ("Integral de línea", "\\oint_{C}  \\, ds", 10),
        ("Límite", "\\lim_{x \\to } ", 12),
        ("Derivada", "\\frac{d}{dx} ", 13),
        ("Derivada parcial", "\\frac{\\partial }{\\partial x}", 15),
        ("Binomio", "\\binom{}{}", 7),
        ("Matriz", "\\begin{pmatrix}  &  \\\\  &  \\end{pmatrix}", 16),
        ("Matriz con corchetes", "\\begin{bmatrix}  &  \\\\  &  \\end{bmatrix}", 16),
        ("Determinante", "\\begin{vmatrix}  &  \\\\  &  \\end{vmatrix}", 16),
        ("Casos", "\\begin{cases}  & \\text{si } \\\\  & \\text{si } \\end{cases}", 14),
        ("Ecuaciones alineadas", "\\begin{aligned}  &=  \\\\  &=  \\end{aligned}", 16),
        ("Vector", "\\vec{}", 5),
        ("Sombrero", "\\hat{}", 5),
        ("Barra superior", "\\overline{}", 10),
        ("Llave inferior", "\\underbrace{}_{}", 12),
        ("Texto", "\\text{}", 6),
        ("Logaritmo", "\\log_{}", 6),
        ("Exponencial", "e^{}", 3),
        ("Seno", "\\sin ", 5),
        ("Coseno", "\\cos ", 5),
        ("Fórmula cuadrática", "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", 38),
        ("Teorema de Pitágoras", "a^2 + b^2 = c^2", 15),
        ("Identidad de Euler", "e^{i\\pi} + 1 = 0", 16),
    ]
}

// ---------------------------------------------------------------------------------------------
// Font parameters
// ---------------------------------------------------------------------------------------------

// TeX's math parameters for Computer Modern, in em. Vertical shifts are rescaled by the
// font's own x-height and axis, so a sans font with tall lowercase still lines up.
const CM_X_HEIGHT: f64 = 0.431;
const CM_AXIS: f64 = 0.25;
const NUM1: f64 = 0.677;
const NUM2: f64 = 0.394;
const NUM3: f64 = 0.444;
const DENOM1: f64 = 0.686;
const DENOM2: f64 = 0.345;
const SUP1: f64 = 0.413;
const SUP2: f64 = 0.363;
const SUP3: f64 = 0.289;
const SUB1: f64 = 0.150;
const SUB2: f64 = 0.247;
const SUP_DROP: f64 = 0.386;
const SUB_DROP: f64 = 0.05;
const DELIM1: f64 = 2.39;
const DELIM2: f64 = 1.01;
const BIG_OP_SPACING1: f64 = 0.111;
const BIG_OP_SPACING2: f64 = 0.167;
const BIG_OP_SPACING3: f64 = 0.2;
const BIG_OP_SPACING4: f64 = 0.6;
const BIG_OP_SPACING5: f64 = 0.1;
/// Width of an empty delimiter (`\left.`), also the padding TeX puts around fractions.
const NULL_DELIM: f64 = 0.12;
/// Space after a superscript or subscript.
const SCRIPT_SPACE: f64 = 0.05;
/// A stretched delimiter covers at least 90.1% of the content, or all but 0.5 em of it.
const DELIM_FACTOR: f64 = 0.901;
const DELIM_SHORTFALL: f64 = 0.5;
/// Smallest stretched delimiter or radical: the height of an ordinary parenthesis.
const MIN_DELIM: f64 = 1.0;
/// Rows of matrices get at least the height and depth of a 1.2 em line.
const STRUT_HEIGHT: f64 = 0.84;
const STRUT_DEPTH: f64 = 0.36;

/// Font-wide measures in em, adapted to the font where it tells us enough.
#[derive(Clone, Copy, Debug)]
struct Params {
    /// Height of the math axis: the centre of fraction bars, of `+`, `−` and `=`.
    axis: f64,
    x_height: f64,
    /// Thickness of fraction bars, vincula and overlines.
    rule: f64,
    /// TeX's script and fraction shifts are scaled by the font's x-height relative to CM's.
    k: f64,
    /// Width of a word space, for `\text`.
    space: f64,
}

impl Params {
    fn from_font(font: &dyn MathFont) -> Params {
        // The axis is where the font draws `+`: fraction bars must line up with it.
        let (pa, pb) = font.extent('+', GlyphStyle::Upright);
        let axis = if pa.is_finite() && pb.is_finite() && pa > 0.1 && pa < 1.2 {
            ((pa - pb) / 2.0).clamp(0.18, 0.40)
        } else {
            CM_AXIS
        };
        let (xa, _) = font.extent('x', GlyphStyle::Italic);
        let x_height = if xa.is_finite() && xa > 0.25 && xa < 0.85 {
            xa.clamp(0.35, 0.65)
        } else {
            CM_X_HEIGHT
        };
        let sp = font.advance(' ', GlyphStyle::Upright);
        let space = if sp.is_finite() && sp > 0.05 && sp < 1.0 { sp } else { 0.25 };
        Params {
            axis,
            x_height,
            rule: 0.05,
            k: (x_height / CM_X_HEIGHT).clamp(0.85, 1.3),
            space,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Styles and atom classes
// ---------------------------------------------------------------------------------------------

/// TeX's eight styles: display, text, script and scriptscript, each normal or cramped
/// (cramped styles raise superscripts less, used under bars and in denominators).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Style {
    /// 0 display, 1 text, 2 script, 3 scriptscript.
    level: u8,
    cramped: bool,
}

impl Style {
    const DISPLAY: Style = Style { level: 0, cramped: false };
    const TEXT: Style = Style { level: 1, cramped: false };
    const SCRIPT: Style = Style { level: 2, cramped: false };
    const SCRIPTSCRIPT: Style = Style { level: 3, cramped: false };

    fn scale(self) -> f64 {
        match self.level {
            0 | 1 => 1.0,
            2 => 0.7,
            _ => 0.5,
        }
    }
    fn is_display(self) -> bool {
        self.level == 0
    }
    fn is_script(self) -> bool {
        self.level >= 2
    }
    fn sup(self) -> Style {
        Style { level: if self.level < 2 { 2 } else { 3 }, cramped: self.cramped }
    }
    fn sub(self) -> Style {
        Style { cramped: true, ..self.sup() }
    }
    fn num(self) -> Style {
        Style { level: (self.level + 1).clamp(1, 3), cramped: self.cramped }
    }
    fn den(self) -> Style {
        Style { cramped: true, ..self.num() }
    }
    fn cramp(self) -> Style {
        Style { cramped: true, ..self }
    }
}

/// What an atom is for spacing: ordinary, large operator, binary operator, relation, opening,
/// closing, punctuation or inner (a fenced or fraction-like subformula).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

impl Class {
    fn index(self) -> usize {
        self as usize
    }
}

/// Space between two adjacent atoms in mu (1/18 em): TeX's table, where the entries marked
/// `S` vanish in script styles.
fn atom_space(left: Class, right: Class, style: Style) -> f64 {
    // 0 none, 1 thin, T thin (not in scripts), M medium (not in scripts), K thick (not in scripts)
    const N: u8 = 0;
    const A: u8 = 1;
    const T: u8 = 2;
    const M: u8 = 3;
    const K: u8 = 4;
    const TABLE: [[u8; 8]; 8] = [
        // Ord Op Bin Rel Open Close Punct Inner
        [N, A, M, K, N, N, N, T], // Ord
        [A, A, N, K, N, N, N, T], // Op
        [M, M, N, N, M, N, N, M], // Bin
        [K, K, N, N, K, N, N, K], // Rel
        [N, N, N, N, N, N, N, N], // Open
        [N, A, M, K, N, N, N, T], // Close
        [T, T, N, T, T, T, T, T], // Punct
        [T, A, M, K, T, N, T, T], // Inner
    ];
    match TABLE[left.index()][right.index()] {
        A => 3.0,
        T if !style.is_script() => 3.0,
        M if !style.is_script() => 4.0,
        K if !style.is_script() => 5.0,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------------------------
// Parsed formula
// ---------------------------------------------------------------------------------------------

type List = Vec<Node>;

#[derive(Clone, Debug)]
enum Node {
    Atom(Box<Atom>),
    /// Explicit space in mu (1/18 em of the current style); negative values back up.
    Kern(f64),
    /// `\displaystyle` and friends: the rest of the list is set in this style.
    Style(Style),
    /// A `\middle` delimiter between `\left` and `\right`.
    Middle(Delim),
}

/// Where an operator's scripts go: above and below only in display style (`\sum`), always
/// (`\limits`, `\underbrace`) or at the side (`\int`, `\sin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limits {
    Display,
    Always,
    Never,
}

#[derive(Clone, Debug)]
struct Atom {
    class: Class,
    nucleus: Nucleus,
    sup: Option<List>,
    sub: Option<List>,
    primes: u8,
    limits: Limits,
}

impl Atom {
    fn new(class: Class, nucleus: Nucleus) -> Atom {
        Atom { class, nucleus, sup: None, sub: None, primes: 0, limits: Limits::Display }
    }
    fn node(self) -> Node {
        Node::Atom(Box::new(self))
    }
}

#[derive(Clone, Debug)]
enum Nucleus {
    Empty,
    Char(char, GlyphStyle),
    BigOp { ch: char, integral: bool },
    /// Glyphs side by side (function names, `\text`); spaces are word spaces.
    Word(String, GlyphStyle),
    Group(List),
    Frac { num: List, den: List, rule: bool, style: Option<Style>, delims: Option<(Delim, Delim)> },
    Radical { index: Option<List>, body: List },
    Fenced { left: Delim, right: Delim, body: List },
    Accent(Accent, List),
    Matrix(Box<Matrix>),
    /// `\big(` and friends: a delimiter of a fixed height in em.
    Sized(Delim, f64),
    /// `\overbrace` / `\underbrace`.
    HBrace { body: List, over: bool },
    /// `\phantom`: takes the room of its content without drawing it.
    Phantom { body: List, width: bool, height: bool },
    Boxed(List),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delim {
    Null,
    LParen,
    RParen,
    LBrack,
    RBrack,
    LBrace,
    RBrace,
    LAngle,
    RAngle,
    LFloor,
    RFloor,
    LCeil,
    RCeil,
    Vert,
    DoubleVert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accent {
    Hat,
    WideHat,
    Check,
    Tilde,
    WideTilde,
    Bar,
    Overline,
    Underline,
    Vec,
    Dot,
    Ddot,
    Breve,
    Acute,
    Grave,
    RightArrow,
    LeftArrow,
    LeftRightArrow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
struct Matrix {
    rows: Vec<Vec<List>>,
    /// Column alignments, repeated cyclically for longer rows.
    align: Vec<Align>,
    /// Space after each column in em, repeated cyclically.
    gaps: Vec<f64>,
    /// Row height multiplier (`cases` spreads its rows a little).
    stretch: f64,
    /// Extra space between rows, in em.
    row_gap: f64,
    /// Cells in display style (`aligned`, `gathered`) instead of text style.
    display: bool,
    delims: (Delim, Delim),
}

// ---------------------------------------------------------------------------------------------
// Symbol tables
// ---------------------------------------------------------------------------------------------

/// What a command or a typed character stands for.
#[derive(Clone, Copy, Debug)]
struct Sym {
    ch: char,
    class: Class,
    style: GlyphStyle,
}

fn upright(ch: char, class: Class) -> Sym {
    Sym { ch, class, style: GlyphStyle::Upright }
}

/// Greek letters: lowercase italic, uppercase upright, as TeX sets them.
fn greek(name: &str) -> Option<char> {
    Some(match name {
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" => 'ϵ',
        "varepsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "vartheta" => 'ϑ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "varkappa" => 'ϰ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "omicron" => 'ο',
        "pi" => 'π',
        "varpi" => 'ϖ',
        "rho" => 'ρ',
        "varrho" => 'ϱ',
        "sigma" => 'σ',
        "varsigma" => 'ς',
        "tau" => 'τ',
        "upsilon" => 'υ',
        "phi" => 'ϕ',
        "varphi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Theta" => 'Θ',
        "Lambda" => 'Λ',
        "Xi" => 'Ξ',
        "Pi" => 'Π',
        "Sigma" => 'Σ',
        "Upsilon" => 'Υ',
        "Phi" => 'Φ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
        _ => return None,
    })
}

/// Symbols named by a command (`\pm`, `\leq`, `\infty`…).
fn command_symbol(name: &str) -> Option<Sym> {
    use Class::*;
    if let Some(ch) = greek(name) {
        let style = if ch.is_uppercase() { GlyphStyle::Upright } else { GlyphStyle::Italic };
        return Some(Sym { ch, class: Ord, style });
    }
    let (ch, class) = match name {
        // Binary operators
        "pm" => ('±', Bin),
        "mp" => ('∓', Bin),
        "times" => ('×', Bin),
        "div" => ('÷', Bin),
        "cdot" => ('⋅', Bin),
        "ast" => ('∗', Bin),
        "star" => ('⋆', Bin),
        "circ" => ('∘', Bin),
        "bullet" => ('∙', Bin),
        "diamond" => ('⋄', Bin),
        "setminus" => ('∖', Bin),
        "cup" => ('∪', Bin),
        "cap" => ('∩', Bin),
        "sqcup" => ('⊔', Bin),
        "sqcap" => ('⊓', Bin),
        "uplus" => ('⊎', Bin),
        "land" | "wedge" => ('∧', Bin),
        "lor" | "vee" => ('∨', Bin),
        "oplus" => ('⊕', Bin),
        "ominus" => ('⊖', Bin),
        "otimes" => ('⊗', Bin),
        "oslash" => ('⊘', Bin),
        "odot" => ('⊙', Bin),
        "dagger" => ('†', Bin),
        "ddagger" => ('‡', Bin),
        "amalg" => ('⨿', Bin),
        // Relations
        "leq" | "le" => ('≤', Rel),
        "geq" | "ge" => ('≥', Rel),
        "leqslant" => ('⩽', Rel),
        "geqslant" => ('⩾', Rel),
        "neq" | "ne" => ('≠', Rel),
        "approx" => ('≈', Rel),
        "equiv" => ('≡', Rel),
        "sim" => ('∼', Rel),
        "simeq" => ('≃', Rel),
        "cong" => ('≅', Rel),
        "propto" => ('∝', Rel),
        "doteq" => ('≐', Rel),
        "asymp" => ('≍', Rel),
        "ll" => ('≪', Rel),
        "gg" => ('≫', Rel),
        "prec" => ('≺', Rel),
        "succ" => ('≻', Rel),
        "preceq" => ('⪯', Rel),
        "succeq" => ('⪰', Rel),
        "in" => ('∈', Rel),
        "notin" => ('∉', Rel),
        "ni" | "owns" => ('∋', Rel),
        "subset" => ('⊂', Rel),
        "subseteq" => ('⊆', Rel),
        "supset" => ('⊃', Rel),
        "supseteq" => ('⊇', Rel),
        "sqsubseteq" => ('⊑', Rel),
        "sqsupseteq" => ('⊒', Rel),
        "mid" => ('∣', Rel),
        "nmid" => ('∤', Rel),
        "parallel" => ('∥', Rel),
        "nparallel" => ('∦', Rel),
        "perp" => ('⊥', Rel),
        "models" => ('⊨', Rel),
        "vdash" => ('⊢', Rel),
        "dashv" => ('⊣', Rel),
        "bowtie" => ('⋈', Rel),
        "therefore" => ('∴', Rel),
        "because" => ('∵', Rel),
        "to" | "rightarrow" => ('→', Rel),
        "gets" | "leftarrow" => ('←', Rel),
        "leftrightarrow" => ('↔', Rel),
        "Rightarrow" => ('⇒', Rel),
        "Leftarrow" => ('⇐', Rel),
        "Leftrightarrow" => ('⇔', Rel),
        "longrightarrow" => ('⟶', Rel),
        "longleftarrow" => ('⟵', Rel),
        "longleftrightarrow" => ('⟷', Rel),
        "Longrightarrow" | "implies" => ('⟹', Rel),
        "Longleftarrow" | "impliedby" => ('⟸', Rel),
        "Longleftrightarrow" | "iff" => ('⟺', Rel),
        "mapsto" => ('↦', Rel),
        "longmapsto" => ('⟼', Rel),
        "uparrow" => ('↑', Rel),
        "downarrow" => ('↓', Rel),
        "updownarrow" => ('↕', Rel),
        "Uparrow" => ('⇑', Rel),
        "Downarrow" => ('⇓', Rel),
        "nearrow" => ('↗', Rel),
        "searrow" => ('↘', Rel),
        "nwarrow" => ('↖', Rel),
        "swarrow" => ('↙', Rel),
        "hookrightarrow" => ('↪', Rel),
        "hookleftarrow" => ('↩', Rel),
        "rightleftharpoons" => ('⇌', Rel),
        "leadsto" => ('⇝', Rel),
        // Ordinary symbols
        "infty" => ('∞', Ord),
        "partial" => ('∂', Ord),
        "nabla" => ('∇', Ord),
        "emptyset" | "varnothing" => ('∅', Ord),
        "forall" => ('∀', Ord),
        "exists" => ('∃', Ord),
        "nexists" => ('∄', Ord),
        "neg" | "lnot" => ('¬', Ord),
        "angle" => ('∠', Ord),
        "measuredangle" => ('∡', Ord),
        "triangle" => ('△', Ord),
        "square" | "Box" => ('□', Ord),
        "degree" => ('°', Ord),
        "prime" => ('′', Ord),
        "hbar" => ('ℏ', Ord),
        "ell" => ('ℓ', Ord),
        "Re" => ('ℜ', Ord),
        "Im" => ('ℑ', Ord),
        "aleph" => ('ℵ', Ord),
        "wp" => ('℘', Ord),
        "top" => ('⊤', Ord),
        "bot" => ('⊥', Ord),
        "checkmark" => ('✓', Ord),
        "backslash" => ('\\', Ord),
        "vdots" => ('⋮', Ord),
        "ddots" => ('⋱', Ord),
        "ldots" | "dots" | "dotsc" | "dotso" => ('…', Inner),
        "cdots" | "dotsb" | "dotsm" => ('⋯', Inner),
        "vert" => ('|', Ord),
        "Vert" | "|" => ('‖', Ord),
        "%" => ('%', Ord),
        "$" => ('$', Ord),
        "#" => ('#', Ord),
        "&" => ('&', Ord),
        "_" => ('_', Ord),
        // Delimiters used on their own
        "{" | "lbrace" => ('{', Open),
        "}" | "rbrace" => ('}', Close),
        "langle" => ('⟨', Open),
        "rangle" => ('⟩', Close),
        "lfloor" => ('⌊', Open),
        "rfloor" => ('⌋', Close),
        "lceil" => ('⌈', Open),
        "rceil" => ('⌉', Close),
        "lvert" => ('|', Open),
        "rvert" => ('|', Close),
        "lVert" => ('‖', Open),
        "rVert" => ('‖', Close),
        "lbrack" => ('[', Open),
        "rbrack" => (']', Close),
        "colon" => (':', Punct),
        _ => return None,
    };
    let style = match name {
        "imath" | "jmath" => GlyphStyle::Italic,
        _ => GlyphStyle::Upright,
    };
    Some(Sym { ch, class, style })
}

/// Function names set upright (`\sin`, `\lim`…), with where their scripts go.
fn function_name(name: &str) -> Option<(&'static str, Limits)> {
    const SIDE: &[&str] = &[
        "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh",
        "tanh", "coth", "log", "ln", "lg", "exp", "deg", "dim", "ker", "arg", "hom",
    ];
    const BELOW: &[&str] = &["lim", "max", "min", "sup", "inf", "det", "gcd", "Pr"];
    if let Some(n) = SIDE.iter().find(|n| **n == name) {
        return Some((n, Limits::Never));
    }
    if let Some(n) = BELOW.iter().find(|n| **n == name) {
        return Some((n, Limits::Display));
    }
    match name {
        "liminf" => Some(("lim inf", Limits::Display)),
        "limsup" => Some(("lim sup", Limits::Display)),
        "argmax" => Some(("arg max", Limits::Display)),
        "argmin" => Some(("arg min", Limits::Display)),
        _ => None,
    }
}

/// Large operators: the glyph and whether it is an integral (scripts at the side).
fn big_operator(name: &str) -> Option<(char, bool)> {
    Some(match name {
        "sum" => ('∑', false),
        "prod" => ('∏', false),
        "coprod" => ('∐', false),
        "bigcup" => ('⋃', false),
        "bigcap" => ('⋂', false),
        "bigvee" => ('⋁', false),
        "bigwedge" => ('⋀', false),
        "bigoplus" => ('⨁', false),
        "bigotimes" => ('⨂', false),
        "bigodot" => ('⨀', false),
        "bigsqcup" => ('⨆', false),
        "biguplus" => ('⨄', false),
        "int" => ('∫', true),
        "iint" => ('∬', true),
        "iiint" => ('∭', true),
        "oint" => ('∮', true),
        "oiint" => ('∯', true),
        _ => return None,
    })
}

fn big_operator_char(c: char) -> Option<bool> {
    match c {
        '∑' | '∏' | '∐' | '⋃' | '⋂' | '⋁' | '⋀' | '⨁' | '⨂' | '⨀' | '⨆' | '⨄' => Some(false),
        '∫' | '∬' | '∭' | '∮' | '∯' => Some(true),
        _ => None,
    }
}

/// Delimiters `\left`, `\right`, `\middle` and `\big` accept, typed as a character.
fn delimiter_char(c: char) -> Option<Delim> {
    Some(match c {
        '(' => Delim::LParen,
        ')' => Delim::RParen,
        '[' => Delim::LBrack,
        ']' => Delim::RBrack,
        '|' | '∣' => Delim::Vert,
        '‖' => Delim::DoubleVert,
        '<' | '⟨' => Delim::LAngle,
        '>' | '⟩' => Delim::RAngle,
        '.' => Delim::Null,
        '{' => Delim::LBrace,
        '}' => Delim::RBrace,
        '⌊' => Delim::LFloor,
        '⌋' => Delim::RFloor,
        '⌈' => Delim::LCeil,
        '⌉' => Delim::RCeil,
        _ => return None,
    })
}

/// … and the ones named by a command.
fn delimiter_command(name: &str) -> Option<Delim> {
    Some(match name {
        "{" | "lbrace" => Delim::LBrace,
        "}" | "rbrace" => Delim::RBrace,
        "langle" => Delim::LAngle,
        "rangle" => Delim::RAngle,
        "lfloor" => Delim::LFloor,
        "rfloor" => Delim::RFloor,
        "lceil" => Delim::LCeil,
        "rceil" => Delim::RCeil,
        "vert" | "lvert" | "rvert" | "mid" => Delim::Vert,
        "|" | "Vert" | "lVert" | "rVert" => Delim::DoubleVert,
        "lbrack" => Delim::LBrack,
        "rbrack" => Delim::RBrack,
        _ => return None,
    })
}

fn accent_command(name: &str) -> Option<Accent> {
    Some(match name {
        "hat" => Accent::Hat,
        "widehat" => Accent::WideHat,
        "check" => Accent::Check,
        "tilde" => Accent::Tilde,
        "widetilde" => Accent::WideTilde,
        "bar" => Accent::Bar,
        "overline" => Accent::Overline,
        "underline" => Accent::Underline,
        "vec" => Accent::Vec,
        "dot" => Accent::Dot,
        "ddot" => Accent::Ddot,
        "breve" => Accent::Breve,
        "acute" => Accent::Acute,
        "grave" => Accent::Grave,
        "overrightarrow" => Accent::RightArrow,
        "overleftarrow" => Accent::LeftArrow,
        "overleftrightarrow" => Accent::LeftRightArrow,
        _ => return None,
    })
}

/// A character typed in the formula: letters italic, digits and signs upright, with TeX's
/// classes (`+` binary, `=` relation, `(` opening…) and proper math glyphs (− for -).
fn char_symbol(c: char) -> Sym {
    use Class::*;
    let (ch, class) = match c {
        '+' => ('+', Bin),
        '-' | '−' => ('−', Bin),
        '*' | '∗' => ('∗', Bin),
        '=' | '<' | '>' | ':' => (c, Rel),
        ',' | ';' => (c, Punct),
        '!' | '?' => (c, Close),
        '(' | '[' => (c, Open),
        ')' | ']' => (c, Close),
        '±' | '∓' | '×' | '÷' | '⋅' | '·' | '∘' | '∙' | '∪' | '∩' | '∧' | '∨' | '⊕' | '⊖'
        | '⊗' | '⊙' | '∖' | '⋆' | '†' | '‡' => (c, Bin),
        '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '≃' | '≅' | '∝' | '≪' | '≫' | '∈' | '∉' | '∋'
        | '⊂' | '⊆' | '⊃' | '⊇' | '∣' | '∥' | '⊥' | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '↦'
        | '⟶' | '⟵' | '⟹' | '⟸' | '⟺' | '≺' | '≻' | '⩽' | '⩾' | '∴' | '∵' => (c, Rel),
        '⟨' | '⌊' | '⌈' => (c, Open),
        '⟩' | '⌋' | '⌉' => (c, Close),
        '…' | '⋯' => (c, Inner),
        _ => (c, Ord),
    };
    let style = if ch.is_alphabetic() && !is_upright_letter(ch) {
        GlyphStyle::Italic
    } else {
        GlyphStyle::Upright
    };
    Sym { ch, class, style }
}

/// Capital Greek and letter-like symbols stay upright, as in TeX.
fn is_upright_letter(c: char) -> bool {
    ('\u{391}'..='\u{3A9}').contains(&c) || ('\u{2100}'..='\u{214F}').contains(&c)
}

/// `\not` followed by a relation gives its negated form.
fn negated(ch: char) -> Option<char> {
    Some(match ch {
        '=' => '≠',
        '<' => '≮',
        '>' => '≯',
        '≤' => '≰',
        '≥' => '≱',
        '∈' => '∉',
        '∋' => '∌',
        '≡' => '≢',
        '∼' => '≁',
        '≈' => '≉',
        '≃' => '≄',
        '≅' => '≇',
        '⊂' => '⊄',
        '⊃' => '⊅',
        '⊆' => '⊈',
        '⊇' => '⊉',
        '∣' => '∤',
        '∥' => '∦',
        '∃' => '∄',
        '→' => '↛',
        '←' => '↚',
        '↔' => '↮',
        '⇒' => '⇏',
        '⇐' => '⇍',
        '⇔' => '⇎',
        _ => return None,
    })
}

/// Letters of `\mathbb` (double-struck) and `\mathcal` (script) in Unicode.
fn math_alphabet(c: char, font: FontOverride) -> char {
    let off = |base: u32, from: char| char::from_u32(base + (c as u32 - from as u32)).unwrap_or(c);
    match font {
        FontOverride::Blackboard => match c {
            'C' => 'ℂ',
            'H' => 'ℍ',
            'N' => 'ℕ',
            'P' => 'ℙ',
            'Q' => 'ℚ',
            'R' => 'ℝ',
            'Z' => 'ℤ',
            'A'..='Z' => off(0x1D538, 'A'),
            'a'..='z' => off(0x1D552, 'a'),
            '0'..='9' => off(0x1D7D8, '0'),
            _ => c,
        },
        FontOverride::Calligraphic => match c {
            'B' => 'ℬ',
            'E' => 'ℰ',
            'F' => 'ℱ',
            'H' => 'ℋ',
            'I' => 'ℐ',
            'L' => 'ℒ',
            'M' => 'ℳ',
            'R' => 'ℛ',
            'A'..='Z' => off(0x1D49C, 'A'),
            _ => c,
        },
        _ => c,
    }
}

/// The font a `\mathrm`, `\mathbf`… argument is set in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FontOverride {
    None,
    Roman,
    Bold,
    Italic,
    BoldItalic,
    Blackboard,
    Calligraphic,
}

impl FontOverride {
    /// The style a symbol takes under this font.
    fn apply(self, sym: Sym) -> Sym {
        let alnum = sym.ch.is_alphanumeric();
        let style = match self {
            FontOverride::None => sym.style,
            FontOverride::Roman | FontOverride::Blackboard | FontOverride::Calligraphic => {
                if alnum {
                    GlyphStyle::Upright
                } else {
                    sym.style
                }
            }
            FontOverride::Bold => GlyphStyle::Bold,
            FontOverride::Italic => {
                if alnum {
                    GlyphStyle::Italic
                } else {
                    sym.style
                }
            }
            FontOverride::BoldItalic => {
                if sym.ch.is_alphabetic() && !is_upright_letter(sym.ch) {
                    GlyphStyle::BoldItalic
                } else {
                    GlyphStyle::Bold
                }
            }
        };
        Sym { ch: math_alphabet(sym.ch, self), style, ..sym }
    }
}

// ---------------------------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------------------------

/// What ended a list being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Term {
    Eof,
    Brace,
    Bracket,
    Right,
    Middle,
    Amp,
    Cr,
    End,
}

/// Where a list is being read: inside `[…]` a `]` ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctx {
    Normal,
    Bracket,
}

/// Deepest nesting accepted, so a pathological formula can't exhaust the stack.
const MAX_DEPTH: usize = 100;

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
    /// The font chosen by an enclosing `\mathbf`, `\mathrm`…
    font: FontOverride,
}

impl Parser {
    fn new(src: &str) -> Parser {
        Parser { chars: src.chars().collect(), pos: 0, depth: 0, font: FontOverride::None }
    }

    fn parse(mut self) -> Result<List, String> {
        let mut list = List::new();
        let term = self.list(&mut list, Ctx::Normal)?;
        self.expect(term, Term::Eof)?;
        Ok(list)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("La fórmula tiene demasiados niveles anidados.".into());
        }
        Ok(())
    }

    /// Reads a command name after `\`: a run of letters, or one other character.
    fn command_name(&mut self) -> Result<String, String> {
        self.pos += 1;
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        if self.pos == start {
            return match self.peek() {
                Some(c) => {
                    self.pos += 1;
                    Ok(c.to_string())
                }
                None => Err("Falta el nombre del comando tras «\\».".into()),
            };
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }

    /// The message for a list that ended with `got` where `want` was expected.
    fn mismatch(want: Term, got: Term) -> String {
        match (want, got) {
            (Term::Bracket, _) => "Falta cerrar el corchete «]» del índice de la raíz.",
            (_, Term::Right) => "«\\right» sin un «\\left» que lo abra.",
            (_, Term::Middle) => "«\\middle» solo puede ir entre «\\left» y «\\right».",
            (_, Term::Amp) => "«&» solo se usa dentro de una matriz o de «cases».",
            (_, Term::Cr) => "«\\\\» solo se usa dentro de una matriz o de «cases».",
            (Term::Brace, Term::Eof) => "Falta cerrar una llave «}».",
            (Term::Brace, Term::End) => "Falta cerrar una llave «}» antes de «\\end».",
            (Term::Right, Term::Eof) => "Falta «\\right» para cerrar «\\left».",
            (Term::Right, Term::Brace) => "Falta «\\right» antes de la llave «}».",
            (Term::Right, Term::End) => "Falta «\\right» antes de «\\end».",
            (_, Term::Brace) => "Sobra una llave de cierre «}».",
            (_, Term::End) => "«\\end» sin un «\\begin» que lo abra.",
            _ => "La fórmula está incompleta.",
        }
        .to_string()
    }

    fn expect(&self, got: Term, want: Term) -> Result<(), String> {
        if got == want {
            Ok(())
        } else {
            Err(Self::mismatch(want, got))
        }
    }

    /// Reads atoms into `out` until something ends the list, and says what.
    fn list(&mut self, out: &mut List, ctx: Ctx) -> Result<Term, String> {
        self.enter()?;
        let term = self.list_items(out, ctx);
        self.depth -= 1;
        term
    }

    fn list_items(&mut self, out: &mut List, ctx: Ctx) -> Result<Term, String> {
        loop {
            self.skip_ws();
            let Some(c) = self.peek() else { return Ok(Term::Eof) };
            match c {
                '}' => {
                    self.pos += 1;
                    return Ok(Term::Brace);
                }
                ']' if ctx == Ctx::Bracket => {
                    self.pos += 1;
                    return Ok(Term::Bracket);
                }
                '&' => {
                    self.pos += 1;
                    return Ok(Term::Amp);
                }
                '\\' => {
                    if let Some(term) = self.command(out)? {
                        return Ok(term);
                    }
                }
                '^' | '_' => {
                    self.pos += 1;
                    self.script(out, c == '^')?;
                }
                '\'' => {
                    self.pos += 1;
                    let atom = last_atom(out);
                    if atom.sup.is_some() {
                        return Err(DOUBLE_SUP.into());
                    }
                    atom.primes = atom.primes.saturating_add(1);
                }
                '{' => {
                    self.pos += 1;
                    let body = self.group_body()?;
                    out.push(Atom::new(Class::Ord, Nucleus::Group(body)).node());
                }
                // Dollar signs of pasted LaTeX (`$x^2$`) are ignored.
                '$' => self.pos += 1,
                '~' => {
                    self.pos += 1;
                    out.push(Node::Kern(6.0));
                }
                _ => {
                    // A comma between digits is a decimal comma (3,14), not punctuation.
                    let decimal = c == ','
                        && self.pos > 0
                        && self.chars[self.pos - 1].is_ascii_digit()
                        && matches!(self.chars.get(self.pos + 1), Some(d) if d.is_ascii_digit());
                    self.pos += 1;
                    let mut node = self.char_atom(c);
                    if let (true, Node::Atom(a)) = (decimal, &mut node) {
                        a.class = Class::Ord;
                    }
                    out.push(node);
                }
            }
        }
    }

    /// The contents of `{…}`, the opening brace already read.
    fn group_body(&mut self) -> Result<List, String> {
        let mut body = List::new();
        let term = self.list(&mut body, Ctx::Normal)?;
        self.expect(term, Term::Brace)?;
        Ok(body)
    }

    fn char_atom(&self, c: char) -> Node {
        if let Some(integral) = big_operator_char(c) {
            return big_op_atom(c, integral);
        }
        let c = if c == '\'' { '′' } else { c };
        let sym = self.font.apply(char_symbol(c));
        Atom::new(sym.class, Nucleus::Char(sym.ch, sym.style)).node()
    }

    /// One argument: a group, a command with its own arguments, or a single character.
    fn argument(&mut self, of: &str) -> Result<List, String> {
        let missing = || format!("Falta un argumento de «\\{of}».");
        self.skip_ws();
        let list = match self.peek() {
            None | Some('}' | '&' | '^' | '_') => return Err(missing()),
            Some('{') => {
                self.pos += 1;
                self.group_body()?
            }
            Some('\\') => {
                self.enter()?;
                let mut list = List::new();
                let term = self.command(&mut list)?;
                self.depth -= 1;
                if term.is_some() {
                    return Err(missing());
                }
                list
            }
            Some(c) => {
                self.pos += 1;
                vec![self.char_atom(c)]
            }
        };
        Ok(list)
    }

    fn script(&mut self, out: &mut List, sup: bool) -> Result<(), String> {
        let arg = self.argument(if sup { "^" } else { "_" }).map_err(|_| {
            if sup {
                "Falta el superíndice tras «^».".to_string()
            } else {
                "Falta el subíndice tras «_».".to_string()
            }
        })?;
        let atom = last_atom(out);
        let slot = if sup { &mut atom.sup } else { &mut atom.sub };
        if slot.is_some() {
            return Err(if sup { DOUBLE_SUP } else { DOUBLE_SUB }.into());
        }
        *slot = Some(arg);
        Ok(())
    }

    /// The argument of a font command (`\mathbf{…}`) read in that font.
    fn font_argument(&mut self, font: FontOverride, of: &str) -> Result<List, String> {
        let saved = self.font;
        self.font = font;
        let arg = self.argument(of);
        self.font = saved;
        arg
    }

    /// Reads a command at `\`; returns the list terminator it stands for, if any.
    fn command(&mut self, out: &mut List) -> Result<Option<Term>, String> {
        let name = self.command_name()?;
        let n = name.as_str();
        match n {
            "right" => return Ok(Some(Term::Right)),
            "middle" => return Ok(Some(Term::Middle)),
            "end" => return Ok(Some(Term::End)),
            "\\" | "cr" | "newline" => return Ok(Some(Term::Cr)),
            "," | "thinspace" => out.push(Node::Kern(3.0)),
            ":" | ">" | "medspace" => out.push(Node::Kern(4.0)),
            ";" | "thickspace" => out.push(Node::Kern(5.0)),
            "!" | "negthinspace" => out.push(Node::Kern(-3.0)),
            " " => out.push(Node::Kern(6.0)),
            "enspace" => out.push(Node::Kern(9.0)),
            "quad" => out.push(Node::Kern(18.0)),
            "qquad" => out.push(Node::Kern(36.0)),
            "displaystyle" => out.push(Node::Style(Style::DISPLAY)),
            "textstyle" => out.push(Node::Style(Style::TEXT)),
            "scriptstyle" => out.push(Node::Style(Style::SCRIPT)),
            "scriptscriptstyle" => out.push(Node::Style(Style::SCRIPTSCRIPT)),
            "limits" | "nolimits" | "displaylimits" => match out.last_mut() {
                Some(Node::Atom(a)) if a.class == Class::Op => {
                    a.limits = match n {
                        "limits" => Limits::Always,
                        "nolimits" => Limits::Never,
                        _ => Limits::Display,
                    }
                }
                _ => return Err(format!("«\\{n}» solo puede ir tras un operador como «\\sum».")),
            },
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => {
                let num = self.argument(n)?;
                let den = self.argument(n)?;
                let style = match n {
                    "dfrac" | "cfrac" | "dbinom" => Some(Style::DISPLAY),
                    "tfrac" | "tbinom" => Some(Style::TEXT),
                    _ => None,
                };
                let binom = n.ends_with("binom");
                let delims = binom.then_some((Delim::LParen, Delim::RParen));
                let frac = Nucleus::Frac { num, den, rule: !binom, style, delims };
                out.push(Atom::new(Class::Ord, frac).node());
            }
            "sqrt" => {
                self.skip_ws();
                let mut index = None;
                if self.peek() == Some('[') {
                    self.pos += 1;
                    let mut list = List::new();
                    let term = self.list(&mut list, Ctx::Bracket)?;
                    self.expect(term, Term::Bracket)?;
                    index = (!list.is_empty()).then_some(list);
                }
                let body = self.argument(n)?;
                out.push(Atom::new(Class::Ord, Nucleus::Radical { index, body }).node());
            }
            "left" => self.fenced(out)?,
            "begin" => self.environment(out)?,
            "text" | "textrm" | "textup" | "textnormal" | "mbox" | "textit" | "textbf" => {
                let style = match n {
                    "textit" => GlyphStyle::Italic,
                    "textbf" => GlyphStyle::Bold,
                    _ => GlyphStyle::Upright,
                };
                let text = self.text(n)?;
                out.push(Atom::new(Class::Ord, Nucleus::Word(text, style)).node());
            }
            "mathrm" | "mathbf" | "mathit" | "boldsymbol" | "bm" | "mathbb" | "mathcal"
            | "mathsf" | "mathnormal" => {
                let font = match n {
                    "mathrm" | "mathsf" => FontOverride::Roman,
                    "mathbf" => FontOverride::Bold,
                    "mathit" | "mathnormal" => FontOverride::Italic,
                    "boldsymbol" | "bm" => FontOverride::BoldItalic,
                    "mathbb" => FontOverride::Blackboard,
                    _ => FontOverride::Calligraphic,
                };
                let body = self.font_argument(font, n)?;
                out.push(Atom::new(Class::Ord, Nucleus::Group(body)).node());
            }
            "operatorname" => {
                let star = self.peek() == Some('*');
                if star {
                    self.pos += 1;
                }
                let body = self.font_argument(FontOverride::Roman, n)?;
                let mut atom = Atom::new(Class::Op, Nucleus::Group(body));
                atom.limits = if star { Limits::Display } else { Limits::Never };
                out.push(atom.node());
            }
            "mathop" | "mathbin" | "mathrel" | "mathord" | "mathopen" | "mathclose"
            | "mathpunct" | "mathinner" => {
                let class = match n {
                    "mathop" => Class::Op,
                    "mathbin" => Class::Bin,
                    "mathrel" => Class::Rel,
                    "mathopen" => Class::Open,
                    "mathclose" => Class::Close,
                    "mathpunct" => Class::Punct,
                    "mathinner" => Class::Inner,
                    _ => Class::Ord,
                };
                let body = self.argument(n)?;
                out.push(Atom::new(class, Nucleus::Group(body)).node());
            }
            "overset" | "underset" | "stackrel" => {
                let extra = self.argument(n)?;
                let base = self.argument(n)?;
                // `\overset{def}{=}` is still a relation.
                let class = match base.as_slice() {
                    _ if n == "stackrel" => Class::Rel,
                    [Node::Atom(a)] => a.class,
                    _ => Class::Ord,
                };
                let mut atom = Atom::new(class, Nucleus::Group(base));
                atom.limits = Limits::Always;
                if n == "underset" {
                    atom.sub = Some(extra);
                } else {
                    atom.sup = Some(extra);
                }
                out.push(atom.node());
            }
            "overbrace" | "underbrace" => {
                let body = self.argument(n)?;
                let mut atom =
                    Atom::new(Class::Op, Nucleus::HBrace { body, over: n == "overbrace" });
                atom.limits = Limits::Always;
                out.push(atom.node());
            }
            "phantom" | "hphantom" | "vphantom" => {
                let body = self.argument(n)?;
                let nucleus =
                    Nucleus::Phantom { body, width: n != "vphantom", height: n != "hphantom" };
                out.push(Atom::new(Class::Ord, nucleus).node());
            }
            "boxed" => {
                let body = self.argument(n)?;
                out.push(Atom::new(Class::Ord, Nucleus::Boxed(body)).node());
            }
            "not" => {
                self.skip_ws();
                let target = match self.peek() {
                    Some('\\') => {
                        let name = self.command_name()?;
                        command_symbol(&name).map(|s| s.ch)
                    }
                    Some(c) => {
                        self.pos += 1;
                        Some(char_symbol(c).ch)
                    }
                    None => None,
                };
                let Some(ch) = target.and_then(negated) else {
                    return Err("«\\not» solo se puede aplicar a una relación como = o \\in.".into());
                };
                out.push(Atom::new(Class::Rel, Nucleus::Char(ch, GlyphStyle::Upright)).node());
            }
            "bmod" => {
                let word = Nucleus::Word("mod".into(), GlyphStyle::Upright);
                out.push(Atom::new(Class::Bin, word).node());
            }
            "pmod" => {
                let arg = self.argument(n)?;
                out.push(Node::Kern(8.0));
                out.push(Atom::new(Class::Open, Nucleus::Char('(', GlyphStyle::Upright)).node());
                let word = Nucleus::Word("mod".into(), GlyphStyle::Upright);
                out.push(Atom::new(Class::Ord, word).node());
                out.push(Node::Kern(6.0));
                out.push(Atom::new(Class::Ord, Nucleus::Group(arg)).node());
                out.push(Atom::new(Class::Close, Nucleus::Char(')', GlyphStyle::Upright)).node());
            }
            _ => {
                if let Some((size, class)) = sized_delimiter(n) {
                    let delim = self.delimiter(n)?;
                    out.push(Atom::new(class, Nucleus::Sized(delim, size)).node());
                } else if let Some((ch, integral)) = big_operator(n) {
                    out.push(big_op_atom(ch, integral));
                } else if let Some((word, limits)) = function_name(n) {
                    let mut atom =
                        Atom::new(Class::Op, Nucleus::Word(word.into(), GlyphStyle::Upright));
                    atom.limits = limits;
                    out.push(atom.node());
                } else if let Some(accent) = accent_command(n) {
                    let body = self.argument(n)?;
                    out.push(Atom::new(Class::Ord, Nucleus::Accent(accent, body)).node());
                } else if let Some(sym) = command_symbol(n) {
                    let sym = self.font.apply(sym);
                    out.push(Atom::new(sym.class, Nucleus::Char(sym.ch, sym.style)).node());
                } else {
                    return Err(format!("Comando desconocido: «\\{n}»."));
                }
            }
        }
        Ok(None)
    }

    /// `\left` … `\middle` … `\right`, the `\left` already read.
    fn fenced(&mut self, out: &mut List) -> Result<(), String> {
        let left = self.delimiter("left")?;
        let mut body = List::new();
        loop {
            match self.list(&mut body, Ctx::Normal)? {
                Term::Middle => {
                    let delim = self.delimiter("middle")?;
                    body.push(Node::Middle(delim));
                }
                Term::Right => {
                    let right = self.delimiter("right")?;
                    out.push(Atom::new(Class::Inner, Nucleus::Fenced { left, right, body }).node());
                    return Ok(());
                }
                other => return Err(Self::mismatch(Term::Right, other)),
            }
        }
    }

    fn delimiter(&mut self, after: &str) -> Result<Delim, String> {
        self.skip_ws();
        match self.peek() {
            None => Err(format!("Falta el delimitador tras «\\{after}».")),
            Some('\\') => {
                let name = self.command_name()?;
                delimiter_command(&name).ok_or_else(|| {
                    format!("«\\{name}» no es un delimitador válido para «\\{after}».")
                })
            }
            Some(c) => {
                self.pos += 1;
                delimiter_char(c)
                    .ok_or_else(|| format!("«{c}» no es un delimitador válido para «\\{after}»."))
            }
        }
    }

    /// The literal text of `\text{…}`: spaces kept, a few escapes understood.
    fn text(&mut self, of: &str) -> Result<String, String> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.pos += 1,
            Some(c) if !matches!(c, '}' | '\\' | '&' | '^' | '_') => {
                self.pos += 1;
                return Ok(c.to_string());
            }
            _ => return Err(format!("Falta un argumento de «\\{of}».")),
        }
        let mut text = String::new();
        let mut depth = 0usize;
        loop {
            let Some(c) = self.peek() else {
                return Err("Falta cerrar una llave «}».".into());
            };
            match c {
                '{' => {
                    self.pos += 1;
                    depth += 1;
                }
                '}' => {
                    self.pos += 1;
                    if depth == 0 {
                        return Ok(text);
                    }
                    depth -= 1;
                }
                '\\' => {
                    let name = self.command_name()?;
                    match name.as_str() {
                        "{" | "}" | "$" | "%" | "&" | "#" | "_" => text.push_str(&name),
                        " " | "," | ";" | ":" | "\\" => text.push(' '),
                        "quad" => text.push('\u{2003}'),
                        "qquad" => text.push_str("\u{2003}\u{2003}"),
                        "textbackslash" => text.push('\\'),
                        _ => {
                            return Err(format!("«\\{name}» no se puede usar dentro de «\\{of}»."))
                        }
                    }
                }
                c if c.is_whitespace() => {
                    self.pos += 1;
                    if !text.ends_with(' ') {
                        text.push(' ');
                    }
                }
                c => {
                    self.pos += 1;
                    text.push(c);
                }
            }
        }
    }

    /// `{name}` after `\begin` or `\end`.
    fn environment_name(&mut self, after: &str) -> Result<String, String> {
        self.skip_ws();
        if self.peek() != Some('{') {
            return Err(format!("Falta el nombre del entorno tras «\\{after}»."));
        }
        self.pos += 1;
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphabetic() || c == '*') {
            self.pos += 1;
        }
        let name: String = self.chars[start..self.pos].iter().collect();
        self.skip_ws();
        if self.peek() != Some('}') || name.is_empty() {
            return Err(format!("Falta el nombre del entorno tras «\\{after}»."));
        }
        self.pos += 1;
        Ok(name)
    }

    /// `\begin{…}` … `\end{…}`: matrices, `cases`, `aligned`, `array`.
    fn environment(&mut self, out: &mut List) -> Result<(), String> {
        use Delim::*;
        let name = self.environment_name("begin")?;
        let plain = |delims| Matrix {
            rows: Vec::new(),
            align: vec![Align::Center],
            gaps: vec![1.0],
            stretch: 1.0,
            row_gap: 0.0,
            display: false,
            delims,
        };
        let mut m = match name.as_str() {
            "matrix" => plain((Null, Null)),
            "pmatrix" => plain((LParen, RParen)),
            "bmatrix" => plain((LBrack, RBrack)),
            "Bmatrix" => plain((LBrace, RBrace)),
            "vmatrix" => plain((Vert, Vert)),
            "Vmatrix" => plain((DoubleVert, DoubleVert)),
            "cases" | "rcases" => Matrix {
                align: vec![Align::Left],
                stretch: 1.2,
                ..plain(if name == "cases" { (LBrace, Null) } else { (Null, RBrace) })
            },
            "aligned" | "align" | "align*" | "split" => Matrix {
                align: vec![Align::Right, Align::Left],
                gaps: vec![0.0, 2.0],
                row_gap: 0.3,
                display: true,
                ..plain((Null, Null))
            },
            "gathered" | "gather" | "gather*" => {
                Matrix { row_gap: 0.3, display: true, ..plain((Null, Null)) }
            }
            "array" => Matrix { align: self.column_spec()?, ..plain((Null, Null)) },
            _ => return Err(format!("Entorno desconocido: «{name}».")),
        };
        let mut row = Vec::new();
        loop {
            let mut cell = List::new();
            match self.list(&mut cell, Ctx::Normal)? {
                Term::Amp => row.push(cell),
                Term::Cr => {
                    row.push(cell);
                    m.rows.push(std::mem::take(&mut row));
                    self.skip_row_spacing();
                }
                Term::End => {
                    let end = self.environment_name("end")?;
                    if end != name {
                        return Err(format!("«\\end{{{end}}}» no cierra «\\begin{{{name}}}»."));
                    }
                    row.push(cell);
                    // A trailing `\\` leaves an empty last row behind.
                    if !(row.len() == 1 && row[0].is_empty() && !m.rows.is_empty()) {
                        m.rows.push(row);
                    }
                    break;
                }
                Term::Eof => return Err(format!("Falta «\\end{{{name}}}».")),
                other => return Err(Self::mismatch(Term::End, other)),
            }
        }
        if m.align == [Align::Right, Align::Left] {
            // In `aligned`, the right-hand cells start with an empty atom so that a leading
            // `=` or `+` keeps its spacing (`a &= b`).
            for row in &mut m.rows {
                for cell in row.iter_mut().skip(1).step_by(2) {
                    cell.insert(0, Atom::new(Class::Ord, Nucleus::Empty).node());
                }
            }
        }
        let class = if m.delims == (Null, Null) { Class::Ord } else { Class::Inner };
        out.push(Atom::new(class, Nucleus::Matrix(Box::new(m))).node());
        Ok(())
    }

    /// `{lcr}` after `\begin{array}`; rules (`|`) and `@{…}` are skipped.
    fn column_spec(&mut self) -> Result<Vec<Align>, String> {
        self.skip_ws();
        if self.peek() != Some('{') {
            return Err("Falta la lista de columnas de «array», p. ej. {cc}.".into());
        }
        self.pos += 1;
        let mut align = Vec::new();
        let mut depth = 0usize;
        loop {
            let Some(c) = self.peek() else {
                return Err("Falta cerrar una llave «}».".into());
            };
            self.pos += 1;
            match c {
                '{' => depth += 1,
                '}' if depth == 0 => break,
                '}' => depth -= 1,
                'l' if depth == 0 => align.push(Align::Left),
                'c' if depth == 0 => align.push(Align::Center),
                'r' if depth == 0 => align.push(Align::Right),
                _ => {}
            }
        }
        if align.is_empty() {
            align.push(Align::Center);
        }
        Ok(align)
    }

    /// `\\[4pt]`: the extra row space is accepted and ignored.
    fn skip_row_spacing(&mut self) {
        let save = self.pos;
        self.skip_ws();
        if self.peek() == Some('[') {
            if let Some(end) = self.chars[self.pos..].iter().position(|&c| c == ']') {
                let inside: String = self.chars[self.pos + 1..self.pos + end].iter().collect();
                if inside.chars().all(|c| c.is_ascii_alphanumeric() || ".-+ ".contains(c)) {
                    self.pos += end + 1;
                    return;
                }
            }
        }
        self.pos = save;
    }
}

const DOUBLE_SUP: &str = "Doble superíndice: agrupa con llaves, p. ej. x^{a^b} o {x^a}^b.";
const DOUBLE_SUB: &str = "Doble subíndice: agrupa con llaves, p. ej. x_{a_b} o {x_a}_b.";

/// The atom scripts attach to: the last one, or a new empty one (`^2` alone, `\,^2`).
fn last_atom(out: &mut List) -> &mut Atom {
    if !matches!(out.last(), Some(Node::Atom(_))) {
        out.push(Atom::new(Class::Ord, Nucleus::Empty).node());
    }
    match out.last_mut() {
        Some(Node::Atom(atom)) => atom,
        _ => unreachable!("an atom was just pushed"),
    }
}

fn big_op_atom(ch: char, integral: bool) -> Node {
    let mut atom = Atom::new(Class::Op, Nucleus::BigOp { ch, integral });
    atom.limits = if integral { Limits::Never } else { Limits::Display };
    atom.node()
}

/// `\big(` and friends: the delimiter's height in em and its class.
fn sized_delimiter(name: &str) -> Option<(f64, Class)> {
    let (base, class) = match name.as_bytes().last() {
        Some(b'l') => (&name[..name.len() - 1], Class::Open),
        Some(b'r') => (&name[..name.len() - 1], Class::Close),
        Some(b'm') => (&name[..name.len() - 1], Class::Rel),
        _ => (name, Class::Ord),
    };
    let size = match base {
        "big" => 1.2,
        "Big" => 1.8,
        "bigg" => 2.4,
        "Bigg" => 3.0,
        _ => return None,
    };
    Some((size, class))
}

// ---------------------------------------------------------------------------------------------
// Boxes
// ---------------------------------------------------------------------------------------------

/// A laid-out piece: items relative to its baseline's left end (y down), with its width,
/// height above and depth below the baseline.
#[derive(Clone, Debug, Default)]
struct Bx {
    items: Vec<MathItem>,
    w: f64,
    h: f64,
    d: f64,
}

impl Bx {
    fn kern(w: f64) -> Bx {
        Bx { w, ..Bx::default() }
    }

    /// Adds `other` with its baseline's left end at `x`, raised by `raise`; the height and
    /// depth grow to hold it, the width is left to the caller.
    fn place(&mut self, other: Bx, x: f64, raise: f64) {
        self.h = self.h.max(other.h + raise);
        self.d = self.d.max(other.d - raise);
        let v = Vec2::new(x, -raise);
        if v == Vec2::ZERO {
            self.items.extend(other.items);
        } else {
            self.items.extend(other.items.into_iter().map(|item| shift_item(item, v)));
        }
    }

    /// Appends `other` on the right, on the same baseline.
    fn push(&mut self, other: Bx) {
        let x = self.w;
        self.w += other.w;
        self.place(other, x, 0.0);
    }

    fn fill(&mut self, path: BezPath) {
        self.items.push(MathItem::Fill { path });
    }

    fn rule(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.items.push(MathItem::Rule { rect: Rect::new(x0, y0, x1, y1) });
    }
}

fn shift_item(item: MathItem, v: Vec2) -> MathItem {
    match item {
        MathItem::Glyph { ch, x, y, size, style } => {
            MathItem::Glyph { ch, x: x + v.x, y: y + v.y, size, style }
        }
        MathItem::Rule { rect } => MathItem::Rule { rect: rect + v },
        MathItem::Fill { mut path } => {
            path.apply_affine(Affine::translate(v));
            MathItem::Fill { path }
        }
    }
}

/// What the script rules need to know about a nucleus.
#[derive(Clone, Copy, Debug, Default)]
struct Nuc {
    /// A lone character: TeX starts the script shifts at zero instead of the box's top.
    is_char: bool,
    /// Superscripts move right of an italic letter's overhang…
    sup_kern: f64,
    /// … and subscripts left under an integral's hook.
    sub_kern: f64,
}

// ---------------------------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------------------------

struct Layout<'a> {
    font: &'a dyn MathFont,
    size: f64,
    p: Params,
}

/// An atom (or kern) of a list, laid out, before the spaces between atoms are known.
struct Piece {
    bx: Bx,
    /// Class seen from the atom before and from the atom after (they differ for `\middle`).
    left: Class,
    right: Class,
    style: Style,
    atom: bool,
}

impl Layout<'_> {
    /// One em in points at this style.
    fn em(&self, st: Style) -> f64 {
        self.size * st.scale()
    }

    /// Advance and ink extent above / below the baseline in em, with sane fallbacks for
    /// glyphs the font knows nothing about.
    fn metrics(&self, ch: char, style: GlyphStyle) -> (f64, f64, f64) {
        let adv = self.font.advance(ch, style);
        let adv = if adv.is_finite() && adv > 0.0 { adv } else { 0.5 };
        let (a, b) = self.font.extent(ch, style);
        if a.is_finite() && b.is_finite() && a + b > 0.0 {
            (adv, a, b)
        } else {
            (adv, 0.7, 0.0)
        }
    }

    fn glyph(&self, ch: char, style: GlyphStyle, size: f64) -> Bx {
        // Editing marks (mathedit.rs): a caret stop takes no room; an empty slot is a box.
        if crate::mathedit::stop_of(ch).is_some() {
            return Bx { items: vec![MathItem::Glyph { ch, x: 0.0, y: 0.0, size, style }], w: 0.0, h: 0.0, d: 0.0 };
        }
        if ch == crate::mathedit::SLOT {
            return Bx { items: vec![MathItem::Glyph { ch, x: 0.0, y: 0.0, size, style }], w: 0.62 * size, h: 0.7 * size, d: 0.06 * size };
        }
        let (adv, a, b) = self.metrics(ch, style);
        Bx {
            items: vec![MathItem::Glyph { ch, x: 0.0, y: 0.0, size, style }],
            w: adv * size,
            h: a.max(0.0) * size,
            d: b.max(0.0) * size,
        }
    }

    /// Lays out a list side by side with TeX's spacing between atoms. `middle` is the height
    /// of `\middle` delimiters, once the enclosing fence knows it.
    fn hlist(&self, list: &[Node], style: Style, middle: Option<f64>) -> Bx {
        use Class::*;
        let mut st = style;
        let mut pieces = Vec::with_capacity(list.len());
        for node in list {
            match node {
                Node::Style(s) => st = *s,
                Node::Kern(mu) => pieces.push(Piece {
                    bx: Bx::kern(mu * self.em(st) / 18.0),
                    left: Ord,
                    right: Ord,
                    style: st,
                    atom: false,
                }),
                Node::Middle(delim) => {
                    let bx = middle.map_or_else(Bx::default, |h| self.delim_box(*delim, h, st));
                    // Spaced like a closing delimiter before and an opening one after.
                    pieces.push(Piece { bx, left: Close, right: Open, style: st, atom: true });
                }
                Node::Atom(atom) => {
                    let bx = self.atom(atom, st);
                    let class = atom.class;
                    pieces.push(Piece { bx, left: class, right: class, style: st, atom: true });
                }
            }
        }
        // TeX's rules 5 and 6: a binary operator with nothing on one side is ordinary
        // (the minus of -x, the plus of (+1)).
        let mut prev: Option<usize> = None;
        for i in 0..pieces.len() {
            if !pieces[i].atom {
                continue;
            }
            let before = prev.map(|j| pieces[j].right);
            if pieces[i].left == Bin && matches!(before, None | Some(Bin | Op | Rel | Open | Punct)) {
                pieces[i].left = Ord;
                pieces[i].right = Ord;
            }
            if matches!(pieces[i].left, Rel | Close | Punct) {
                if let Some(j) = prev.filter(|&j| pieces[j].right == Bin) {
                    pieces[j].left = Ord;
                    pieces[j].right = Ord;
                }
            }
            prev = Some(i);
        }
        if let Some(j) = prev.filter(|&j| pieces[j].right == Bin) {
            pieces[j].left = Ord;
            pieces[j].right = Ord;
        }
        let mut out = Bx::default();
        let mut before: Option<Class> = None;
        for piece in pieces {
            if piece.atom {
                if let Some(left) = before {
                    let mu = atom_space(left, piece.left, piece.style);
                    if mu != 0.0 {
                        out.push(Bx::kern(mu * self.em(piece.style) / 18.0));
                    }
                }
                before = Some(piece.right);
            }
            out.push(piece.bx);
        }
        out
    }

    fn atom(&self, a: &Atom, st: Style) -> Bx {
        let (nucleus, nuc) = self.nucleus(&a.nucleus, st);
        if a.sup.is_none() && a.sub.is_none() && a.primes == 0 {
            return nucleus;
        }
        let limits = a.primes == 0
            && match a.limits {
                Limits::Always => true,
                Limits::Display => a.class == Class::Op && st.is_display(),
                Limits::Never => false,
            };
        if limits {
            self.limits(nucleus, nuc.sub_kern, a, st)
        } else {
            self.scripts(nucleus, nuc, a, st)
        }
    }

    fn nucleus(&self, n: &Nucleus, st: Style) -> (Bx, Nuc) {
        let em = self.em(st);
        let plain = Nuc::default();
        let bx = match n {
            Nucleus::Empty => Bx::default(),
            Nucleus::Char(ch, style) => {
                let bx = self.glyph(*ch, *style, em);
                let italic = matches!(style, GlyphStyle::Italic | GlyphStyle::BoldItalic)
                    && ch.is_alphabetic();
                let sup_kern = if italic { 0.05 * em } else { 0.0 };
                return (bx, Nuc { is_char: true, sup_kern, sub_kern: 0.0 });
            }
            Nucleus::BigOp { ch, integral } => return self.big_op(*ch, *integral, st),
            Nucleus::Word(text, style) => self.word(text, *style, st),
            Nucleus::Group(list) => self.hlist(list, st, None),
            Nucleus::Frac { num, den, rule, style, delims } => {
                self.fraction(num, den, *rule, style.unwrap_or(st), *delims)
            }
            Nucleus::Radical { index, body } => self.radical(index.as_deref(), body, st),
            Nucleus::Fenced { left, right, body } => self.fenced(*left, *right, body, st),
            Nucleus::Accent(accent, body) => self.accent(*accent, body, st),
            Nucleus::Matrix(m) => self.matrix(m, st),
            Nucleus::Sized(delim, height) => self.delim_box(*delim, height * em, st),
            Nucleus::HBrace { body, over } => self.hbrace(body, *over, st),
            Nucleus::Phantom { body, width, height } => {
                let mut bx = self.hlist(body, st, None);
                bx.items.clear();
                if !width {
                    bx.w = 0.0;
                }
                if !height {
                    bx.h = 0.0;
                    bx.d = 0.0;
                }
                bx
            }
            Nucleus::Boxed(body) => self.boxed(body, st),
        };
        (bx, plain)
    }

    fn word(&self, text: &str, style: GlyphStyle, st: Style) -> Bx {
        let em = self.em(st);
        let mut out = Bx::default();
        for ch in text.chars() {
            match ch {
                ' ' => out.push(Bx::kern(self.p.space * em)),
                '\u{2003}' => out.push(Bx::kern(em)),
                _ => out.push(self.glyph(ch, style, em)),
            }
        }
        out
    }

    /// A large operator: its glyph scaled to TeX's sizes (about 1.4 em of ink for a display
    /// ∑, 2.2 em for a display ∫) and centred on the math axis.
    fn big_op(&self, ch: char, integral: bool, st: Style) -> (Bx, Nuc) {
        let em = self.em(st);
        let (_, a, b) = self.metrics(ch, GlyphStyle::Upright);
        let (target, lo, hi, fallback) = match (st.is_display(), integral) {
            (true, false) => (1.4, 1.3, 2.2, 1.6),
            (true, true) => (2.2, 1.4, 2.6, 2.0),
            (false, false) => (1.0, 1.0, 1.5, 1.2),
            (false, true) => (1.15, 1.0, 1.6, 1.2),
        };
        let ink = a + b;
        let scale = if ink > 0.3 { (target / ink).clamp(lo, hi) } else { fallback };
        let size = em * scale;
        let glyph = self.glyph(ch, GlyphStyle::Upright, size);
        let raise = self.p.axis * em - (a - b) / 2.0 * size;
        let mut bx = Bx { w: glyph.w, h: a * size + raise, d: b * size - raise, items: Vec::new() };
        let w = glyph.w;
        bx.place(glyph, 0.0, raise);
        // An integral's limits hug its slant: the subscript tucks under the lower hook.
        let sub_kern = if integral { w * if st.is_display() { 0.35 } else { 0.2 } } else { 0.0 };
        (bx, Nuc { is_char: false, sup_kern: 0.0, sub_kern })
    }

    /// TeX's rule 18: superscripts, subscripts and primes beside the nucleus.
    fn scripts(&self, nucleus: Bx, nuc: Nuc, a: &Atom, st: Style) -> Bx {
        let p = self.p;
        let em = self.em(st);
        let (sup_st, sub_st) = (st.sup(), st.sub());
        let theta = p.rule * em;
        let xh = p.x_height * em;
        let mut u = if nuc.is_char { 0.0 } else { nucleus.h - SUP_DROP * self.em(sup_st) };
        let mut v = if nuc.is_char { 0.0 } else { nucleus.d + SUB_DROP * self.em(sub_st) };
        let usual_u = p.k
            * em
            * if st.is_display() {
                SUP1
            } else if st.cramped {
                SUP3
            } else {
                SUP2
            };
        let sup = a.sup.as_ref().map(|l| self.hlist(l, sup_st, None));
        let sub = a.sub.as_ref().map(|l| self.hlist(l, sub_st, None));

        let x0 = nucleus.w;
        let mut out = nucleus;
        // Primes are full-size glyphs that already sit high; they only rise when the nucleus
        // is taller than a letter, as a superscript would.
        let mut prime_w = 0.0;
        if a.primes > 0 {
            let primes = self.primes(a.primes, st);
            prime_w = primes.w;
            out.place(primes, x0 + nuc.sup_kern, (u - usual_u).max(0.0));
        }
        let mut sup_w = 0.0;
        let mut sub_w = 0.0;
        match (sup, sub) {
            (None, None) => {}
            (None, Some(sb)) => {
                v = v.max(SUB1 * p.k * em).max(sb.h - 0.8 * xh);
                sub_w = sb.w;
                out.place(sb, x0 - nuc.sub_kern, -v);
            }
            (Some(sp), sb) => {
                u = u.max(usual_u).max(sp.d + 0.25 * xh);
                if let Some(sb) = sb {
                    v = v.max(SUB2 * p.k * em);
                    let gap = (u - sp.d) - (sb.h - v);
                    if gap < 4.0 * theta {
                        v += 4.0 * theta - gap;
                        let psi = 0.8 * xh - (u - sp.d);
                        if psi > 0.0 {
                            u += psi;
                            v -= psi;
                        }
                    }
                    sub_w = sb.w;
                    out.place(sb, x0 - nuc.sub_kern, -v);
                }
                sup_w = sp.w;
                out.place(sp, x0 + nuc.sup_kern + prime_w, u);
            }
        }
        let right = (nuc.sup_kern + prime_w + sup_w).max(sub_w - nuc.sub_kern);
        out.w = x0 + right + SCRIPT_SPACE * em;
        out
    }

    fn primes(&self, n: u8, st: Style) -> Bx {
        let em = self.em(st);
        match n {
            1 => self.glyph('′', GlyphStyle::Upright, em),
            2 => self.glyph('″', GlyphStyle::Upright, em),
            3 => self.glyph('‴', GlyphStyle::Upright, em),
            _ => {
                let mut out = Bx::default();
                for _ in 0..n {
                    out.push(self.glyph('′', GlyphStyle::Upright, em));
                }
                out
            }
        }
    }

    /// TeX's rule 13a: limits centred above and below an operator.
    fn limits(&self, nucleus: Bx, slant: f64, a: &Atom, st: Style) -> Bx {
        let em = self.em(st);
        let sup = a.sup.as_ref().map(|l| self.hlist(l, st.sup(), None));
        let sub = a.sub.as_ref().map(|l| self.hlist(l, st.sub(), None));
        let w = nucleus
            .w
            .max(sup.as_ref().map_or(0.0, |b| b.w))
            .max(sub.as_ref().map_or(0.0, |b| b.w));
        let (nh, nd, nw) = (nucleus.h, nucleus.d, nucleus.w);
        let mut out = Bx { w, ..Bx::default() };
        out.place(nucleus, (w - nw) / 2.0, 0.0);
        if let Some(sp) = sup {
            let gap = (BIG_OP_SPACING1 * em).max(BIG_OP_SPACING3 * em - sp.d);
            let raise = nh + gap + sp.d;
            let top = raise + sp.h + BIG_OP_SPACING5 * em;
            let x = (w - sp.w + slant) / 2.0;
            out.place(sp, x, raise);
            out.h = out.h.max(top);
        }
        if let Some(sb) = sub {
            let gap = (BIG_OP_SPACING2 * em).max(BIG_OP_SPACING4 * em - sb.h);
            let lower = nd + gap + sb.h;
            let bottom = lower + sb.d + BIG_OP_SPACING5 * em;
            let x = (w - sb.w - slant) / 2.0;
            out.place(sb, x, -lower);
            out.d = out.d.max(bottom);
        }
        out
    }
}

impl Layout<'_> {
    /// TeX's rule 15: numerator over denominator with a bar on the math axis (no bar for
    /// `\binom`, which gets parentheses instead).
    fn fraction(
        &self,
        num: &[Node],
        den: &[Node],
        rule: bool,
        st: Style,
        delims: Option<(Delim, Delim)>,
    ) -> Bx {
        let p = self.p;
        let em = self.em(st);
        let x = self.hlist(num, st.num(), None);
        let z = self.hlist(den, st.den(), None);
        let axis = p.axis * em;
        let default_rule = p.rule * em;
        let theta = if rule { default_rule } else { 0.0 };
        // Baseline shifts, measured from the axis so they follow the font's own axis.
        let (num_shift, den_shift) = match (st.is_display(), rule) {
            (true, _) => (NUM1, DENOM1),
            (false, true) => (NUM2, DENOM2),
            (false, false) => (NUM3, DENOM2),
        };
        let mut u = axis + (num_shift - CM_AXIS) * p.k * em;
        let mut v = (den_shift + CM_AXIS) * p.k * em - axis;
        if rule {
            let phi = if st.is_display() { 3.0 * theta } else { theta };
            let short = phi - ((u - x.d) - (axis + theta / 2.0));
            if short > 0.0 {
                u += short;
            }
            let short = phi - ((axis - theta / 2.0) - (z.h - v));
            if short > 0.0 {
                v += short;
            }
        } else {
            let phi = if st.is_display() { 7.0 } else { 3.0 } * default_rule;
            let psi = (u - x.d) - (z.h - v);
            if psi < phi {
                u += (phi - psi) / 2.0;
                v += (phi - psi) / 2.0;
            }
        }
        let w = x.w.max(z.w);
        let (xw, zw) = (x.w, z.w);
        let mut frac = Bx { w, ..Bx::default() };
        frac.place(x, (w - xw) / 2.0, u);
        frac.place(z, (w - zw) / 2.0, -v);
        if rule {
            frac.rule(0.0, -(axis + theta / 2.0), w, -(axis - theta / 2.0));
            frac.h = frac.h.max(axis + theta / 2.0);
            frac.d = frac.d.max(theta / 2.0 - axis);
        }
        let mut out = Bx::default();
        match delims {
            Some((left, right)) => {
                let least = if st.is_display() { DELIM1 } else { DELIM2 } * em;
                let size = self.delim_size(frac.h, frac.d, st).max(least);
                out.push(self.delim_box(left, size, st));
                out.push(frac);
                out.push(self.delim_box(right, size, st));
            }
            None => {
                // TeX pads fractions with empty delimiters so bars don't touch neighbours.
                out.push(Bx::kern(NULL_DELIM * em));
                out.push(frac);
                out.push(Bx::kern(NULL_DELIM * em));
            }
        }
        out
    }

    /// Height a delimiter needs to fence content of height `h` and depth `d`: at least 90.1%
    /// of it, or all but 0.5 em, and never less than an ordinary parenthesis.
    fn delim_size(&self, h: f64, d: f64, st: Style) -> f64 {
        let em = self.em(st);
        let axis = self.p.axis * em;
        let extent = 2.0 * (h - axis).max(d + axis);
        (extent * DELIM_FACTOR).max(extent - DELIM_SHORTFALL * em).max(MIN_DELIM * em)
    }

    /// A delimiter `height` tall, drawn as a filled shape centred on the math axis.
    fn delim_box(&self, delim: Delim, height: f64, st: Style) -> Bx {
        let em = self.em(st);
        let (path, w) = delimiter_path(delim, height, em);
        let Some(mut path) = path else { return Bx::kern(w) };
        let top = self.p.axis * em + height / 2.0;
        path.apply_affine(Affine::translate((0.0, -top)));
        let mut bx = Bx { w, h: top, d: height - top, items: Vec::new() };
        bx.fill(path);
        bx
    }

    /// TeX's rule 11: a radical sign that grows with the radicand, and a vinculum over it.
    fn radical(&self, index: Option<&[Node]>, body: &[Node], st: Style) -> Bx {
        let p = self.p;
        let em = self.em(st);
        let x = self.hlist(body, st.cramp(), None);
        let theta = p.rule * em;
        let phi = if st.is_display() { p.x_height * em } else { theta };
        let mut clearance = theta + phi / 4.0;
        let need = x.h + x.d + clearance + theta;
        let total = need.max(MIN_DELIM * em);
        clearance += (total - need) / 2.0;
        // Top edge of the vinculum above the baseline.
        let top = x.h + clearance + theta;
        let (mut sign, sign_w) = radical_path(total, em, theta);
        sign.apply_affine(Affine::translate((0.0, -top)));
        let body_x = sign_w + 0.04 * em;
        let end = body_x + x.w + 0.04 * em;
        let mut rad = Bx { w: end, h: top + theta, d: total - top, items: Vec::new() };
        rad.fill(sign);
        rad.rule(sign_w, -top, end, -top + theta);
        rad.place(x, body_x, 0.0);
        let Some(index) = index else { return rad };
        // The index rides on the sign's left arm, as plain TeX's \root does.
        let ib = self.hlist(index, Style::SCRIPTSCRIPT, None);
        let raise = 0.6 * (rad.h - rad.d);
        let index_x = 5.0 * em / 18.0;
        let sign_x = index_x + ib.w - 0.55 * sign_w;
        let shift = (-sign_x).max(0.0);
        let mut out = Bx { w: sign_x + shift + rad.w, ..Bx::default() };
        out.place(ib, index_x + shift, raise);
        out.place(rad, sign_x + shift, 0.0);
        out
    }

    /// `\left … \right`: the delimiters grow to cover the content.
    fn fenced(&self, left: Delim, right: Delim, body: &[Node], st: Style) -> Bx {
        let mut inner = self.hlist(body, st, None);
        let size = self.delim_size(inner.h, inner.d, st);
        if body.iter().any(|n| matches!(n, Node::Middle(_))) {
            inner = self.hlist(body, st, Some(size));
        }
        let mut out = Bx::default();
        out.push(self.delim_box(left, size, st));
        out.push(inner);
        out.push(self.delim_box(right, size, st));
        out
    }

    /// Rows and columns, centred on the math axis, with their delimiters.
    fn matrix(&self, m: &Matrix, st: Style) -> Bx {
        let cell_style = if st.is_script() {
            st
        } else if m.display {
            Style::DISPLAY
        } else {
            Style::TEXT
        };
        let cem = self.em(cell_style);
        let cells: Vec<Vec<Bx>> = m
            .rows
            .iter()
            .map(|row| row.iter().map(|cell| self.hlist(cell, cell_style, None)).collect())
            .collect();
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0.0f64; columns];
        for row in &cells {
            for (w, cell) in widths.iter_mut().zip(row) {
                *w = w.max(cell.w);
            }
        }
        // Every row is at least as tall as a line of text, so rows of small letters keep an
        // even pitch.
        let (strut_h, strut_d) = (STRUT_HEIGHT * m.stretch * cem, STRUT_DEPTH * m.stretch * cem);
        let rows: Vec<(f64, f64)> = cells
            .iter()
            .map(|row| row.iter().fold((strut_h, strut_d), |(h, d), c| (h.max(c.h), d.max(c.d))))
            .collect();
        let mut column_x = Vec::with_capacity(columns);
        let mut x = 0.0;
        for (c, w) in widths.iter().enumerate() {
            column_x.push(x);
            x += w;
            if c + 1 < columns {
                x += m.gaps[c % m.gaps.len()] * cem;
            }
        }
        let row_gap = m.row_gap * cem;
        let total: f64 = rows.iter().map(|(h, d)| h + d).sum::<f64>()
            + row_gap * rows.len().saturating_sub(1) as f64;
        let top = self.p.axis * self.em(st) + total / 2.0;
        let mut out = Bx { w: x, h: top, d: total - top, items: Vec::new() };
        let mut row_top = top;
        for (row, (h, d)) in cells.into_iter().zip(rows) {
            let baseline = row_top - h;
            for (c, cell) in row.into_iter().enumerate() {
                let free = widths[c] - cell.w;
                let dx = match m.align[c % m.align.len()] {
                    Align::Left => 0.0,
                    Align::Center => free / 2.0,
                    Align::Right => free,
                };
                out.place(cell, column_x[c] + dx, baseline);
            }
            row_top = baseline - d - row_gap;
        }
        if m.delims == (Delim::Null, Delim::Null) {
            return out;
        }
        let size = self.delim_size(out.h, out.d, st);
        let mut fenced = Bx::default();
        fenced.push(self.delim_box(m.delims.0, size, st));
        fenced.push(out);
        fenced.push(self.delim_box(m.delims.1, size, st));
        fenced
    }

    /// Accents over (or a line under) the body, drawn as shapes.
    fn accent(&self, accent: Accent, body: &[Node], st: Style) -> Bx {
        let p = self.p;
        let em = self.em(st);
        let theta = p.rule * em;
        if accent == Accent::Underline {
            // TeX's rule 10: a rule 3θ below the body, with θ of space under it.
            let mut x = self.hlist(body, st, None);
            let y = x.d + 3.0 * theta;
            x.rule(0.0, y, x.w, y + theta);
            x.d = y + 2.0 * theta;
            return x;
        }
        let mut x = self.hlist(body, st.cramp(), None);
        if accent == Accent::Overline {
            // TeX's rule 9: a rule 3θ above the body, with θ of space over it.
            let y = x.h + 3.0 * theta;
            x.rule(0.0, -(y + theta), x.w, -y);
            x.h = y + 2.0 * theta;
            return x;
        }
        // Over a lone italic letter the accent leans right with the letter's slant.
        let italic_letter = matches!(body, [Node::Atom(a)] if a.sup.is_none() && a.sub.is_none()
            && a.primes == 0
            && matches!(a.nucleus, Nucleus::Char(c, GlyphStyle::Italic | GlyphStyle::BoldItalic)
                if c.is_alphabetic()));
        let skew = if italic_letter { 0.1 * x.h } else { 0.0 };
        // Accents sit just above x-height letters and rise over taller ones.
        let base = x.h.max(p.x_height * em) + 0.06 * em;
        let (path, top) = accent_path(accent, x.w / 2.0 + skew, base, x.w, em, theta);
        x.fill(path);
        x.h = x.h.max(top);
        x
    }

    /// `\overbrace` / `\underbrace`: a horizontal brace as wide as the body.
    fn hbrace(&self, body: &[Node], over: bool, st: Style) -> Bx {
        let em = self.em(st);
        let mut x = self.hlist(body, st, None);
        let w = x.w.max(0.5 * em);
        let depth = (0.3 + 0.02 * (w / em).min(5.0)) * em;
        let gap = 0.1 * em;
        let mut path = hbrace_path(w, depth, em, over);
        let y = if over { -(x.h + gap + depth) } else { x.d + gap };
        path.apply_affine(Affine::translate(((x.w - w) / 2.0, y)));
        x.fill(path);
        if over {
            x.h += gap + depth;
        } else {
            x.d += gap + depth;
        }
        x
    }

    /// `\boxed`: a thin frame with TeX's 0.3 em of padding.
    fn boxed(&self, body: &[Node], st: Style) -> Bx {
        let em = self.em(st);
        let x = self.hlist(body, Style::DISPLAY.max_level(st), None);
        let t = 0.8 * self.p.rule * em;
        let pad = 0.3 * em + t;
        let (h, d, w) = (x.h + pad, x.d + pad, x.w + 2.0 * pad);
        let mut out = Bx { w, h, d, items: Vec::new() };
        out.place(x, pad, 0.0);
        out.rule(0.0, -h, w, -h + t);
        out.rule(0.0, d - t, w, d);
        out.rule(0.0, -h, t, d);
        out.rule(w - t, -h, w, d);
        out
    }
}

impl Style {
    /// The smaller of two styles (a box in a script stays script-sized).
    fn max_level(self, other: Style) -> Style {
        if other.level > self.level {
            other
        } else {
            self
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Shapes: delimiters, radical signs, accents and horizontal braces as filled outlines
// ---------------------------------------------------------------------------------------------

/// Control-point distance of a cubic quarter ellipse.
const KAPPA: f64 = 0.5523;

/// A delimiter `h` tall with its top at y = 0, and the width it takes (`None` for `.`).
fn delimiter_path(delim: Delim, h: f64, em: f64) -> (Option<BezPath>, f64) {
    use Delim::*;
    // How much taller than an ordinary parenthesis, in em: big ones get a little wider.
    let grow = (h / em - 1.0).clamp(0.0, 4.0);
    let (mut path, w) = match delim {
        Null => return (None, NULL_DELIM * em),
        LParen | RParen => paren_path(h, em, grow),
        LBrack | RBrack => bracket_path(h, em, grow, true, true),
        LFloor | RFloor => bracket_path(h, em, grow, false, true),
        LCeil | RCeil => bracket_path(h, em, grow, true, false),
        LBrace | RBrace => {
            let w = (0.5 + 0.05 * grow) * em;
            (brace_path(h, w, em), w)
        }
        LAngle | RAngle => angle_path(h, em, grow),
        Vert => bars_path(h, em, 1),
        DoubleVert => bars_path(h, em, 2),
    };
    if matches!(delim, RParen | RBrack | RFloor | RCeil | RBrace | RAngle) {
        path.apply_affine(Affine::new([-1.0, 0.0, 0.0, 1.0, w, 0.0]));
    }
    (Some(path), w)
}

/// `(`: two curved edges, thick in the middle and thin at the tips; tall ones get a straight
/// middle part instead of bulging further.
fn paren_path(h: f64, em: f64, grow: f64) -> (BezPath, f64) {
    let w = (0.33 + 0.07 * grow) * em;
    let left = 0.08 * em;
    let tip = w - 0.06 * em;
    let thick = (0.075 + 0.012 * grow) * em;
    let thin = 0.035 * em;
    let hook = (h / 2.0).min(1.4 * em + 0.1 * h);
    let outer_tip = tip - thin;
    let inner = left + thick;
    let mut p = BezPath::new();
    p.move_to((outer_tip, 0.0));
    p.curve_to(
        (outer_tip - 0.45 * (outer_tip - left), 0.2 * hook),
        (left, 0.5 * hook),
        (left, hook),
    );
    if h - 2.0 * hook > 1e-9 {
        p.line_to((left, h - hook));
    }
    p.curve_to(
        (left, h - 0.5 * hook),
        (outer_tip - 0.45 * (outer_tip - left), h - 0.2 * hook),
        (outer_tip, h),
    );
    p.line_to((tip, h));
    p.curve_to((tip - 0.45 * (tip - inner), h - 0.25 * hook), (inner, h - 0.5 * hook), (inner, h - hook));
    if h - 2.0 * hook > 1e-9 {
        p.line_to((inner, hook));
    }
    p.curve_to((inner, 0.5 * hook), (tip - 0.45 * (tip - inner), 0.25 * hook), (tip, 0.0));
    p.close_path();
    (p, w)
}

/// `[`, or `⌊` / `⌈` with only one of the serifs.
fn bracket_path(h: f64, em: f64, grow: f64, top: bool, bottom: bool) -> (BezPath, f64) {
    let w = (0.3 + 0.03 * grow) * em;
    let x0 = 0.09 * em;
    let stem = 0.065 * em;
    let x1 = w - 0.04 * em;
    let t = 0.045 * em;
    let mut p = BezPath::new();
    p.move_to((x0, 0.0));
    if top {
        p.line_to((x1, 0.0));
        p.line_to((x1, t));
        p.line_to((x0 + stem, t));
    } else {
        p.line_to((x0 + stem, 0.0));
    }
    if bottom {
        p.line_to((x0 + stem, h - t));
        p.line_to((x1, h - t));
        p.line_to((x1, h));
    } else {
        p.line_to((x0 + stem, h));
    }
    p.line_to((x0, h));
    p.close_path();
    (p, w)
}

/// `⟨`: two strokes meeting at the left, half-way down.
fn angle_path(h: f64, em: f64, grow: f64) -> (BezPath, f64) {
    let w = (0.38 + 0.06 * grow) * em;
    let x0 = 0.08 * em;
    let x1 = w - 0.06 * em;
    let half = h / 2.0;
    let dx = (0.055 * em * (x1 - x0).hypot(half) / half).min(0.5 * (x1 - x0));
    let mut p = BezPath::new();
    p.move_to((x1 - dx, 0.0));
    p.line_to((x1, 0.0));
    p.line_to((x0 + dx, half));
    p.line_to((x1, h));
    p.line_to((x1 - dx, h));
    p.line_to((x0, half));
    p.close_path();
    (p, w)
}

/// `|` or `‖`.
fn bars_path(h: f64, em: f64, n: usize) -> (BezPath, f64) {
    let t = 0.055 * em;
    let side = 0.1 * em;
    let pitch = 0.14 * em;
    let w = 2.0 * side + t + pitch * (n - 1) as f64;
    let mut p = BezPath::new();
    for i in 0..n {
        let x = side + pitch * i as f64;
        p.move_to((x, 0.0));
        p.line_to((x + t, 0.0));
        p.line_to((x + t, h));
        p.line_to((x, h));
        p.close_path();
    }
    (p, w)
}

/// `{` of height `h` and width `w`, top at y = 0, its point at the left half-way down.
fn brace_path(h: f64, w: f64, em: f64) -> BezPath {
    let tip = 0.04 * em;
    let end = w - 0.04 * em;
    let stem = 0.5 * (tip + end);
    let t = (0.07 * em).min(0.25 * w);
    let te = 0.035 * em;
    let (outer, inner) = (stem - t / 2.0, stem + t / 2.0);
    // The curls at the ends and the curves into the point; the stems fill the rest.
    let a = (0.2 * h).min(0.3 * em + 0.05 * h);
    let b = (0.2 * h).min(0.3 * em + 0.05 * h);
    let mid = h / 2.0;
    let notch = outer + 0.15 * t;
    let mut p = BezPath::new();
    // Outer edge, top to bottom.
    p.move_to((end, 0.0));
    p.curve_to((end - KAPPA * (end - outer), 0.0), (outer, a - KAPPA * a), (outer, a));
    p.line_to((outer, mid - b));
    p.curve_to((outer, mid - 0.4 * b), (tip + 0.5 * (outer - tip), mid - 0.12 * b), (tip, mid));
    p.curve_to((tip + 0.5 * (outer - tip), mid + 0.12 * b), (outer, mid + 0.4 * b), (outer, mid + b));
    p.line_to((outer, h - a));
    p.curve_to((outer, h - a + KAPPA * a), (end - KAPPA * (end - outer), h), (end, h));
    // Inner edge, bottom to top.
    p.line_to((end, h - te));
    p.curve_to(
        (end - KAPPA * (end - inner), h - te),
        (inner, h - a + KAPPA * (a - te)),
        (inner, h - a),
    );
    p.line_to((inner, mid + b));
    p.curve_to((inner, mid + 0.35 * b), (notch + 0.4 * (inner - notch), mid + 0.05 * b), (notch, mid));
    p.curve_to((notch + 0.4 * (inner - notch), mid - 0.05 * b), (inner, mid - 0.35 * b), (inner, mid - b));
    p.line_to((inner, a));
    p.curve_to((inner, a - KAPPA * (a - te)), (end - KAPPA * (end - inner), te), (end, te));
    p.close_path();
    p
}

/// A horizontal brace `w` long and `depth` tall, top at y = 0: the vertical brace turned on
/// its side, pointing up for `\overbrace` and down for `\underbrace`.
fn hbrace_path(w: f64, depth: f64, em: f64, over: bool) -> BezPath {
    let mut p = brace_path(w, depth, em);
    p.apply_affine(Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]));
    if !over {
        p.apply_affine(Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, depth]));
    }
    p
}

/// The radical sign for a content `total` tall (from the vinculum's top at y = 0 down to the
/// sign's foot), and its width up to where the vinculum starts: a hairline tick, a thick
/// stroke down to the foot, and a thin one up to the vinculum.
fn radical_path(total: f64, em: f64, theta: f64) -> (BezPath, f64) {
    let grow = (total / em - 1.0).clamp(0.0, 4.0);
    let w = (0.56 + 0.08 * grow) * em;
    let h = total;
    let foot = 0.28 * em;
    let qx = 0.08 * em;
    let qy = h - 0.52 * em;
    let tk = 0.08 * em;
    let tick = qy + 0.1 * em;
    let thin = theta * 1.25;
    // The thick stroke's right edge meets the thin stroke's left edge just above the foot.
    let a = Point::new(w - thin, 0.0);
    let bottom = Point::new(foot + 0.01 * em, h);
    let jy = h - 0.12 * em;
    let j = Point::new(a.x + (bottom.x - a.x) * (jy / h), jy);
    let mut p = BezPath::new();
    p.move_to((0.0, tick));
    p.line_to((qx + 0.6 * tk, qy));
    p.line_to(j);
    p.line_to(a);
    p.line_to((w, 0.0));
    p.line_to((w, theta));
    p.line_to((foot + 0.04 * em, h));
    p.line_to((foot - 0.02 * em, h));
    p.line_to((qx, qy + 0.05 * em));
    p.line_to((0.0, tick + 0.04 * em));
    p.close_path();
    (p, w)
}

/// An accent centred at `cx` with its foot `base` above the baseline; returns the shape and
/// how high its top reaches above the baseline.
fn accent_path(accent: Accent, cx: f64, base: f64, body_w: f64, em: f64, theta: f64) -> (BezPath, f64) {
    let foot = -base;
    let mut p = BezPath::new();
    let height = match accent {
        Accent::Hat | Accent::Check => {
            chevron(&mut p, cx, foot, 0.42 * em, 0.14 * em, 0.05 * em, accent == Accent::Check);
            0.14 * em
        }
        Accent::WideHat => {
            let w = body_w.max(0.45 * em);
            let h = ((0.1 + 0.04 * w / em) * em).min(0.28 * em);
            chevron(&mut p, cx, foot, w, h, 0.05 * em, false);
            h
        }
        Accent::Tilde | Accent::WideTilde => {
            let w = if accent == Accent::WideTilde { body_w.max(0.5 * em) } else { 0.45 * em };
            let h = ((0.1 + 0.02 * w / em) * em).min(0.18 * em);
            tilde(&mut p, cx, foot, w, h, 0.05 * em);
            h
        }
        Accent::Bar => {
            let w = (0.9 * body_w).clamp(0.3 * em, 0.55 * em);
            rect(&mut p, cx - w / 2.0, foot - theta, cx + w / 2.0, foot);
            theta
        }
        Accent::Dot | Accent::Ddot => {
            let r = 0.055 * em;
            if accent == Accent::Dot {
                circle(&mut p, cx, foot - r, r);
            } else {
                circle(&mut p, cx - 0.11 * em, foot - r, r);
                circle(&mut p, cx + 0.11 * em, foot - r, r);
            }
            2.0 * r
        }
        Accent::Vec => {
            arrow(&mut p, cx - 0.25 * em, cx + 0.25 * em, foot - 0.09 * em, em, theta, false, true);
            0.18 * em
        }
        Accent::RightArrow | Accent::LeftArrow | Accent::LeftRightArrow => {
            let w = body_w.max(0.5 * em);
            let left = accent != Accent::RightArrow;
            let right = accent != Accent::LeftArrow;
            arrow(&mut p, cx - w / 2.0, cx + w / 2.0, foot - 0.09 * em, em, theta, left, right);
            0.18 * em
        }
        Accent::Breve => {
            breve(&mut p, cx, foot, 0.38 * em, 0.13 * em, 0.045 * em);
            0.13 * em
        }
        Accent::Acute | Accent::Grave => {
            let s = if accent == Accent::Acute { 1.0 } else { -1.0 };
            let h = 0.16 * em;
            p.move_to((cx - s * 0.07 * em, foot));
            p.line_to((cx - s * 0.03 * em, foot));
            p.line_to((cx + s * 0.11 * em, foot - h));
            p.line_to((cx + s * 0.03 * em, foot - h));
            p.close_path();
            h
        }
        // Drawn as rules by the caller.
        Accent::Overline | Accent::Underline => 0.0,
    };
    (p, base + height)
}

fn rect(p: &mut BezPath, x0: f64, y0: f64, x1: f64, y1: f64) {
    p.move_to((x0, y0));
    p.line_to((x1, y0));
    p.line_to((x1, y1));
    p.line_to((x0, y1));
    p.close_path();
}

fn circle(p: &mut BezPath, cx: f64, cy: f64, r: f64) {
    let k = KAPPA * r;
    p.move_to((cx + r, cy));
    p.curve_to((cx + r, cy + k), (cx + k, cy + r), (cx, cy + r));
    p.curve_to((cx - k, cy + r), (cx - r, cy + k), (cx - r, cy));
    p.curve_to((cx - r, cy - k), (cx - k, cy - r), (cx, cy - r));
    p.curve_to((cx + k, cy - r), (cx + r, cy - k), (cx + r, cy));
    p.close_path();
}

/// `^` (or `ˇ` when `inverted`) `w` wide and `h` tall with strokes `t` thick, foot at `foot`.
fn chevron(p: &mut BezPath, cx: f64, foot: f64, w: f64, h: f64, t: f64, inverted: bool) {
    let half = w / 2.0;
    let len = half.hypot(h);
    let dx = (t * len / h).min(0.6 * half);
    let dy = (t * len / half).min(0.6 * h);
    let top = foot - h;
    if inverted {
        p.move_to((cx - half, top));
        p.line_to((cx - half + dx, top));
        p.line_to((cx, foot - dy));
        p.line_to((cx + half - dx, top));
        p.line_to((cx + half, top));
        p.line_to((cx, foot));
    } else {
        p.move_to((cx - half, foot));
        p.line_to((cx, top));
        p.line_to((cx + half, foot));
        p.line_to((cx + half - dx, foot));
        p.line_to((cx, top + dy));
        p.line_to((cx - half + dx, foot));
    }
    p.close_path();
}

/// `~`: one wave of a cubic, thickened vertically.
fn tilde(p: &mut BezPath, cx: f64, foot: f64, w: f64, h: f64, t: f64) {
    let x0 = cx - w / 2.0;
    let mid = foot - h / 2.0;
    let amp = (h - t) / 2.0;
    let wave = [
        Point::new(x0, mid + 0.6 * amp),
        Point::new(x0 + w / 3.0, mid - 2.2 * amp),
        Point::new(x0 + 2.0 * w / 3.0, mid + 2.2 * amp),
        Point::new(x0 + w, mid - 0.6 * amp),
    ];
    let up = Vec2::new(0.0, -t / 2.0);
    p.move_to(wave[0] + up);
    p.curve_to(wave[1] + up, wave[2] + up, wave[3] + up);
    p.line_to(wave[3] - up);
    p.curve_to(wave[2] - up, wave[1] - up, wave[0] - up);
    p.close_path();
}

/// `˘`: a thin cup.
fn breve(p: &mut BezPath, cx: f64, foot: f64, w: f64, h: f64, t: f64) {
    let (l, r, top) = (cx - w / 2.0, cx + w / 2.0, foot - h);
    let (rx, ry) = (w / 2.0 - t, h - t);
    p.move_to((l, top));
    p.curve_to((l, top + KAPPA * h), (cx - KAPPA * w / 2.0, foot), (cx, foot));
    p.curve_to((cx + KAPPA * w / 2.0, foot), (r, top + KAPPA * h), (r, top));
    p.line_to((r - t, top));
    p.curve_to((r - t, top + KAPPA * ry), (cx + KAPPA * rx, foot - t), (cx, foot - t));
    p.curve_to((cx - KAPPA * rx, foot - t), (l + t, top + KAPPA * ry), (l + t, top));
    p.close_path();
}

/// A horizontal arrow from `x0` to `x1` centred on `yc`, with heads where asked.
#[allow(clippy::too_many_arguments)]
fn arrow(p: &mut BezPath, x0: f64, x1: f64, yc: f64, em: f64, theta: f64, left: bool, right: bool) {
    let s = theta / 2.0;
    let len = 0.17 * em;
    let half = 0.09 * em;
    let notch = 0.75 * len;
    if left {
        p.move_to((x0, yc));
        p.line_to((x0 + len, yc - half));
        p.line_to((x0 + notch, yc - s));
    } else {
        p.move_to((x0, yc - s));
    }
    if right {
        p.line_to((x1 - notch, yc - s));
        p.line_to((x1 - len, yc - half));
        p.line_to((x1, yc));
        p.line_to((x1 - len, yc + half));
        p.line_to((x1 - notch, yc + s));
    } else {
        p.line_to((x1, yc - s));
        p.line_to((x1, yc + s));
    }
    if left {
        p.line_to((x0 + notch, yc + s));
        p.line_to((x0 + len, yc + half));
    } else {
        p.line_to((x0, yc + s));
    }
    p.close_path();
}
