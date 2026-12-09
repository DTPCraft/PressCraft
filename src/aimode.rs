//! Modo AI: an assistant beside the document, as Claude sits beside Word, Excel and PowerPoint.
//! The person writes what they want; the model is told what's on the page (each object's place,
//! size, colours and text, and what's chosen) and answers, changing the document with the tools it
//! is given (shapes, texts, codes and formulas added; objects moved, resized, recoloured,
//! rewritten or deleted), every change one step of the History. Claude (Anthropic) is the main
//! model; any model with an OpenAI-compatible API works too (OpenAI itself, or one running on this
//! computer through Ollama or LM Studio). The key is kept in the system's keychain (macOS) or a
//! private file, never shown, never written to logs and never put on a command line.

use crate::app::App;
use crate::model::*;
use eframe::egui::{self, Color32, RichText, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use crate::theme::Tip;

/// Claude's models, the most capable first.
pub const CLAUDE_MODELS: [(&str, &str); 3] = [("claude-opus-5-5", "Claude Opus 5.5"), ("claude-sonnet-5-5", "Claude Sonnet 5.5"), ("claude-haiku-5-5", "Claude Haiku 5.5")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Provider {
    /// Claude, through Anthropic's Messages API.
    #[default]
    Anthropic,
    /// Any model with an OpenAI-compatible chat API (OpenAI, Ollama, LM Studio...).
    OpenAi,
}

/// What the assistant uses, kept between runs (the key apart, in the keychain).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub provider: Provider,
    pub model: String,
    pub openai_model: String,
    pub base_url: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig { provider: Provider::Anthropic, model: CLAUDE_MODELS[0].0.into(), openai_model: "gpt-4o".into(), base_url: "https://api.openai.com/v1".into() }
    }
}

fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/PressCraft"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(|h| PathBuf::from(h).join("PressCraft"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/presscraft"))
    }
}

impl AiConfig {
    pub fn load() -> AiConfig {
        config_dir().and_then(|d| std::fs::read(d.join("ai.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if std::env::var_os("PRESSCRAFT_TEST").is_some() {
            return;
        }
        if let Some(d) = config_dir() {
            let _ = std::fs::create_dir_all(&d);
            if let Ok(b) = serde_json::to_vec_pretty(self) {
                let _ = std::fs::write(d.join("ai.json"), b);
            }
        }
    }
}

fn service(p: Provider) -> &'static str {
    match p {
        Provider::Anthropic => "PressCraft IA (Anthropic)",
        Provider::OpenAi => "PressCraft IA (OpenAI)",
    }
}

/// The key for a provider: its environment variable, else the keychain (macOS) or the private file.
pub fn read_key(p: Provider) -> Option<String> {
    let env = match p {
        Provider::Anthropic => "ANTHROPIC_API_KEY",
        Provider::OpenAi => "OPENAI_API_KEY",
    };
    if let Ok(k) = std::env::var(env) {
        if !k.trim().is_empty() {
            return Some(k.trim().to_string());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("security").args(["find-generic-password", "-a", "presscraft", "-s", service(p), "-w"]).stderr(Stdio::null()).output().ok()?;
        let k = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !k.is_empty()).then_some(k)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let f = config_dir()?.join(format!("{}.key", service(p).replace([' ', '(', ')'], "")));
        std::fs::read_to_string(f).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// Keeps a key: in the keychain through `security`'s own command line read from its input (so the
/// key never shows in the list of running programs), or in a file only this user can read.
pub fn save_key(p: Provider, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_graphic() && c != '"' && c != '\\') {
        return Err("La clave no parece válida.".into());
    }
    #[cfg(target_os = "macos")]
    {
        let mut child = Command::new("security").arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        if let Some(mut si) = child.stdin.take() {
            writeln!(si, "add-generic-password -U -a presscraft -s \"{}\" -w \"{}\"", service(p), key).map_err(|e| e.to_string())?;
        }
        let st = child.wait().map_err(|e| e.to_string())?;
        if !st.success() {
            return Err("El llavero no aceptó la clave.".into());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let d = config_dir().ok_or("No hay carpeta de ajustes.")?;
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let f = d.join(format!("{}.key", service(p).replace([' ', '(', ')'], "")));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut fh = o.open(&f).map_err(|e| e.to_string())?;
        fh.write_all(key.as_bytes()).map_err(|e| e.to_string())
    }
}

/// Forgets a provider's key.
pub fn forget_key(p: Provider) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("security").args(["delete-generic-password", "-a", "presscraft", "-s", service(p)]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(d) = config_dir() {
            let _ = std::fs::remove_file(d.join(format!("{}.key", service(p).replace([' ', '(', ')'], ""))));
        }
    }
}

/// A value for curl's configuration (between quotes, escaped).
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// One HTTPS request through curl: its settings (the key among them) go through its input, the
/// body through a private temporary file removed at once.
fn post(url: &str, headers: &[String], body: &Value) -> Result<Value, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!("presscraft-ia-{}-{}.json", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&path).map_err(|e| e.to_string())?;
        f.write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
    }
    let run = || -> Result<std::process::Output, String> {
        let mut child = Command::new("curl").args(["-sS", "--max-time", "240", "--config", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("No se pudo usar curl: {e}"))?;
        if let Some(mut si) = child.stdin.take() {
            let mut cfg = format!("url = {}\n", quoted(url));
            for h in headers {
                cfg.push_str(&format!("header = {}\n", quoted(h)));
            }
            cfg.push_str(&format!("data-binary = {}\n", quoted(&format!("@{}", path.display()))));
            si.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
        }
        child.wait_with_output().map_err(|e| e.to_string())
    };
    let out = run();
    let _ = std::fs::remove_file(&path);
    let out = out?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if e.is_empty() { "Sin conexión con el servicio.".into() } else { e });
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "La respuesta del servicio no se entiende.".to_string())?;
    if let Some(e) = v.get("error") {
        let msg = e.get("message").and_then(|m| m.as_str()).map(str::to_string).unwrap_or_else(|| e.to_string());
        return Err(msg);
    }
    Ok(v)
}

