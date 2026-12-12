//! PressCraft's menus: one menu bar for the studios (Vector, Layout, Pixel), drawn by macOS itself (NSMenu through
//! muda, as Apple's guidelines ask) and by egui elsewhere. Its structure follows the reference
//! apps read in research/ (Archivo, Edición, Documento, Texto, Objeto, Capa, Selección, Imagen,
//! Filtro, Ver, Ventana, Ayuda), without their cloud and brand items.

use crate::app::{App, Persona, ViewMode};
use crate::booleans::BoolOp;
use crate::model::{Adj, Align, Caps, ColorMode, WrapMode};
use eframe::egui;

/// What «Exportar» writes. Its names, extensions, groups (the «Formato» list's sections) and
/// each picture format's options are in imgformats.rs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Png,
    Jpeg,
    Pdf,
    Svg,
    /// The vector formats (vecexport.rs; AI is a PDF that design programs open as a drawing).
    Ai,
    Eps,
    Ps,
    Cdr,
    Cmx,
    Wmf,
    Emf,
    Dxf,
    Plt,
    WebP,
    Avif,
    Heif,
    Jxl,
    Gif,
    Tiff,
    Bmp,
    Tga,
    Pcx,
    Pict,
    Wbmp,
    Ico,
    Icns,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Gaussian,
    BoxBlur,
    Motion,
    Radial,
    Sharpen,
    Unsharp,
    HighPass,
    Noise,
    Median,
    Mosaic,
    Emboss,
    Edges,
    Solarize,
    Twirl,
    Pinch,
    Spherize,
    Ripple,
    Wave,
    Offset,
    Clouds,
    Vignette,
    Maximum,
    Minimum,
    OilPaint,
    Halftone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    FillProportional,
    FitProportional,
    ContentToFrame,
    FrameToContent,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    Left,
    HCenter,
    Right,
    Top,
    VCenter,
    Bottom,
    DistH,
    DistV,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    About,
    Settings,
    Quit,
    Help,
    Shortcuts,
    New,
    NewFromClipboard,
    Open,
    OpenRecent(usize),
    Sample,
    Close,
    CloseAll,
    Save,
    SaveAs,
    Revert,
    Place,
    Export,
    QuickExport(ExportKind),
    Package,
    Print,
    DocSetup,
    OpenFontCraft,
    Undo,
    Redo,
    Cut,
    Copy,
    CopyMerged,
    Paste,
    PasteInPlace,
    Delete,
    Duplicate,
    StepRepeat,
    SelectAll,
    Deselect,
    FindReplace,
    FillSelection,
    StrokeSelection,
    FreeTransform,
    AddPage,
    InsertPages,
    DuplicatePage,
    DeletePage,
    MasterView,
    ApplyMaster(Option<usize>),
    ApplyMasterAll(Option<usize>),
    /// The page takes its master's setup (true) or keeps its own (false).
    FollowMaster(bool),
    EditMaster,
    MasterFromPage,
    NewMaster,
    FirstPage,
    PrevPage,
    NextPage,
    LastPage,
    GoToPage,
    MarginsColumns,
    CreateGuides,
    ClearGuides,
    Numbering,
    ImageSize,
    CanvasSize,
    CropToSelection,
    /// The Lienzo cut to the size of every object on it.
    CropToObjects,
    ApplyCrop,
    RotateCanvas(i32),
    FlipCanvas(bool),
    SetColorMode(ColorMode),
    /// An HDR view's exposure: up or down half a stop, or back to 0.
    HdrExposure(i8),
    TransparentBg,
    Flatten,
    FontBigger,
    FontSmaller,
    Bold,
    Italic,
    Underline,
    Strike,
    SetCaps(Caps),
    ChangeCase(u8),
    Superscript,
    Subscript,
    BaselineNormal,
    TextAlign(Align),
    CreateOutlines,
    InsertChar(&'static str),
    FillPlaceholder,
    /// Spaces, tabs and line ends shown in text.
    ToggleHiddenChars,
    /// Text styles from the selection (Affinity's Text Styles menu): 0 new paragraph style, 1
    /// update it, 2 delete it, 3 clear the overrides, 4 new character style, 5 update it, 6 delete it.
    TextStyle(u8),
    /// Text commands of the second pass (InDesign's and Affinity's): 0 footnote, 1 endnote,
    /// 2 edit note, 3 notes' options, 4 table of contents, 5 update contents, 6 baseline grid,
    /// 7 show baseline grid, 8 find font, 9 list level up, 10 down, 11 restart numbering,
    /// 12 import text styles, 13 edit paragraph style, 14 edit character style, 15 new character
    /// style, 16 delete unused styles, 17 bullets, 18 numbers.
    TextMore(u8),
    TextFrameOptions,
    Wrap(WrapMode),
    Unthread,
    ShowTab(u8, u8),
    /// The colour wheel: harmonies of a colour.
    ColorHarmony,
    Group,
    Ungroup,
    Lock,
    UnlockAll,
    Hide,
    ShowAll,
    Arrange(i32),
    AlignObjects(AlignTo),
    FlipH,
    FlipV,
    Rotate(i32),
    TransformDialog,
    /// Advanced repeat of the chosen objects (src/repeat.rs): a kind, or None to take it away.
    Repeat(Option<crate::model::RepeatKind>),
    /// The chosen objects' repeats turned into objects.
    ExpandRepeat,
    /// Keep a colour among the document's swatches (the canvas menu's «Añadir a las muestras»).
    AddColorToSwatches(crate::model::Rgba),
    Boolean(BoolOp),
    CompoundPath,
    /// The selection kept as a symbol (and made one of its instances).
    MakeSymbol,
    /// The selection as a pattern tile kept in the document.
    MakePattern,
    /// The selection as a motif for lines kept in the document.
    MakeMotif,
    /// The selection's outline as an arrowhead (and node marker) for lines kept in the document.
    MakeArrow,
    /// Artistic text set along the chosen path (and back).
    TextOnPath,
    TextOffPath,
    ReleaseCompound,
    ClipMask,
    ReleaseClip,
    /// Unlocks one object (the one under the pointer when the menu opened).
    UnlockNode(u64),
    /// «Editar líneas guía»: the guides' editor, a tab beside Estilos (src/guides.rs).
    EditGuides,
    /// «Crear guías a partir de objetos»: along a chosen straight line, or the edges of the
    /// chosen objects' boxes.
    GuidesFromObjects,
    /// A guide's own menu (Lienzo, guide): edit it in the editor, delete, lock or unlock it.
    GuideCmd(usize, usize, crate::guides::GuideCmd),
    /// Opens «Combinar datos».
    DataMerge,
    /// A table anchored in the text being typed (or the chosen text frame), after its paragraph.
    TableInText,
    /// Shows a section of the Selección's options: Duplicación avanzada (0) or Matriz de
    /// repetición (1).
    ShowSection(u8),
    ExpandStroke,
    ReversePath,
    ClosePath,
    FitContent(Fit),
    DropShadow,
    OuterGlow,
    ClearEffects,
    NewLayer,
    NewPixelLayer,
    NewAdjustment(usize),
    DuplicateLayer,
    DeleteLayer,
    AddMask,
    MaskFromSelection,
    ApplyMask,
    DeleteMask,
    Rasterize,
    MergeDown,
    MergeVisible,
    SelectInverse,
    Feather,
    Grow,
    Shrink,
    SelectAlpha,
    SelectSame(bool),
    Adjust(usize),
    AutoTone,
    AutoContrast,
    AutoColor,
    Desaturate,
    Equalize,
    Filter(FilterKind),
    LastFilter,
    ZoomIn,
    ZoomOut,
    FitPage,
    FitSpread,
    ActualSize,
    ToggleRulers,
    ToggleGuides,
    ToggleGrid,
    ToggleSnap,
    /// One of the snapping options (tools::SnapOpts::NAMES).
    SnapOpt(u8),
    /// Keep the selected shapes in one of the person's shape libraries (None: a new one).
    AddToShapes(Option<usize>),
    ToggleFrameEdges,
    /// Shows or hides the Layers sidebar (left).
    ToggleTools,
    /// Shows or hides the Tools sidebar (right).
    ToggleStudio,
    /// The top bar's drawer: shows or hides both side panels (options and layers) and fits the
    /// page to the room left.
    TogglePanels,
    /// Hides the whole interface, leaving the document centred on the screen; Esc brings it back.
    ToggleHideUi,
    /// Shows or hides the canvas's information overlay (page, zoom, pointer position).
    ToggleInfoBar,
    /// Shows or hides the tools bar (left).
    ToggleToolsBar,
    /// Turns the pop-up help of buttons and tools on or off.
    ToggleTooltips,
    /// Zooms to a percentage of the actual size (100 % is actual size), around the view's centre.
    ZoomTo(u32),
    /// Adds a ready-made object in the middle of the view, selected (Pixelmator's Insert).
    Insert(crate::topbar::InsertKind),
    SetPersona(Persona),
    /// «Crear tabla»: its dialog (General, Opciones, Estilos).
    CreateTable,
    /// A package of the kind chosen in Pack, in the middle of the page.
    InsertPack,
    /// Shows or hides a studio in the toolbar (the modes bar).
    ToggleMode(Persona),
    ManageModes,
    /// Vector, Pixel, Retina or Outline view; the menu's keys switch back to Vector when that view
    /// is already on (as Illustrator's ⌘Y does).
    SetViewMode(ViewMode),
    ToggleViewMode(ViewMode),
    Appearance(Option<bool>),
    Fullscreen,
    Minimize,
    ActivateDoc(usize),
}

