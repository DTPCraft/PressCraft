//! Corel Presentation Exchange (CMX), every page in one file.
//!
//! A RIFF file (`RIFF … CMX1`) laid out as CorelDRAW writes it: the `cont` header (format,
//! precision, units, offsets of the index, info and preview), the preview (`DISP`), one `page`
//! chunk a page holding drawing instructions (BeginPage, BeginLayer, BeginGroup, PolyCurve,
//! DrawImage, End…), each page's reference list (`rlst`), the description tables the instructions
//! refer to by number (outlines `rotl`, line styles `rott`, pens `rpen`, dash patterns `rdot`,
//! arrow heads `rota`, colours `rclr`, screens `rscr`), the pictures (`LIST imag`), the index
//! (`LIST indx`: layers `ixlr`, master layer table `ixtl`, embedded files `ixef`, pages `ixpg`,
//! the master index `ixmr`) and `LIST INFO`.
//!
//! 32-bit precision (CMX 2.0, CorelDRAW 6 and later): coordinates in 1/254000 inch and tagged
//! records; 16-bit (CMX 1.0): thousandths of an inch (pages up to 65 inches) and plain records.
//! y goes up from the page centre; instructions are in drawing order (bottom first).
//!
//! The page's objects come from the same model as CDR (`cdr::corel_page`): curves with solid
//! fills, two-colour linear and radial fountain fills where they match the gradient (else bands),
//! outlines with width, caps, joins and dash patterns, upright pictures (24-bit RGB), layers.

use super::cdr::{corel_nodes, corel_page, disp, thumbnail, CColor, CFill, CLine, CObj, CPage};
use super::*;
use std::collections::HashMap;

/// Numbered descriptions (1-based), shared by every page.
#[derive(Default)]
struct Tables {
    colors: Vec<CColor>,
    pens: Vec<i32>,
    styles: Vec<(u8, u8)>,
    dashes: Vec<Vec<u16>>,
    outlines: Vec<[u16; 6]>,
    images: Vec<Arc<image::RgbaImage>>,
    image_ids: HashMap<usize, u16>,
}

fn find_or_add<T: PartialEq + Clone>(v: &mut Vec<T>, x: &T) -> u16 {
    match v.iter().position(|y| y == x) {
        Some(i) => i as u16 + 1,
        None => {
            v.push(x.clone());
            v.len() as u16
        }
    }
}

impl Tables {
    fn color(&mut self, c: CColor) -> u16 {
        find_or_add(&mut self.colors, &c)
    }

    /// An outline's number: its line style, screen, colour, arrow heads, pen and dashes.
    fn outline(&mut self, l: &CLine, units: f64) -> u16 {
        let style = (
            if l.dash.is_empty() { 0x02 } else { 0x04 },
            (match l.cap {
                Cap::Butt => 0,
                Cap::Round => 1,
                Cap::Square => 2,
            }) | (match l.join {
                Join::Miter => 0,
                Join::Round => 1,
                Join::Bevel => 2,
            }) << 4,
        );
        let style = find_or_add(&mut self.styles, &style);
        let color = self.color(l.color);
        let pen = find_or_add(&mut self.pens, &((l.width * units).round().max(1.0) as i32));
        let dash = find_or_add(&mut self.dashes, &l.dash);
        find_or_add(&mut self.outlines, &[style, 1, color, 1, pen, dash])
    }

    fn image(&mut self, px: &Arc<image::RgbaImage>) -> u16 {
        let key = Arc::as_ptr(px) as usize;
        if let Some(i) = self.image_ids.get(&key) {
            return *i;
        }
        self.images.push(px.clone());
        let i = self.images.len() as u16;
        self.image_ids.insert(key, i);
        i
    }
}

/// How numbers are written: 32-bit tagged records or 16-bit plain ones.
#[derive(Clone, Copy)]
struct Fmt {
    wide: bool,
    /// Units a point.
    units: f64,
    w: f64,
    h: f64,
}

