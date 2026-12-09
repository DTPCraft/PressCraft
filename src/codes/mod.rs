//! Codes (the Code mode): barcodes and 2D codes made from data, as vector shapes. Each encoder
//! (linear.rs, qr.rs, datamatrix.rs, pdf417.rs, aztec.rs, maxicode.rs) turns text into a Symbol;
//! this module lists the kinds people pick from, keeps a code's settings in the document (a live
//! object, made again whenever its data or settings change) and draws a Symbol as one outline:
//! the object's fill paints its bars or modules, its background is the quiet zone.

pub mod aztec;
pub mod datamatrix;
pub mod linear;
pub mod maxicode;
pub mod pdf417;
pub mod qr;

use crate::model::Rgba;
use crate::text::FontDb;
use kurbo::{Affine, BezPath, Circle, Point, Rect, RoundedRect, Shape as _};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A code's modules, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Symbol {
    /// Bars left to right, one entry per module: true is a bar (dark). `text` is the line
    /// printed under it (human-readable), `guards` the module ranges (start, end) drawn longer
    /// (EAN and UPC guard bars), and `tall` (postal codes) whether each module's bar is full
    /// height (else half height, standing on the bottom).
    Linear { modules: Vec<bool>, text: String, guards: Vec<(usize, usize)>, tall: Option<Vec<bool>> },
    /// A grid of modules row by row, `row_h` times as tall as wide (PDF417's rows are 3).
    Matrix { w: usize, h: usize, dark: Vec<bool>, row_h: f64 },
    /// MaxiCode: 33 rows of 30 hexagons (odd rows shifted half a module right) and the
    /// bullseye in the middle.
    Hex { dark: Vec<bool> },
}

/// The kinds of code, grouped as the Code mode offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CodeKind {
    #[default]
    Qr,
    DataMatrix,
    Pdf417,
    Aztec,
    MaxiCode,
    Ean13,
    Ean8,
    UpcA,
    UpcE,
    Isbn,
    Itf14,
    Gs1_128,
    Code128,
    Code39,
    Code93,
    Codabar,
    Itf,
    Std2of5,
    Code11,
    Msi,
    Postnet,
    Planet,
    Pharmacode,
}

use CodeKind::*;

/// The groups of the kinds list.
pub const GROUPS: [(&str, &[CodeKind]); 4] = [
    ("Códigos 2D", &[Qr, DataMatrix, Pdf417, Aztec, MaxiCode]),
    ("Comercio (GS1)", &[Ean13, Ean8, UpcA, UpcE, Isbn, Itf14, Gs1_128]),
    ("Industria y logística", &[Code128, Code39, Code93, Codabar, Itf, Std2of5, Code11, Msi]),
    ("Correo y farmacia", &[Postnet, Planet, Pharmacode]),
];