pub enum MItem {
    Act { label: String, act: Action, key: Option<&'static str>, checked: Option<bool>, enabled: bool },
    Sep,
    Sub { label: String, items: Vec<MItem> },
}

pub(crate) fn a(label: &str, act: Action, key: Option<&'static str>) -> MItem {
    MItem::Act { label: label.into(), act, key, checked: None, enabled: true }
}
pub(crate) fn ck(label: &str, act: Action, key: Option<&'static str>, on: bool) -> MItem {
    MItem::Act { label: label.into(), act, key, checked: Some(on), enabled: true }
}
/// The snapping list (Visualización ▸ Ajuste, the magnet's chevron): on or off, then what
/// snaps, as Inkscape and Affinity let you choose.
pub(crate) fn snap_items(st: &crate::app::Settings) -> Vec<MItem> {
    let mut v = vec![ck("Ajustar", Action::ToggleSnap, Some("Shift+Cmd+;"), st.snap), MItem::Sep];
    // Every kind, in its group (Inkscape's advanced list).
    let items = &crate::tools::SnapOpts::ITEMS;
    for (g, title) in crate::tools::SnapOpts::GROUPS.iter().enumerate() {
        let list: Vec<MItem> = items.iter().enumerate().filter(|(_, it)| it.group == g).map(|(i, it)| ck(it.name, Action::SnapOpt(i as u8), None, st.snap_to.get(i))).collect();
        if list.is_empty() {
            continue;
        }
        if title.is_empty() || g == 7 {
            v.push(MItem::Sep);
            v.extend(list);
        } else {
            v.push(sub(title, list));
        }
    }
    v
}

pub(crate) fn sub(label: &str, items: Vec<MItem>) -> MItem {
    MItem::Sub { label: label.into(), items }
}
pub(crate) const S: fn() -> MItem = || MItem::Sep;

impl App {
    /// The whole menu bar (without macOS's application menu, which `NativeMenu` adds).
    pub fn menu_model(&self) -> Vec<(String, Vec<MItem>)> {
        use Action as A;
        let st = &self.settings;
        let tab = self.tab();
        let masters: Vec<String> = tab.map(|t| t.doc.masters.iter().map(|m| m.name.clone()).collect()).unwrap_or_default();
        let recent: Vec<MItem> = self.settings.recent.iter().enumerate().map(|(i, p)| a(&p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), A::OpenRecent(i), None)).collect();
        let adjust_items = |layer: bool| -> Vec<MItem> {
            Adj::all().iter().enumerate().map(|(i, adj)| a(&format!("{}…", adj.name()), if layer { A::NewAdjustment(i) } else { A::Adjust(i) }, None)).collect()
        };
        let f = |label: &str, k: FilterKind| a(label, A::Filter(k), None);
        let mut menus = vec![
            (
                "Archivo".to_string(),
                vec![
                    a("Nuevo…", A::New, Some("Cmd+N")),
                    a("Nuevo desde el portapapeles", A::NewFromClipboard, Some("Alt+Shift+Cmd+N")),
                    a("Abrir…", A::Open, Some("Cmd+O")),
                    sub("Abrir reciente", if recent.is_empty() { vec![MItem::Act { label: "Sin documentos recientes".into(), act: A::Open, key: None, checked: None, enabled: false }] } else { recent }),
                    a("Documento de muestra", A::Sample, None),
                    S(),
                    a("Cerrar", A::Close, Some("Cmd+W")),
                    a("Cerrar todo", A::CloseAll, Some("Alt+Cmd+W")),
                    a("Guardar", A::Save, Some("Cmd+S")),
                    a("Guardar como…", A::SaveAs, Some("Shift+Cmd+S")),
                    a("Volver a la versión guardada", A::Revert, None),
                    S(),
                    a("Colocar…", A::Place, Some("Shift+Cmd+P")),
                    a("Combinar datos…", A::DataMerge, None),
                    S(),
                    a("Exportar…", A::Export, Some("Alt+Shift+Cmd+W")),
                    // Every format, in the export window's groups (one this system can't write, dimmed).
                    sub("Exportación rápida", crate::imgformats::GROUPS.iter().enumerate().flat_map(|(g, (_, kinds))| (g > 0).then(S).into_iter().chain(kinds.iter().map(|&k| MItem::Act { label: k.name().into(), act: A::QuickExport(k), key: None, checked: None, enabled: k.unavailable().is_none() }))).collect()),
                    a("Empaquetar…", A::Package, Some("Alt+Shift+Cmd+P")),
                    S(),
                    a("Configuración del documento…", A::DocSetup, Some("Alt+Cmd+P")),
                    a("Gestionar fuentes en FontCraft", A::OpenFontCraft, None),
                    S(),
                    a("Imprimir…", A::Print, Some("Cmd+P")),
                ],
            ),
            (
                "Edición".to_string(),
                vec![
                    a("Deshacer", A::Undo, Some("Cmd+Z")),
                    a("Rehacer", A::Redo, Some("Shift+Cmd+Z")),
                    S(),
                    a("Cortar", A::Cut, Some("Cmd+X")),
                    a("Copiar", A::Copy, Some("Cmd+C")),
                    a("Copiar combinado", A::CopyMerged, Some("Shift+Cmd+C")),
                    a("Pegar", A::Paste, Some("Cmd+V")),
                    a("Pegar en el mismo lugar", A::PasteInPlace, Some("Alt+Shift+Cmd+V")),
                    a("Borrar", A::Delete, None),
                    S(),
                    a("Duplicar", A::Duplicate, Some("Cmd+J")),
                    a("Duplicación avanzada…", A::ShowSection(0), Some("Alt+Cmd+U")),
                    a("Matriz de repetición…", A::ShowSection(1), None),
                    S(),
                    a("Seleccionar todo", A::SelectAll, Some("Cmd+A")),
                    a("Deseleccionar", A::Deselect, Some("Cmd+D")),
                    S(),
                    a("Buscar y reemplazar…", A::FindReplace, Some("Cmd+F")),
                    S(),
                    a("Rellenar selección", A::FillSelection, None),
                    a("Contornear selección", A::StrokeSelection, None),
                    S(),
                    a("Transformación libre", A::FreeTransform, Some("Cmd+T")),
                    sub("Transformar", vec![a("Rotar 90° a la derecha", A::Rotate(90), None), a("Rotar 90° a la izquierda", A::Rotate(-90), None), a("Rotar 180°", A::Rotate(180), None), S(), a("Voltear horizontal", A::FlipH, None), a("Voltear vertical", A::FlipV, None), S(), a("Transformar…", A::TransformDialog, Some("Shift+Cmd+M"))]),
                    S(),
                    a("Atajos de teclado…", A::Shortcuts, Some("Alt+Shift+Cmd+K")),
                ],
            ),
            (
                "Documento".to_string(),
                vec![
                    sub(
                        "Lienzos",
                        vec![
                            a("Añadir Lienzo", A::AddPage, Some("Alt+Cmd+N")),
                            a("Insertar Lienzos…", A::InsertPages, None),
                            a("Duplicar Lienzo", A::DuplicatePage, None),
                            a("Eliminar Lienzo", A::DeletePage, None),
                            S(),
                            a("Primer Lienzo", A::FirstPage, None),
                            a("Lienzo anterior", A::PrevPage, None),
                            a("Lienzo siguiente", A::NextPage, None),
                            a("Último Lienzo", A::LastPage, None),
                            a("Ir a Lienzo…", A::GoToPage, None),
                        ],
                    ),
                    sub("Lienzos maestros", {
                        let mut v = vec![ck("Editar Lienzos maestros", A::MasterView, None, tab.map(|t| t.masters_view).unwrap_or(false)), a("Nuevo Lienzo maestro", A::NewMaster, None), a("Tomar como Lienzo Maestro", A::MasterFromPage, None), a("Editar el Lienzo Maestro de este Lienzo", A::EditMaster, None), S(), a("Aplicar [Ninguno]", A::ApplyMaster(None), None)];
                        for (i, m) in masters.iter().enumerate() {
                            v.push(a(&format!("Aplicar «{m}»"), A::ApplyMaster(Some(i)), None));
                        }
                        if !masters.is_empty() {
                            v.push(S());
                            for (i, m) in masters.iter().enumerate() {
                                v.push(a(&format!("Aplicar «{m}» a todos los Lienzos"), A::ApplyMasterAll(Some(i)), None));
                            }
                        }
                        v
                    }),
                    a("Márgenes y columnas…", A::MarginsColumns, None),
                    a("Crear guías…", A::CreateGuides, None),
                    a("Cuadrícula base…", A::TextMore(6), None),
                    a("Borrar guías del Lienzo", A::ClearGuides, None),
                    a("Numeración de Lienzos…", A::Numbering, None),
                    S(),
                    a("Tamaño de imagen…", A::ImageSize, Some("Alt+Cmd+I")),
                    a("Tamaño del Lienzo…", A::CanvasSize, Some("Alt+Cmd+C")),
                    a("Recortar a la selección", A::CropToSelection, None),
                    a("Recortar a los objetos", A::CropToObjects, None),
                    sub("Rotar Lienzo", vec![a("90° a la derecha", A::RotateCanvas(90), None), a("90° a la izquierda", A::RotateCanvas(-90), None), a("180°", A::RotateCanvas(180), None), S(), a("Voltear Lienzo horizontal", A::FlipCanvas(true), None), a("Voltear Lienzo vertical", A::FlipCanvas(false), None)]),
                    sub("Modo de color", {
                        let m = tab.map(|t| t.doc.color_mode);
                        vec![
                            ck("Color RGB", A::SetColorMode(ColorMode::Rgb), None, m == Some(ColorMode::Rgb)),
                            ck("Color CMYK", A::SetColorMode(ColorMode::Cmyk), None, m == Some(ColorMode::Cmyk)),
                            ck("Color LAB", A::SetColorMode(ColorMode::Lab), None, m == Some(ColorMode::Lab)),
                            ck("Escala de grises", A::SetColorMode(ColorMode::Gray), None, m == Some(ColorMode::Gray)),
                            ck("HDR (RGB de 32 bits)", A::SetColorMode(ColorMode::Hdr), None, m == Some(ColorMode::Hdr)),
                            S(),
                            a("Perfil de color…", A::DocSetup, None),
                        ]
                    }),
                    ck("Fondo transparente", A::TransparentBg, None, tab.and_then(|t| t.pages().get(t.page)).map(|p| p.bg.is_none()).unwrap_or(false)),
                    S(),
                    a("Acoplar", A::Flatten, None),
                ],
            ),
            (
                "Texto".to_string(),
                vec![
                    a("Insertar tabla en el texto", A::TableInText, None),
                    S(),
                    sub("Tamaño", vec![a("Más grande", A::FontBigger, Some("Shift+Cmd+.")), a("Más pequeño", A::FontSmaller, Some("Shift+Cmd+,"))]),
                    sub("Rasgos", vec![a("Negrita", A::Bold, Some("Cmd+B")), a("Cursiva", A::Italic, Some("Cmd+I")), a("Subrayado", A::Underline, Some("Cmd+U")), a("Tachado", A::Strike, None)]),
                    sub("Mayúsculas", vec![a("Ninguna", A::SetCaps(Caps::Normal), None), a("Todo en mayúsculas", A::SetCaps(Caps::All), None), a("Versalitas", A::SetCaps(Caps::Small), None), a("Todo en versalitas", A::SetCaps(Caps::AllSmall), None), S(), a("Cambiar a MAYÚSCULAS", A::ChangeCase(0), None), a("Cambiar a minúsculas", A::ChangeCase(1), None), a("Tipo Título", A::ChangeCase(2), None), a("Tipo frase", A::ChangeCase(3), None)]),
                    sub("Línea de base", vec![a("Superíndice", A::Superscript, Some("Ctrl+Cmd+=")), a("Subíndice", A::Subscript, Some("Ctrl+Cmd+-")), a("Normal", A::BaselineNormal, None)]),
                    sub(
                        "Lista",
                        vec![
                            a("Viñetas", A::TextMore(17), None),
                            a("Números", A::TextMore(18), None),
                            S(),
                            a("Aumentar nivel", A::TextMore(9), Some("Ctrl+Shift+]")),
                            a("Reducir nivel", A::TextMore(10), Some("Ctrl+Shift+[")),
                            a("Reiniciar numeración", A::TextMore(11), None),
                        ],
                    ),
                    sub(
                        "Alineación",
                        vec![
                            a("Izquierda", A::TextAlign(Align::Left), None),
                            a("Centro", A::TextAlign(Align::Center), None),
                            a("Derecha", A::TextAlign(Align::Right), None),
                            S(),
                            a("Justificar, última a la izquierda", A::TextAlign(Align::Justify), None),
                            a("Justificar, última centrada", A::TextAlign(Align::JustifyCenter), None),
                            a("Justificar, última a la derecha", A::TextAlign(Align::JustifyRight), None),
                            a("Justificar todo", A::TextAlign(Align::JustifyAll), None),
                            S(),
                            a("Hacia el lomo", A::TextAlign(Align::ToSpine), None),
                            a("Lejos del lomo", A::TextAlign(Align::AwayFromSpine), None),
                        ],
                    ),
                    S(),
                    a("Carácter", A::ShowTab(0, crate::studio::P_CHARACTER), None),
                    a("Párrafo", A::ShowTab(0, crate::studio::P_PARAGRAPH), None),
                    a("Estilos de texto", A::ShowTab(0, crate::studio::P_STYLES), None),
                    a("Glifos", A::ShowTab(0, crate::studio::P_GLYPHS), None),
                    sub(
                        "Estilos de texto",
                        vec![
                            a("Crear estilo de párrafo", A::TextStyle(0), None),
                            a("Actualizar estilo de párrafo", A::TextStyle(1), None),
                            a("Eliminar estilo de párrafo", A::TextStyle(2), None),
                            a("Borrar modificaciones", A::TextStyle(3), None),
                            S(),
                            a("Crear estilo de carácter", A::TextStyle(4), None),
                            a("Actualizar estilo de carácter", A::TextStyle(5), None),
                            a("Eliminar estilo de carácter", A::TextStyle(6), None),
                            S(),
                            a("Opciones de estilo de párrafo…", A::TextMore(13), None),
                            a("Opciones de estilo de carácter…", A::TextMore(14), None),
                            S(),
                            a("Eliminar estilos no utilizados", A::TextMore(16), None),
                            a("Importar estilos de texto…", A::TextMore(12), None),
                        ],
                    ),
                    S(),
                    a("Buscar fuente…", A::TextMore(8), None),
                    S(),
                    a("Colocar texto en el trazado", A::TextOnPath, None),
                    a("Separar texto del trazado", A::TextOffPath, None),
                    S(),
                    sub(
                        "Notas",
                        vec![
                            a("Insertar nota al pie", A::TextMore(0), None),
                            a("Insertar nota al final", A::TextMore(1), None),
                            a("Editar nota…", A::TextMore(2), None),
                            S(),
                            a("Opciones de notas al pie y al final…", A::TextMore(3), None),
                        ],
                    ),
                    sub("Índices", vec![a("Insertar índice o tabla…", A::TextMore(4), None), a("Insertar entrada de índice…", A::TextMore(41), None), S(), a("Actualizar índices", A::TextMore(5), None)]),
                    sub("Hipervínculos", vec![a("Insertar hipervínculo…", A::TextMore(19), Some("Cmd+K")), a("Quitar hipervínculo", A::TextMore(20), None)]),
                    S(),
                    sub(
                        "Insertar",
                        vec![
                            a("Texto de relleno", A::FillPlaceholder, None),
                            sub(
                                "Campos",
                                vec![
                                    a("Número de Lienzo", A::InsertChar("\u{E010}"), None),
                                    a("Número de Lienzos", A::InsertChar("\u{E011}"), None),
                                    a("Fecha", A::InsertChar("\u{E012}"), None),
                                    a("Título del documento", A::InsertChar("\u{E013}"), None),
                                ],
                            ),
                            sub(
                                "Símbolos",
                                vec![
                                    a("Viñeta •", A::InsertChar("•"), None),
                                    a("Cruz †", A::InsertChar("†"), None),
                                    a("Cruz doble ‡", A::InsertChar("‡"), None),
                                    a("Puntos suspensivos …", A::InsertChar("…"), None),
                                    S(),
                                    a("Interrogación de apertura ¿", A::InsertChar("¿"), None),
                                    a("Exclamación de apertura ¡", A::InsertChar("¡"), None),
                                    S(),
                                    a("Copyright ©", A::InsertChar("©"), None),
                                    a("Marca comercial ™", A::InsertChar("™"), None),
                                    a("Marca registrada ®", A::InsertChar("®"), None),
                                    S(),
                                    a("Marcador de párrafo ¶", A::InsertChar("¶"), None),
                                    a("Marcador de sección §", A::InsertChar("§"), None),
                                ],
                            ),
                            sub(
                                "Matemáticas",
                                vec![
                                    a("Más/menos ±", A::InsertChar("±"), None),
                                    a("Multiplicar ×", A::InsertChar("×"), None),
                                    a("Dividir ÷", A::InsertChar("÷"), None),
                                    S(),
                                    a("Aproximadamente igual ≈", A::InsertChar("≈"), None),
                                    a("No igual ≠", A::InsertChar("≠"), None),
                                    a("Menor o igual ≤", A::InsertChar("≤"), None),
                                    a("Mayor o igual ≥", A::InsertChar("≥"), None),
                                    S(),
                                    a("Grado °", A::InsertChar("°"), None),
                                    a("Por mil ‰", A::InsertChar("‰"), None),
                                    a("Pi π", A::InsertChar("π"), None),
                                    a("Infinito ∞", A::InsertChar("∞"), None),
                                ],
                            ),
                            sub(
                                "Comillas",
                                vec![
                                    a("Angulares « »", A::InsertChar("«»"), None),
                                    a("Doble izquierda “", A::InsertChar("“"), None),
                                    a("Doble derecha ”", A::InsertChar("”"), None),
                                    a("Simple izquierda ‘", A::InsertChar("‘"), None),
                                    a("Simple derecha ’", A::InsertChar("’"), None),
                                    S(),
                                    a("Doble baja „", A::InsertChar("„"), None),
                                    a("Simple baja ‚", A::InsertChar("‚"), None),
                                    a("Angular simple izquierda ‹", A::InsertChar("‹"), None),
                                    a("Angular simple derecha ›", A::InsertChar("›"), None),
                                ],
                            ),
                            sub(
                                "Guiones",
                                vec![
                                    a("Raya —", A::InsertChar("—"), Some("Alt+Shift+-")),
                                    a("Semirraya –", A::InsertChar("–"), Some("Alt+-")),
                                    a("Guion numérico ‒", A::InsertChar("‒"), None),
                                    S(),
                                    a("Guion opcional (separa aquí si hace falta)", A::InsertChar("\u{00AD}"), Some("Shift+Cmd+-")),
                                    a("Guion de no separación", A::InsertChar("\u{2011}"), Some("Alt+Cmd+-")),
                                ],
                            ),
                            sub(
                                "Espacios y tabulaciones",
                                vec![
                                    a("Espacio largo (eme)", A::InsertChar("\u{2003}"), None),
                                    a("Espacio corto (ene)", A::InsertChar("\u{2002}"), None),
                                    S(),
                                    a("Espacio de no separación", A::InsertChar("\u{00A0}"), Some("Alt+Space")),
                                    a("Espacio de no separación estrecho", A::InsertChar("\u{202F}"), None),
                                    S(),
                                    a("Espacio de anchura cero (punto de corte)", A::InsertChar("\u{200B}"), None),
                                    a("Espacio muy fino", A::InsertChar("\u{200A}"), None),
                                    a("Sexto de espacio", A::InsertChar("\u{2006}"), None),
                                    a("Espacio fino", A::InsertChar("\u{2009}"), None),
                                    a("Cuarto de espacio", A::InsertChar("\u{2005}"), None),
                                    a("Tercio de espacio", A::InsertChar("\u{2004}"), None),
                                    a("Espacio de puntuación", A::InsertChar("\u{2008}"), None),
                                    a("Espacio de cifra", A::InsertChar("\u{2007}"), None),
                                    S(),
                                    a("Tabulación", A::InsertChar("\t"), None),
                                ],
                            ),
                            sub(
                                "Saltos",
                                vec![
                                    a("Salto de línea", A::InsertChar("\u{2028}"), Some("Shift+Enter")),
                                    a("Salto de columna", A::InsertChar(crate::compose::COLUMN_BREAK), None),
                                    a("Salto de marco", A::InsertChar(crate::compose::FRAME_BREAK), None),
                                ],
                            ),
                        ],
                    ),
                    ck("Mostrar caracteres ocultos", A::ToggleHiddenChars, Some("Alt+Cmd+I"), st.hidden_chars),
                    S(),
                    a("Opciones de marco de texto…", A::TextFrameOptions, Some("Alt+Cmd+B")),
                    a("Desenlazar marco", A::Unthread, None),
                    sub("Ajuste de texto", vec![a("Sin ajuste", A::Wrap(WrapMode::None), None), a("Ajustar al cuadro delimitador", A::Wrap(WrapMode::Box), None), a("Saltar objeto", A::Wrap(WrapMode::Jump), None)]),
                ],
            ),
            (
                "Objeto".to_string(),
                vec![
                    a("Agrupar", A::Group, Some("Cmd+G")),
                    a("Desagrupar", A::Ungroup, Some("Shift+Cmd+G")),
                    S(),
                    a("Bloquear", A::Lock, Some("Cmd+L")),
                    a("Desbloquear todo", A::UnlockAll, Some("Alt+Cmd+L")),
                    a("Ocultar", A::Hide, Some("Cmd+3")),
                    a("Mostrar todo", A::ShowAll, Some("Alt+Cmd+3")),
                    S(),
                    sub("Organizar", vec![a("Traer al frente", A::Arrange(2), Some("Shift+Cmd+]")), a("Hacia delante", A::Arrange(1), Some("Cmd+]")), a("Hacia atrás", A::Arrange(-1), Some("Cmd+[")), a("Enviar detrás", A::Arrange(-2), Some("Shift+Cmd+["))]),
                    sub(
                        "Alinear",
                        vec![
                            a("Izquierda", A::AlignObjects(AlignTo::Left), None),
                            a("Centro horizontal", A::AlignObjects(AlignTo::HCenter), None),
                            a("Derecha", A::AlignObjects(AlignTo::Right), None),
                            S(),
                            a("Arriba", A::AlignObjects(AlignTo::Top), None),
                            a("Centro vertical", A::AlignObjects(AlignTo::VCenter), None),
                            a("Abajo", A::AlignObjects(AlignTo::Bottom), None),
                            S(),
                            a("Distribuir horizontalmente", A::AlignObjects(AlignTo::DistH), None),
                            a("Distribuir verticalmente", A::AlignObjects(AlignTo::DistV), None),
                        ],
                    ),
                    sub("Geometría", vec![a("Añadir", A::Boolean(BoolOp::Add), None), a("Sustraer", A::Boolean(BoolOp::Subtract), None), a("Intersección", A::Boolean(BoolOp::Intersect), None), a("Excluir", A::Boolean(BoolOp::Xor), None), a("Dividir", A::Boolean(BoolOp::Divide), None)]),
                    S(),
                    a("Crear contornos", A::CreateOutlines, Some("Shift+Cmd+O")),
                    a("Contornear trazado", A::ExpandStroke, None),
                    sub("Trazados", vec![a("Combinar", A::CompoundPath, Some("Cmd+8")), a("Descombinar", A::ReleaseCompound, Some("Alt+Cmd+8")), S(), a("Cerrar trazado", A::ClosePath, None), a("Invertir dirección", A::ReversePath, None)]),
                    sub("Máscara de recorte", vec![a("Crear", A::ClipMask, Some("Cmd+7")), a("Liberar", A::ReleaseClip, Some("Alt+Cmd+7"))]),
                    // Live copies (Illustrator's Object ▸ Repeat, Affinity's power duplicate).
                    sub(
                        "Matriz de repetición",
                        vec![
                            a("Radial", A::Repeat(Some(crate::model::RepeatKind::Radial)), None),
                            a("Cuadrícula", A::Repeat(Some(crate::model::RepeatKind::Grid)), None),
                            a("Simetría", A::Repeat(Some(crate::model::RepeatKind::Mirror)), None),
                            a("Lineal", A::Repeat(Some(crate::model::RepeatKind::Linear)), None),
                            S(),
                            a("Expandir", A::ExpandRepeat, None),
                            a("Quitar", A::Repeat(None), None),
                            S(),
                            a("Opciones de repetición…", A::ShowTab(0, crate::studio::P_TRANSFORM), None),
                        ],
                    ),
                    S(),
                    // Symbols, patterns and line motifs made from the selection (Illustrator's
                    // Object ▸ Pattern ▸ Make and New Symbol, CorelDRAW's symbols and brushes).
                    a("Crear símbolo", A::MakeSymbol, Some("Shift+Cmd+F8")),
                    a("Crear patrón con la selección", A::MakePattern, None),
                    a("Crear motivo de trazado con la selección", A::MakeMotif, None),
                    a("Crear punta de flecha con la selección", A::MakeArrow, None),
                    a("Panel Símbolos", A::ShowTab(0, crate::studio::P_SYMBOLS), None),
                    S(),
                    sub("Encaje", vec![a("Llenar marco proporcionalmente", A::FitContent(Fit::FillProportional), Some("Alt+Shift+Cmd+C")), a("Encajar contenido proporcionalmente", A::FitContent(Fit::FitProportional), Some("Alt+Shift+Cmd+E")), a("Encajar contenido a marco", A::FitContent(Fit::ContentToFrame), None), a("Encajar marco a contenido", A::FitContent(Fit::FrameToContent), None), a("Centrar contenido", A::FitContent(Fit::Center), None)]),
                    sub("Efectos", vec![a("Sombra paralela", A::DropShadow, None), a("Resplandor exterior", A::OuterGlow, None), a("Borrar efectos", A::ClearEffects, None), S(), a("Panel Efectos", A::ShowTab(0, crate::studio::P_EFFECTS), None)]),
                    // Guides (TraceDraw's guidelines editor, in the right bar).
                    S(),
                    MItem::Act { label: "Crear guías a partir de objetos".into(), act: A::GuidesFromObjects, key: None, checked: None, enabled: tab.is_some_and(|t| !t.sel.is_empty()) },
                    MItem::Act { label: "Editar líneas guía".into(), act: A::EditGuides, key: None, checked: None, enabled: tab.is_some() },
                ],
            ),
            (
                "Capa".to_string(),
                vec![
                    a("Nueva capa", A::NewLayer, Some("Shift+Cmd+N")),
                    a("Nueva capa de píxeles", A::NewPixelLayer, None),
                    sub("Nueva capa de ajuste", adjust_items(true)),
                    a("Duplicar capa", A::DuplicateLayer, None),
                    a("Eliminar capa", A::DeleteLayer, None),
                    S(),
                    sub("Máscara de capa", vec![a("Añadir máscara", A::AddMask, None), a("Máscara desde la selección", A::MaskFromSelection, None), a("Aplicar máscara", A::ApplyMask, None), a("Eliminar máscara", A::DeleteMask, None)]),
                    a("Rasterizar", A::Rasterize, None),
                    S(),
                    a("Combinar hacia abajo", A::MergeDown, Some("Cmd+E")),
                    a("Combinar visibles", A::MergeVisible, Some("Shift+Cmd+E")),
                ],
            ),
            (
                "Selección".to_string(),
                vec![
                    a("Todo", A::SelectAll, None),
                    a("Deseleccionar", A::Deselect, None),
                    a("Invertir selección", A::SelectInverse, Some("Shift+Cmd+I")),
                    S(),
                    a("Desvanecer…", A::Feather, None),
                    a("Expandir…", A::Grow, None),
                    a("Contraer…", A::Shrink, None),
                    a("Selección desde la capa", A::SelectAlpha, None),
                    S(),
                    a("Mismo color de relleno", A::SelectSame(true), None),
                    a("Mismo color de trazo", A::SelectSame(false), None),
                ],
            ),
            (
                "Imagen".to_string(),
                vec![
                    sub("Ajustes", adjust_items(false)),
                    S(),
                    a("Tono automático", A::AutoTone, Some("Shift+Cmd+L")),
                    a("Contraste automático", A::AutoContrast, Some("Alt+Shift+Cmd+L")),
                    a("Color automático", A::AutoColor, Some("Shift+Cmd+B")),
                    a("Desaturar", A::Desaturate, Some("Shift+Cmd+U")),
                    a("Ecualizar", A::Equalize, None),
                    S(),
                    a("Tamaño de imagen…", A::ImageSize, None),
                    a("Tamaño del Lienzo…", A::CanvasSize, None),
                    a("Recortar a la selección", A::CropToSelection, None),
                    a("Recortar a los objetos", A::CropToObjects, None),
                ],
            ),
            (
                "Filtro".to_string(),
                vec![
                    a("Último filtro", A::LastFilter, Some("Alt+Cmd+F")),
                    S(),
                    sub("Desenfocar", vec![f("Desenfoque gaussiano…", FilterKind::Gaussian), f("Desenfoque de rectángulo…", FilterKind::BoxBlur), f("Desenfoque de movimiento…", FilterKind::Motion), f("Desenfoque radial…", FilterKind::Radial)]),
                    sub("Enfocar", vec![f("Enfocar…", FilterKind::Sharpen), f("Máscara de enfoque…", FilterKind::Unsharp), f("Paso alto…", FilterKind::HighPass)]),
                    sub("Ruido", vec![f("Añadir ruido…", FilterKind::Noise), f("Mediana…", FilterKind::Median)]),
                    sub("Distorsionar", vec![f("Molinete…", FilterKind::Twirl), f("Encoger…", FilterKind::Pinch), f("Esferizar…", FilterKind::Spherize), f("Rizo…", FilterKind::Ripple), f("Onda…", FilterKind::Wave), f("Desplazamiento…", FilterKind::Offset)]),
                    sub("Estilizar", vec![f("Relieve…", FilterKind::Emboss), f("Hallar bordes", FilterKind::Edges), f("Solarizar", FilterKind::Solarize), f("Pintura al óleo…", FilterKind::OilPaint)]),
                    sub("Pixelizar", vec![f("Mosaico…", FilterKind::Mosaic), f("Semitono de color…", FilterKind::Halftone)]),
                    sub("Interpretar", vec![f("Nubes", FilterKind::Clouds), f("Viñeta…", FilterKind::Vignette)]),
                    sub("Otro", vec![f("Máximo…", FilterKind::Maximum), f("Mínimo…", FilterKind::Minimum)]),
                ],
            ),
            (
                "Ver".to_string(),
                vec![
                    a("Acercar", A::ZoomIn, Some("Cmd+=")),
                    a("Alejar", A::ZoomOut, Some("Cmd+-")),
                    a("Encajar Lienzo en la ventana", A::FitPage, Some("Cmd+0")),
                    a("Encajar pliego en la ventana", A::FitSpread, Some("Alt+Cmd+0")),
                    a("Tamaño real (100 %)", A::ActualSize, Some("Cmd+1")),
                    a("200 %", A::ZoomTo(200), Some("Cmd+2")),
                    S(),
                    sub("Modo", {
                        let shown = st.visible_modes();
                        let mut v: Vec<MItem> = Persona::ALL.iter().enumerate().filter(|(_, p)| shown.contains(p)).map(|(i, p)| ck(p.name(), A::SetPersona(*p), ["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9"].get(i).copied(), self.persona == *p)).collect();
                        v.push(S());
                        v.push(sub("Mostrar en la barra", Persona::ALL.iter().map(|p| ck(p.name(), A::ToggleMode(*p), None, shown.contains(p))).collect()));
                        v.push(a("Modos…", A::ManageModes, None));
                        v
                    }),
                    sub(
                        "Modo de vista",
                        vec![
                            ck("Vector", A::SetViewMode(ViewMode::Vector), None, self.view_mode == ViewMode::Vector),
                            ck("Píxeles", A::ToggleViewMode(ViewMode::Pixel), Some("Alt+Cmd+Y"), self.view_mode == ViewMode::Pixel),
                            ck("Píxeles (Retina)", A::ToggleViewMode(ViewMode::Retina), Some("Alt+Shift+Cmd+Y"), self.view_mode == ViewMode::Retina),
                            ck("Contorno", A::ToggleViewMode(ViewMode::Outline), Some("Cmd+Y"), self.view_mode == ViewMode::Outline),
                        ],
                    ),
                    // An HDR document's colours above white: the view's exposure brings them in.
                    sub(
                        "Exposición HDR",
                        vec![
                            MItem::Act { label: "Aumentar ½ paso".into(), act: A::HdrExposure(1), key: None, checked: None, enabled: tab.map(|t| t.doc.color_mode == ColorMode::Hdr).unwrap_or(false) },
                            MItem::Act { label: "Reducir ½ paso".into(), act: A::HdrExposure(-1), key: None, checked: None, enabled: tab.map(|t| t.doc.color_mode == ColorMode::Hdr).unwrap_or(false) },
                            MItem::Act { label: "Restablecer (0)".into(), act: A::HdrExposure(0), key: None, checked: None, enabled: tab.map(|t| t.doc.color_mode == ColorMode::Hdr).unwrap_or(false) },
                        ],
                    ),
                    S(),
                    ck("Reglas", A::ToggleRulers, Some("Cmd+R"), st.rulers),
                    ck("Guías, márgenes y columnas", A::ToggleGuides, Some("Cmd+;"), st.guides),
                    ck("Cuadrícula", A::ToggleGrid, Some("Cmd+'"), st.grid),
                    ck("Cuadrícula base", A::TextMore(7), Some("Alt+Cmd+'"), tab.map(|t| t.doc.baseline_grid.show).unwrap_or(false)),
                    sub("Ajuste", snap_items(st)),
                    ck("Bordes de marco", A::ToggleFrameEdges, Some("Ctrl+Cmd+H"), st.frame_edges),
                    S(),
                    // The bars and panels, as the top bar's chevron lists them.
                    ck("Barra de herramientas", A::ToggleToolsBar, Some("Ctrl+Cmd+T"), st.tools_bar),
                    ck("Opciones de herramientas", A::ToggleStudio, Some("Ctrl+Cmd+O"), st.right_open),
                    ck("Capas", A::ToggleTools, Some("Ctrl+Cmd+S"), st.left_open),
                    ck("Barra de información", A::ToggleInfoBar, None, st.info_bar),
                    ck("Información emergente", A::ToggleTooltips, None, st.tooltips),
                    a("Ocultar la interfaz (Tab; Esc la muestra)", A::ToggleHideUi, None),
                    S(),
                    sub("Apariencia", vec![ck("Según el sistema", A::Appearance(None), None, st.dark.is_none()), ck("Clara", A::Appearance(Some(false)), None, st.dark == Some(false)), ck("Oscura", A::Appearance(Some(true)), None, st.dark == Some(true))]),
                    S(),
                    a("Pantalla completa", A::Fullscreen, Some("Ctrl+Cmd+F")),
                ],
            ),
            (
                "Ventana".to_string(),
                {
                    let mut v = vec![
                        a("Color", A::ShowTab(0, crate::studio::P_COLOR), None),
                        a("Muestras", A::ShowTab(0, crate::studio::P_SWATCHES), None),
                        a("Armonías…", A::ColorHarmony, None),
                        a("Capas", A::ShowTab(0, crate::studio::P_LAYERS), None),
                        a("Efectos", A::ShowTab(0, crate::studio::P_EFFECTS), None),
                        a("Transformar", A::ShowTab(0, crate::studio::P_TRANSFORM), None),
                        a("Alinear", A::ShowTab(0, crate::studio::P_ALIGN), None),
                        a("Carácter", A::ShowTab(0, crate::studio::P_CHARACTER), None),
                        a("Párrafo", A::ShowTab(0, crate::studio::P_PARAGRAPH), None),
                        a("Navegador", A::ShowTab(0, crate::studio::P_NAVIGATOR), None),
                        a("Historial", A::ShowTab(0, crate::studio::P_HISTORY), None),
                        S(),
                        a("Minimizar", A::Minimize, Some("Cmd+M")),
                    ];
                    if !self.docs.is_empty() {
                        v.push(S());
                        for (i, d) in self.docs.iter().enumerate() {
                            v.push(ck(&d.title(), A::ActivateDoc(i), None, i == self.active));
                        }
                    }
                    v
                },
            ),
            ("Ayuda".to_string(), vec![a("Ayuda de PressCraft", A::Help, None), a("Atajos de teclado", A::Shortcuts, None), S(), a("Acerca de PressCraft", A::About, None)]),
        ];
        // Form: Revisión first in Texto (LibreOffice's and OnlyOffice's review tools).
        if self.persona == Persona::Layout {
            if let Some(m) = menus.iter_mut().find(|m| m.0 == "Texto") {
                let auto = self.settings.auto_spell;
                let review = sub(
                    "Revisión",
                    vec![
                        a("Ortografía…", A::TextMore(30), None),
                        ck("Revisión automática", A::TextMore(31), None, auto),
                        a("Sinónimos…", A::TextMore(32), None),
                        sub("Idioma", vec![a("Para la selección…", A::TextMore(33), None), a("Para el párrafo…", A::TextMore(34), None), a("Para todo el texto…", A::TextMore(35), None)]),
                        a("Contador de palabras…", A::TextMore(36), None),
                        a("Corrección automática…", A::TextMore(37), None),
                        a("Texto automático…", A::TextMore(38), None),
                        a("Numeración de párrafos…", A::TextMore(39), None),
                        a("Numeración de renglones…", A::TextMore(40), None),
                        a("Configuración de notas al pie…", A::TextMore(3), None),
                    ],
                );
                m.1.splice(0..0, [review, S()]);
            }
        }
        for (_, items) in &mut menus {
            self.gate_items(items);
        }
        if !cfg!(target_os = "macos") {
            if let Some(m) = menus.iter_mut().find(|m| m.0 == "Edición") {
                m.1.push(S());
                m.1.push(a("Ajustes…", A::Settings, Some("Cmd+,")));
            }
            if let Some(m) = menus.iter_mut().find(|m| m.0 == "Archivo") {
                m.1.push(S());
                m.1.push(a("Salir", A::Quit, Some("Cmd+Q")));
            }
        }
        menus
    }