impl Fmt {
    fn coord(&self, o: &mut Vec<u8>, v: f64) {
        if self.wide {
            put_i32(o, v.round().clamp(-2.0e9, 2.0e9) as i32);
        } else {
            o.extend_from_slice(&(v.round().clamp(-32767.0, 32767.0) as i16).to_le_bytes());
        }
    }

    /// A page point in CMX units (y up from the page centre).
    fn pt(&self, p: Point) -> (i32, i32) {
        let lim = if self.wide { 2.0e9 } else { 32767.0 };
        (((p.x - self.w / 2.0) * self.units).round().clamp(-lim, lim) as i32, ((self.h / 2.0 - p.y) * self.units).round().clamp(-lim, lim) as i32)
    }

    /// A page rectangle as left, top, right, bottom.
    fn rect(&self, o: &mut Vec<u8>, r: Rect) {
        let (a, b) = (self.pt(Point::new(r.x0, r.y0)), self.pt(Point::new(r.x1, r.y1)));
        for v in [a.0, a.1, b.0, b.1] {
            self.coord(o, v as f64);
        }
    }

    /// A tagged record (32-bit) or just its data (16-bit).
    fn tag(&self, o: &mut Vec<u8>, id: u8, data: &[u8]) {
        if self.wide {
            o.push(id);
            put_u16(o, (data.len() + 3) as u16);
        }
        o.extend_from_slice(data);
    }

    fn end(&self, o: &mut Vec<u8>) {
        if self.wide {
            o.push(0xff);
        }
    }
}
/// The halftone screen angle CorelDRAW gives outlines: 45° in millionths.
const SCREEN_ANGLE: [u8; 4] = [0x40, 0xa5, 0xae, 0x02];

/// An instruction: its size (32-bit after -1 when long), code and body, padded to an even size.
fn instr(o: &mut Vec<u8>, code: i16, body: &[u8]) {
    let pad = body.len() % 2;
    let len = 4 + body.len() + pad;
    if len <= 0x7fff {
        o.extend_from_slice(&(len as i16).to_le_bytes());
    } else {
        o.extend_from_slice(&(-1i16).to_le_bytes());
        put_i32(o, (len + 4) as i32);
    }
    o.extend_from_slice(&code.to_le_bytes());
    o.extend_from_slice(body);
    if pad == 1 {
        o.push(0);
    }
}

/// An angle in the unit of the precision: millionths of a degree (32-bit) or tenths (16-bit),
/// nudged up so that readers that go through radians and truncate to whole degrees keep a whole
/// angle whole.
fn angle(f: &Fmt, o: &mut Vec<u8>, deg: f64) {
    let a = deg.rem_euclid(360.0);
    if f.wide {
        put_i32(o, (a * 1.0e6).round() as i32 + 1);
    } else {
        let mut t = (a * 10.0).round() as i32 % 3600;
        if t % 10 == 0 {
            t += 1;
        }
        o.extend_from_slice(&(t as i16).to_le_bytes());
    }
}

/// The rendering attributes: which of fill and outline there are, and each.
fn render_attr(f: &Fmt, t: &mut Tables, fill: Option<&CFill>, line: Option<&CLine>) -> Vec<u8> {
    let mut a = vec![(fill.is_some() as u8) | (line.is_some() as u8) << 1];
    if let Some(fill) = fill {
        let mut spec = vec![];
        match fill {
            CFill::Solid(c) => {
                put_u16(&mut spec, 1);
                let mut u = vec![];
                put_u16(&mut u, t.color(*c));
                put_u16(&mut u, 1); // screen
                f.tag(&mut spec, 1, &u);
            }
            CFill::Fountain(g) => {
                put_u16(&mut spec, 2);
                let mut b = vec![];
                put_u16(&mut b, if g.radial { 2 } else { 1 });
                put_u16(&mut b, 1); // screen
                put_u16(&mut b, g.edge);
                angle(f, &mut b, g.angle);
                if !f.wide {
                    b.extend_from_slice(&[0, 0]);
                }
                f.coord(&mut b, 0.0); // centre offsets
                f.coord(&mut b, 0.0);
                put_u16(&mut b, 0); // steps
                put_u16(&mut b, 0); // two colours
                let mut colors = vec![];
                put_u16(&mut colors, 2);
                for (c, at) in [(g.from, 0u16), (g.to, 100)] {
                    put_u16(&mut colors, t.color(c));
                    put_u16(&mut colors, at);
                }
                if f.wide {
                    put_u16(&mut b, 0); // rate
                    put_u16(&mut b, 0);
                    f.tag(&mut spec, 1, &b);
                    f.tag(&mut spec, 2, &colors);
                } else {
                    spec.extend_from_slice(&b);
                    spec.extend_from_slice(&colors);
                }
            }
        }
        f.end(&mut spec);
        f.tag(&mut a, 1, &spec);
        f.end(&mut a);
    }
    if let Some(l) = line {
        let mut s = vec![];
        put_u16(&mut s, t.outline(l, f.units));
        f.tag(&mut a, 1, &s);
        if f.wide {
            f.tag(&mut a, 2, &[0; 4]);
            f.tag(&mut a, 4, &SCREEN_ANGLE);
        }
        f.end(&mut a);
    }
    a
}

