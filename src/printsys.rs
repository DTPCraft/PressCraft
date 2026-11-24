//! Sending the sheets to a printer's queue, the way each system does it:
//!
//! - macOS and Linux: CUPS. The printers come from `lpstat`, the job goes with `lp` (or `lpr`
//!   where there's no `lp`) as the PDF PressCraft made, and CUPS answers with the job's number.
//! - Windows: its own printing. The printers come from the spooler (EnumPrinters, the default from
//!   GetDefaultPrinter) and each sheet's picture is drawn on the printer (StartDoc, StartPage,
//!   StretchDIBits, EndPage, EndDoc): the job is in the chosen printer's queue without any other
//!   program. A sheet turned the other way from the paper is turned to fit it.
//! - iPhone, iPad and Android print through the system's share sheet with the PDF.

use std::path::Path;
use tiny_skia::Pixmap;

/// The printers this computer knows, and which one is its default.
pub fn printers() -> (Vec<String>, Option<usize>) {
    #[cfg(windows)]
    {
        win::printers()
    }
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    {
        cups::printers()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    {
        (vec![], None)
    }
}

/// Sends the sheets (each one's size in points and its picture) to `printer`, `copies` times
/// (all the sheets each time with `collate`); `pdf` holds the same sheets as a PDF, for the
/// systems that print a file. Returns what the system answered (the job's number, if it says).
pub fn print(printer: &str, title: &str, sheets: &[(f64, f64, &Pixmap)], pdf: &Path, copies: u32, collate: bool) -> Result<String, String> {
    let _ = (&sheets, &pdf);
    #[cfg(windows)]
    {
        win::print(printer, title, sheets, copies.max(1), collate)
    }
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    {
        cups::print(printer, title, pdf, copies.max(1), collate)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    {
        let _ = (printer, title, copies, collate);
        Err("Este sistema imprime desde el PDF: compártelo con la impresora.".into())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
mod cups {
    use std::path::Path;
    use std::process::Command;

    pub fn printers() -> (Vec<String>, Option<usize>) {
        let lines = |args: &[&str]| Command::new("lpstat").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        // `lpstat -e` lists every destination by name; older CUPS only has `-a` (name first).
        let mut list: Vec<String> = lines(&["-e"]).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if list.is_empty() {
            list = lines(&["-a"]).lines().filter_map(|l| l.split_whitespace().next().map(str::to_string)).collect();
        }
        // «system default destination: X» (in the system's language: the name after the colon).
        let default = lines(&["-d"]).split(':').nth(1).map(|s| s.trim().to_string()).and_then(|d| list.iter().position(|p| *p == d));
        (list, default)
    }

    pub fn print(printer: &str, title: &str, pdf: &Path, copies: u32, collate: bool) -> Result<String, String> {
        let mut lp = Command::new("lp");
        lp.arg("-d").arg(printer).arg("-n").arg(copies.to_string()).arg("-t").arg(title);
        if collate && copies > 1 {
            lp.arg("-o").arg("collate=true");
        }
        lp.arg(pdf);
        match lp.output() {
            Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                Err(if err.is_empty() { format!("lp terminó con el código {}", o.status.code().unwrap_or(-1)) } else { err })
            }
            // No `lp`: the BSD command does the same.
            Err(_) => {
                let mut lpr = Command::new("lpr");
                lpr.arg("-P").arg(printer).arg("-#").arg(copies.to_string()).arg("-T").arg(title);
                if collate && copies > 1 {
                    lpr.arg("-o").arg("collate=true");
                }
                let o = lpr.arg(pdf).output().map_err(|e| format!("No hay lp ni lpr (CUPS) en este equipo: {e}"))?;
                if o.status.success() {
                    Ok(String::new())
                } else {
                    Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
                }
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use tiny_skia::Pixmap;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Graphics::Printing::*;
    use windows_sys::Win32::Storage::Xps::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    pub fn printers() -> (Vec<String>, Option<usize>) {
        let mut names = vec![];
        let mut default = None;
        unsafe {
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
            let (mut needed, mut count) = (0u32, 0u32);
            EnumPrintersW(flags, std::ptr::null(), 4, std::ptr::null_mut(), 0, &mut needed, &mut count);
            if needed > 0 {
                // u64s, so the records (pointers inside) are aligned.
                let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
                if EnumPrintersW(flags, std::ptr::null(), 4, buf.as_mut_ptr() as *mut u8, needed, &mut needed, &mut count) != 0 {
                    let infos = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, count as usize);
                    for i in infos {
                        let n = from_wide(i.pPrinterName);
                        if !n.is_empty() {
                            names.push(n);
                        }
                    }
                }
            }
            let mut len = 0u32;
            GetDefaultPrinterW(std::ptr::null_mut(), &mut len);
            if len > 0 {
                let mut b = vec![0u16; len as usize];
                if GetDefaultPrinterW(b.as_mut_ptr(), &mut len) != 0 {
                    let d = from_wide(b.as_ptr());
                    default = names.iter().position(|n| *n == d);
                }
            }
        }
        (names, default)
    }

    /// The sheet's pixels as Windows wants them (blue, green, red, unused; rows from the top),
    /// turned a quarter clockwise with `turn`.
    fn to_bgra(pm: &Pixmap, turn: bool) -> (u32, u32, Vec<u8>) {
        let (w, h) = (pm.width(), pm.height());
        let px = pm.pixels();
        let (ow, oh) = if turn { (h, w) } else { (w, h) };
        let mut out = vec![0u8; (ow * oh * 4) as usize];
        for y in 0..oh {
            for x in 0..ow {
                let (sx, sy) = if turn { (y, h - 1 - x) } else { (x, y) };
                let p = px[(sy * w + sx) as usize];
                let o = ((y * ow + x) * 4) as usize;
                // The sheets are opaque (white paper), so premultiplied is plain colour.
                out[o] = p.blue();
                out[o + 1] = p.green();
                out[o + 2] = p.red();
                out[o + 3] = 255;
            }
        }
        (ow, oh, out)
    }

    /// One sheet on the printer's page: at its real size (points to the printer's dots), turned
    /// to the paper's orientation, made smaller only if it doesn't fit, centred on the paper.
    unsafe fn draw_sheet(hdc: HDC, w_pt: f64, h_pt: f64, pm: &Pixmap) -> bool {
        let dpi_x = GetDeviceCaps(hdc, LOGPIXELSX as i32).max(1) as f64;
        let dpi_y = GetDeviceCaps(hdc, LOGPIXELSY as i32).max(1) as f64;
        let mut paper_w = GetDeviceCaps(hdc, PHYSICALWIDTH as i32) as f64;
        let mut paper_h = GetDeviceCaps(hdc, PHYSICALHEIGHT as i32) as f64;
        let (off_x, off_y) = (GetDeviceCaps(hdc, PHYSICALOFFSETX as i32) as f64, GetDeviceCaps(hdc, PHYSICALOFFSETY as i32) as f64);
        if paper_w <= 0.0 || paper_h <= 0.0 {
            paper_w = GetDeviceCaps(hdc, HORZRES as i32) as f64;
            paper_h = GetDeviceCaps(hdc, VERTRES as i32) as f64;
        }
        let turn = (w_pt > h_pt) != (paper_w > paper_h) && (w_pt - h_pt).abs() > 1.0;
        let (img_w, img_h, bgra) = to_bgra(pm, turn);
        let (sw, sh) = if turn { (h_pt, w_pt) } else { (w_pt, h_pt) };
        let (mut dw, mut dh) = (sw / 72.0 * dpi_x, sh / 72.0 * dpi_y);
        let k = (paper_w / dw).min(paper_h / dh).min(1.0);
        dw *= k;
        dh *= k;
        let (x, y) = ((paper_w - dw) / 2.0 - off_x, (paper_h - dh) / 2.0 - off_y);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = img_w as i32;
        bmi.bmiHeader.biHeight = -(img_h as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        SetStretchBltMode(hdc, HALFTONE);
        let lines = StretchDIBits(hdc, x.round() as i32, y.round() as i32, dw.round() as i32, dh.round() as i32, 0, 0, img_w as i32, img_h as i32, bgra.as_ptr() as *const core::ffi::c_void, &bmi, DIB_RGB_COLORS, SRCCOPY);
        lines > 0
    }

    pub fn print(printer: &str, title: &str, sheets: &[(f64, f64, &Pixmap)], copies: u32, collate: bool) -> Result<String, String> {
        // Collated: every sheet, then again; otherwise each sheet as many times as copies.
        let n = sheets.len();
        let order: Vec<usize> = if collate { (0..copies).flat_map(|_| 0..n).collect() } else { (0..n).flat_map(|i| std::iter::repeat_n(i, copies as usize)).collect() };
        unsafe {
            let (driver, device, name) = (wide("WINSPOOL"), wide(printer), wide(title));
            let hdc = CreateDCW(driver.as_ptr(), device.as_ptr(), std::ptr::null(), std::ptr::null());
            if hdc.is_null() {
                return Err(format!("No se pudo abrir la impresora «{printer}»."));
            }
            let di = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: name.as_ptr(), lpszOutput: std::ptr::null(), lpszDatatype: std::ptr::null(), fwType: 0 };
            let job = StartDocW(hdc, &di);
            if job <= 0 {
                DeleteDC(hdc);
                return Err(format!("La impresora «{printer}» no aceptó el trabajo."));
            }
            for i in order {
                let (w, h, pm) = sheets[i];
                if StartPage(hdc) <= 0 || !draw_sheet(hdc, w, h, pm) || EndPage(hdc) <= 0 {
                    AbortDoc(hdc);
                    DeleteDC(hdc);
                    return Err(format!("La impresión en «{printer}» se interrumpió en la hoja {}.", i + 1));
                }
            }
            EndDoc(hdc);
            DeleteDC(hdc);
            Ok(format!("trabajo {job}"))
        }
    }
}