    /// The menu bar drawn with egui (systems without a global menu bar).
    pub fn egui_menu_bar(&mut self, ui: &mut egui::Ui) {
        let model = self.menu_model();
        let mut chosen: Option<Action> = None;
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in &model {
                ui.menu_button(title, |ui| menu_list(ui, items, &mut chosen));
            }
        });
        if let Some(a) = chosen {
            let ctx = ui.ctx().clone();
            self.action(a, &ctx);
        }
    }

    /// Keyboard shortcuts: the menu items' (where the system doesn't handle them) and the
    /// single-key ones (tools, delete, nudge, brush size, Tab for panels).
    pub fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            self.tab_keys.clear();
            return;
        }
        // Graph: a chosen node takes the keyboard (Tab adds a child, ↩ a sibling, ⌫ deletes,
        // the arrows walk the diagram, typing replaces its text).
        if self.graph_keys(ctx) {
            return;
        }
        // Tab and Shift+Tab, taken from the input in raw_input_hook.
        for shift in std::mem::take(&mut self.tab_keys) {
            self.action(if shift { Action::TogglePanels } else { Action::ToggleHideUi }, ctx);
        }
        // The menus' shortcuts. With the system's menu bar (macOS) a shortcut it takes never
        // reaches here; any that does (no menu bar, or one the menu let through) runs the same.
        let typing = ctx.text_edit_focused() || self.tab().is_some_and(|t| t.text.is_some()) || self.math_edit.is_some();
        if !ctx.text_edit_focused() {
            let model = self.menu_model();
            let mut hits = vec![];
            collect_shortcuts(&model.iter().flat_map(|(_, i)| i.iter()).collect::<Vec<_>>(), &mut hits);
            // egui takes ⌘Z for ⇧⌘Z too (it ignores extra ⇧ and ⌥): the shortcuts with more
            // modifier keys go first, so ⇧⌘Z redoes and ⌘Z undoes.
            hits.sort_by_key(|(key, _)| std::cmp::Reverse(parse_shortcut(key).map(|s| s.modifiers.shift as u8 + s.modifiers.alt as u8 + s.modifiers.ctrl as u8 + s.modifiers.command as u8).unwrap_or(0)));
            for (key, act) in hits {
                // Text on the canvas keeps its own copy, cut, paste and select all.
                if typing && matches!(act, Action::Copy | Action::Cut | Action::Paste | Action::SelectAll) {
                    continue;
                }
                if let Some(sc) = parse_shortcut(key) {
                    if ctx.input_mut(|i| i.consume_shortcut(&sc)) {
                        self.action(act, ctx);
                        return;
                    }
                }
            }
        }
        // Copy, cut and paste reach egui as their own events, not as keys (egui turns ⌘C, ⌘X and
        // ⌘V — Ctrl elsewhere — into them): the document's commands when no text takes them.
        if !typing {
            let clip: Vec<Action> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Copy => Some(Action::Copy),
                        egui::Event::Cut => Some(Action::Cut),
                        egui::Event::Paste(_) => Some(Action::Paste),
                        _ => None,
                    })
                    .collect()
            });
            if let Some(a) = clip.into_iter().next() {
                self.action(a, ctx);
                return;
            }
        }
        // A formula being edited on the Lienzo takes the keys; so does text.
        if self.math_keys(ctx) {
            return;
        }
        if self.text_keys(ctx) {
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let space = ctx.input(|i| i.key_down(egui::Key::Space));
        self.space_down = space;
        let (keys, mods) = ctx.input(|i| {
            let ks: Vec<egui::Key> = i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }).collect();
            (ks, i.modifiers)
        });
        for key in keys {
            use egui::Key as K;
            if mods.command || mods.ctrl {
                continue;
            }
            match key {
                // Esc brings the hidden interface back before doing anything else (Tab, which
                // hides it, is handled above).
                K::Escape if self.hide_ui => self.action(Action::ToggleHideUi, ctx),
                // Esc ends a guide's rotation mode.
                K::Escape if self.turn_active().is_some() => self.guide_ui.turn = None,
                // Esc leaves node editing for the selection (the shape stays chosen).
                K::Escape if self.tool() == crate::tools::Tool::Node => {
                    self.node_sel = None;
                    self.node_more.clear();
                    self.set_tool(crate::tools::Tool::Move);
                }
                K::Escape => {
                    if self.threading.take().is_some() {
                        self.hint.clear();
                    } else if matches!(self.drag, crate::tools::Drag::SelShape { .. }) {
                        self.drag = crate::tools::Drag::None;
                    } else if self.crop.take().is_some() {
                    } else {
                        self.finish_pen();
                        if let Some(t) = self.tab_mut() {
                            t.sel.clear();
                        }
                    }
                }
                K::Enter => {
                    if self.tool() == crate::tools::Tool::Crop && self.crop.is_some() {
                        self.action(Action::ApplyCrop, ctx);
                    } else if matches!(self.drag, crate::tools::Drag::SelShape { tool: crate::tools::Tool::PolyLasso, .. }) {
                        self.close_poly_lasso();
                    } else {
                        // A finished curve stays chosen with the selection tool.
                        let drawing = self.tool() == crate::tools::Tool::Pen && self.tab().is_some_and(|t| t.pen.is_some());
                        self.finish_pen();
                        if drawing && self.tab().is_some_and(|t| !t.sel.is_empty()) {
                            self.set_tool(crate::tools::Tool::Move);
                        }
                    }
                }
                K::Backspace | K::Delete => {
                    if let (crate::tools::Tool::Node, Some((id, _, _))) = (self.tool(), self.node_sel) {
                        // Every node chosen goes (from the last, so the others keep their place).
                        let mut chosen = self.nodes_chosen(id);
                        chosen.sort();
                        chosen.reverse();
                        self.edit("Eliminar nodo", |t| {
                            if let Some(crate::model::Node { kind: crate::model::Kind::Shape(crate::model::ShapeData { geom: crate::model::Geom::Path(p), .. }), .. }) = t.doc.get_mut(id) {
                                for (si, ni) in chosen {
                                    if let Some(s) = p.subs.get_mut(si) {
                                        if ni < s.nodes.len() && s.nodes.len() > 2 {
                                            s.nodes.remove(ni);
                                        }
                                    }
                                }
                            }
                        });
                        self.node_sel = None;
                        self.node_more.clear();
                    } else if self.tab().map(|t| t.psel.is_some() && t.active_pixel().is_some()).unwrap_or(false) {
                        self.clear_pixels_in_selection();
                    } else {
                        self.action(Action::Delete, ctx);
                    }
                }
                K::ArrowLeft | K::ArrowRight | K::ArrowUp | K::ArrowDown => {
                    let step = if mods.shift { 10.0 } else { 1.0 };
                    let d = match key {
                        K::ArrowLeft => (-step, 0.0),
                        K::ArrowRight => (step, 0.0),
                        K::ArrowUp => (0.0, -step),
                        _ => (0.0, step),
                    };
                    self.nudge(d.0, d.1);
                }
                K::OpenBracket => self.brush.size = (self.brush.size / 1.15).max(1.0),
                K::CloseBracket => self.brush.size = (self.brush.size * 1.15).min(2500.0),
                K::X => std::mem::swap(&mut self.fg, &mut self.bg),
                K::D if self.persona == Persona::Pixel => {
                    self.fg = crate::model::Rgba::BLACK;
                    self.bg = crate::model::Rgba::WHITE;
                }
                _ => {
                    // Tool keys: the studio's tool with that letter; Shift+key cycles through the
                    // tools sharing it (as photo editors do).
                    if let Some(ch) = key_char(key) {
                        let list: Vec<crate::tools::Tool> = crate::tools::tools_for(self.persona).into_iter().filter(|t| crate::tools::info(*t).key == ch).collect();
                        if !list.is_empty() {
                            let cur = self.tool();
                            // Without Shift the key picks the tool its button last used.
                            let remembered = list.iter().copied().find(|t| crate::tools::group_of(self.persona, *t).and_then(|g| self.group_pick.get(g.name)) == Some(t));
                            let next = match list.iter().position(|t| *t == cur) {
                                Some(i) if mods.shift => list[(i + 1) % list.len()],
                                Some(_) => cur,
                                None => remembered.unwrap_or(list[0]),
                            };
                            self.set_tool(next);
                        }
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn has_native_menu(&self) -> bool {
        self.native_menu.is_some()
    }
    #[cfg(not(target_os = "macos"))]
    fn has_native_menu(&self) -> bool {
        false
    }

    /// Menu choices from macOS's menu bar; also rebuilds it when its state changed.
    #[cfg(target_os = "macos")]
    pub fn poll_native_menu(&mut self, ctx: &egui::Context) {
        let model = self.menu_model();
        let sig = signature(&model);
        if let Some(nm) = &mut self.native_menu {
            if nm.sig != sig {
                nm.rebuild(&model);
                nm.sig = sig;
            }
        }
        let ids: Vec<String> = std::mem::take(&mut *native::QUEUE.lock().unwrap());
        for id in ids {
            let act = self.native_menu.as_ref().and_then(|nm| nm.lookup(&id));
            if let Some(act) = act {
                self.menu_action(act, ctx);
            }
        }
    }

    /// A menu command from the system menu: text fields in panels keep their own copy, paste,
    /// select all and undo.
    #[cfg(target_os = "macos")]
    fn menu_action(&mut self, act: Action, ctx: &egui::Context) {
        // Only a text field being typed in takes them (a slider or button that has the focus
        // doesn't: the document's copy, cut and paste run).
        if ctx.text_edit_focused() {
            let m = egui::Modifiers::COMMAND;
            let key_ev = |k: egui::Key, mods: egui::Modifiers| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: mods };
            let ev = match act {
                Action::Copy => Some(vec![egui::Event::Copy]),
                Action::Cut => Some(vec![egui::Event::Cut]),
                Action::Paste => arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()).map(|t| vec![egui::Event::Paste(t)]),
                Action::SelectAll => Some(vec![key_ev(egui::Key::A, m)]),
                Action::Undo => Some(vec![key_ev(egui::Key::Z, m)]),
                Action::Redo => Some(vec![key_ev(egui::Key::Z, m | egui::Modifiers::SHIFT)]),
                _ => None,
            };
            if let Some(ev) = ev {
                self.pending_events.extend(ev);
                ctx.request_repaint();
                return;
            }
        }
        // Text on the canvas: copy, cut, paste and select all work on it.
        if self.tab().map(|t| t.text.is_some()).unwrap_or(false) {
            let ev = match act {
                Action::Copy => Some(egui::Event::Copy),
                Action::Cut => Some(egui::Event::Cut),
                Action::Paste => arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()).map(egui::Event::Paste),
                Action::SelectAll => Some(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }),
                _ => None,
            };
            if let Some(ev) = ev {
                self.pending_events.push(ev);
                ctx.request_repaint();
                return;
            }
        }
        if self.dialog.is_some() && !matches!(act, Action::Quit | Action::Minimize | Action::Fullscreen) {
            return;
        }
        self.action(act, ctx);
    }
}