impl CodeKind {
    pub fn name(self) -> &'static str {
        match self {
            Qr => "QR",
            DataMatrix => "Data Matrix",
            Pdf417 => "PDF417",
            Aztec => "Aztec",
            MaxiCode => "MaxiCode",
            Ean13 => "EAN-13",
            Ean8 => "EAN-8",
            UpcA => "UPC-A",
            UpcE => "UPC-E",
            Isbn => "ISBN",
            Itf14 => "ITF-14",
            Gs1_128 => "GS1-128",
            Code128 => "Code 128",
            Code39 => "Code 39",
            Code93 => "Code 93",
            Codabar => "Codabar",
            Itf => "ITF (2 de 5 intercalado)",
            Std2of5 => "2 de 5 estándar",
            Code11 => "Code 11",
            Msi => "MSI Plessey",
            Postnet => "POSTNET",
            Planet => "PLANET",
            Pharmacode => "Pharmacode",
        }
    }
    /// What it's for, in a line.
    pub fn about(self) -> &'static str {
        match self {
            Qr => "Enlaces, textos, contactos y redes Wi-Fi; lo leen los móviles.",
            DataMatrix => "Pequeño y robusto: piezas, envases, documentos.",
            Pdf417 => "Mucha información en filas: documentos de identidad, tarjetas de embarque.",
            Aztec => "Sin margen, se lee aunque esté dañado: billetes y entradas.",
            MaxiCode => "Paquetería: hexágonos alrededor de una diana.",
            Ean13 => "Productos en tiendas (12 dígitos y el de control).",
            Ean8 => "Productos pequeños (7 dígitos y el de control).",
            UpcA => "Productos en Norteamérica (11 dígitos y el de control).",
            UpcE => "UPC comprimido para envases pequeños.",
            Isbn => "Libros: el ISBN-13 como EAN-13.",
            Itf14 => "Cajas y embalajes de productos (13 dígitos y el de control).",
            Gs1_128 => "Logística con identificadores entre paréntesis: (01)…(17)…(10)…",
            Code128 => "Cualquier texto ASCII, compacto: envíos e inventario.",
            Code39 => "Letras mayúsculas, cifras y - . $ / + %; industria y defensa.",
            Code93 => "Como Code 39 pero más compacto.",
            Codabar => "Cifras y - $ : / . +, entre A, B, C o D: bibliotecas y laboratorios.",
            Itf => "Pares de cifras: cartón ondulado.",
            Std2of5 => "Solo cifras, en barras: industria y almacenes.",
            Code11 => "Cifras y guion: telecomunicaciones.",
            Msi => "Solo cifras: estanterías y almacenes.",
            Postnet => "Correo de EE. UU. (código postal): barras altas y bajas.",
            Planet => "Seguimiento de correo de EE. UU.",
            Pharmacode => "Envases farmacéuticos: un número de 3 a 131070.",
        }
    }
    /// Data it accepts, to start with.
    pub fn sample(self) -> &'static str {
        match self {
            Qr => "Hola desde PressCraft",
            DataMatrix => "PressCraft 2026",
            Pdf417 => "PressCraft: un código PDF417 vectorial y editable.",
            Aztec => "PressCraft Aztec 2026",
            MaxiCode => "PressCraft MaxiCode",
            Ean13 => "590123412345",
            Ean8 => "9638507",
            UpcA => "03600029145",
            UpcE => "123456",
            Isbn => "978-0-306-40615-7",
            Itf14 => "1540014128876",
            Gs1_128 => "(01)09501101530003(17)250101(10)AB12",
            Code128 => "PressCraft 2026",
            Code39 => "CODE 39",
            Code93 => "CODE 93",
            Codabar => "A40156B",
            Itf => "123456",
            Std2of5 => "123456",
            Code11 => "123-45",
            Msi => "1234567",
            Postnet => "12345",
            Planet => "12345678901",
            Pharmacode => "1234",
        }
    }
    pub fn is_2d(self) -> bool {
        matches!(self, Qr | DataMatrix | Pdf417 | Aztec | MaxiCode)
    }
    pub fn is_postal(self) -> bool {
        matches!(self, Postnet | Planet | Pharmacode)
    }
    /// A module's usual size for it (points).
    pub fn default_module(self) -> f64 {
        match self {
            Qr | Aztec => 3.0,
            DataMatrix => 3.0,
            Pdf417 => 1.2,
            MaxiCode => 2.6,
            Postnet | Planet => 1.6,
            Pharmacode => 1.5,
            _ => 1.0,
        }
    }
    /// Its bars' usual height (points).
    pub fn default_height(self) -> f64 {
        match self {
            Postnet | Planet => 9.0,
            Pharmacode => 24.0,
            Itf14 => 90.0,
            _ => 60.0,
        }
    }
}

/// What a 2D code's data is: plain text, or one of the forms phones understand.
pub const CONTENTS: [(&str, &[&str]); 8] = [
    ("Texto", &["Texto"]),
    ("Página web", &["Dirección"]),
    ("Correo electrónico", &["Para", "Asunto", "Mensaje"]),
    ("Teléfono", &["Número"]),
    ("SMS", &["Número", "Mensaje"]),
    ("Red Wi-Fi", &["Nombre de la red", "Contraseña", "Seguridad (WPA, WEP o ninguna)"]),
    ("Contacto (vCard)", &["Nombre", "Apellidos", "Empresa", "Teléfono", "Correo", "Web"]),
    ("Ubicación", &["Latitud", "Longitud"]),
];

