//! Units of measure in number fields.
//!
//! Every number field of PressCraft is a [`Num`]: an egui drag value that also takes a value with
//! its unit typed after it (5pc, 6pt, 5mm, 5cm, 2in, 1p6 for a pica and 6 points, 2′ 3″, 3 m…)
//! and converts it to the field's own unit. Fields given in points show in the document's stroke
//! or text unit inside a [`scope`] (the stroke and text options), and feet and inches show as
//! 1′ 6″.

use crate::model::Unit;
use eframe::egui;
use std::cell::Cell;
use std::ops::RangeInclusive;

/// The short name of feet and inches (Unit::FtIn).
pub const FT_IN: &str = "ft-in";
/// Points in a cicero (12 Didot points, 4.5117 mm).
pub const CICERO_PT: f64 = 4.5117 * 72.0 / 25.4;

thread_local! {
    static DPI: Cell<f64> = const { Cell::new(72.0) };
    static SCOPE: Cell<Option<Unit>> = const { Cell::new(None) };
}

/// The resolution pixels are measured at (the active document's), set every frame.
pub fn set_dpi(dpi: f64) {
    DPI.with(|d| d.set(dpi.max(1.0)));
}

pub fn dpi() -> f64 {
    DPI.with(|d| d.get())
}

/// Runs `add` with fields given in points shown in `unit` (the document's stroke or text unit).
pub fn scope<R>(unit: Unit, add: impl FnOnce() -> R) -> R {
    let before = SCOPE.with(|s| s.replace(Some(unit)));
    let out = add();
    SCOPE.with(|s| s.set(before));
    out
}

/// The unit fields in points are shown in now (None: in points).
pub fn scope_unit() -> Option<Unit> {
    SCOPE.with(|s| s.get())
}

/// A unit from what is written after a number (any case): its abbreviation, name or symbol.
pub fn unit_of(s: &str) -> Option<Unit> {
    let s = s.trim().to_lowercase();
    Some(match s.as_str() {
        "pt" | "pts" | "punto" | "puntos" | "pto" | "ptos" => Unit::Pt,
        "pc" | "pi" | "pica" | "picas" | "p" => Unit::Pica,
        "cc" | "ci" | "c" | "cícero" | "cicero" | "ciceros" | "cíceros" => Unit::Cicero,
        "px" | "pixel" | "pixeles" | "píxel" | "píxeles" => Unit::Px,
        "in" | "inch" | "\"" | "″" | "pulg" | "pulgada" | "pulgadas" | "''" => Unit::In,
        "mm" | "milímetro" | "milímetros" | "milimetro" | "milimetros" => Unit::Mm,
        "cm" | "centímetro" | "centímetros" | "centimetro" | "centimetros" => Unit::Cm,
        FT_IN => Unit::FtIn,
        "m" | "metro" | "metros" => Unit::M,
        "yd" | "yarda" | "yardas" => Unit::Yd,
        "ft" | "'" | "′" | "pie" | "pies" => Unit::Ft,
        _ => return None,
    })
}

/// A length typed in a field, in points: numbers each followed by a unit (5mm, 5 cm, 1p6, 2′ 3″,
/// 1ft 6in…), added up. A bare number is in `default`; None when nothing could be read (or a
/// bare number with no default unit).
pub fn parse_length(text: &str, default: Option<Unit>, dpi: f64) -> Option<f64> {
    let t: String = text.trim().replace(',', ".").replace('−', "-");
    if t.is_empty() {
        return None;
    }
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    let mut total = 0.0;
    let mut any = false;
    let mut last: Option<Unit> = None;
    let mut sign = 1.0;
    if chars[0] == '-' || chars[0] == '+' {
        sign = if chars[0] == '-' { -1.0 } else { 1.0 };
        i = 1;
    }
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        // A number…
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
            i += 1;
        }
        let num: f64 = if i > start { chars[start..i].iter().collect::<String>().parse().ok()? } else { return None };
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        // …and its unit: a quote mark (′ feet, ″ inches) or a word.
        let utext: String = if i < chars.len() && matches!(chars[i], '"' | '″' | '′' | '\'') {
            let two = chars[i] == '\'' && i + 1 < chars.len() && chars[i + 1] == '\'';
            let s = if two { "\"".to_string() } else { chars[i].to_string() };
            i += if two { 2 } else { 1 };
            s
        } else {
            let ustart = i;
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
            chars[ustart..i].iter().collect()
        };
        if utext.is_empty() {
            // A bare number: the field's own unit (inches right after feet: 5′ 6).
            let u = if last == Some(Unit::Ft) { Some(Unit::In) } else { default };
            total += num * u?.pts(dpi);
            any = true;
            last = None;
            continue;
        }
        let unit = unit_of(&utext)?;
        last = Some(unit);
        let mut v = num * unit.pts(dpi);
        // 1p6: a pica and 6 points; 1c6: a cicero and 6 Didot points.
        if matches!(unit, Unit::Pica | Unit::Cicero) && i < chars.len() && chars[i].is_ascii_digit() {
            let s2 = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let pts: f64 = chars[s2..i].iter().collect::<String>().parse().ok()?;
            v += if unit == Unit::Cicero { pts * CICERO_PT / 12.0 } else { pts };
        }
        total += v;
        any = true;
    }
    any.then_some(sign * total)
}