/// A layer name as the 8-bit text CMX keeps (Latin-1; others as '?').
fn latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect()
}

fn name8(o: &mut Vec<u8>, s: &str) {
    let b = latin1(s);
    put_u16(o, b.len() as u16);
    o.extend_from_slice(&b);
}

/// Writes one page's instructions; the count of instructions written.
struct PageOut<'a> {
    o: &'a mut Vec<u8>,
    f: Fmt,
    t: &'a mut Tables,
    count: u32,
}

impl PageOut<'_> {
    fn instr(&mut self, code: i16, body: &[u8]) {
        instr(self.o, code, body);
        self.count += 1;
    }

    fn object(&mut self, obj: &CObj) {
        let f = self.f;
        match obj {
            CObj::Curve { path, fill, line } => {
                let (pts, types) = corel_nodes(path, &|p| f.pt(p));
                // (corel_page keeps curves small enough for a tag's 16-bit length.)
                if pts.len() < 2 || pts.len() > 0xffff || (f.wide && 5 + 9 * pts.len() > 0xffff) {
                    return;
                }
                let mut body = vec![];
                let attr = render_attr(&f, self.t, fill.as_ref(), line.as_ref());
                f.tag(&mut body, 1, &attr);
                let mut pl = vec![];
                put_u16(&mut pl, pts.len() as u16);
                for (x, y) in &pts {
                    f.coord(&mut pl, *x as f64);
                    f.coord(&mut pl, *y as f64);
                }
                pl.extend_from_slice(&types);
                f.tag(&mut body, 2, &pl);
                let mut bb = vec![];
                f.rect(&mut bb, path.bounding_box());
                f.tag(&mut body, 3, &bb);
                f.end(&mut body);
                self.instr(67, &body);
            }
            CObj::Bitmap { px, rect } => {
                // An invisible frame first: readers that draw pictures with the style of the last
                // path (libcdr) would otherwise give the picture the outline drawn before it.
                self.object(&CObj::Curve { path: rect.to_path(0.1), fill: None, line: None });
                let id = self.t.image(px);
                let mut body = vec![];
                f.tag(&mut body, 1, &[0]);
                let mut spec = vec![];
                f.rect(&mut spec, *rect);
                f.rect(&mut spec, *rect);
                put_u16(&mut spec, 1); // identity matrix
                put_u16(&mut spec, 1); // image type
                put_u16(&mut spec, id);
                f.tag(&mut body, 2, &spec);
                f.end(&mut body);
                self.instr(69, &body);
            }
            CObj::Group(items) => {
                let start = self.o.len();
                let count0 = self.count;
                let bb = items.iter().filter_map(|it| obj_box(it)).reduce(|a, b| a.union(b)).unwrap_or_default();
                let mut spec = vec![];
                f.rect(&mut spec, bb);
                put_u16(&mut spec, 0); // groups inside
                put_u32(&mut spec, 0); // instructions (filled in below)
                put_u32(&mut spec, 0); // where the group ends
                let mut body = vec![];
                f.tag(&mut body, 1, &spec);
                f.end(&mut body);
                // Where the counts go: after the size, code, tag header and the box.
                let at = start + 4 + if f.wide { 3 } else { 0 } + if f.wide { 16 } else { 8 } + 2;
                self.instr(13, &body);
                for it in items {
                    self.object(it);
                }
                let end = self.o.len() as u32;
                self.instr(14, &[]);
                let n = self.count - count0;
                self.o[at..at + 4].copy_from_slice(&n.to_le_bytes());
                self.o[at + 4..at + 8].copy_from_slice(&end.to_le_bytes());
            }
        }
    }
}