pub fn draw_menu_items(ui: &mut egui::Ui, items: &[MItem], chosen: &mut Option<Action>) {
    menu_list(ui, items, chosen)
}

/// A menu's items, scrolling when the window is too short to show them all (long menus such as
/// Texto on a small screen never run past the window's edge; macOS's own menu bar scrolls by
/// itself).
fn menu_list(ui: &mut egui::Ui, items: &[MItem], chosen: &mut Option<Action>) {
    let max_h = (ui.ctx().content_rect().height() - 48.0).max(160.0);
    egui::ScrollArea::vertical().max_height(max_h).auto_shrink([true, true]).show(ui, |ui| draw_items(ui, items, chosen));
}

fn draw_items(ui: &mut egui::Ui, items: &[MItem], chosen: &mut Option<Action>) {
    for it in items {
        match it {
            MItem::Sep => {
                ui.separator();
            }
            MItem::Sub { label, items } => {
                // The submenu arrow is the system's chevron (the font's "›"), not a triangle.
                egui::containers::menu::SubMenuButton::from_button(egui::Button::new(label.as_str()).right_text("›")).ui(ui, |ui| menu_list(ui, items, chosen));
            }
            MItem::Act { label, act, key, checked, enabled } => {
                let text = match checked {
                    Some(true) => format!("✓ {label}"),
                    Some(false) => format!("   {label}"),
                    None => label.clone(),
                };
                let mut b = egui::Button::new(text);
                if let Some(k) = key {
                    b = b.shortcut_text(pretty_key(k));
                }
                if ui.add_enabled(*enabled, b).clicked() {
                    *chosen = Some(act.clone());
                    ui.close();
                }
            }
        }
    }
}