/// The data a content form makes from its fields.
pub fn content_data(content: u8, f: &[String]) -> String {
    let g = |i: usize| f.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
    let esc = |s: String| {
        let mut o = String::new();
        for c in s.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                o.push('\\');
            }
            o.push(c);
        }
        o
    };
    let url_part = |s: String| s.replace('%', "%25").replace(' ', "%20").replace('&', "%26").replace('?', "%3F").replace('\n', "%0A");
    match content {
        1 => {
            let u = g(0);
            if u.is_empty() || u.contains("://") {
                u
            } else {
                format!("https://{u}")
            }
        }
        2 => {
            let mut s = format!("mailto:{}", g(0));
            let mut q = vec![];
            if !g(1).is_empty() {
                q.push(format!("subject={}", url_part(g(1))));
            }
            if !g(2).is_empty() {
                q.push(format!("body={}", url_part(g(2))));
            }
            if !q.is_empty() {
                s.push('?');
                s.push_str(&q.join("&"));
            }
            s
        }
        3 => format!("tel:{}", g(0).replace(' ', "")),
        4 => format!("SMSTO:{}:{}", g(0).replace(' ', ""), g(1)),
        5 => {
            let sec = g(2).to_uppercase();
            let t = if sec.starts_with("WEP") {
                "WEP"
            } else if sec.is_empty() || sec.starts_with("WPA") {
                "WPA"
            } else {
                "nopass"
            };
            format!("WIFI:T:{t};S:{};P:{};;", esc(g(0)), esc(g(1)))
        }
        6 => {
            let mut s = String::from("BEGIN:VCARD\nVERSION:3.0\n");
            s.push_str(&format!("N:{};{}\nFN:{} {}\n", g(1), g(0), g(0), g(1)));
            for (k, i) in [("ORG", 2), ("TEL", 3), ("EMAIL", 4), ("URL", 5)] {
                if !g(i).is_empty() {
                    s.push_str(&format!("{k}:{}\n", g(i)));
                }
            }
            s.push_str("END:VCARD");
            s
        }
        7 => format!("geo:{},{}", g(0).replace(',', "."), g(1).replace(',', ".")),
        _ => f.first().cloned().unwrap_or_default(),
    }
}

/// A code in the document: what it holds, how it's made and how it looks. Its outline is made
/// again (`built`) whenever any of it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Code {
    pub kind: CodeKind,
    /// What it encodes.
    pub data: String,
    /// For 2D codes: what the data is (an index of `CONTENTS`) and its fields as typed.
    pub content: u8,
    pub fields: Vec<String>,
    /// Error correction: QR's level (0 L, 1 M, 2 Q, 3 H), PDF417's (0..8), Aztec's (% of it).
    pub ecc: u8,
    /// PDF417's data columns (0: as fits).
    pub columns: usize,
    /// MaxiCode's mode (2 to 5).
    pub mode: u8,
    /// Data Matrix as a rectangle instead of a square.
    pub rect: bool,
    /// Code 39 and ITF: with their check character.
    pub check: bool,
    /// Code 39 and Code 93: any ASCII character (in pairs).
    pub full_ascii: bool,
    /// The narrowest bar or one module (points).
    pub module: f64,
    /// The bars' height (points; barcodes).
    pub height: f64,
    /// The data printed under the bars.
    pub text: bool,
    /// The margin readers need round it (quiet zone).
    pub quiet: bool,
    /// The background under it and its margin (no opacity: none).
    pub bg: Rgba,
    /// 2D modules: 0 squares, 1 dots, 2 rounded squares.
    pub dots: u8,
    /// QR's three corner squares: 0 square, 1 rounded, 2 round.
    pub eyes: u8,
    #[serde(skip)]
    pub built: Option<Arc<CodeBuilt>>,
}

impl Default for Code {
    fn default() -> Self {
        Code::new(Qr)
    }
}

/// A code's outline as made: its own units, (0, 0) at the top left of its margin.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeBuilt {
    pub path: BezPath,
    pub w: f64,
    pub h: f64,
    /// Why the data can't be made into this kind of code (the outline is then a placeholder).
    pub error: Option<String>,
}