/// The tools the model may use on the document (name, what it does, its parameters).
fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let num = |d: &str| json!({"type": "number", "description": d});
    let s = |d: &str| json!({"type": "string", "description": d});
    vec![
        (
            "add_shape",
            "Adds a shape to the current page. Positions and sizes are millimetres from the page's top left corner.",
            json!({"type": "object", "properties": {
                "kind": {"type": "string", "enum": ["rect", "ellipse", "star", "polygon", "line"]},
                "x_mm": num("left"), "y_mm": num("top"), "w_mm": num("width"), "h_mm": num("height"),
                "fill": s("fill colour as #RRGGBB, or none"), "stroke": s("outline colour as #RRGGBB, or none"),
                "stroke_width_pt": num("outline width in points"), "corner_mm": num("corner radius (rect)"),
                "sides": num("sides or points (polygon, star)"), "name": s("layer name")},
                "required": ["kind", "x_mm", "y_mm", "w_mm", "h_mm"]}),
        ),
        (
            "add_text",
            "Adds a text frame. Paragraphs are separated by newlines.",
            json!({"type": "object", "properties": {
                "text": s("the text"), "x_mm": num("left"), "y_mm": num("top"), "w_mm": num("width"), "h_mm": num("height"),
                "size_pt": num("type size"), "family": s("font family"), "style": s("font style, e.g. Regular, Bold, Italic"),
                "color": s("#RRGGBB"), "align": {"type": "string", "enum": ["left", "center", "right", "justify"]}, "name": s("layer name")},
                "required": ["text", "x_mm", "y_mm", "w_mm", "h_mm"]}),
        ),
        (
            "edit_object",
            "Changes an object by its id: place and size (mm), fill, outline, text colour, its text, name or opacity (0..1). Only what's given changes.",
            json!({"type": "object", "properties": {
                "id": {"type": "integer"}, "x_mm": num("left"), "y_mm": num("top"), "w_mm": num("width"), "h_mm": num("height"),
                "fill": s("#RRGGBB or none"), "stroke": s("#RRGGBB or none"), "stroke_width_pt": num("outline width"),
                "text": s("new text (text frames)"), "text_color": s("#RRGGBB (text frames)"), "size_pt": num("type size (text frames)"),
                "family": s("font family (text frames)"), "name": s("layer name"), "opacity": num("0..1"), "rotate_deg": num("turn it by this angle")},
                "required": ["id"]}),
        ),
        ("delete_objects", "Deletes objects by id.", json!({"type": "object", "properties": {"ids": {"type": "array", "items": {"type": "integer"}}}, "required": ["ids"]})),
        (
            "add_code",
            "Adds a barcode or 2D code (vector, editable): qr, datamatrix, pdf417, aztec, ean13, ean8, upca, code128, code39.",
            json!({"type": "object", "properties": {"kind": s("code kind"), "data": s("what it encodes"), "x_mm": num("left"), "y_mm": num("top"), "w_mm": num("width")}, "required": ["kind", "data", "x_mm", "y_mm"]}),
        ),
        (
            "add_formula",
            "Adds a math formula written in LaTeX (\\frac, \\sqrt, ^, _, \\sum, \\int, matrices...).",
            json!({"type": "object", "properties": {"latex": s("the formula"), "x_mm": num("left"), "y_mm": num("top"), "size_pt": num("type size")}, "required": ["latex", "x_mm", "y_mm"]}),
        ),
        ("select_objects", "Chooses objects on the page (to show them to the person).", json!({"type": "object", "properties": {"ids": {"type": "array", "items": {"type": "integer"}}}, "required": ["ids"]})),
    ]
}

const MM: f64 = 72.0 / 25.4;

fn hex(c: Rgba) -> String {
    let [r, g, b, _] = c.to_u8();
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// A colour from "#RRGGBB" (or "#RRGGBBAA"); "none" is no colour.
fn colour(v: &Value) -> Option<Option<Rgba>> {
    let s = v.as_str()?.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Some(None);
    }
    let h = s.trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(Some(Rgba::hex(n))),
        8 => Some(Some(Rgba { a: (n & 0xFF) as f32 / 255.0, ..Rgba::hex(n >> 8) })),
        _ => None,
    }
}

/// A turn of the conversation shown in the panel.
#[derive(Clone, Debug)]
pub struct ChatLine {
    pub mine: bool,
    pub text: String,
}

/// The assistant's conversation and settings.
#[derive(Default)]
pub struct AiState {
    pub cfg: Option<AiConfig>,
    pub key_input: String,
    /// Whether a key is kept for the provider (looked up once per provider).
    pub key_known: Option<(Provider, bool)>,
    pub input: String,
    pub chat: Vec<ChatLine>,
    /// The conversation in the provider's own form.
    pub messages: Vec<Value>,
    pub busy: bool,
    pub rx: Option<std::sync::mpsc::Receiver<Result<Value, String>>>,
    /// Rounds of tools in a row for the request being answered.
    pub rounds: u8,
    pub show_settings: bool,
    pub error: Option<String>,
}