fn collect_shortcuts(items: &[&MItem], out: &mut Vec<(&'static str, Action)>) {
    for it in items {
        match it {
            MItem::Act { key: Some(k), act, enabled: true, .. } => out.push((k, act.clone())),
            MItem::Sub { items, .. } => collect_shortcuts(&items.iter().collect::<Vec<_>>(), out),
            _ => {}
        }
    }
}

/// "Alt+Shift+Cmd+S" → ⌥⇧⌘S on Apple systems, Ctrl+Alt+Mayús+S elsewhere (src/keys.rs).
pub fn pretty_key(k: &str) -> String {
    crate::keys::shortcut_label(k)
}

fn parse_shortcut(k: &str) -> Option<egui::KeyboardShortcut> {
    crate::keys::egui_shortcut(k)
}

fn key_char(k: egui::Key) -> Option<char> {
    let n = k.name();
    if n.len() == 1 {
        n.chars().next().map(|c| c.to_ascii_uppercase())
    } else if k == egui::Key::Backslash {
        Some('\\')
    } else {
        None
    }
}

fn signature(model: &[(String, Vec<MItem>)]) -> String {
    fn rec(items: &[MItem], s: &mut String) {
        for it in items {
            match it {
                MItem::Act { label, checked, enabled, .. } => {
                    s.push_str(label);
                    s.push(match checked {
                        Some(true) => '1',
                        Some(false) => '0',
                        None => '-',
                    });
                    s.push(if *enabled { 'e' } else { 'd' });
                }
                MItem::Sep => s.push('|'),
                MItem::Sub { label, items } => {
                    s.push_str(label);
                    s.push('{');
                    rec(items, s);
                    s.push('}');
                }
            }
        }
    }
    let mut s = String::new();
    for (t, items) in model {
        s.push_str(t);
        rec(items, &mut s);
    }
    s
}

#[cfg(target_os = "macos")]
pub use native::NativeMenu;

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use muda::{accelerator::Accelerator, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
    use std::sync::Mutex;

    pub static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub struct NativeMenu {
        pub menu: Menu,
        pub actions: Vec<Action>,
        pub sig: String,
    }

    impl NativeMenu {
        pub fn install(ctx: &egui::Context) -> Option<NativeMenu> {
            let ctx2 = ctx.clone();
            muda::MenuEvent::set_event_handler(Some(move |e: muda::MenuEvent| {
                if let Ok(mut q) = QUEUE.lock() {
                    q.push(e.id.0.clone());
                }
                ctx2.request_repaint();
            }));
            Some(NativeMenu { menu: Menu::new(), actions: vec![], sig: String::new() })
        }

        pub fn lookup(&self, id: &str) -> Option<Action> {
            let i: usize = id.strip_prefix("pc")?.parse().ok()?;
            self.actions.get(i).cloned()
        }

        fn add(&mut self, parent: &Submenu, items: &[MItem]) {
            for it in items {
                match it {
                    MItem::Sep => {
                        let _ = parent.append(&PredefinedMenuItem::separator());
                    }
                    MItem::Sub { label, items } => {
                        let s = Submenu::new(label, true);
                        self.add(&s, items);
                        let _ = parent.append(&s);
                    }
                    MItem::Act { label, act, key, checked, enabled } => {
                        let id = format!("pc{}", self.actions.len());
                        self.actions.push(act.clone());
                        let accel: Option<Accelerator> = key.and_then(|k| k.replace("Cmd", "CmdOrCtrl").parse().ok());
                        match checked {
                            Some(on) => {
                                let _ = parent.append(&CheckMenuItem::with_id(id, label, *enabled, *on, accel));
                            }
                            None => {
                                let _ = parent.append(&MenuItem::with_id(id, label, *enabled, accel));
                            }
                        }
                    }
                }
            }
        }

        pub fn rebuild(&mut self, model: &[(String, Vec<MItem>)]) {
            self.actions.clear();
            let menu = Menu::new();
            let app_menu = Submenu::new("PressCraft", true);
            self.add(&app_menu, &[MItem::Act { label: "Acerca de PressCraft".into(), act: Action::About, key: None, checked: None, enabled: true }, MItem::Sep, MItem::Act { label: "Ajustes…".into(), act: Action::Settings, key: Some("Cmd+,"), checked: None, enabled: true }, MItem::Sep]);
            let _ = app_menu.append(&PredefinedMenuItem::services(Some("Servicios")));
            let _ = app_menu.append(&PredefinedMenuItem::separator());
            let _ = app_menu.append(&PredefinedMenuItem::hide(Some("Ocultar PressCraft")));
            let _ = app_menu.append(&PredefinedMenuItem::hide_others(Some("Ocultar otras")));
            let _ = app_menu.append(&PredefinedMenuItem::show_all(Some("Mostrar todo")));
            let _ = app_menu.append(&PredefinedMenuItem::separator());
            self.add(&app_menu, &[MItem::Act { label: "Salir de PressCraft".into(), act: Action::Quit, key: Some("Cmd+Q"), checked: None, enabled: true }]);
            let _ = menu.append(&app_menu);
            for (title, items) in model {
                let s = Submenu::new(title, true);
                self.add(&s, items);
                if title == "Ventana" {
                    let _ = s.append(&PredefinedMenuItem::separator());
                    let _ = s.append(&PredefinedMenuItem::bring_all_to_front(Some("Traer todo al frente")));
                }
                let _ = menu.append(&s);
                if title == "Ventana" {
                    s.set_as_windows_menu_for_nsapp();
                }
                if title == "Ayuda" {
                    s.set_as_help_menu_for_nsapp();
                }
            }
            menu.init_for_nsapp();
            self.menu = menu;
        }
    }
}