/// The page area an object covers.
fn obj_box(obj: &CObj) -> Option<Rect> {
    match obj {
        CObj::Curve { path, line, .. } => {
            let g = line.as_ref().map_or(0.0, |l| l.width / 2.0);
            Some(path.bounding_box().inflate(g, g))
        }
        CObj::Bitmap { rect, .. } => Some(*rect),
        CObj::Group(v) => v.iter().filter_map(obj_box).reduce(|a, b| a.union(b)),
    }
}
fn chunk(o: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) -> u32 {
    let at = o.len() as u32;
    o.extend_from_slice(id);
    put_u32(o, data.len() as u32);
    o.extend_from_slice(data);
    if data.len() % 2 == 1 {
        o.push(0);
    }
    at
}

/// A table chunk: the count, then each record (tagged when 32-bit).
fn table(o: &mut Vec<u8>, f: &Fmt, id: &[u8; 4], records: &[Vec<u8>]) -> u32 {
    let mut d = vec![];
    put_u16(&mut d, records.len() as u16);
    for r in records {
        f.tag(&mut d, 1, r);
        f.end(&mut d);
    }
    chunk(o, id, &d)
}

/// What the index needs of a written page.
struct PageInfo {
    page: u32,
    /// Each layer's number, name and the offset of its BeginLayer.
    layers: Vec<(u16, String, u32)>,
}

/// One page's `page` chunk.
fn write_page(o: &mut Vec<u8>, f: Fmt, t: &mut Tables, p: &CPage, number: u16) -> (PageInfo, u32) {
    let at = o.len();
    o.extend_from_slice(b"page");
    put_u32(o, 0);
    let mut out = PageOut { o, f, t, count: 0 };
    // BeginPage.
    let mut spec = vec![];
    put_u16(&mut spec, number);
    put_u32(&mut spec, 0); // flags
    f.rect(&mut spec, Rect::new(0.0, 0.0, p.w, p.h));
    put_u32(&mut spec, 0); // where the page ends (filled in below)
    put_u16(&mut spec, p.layers.len() as u16);
    put_u32(&mut spec, 0); // instructions (filled in below)
    let mut body = vec![];
    f.tag(&mut body, 1, &spec);
    f.tag(&mut body, 2, &[1, 0]); // identity matrix
    if f.wide {
        f.tag(&mut body, 3, &[0]); // mapping mode
        let mut size = vec![];
        put_i32(&mut size, (p.w * f.units).round() as i32);
        put_i32(&mut size, (p.h * f.units).round() as i32);
        f.tag(&mut body, 4, &size);
    } else {
        body.extend_from_slice(&[0, 0]);
    }
    f.end(&mut body);
    let head = out.o.len();
    let (end_at, count_at) = {
        let s = head + 4 + if f.wide { 3 } else { 0 } + 2 + 4 + if f.wide { 16 } else { 8 };
        (s, s + 4 + 2)
    };
    out.instr(9, &body);
    let mut info = PageInfo { page: at as u32, layers: vec![] };
    for (li, layer) in p.layers.iter().enumerate() {
        let num = li as u16 + 1;
        let begin = out.o.len();
        let count0 = out.count;
        let mut spec = vec![];
        put_u16(&mut spec, number);
        put_u16(&mut spec, num);
        put_u32(&mut spec, 0); // flags
        put_u32(&mut spec, 0); // instructions (filled in below)
        name8(&mut spec, &layer.name);
        let mut body = vec![];
        f.tag(&mut body, 1, &spec);
        f.tag(&mut body, 2, &[1, 0]);
        if f.wide {
            f.tag(&mut body, 3, &[0]);
            let units: Vec<u16> = layer.name.encode_utf16().collect();
            let mut wide_name = vec![];
            put_u32(&mut wide_name, units.len() as u32);
            for u in units {
                put_u16(&mut wide_name, u);
            }
            f.tag(&mut body, 4, &wide_name);
        } else {
            body.push(0);
        }
        f.end(&mut body);
        out.instr(11, &body);
        for obj in &layer.objs {
            out.object(obj);
        }
        out.instr(12, &[]);
        let n = out.count - count0;
        let tally_at = begin + 4 + if f.wide { 3 } else { 0 } + 8;
        out.o[tally_at..tally_at + 4].copy_from_slice(&n.to_le_bytes());
        info.layers.push((num, layer.name.clone(), begin as u32));
    }
    let end = out.o.len() as u32;
    out.instr(10, &[]);
    let count = out.count;
    o[end_at..end_at + 4].copy_from_slice(&end.to_le_bytes());
    o[count_at..count_at + 4].copy_from_slice(&count.to_le_bytes());
    let len = (o.len() - at - 8) as u32;
    o[at + 4..at + 8].copy_from_slice(&len.to_le_bytes());
    if len % 2 == 1 {
        o.push(0);
    }
    (info, count)
}