impl Code {
    pub fn new(kind: CodeKind) -> Code {
        Code {
            kind,
            data: kind.sample().to_string(),
            content: 0,
            fields: vec![kind.sample().to_string()],
            ecc: match kind {
                Qr => 1,
                Pdf417 => 2,
                Aztec => 23,
                _ => 0,
            },
            columns: 0,
            mode: 4,
            rect: false,
            check: false,
            full_ascii: false,
            module: kind.default_module(),
            height: kind.default_height(),
            text: !kind.is_2d() && !kind.is_postal(),
            quiet: true,
            bg: Rgba::WHITE,
            dots: 0,
            eyes: 0,
            built: None,
        }
    }

    /// Another kind, keeping the data when the new kind can take it.
    pub fn with_kind(&self, kind: CodeKind) -> Code {
        let mut c = Code::new(kind);
        c.bg = self.bg;
        c.quiet = self.quiet;
        if kind.is_2d() && self.kind.is_2d() {
            c.data = self.data.clone();
            c.content = self.content;
            c.fields = self.fields.clone();
            c.dots = self.dots;
            c.eyes = self.eyes;
        } else {
            let mut probe = c.clone();
            probe.data = self.data.clone();
            if probe.symbol().is_ok() {
                c.data = self.data.clone();
                c.fields = vec![self.data.clone()];
            }
        }
        c
    }

    /// The modules of its data, or why there are none.
    pub fn symbol(&self) -> Result<Symbol, String> {
        let d = self.data.as_str();
        match self.kind {
            Qr => qr::qr(d, [qr::QrEcc::L, qr::QrEcc::M, qr::QrEcc::Q, qr::QrEcc::H][usize::from(self.ecc.min(3))], 1),
            DataMatrix => datamatrix::datamatrix(d, self.rect, false),
            Pdf417 => pdf417::pdf417(d, self.columns, self.ecc.min(8)),
            Aztec => aztec::aztec(d, self.ecc.clamp(5, 90)),
            MaxiCode => maxicode::maxicode(d, self.mode.clamp(2, 5)),
            Ean13 => linear::ean13(d),
            Ean8 => linear::ean8(d),
            UpcA => linear::upca(d),
            UpcE => linear::upce(d),
            Isbn => linear::isbn13(d),
            Itf14 => linear::itf14(d),
            Gs1_128 => linear::code128(d, true),
            Code128 => linear::code128(d, false),
            Code39 => linear::code39(d, self.check, self.full_ascii),
            Code93 => linear::code93(d, self.full_ascii),
            Codabar => linear::codabar(d),
            Itf => linear::itf(d, self.check),
            Std2of5 => linear::standard2of5(d),
            Code11 => linear::code11(d),
            Msi => linear::msi(d),
            Postnet => linear::postnet(d),
            Planet => linear::planet(d),
            Pharmacode => linear::pharmacode(d),
        }
    }