impl App {
    fn ai_cfg(&mut self) -> AiConfig {
        if self.ai.cfg.is_none() {
            self.ai.cfg = Some(AiConfig::load());
        }
        self.ai.cfg.clone().unwrap_or_default()
    }

    /// What's on the current page, for the model (millimetres from the page's top left).
    fn ai_context(&self) -> String {
        let Some(tab) = self.tab() else { return "No hay ningún documento abierto.".into() };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return String::new() };
        let mut out = format!("Documento «{}», Lienzo {} de {}: {:.1} × {:.1} mm.\nObjetos de abajo arriba (id · nombre · tipo · x y ancho alto en mm · colores · texto):\n", tab.title(), page + 1, tab.pages().len(), pg.w / MM, pg.h / MM);
        let mut n = 0usize;
        fn describe(tab: &crate::app::DocTab, nd: &Node, depth: usize, out: &mut String, n: &mut usize) {
            if *n >= 160 {
                return;
            }
            *n += 1;
            let b = nd.page_bounds().unwrap_or_default();
            let kind = match &nd.kind {
                Kind::Group => "grupo".to_string(),
                Kind::Pixel(_) => "imagen".to_string(),
                Kind::Text(_) => "texto".to_string(),
                Kind::Adjust(_) => "ajuste".to_string(),
                Kind::Shape(s) => match &s.geom {
                    Geom::Rect { .. } => "rectángulo".into(),
                    Geom::Ellipse { .. } => "elipse".into(),
                    Geom::Polygon { star: true, .. } => "estrella".into(),
                    Geom::Polygon { .. } => "polígono".into(),
                    Geom::Path(_) => "trazado".into(),
                    Geom::Code(c) => format!("código {}", c.kind.name()),
                    Geom::Math(_) => "fórmula".into(),
                    Geom::Table(_) => "tabla".into(),
                    Geom::Chart(_) => "gráfico".into(),
                    Geom::Diagram(_) => "diagrama".into(),
                    _ => "forma".into(),
                },
            };
            let mut colours = String::new();
            match &nd.kind {
                Kind::Shape(s) => {
                    if let Some(c) = s.fill.main_color() {
                        colours.push_str(&format!(" · relleno {}", hex(c)));
                    }
                    if s.stroke.visible() {
                        if let Some(c) = s.stroke.paint.main_color() {
                            colours.push_str(&format!(" · trazo {} {:.1} pt", hex(c), s.stroke.width));
                        }
                    }
                }
                Kind::Text(t) => {
                    if let Some(st) = tab.doc.story(t.story) {
                        let text: String = st.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" / ");
                        let short: String = text.chars().take(240).collect();
                        if let Some(r) = st.paras.first().and_then(|p| p.runs.first()) {
                            colours.push_str(&format!(" · {} {} {:.0} pt {}", r.fmt.family, r.fmt.style, r.fmt.size, hex(r.fmt.color)));
                        }
                        colours.push_str(&format!(" · «{short}»"));
                    }
                }
                _ => {}
            }
            let chosen = if tab.sel.contains(&nd.id) { " [elegido]" } else { "" };
            out.push_str(&format!("{}- id {} · «{}» · {} · {:.1} {:.1} {:.1} {:.1}{}{}\n", "  ".repeat(depth), nd.id, nd.name, kind, b.x0 / MM, b.y0 / MM, b.width() / MM, b.height() / MM, colours, chosen));
            if depth < 2 && matches!(nd.kind, Kind::Group) {
                for c in &nd.children {
                    describe(tab, c, depth + 1, out, n);
                }
            }
        }
        for l in &pg.layers {
            for c in &l.children {
                describe(tab, c, 0, &mut out, &mut n);
            }
        }
        if n == 0 {
            out.push_str("(el Lienzo está vacío)\n");
        }
        out
    }

    fn ai_system(&self) -> String {
        format!(
            "Eres el asistente de PressCraft, una aplicación de diseño (ilustración, maquetación, imagen). Trabajas directamente en el documento abierto con las herramientas que tienes: añade formas, textos, códigos y fórmulas, y cambia, mueve o borra objetos por su id. Responde en español, breve y claro; di qué has hecho. Las medidas van en milímetros desde la esquina superior izquierda del Lienzo. Cada cambio se puede deshacer.\n\n{}",
            self.ai_context()
        )
    }

    /// Sends the conversation to the model (in the background).
    fn ai_request(&mut self) {
        let cfg = self.ai_cfg();
        let Some(key) = read_key(cfg.provider).or_else(|| (cfg.provider == Provider::OpenAi && !cfg.base_url.contains("openai.com")).then(String::new)) else {
            self.ai.error = Some("Falta la clave del servicio: escríbela en Ajustes del asistente.".into());
            self.ai.show_settings = true;
            self.ai.busy = false;
            return;
        };
        let system = self.ai_system();
        let (url, headers, body) = match cfg.provider {
            Provider::Anthropic => {
                let tools: Vec<Value> = tools().into_iter().map(|(n, d, s)| json!({"name": n, "description": d, "input_schema": s})).collect();
                ("https://api.anthropic.com/v1/messages".to_string(), vec![format!("x-api-key: {key}"), "anthropic-version: 2023-06-01".into(), "content-type: application/json".into()], json!({"model": cfg.model, "max_tokens": 4096, "system": system, "tools": tools, "messages": self.ai.messages}))
            }
            Provider::OpenAi => {
                let tools: Vec<Value> = tools().into_iter().map(|(n, d, s)| json!({"type": "function", "function": {"name": n, "description": d, "parameters": s}})).collect();
                let mut msgs = vec![json!({"role": "system", "content": system})];
                msgs.extend(self.ai.messages.iter().cloned());
                let mut h = vec!["content-type: application/json".to_string()];
                if !key.is_empty() {
                    h.push(format!("authorization: Bearer {key}"));
                }
                (format!("{}/chat/completions", cfg.base_url.trim_end_matches('/')), h, json!({"model": cfg.openai_model, "messages": msgs, "tools": tools}))
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(post(&url, &headers, &body));
        });
        self.ai.rx = Some(rx);
        self.ai.busy = true;
        self.ai.error = None;
    }

    /// What the person wrote goes to the model.
    fn ai_send(&mut self, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() || self.ai.busy {
            return;
        }
        self.ai.chat.push(ChatLine { mine: true, text: text.clone() });
        self.ai.messages.push(json!({"role": "user", "content": text}));
        self.ai.rounds = 0;
        self.ai_request();
    }

    /// Every pass: the model's answer, when it's come: its words shown, its tools used on the
    /// document (one History step), and asked again with their results.
    pub(crate) fn ai_poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.ai.rx else { return };
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(_) => Err("La petición se interrumpió.".into()),
        };
        self.ai.rx = None;
        self.ai.busy = false;
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                self.ai.error = Some(e);
                return;
            }
        };
        let provider = self.ai_cfg().provider;
        let mut calls: Vec<(String, String, Value)> = vec![];
        match provider {
            Provider::Anthropic => {
                let content = v.get("content").cloned().unwrap_or(json!([]));
                for b in content.as_array().into_iter().flatten() {
                    match b.get("type").and_then(|t| t.as_str()) {
                        Some("text") => {
                            if let Some(t) = b.get("text").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) {
                                self.ai.chat.push(ChatLine { mine: false, text: t.trim().to_string() });
                            }
                        }
                        Some("tool_use") => calls.push((b["id"].as_str().unwrap_or("").to_string(), b["name"].as_str().unwrap_or("").to_string(), b["input"].clone())),
                        _ => {}
                    }
                }
                self.ai.messages.push(json!({"role": "assistant", "content": content}));
            }
            Provider::OpenAi => {
                let msg = v.pointer("/choices/0/message").cloned().unwrap_or(json!({}));
                if let Some(t) = msg.get("content").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) {
                    self.ai.chat.push(ChatLine { mine: false, text: t.trim().to_string() });
                }
                for c in msg.get("tool_calls").and_then(|c| c.as_array()).into_iter().flatten() {
                    let args = c.pointer("/function/arguments").and_then(|a| a.as_str()).and_then(|a| serde_json::from_str(a).ok()).unwrap_or(json!({}));
                    calls.push((c["id"].as_str().unwrap_or("").to_string(), c.pointer("/function/name").and_then(|n| n.as_str()).unwrap_or("").to_string(), args));
                }
                self.ai.messages.push(msg);
            }
        }
        if calls.is_empty() {
            return;
        }
        let mut results: Vec<(String, String)> = vec![];
        for (id, name, input) in calls {
            let r = self.ai_tool(&name, &input);
            results.push((id, r));
        }
        match provider {
            Provider::Anthropic => {
                let blocks: Vec<Value> = results.iter().map(|(id, r)| json!({"type": "tool_result", "tool_use_id": id, "content": r})).collect();
                self.ai.messages.push(json!({"role": "user", "content": blocks}));
            }
            Provider::OpenAi => {
                for (id, r) in &results {
                    self.ai.messages.push(json!({"role": "tool", "tool_call_id": id, "content": r}));
                }
            }
        }
        self.ai.rounds += 1;
        if self.ai.rounds < 8 {
            self.ai_request();
        }
    }

    /// One of the model's tools used on the document; what happened, for the model.
    fn ai_tool(&mut self, name: &str, a: &Value) -> String {
        let f = |k: &str| a.get(k).and_then(|v| v.as_f64());
        let st = |k: &str| a.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let Some(tab) = self.tab() else { return "No hay documento.".into() };
        let page = tab.page;
        let mm = |k: &str| f(k).map(|v| v * MM);
        match name {
            "add_shape" => {
                let (x, y, w, h) = (mm("x_mm").unwrap_or(10.0 * MM), mm("y_mm").unwrap_or(10.0 * MM), mm("w_mm").unwrap_or(40.0 * MM).max(0.5), mm("h_mm").unwrap_or(40.0 * MM).max(0.5));
                let kind = st("kind").unwrap_or_else(|| "rect".into());
                let geom = match kind.as_str() {
                    "ellipse" => Geom::Ellipse { w, h },
                    "star" => Geom::Polygon { w, h, sides: f("sides").unwrap_or(5.0).clamp(3.0, 60.0) as u32, star: true, inner: 0.45, round: 0.0, twist: 0.0 },
                    "polygon" => Geom::Polygon { w, h, sides: f("sides").unwrap_or(6.0).clamp(3.0, 60.0) as u32, star: false, inner: 0.5, round: 0.0, twist: 0.0 },
                    "line" => {
                        let mut p = kurbo::BezPath::new();
                        p.move_to((0.0, 0.0));
                        p.line_to((w, h));
                        Geom::Path(VPath::from_bez(&p))
                    }
                    _ => Geom::Rect { w, h, r: mm("corner_mm").unwrap_or(0.0), rc: None, ck: None },
                };
                let fill = match a.get("fill").and_then(colour) {
                    Some(Some(c)) => Paint::Solid(c),
                    Some(None) => Paint::None,
                    None if kind == "line" => Paint::None,
                    None => Paint::Solid(Rgba::hex(0x7B5CFF)),
                };
                let mut stroke = StrokeStyle::default();
                match a.get("stroke").and_then(colour) {
                    Some(Some(c)) => stroke = StrokeStyle::solid(c, f("stroke_width_pt").unwrap_or(1.0)),
                    _ if kind == "line" => stroke = StrokeStyle::solid(Rgba::BLACK, f("stroke_width_pt").unwrap_or(1.0)),
                    _ => {}
                }
                let nm = st("name").unwrap_or_else(|| "Forma del asistente".into());
                let mut made = 0;
                self.live_edit("Asistente", |t| {
                    let id = t.doc.new_id();
                    t.insert(page, Node::new(id, &nm, Kind::Shape(ShapeData { geom, fill, stroke, xf: Xf::translate(x, y), frame: false })));
                    t.sel = vec![id];
                    made = id;
                });
                format!("Forma creada con id {made}.")
            }
            "add_text" => {
                let (x, y, w, h) = (mm("x_mm").unwrap_or(10.0 * MM), mm("y_mm").unwrap_or(10.0 * MM), mm("w_mm").unwrap_or(80.0 * MM).max(2.0), mm("h_mm").unwrap_or(20.0 * MM).max(2.0));
                let text = st("text").unwrap_or_default();
                let mut cf = CharFmt { size: f("size_pt").unwrap_or(14.0).clamp(1.0, 1000.0), ..Default::default() };
                if let Some(fam) = st("family").filter(|x| self.fonts.has_family(x)) {
                    cf.family = fam;
                }
                if let Some(s) = st("style") {
                    cf.style = s;
                }
                if let Some(Some(c)) = a.get("color").and_then(colour) {
                    cf.color = c;
                }
                let align = match st("align").as_deref() {
                    Some("center") => Align::Center,
                    Some("right") => Align::Right,
                    Some("justify") => Align::Justify,
                    _ => Align::Left,
                };
                let paras: Vec<Para> = text.split('\n').map(|l| Para::new(l, "[Párrafo básico]", cf.clone(), ParaFmt { align, ..Default::default() })).collect();
                let nm = st("name").unwrap_or_else(|| text.chars().take(24).collect());
                let mut made = 0;
                self.live_edit("Asistente", |t| {
                    let (node, _) = crate::sample::text_node(&mut t.doc, &nm, x, y, w, h, paras, 1);
                    made = node.id;
                    t.insert(page, node);
                    t.sel = vec![made];
                });
                format!("Texto creado con id {made}.")
            }
            "edit_object" => {
                let Some(id) = a.get("id").and_then(|v| v.as_u64()) else { return "Falta el id.".into() };
                let Some(n) = tab.doc.get(id).cloned() else { return format!("No hay ningún objeto con id {id}.") };
                let b = n.page_bounds().unwrap_or_default();
                let (nx, ny) = (mm("x_mm").unwrap_or(b.x0), mm("y_mm").unwrap_or(b.y0));
                let (nw, nh) = (mm("w_mm").unwrap_or(b.width()), mm("h_mm").unwrap_or(b.height()));
                let (sx, sy) = (if b.width() > 1e-6 { nw / b.width() } else { 1.0 }, if b.height() > 1e-6 { nh / b.height() } else { 1.0 });
                let place = kurbo::Affine::translate((nx, ny)) * kurbo::Affine::scale_non_uniform(sx, sy) * kurbo::Affine::translate((-b.x0, -b.y0));
                let turn = f("rotate_deg").map(|d| kurbo::Affine::translate(b.center().to_vec2()) * kurbo::Affine::rotate(d.to_radians()) * kurbo::Affine::translate(-b.center().to_vec2()));
                let fill = a.get("fill").and_then(colour);
                let stroke = a.get("stroke").and_then(colour);
                let sw = f("stroke_width_pt");
                let text = st("text");
                let tc = a.get("text_color").and_then(colour).flatten();
                let size = f("size_pt");
                let fam = st("family").filter(|x| self.fonts.has_family(x));
                let nm = st("name");
                let op = f("opacity");
                self.live_edit("Asistente", |t| {
                    let story = match &n.kind {
                        Kind::Text(td) => Some(td.story),
                        _ => None,
                    };
                    if let Some(node) = t.doc.get_mut(id) {
                        if (place.as_coeffs()[0] - 1.0).abs() > 1e-9 || (place.as_coeffs()[3] - 1.0).abs() > 1e-9 || place.as_coeffs()[4].abs() > 1e-9 || place.as_coeffs()[5].abs() > 1e-9 {
                            node.transform_by(place);
                        }
                        if let Some(r) = turn {
                            node.transform_by(r);
                        }
                        if let Some(name) = &nm {
                            node.name = name.clone();
                        }
                        if let Some(o) = op {
                            node.opacity = o.clamp(0.0, 1.0) as f32;
                        }
                        match &mut node.kind {
                            Kind::Shape(s) => {
                                if let Some(c) = fill {
                                    s.fill = c.map(Paint::Solid).unwrap_or(Paint::None);
                                }
                                match stroke {
                                    Some(Some(c)) => {
                                        let w = sw.unwrap_or(if s.stroke.visible() { s.stroke.width } else { 1.0 });
                                        s.stroke.paint = Paint::Solid(c);
                                        s.stroke.width = w;
                                    }
                                    Some(None) => s.stroke.paint = Paint::None,
                                    None => {
                                        if let Some(w) = sw {
                                            s.stroke.width = w;
                                        }
                                    }
                                }
                            }
                            Kind::Text(td) => {
                                if let Some(c) = fill {
                                    td.fill = c.map(Paint::Solid).unwrap_or(Paint::None);
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(sid) = story {
                        if let Some(stor) = t.doc.stories.iter_mut().find(|s| s.id == sid) {
                            if let Some(txt) = &text {
                                let (cf, pf, style) = stor.paras.first().map(|p| (p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default(), p.fmt.clone(), p.style.clone())).unwrap_or_default();
                                stor.paras = txt.split('\n').map(|l| Para::new(l, &style, cf.clone(), pf.clone())).collect();
                            }
                            for p in &mut stor.paras {
                                for r in &mut p.runs {
                                    if let Some(c) = tc {
                                        r.fmt.color = c;
                                    }
                                    if let Some(sz) = size {
                                        r.fmt.size = sz.clamp(1.0, 1000.0);
                                    }
                                    if let Some(fm) = &fam {
                                        r.fmt.family = fm.clone();
                                    }
                                }
                            }
                        }
                    }
                });
                format!("Objeto {id} cambiado.")
            }
            "delete_objects" => {
                let ids: Vec<u64> = a.get("ids").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
                let n = ids.iter().filter(|i| tab.doc.get(**i).is_some()).count();
                self.live_edit("Asistente", |t| {
                    crate::ops::remove_nodes(&mut t.doc, &ids);
                    t.sel.retain(|s| !ids.contains(s));
                });
                format!("{n} objetos borrados.")
            }
            "add_code" => {
                use crate::codes::CodeKind as K;
                let kind = match st("kind").unwrap_or_default().to_lowercase().replace(['-', ' ', '_'], "").as_str() {
                    "datamatrix" => K::DataMatrix,
                    "pdf417" => K::Pdf417,
                    "aztec" => K::Aztec,
                    "ean13" => K::Ean13,
                    "ean8" => K::Ean8,
                    "upca" => K::UpcA,
                    "code128" => K::Code128,
                    "code39" => K::Code39,
                    _ => K::Qr,
                };
                let mut code = crate::codes::Code::new(kind);
                code.data = st("data").unwrap_or_default();
                code.fields = vec![code.data.clone()];
                let b = code.build(&self.fonts);
                if let Some(e) = &b.error {
                    return format!("No se pudo crear el código: {e}");
                }
                let (x, y) = (mm("x_mm").unwrap_or(10.0 * MM), mm("y_mm").unwrap_or(10.0 * MM));
                let k = mm("w_mm").map(|w| w / b.w.max(1e-6)).unwrap_or(1.0);
                let mut made = 0;
                self.live_edit("Asistente", |t| {
                    let id = t.doc.new_id();
                    t.insert(page, Node::new(id, &format!("Código {}", kind.name()), Kind::Shape(ShapeData { geom: Geom::Code(Box::new(code)), fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::from(kurbo::Affine::translate((x, y)) * kurbo::Affine::scale(k)), frame: false })));
                    t.sel = vec![id];
                    made = id;
                });
                format!("Código creado con id {made}.")
            }
            "add_formula" => {
                let mut fo = crate::mathobj::Formula::new(&st("latex").unwrap_or_default(), f("size_pt").unwrap_or(24.0), &self.fonts);
                fo.built = None;
                if let Some(e) = fo.build(&self.fonts).error {
                    return format!("La fórmula tiene un error: {e}");
                }
                let (x, y) = (mm("x_mm").unwrap_or(10.0 * MM), mm("y_mm").unwrap_or(10.0 * MM));
                let mut made = 0;
                self.live_edit("Asistente", |t| {
                    let id = t.doc.new_id();
                    t.insert(page, Node::new(id, "Fórmula", Kind::Shape(ShapeData { geom: Geom::Math(Box::new(fo)), fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false })));
                    t.sel = vec![id];
                    made = id;
                });
                format!("Fórmula creada con id {made}.")
            }
            "select_objects" => {
                let ids: Vec<u64> = a.get("ids").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_u64()).filter(|i| tab.doc.get(*i).is_some()).collect()).unwrap_or_default();
                let n = ids.len();
                if let Some(t) = self.tab_mut() {
                    t.sel = ids;
                }
                format!("{n} objetos elegidos.")
            }
            other => format!("No conozco la herramienta «{other}»."),
        }
    }

    /// The Modo AI panel: the conversation, what to ask and the assistant's settings.
    pub(crate) fn ai_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        self.ai_poll(&ctx);
        self.math_read_poll(&ctx);
        let mut cfg = self.ai_cfg();
        let before = (cfg.provider, cfg.model.clone(), cfg.openai_model.clone(), cfg.base_url.clone());
        if self.ai.key_known.map(|k| k.0) != Some(cfg.provider) {
            self.ai.key_known = Some((cfg.provider, read_key(cfg.provider).is_some()));
        }
        let has_key = self.ai.key_known.is_some_and(|k| k.1);
        let w = ui.available_width();
        let model_name = match cfg.provider {
            Provider::Anthropic => CLAUDE_MODELS.iter().find(|m| m.0 == cfg.model).map(|m| m.1.to_string()).unwrap_or_else(|| cfg.model.clone()),
            Provider::OpenAi => cfg.openai_model.clone(),
        };
        crate::theme::section(ui, &pal, "Asistente", None, |ui| {
            ui.horizontal(|ui| {
                crate::icons::paint(ui, "mode-ai", egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 1.0), Vec2::splat(16.0)), pal.accent);
                ui.add_space(22.0);
                ui.label(RichText::new(&model_name).font(crate::theme::semibold(12.5)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::theme::icon_button(ui, &pal, "settings", 20.0, self.ai.show_settings, "Ajustes del asistente").clicked() {
                        self.ai.show_settings = !self.ai.show_settings;
                    }
                    if ui.small_button("Nueva").tip("Empezar otra conversación").clicked() {
                        self.ai.chat.clear();
                        self.ai.messages.clear();
                        self.ai.error = None;
                        self.ai.rx = None;
                        self.ai.busy = false;
                    }
                });
            });
            if self.ai.show_settings || !has_key {
                ui.add_space(4.0);
                crate::theme::segmented(ui, &pal, &mut cfg.provider, &[(Provider::Anthropic, "Claude (Anthropic)"), (Provider::OpenAi, "Otro modelo")], ui.available_width());
                match cfg.provider {
                    Provider::Anthropic => {
                        ui.horizontal(|ui| {
                            ui.label("Modelo");
                            crate::theme::combo("ai-model").width((w - 80.0).max(120.0)).selected_text(model_name.clone()).show_ui(ui, |ui| {
                                for (id, n) in CLAUDE_MODELS {
                                    ui.selectable_value(&mut cfg.model, id.to_string(), n);
                                }
                            });
                        });
                    }
                    Provider::OpenAi => {
                        egui::Grid::new("ai-openai").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                            ui.label("Modelo");
                            ui.add(egui::TextEdit::singleline(&mut cfg.openai_model).desired_width((w - 90.0).max(100.0)));
                            ui.end_row();
                            ui.label("Dirección");
                            ui.add(egui::TextEdit::singleline(&mut cfg.base_url).desired_width((w - 90.0).max(100.0))).tip("La dirección de la API del servicio (por ejemplo http://localhost:11434/v1 para un modelo en este ordenador)");
                            ui.end_row();
                        });
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Clave");
                    ui.add(egui::TextEdit::singleline(&mut self.ai.key_input).password(true).hint_text(if has_key { "guardada" } else { "pega aquí tu clave" }).desired_width((w - 150.0).max(80.0)));
                    if ui.add_enabled(!self.ai.key_input.trim().is_empty(), egui::Button::new("Guardar")).clicked() {
                        match save_key(cfg.provider, &self.ai.key_input) {
                            Ok(()) => {
                                self.ai.key_known = Some((cfg.provider, true));
                                self.ai.error = None;
                            }
                            Err(e) => self.ai.error = Some(e),
                        }
                        self.ai.key_input.clear();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if has_key { "Clave guardada en el llavero del sistema; nunca se muestra." } else { "Sin clave todavía." }).size(11.0).color(pal.muted));
                    if has_key && ui.small_button("Olvidar").clicked() {
                        forget_key(cfg.provider);
                        self.ai.key_known = Some((cfg.provider, false));
                    }
                });
            }
        });
        if before != (cfg.provider, cfg.model.clone(), cfg.openai_model.clone(), cfg.base_url.clone()) {
            cfg.save();
            self.ai.cfg = Some(cfg.clone());
            self.ai.key_known = None;
        }
        // The conversation.
        let input_h = 118.0;
        let chat_h = (ui.available_height() - input_h - 30.0).max(160.0);
        egui::Frame::NONE.fill(pal.card).corner_radius(10.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("ai-chat").max_height(chat_h).min_scrolled_height(chat_h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                if self.ai.chat.is_empty() {
                    ui.add(egui::Label::new(RichText::new("¿Qué quieres hacer en el documento?").size(12.0).color(pal.muted)).wrap()).tip(crate::keys::os("El asistente ve el Lienzo y lo cambia por ti; cada cambio se deshace con ⌘Z."));
                    ui.add_space(6.0);
                    let mut pick = None;
                    for s in ["Describe lo que hay en el Lienzo", "Haz un cartel con un título grande, un subtítulo y un código QR", "Pasa los colores del Lienzo a una paleta cálida", "Escribe la fórmula de la energía cinética"] {
                        if ui.add(egui::Button::new(RichText::new(s).size(11.5)).wrap()).clicked() {
                            pick = Some(s.to_string());
                        }
                    }
                    if let Some(s) = pick {
                        self.ai_send(s);
                    }
                }
                for line in &self.ai.chat {
                    let (bg, fg) = if line.mine { (pal.accent, Color32::WHITE) } else { (pal.field, pal.ink) };
                    let layout = if line.mine { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                    ui.with_layout(layout, |ui| {
                        egui::Frame::NONE.fill(bg).corner_radius(9.0).inner_margin(egui::Margin::symmetric(9, 6)).show(ui, |ui| {
                            ui.set_max_width(ui.available_width() * 0.86);
                            ui.add(egui::Label::new(RichText::new(&line.text).size(12.5).color(fg)).wrap().selectable(true));
                        });
                    });
                    ui.add_space(4.0);
                }
                if self.ai.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Pensando…").size(12.0).color(pal.muted));
                    });
                }
                if let Some(e) = &self.ai.error {
                    ui.add(egui::Label::new(RichText::new(e).size(11.5).color(pal.warn)).wrap());
                }
            });
        });
        ui.add_space(6.0);
        let mut send = false;
        let hint = crate::keys::os("Escribe aquí… (⌘ Intro envía)");
        let edit = ui.add(egui::TextEdit::multiline(&mut self.ai.input).desired_rows(3).desired_width(ui.available_width()).hint_text(hint));
        if edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command) {
            send = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if self.ai.busy {
                if ui.button("Detener").clicked() {
                    self.ai.rx = None;
                    self.ai.busy = false;
                }
            } else if crate::dialogs_ui::primary(ui, &pal, "Enviar") {
                send = true;
            }
        });
        if send {
            let text = std::mem::take(&mut self.ai.input);
            self.ai_send(text);
        }
    }
}