/// The unit a field's suffix stands for, when it is a length (" mm", " pt", " px"…).
pub fn unit_of_suffix(suffix: &str) -> Option<Unit> {
    let s = suffix.trim();
    if s.is_empty() {
        return None;
    }
    unit_of(s)
}

/// What was typed in a field whose suffix is `suffix`, in the field's own terms: a length is
/// converted to the field's unit, anything else read as a plain number (its own symbol, like % or
/// °, may be typed after it).
pub fn parse_field(text: &str, suffix: &str, dpi: f64) -> Option<f64> {
    match unit_of_suffix(suffix) {
        Some(u) => parse_length(text, Some(u), dpi).map(|pt| pt / u.pts(dpi)),
        None => {
            let mut t: String = text.trim().replace(',', ".").replace('−', "-").chars().filter(|c| !c.is_whitespace()).collect();
            let sfx: String = suffix.chars().filter(|c| !c.is_whitespace()).collect();
            if !sfx.is_empty() {
                if let Some(s) = t.strip_suffix(sfx.as_str()) {
                    t = s.to_string();
                }
            }
            let t = t.trim_end_matches(['%', '°', '×', 'x']);
            t.parse().ok()
        }
    }
}

/// Inches as feet and inches: 1′ 6″ (0′ 4.5″ below a foot).
pub fn ft_in_text(inches: f64, decimals: usize) -> String {
    let neg = inches < 0.0;
    let a = inches.abs();
    let mut feet = (a / 12.0).floor();
    let mut rest = a - feet * 12.0;
    let p = 10f64.powi(decimals as i32);
    rest = (rest * p).round() / p;
    if rest >= 12.0 {
        feet += 1.0;
        rest -= 12.0;
    }
    let r = format!("{rest:.decimals$}");
    let r = if r.contains('.') { r.trim_end_matches('0').trim_end_matches('.').to_string() } else { r };
    format!("{}{feet:.0}′ {r}″", if neg { "-" } else { "" })
}

/// Decimals worth showing in `unit` for a field that shows `base` decimals in points.
fn decimals_in(unit: Unit, base: usize) -> usize {
    let k = unit.pts(dpi());
    let extra = if k <= 1.5 { 0 } else { k.log10().ceil() as usize };
    (base + extra).min(6)
}

type GetSet<'a> = Box<dyn 'a + FnMut(Option<f64>) -> f64>;
type Formatter<'a> = Box<dyn 'a + Fn(f64, RangeInclusive<usize>) -> String>;
type Parser<'a> = Box<dyn 'a + Fn(&str) -> Option<f64>>;

/// A number field: egui's drag value that takes units typed after the number, shows fields in
/// points in the unit of the [`scope`] it is in, and feet and inches as 1′ 6″. Built like
/// `egui::DragValue`.
pub struct Num<'a> {
    get_set: GetSet<'a>,
    integral: bool,
    range: Option<(f64, f64)>,
    speed: f64,
    prefix: String,
    suffix: String,
    min_decimals: Option<usize>,
    max_decimals: Option<usize>,
    formatter: Option<Formatter<'a>>,
    parser: Option<Parser<'a>>,
}

impl<'a> Num<'a> {
    pub fn new<N: egui::emath::Numeric>(value: &'a mut N) -> Self {
        let integral = N::INTEGRAL;
        Num {
            get_set: Box::new(move |v: Option<f64>| {
                if let Some(v) = v {
                    *value = N::from_f64(v);
                }
                value.to_f64()
            }),
            integral,
            range: integral.then(|| (N::MIN.to_f64(), N::MAX.to_f64())),
            speed: 1.0,
            prefix: String::new(),
            suffix: String::new(),
            min_decimals: None,
            max_decimals: integral.then_some(0),
            formatter: None,
            parser: None,
        }
    }
    pub fn range<N: egui::emath::Numeric>(mut self, range: RangeInclusive<N>) -> Self {
        self.range = Some((range.start().to_f64(), range.end().to_f64()));
        self
    }
    pub fn speed(mut self, speed: impl Into<f64>) -> Self {
        self.speed = speed.into();
        self
    }
    pub fn prefix(mut self, prefix: impl ToString) -> Self {
        self.prefix = prefix.to_string();
        self
    }
    pub fn suffix(mut self, suffix: impl ToString) -> Self {
        self.suffix = suffix.to_string();
        self
    }
    pub fn min_decimals(mut self, d: usize) -> Self {
        self.min_decimals = Some(d);
        self
    }
    pub fn max_decimals(mut self, d: usize) -> Self {
        self.max_decimals = Some(d);
        self
    }
    pub fn fixed_decimals(self, d: usize) -> Self {
        self.min_decimals(d).max_decimals(d)
    }
    pub fn custom_formatter(mut self, f: impl 'a + Fn(f64, RangeInclusive<usize>) -> String) -> Self {
        self.formatter = Some(Box::new(f));
        self
    }
    pub fn custom_parser(mut self, p: impl 'a + Fn(&str) -> Option<f64>) -> Self {
        self.parser = Some(Box::new(p));
        self
    }
}