    /// Makes its outline again when it changed (returns whether it did).
    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built.is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }

    /// Its outline as it is now (made now when it changed).
    pub fn outline(&self, fonts: &FontDb) -> Arc<CodeBuilt> {
        match &self.built {
            Some(b) => b.clone(),
            None => Arc::new(self.build(fonts)),
        }
    }

    /// Its box, margin included (its own units).
    pub fn bounds(&self) -> Rect {
        match &self.built {
            Some(b) => Rect::new(0.0, 0.0, b.w.max(1.0), b.h.max(1.0)),
            None => {
                let s = if self.kind.is_2d() { self.module * 25.0 } else { self.module * 100.0 };
                Rect::new(0.0, 0.0, s, if self.kind.is_2d() { s } else { self.height })
            }
        }
    }

    pub fn build(&self, fonts: &FontDb) -> CodeBuilt {
        let m = self.module.clamp(0.05, 100.0);
        match self.symbol() {
            Ok(Symbol::Linear { modules, text, guards, tall }) => self.build_linear(fonts, m, &modules, &text, &guards, tall.as_deref()),
            Ok(Symbol::Matrix { w, h, dark, row_h }) => self.build_matrix(m, w, h, &dark, row_h),
            Ok(Symbol::Hex { dark }) => self.build_hex(m, &dark),
            Err(e) => {
                // A placeholder the size it would be: a frame with a cross.
                let r = self.bounds();
                let t = (r.width().min(r.height()) * 0.02).max(0.5);
                let mut p = ring(r, r.inset(-t), 0.0);
                for (a, b) in [(Point::new(r.x0, r.y0), Point::new(r.x1, r.y1)), (Point::new(r.x1, r.y0), Point::new(r.x0, r.y1))] {
                    let v = (b - a).normalize();
                    let n = kurbo::Vec2::new(-v.y, v.x) * (t / 2.0);
                    p.move_to(a + n);
                    p.line_to(b + n);
                    p.line_to(b - n);
                    p.line_to(a - n);
                    p.close_path();
                }
                CodeBuilt { path: p, w: r.width(), h: r.height(), error: Some(e) }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_linear(&self, fonts: &FontDb, m: f64, modules: &[bool], text: &str, guards: &[(usize, usize)], tall: Option<&[bool]>) -> CodeBuilt {
        let n = modules.len();
        let postal = tall.is_some();
        let size = (m * 10.0).max(5.0);
        let face = fonts.face(&crate::text::sans_family(fonts), "Regular");
        let digits = self.text && !text.is_empty() && !postal;
        // Room for the digits that go outside the bars (EAN-13, UPC-A, UPC-E).
        let lead = matches!(self.kind, Ean13 | Isbn | UpcA | UpcE);
        let trail = matches!(self.kind, UpcA | UpcE);
        let (ql, qr) = if !self.quiet {
            (if digits && lead { size * 0.8 } else { 0.0 }, if digits && trail { size * 0.8 } else { 0.0 })
        } else if postal {
            (m * 4.0, m * 4.0)
        } else if matches!(self.kind, Ean13 | Isbn | UpcA | UpcE | Ean8) {
            (m * 11.0, m * 7.0)
        } else {
            (m * 10.0, m * 10.0)
        };
        let qv = if self.quiet { m * if postal { 3.0 } else { 4.0 } } else { 0.0 };
        let bar_h = self.height.max(m);
        let ean_like = digits && !guards.is_empty();
        let guard_extra = if ean_like { size * 0.55 } else { 0.0 };
        let mut p = BezPath::new();
        let mut i = 0;
        while i < n {
            if !modules[i] {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < n && modules[j] && (tall.is_none() || j == i) {
                j += 1;
            }
            let long = guards.iter().any(|(a, b)| i >= *a && i < *b);
            let (y0, y1) = match tall {
                Some(t) if !t.get(i).copied().unwrap_or(true) => (qv + bar_h * 0.5, qv + bar_h),
                _ => (qv, qv + bar_h + if long { guard_extra } else { 0.0 }),
            };
            p.extend(Rect::new(ql + i as f64 * m, y0, ql + j as f64 * m, y1).to_path(0.1));
            i = j;
        }
        let w = ql + n as f64 * m + qr;
        let mut h = qv + bar_h + qv;
        if let (true, Some(face)) = (digits, face) {
            let base = qv + bar_h + size * 0.95;
            let put = |p: &mut BezPath, s: &str, cx: f64, size: f64| {
                let adv: f64 = face.shape(s).iter().map(|g| g.adv).sum::<f64>() * size;
                p.extend(text_outline(&face, s, size, Affine::translate((cx - adv / 2.0, base))));
            };
            let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
            let spread = |p: &mut BezPath, cs: &[char], a: usize, b: usize| {
                let k = cs.len().max(1) as f64;
                let span = (b - a) as f64 * m;
                for (t, c) in cs.iter().enumerate() {
                    put(p, &c.to_string(), ql + a as f64 * m + span * (t as f64 + 0.5) / k, size);
                }
            };
            match (self.kind, chars.len()) {
                (Ean13 | Isbn, 13) => {
                    put(&mut p, &chars[0].to_string(), ql - size * 0.45, size);
                    spread(&mut p, &chars[1..7], 3, 45);
                    spread(&mut p, &chars[7..13], 50, 92);
                }
                (Ean8, 8) => {
                    spread(&mut p, &chars[0..4], 3, 31);
                    spread(&mut p, &chars[4..8], 36, 64);
                }
                (UpcA, 12) => {
                    put(&mut p, &chars[0].to_string(), ql - size * 0.45, size * 0.8);
                    spread(&mut p, &chars[1..6], 10, 45);
                    spread(&mut p, &chars[6..11], 50, 85);
                    put(&mut p, &chars[11].to_string(), ql + n as f64 * m + size * 0.45, size * 0.8);
                }
                (UpcE, 8) => {
                    put(&mut p, &chars[0].to_string(), ql - size * 0.45, size * 0.8);
                    spread(&mut p, &chars[1..7], 3, 45);
                    put(&mut p, &chars[7].to_string(), ql + n as f64 * m + size * 0.45, size * 0.8);
                }
                _ => put(&mut p, text, ql + n as f64 * m / 2.0, size),
            }
            h = h.max(base + size * 0.3 + qv * 0.5);
        }
        CodeBuilt { path: p, w, h, error: None }
    }

    fn build_matrix(&self, m: f64, w: usize, h: usize, dark: &[bool], row_h: f64) -> CodeBuilt {
        let quiet = if !self.quiet {
            0.0
        } else {
            match self.kind {
                Qr => 4.0,
                Pdf417 => 2.0,
                _ => 1.0,
            }
        };
        let mh = m * row_h.max(0.1);
        let (ox, oy) = (quiet * m, quiet * m);
        let at = |x: usize, y: usize| dark.get(y * w + x).copied().unwrap_or(false);
        // QR's three corner squares, drawn apart when they get their own look.
        let eyes = self.kind == Qr && w >= 21 && (self.eyes != 0 || self.dots != 0);
        let in_eye = |x: usize, y: usize| eyes && ((x < 7 && y < 7) || (x >= w - 7 && y < 7) || (x < 7 && y >= h - 7));
        let square = (row_h - 1.0).abs() < 1e-9;
        let mut p = BezPath::new();
        for y in 0..h {
            if self.dots == 0 || !square {
                let mut x = 0;
                while x < w {
                    if !at(x, y) || in_eye(x, y) {
                        x += 1;
                        continue;
                    }
                    let mut e = x;
                    while e < w && at(e, y) && !in_eye(e, y) {
                        e += 1;
                    }
                    p.extend(Rect::new(ox + x as f64 * m, oy + y as f64 * mh, ox + e as f64 * m, oy + (y + 1) as f64 * mh).to_path(0.1));
                    x = e;
                }
            } else {
                for x in 0..w {
                    if !at(x, y) || in_eye(x, y) {
                        continue;
                    }
                    let c = Point::new(ox + (x as f64 + 0.5) * m, oy + (y as f64 + 0.5) * m);
                    if self.dots == 1 {
                        p.extend(Circle::new(c, m * 0.46).to_path(0.01));
                    } else {
                        p.extend(RoundedRect::from_rect(Rect::from_center_size(c, (m * 0.94, m * 0.94)), m * 0.28).to_path(0.01));
                    }
                }
            }
        }
        if eyes {
            for (ex, ey) in [(0usize, 0usize), (w - 7, 0), (0, h - 7)] {
                let r = Rect::new(ox + ex as f64 * m, oy + ey as f64 * m, ox + (ex + 7) as f64 * m, oy + (ey + 7) as f64 * m);
                let inner = r.inset(-m);
                let dot = r.inset(-2.0 * m);
                let (ro, rd) = match self.eyes {
                    1 => (m * 1.6, m * 0.9),
                    2 => (m * 3.5, m * 1.5),
                    _ => (0.0, 0.0),
                };
                p.extend(ring(r, inner, ro));
                p.extend(RoundedRect::from_rect(dot, rd).to_path(0.01));
            }
        }
        let wt = 2.0 * ox + w as f64 * m;
        let ht = 2.0 * oy + h as f64 * mh;
        CodeBuilt { path: p, w: wt, h: ht, error: None }
    }

    fn build_hex(&self, m: f64, dark: &[bool]) -> CodeBuilt {
        // Pointy-topped hexagons: rows a module's √3/2 apart, odd rows half a module right.
        let q = if self.quiet { m } else { 0.0 };
        let hex_h = m * 2.0 / 3f64.sqrt();
        let pitch = m * 3f64.sqrt() / 2.0;
        let mut p = BezPath::new();
        for r in 0..33usize {
            for c in 0..30usize {
                if r % 2 == 1 && c == 29 {
                    continue;
                }
                if !dark.get(r * 30 + c).copied().unwrap_or(false) {
                    continue;
                }
                let cx = q + (c as f64 + 0.5 + if r % 2 == 1 { 0.5 } else { 0.0 }) * m;
                let cy = q + hex_h / 2.0 + r as f64 * pitch;
                let (hw, hh) = (m * 0.46, hex_h * 0.46);
                p.move_to((cx, cy - hh));
                p.line_to((cx + hw, cy - hh / 2.0));
                p.line_to((cx + hw, cy + hh / 2.0));
                p.line_to((cx, cy + hh));
                p.line_to((cx - hw, cy + hh / 2.0));
                p.line_to((cx - hw, cy - hh / 2.0));
                p.close_path();
            }
        }
        // The bullseye: three dark rings round a light centre.
        let centre = Point::new(q + 15.0 * m, q + hex_h / 2.0 + 16.0 * pitch);
        let radii = [0.553, 1.279, 2.016, 2.742, 3.468, 4.195];
        for k in 0..3 {
            let (r0, r1) = (radii[2 * k] * m, radii[2 * k + 1] * m);
            p.extend(Circle::new(centre, r1).to_path(0.01));
            p.extend(Circle::new(centre, r0).to_path(0.01).reverse_subpaths());
        }
        let w = 2.0 * q + 30.5 * m;
        let h = 2.0 * q + hex_h + 32.0 * pitch;
        CodeBuilt { path: p, w, h, error: None }
    }
}

/// A frame between two rectangles (the inner one a hole whatever the fill rule), corners rounded
/// by `r` outside (and as much less inside).
fn ring(outer: Rect, inner: Rect, r: f64) -> BezPath {
    let t = (inner.x0 - outer.x0).max(0.0);
    let mut p = RoundedRect::from_rect(outer, r).to_path(0.01);
    p.extend(RoundedRect::from_rect(inner, (r - t).max(0.0)).to_path(0.01).reverse_subpaths());
    p
}

/// A line of text as outlines, its baseline's start at (0, 0) of `at`.
fn text_outline(face: &crate::text::FontData, s: &str, size: f64, at: Affine) -> BezPath {
    let mut out = BezPath::new();
    let mut x = 0.0;
    for g in face.shape(s).iter() {
        if let Some(gp) = face.glyph_path(g.gid) {
            let mut b = crate::strokes::skia_to_bez(&gp);
            b.apply_affine(at * Affine::translate((x + g.dx * size, -g.dy * size)) * Affine::scale(size));
            out.extend(b);
        }
        x += g.adv * size;
    }
    out
}

/// Makes again every code of the document that changed.
pub fn rebuild_doc(doc: &mut crate::model::Document, fonts: &FontDb) -> bool {
    let mut changed = false;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let crate::model::Kind::Shape(s) = &mut n.kind {
                        match &mut s.geom {
                            crate::model::Geom::Code(c) => changed |= c.rebuild(fonts),
                            crate::model::Geom::Math(f) => changed |= f.rebuild(fonts),
                            _ => {}
                        }
                    }
                });
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_makes_its_sample() {
        let fonts = FontDb::quick();
        for (_, kinds) in GROUPS {
            for k in kinds.iter().copied() {
                let c = Code::new(k);
                let b = c.build(&fonts);
                assert!(b.error.is_none(), "{}: {:?}", k.name(), b.error);
                assert!(!b.path.elements().is_empty() && b.w > 0.0 && b.h > 0.0, "{}", k.name());
            }
        }
        let mut bad = Code::new(Ean13);
        bad.data = "ABC".into();
        assert!(bad.build(&fonts).error.is_some());
        assert!(content_data(5, &["Casa".into(), "clave;1".into(), String::new()]).starts_with("WIFI:T:WPA;S:Casa;P:clave\\;1;;"));
    }
}