/// A picture as CMX keeps it: `LIST imag` with its `info` and its `data` (an RImage: 24-bit,
/// rows bottom up, B G R).
fn image_list(o: &mut Vec<u8>, f: &Fmt, px: &image::RgbaImage) -> u32 {
    let (_, bits) = dib24(px);
    let (w, h) = (px.width(), px.height());
    let mut ri = vec![];
    ri.extend_from_slice(b"RI");
    put_u32(&mut ri, (2 + 12 + 64 + bits.len()) as u32);
    put_u32(&mut ri, 0);
    put_u32(&mut ri, 78);
    for v in [1, 1, w, h, 1, 24, (w * 3 + 3) & !3, bits.len() as u32] {
        put_u32(&mut ri, v);
    }
    ri.extend_from_slice(&[0; 16]);
    put_u32(&mut ri, 64);
    ri.extend_from_slice(&[0; 12]);
    ri.extend_from_slice(&bits);
    let mut info = vec![];
    let mut spec = vec![];
    put_u16(&mut spec, 0x10); // an RImage
    put_u16(&mut spec, 0); // not compressed
    put_u32(&mut spec, ri.len() as u32);
    put_u32(&mut spec, ri.len() as u32);
    f.tag(&mut info, 1, &spec);
    f.end(&mut info);
    let mut data = vec![];
    if f.wide {
        // The image data's tag has a 32-bit length.
        data.push(2);
        put_u32(&mut data, (ri.len() + 5) as u32);
        data.extend_from_slice(&ri);
        data.push(0xff);
    } else {
        data = ri;
    }
    let mut body = vec![];
    body.extend_from_slice(b"imag");
    chunk(&mut body, b"info", &info);
    chunk(&mut body, b"data", &data);
    chunk(o, b"LIST", &body)
}