impl egui::Widget for Num<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let Num { mut get_set, integral, range, speed, prefix, suffix, min_decimals, max_decimals, formatter, parser } = self;
        let dpi = dpi();
        // A field in points inside a scope shows in the scope's unit.
        let shown = if integral || formatter.is_some() || parser.is_some() || unit_of_suffix(&suffix) != Some(Unit::Pt) { None } else { scope_unit().filter(|u| *u != Unit::Pt) };
        let k = shown.map(|u| u.pts(dpi)).unwrap_or(1.0);
        let mut dv = egui::DragValue::from_get_set(move |v: Option<f64>| get_set(v.map(|x| x * k)) / k);
        if let Some((lo, hi)) = range {
            dv = dv.range(lo / k..=hi / k);
        }
        dv = dv.speed(speed / k).prefix(prefix);
        if let Some(d) = min_decimals {
            dv = dv.min_decimals(d);
        }
        let max_d = match (shown, max_decimals) {
            (Some(u), d) => Some(decimals_in(u, d.unwrap_or(2))),
            (None, d) => d,
        };
        if let Some(d) = max_d {
            dv = dv.max_decimals(d);
        }
        let field_unit = shown.or_else(|| unit_of_suffix(&suffix));
        if field_unit == Some(Unit::FtIn) {
            // Feet and inches: the value is in inches, shown as 1′ 6″.
            let d = max_d.unwrap_or(2);
            dv = dv.custom_formatter(move |v, _| ft_in_text(v, d)).custom_parser(move |t| parse_length(t, Some(Unit::In), dpi).map(|pt| pt / 72.0));
            return ui.add(dv);
        }
        let sfx = match shown {
            Some(u) => format!(" {}", u.short()),
            None => suffix,
        };
        if let Some(f) = formatter {
            dv = dv.custom_formatter(f);
        }
        dv = match parser {
            Some(p) => dv.custom_parser(p),
            None => {
                let s = sfx.clone();
                dv.custom_parser(move |t| parse_field(t, &s, dpi))
            }
        };
        ui.add(dv.suffix(sfx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-6)
    }

    #[test]
    fn lengths_with_units() {
        let mm = 72.0 / 25.4;
        assert!(near(parse_length("5pc", None, 72.0), 60.0));
        assert!(near(parse_length("6pt", None, 72.0), 6.0));
        assert!(near(parse_length("5mm", None, 72.0), 5.0 * mm));
        assert!(near(parse_length("5 cm", None, 72.0), 50.0 * mm));
        assert!(near(parse_length("1p6", None, 72.0), 18.0));
        assert!(near(parse_length("2in", None, 72.0), 144.0));
        assert!(near(parse_length("2\"", None, 72.0), 144.0));
        assert!(near(parse_length("1' 6\"", None, 72.0), 18.0 * 72.0));
        assert!(near(parse_length("1′ 6″", None, 72.0), 18.0 * 72.0));
        assert!(near(parse_length("1ft 6in", None, 72.0), 18.0 * 72.0));
        assert!(near(parse_length("1m", None, 72.0), 1000.0 * mm));
        assert!(near(parse_length("3,5mm", None, 72.0), 3.5 * mm));
        assert!(near(parse_length("10px", None, 144.0), 5.0));
        assert!(near(parse_length("-2mm", None, 72.0), -2.0 * mm));
        assert!(near(parse_length("12", Some(Unit::Pt), 72.0), 12.0));
        assert!(near(parse_length("1c", None, 72.0), CICERO_PT));
        assert!(parse_length("abc", Some(Unit::Mm), 72.0).is_none());
        assert!(parse_length("5", None, 72.0).is_none());
    }

    #[test]
    fn fields_convert_to_their_unit() {
        // A field in millimetres takes picas; one in points takes millimetres.
        assert!(near(parse_field("1pc", " mm", 72.0), 12.0 * 25.4 / 72.0));
        assert!(near(parse_field("25.4mm", " pt", 72.0), 72.0));
        assert!(near(parse_field("45°", "°", 72.0), 45.0));
        assert!(near(parse_field("50 %", " %", 72.0), 50.0));
        assert!(near(parse_field("7", "", 72.0), 7.0));
        assert_eq!(ft_in_text(18.0, 2), "1′ 6″");
        assert_eq!(ft_in_text(4.5, 2), "0′ 4.5″");
    }
}