/// What the assistant is asked to do with a picture of a formula or a graph.
const READ_MATH: &str = "Lee la fórmula matemática o la gráfica de esta imagen (puede estar escrita a mano). Si es una fórmula, responde solo con su código LaTeX, sin $ ni explicaciones. Si es la gráfica de una o varias funciones, responde solo con JSON: {\"graph\": [\"expresión en x\", ...], \"x\": [mín, máx], \"y\": [mín, máx]}.";

impl App {
    /// Sends a picture (PNG) to the assistant to read the formula or graph in it; what it reads
    /// goes on page `page` at `at` (see `math_read_poll`).
    pub(crate) fn ai_read_math(&mut self, png: Vec<u8>, page: usize, at: kurbo::Point) {
        let cfg = self.ai_cfg();
        let Some(key) = read_key(cfg.provider).or_else(|| (cfg.provider == Provider::OpenAi && !cfg.base_url.contains("openai.com")).then(String::new)) else {
            self.math_read_note = Some("Falta configurar el asistente de IA: hazlo en el modo AI (Ajustes del asistente).".into());
            return;
        };
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        let (url, headers, body) = match cfg.provider {
            Provider::Anthropic => (
                "https://api.anthropic.com/v1/messages".to_string(),
                vec![format!("x-api-key: {key}"), "anthropic-version: 2023-06-01".into(), "content-type: application/json".into()],
                json!({"model": cfg.model, "max_tokens": 1024, "messages": [{"role": "user", "content": [
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": b64}},
                    {"type": "text", "text": READ_MATH}
                ]}]}),
            ),
            Provider::OpenAi => {
                let mut h = vec!["content-type: application/json".to_string()];
                if !key.is_empty() {
                    h.push(format!("authorization: Bearer {key}"));
                }
                (
                    format!("{}/chat/completions", cfg.base_url.trim_end_matches('/')),
                    h,
                    json!({"model": cfg.openai_model, "messages": [{"role": "user", "content": [
                        {"type": "text", "text": READ_MATH},
                        {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{b64}")}}
                    ]}]}),
                )
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(post(&url, &headers, &body));
        });
        self.math_read = Some((rx, page, at));
    }

    /// Every pass: what the assistant read from a picture, when it's come: a formula, or a
    /// graph of the functions it saw.
    pub(crate) fn math_read_poll(&mut self, ctx: &egui::Context) {
        let Some((rx, page, at)) = &self.math_read else { return };
        let (page, at) = (*page, *at);
        let res = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(_) => Err("La petición se interrumpió.".into()),
        };
        self.math_read = None;
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                self.math_read_note = Some(e);
                return;
            }
        };
        // The answer's text (either service's way).
        let text = v.get("content").and_then(|c| c.as_array()).and_then(|a| a.iter().find_map(|b| b.get("text").and_then(|t| t.as_str()).map(|t| t.to_string())))
            .or_else(|| v.pointer("/choices/0/message/content").and_then(|t| t.as_str()).map(|t| t.to_string()))
            .unwrap_or_default();
        let text = text.trim().trim_start_matches("```latex").trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim().trim_matches('$').trim().to_string();
        if text.is_empty() {
            self.math_read_note = Some("No se pudo leer nada en la imagen.".into());
            return;
        }
        if let Ok(g) = serde_json::from_str::<Value>(&text) {
            if let Some(list) = g.get("graph").and_then(|l| l.as_array()) {
                let fns: Vec<String> = list.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
                let range = |k: &str, d: [f64; 2]| -> [f64; 2] {
                    g.get(k).and_then(|r| r.as_array()).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])).filter(|r| r[1] > r[0]).unwrap_or(d)
                };
                self.plot_from_reading(page, at, fns, range("x", [-6.0, 6.0]), range("y", [-4.0, 4.0]));
                self.math_read_note = Some("Gráfica leída: ajusta sus funciones en la pestaña Gráfica.".into());
                return;
            }
        }
        // A formula.
        let mut f: crate::mathobj::Formula = self.formula_draft.clone();
        f.src = text;
        f.built = None;
        f.edit_src = None;
        if f.family.is_empty() {
            f.family = crate::mathobj::default_family(&self.fonts);
        }
        let ink = self.formula_ink;
        self.edit("Fórmula leída de una imagen", |t| {
            let id = t.doc.new_id();
            t.insert(page, Node::new(id, "Fórmula", Kind::Shape(ShapeData { geom: Geom::Math(Box::new(f)), fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(at.x, at.y), frame: false })));
            t.sel = vec![id];
        });
        self.math_read_note = Some("Fórmula leída: edítala en el Lienzo con doble clic.".into());
    }
}