pub(super) fn write(scenes: &[Scene], o: &VecOptions) -> Result<Vec<u8>, String> {
    let wide = o.cmx_32bit;
    // A 32-bit point list is a tag with a 16-bit length (9 bytes a node); 16-bit files count
    // nodes in 16 bits.
    let pages: Vec<CPage> = scenes.iter().map(|s| corel_page(s, o, 10, if wide { 7000 } else { 60000 })).collect();
    let Some(first) = pages.first() else { return Err("No hay ninguna página que exportar.".into()) };
    let units = if wide { 254000.0 / 72.0 } else { 1000.0 / 72.0 };
    if !wide && pages.iter().any(|p| p.w.max(p.h) / 72.0 > 65.5) {
        return Err("La página es demasiado grande para CMX de 16 bits (hasta 65 pulgadas); use 32 bits.".into());
    }
    let fmt = |p: &CPage| Fmt { wide, units, w: p.w, h: p.h };
    let f0 = fmt(first);
    let mut t = Tables::default();
    // Entry 1 of the dash table is the solid line.
    t.dashes.push(vec![]);
    let mut out = vec![];
    out.extend_from_slice(b"RIFF");
    put_u32(&mut out, 0);
    out.extend_from_slice(b"CMX1");
    // The header; its offsets and box are filled in at the end.
    let mut cont = vec![0u8; 180];
    let text = |b: &mut [u8], at: usize, s: &str| b[at..at + s.len()].copy_from_slice(s.as_bytes());
    text(&mut cont, 0, "{Corel Binary Meta File}");
    text(&mut cont, 32, "Windows 3.1");
    text(&mut cont, 48, "2");
    text(&mut cont, 52, if wide { "4" } else { "2" });
    text(&mut cont, 54, if wide { "2" } else { "1" });
    text(&mut cont, 58, "0");
    cont[62..64].copy_from_slice(&(if wide { 35u16 } else { 64 }).to_le_bytes());
    cont[64..72].copy_from_slice(&(if wide { 1.0e-7f64 } else { 0.001 }).to_le_bytes());
    let cont_at = chunk(&mut out, b"cont", &cont) as usize + 8;
    let disp_at = chunk(&mut out, b"DISP", &disp(&thumbnail(first, 128)));
    let mut infos = vec![];
    let mut total = 0;
    for (i, p) in pages.iter().enumerate() {
        let (info, n) = write_page(&mut out, fmt(p), &mut t, p, i as u16 + 1);
        total += n;
        infos.push(info);
    }
    let refs: Vec<u32> = infos.iter().map(|_| chunk(&mut out, b"rlst", &[1, 0, 2, 0, 9, 0, 1, 0])).collect();
    // The description tables.
    let rec = |v: &[u16]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let outlines: Vec<Vec<u8>> = t.outlines.iter().map(|r| rec(r)).collect();
    let rotl = table(&mut out, &f0, b"rotl", &outlines);
    let styles: Vec<Vec<u8>> = t.styles.iter().map(|(s, cj)| vec![*s, *cj]).collect();
    let rott = table(&mut out, &f0, b"rott", &styles);
    let pens: Vec<Vec<u8>> = t
        .pens
        .iter()
        .map(|w| {
            let mut r = vec![];
            f0.coord(&mut r, *w as f64);
            put_u16(&mut r, 100); // aspect
            if wide {
                put_i32(&mut r, 0); // angle
            } else {
                r.extend_from_slice(&[0; 4]);
            }
            put_u16(&mut r, 1); // identity matrix
            r
        })
        .collect();
    let rpen = table(&mut out, &f0, b"rpen", &pens);
    let dashes: Vec<Vec<u8>> = t
        .dashes
        .iter()
        .map(|d| {
            let mut r = vec![];
            put_u16(&mut r, d.len() as u16);
            r.extend(rec(d));
            r
        })
        .collect();
    let rdot = table(&mut out, &f0, b"rdot", &dashes);
    let rota = chunk(&mut out, b"rota", &[1, 0, 0, 0, 0, 0]);
    let colors: Vec<Vec<u8>> = t
        .colors
        .iter()
        .map(|c| {
            let (model, bytes) = match c {
                CColor::Rgb(v) => (5u8, v.to_vec()),
                CColor::Cmyk(v) => (2u8, v.to_vec()),
            };
            // The model and palette (tag 1), then the colour (tag 2).
            let mut r = vec![];
            f0.tag(&mut r, 1, &[model, 5]);
            f0.tag(&mut r, 2, &bytes);
            r
        })
        .collect();
    let rclr = {
        let mut d = vec![];
        put_u16(&mut d, colors.len() as u16);
        for c in &colors {
            d.extend_from_slice(c);
            f0.end(&mut d);
        }
        chunk(&mut out, b"rclr", &d)
    };
    let screen: &[u8] = if wide { &[0, 0, 0x3c, 0, 0, 0, 0, 0, 0x40, 0xa5, 0xae, 0x02, 0] } else { &[0, 0, 0x3c, 0, 0, 0, 0, 0, 0xc2, 0x01, 0, 0, 0] };
    let rscr = table(&mut out, &f0, b"rscr", &[screen.to_vec()]);
    let images: Vec<u32> = t.images.clone().iter().map(|px| image_list(&mut out, &f0, px)).collect();
    // The index.
    let mut indx = vec![];
    indx.extend_from_slice(b"indx");
    let base = out.len() + 8;
    let mut layer_tables = vec![];
    for info in &infos {
        let mut d = vec![];
        put_u16(&mut d, info.layers.len() as u16);
        for (num, name, at) in &info.layers {
            put_u16(&mut d, *num);
            if wide {
                put_u16(&mut d, (2 + 4 + 2 + latin1(name).len()) as u16);
            }
            put_u32(&mut d, *at);
            name8(&mut d, name);
        }
        put_u32(&mut d, u32::MAX);
        layer_tables.push(base as u32 + chunk(&mut indx, b"ixlr", &d));
    }
    let mut d = vec![];
    put_u16(&mut d, 1);
    if wide {
        put_u16(&mut d, 4);
    }
    put_u16(&mut d, 3);
    put_u32(&mut d, layer_tables[0]);
    let ixtl = base as u32 + chunk(&mut indx, b"ixtl", &d);
    let ixef = (!images.is_empty()).then(|| {
        let mut d = vec![];
        put_u16(&mut d, images.len() as u16);
        for at in &images {
            if wide {
                put_u16(&mut d, 6);
            }
            put_u32(&mut d, *at);
            put_u16(&mut d, 0x11);
        }
        base as u32 + chunk(&mut indx, b"ixef", &d)
    });
    let mut d = vec![];
    put_u16(&mut d, infos.len() as u16);
    for (i, info) in infos.iter().enumerate() {
        if wide {
            put_u16(&mut d, 16);
        }
        put_u32(&mut d, info.page);
        put_u32(&mut d, layer_tables[i]);
        put_u32(&mut d, u32::MAX);
        put_u32(&mut d, refs[i]);
    }
    let ixpg = base as u32 + chunk(&mut indx, b"ixpg", &d);
    let ixmr = base as u32 + indx.len() as u32;
    let mut entries = vec![(1u16, ixmr), (2, ixpg), (3, ixtl)];
    if let Some(at) = ixef {
        entries.push((8, at));
    }
    entries.extend([(15, rotl), (16, rott), (17, rota), (18, rscr), (19, rpen), (20, rdot), (21, rclr)]);
    let mut d = vec![];
    put_u16(&mut d, 1);
    put_u16(&mut d, if wide { 24 } else { 25 });
    put_u16(&mut d, entries.len() as u16);
    for (id, at) in &entries {
        put_u16(&mut d, *id);
        put_u32(&mut d, *at);
    }
    chunk(&mut indx, b"ixmr", &d);
    chunk(&mut out, b"LIST", &indx);
    let mut info = vec![];
    info.extend_from_slice(b"INFO");
    chunk(&mut info, b"IKEY", &[0; 32]);
    chunk(&mut info, b"ICMT", &[0; 32]);
    let info_at = chunk(&mut out, b"LIST", &info);
    // The header's offsets, box and instruction count.
    let c = &mut out[cont_at..cont_at + 180];
    c[84..88].copy_from_slice(&ixmr.to_le_bytes());
    c[88..92].copy_from_slice(&info_at.to_le_bytes());
    c[92..96].copy_from_slice(&disp_at.to_le_bytes());
    let (a, b) = (f0.pt(Point::new(0.0, 0.0)), f0.pt(Point::new(first.w, first.h)));
    for (k, v) in [a.0, a.1, b.0, b.1].iter().enumerate() {
        c[96 + 4 * k..100 + 4 * k].copy_from_slice(&v.to_le_bytes());
    }
    c[112..116].copy_from_slice(&total.to_le_bytes());
    let n = out.len() as u32 - 8;
    out[4..8].copy_from_slice(&n.to_le_bytes());
    Ok(out)
}
