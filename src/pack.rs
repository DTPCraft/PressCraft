//! Pack: packaging dielines, as templatemaker.nl and Pacdora make them, in PressCraft's look. A
//! package is an object of any document (Geom::Pack): the flat net of a box drawn from its
//! measurements — its panels, the folds between them (creases, dashed), its outline (the cut),
//! glue areas and the bleed — which also folds up in 3D with the document's artwork on its
//! faces. Its dieline exports on its own to PDF (spot inks «Corte» and «Hendido»), DXF and SVG
//! for cutting tables and plotters.
//!
//! Every template builds a tree of panels: each one hinged to its parent along a fold, folding
//! a given angle away from the printed side. The cut is every panel edge that isn't a fold, the
//! creases are the folds, and the 3D model folds each panel round its hinge, stage by stage.
//! Solids, pyramids and prisms find which free edges meet when folded and give one of each pair
//! a glue tab.

use crate::chart::{Prim, TextPrim};
use crate::model::Rgba;
use crate::text::FontDb;
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Point, Rect, Shape, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MM: f64 = 72.0 / 25.4;

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a }
}

// ---------------------------------------------------------------------------------------------
// What a package is

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PackKind {
    /// Folding carton with tucks at opposite sides (reverse tuck end).
    #[default]
    TuckReverse,
    /// Folding carton with both tucks on the back (straight tuck end).
    TuckStraight,
    /// Mailer: a tray with walls, glued corners and a hinged lid with a front tuck.
    Mailer,
    /// Two-piece box: a base tray and a slightly larger lid.
    LidBase,
    /// Open tray with glued corners.
    Tray,
    /// Pillow pack: two faces with curved ends.
    Pillow,
    Envelope,
    /// Paper bag with side gussets, a folded hem and a closed bottom.
    Bag,
    /// Matchbox: a drawer and its sleeve.
    Matchbox,
    Pyramid,
    /// Polygonal box: n sides, a lid and a bottom.
    Prism,
    Cylinder,
    /// The Platonic solids (Package::solid).
    Polyhedron,
    /// A coffin: six walls round a coffin's outline, a lid and a bottom.
    Coffin,
    /// A heart: a curved wall round a heart, a lid and a bottom.
    Heart,
    /// A gable-top carton (milk, juice): a tube with a roof and a top fin.
    MilkCarton,
    /// A box with sloping walls (wider at the top) and a hinged lid with a tuck.
    TrapezoidLid,
    /// An egg-shaped (ovoid) box with a curved wall.
    Oval,
    /// A box with an arched top: rounded side walls and a curved lid that wraps over them.
    Curved,
    /// A star-shaped box: walls round a five-pointed star, a lid and a bottom.
    Star,
    /// A folding carton with a crash-lock (auto-lock) bottom: glued triangles on the side flaps
    /// pull the bottom into place when the box is opened. Tuck top.
    AutoBottom,
    /// A folding carton with a 1-2-3 (snap-lock) bottom: four flaps that lock without glue. Tuck
    /// top.
    SnapBottom,
    /// A regular slotted container (FEFCO 0201): four flaps at the top and the bottom.
    Slotted,
    /// A roll-end tuck-front mailer: double side walls that roll in and lock, no glue.
    RollMailer,
    /// A carrier with a handle on top (FEFCO 0217): two handle panels with hand holes, 1-2-3
    /// bottom.
    Handle,
    /// A tuck box with a double hang tab and a euro slot (and an optional window).
    Hanging,
    /// A counter display: a tray with sloping sides, a low front and a tall back with a header.
    Display,
    /// A cone or a frustum (a cup, a party hat), optionally closed at either end.
    Cone,
    /// A wedge for a slice of cake: a base tray and a lid slightly larger.
    CakeSlice,
    /// Two polygonal pyramids joined at their bases, like a gem.
    Gem,
    /// A polygonal tray whose walls aren't glued, held up by its lid.
    Exploding,
    /// A shopping bag: side gussets, a reinforced hem with holes for cord handles, a bottom.
    ShoppingBag,
}

impl PackKind {
    pub const ALL: [PackKind; 32] = [
        PackKind::TuckReverse,
        PackKind::TuckStraight,
        PackKind::Mailer,
        PackKind::LidBase,
        PackKind::Tray,
        PackKind::Pillow,
        PackKind::Envelope,
        PackKind::Bag,
        PackKind::Matchbox,
        PackKind::Pyramid,
        PackKind::Prism,
        PackKind::Cylinder,
        PackKind::Polyhedron,
        PackKind::Coffin,
        PackKind::Heart,
        PackKind::MilkCarton,
        PackKind::TrapezoidLid,
        PackKind::Oval,
        PackKind::Curved,
        PackKind::Star,
        PackKind::AutoBottom,
        PackKind::SnapBottom,
        PackKind::Slotted,
        PackKind::RollMailer,
        PackKind::Handle,
        PackKind::Hanging,
        PackKind::Display,
        PackKind::Cone,
        PackKind::CakeSlice,
        PackKind::Gem,
        PackKind::Exploding,
        PackKind::ShoppingBag,
    ];
    pub fn name(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "Caja de solapas invertidas",
            PackKind::TuckStraight => "Caja de solapas rectas",
            PackKind::Mailer => "Caja de envío",
            PackKind::LidBase => "Caja con tapa",
            PackKind::Tray => "Bandeja",
            PackKind::Pillow => "Caja almohada",
            PackKind::Envelope => "Sobre",
            PackKind::Bag => "Bolsa de papel",
            PackKind::Matchbox => "Caja de cerillas",
            PackKind::Pyramid => "Pirámide",
            PackKind::Prism => "Caja poligonal",
            PackKind::Cylinder => "Cilindro",
            PackKind::Polyhedron => "Poliedro",
            PackKind::Coffin => "Ataúd",
            PackKind::Heart => "Corazón",
            PackKind::MilkCarton => "Caja de leche",
            PackKind::TrapezoidLid => "Caja trapezoidal con tapa",
            PackKind::Oval => "Caja ovoide",
            PackKind::Curved => "Caja curva",
            PackKind::Star => "Estrella decorativa",
            PackKind::AutoBottom => "Caja de fondo automático",
            PackKind::SnapBottom => "Caja de fondo 1-2-3",
            PackKind::Slotted => "Caja americana",
            PackKind::RollMailer => "Caja de envío autoarmable",
            PackKind::Handle => "Caja con asa",
            PackKind::Hanging => "Caja con colgador",
            PackKind::Display => "Expositor de mostrador",
            PackKind::Cone => "Cono",
            PackKind::CakeSlice => "Porción de tarta",
            PackKind::Gem => "Caja gema",
            PackKind::Exploding => "Caja explosiva",
            PackKind::ShoppingBag => "Bolsa de compras",
        }
    }
    /// The name under its tile.
    pub fn short(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "Invertidas",
            PackKind::TuckStraight => "Rectas",
            PackKind::Mailer => "Envío",
            PackKind::LidBase => "Con tapa",
            PackKind::Tray => "Bandeja",
            PackKind::Pillow => "Almohada",
            PackKind::Envelope => "Sobre",
            PackKind::Bag => "Bolsa",
            PackKind::Matchbox => "Cerillas",
            PackKind::Pyramid => "Pirámide",
            PackKind::Prism => "Poligonal",
            PackKind::Cylinder => "Cilindro",
            PackKind::Polyhedron => "Poliedro",
            PackKind::Coffin => "Ataúd",
            PackKind::Heart => "Corazón",
            PackKind::MilkCarton => "Leche",
            PackKind::TrapezoidLid => "Trapecio",
            PackKind::Oval => "Ovoide",
            PackKind::Curved => "Curva",
            PackKind::Star => "Estrella",
            PackKind::AutoBottom => "Automático",
            PackKind::SnapBottom => "Fondo 1-2-3",
            PackKind::Slotted => "Americana",
            PackKind::RollMailer => "Autoarmable",
            PackKind::Handle => "Con asa",
            PackKind::Hanging => "Colgador",
            PackKind::Display => "Expositor",
            PackKind::Cone => "Cono",
            PackKind::CakeSlice => "Porción",
            PackKind::Gem => "Gema",
            PackKind::Exploding => "Explosiva",
            PackKind::ShoppingBag => "Compras",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "pack-tuck",
            PackKind::TuckStraight => "pack-tuck-straight",
            PackKind::Mailer => "pack-mailer",
            PackKind::LidBase => "pack-lid",
            PackKind::Tray => "pack-tray",
            PackKind::Pillow => "pack-pillow",
            PackKind::Envelope => "pack-envelope",
            PackKind::Bag => "pack-bag",
            PackKind::Matchbox => "pack-matchbox",
            PackKind::Pyramid => "pack-pyramid",
            PackKind::Prism => "pack-prism",
            PackKind::Cylinder => "pack-cylinder",
            PackKind::Polyhedron => "pack-poly",
            PackKind::Coffin => "pack-coffin",
            PackKind::Heart => "pack-heart",
            PackKind::MilkCarton => "pack-milk",
            PackKind::TrapezoidLid => "pack-trapezoid",
            PackKind::Oval => "pack-oval",
            PackKind::Curved => "pack-curved",
            PackKind::Star => "pack-star",
            PackKind::AutoBottom => "pack-autobottom",
            PackKind::SnapBottom => "pack-snapbottom",
            PackKind::Slotted => "pack-slotted",
            PackKind::RollMailer => "pack-rollmailer",
            PackKind::Handle => "pack-handle",
            PackKind::Hanging => "pack-hanging",
            PackKind::Display => "pack-display",
            PackKind::Cone => "pack-cone",
            PackKind::CakeSlice => "pack-cake",
            PackKind::Gem => "pack-gem",
            PackKind::Exploding => "pack-exploding",
            PackKind::ShoppingBag => "pack-shopbag",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "La caja plegable más común: tapa arriba en la trasera y fondo en el frente, cada uno con su solapa; solapas guardapolvo en los laterales.",
            PackKind::TuckStraight => "Como la de solapas invertidas, con la tapa y el fondo en el mismo panel (la trasera).",
            PackKind::Mailer => "Bandeja con paredes y esquinas pegadas, y una tapa con bisagra que cierra con una solapa delantera y orejas laterales.",
            PackKind::LidBase => "Dos piezas: una bandeja de base y una tapa algo mayor (su alto es la solapa).",
            PackKind::Tray => "Bandeja abierta con cuatro paredes y esquinas pegadas.",
            PackKind::Pillow => "Dos caras con extremos curvos que se cierran solos; el alto es su grosor.",
            PackKind::Envelope => "Sobre de cuatro solapas: laterales, inferior y la de cierre en pico.",
            PackKind::Bag => "Bolsa con fuelles laterales, dobladillo arriba y fondo cerrado con solapas.",
            PackKind::Matchbox => "Un cajón y su funda, que se monta alrededor y lo deja deslizar.",
            PackKind::Pyramid => "Pirámide de base regular (los lados que elijas) con pestañas de pegado.",
            PackKind::Prism => "Caja de n lados iguales, con tapa y fondo poligonales y pestañas.",
            PackKind::Cylinder => "Tubo con tapas redondas y dientes de pegado.",
            PackKind::Polyhedron => "Sólidos platónicos: tetraedro, cubo, octaedro, dodecaedro e icosaedro, con pestañas.",
            PackKind::Coffin => "Ataúd de bandeja y tapa (algo mayor): paredes dobles que se pliegan hacia dentro, sin pegamento.",
            PackKind::Heart => "Corazón de base y tapa: cada una, un tubo con dientes de pegado entre dos tapas (la de fuera y la de dentro).",
            PackKind::MilkCarton => "Envase de tejado a dos aguas (leche, zumo): un tubo pegado, el techo del alto que elijas y una aleta de cierre.",
            PackKind::TrapezoidLid => "Prisma trapezoidal: arriba y abajo de distinto tamaño, tapa con solapa, guardapolvos y hueco para el pulgar.",
            PackKind::Oval => "Caja con forma de huevo, de base y tapa: tubos con dientes de pegado entre dos tapas.",
            PackKind::Curved => "Caja de solapas con los laterales curvos (pliegues en arco), tapa con solapa y hueco para el pulgar.",
            PackKind::Star => "Caja estrella de las puntas que elijas, tapa y fondo con pestañas y un agujero para colgarla.",
            PackKind::AutoBottom => "Caja de solapas cuyo fondo se arma solo al abrirla: triángulos pegados en las solapas laterales. Arriba, tapa con solapa.",
            PackKind::SnapBottom => "Caja de solapas con fondo 1-2-3: cuatro solapas que encajan entre sí sin pegamento. Arriba, tapa con solapa.",
            PackKind::Slotted => "Caja de cartón con cuatro solapas arriba y abajo que se juntan en el centro (o se solapan) y pegado lateral.",
            PackKind::RollMailer => "Caja de envío sin pegamento: laterales dobles que se enrollan hacia dentro y se traban; tapa con orejas y solapa.",
            PackKind::Handle => "Caja con asa: dos paneles con agujero que se juntan arriba, laterales triangulares y fondo 1-2-3.",
            PackKind::Hanging => "Caja de solapas con colgador doble y agujero para gancho, y ventana opcional en el frente.",
            PackKind::Display => "Bandeja de exposición: laterales en diagonal, frente bajo y trasera alta con cartel; solapas pegadas.",
            PackKind::Cone => "Cono o tronco de cono (vaso, sombrero, pantalla); con diámetro de arriba 0 es un cono entero. Fondo y tapa opcionales.",
            PackKind::CakeSlice => "Cuña para una porción de tarta: base sin pegamento y tapa algo mayor con huecos para los dedos.",
            PackKind::Gem => "Dos pirámides unidas por la base, como una gema: corona y pabellón del alto que elijas, con pestañas.",
            PackKind::Exploding => "Base poligonal con paredes sueltas que sujeta la tapa: al quitarla, las paredes se abren hacia fuera.",
            PackKind::ShoppingBag => "Bolsa con fuelles, dobladillo reforzado con agujeros para asas de cordón y fondo cerrado con solapas.",
        }
    }
    /// The names of the measurements it uses (largo, ancho, alto), None when not used.
    pub fn dims(self) -> [Option<&'static str>; 3] {
        match self {
            PackKind::Envelope => [Some("Ancho"), None, Some("Alto")],
            PackKind::Pillow => [Some("Largo"), Some("Ancho"), Some("Grosor")],
            PackKind::Pyramid => [Some("Lado de la base"), None, Some("Alto")],
            PackKind::Prism => [Some("Lado"), None, Some("Alto")],
            PackKind::Cylinder => [Some("Diámetro"), None, Some("Alto")],
            PackKind::Polyhedron => [Some("Arista"), None, None],
            PackKind::Star => [Some("Diámetro"), None, Some("Alto")],
            PackKind::TrapezoidLid => [Some("Largo abajo"), Some("Ancho abajo"), Some("Alto")],
            PackKind::Cone => [Some("Diámetro arriba"), Some("Diámetro abajo"), Some("Alto")],
            PackKind::CakeSlice => [Some("Largo"), None, Some("Alto")],
            PackKind::Gem | PackKind::Exploding => [Some("Diámetro"), None, Some("Alto")],
            _ => [Some("Largo"), Some("Ancho"), Some("Alto")],
        }
    }
    /// Its solapa setting's name (the tuck, the lid's height...), None when it has none.
    pub fn tuck_name(self) -> Option<&'static str> {
        match self {
            PackKind::TuckReverse | PackKind::TuckStraight => Some("Solapa"),
            PackKind::LidBase => Some("Alto de la tapa"),
            PackKind::TrapezoidLid | PackKind::Curved => Some("Solapa"),
            PackKind::MilkCarton => Some("Aleta"),
            PackKind::Bag | PackKind::ShoppingBag => Some("Dobladillo"),
            PackKind::AutoBottom | PackKind::SnapBottom | PackKind::Hanging => Some("Solapa"),
            _ => None,
        }
    }
    /// Whether it has a glue flap whose width can be set.
    pub fn has_glue(self) -> bool {
        matches!(
            self,
            PackKind::TuckReverse
                | PackKind::TuckStraight
                | PackKind::Pillow
                | PackKind::Bag
                | PackKind::Matchbox
                | PackKind::Prism
                | PackKind::Cylinder
                | PackKind::Heart
                | PackKind::MilkCarton
                | PackKind::Oval
                | PackKind::Star
                | PackKind::Curved
                | PackKind::AutoBottom
                | PackKind::SnapBottom
                | PackKind::Slotted
                | PackKind::Handle
                | PackKind::Hanging
                | PackKind::Cone
                | PackKind::CakeSlice
                | PackKind::Gem
                | PackKind::Exploding
                | PackKind::ShoppingBag
        )
    }
    /// Its own settings beyond largo, ancho and alto: name, unit («mm», «%», «°» or none), the
    /// range and the value that suits it.
    pub fn extras(self) -> [Option<(&'static str, &'static str, f64, f64, f64)>; 4] {
        match self {
            PackKind::Coffin => [Some(("Alto de la tapa", "mm", 5.0, 300.0, 20.0)), Some(("Holgura de la tapa", "%", 0.0, 20.0, 7.0)), None, None],
            PackKind::Heart => [Some(("Alto de la tapa", "mm", 5.0, 300.0, 30.0)), Some(("Holgura de la tapa", "%", 0.0, 20.0, 3.0)), Some(("Forma", "%", 25.0, 90.0, 55.0)), Some(("Inclinación", "°", 15.0, 75.0, 45.0))],
            PackKind::Oval => [Some(("Alto de la tapa", "mm", 5.0, 300.0, 25.0)), Some(("Holgura de la tapa", "%", 0.0, 20.0, 3.0)), Some(("Forma de huevo", "%", 0.0, 40.0, 16.0)), None],
            PackKind::MilkCarton => [Some(("Alto del tejado", "mm", 3.0, 200.0, 25.0)), Some(("Esquinas redondeadas", "mm", 0.0, 30.0, 8.0)), None, None],
            PackKind::TrapezoidLid => [Some(("Largo arriba", "mm", 5.0, 2000.0, 120.0)), Some(("Ancho arriba", "mm", 5.0, 2000.0, 80.0)), Some(("Hueco para el pulgar", "mm", 0.0, 60.0, 15.0)), Some(("Guardapolvo", "mm", 0.0, 100.0, 15.0))],
            PackKind::Curved => [Some(("Curva", "mm", -30.0, 30.0, 5.0)), Some(("Hueco para el pulgar", "mm", 0.0, 60.0, 10.0)), None, None],
            PackKind::Star => [Some(("Puntas", "", 3.0, 12.0, 5.0)), Some(("Agujero para colgar", "mm", 0.0, 30.0, 7.0)), Some(("Hondo de las puntas", "%", 20.0, 80.0, 45.0)), None],
            PackKind::AutoBottom | PackKind::SnapBottom => [Some(("Ventana", "%", 0.0, 85.0, 0.0)), None, None, None],
            PackKind::Slotted => [Some(("Solape de las solapas", "%", 0.0, 100.0, 0.0)), None, None, None],
            PackKind::RollMailer => [Some(("Hueco para el pulgar", "mm", 0.0, 60.0, 0.0)), None, None, None],
            PackKind::Handle => [Some(("Alto del asa", "mm", 15.0, 300.0, 45.0)), Some(("Ancho del agujero", "mm", 0.0, 300.0, 70.0)), None, None],
            PackKind::Hanging => [Some(("Alto del colgador", "mm", 10.0, 200.0, 35.0)), Some(("Ventana", "%", 0.0, 85.0, 0.0)), None, None],
            PackKind::Display => [Some(("Alto del frente", "mm", 5.0, 1000.0, 35.0)), Some(("Cartel", "mm", 0.0, 600.0, 60.0)), None, None],
            // «sel»: chosen with buttons, not typed (none, the bottom, both ends).
            PackKind::Cone => [Some(("Tapas", "sel", 0.0, 2.0, 0.0)), None, None, None],
            PackKind::CakeSlice => [Some(("Ángulo", "°", 10.0, 120.0, 30.0)), Some(("Holgura de la tapa", "%", 0.0, 20.0, 7.0)), Some(("Hueco para el pulgar", "mm", 0.0, 60.0, 15.0)), None],
            PackKind::Gem => [Some(("Alto de la corona", "%", 10.0, 90.0, 50.0)), None, None, None],
            PackKind::Exploding => [Some(("Alto de la tapa", "mm", 5.0, 300.0, 30.0)), Some(("Holgura de la tapa", "%", 0.0, 20.0, 5.0)), None, None],
            PackKind::ShoppingBag => [Some(("Separación de las asas", "mm", 10.0, 1000.0, 110.0)), Some(("Agujeros", "mm", 0.0, 20.0, 6.0)), None, None],
            _ => [None; 4],
        }
    }
    /// Measurements that suit it (largo, ancho, alto, solapa; mm).
    pub fn preset(self) -> (f64, f64, f64, f64) {
        match self {
            PackKind::TuckReverse | PackKind::TuckStraight => (60.0, 30.0, 100.0, 15.0),
            PackKind::Mailer => (160.0, 110.0, 50.0, 15.0),
            PackKind::LidBase => (120.0, 80.0, 50.0, 25.0),
            PackKind::Tray => (140.0, 90.0, 35.0, 15.0),
            PackKind::Pillow => (110.0, 70.0, 26.0, 15.0),
            PackKind::Envelope => (162.0, 0.0, 114.0, 15.0),
            PackKind::Bag => (180.0, 80.0, 240.0, 25.0),
            PackKind::Matchbox => (52.0, 36.0, 14.0, 15.0),
            PackKind::Pyramid => (70.0, 0.0, 80.0, 15.0),
            PackKind::Prism => (40.0, 0.0, 90.0, 15.0),
            PackKind::Cylinder => (70.0, 0.0, 100.0, 15.0),
            PackKind::Polyhedron => (40.0, 0.0, 0.0, 15.0),
            PackKind::Coffin => (168.0, 56.0, 46.0, 15.0),
            PackKind::Heart => (100.0, 90.0, 40.0, 15.0),
            PackKind::MilkCarton => (80.0, 80.0, 140.0, 18.0),
            PackKind::TrapezoidLid => (90.0, 60.0, 50.0, 20.0),
            PackKind::Oval => (110.0, 80.0, 45.0, 15.0),
            PackKind::Curved => (60.0, 40.0, 100.0, 20.0),
            PackKind::Star => (140.0, 0.0, 40.0, 15.0),
            PackKind::AutoBottom => (70.0, 50.0, 120.0, 15.0),
            PackKind::SnapBottom => (80.0, 40.0, 120.0, 15.0),
            PackKind::Slotted => (300.0, 200.0, 200.0, 15.0),
            PackKind::RollMailer => (220.0, 150.0, 60.0, 15.0),
            PackKind::Handle => (160.0, 80.0, 100.0, 15.0),
            PackKind::Hanging => (70.0, 30.0, 110.0, 15.0),
            PackKind::Display => (160.0, 120.0, 90.0, 15.0),
            PackKind::Cone => (40.0, 100.0, 120.0, 15.0),
            PackKind::CakeSlice => (140.0, 0.0, 40.0, 15.0),
            PackKind::Gem => (100.0, 0.0, 150.0, 15.0),
            PackKind::Exploding => (100.0, 0.0, 80.0, 15.0),
            PackKind::ShoppingBag => (250.0, 110.0, 320.0, 40.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Material {
    #[default]
    White,
    Kraft,
    Flute,
    Grey,
}

impl Material {
    pub const ALL: [Material; 4] = [Material::White, Material::Kraft, Material::Flute, Material::Grey];
    pub fn name(self) -> &'static str {
        match self {
            Material::White => "Cartulina blanca",
            Material::Kraft => "Cartulina kraft",
            Material::Flute => "Cartón microcanal",
            Material::Grey => "Cartón gris",
        }
    }
    /// Its usual thickness (mm).
    pub fn thickness(self) -> f64 {
        match self {
            Material::White => 0.4,
            Material::Kraft => 0.5,
            Material::Flute => 1.5,
            Material::Grey => 1.0,
        }
    }
    /// Its colour outside (unprinted) and inside.
    pub fn colors(self) -> (Rgba, Rgba) {
        match self {
            Material::White => (Rgba::hex(0xFFFFFF), Rgba::hex(0xEDE9DF)),
            Material::Kraft => (Rgba::hex(0xC0915F), Rgba::hex(0xB58658)),
            Material::Flute => (Rgba::hex(0xF4F1EA), Rgba::hex(0xCFAE7E)),
            Material::Grey => (Rgba::hex(0xE4E2DC), Rgba::hex(0xA5A39C)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Solid {
    Tetra,
    #[default]
    Cube,
    Octa,
    Dodeca,
    Icosa,
}

impl Solid {
    pub const ALL: [Solid; 5] = [Solid::Tetra, Solid::Cube, Solid::Octa, Solid::Dodeca, Solid::Icosa];
    pub fn name(self) -> &'static str {
        match self {
            Solid::Tetra => "Tetraedro",
            Solid::Cube => "Cubo",
            Solid::Octa => "Octaedro",
            Solid::Dodeca => "Dodecaedro",
            Solid::Icosa => "Icosaedro",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Solid::Tetra => "Tetra",
            Solid::Cube => "Cubo",
            Solid::Octa => "Octa",
            Solid::Dodeca => "Dodeca",
            Solid::Icosa => "Icosa",
        }
    }
    /// Its dihedral angle (degrees): a fold turns 180° less it.
    fn dihedral(self) -> f64 {
        match self {
            Solid::Tetra => 70.528_779,
            Solid::Cube => 90.0,
            Solid::Octa => 109.471_221,
            Solid::Dodeca => 116.565_051,
            Solid::Icosa => 138.189_685,
        }
    }
}

/// A package: what it is, its measurements (points) and how its dieline is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Package {
    pub kind: PackKind,
    /// Largo, ancho and alto (or the kind's own measures: see PackKind::dims).
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub material: Material,
    /// The board's thickness (points).
    pub thickness: f64,
    /// The measurements are the inside of the box (else its outside).
    pub inside: bool,
    /// The tuck's depth (the lid's height, a bag's hem).
    pub tuck: f64,
    /// The glue flap's width.
    pub glue: f64,
    /// A pyramid's or polygonal box's sides.
    pub sides: u32,
    pub solid: Solid,
    pub bleed: f64,
    pub show_bleed: bool,
    pub show_glue: bool,
    pub labels: bool,
    pub dims_text: bool,
    pub cut: Rgba,
    pub crease: Rgba,
    pub line_w: f64,
    /// The kind's own settings (PackKind::extras; lengths in points), once set.
    #[serde(default)]
    pub extra: [f64; 4],
    #[serde(default)]
    pub extra_set: bool,
    #[serde(skip)]
    pub built: Option<Arc<Net>>,
}

impl Default for Package {
    fn default() -> Self {
        Package::new(PackKind::TuckReverse)
    }
}

impl Package {
    /// Its kind's own setting `i` (lengths in points): the value that suits it until one is set.
    pub fn ex(&self, i: usize) -> f64 {
        let Some(Some((_, unit, _, _, preset))) = self.kind.extras().get(i).copied() else { return 0.0 };
        if self.extra_set {
            self.extra[i]
        } else if unit == "mm" {
            preset * MM
        } else {
            preset
        }
    }
    /// Sets its kind's own setting `i` (lengths in points), keeping the others as they show.
    pub fn set_ex(&mut self, i: usize, v: f64) {
        if !self.extra_set {
            let now: Vec<f64> = (0..4).map(|k| self.ex(k)).collect();
            self.extra.copy_from_slice(&now);
            self.extra_set = true;
        }
        if i < 4 {
            self.extra[i] = v;
        }
    }
    pub fn new(kind: PackKind) -> Package {
        let (l, w, h, tuck) = kind.preset();
        Package {
            kind,
            l: l * MM,
            w: w * MM,
            h: h * MM,
            material: Material::White,
            thickness: Material::White.thickness() * MM,
            inside: true,
            tuck: tuck * MM,
            glue: 15.0 * MM,
            sides: 6,
            solid: Solid::Cube,
            bleed: 3.0 * MM,
            show_bleed: true,
            show_glue: true,
            labels: true,
            dims_text: true,
            cut: Rgba::hex(0xE6007E),
            crease: Rgba::hex(0x009FE3),
            line_w: 0.6,
            extra: [0.0; 4],
            extra_set: false,
            built: None,
        }
    }
    /// Another kind, with measurements that suit it.
    pub fn set_kind(&mut self, kind: PackKind) {
        let (l, w, h, tuck) = kind.preset();
        self.kind = kind;
        self.l = l * MM;
        self.w = w * MM;
        self.h = h * MM;
        self.tuck = tuck * MM;
        if kind == PackKind::Pyramid {
            self.sides = 4;
        }
        if matches!(kind, PackKind::Prism | PackKind::Gem | PackKind::Exploding) {
            self.sides = 6;
        }
    }
    /// Kinds measured exactly as drawn (no board thickness added or taken).
    pub fn exact(&self) -> bool {
        matches!(self.kind, PackKind::Polyhedron | PackKind::Pyramid | PackKind::Envelope | PackKind::Gem | PackKind::Cone)
    }
    pub fn content_key(&self) -> u64 {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write(serde_json::to_string(self).unwrap_or_default().as_bytes());
        h.finish()
    }
    /// Its net, when it's up to date.
    pub fn built_now(&self) -> Option<&Arc<Net>> {
        self.built.as_ref().filter(|b| b.key == self.content_key())
    }
    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built_now().is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }
    /// Its net as it is now (built when it changed).
    pub fn net(&self, fonts: &FontDb) -> Arc<Net> {
        match self.built_now() {
            Some(b) => b.clone(),
            None => Arc::new(self.build(fonts)),
        }
    }
    /// Its box: the net (and the bleed when shown), its own units.
    pub fn bounds(&self) -> Rect {
        self.built.as_ref().map(|b| b.bounds).filter(|b| b.width() > 0.0).unwrap_or(Rect::new(0.0, 0.0, self.l.max(10.0) * 2.0, self.h.max(10.0)))
    }
    /// The panel sizes from the measurements: the inside measures grow by the board's
    /// thickness, the outside ones shrink by it.
    fn eff(&self) -> (f64, f64, f64) {
        let t = if self.exact() { 0.0 } else { self.thickness.max(0.0) };
        let k = if self.inside { t } else { -t };
        ((self.l + k).max(2.0), (self.w + k).max(2.0), (self.h + k).max(2.0))
    }
    /// «60 × 30 × 100 mm (interior) · Cartulina blanca 0,4 mm».
    pub fn summary(&self) -> String {
        let d = self.kind.dims();
        let vals: Vec<String> = [self.l, self.w, self.h].iter().zip(d.iter()).filter(|(_, n)| n.is_some()).map(|(v, _)| mm_text(*v)).collect();
        let what = match self.kind {
            PackKind::Polyhedron => format!("{} · arista {} mm", self.solid.name(), mm_text(self.l)),
            _ => format!("{} mm{}", vals.join(" × "), if self.exact() { "" } else if self.inside { " (interior)" } else { " (exterior)" }),
        };
        format!("{} · {what} · {} {} mm", self.kind.name(), self.material.name(), mm_text(self.thickness))
    }
}

/// «12,5» for 12.5 mm (given in points).
pub fn mm_text(pt: f64) -> String {
    let v = (pt / MM * 10.0).round() / 10.0;
    let s = if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v:.1}") };
    s.replace('.', ",")
}

// ---------------------------------------------------------------------------------------------
// The net

/// One panel of a net: its outline, the panel it's hinged to and the hinge (net units), how far
/// it folds (degrees, away from the printed side) and when (stage: 0 first).
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub name: String,
    pub outline: BezPath,
    /// Its corners when it's a polygon (glue tabs are found on them).
    pub poly: Option<Vec<Point>>,
    pub parent: Option<usize>,
    pub hinge: (Point, Point),
    pub angle: f64,
    pub stage: u8,
    pub glue: bool,
    /// A curved fold (a cylinder's facets): no crease drawn.
    pub soft: bool,
    /// A curved crease drawn instead of the straight hinge.
    pub crease: Option<BezPath>,
    /// How many layers deep it lies once folded (0: outside; a tuck or a dust flap under a face
    /// is 1, a flap under that 2...): the 3D view shows the faces over what they cover.
    pub layer: u8,
}

/// Where a separate piece goes when folded: turned round `axis` through `pivot` by `angle`
/// degrees, then moved by `shift` (all in proportion to the fold).
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub panel: usize,
    pub axis: V3,
    pub angle: f64,
    pub pivot: V3,
    pub shift: V3,
}

/// Which way is up once folded.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Up {
    /// The net's top (tubes standing like the net is drawn).
    #[default]
    NegY,
    /// Away from the printed side (trays and pyramids: their base down).
    NegZ,
    /// Towards the printed side (a matchbox: its sleeve's top up).
    PosZ,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub key: u64,
    pub panels: Vec<Panel>,
    pub roots: Vec<Root>,
    pub up: Up,
    /// The cut: the outline and any slits, as continuous lines.
    pub cuts: Vec<BezPath>,
    pub creases: Vec<BezPath>,
    /// The printed area: every panel (one path; fill it with the non-zero rule).
    pub area: BezPath,
    pub bleed: BezPath,
    pub bleed_line: Vec<BezPath>,
    /// What it's drawn with: bleed and glue tints, creases, cuts and labels.
    pub prims: Vec<Prim>,
    pub bounds: Rect,
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn poly(pts: &[Point]) -> BezPath {
    let mut b = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(*p);
        } else {
            b.line_to(*p);
        }
    }
    b.close_path();
    b
}

fn rect_pts(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point> {
    vec![pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]
}

/// A quadratic curve's control point so that it passes through `apex` midway.
fn bulge(a: Point, b: Point, apex: Point) -> Point {
    let m = a.midpoint(b);
    m + (apex - m) * 2.0
}

/// The points of a flattened path, one list per subpath.
fn flat(path: &BezPath, tol: f64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = vec![];
    let mut cur: Vec<Point> = vec![];
    kurbo::flatten(path.elements().iter().cloned(), tol, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            cur.push(p);
        }
        PathEl::LineTo(p) => {
            // No point twice in a row (an edge must have a length).
            if cur.last().is_none_or(|q| q.distance(p) > 1e-7) {
                cur.push(p);
            }
        }
        PathEl::ClosePath => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push(cur);
    }
    // A closed outline doesn't repeat its first point at the end.
    for sub in &mut out {
        while sub.len() > 2 && sub[0].distance(*sub.last().unwrap()) <= 1e-7 {
            sub.pop();
        }
    }
    out.retain(|s| s.len() > 1 && s.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    out
}

fn signed_area(p: &[Point]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u.x * v.y - v.x * u.y;
    }
    a / 2.0
}

fn centroid(path: &BezPath) -> Point {
    let pts: Vec<Point> = flat(path, 0.5).into_iter().flatten().collect();
    if pts.is_empty() {
        return Point::ZERO;
    }
    let n = pts.len() as f64;
    Point::new(pts.iter().map(|p| p.x).sum::<f64>() / n, pts.iter().map(|p| p.y).sum::<f64>() / n)
}

/// A polygon pushed outwards by `d` (mitred corners, at most 3 × d out).
fn grow(pts: &[Point], d: f64) -> Vec<Point> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let s = if signed_area(pts) >= 0.0 { 1.0 } else { -1.0 };
    let normal = |a: Point, b: Point| {
        let d = b - a;
        let len = d.hypot();
        if len < 1e-9 {
            return Vec2::ZERO;
        }
        let v = d / len;
        // In y-down coordinates, a positive-area polygon has its outside on the left.
        Vec2::new(v.y, -v.x) * s
    };
    (0..n)
        .map(|i| {
            let (p0, p1, p2) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (n0, n1) = (normal(p0, p1), normal(p1, p2));
            let m = n0 + n1;
            let len = m.hypot();
            if len < 1e-9 {
                return p1 + n1 * d;
            }
            let m = m / len;
            let k = (d / m.dot(n1).max(0.34)).clamp(-d.abs() * 3.0, d.abs() * 3.0);
            p1 + m * k
        })
        .collect()
}

#[derive(Default)]
struct Nb {
    panels: Vec<Panel>,
    roots: Vec<Root>,
}

impl Nb {
    fn push(&mut self, name: &str, outline: BezPath, parent: Option<usize>, hinge: (Point, Point), angle: f64, stage: u8) -> usize {
        let poly = poly_of(&outline);
        self.panels.push(Panel { name: name.into(), outline, poly, parent, hinge, angle, stage, glue: false, soft: false, crease: None, layer: 0 });
        self.panels.len() - 1
    }
    /// Panel `i` lies `k` layers inside once folded (under the faces it's tucked or glued behind).
    fn layer(&mut self, i: usize, k: u8) -> usize {
        self.panels[i].layer = k;
        i
    }
    fn root(&mut self, name: &str, pts: &[Point]) -> usize {
        let i = self.push(name, poly(pts), None, (Point::ZERO, Point::ZERO), 0.0, 0);
        self.roots.push(Root { panel: i, axis: V3::new(1.0, 0.0, 0.0), angle: 0.0, pivot: V3::ZERO, shift: V3::ZERO });
        i
    }
    fn child(&mut self, name: &str, pts: &[Point], parent: usize, a: Point, b: Point, angle: f64, stage: u8) -> usize {
        self.push(name, poly(pts), Some(parent), (a, b), angle, stage)
    }
    fn child_path(&mut self, name: &str, path: BezPath, parent: usize, a: Point, b: Point, angle: f64, stage: u8) -> usize {
        self.push(name, path, Some(parent), (a, b), angle, stage)
    }
    fn glue(&mut self, i: usize) -> usize {
        self.panels[i].glue = true;
        i
    }
    /// A face of `sides` sides on the parent's edge `k` (its corners from that edge on): the
    /// child's edge 0 is the shared one.
    fn attach(&mut self, name: &str, parent: usize, k: usize, sides: usize, angle: f64, stage: u8) -> usize {
        let pp = self.panels[parent].poly.clone().unwrap_or_default();
        let n = pp.len();
        let (a, b) = (pp[k % n], pp[(k + 1) % n]);
        let c = pp.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n as f64;
        let pts = ngon_on_edge(b, a, sides, c.to_point());
        self.child(name, &pts, parent, a, b, angle, stage)
    }
}

fn poly_of(path: &BezPath) -> Option<Vec<Point>> {
    let mut pts = vec![];
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => pts.push(*p),
            PathEl::ClosePath => {}
            _ => return None,
        }
    }
    if pts.len() > 1 && pts[0].distance(*pts.last().unwrap()) < 1e-9 {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// A regular polygon of `n` sides with the edge a→b, on the side away from `away`, its corners
/// from a, b on.
fn ngon_on_edge(a: Point, b: Point, n: usize, away: Point) -> Vec<Point> {
    let n = n.max(3);
    let e = b - a;
    let len = e.hypot().max(1e-9);
    let mid = a.midpoint(b);
    let mut nrm = Vec2::new(-e.y, e.x) / len;
    if (away - mid).dot(nrm) > 0.0 {
        nrm = -nrm;
    }
    let apothem = len / (2.0 * (std::f64::consts::PI / n as f64).tan());
    let c = mid + nrm * apothem;
    let r = (a - c).hypot();
    let ta = (a.y - c.y).atan2(a.x - c.x);
    let tb = (b.y - c.y).atan2(b.x - c.x);
    let mut step = tb - ta;
    while step > std::f64::consts::PI {
        step -= std::f64::consts::TAU;
    }
    while step < -std::f64::consts::PI {
        step += std::f64::consts::TAU;
    }
    (0..n).map(|k| c + Vec2::new((ta + step * k as f64).cos(), (ta + step * k as f64).sin()) * r).collect()
}

/// A flap on the edge a→b reaching `d` out (away from `inside`), its ends slanting in by
/// `slant` × d and its outer corners rounded by `r` (0: sharp).
fn flap(a: Point, b: Point, inside: Point, d: f64, slant: f64, r: f64) -> BezPath {
    let e = b - a;
    let len = e.hypot().max(1e-9);
    let u = e / len;
    let mut n = Vec2::new(-u.y, u.x);
    if (inside - a.midpoint(b)).dot(n) > 0.0 {
        n = -n;
    }
    let s = (slant * d).min(len * 0.45);
    let (p1, p2) = (a + n * d + u * s, b + n * d - u * s);
    let mut path = BezPath::new();
    path.move_to(a);
    let r = r.min((p2 - p1).hypot() * 0.45).min(d * 0.8).max(0.0);
    if r > 0.01 {
        let to1 = (p1 - a).normalize();
        let to2 = (p2 - b).normalize();
        path.line_to(p1 - to1 * r);
        path.quad_to(p1, p1 + u * r);
        path.line_to(p2 - u * r);
        path.quad_to(p2, p2 - to2 * r);
    } else {
        path.line_to(p1);
        path.line_to(p2);
    }
    path.line_to(b);
    path.close_path();
    path
}

// ---------------------------------------------------------------------------------------------
// Templates

const REL: f64 = 0.5 * MM;

fn tuck_box(b: &mut Nb, l: f64, w: f64, h: f64, tuck: f64, glue: f64, straight: bool) {
    let g = glue.clamp(5.0 * MM, w.max(5.0 * MM));
    let (x1, x2, x3, x4, x5) = (g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w);
    let front = b.root("Frente", &rect_pts(x3, 0.0, x4, h));
    let side1 = b.child("Lateral", &rect_pts(x2, 0.0, x3, h), front, pt(x3, 0.0), pt(x3, h), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(x1, 0.0, x2, h), side1, pt(x2, 0.0), pt(x2, h), 90.0, 0);
    let taper = (g * 0.5).min(h * 0.12);
    let gl = b.child("Pegado", &[pt(x1, 0.0), pt(0.0, taper), pt(0.0, h - taper), pt(x1, h)], back, pt(x1, 0.0), pt(x1, h), 90.0, 0);
    b.glue(gl);
    let side2 = b.child("Lateral", &rect_pts(x4, 0.0, x5, h), front, pt(x4, 0.0), pt(x4, h), 90.0, 0);
    let d = tuck.clamp(5.0 * MM, (h * 0.6).max(5.0 * MM));
    // The top on the back; the bottom on the front (reverse tuck) or on the back too.
    let (tx0, tx1) = (x1, x2);
    let (bx0, bx1, bot_on) = if straight { (x1, x2, back) } else { (x3, x4, front) };
    let lid = b.child("Tapa", &rect_pts(tx0, -w, tx1, 0.0), back, pt(tx0, 0.0), pt(tx1, 0.0), 90.0, 2);
    let inside = pt((tx0 + tx1) / 2.0, 0.0);
    let t = b.child_path("Solapa", flap(pt(tx0 + REL, -w), pt(tx1 - REL, -w), inside, d, 0.12, d * 0.55), lid, pt(tx0 + REL, -w), pt(tx1 - REL, -w), 90.0, 3);
    b.layer(t, 1);
    let bottom = b.child("Fondo", &rect_pts(bx0, h, bx1, h + w), bot_on, pt(bx0, h), pt(bx1, h), 90.0, 2);
    let inside = pt((bx0 + bx1) / 2.0, h);
    let t = b.child_path("Solapa", flap(pt(bx0 + REL, h + w), pt(bx1 - REL, h + w), inside, d, 0.12, d * 0.55), bottom, pt(bx0 + REL, h + w), pt(bx1 - REL, h + w), 90.0, 3);
    b.layer(t, 1);
    // Dust flaps on the sides, top and bottom.
    let dd = (w * 0.62).max(4.0 * MM).min(h * 0.45);
    for (side, xs) in [(side1, x2), (side2, x4)] {
        let (a, c) = (pt(xs + REL, 0.0), pt(xs + w - REL, 0.0));
        let f = b.child_path("", flap(a, c, pt(xs + w / 2.0, h), dd, 0.35, dd * 0.5), side, a, c, 90.0, 1);
        b.layer(f, 1);
        let (a, c) = (pt(xs + REL, h), pt(xs + w - REL, h));
        let f = b.child_path("", flap(a, c, pt(xs + w / 2.0, 0.0), dd, 0.35, dd * 0.5), side, a, c, 90.0, 1);
        b.layer(f, 1);
    }
}

/// A tray: the base (a root) at x, y with four walls of height h, and glue ears on the front
/// and back walls that fold behind the side walls. Returns the base and the back wall.
fn tray(b: &mut Nb, name: &str, x: f64, y: f64, l: f64, w: f64, h: f64) -> (usize, usize) {
    let base = b.root(name, &rect_pts(x, y, x + l, y + w));
    let front = b.child("Frente", &rect_pts(x, y + w, x + l, y + w + h), base, pt(x, y + w), pt(x + l, y + w), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(x, y - h, x + l, y), base, pt(x, y), pt(x + l, y), 90.0, 0);
    b.child("Lateral", &rect_pts(x - h, y, x, y + w), base, pt(x, y), pt(x, y + w), 90.0, 2);
    b.child("Lateral", &rect_pts(x + l, y, x + l + h, y + w), base, pt(x + l, y), pt(x + l, y + w), 90.0, 2);
    let e = (w * 0.42).min(h * 1.2).max(4.0 * MM).min(w - 2.0 * REL);
    for (wall, y0, y1) in [(front, y + w, y + w + h), (back, y - h, y)] {
        let mid = pt(x + l / 2.0, (y0 + y1) / 2.0);
        for xe in [x, x + l] {
            let (a, c) = (pt(xe, y0 + REL), pt(xe, y1 - REL));
            let ear = b.child_path("", flap(a, c, mid, e, 0.45, 0.0), wall, a, c, 90.0, 1);
            b.glue(ear);
        }
    }
    (base, back)
}

fn mailer(b: &mut Nb, l: f64, w: f64, h: f64) {
    let (_, back) = tray(b, "Base", 0.0, 0.0, l, w, h);
    let lid = b.child("Tapa", &rect_pts(0.0, -h - w, l, -h), back, pt(0.0, -h), pt(l, -h), 90.0, 3);
    let d = (h - REL * 2.0).max(4.0 * MM);
    let mid = pt(l / 2.0, -h - w / 2.0);
    let (a, c) = (pt(REL, -h - w), pt(l - REL, -h - w));
    let t = b.child_path("Solapa", flap(a, c, mid, d, 0.1, d * 0.4), lid, a, c, 90.0, 4);
    b.layer(t, 1);
    for xe in [0.0, l] {
        let (a, c) = (pt(xe, -h - w + REL), pt(xe, -h - REL));
        let f = b.child_path("", flap(a, c, mid, d * 0.9, 0.5, 0.0), lid, a, c, 90.0, 4);
        b.layer(f, 2);
    }
}

fn lid_base(b: &mut Nb, l: f64, w: f64, h: f64, lid_h: f64, t: f64) {
    tray(b, "Base", 0.0, 0.0, l, w, h);
    let gap = 12.0 * MM;
    let (l2, w2, h2) = (l + 2.0 * t + 1.0 * MM, w + 2.0 * t + 1.0 * MM, lid_h.clamp(5.0 * MM, h));
    let x2 = l + h + gap + h2;
    let y2 = (w - w2) / 2.0;
    let (lid, _) = tray(b, "Tapa", x2, y2, l2, w2, h2);
    // Folded, the lid turns over and sits above the base, a little open.
    let ri = b.roots.iter().position(|r| r.panel == lid).unwrap_or(1);
    let (cx, cy) = (x2 + l2 / 2.0, y2 + w2 / 2.0);
    b.roots[ri].axis = V3::new(1.0, 0.0, 0.0);
    b.roots[ri].angle = 180.0;
    b.roots[ri].pivot = V3::new(cx, cy, -h2 / 2.0);
    b.roots[ri].shift = V3::new(l / 2.0 - cx, w / 2.0 - cy, -(h + 14.0 * MM));
}

fn pillow(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64) {
    let g = glue.clamp(5.0 * MM, w * 0.4);
    let s = (h * 0.5).max(2.0 * MM);
    let face = |x0: f64| -> BezPath {
        let x1 = x0 + w;
        let xm = (x0 + x1) / 2.0;
        let mut p = BezPath::new();
        p.move_to(pt(x0, 0.0));
        p.quad_to(bulge(pt(x0, 0.0), pt(x1, 0.0), pt(xm, -s)), pt(x1, 0.0));
        p.line_to(pt(x1, l));
        p.quad_to(bulge(pt(x1, l), pt(x0, l), pt(xm, l + s)), pt(x0, l));
        p.close_path();
        p
    };
    let a = b.push("Cara", face(g), None, (Point::ZERO, Point::ZERO), 0.0, 0);
    b.roots.push(Root { panel: a, axis: V3::new(1.0, 0.0, 0.0), angle: 0.0, pivot: V3::ZERO, shift: V3::ZERO });
    let bb = b.child_path("Cara", face(g + w), a, pt(g + w, 0.0), pt(g + w, l), 150.0, 0);
    let taper = (g * 0.4).min(l * 0.1);
    let gl = b.child("Pegado", &[pt(g, 0.0), pt(0.0, taper), pt(0.0, l - taper), pt(g, l)], a, pt(g, 0.0), pt(g, l), 150.0, 0);
    b.glue(gl);
    for (f, x0) in [(a, g), (bb, g + w)] {
        let x1 = x0 + w;
        let xm = (x0 + x1) / 2.0;
        for top in [true, false] {
            let (y, dir) = if top { (0.0, -1.0) } else { (l, 1.0) };
            let (p0, p1) = (pt(x0, y), pt(x1, y));
            let crease_ctl = bulge(p0, p1, pt(xm, y + dir * s));
            let cut_ctl = bulge(p0, p1, pt(xm, y + dir * 2.0 * s));
            let mut lens = BezPath::new();
            lens.move_to(p0);
            lens.quad_to(cut_ctl, p1);
            lens.quad_to(crease_ctl, p0);
            lens.close_path();
            let mut crease = BezPath::new();
            crease.move_to(p0);
            crease.quad_to(crease_ctl, p1);
            let i = b.child_path("", lens, f, p0, p1, 70.0, 1);
            b.panels[i].crease = Some(crease);
        }
    }
}

fn envelope(b: &mut Nb, l: f64, h: f64) {
    let front = b.root("Sobre", &rect_pts(0.0, 0.0, l, h));
    let c = pt(l / 2.0, h / 2.0);
    let sd = (l * 0.22).max(8.0 * MM);
    b.child_path("", flap(pt(0.0, REL), pt(0.0, h - REL), c, sd, 0.6, sd * 0.4), front, pt(0.0, REL), pt(0.0, h - REL), 172.0, 0);
    b.child_path("", flap(pt(l, REL), pt(l, h - REL), c, sd, 0.6, sd * 0.4), front, pt(l, REL), pt(l, h - REL), 172.0, 0);
    let bd = h * 0.62;
    b.child_path("Solapa inferior", flap(pt(0.0, h), pt(l, h), c, bd, 0.35, bd * 0.3), front, pt(0.0, h), pt(l, h), 176.0, 1);
    let td = h * 0.5;
    let mut top = BezPath::new();
    top.move_to(pt(0.0, 0.0));
    top.line_to(pt(l * 0.44, -td * 0.96));
    top.quad_to(pt(l * 0.5, -td * 1.04), pt(l * 0.56, -td * 0.96));
    top.line_to(pt(l, 0.0));
    top.close_path();
    b.child_path("Cierre", top, front, pt(0.0, 0.0), pt(l, 0.0), 178.0, 2);
}

/// A paper bag. Returns its front and back, their hems, the hem's depth and where each panel
/// starts along the strip.
fn bag(b: &mut Nb, l: f64, w: f64, h: f64, hem: f64, glue: f64) -> ([usize; 2], [usize; 2], f64, [f64; 7]) {
    let hw = w / 2.0;
    let g = glue.clamp(5.0 * MM, w * 0.5);
    let xs = [0.0, l, l + hw, l + w, 2.0 * l + w, 2.0 * l + w + hw, 2.0 * l + 2.0 * w];
    let front = b.root("Frente", &rect_pts(xs[0], 0.0, xs[1], h));
    let ga = b.child("Fuelle", &rect_pts(xs[1], 0.0, xs[2], h), front, pt(xs[1], 0.0), pt(xs[1], h), 90.0, 0);
    let gb = b.child("", &rect_pts(xs[2], 0.0, xs[3], h), ga, pt(xs[2], 0.0), pt(xs[2], h), 0.0, 0);
    let back = b.child("Trasera", &rect_pts(xs[3], 0.0, xs[4], h), gb, pt(xs[3], 0.0), pt(xs[3], h), 90.0, 0);
    let gc = b.child("Fuelle", &rect_pts(xs[4], 0.0, xs[5], h), back, pt(xs[4], 0.0), pt(xs[4], h), 90.0, 0);
    let gd = b.child("", &rect_pts(xs[5], 0.0, xs[6], h), gc, pt(xs[5], 0.0), pt(xs[5], h), 0.0, 0);
    let gl = b.child("Pegado", &[pt(xs[6], 0.0), pt(xs[6] + g, g * 0.3), pt(xs[6] + g, h), pt(xs[6], h)], gd, pt(xs[6], 0.0), pt(xs[6], h), 90.0, 0);
    b.glue(gl);
    let hem = hem.clamp(5.0 * MM, h * 0.25);
    let panels = [front, ga, gb, back, gc, gd];
    let mut hems = [0; 2];
    for (k, p) in panels.iter().enumerate() {
        let (x0, x1) = (xs[k], xs[k + 1]);
        let hm = b.child("", &rect_pts(x0, -hem, x1, 0.0), *p, pt(x0, 0.0), pt(x1, 0.0), 178.0, 2);
        if k == 0 || k == 3 {
            hems[k / 3] = hm;
        }
        let main = k == 0 || k == 3;
        let d = if main { hw + 8.0 * MM } else { hw * 0.96 };
        let mid = pt((x0 + x1) / 2.0, h / 2.0);
        let (a, c) = (pt(x0 + REL, h), pt(x1 - REL, h));
        b.child_path("", flap(a, c, mid, d, if main { 0.0 } else { 0.9 }, 0.0), *p, a, c, 90.0, 1);
    }
    ([front, back], hems, hem, xs)
}

fn matchbox(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64, t: f64) {
    tray(b, "Cajón", 0.0, 0.0, l, w, h);
    let (sw, sh) = (w + 2.0 * t + 0.6 * MM, h + 2.0 * t + 0.6 * MM);
    let g = glue.clamp(5.0 * MM, sh * 0.9);
    let y0 = w + h + 12.0 * MM;
    let (y_side_a, y_top, y_side_b, y_bot) = (y0 + g, y0 + g + sh, y0 + g + sh + sw, y0 + g + 2.0 * sh + sw);
    let top = b.root("Funda", &rect_pts(0.0, y_top, l, y_top + sw));
    let side_a = b.child("", &rect_pts(0.0, y_side_a, l, y_top), top, pt(0.0, y_top), pt(l, y_top), 90.0, 0);
    let gl = b.child("Pegado", &[pt(0.0, y_side_a), pt(g * 0.3, y0), pt(l - g * 0.3, y0), pt(l, y_side_a)], side_a, pt(0.0, y_side_a), pt(l, y_side_a), 90.0, 0);
    b.glue(gl);
    let side_b = b.child("", &rect_pts(0.0, y_side_b, l, y_bot), top, pt(0.0, y_side_b), pt(l, y_side_b), 90.0, 0);
    b.child("Base de la funda", &rect_pts(0.0, y_bot, l, y_bot + sw), side_b, pt(0.0, y_bot), pt(l, y_bot), 90.0, 0);
    // Folded, the drawer turns over (its open side up) and sits in the sleeve, pulled out a
    // little.
    if let Some(r) = b.roots.first_mut() {
        r.axis = V3::new(1.0, 0.0, 0.0);
        r.angle = 180.0;
        r.pivot = V3::new(l / 2.0, w / 2.0, -h / 2.0);
        r.shift = V3::new(l * 0.42, y_top + (sw - w) / 2.0, -(sh - h) / 2.0);
    }
}

fn pyramid(b: &mut Nb, side: f64, h: f64, n: usize) {
    let n = n.clamp(3, 12);
    let r = side / (2.0 * (std::f64::consts::PI / n as f64).sin());
    let apothem = r * (std::f64::consts::PI / n as f64).cos();
    // The base with an edge at the bottom.
    let start = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI / n as f64;
    let base: Vec<Point> = (0..n).map(|k| {
        let a = start + std::f64::consts::TAU * k as f64 / n as f64;
        pt(r * a.cos(), r * a.sin())
    }).collect();
    let root = b.root("Base", &base);
    let slant = (h * h + apothem * apothem).sqrt();
    let tilt = h.atan2(apothem).to_degrees();
    for k in 0..n {
        let (a, c) = (base[k], base[(k + 1) % n]);
        let m = a.midpoint(c);
        let out = (m.to_vec2()).normalize();
        let apex = m + out * slant;
        b.child(&format!("Cara {}", k + 1), &[c, a, apex], root, a, c, 180.0 - tilt, 0);
    }
}

fn prism(b: &mut Nb, side: f64, h: f64, n: usize, glue: f64, soft: bool) {
    let n = n.clamp(3, 64);
    let ext = 360.0 / n as f64;
    let mut prev = b.root(if soft { "" } else { "Lado 1" }, &rect_pts(0.0, 0.0, side, h));
    b.panels[prev].name = if soft { "Cuerpo".into() } else { "Lado 1".into() };
    let first = prev;
    for k in 1..n {
        let x = k as f64 * side;
        let name = if soft { String::new() } else { format!("Lado {}", k + 1) };
        let i = b.child(&name, &rect_pts(x, 0.0, x + side, h), prev, pt(x, 0.0), pt(x, h), ext, 0);
        b.panels[i].soft = soft;
        prev = i;
    }
    let xe = n as f64 * side;
    let g = glue.clamp(4.0 * MM, (side * 1.2).max(4.0 * MM));
    let gl = b.child("Pegado", &[pt(xe, 0.0), pt(xe + g, g * 0.35), pt(xe + g, h - g * 0.35), pt(xe, h)], prev, pt(xe, 0.0), pt(xe, h), ext, 0);
    b.glue(gl);
    // A lid and a bottom on the first side.
    let lid = ngon_on_edge(pt(side, 0.0), pt(0.0, 0.0), n, pt(side / 2.0, h));
    b.child(if soft { "Tapa" } else { "Tapa" }, &lid, first, pt(0.0, 0.0), pt(side, 0.0), 90.0, 1);
    let bottom = ngon_on_edge(pt(0.0, h), pt(side, h), n, pt(side / 2.0, 0.0));
    b.child("Fondo", &bottom, first, pt(0.0, h), pt(side, h), 90.0, 1);
}

/// A box whose walls go round `outline` (a closed polygon seen from above, any shape), `h`
/// high: the walls in one strip folding at each corner by how much it turns (the other way at a
/// concave one), a glue flap at its end, and the lid and bottom (the outline itself) on the first
/// wall. `soft`: a curved wall (its strips without creases between them).
fn outline_box(b: &mut Nb, outline: &[Point], h: f64, glue: f64, soft: bool) {
    let mut pts = outline.to_vec();
    if pts.len() < 3 {
        return;
    }
    // Round it the way its turns add up to a whole turn to the same side as a regular one's.
    if signed_area(&pts) > 0.0 {
        pts.reverse();
    }
    let n = pts.len();
    let lens: Vec<f64> = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).collect();
    // How much the outline turns at the corner after edge i (degrees).
    let turn = |i: usize| -> f64 {
        let e0 = pts[(i + 1) % n] - pts[i];
        let e1 = pts[(i + 2) % n] - pts[(i + 1) % n];
        let mut d = (e1.y.atan2(e1.x) - e0.y.atan2(e0.x)).to_degrees();
        while d > 180.0 {
            d -= 360.0;
        }
        while d < -180.0 {
            d += 360.0;
        }
        -d
    };
    let first = b.root(if soft { "Pared" } else { "Pared 1" }, &rect_pts(0.0, 0.0, lens[0], h));
    let mut prev = first;
    let mut x = lens[0];
    for k in 1..n {
        let name = if soft { String::new() } else { format!("Pared {}", k + 1) };
        let i = b.child(&name, &rect_pts(x, 0.0, x + lens[k], h), prev, pt(x, 0.0), pt(x, h), turn(k - 1), 0);
        b.panels[i].soft = soft;
        prev = i;
        x += lens[k];
    }
    let g = glue.clamp(4.0 * MM, 15.0 * MM);
    let gl = b.child("Pegado", &[pt(x, 0.0), pt(x + g, g * 0.35), pt(x + g, h - g * 0.35), pt(x, h)], prev, pt(x, 0.0), pt(x, h), turn(n - 1), 0);
    b.glue(gl);
    // The outline placed on the first wall's top edge (above it) and bottom edge (below it).
    let place = |y: f64, above: bool| -> Vec<Point> {
        let (p0, p1) = (pts[0], pts[1]);
        let e = p1 - p0;
        let ang = e.y.atan2(e.x);
        let rot = |p: Point| {
            let v = p - p0;
            let (s, c) = (-ang).sin_cos();
            Point::new(v.x * c - v.y * s, v.x * s + v.y * c)
        };
        let mut q: Vec<Point> = pts.iter().map(|p| rot(*p)).collect();
        let cy: f64 = q.iter().map(|p| p.y).sum::<f64>() / q.len() as f64;
        if (cy > 0.0) == above {
            for p in &mut q {
                p.y = -p.y;
            }
        }
        q.into_iter().map(|p| Point::new(p.x, p.y + y)).collect()
    };
    b.child("Tapa", &place(0.0, true), first, pt(0.0, 0.0), pt(lens[0], 0.0), 90.0, 1);
    b.child("Fondo", &place(h, false), first, pt(0.0, h), pt(lens[0], h), 90.0, 1);
}

/// A coffin's outline (seen from above): narrow at the head, widest at the shoulders, narrower
/// at the foot.
fn coffin_outline(l: f64, w: f64) -> Vec<Point> {
    let (hw, head, foot) = (w / 2.0, w * 0.31, w * 0.225);
    vec![pt(-head, 0.0), pt(head, 0.0), pt(hw, l * 0.27), pt(foot, l), pt(-foot, l), pt(-hw, l * 0.27)]
}

fn centroid_pts(p: &[Point]) -> Point {
    if p.is_empty() {
        return Point::ZERO;
    }
    let s = p.iter().fold(Vec2::ZERO, |s, q| s + q.to_vec2());
    (s / p.len() as f64).to_point()
}

/// A heart in a box `w` × `l`, made the way heart boxes are drawn: an ellipse (its minor axis
/// `shape` % of its major one) tilted by `tilt` degrees, cut down its middle and mirrored.
fn heart_outline(l: f64, w: f64, n: usize, shape: f64, tilt: f64) -> Vec<Point> {
    let (a, bb) = (1.0, (shape / 100.0).clamp(0.2, 0.95));
    let phi = tilt.clamp(10.0, 80.0).to_radians();
    let (sp, cp) = phi.sin_cos();
    // Where the tilted ellipse crosses its vertical middle (the cleft at the top).
    let t1 = (a * cp).atan2(bb * sp);
    let at = |t: f64| -> (f64, f64) { (a * t.cos() * cp - bb * t.sin() * sp, a * t.cos() * sp + bb * t.sin() * cp) };
    let half = n.max(8) / 2;
    // The right half from the cleft down round the lobe to the tip (y up).
    let right: Vec<(f64, f64)> = (0..=half).map(|i| at(t1 - std::f64::consts::PI * i as f64 / half as f64)).collect();
    let mut raw: Vec<(f64, f64)> = right.iter().map(|&(x, y)| (x.max(0.0), y)).collect();
    // The left half: the same mirrored, back up from the tip (its ends are the cleft and tip).
    for &(x, y) in right.iter().rev().skip(1).take(half - 1) {
        raw.push((-x.max(0.0), y));
    }
    let (x0, x1) = raw.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.0), m.1.max(p.0)));
    let (y0, y1) = raw.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.1), m.1.max(p.1)));
    raw.into_iter().map(|(x, y)| pt((x - x0) / (x1 - x0).max(1e-9) * w, (y1 - y) / (y1 - y0).max(1e-9) * l)).collect()
}

/// An egg's (ovoid) outline: rounder at one end by `egg` (0: an ellipse).
fn oval_outline(l: f64, w: f64, n: usize, egg: f64) -> Vec<Point> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            let y = l / 2.0 * t.cos();
            let k = 1.0 + egg.clamp(0.0, 0.45) * t.cos();
            pt(w / 2.0 * t.sin() * k, y)
        })
        .collect()
}

/// A star's outline with `n` points on a circle of diameter `d`, its inner corners `depth` of the
/// way out.
fn star_outline(d: f64, n: usize, depth: f64) -> Vec<Point> {
    let n = n.clamp(3, 12);
    let (r, ri) = (d / 2.0, d / 2.0 * depth.clamp(0.15, 0.9));
    (0..2 * n)
        .map(|i| {
            let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * i as f64 / n as f64;
            let rr = if i % 2 == 0 { r } else { ri };
            pt(rr * a.cos(), rr * a.sin())
        })
        .collect()
}

/// A tray whose walls go round the convex `outline`, `h` high, each with a second layer that
/// folds over its top to the inside: sturdy, the same colour inside and out, and no glue.
/// Returns the base.
fn double_walled_tray(b: &mut Nb, name: &str, outline: &[Point], h: f64, t: f64) -> usize {
    let n = outline.len();
    let base = b.root(name, outline);
    let c = centroid_pts(outline);
    // The inside angle at each corner.
    let corner = |i: usize| -> f64 {
        let (p0, p1, p2) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
        let (u, v) = ((p0 - p1).normalize(), (p2 - p1).normalize());
        u.dot(v).clamp(-1.0, 1.0).acos().max(0.2)
    };
    let depth = (h - t - 0.5 * MM).max(h * 0.5);
    for k in 0..n {
        let (a, e) = (outline[k], outline[(k + 1) % n]);
        let u = (e - a).normalize();
        let mut nrm = Vec2::new(-u.y, u.x);
        if (a.midpoint(e) - c).dot(nrm) < 0.0 {
            nrm = -nrm;
        }
        let wall = b.child(&format!("Pared {}", k + 1), &[a, e, e + nrm * h, a + nrm * h], base, a, e, 90.0, 0);
        // The inner layer: shorter at each end by what the corner takes inside, and tapering
        // so it slides down past its neighbours.
        let ia = (t / (corner(k) / 2.0).tan()).min(h) + 0.5 * MM;
        let ie = (t / (corner((k + 1) % n) / 2.0).tan()).min(h) + 0.5 * MM;
        let (a1, e1) = (a + nrm * h + u * ia, e + nrm * h - u * ie);
        let len = (e1 - a1).dot(u);
        if len < 3.0 * MM {
            continue;
        }
        let taper = (depth * 0.12).min(len * 0.3);
        let pts = [a1, e1, e1 + nrm * depth - u * taper, a1 + nrm * depth + u * taper];
        let inner = b.child("", &pts, wall, a1, e1, 180.0, 1);
        b.layer(inner, 1);
    }
    base
}

/// A coffin: a tray and a lid (`clear` % larger, `lid_h` high), both double-walled. Returns the
/// way up once folded.
fn coffin(b: &mut Nb, l: f64, w: f64, h: f64, lid_h: f64, clear: f64, t: f64) -> Up {
    let tray_pts = coffin_outline(l, w);
    let base = double_walled_tray(b, "Base", &tray_pts, h, t);
    let k = 1.0 + clear.clamp(0.0, 30.0) / 100.0;
    let lid_h = lid_h.clamp(5.0 * MM, h.max(5.0 * MM));
    let gap = 15.0 * MM;
    // The lid beside the tray in the net.
    let dx = w / 2.0 + 2.0 * h + gap + w * k / 2.0 + 2.0 * lid_h;
    let lid_pts: Vec<Point> = coffin_outline(l * k, w * k).into_iter().map(|p| pt(p.x + dx, p.y - (l * k - l) / 2.0)).collect();
    let lid = double_walled_tray(b, "Tapa", &lid_pts, lid_h, t);
    // Which way the walls rise once folded.
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let rise = b
        .panels
        .iter()
        .position(|p| p.parent == Some(base))
        .and_then(|i| b.panels[i].poly.as_ref().map(|pp| xf[i].apply(V3::from(pp[2])).z))
        .unwrap_or(-1.0);
    let s = if rise < 0.0 { -1.0 } else { 1.0 };
    // Folded, the lid turns over about its length (head over head) and sits on the tray, a
    // little open.
    let (c0, c1) = (centroid_pts(&tray_pts), centroid_pts(&lid_pts));
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == lid) {
        r.axis = V3::new(0.0, 1.0, 0.0);
        r.angle = 180.0;
        r.pivot = V3::new(c1.x, c1.y, 0.0);
        r.shift = V3::new(c0.x - c1.x, c0.y - c1.y, s * (h + lid_h + 12.0 * MM));
    }
    if s < 0.0 {
        Up::NegZ
    } else {
        Up::PosZ
    }
}

/// How much an outline turns at the corner after edge `i` (degrees), for a strip of walls.
fn strip_turn(pts: &[Point], i: usize) -> f64 {
    let n = pts.len();
    let e0 = pts[(i + 1) % n] - pts[i];
    let e1 = pts[(i + 2) % n] - pts[(i + 1) % n];
    let mut d = (e1.y.atan2(e1.x) - e0.y.atan2(e0.x)).to_degrees();
    while d > 180.0 {
        d -= 360.0;
    }
    while d < -180.0 {
        d += 360.0;
    }
    -d
}

/// A tube of curved walls round `outline`, `h` high, its strip at `y0` in the net, closed by a
/// glue flap, with glue teeth on its capped edge (the bottom or the top) that fold in under the
/// caps. Returns its walls in order and where each one starts along the strip.
fn tube_strip(b: &mut Nb, name: &str, outline: &[Point], h: f64, y0: f64, cap_bottom: bool, glue: f64, teeth: f64) -> (Vec<usize>, Vec<f64>) {
    let mut pts = outline.to_vec();
    if signed_area(&pts) > 0.0 {
        pts.reverse();
    }
    let n = pts.len();
    let lens: Vec<f64> = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).collect();
    let first = b.root(name, &rect_pts(0.0, y0, lens[0], y0 + h));
    let mut walls = vec![first];
    let mut starts = vec![0.0];
    let (mut prev, mut x) = (first, lens[0]);
    for k in 1..n {
        let i = b.child("", &rect_pts(x, y0, x + lens[k], y0 + h), prev, pt(x, y0), pt(x, y0 + h), strip_turn(&pts, k - 1), 0);
        b.panels[i].soft = true;
        walls.push(i);
        starts.push(x);
        prev = i;
        x += lens[k];
    }
    let g = glue.clamp(4.0 * MM, 15.0 * MM);
    let gl = b.child("Pegado", &[pt(x, y0), pt(x + g, y0 + g * 0.35), pt(x + g, y0 + h - g * 0.35), pt(x, y0 + h)], prev, pt(x, y0), pt(x, y0 + h), strip_turn(&pts, n - 1), 0);
    b.glue(gl);
    let (ye, yi) = if cap_bottom { (y0 + h, y0) } else { (y0, y0 + h) };
    for (k, &wi) in walls.iter().enumerate() {
        let (a, c) = (pt(starts[k], ye), pt(starts[k] + lens[k], ye));
        let tooth = b.child_path("", flap(a, c, pt(starts[k] + lens[k] / 2.0, yi), teeth, 0.58, 0.0), wi, a, c, 90.0, 1);
        b.glue(tooth);
    }
    (walls, starts)
}

/// Where a folded tube's edge at `edge_y` runs (3D), corner by corner.
fn tube_edge(b: &Nb, walls: &[usize], starts: &[f64], edge_y: f64) -> Vec<V3> {
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    walls.iter().zip(starts).map(|(&i, &x)| xf[i].apply(V3::new(x, edge_y, 0.0))).collect()
}

/// A cap closing a folded tube: a separate piece placed at `at` in the net, shaped like the
/// tube's edge (`edge`, 3D) and turned into place once folded, its printed side out. `inner`:
/// the layer inside, a little smaller, over the teeth. Returns its height in the net.
fn tube_cap(b: &mut Nb, name: &str, edge: &[V3], bottom: bool, printed_out: bool, at: Point, inner: bool, t: f64) -> f64 {
    if edge.len() < 3 {
        return 0.0;
    }
    // Turned about x by θ, a net point (x, y) goes to (x, 0, s·y), s = sin θ.
    let out_down = bottom == printed_out;
    let theta: f64 = if out_down { -90.0 } else { 90.0 };
    let s = theta.to_radians().sin().signum();
    let xs: Vec<f64> = edge.iter().map(|p| p.x).collect();
    let zs: Vec<f64> = edge.iter().map(|p| s * p.z).collect();
    let (xmin, zmin) = (xs.iter().cloned().fold(f64::MAX, f64::min), zs.iter().cloned().fold(f64::MAX, f64::min));
    let mut q: Vec<Point> = xs.iter().zip(&zs).map(|(x, z)| pt(x - xmin + at.x, z - zmin + at.y)).collect();
    if inner {
        q = grow(&q, -(2.0 * t).max(0.6 * MM));
    }
    // The inner layer sits a board's thickness inside the outer one.
    let y = edge[0].y + if inner { if bottom { -t } else { t } } else { 0.0 };
    let i = b.root(name, &q);
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == i) {
        r.axis = V3::new(1.0, 0.0, 0.0);
        r.angle = theta;
        r.pivot = V3::ZERO;
        r.shift = V3::new(xmin - at.x, y, s * (zmin - at.y));
    }
    let (y0, y1) = q.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.y), m.1.max(p.y)));
    y1 - y0
}

/// Whether a tube's printed side faces out once folded.
fn printed_outside(b: &Nb, walls: &[usize], edge: &[V3]) -> bool {
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let Some(&w0) = walls.first() else { return true };
    let n0 = xf[w0].r.mul(V3::new(0.0, 0.0, 1.0));
    let c = edge.iter().fold(V3::ZERO, |s, p| s.add(*p)).scale(1.0 / edge.len().max(1) as f64);
    let mid = edge[0].add(edge[1 % edge.len()]).scale(0.5);
    n0.dot(mid.sub(c)) >= 0.0
}

/// A box of a base and a lid (`clear` % larger, `lid_h` high), each a tube round `outline` closed
/// by two caps — one outside, one inside — with the tube's glue teeth between them.
fn lidded_tube(b: &mut Nb, outline: &[Point], h: f64, lid_h: f64, clear: f64, glue: f64, t: f64) {
    let gap = 12.0 * MM;
    let lid_h = lid_h.clamp(5.0 * MM, h.max(5.0 * MM));
    let teeth = (glue * 0.6).clamp(3.0 * MM, 9.0 * MM);
    // The base: its tube along the top of the net, its caps below it.
    let (bw, bs) = tube_strip(b, "Base", outline, h, 0.0, true, glue, teeth);
    let edge = tube_edge(b, &bw, &bs, h);
    let out = printed_outside(b, &bw, &edge);
    let caps_y = h + teeth + gap;
    let cap_w = {
        let xs: Vec<f64> = edge.iter().map(|p| p.x).collect();
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min)
    };
    let ch = tube_cap(b, "Fondo", &edge, true, out, pt(0.0, caps_y), false, t);
    tube_cap(b, "Fondo interior", &edge, true, out, pt(cap_w + gap, caps_y), true, t);
    // The lid: the outline larger by the clearance, its tube lower in the net.
    let c = centroid_pts(outline);
    let k = 1.0 + clear.clamp(0.0, 30.0) / 100.0;
    let big: Vec<Point> = outline.iter().map(|p| c + (*p - c) * k).collect();
    let ly = caps_y + ch + gap + teeth;
    let (lw, ls) = tube_strip(b, "Tapa", &big, lid_h, ly, false, glue, teeth);
    // Folded, the lid's tube sits over the base's, a little above it.
    let centre = |e: &[V3]| e.iter().fold(V3::ZERO, |s, p| s.add(*p)).scale(1.0 / e.len().max(1) as f64);
    let (cb, cl) = (centre(&edge), centre(&tube_edge(b, &lw, &ls, ly)));
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == lw[0]) {
        r.shift = V3::new(cb.x - cl.x, -(lid_h + 10.0 * MM) - ly, cb.z - cl.z);
    }
    let ledge = tube_edge(b, &lw, &ls, ly);
    let lout = printed_outside(b, &lw, &ledge);
    let lcaps_y = ly + lid_h + gap;
    let lcap_w = {
        let xs: Vec<f64> = ledge.iter().map(|p| p.x).collect();
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min)
    };
    tube_cap(b, "Tapa", &ledge, false, lout, pt(0.0, lcaps_y), false, t);
    tube_cap(b, "Tapa interior", &ledge, false, lout, pt(lcap_w + gap, lcaps_y), true, t);
}

/// A hole for a cord near a point of each star face (the same point of both), `d` across.
fn cord_holes(b: &mut Nb, d: f64) {
    if d < 0.5 * MM {
        return;
    }
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let faces: Vec<usize> = b.panels.iter().enumerate().filter(|(_, p)| p.name == "Tapa" || p.name == "Fondo").map(|(i, _)| i).collect();
    // The point: the lid's corner furthest along x once folded; the bottom's nearest to it.
    let mut target: Option<V3> = None;
    for &i in &faces {
        let Some(poly) = b.panels[i].poly.clone() else { continue };
        let c = centroid_pts(&poly);
        let far = poly.iter().map(|p| p.distance(c)).fold(0.0, f64::max);
        let tips: Vec<Point> = poly.iter().copied().filter(|p| p.distance(c) > far * 0.98).collect();
        let pick = match target {
            None => tips.iter().copied().max_by(|a, b2| xf[i].apply(V3::from(*a)).x.partial_cmp(&xf[i].apply(V3::from(*b2)).x).unwrap_or(std::cmp::Ordering::Equal)),
            Some(tg) => tips.iter().copied().min_by(|a, b2| {
                let da = xf[i].apply(V3::from(*a));
                let db = xf[i].apply(V3::from(*b2));
                let ka = (da.x - tg.x).hypot(da.z - tg.z);
                let kb = (db.x - tg.x).hypot(db.z - tg.z);
                ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
            }),
        };
        let Some(tip) = pick else { continue };
        if target.is_none() {
            target = Some(xf[i].apply(V3::from(tip)));
        }
        let at = c + (tip - c) * 0.62;
        // The hole round the other way from the face, so it stays open.
        let r = d / 2.0;
        let ccw = signed_area(&poly) < 0.0;
        let mut hole = BezPath::new();
        for k in 0..=24 {
            let a = std::f64::consts::TAU * k as f64 / 24.0 * if ccw { 1.0 } else { -1.0 };
            let p = pt(at.x + r * a.cos(), at.y + r * a.sin());
            if k == 0 {
                hole.move_to(p);
            } else {
                hole.line_to(p);
            }
        }
        hole.close_path();
        for el in hole.elements() {
            b.panels[i].outline.push(*el);
        }
    }
}

/// A gable-top carton: four walls in a tube (glued), a roof `rise` high of two slopes meeting at
/// the ridge with gable ends on the side walls, a closing fin (`fin` high, one side chamfered,
/// the other glued), and a bottom with a flap whose corners are rounded by `radius`.
fn milk_carton(b: &mut Nb, l: f64, w: f64, h: f64, fin: f64, glue: f64, rise: f64, radius: f64) {
    let g = glue.clamp(5.0 * MM, w.max(5.0 * MM));
    let (x1, x2, x3, x4, x5) = (g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w);
    let rise = rise.clamp(3.0 * MM, w * 2.0);
    let front = b.root("Frente", &rect_pts(x3, 0.0, x4, h));
    // The side walls with their gable on top.
    let side1 = b.child("Lateral", &[pt(x2, 0.0), pt((x2 + x3) / 2.0, -rise), pt(x3, 0.0), pt(x3, h), pt(x2, h)], front, pt(x3, 0.0), pt(x3, h), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(x1, 0.0, x2, h), side1, pt(x2, 0.0), pt(x2, h), 90.0, 0);
    let taper = (g * 0.5).min(h * 0.12);
    let gl = b.child("Pegado", &[pt(x1, 0.0), pt(0.0, taper), pt(0.0, h - taper), pt(x1, h)], back, pt(x1, 0.0), pt(x1, h), 90.0, 0);
    b.glue(gl);
    b.child("Lateral", &[pt(x4, 0.0), pt((x4 + x5) / 2.0, -rise), pt(x5, 0.0), pt(x5, h), pt(x4, h)], front, pt(x4, 0.0), pt(x4, h), 90.0, 0);
    // The roof's two slopes, as long as the gables' sides, each with half of the fin on top.
    let slope = (rise * rise + w * w / 4.0).sqrt();
    let tilt = (w / 2.0).atan2(rise).to_degrees();
    let fin = fin.clamp(5.0 * MM, 25.0 * MM);
    for (wall, x0, xe) in [(front, x3, x4), (back, x1, x2)] {
        let roof = b.child("Techo", &rect_pts(x0, -slope, xe, 0.0), wall, pt(x0, 0.0), pt(xe, 0.0), tilt, 2);
        if wall == back {
            let f = b.child("Aleta", &rect_pts(x0, -slope - fin, xe, -slope), roof, pt(x0, -slope), pt(xe, -slope), -tilt, 3);
            b.glue(f);
        } else {
            let ch = (fin * 0.7).min((xe - x0) * 0.2);
            b.child("Aleta", &[pt(x0, -slope), pt(xe, -slope), pt(xe - ch, -slope - fin), pt(x0 + ch, -slope - fin)], roof, pt(x0, -slope), pt(xe, -slope), -tilt, 3);
        }
    }
    // The bottom: a panel on the front and a glued flap on the back.
    b.child("Fondo", &rect_pts(x3, h, x4, h + w), front, pt(x3, h), pt(x4, h), 90.0, 2);
    let (a, c) = (pt(x1 + REL, h), pt(x2 - REL, h));
    let f = b.child_path("", flap(a, c, pt((x1 + x2) / 2.0, 0.0), w - REL * 2.0, 0.1, radius.max(0.0)), back, a, c, 90.0, 3);
    b.glue(f);
}

/// A notch for a thumb, `d` across, in a polygon's top edge a→b (going into the panel, away
/// from `out`): the points to put between a and b.
fn thumb_notch(a: Point, c: Point, inside: Point, d: f64) -> Vec<Point> {
    let r = (d / 2.0).min(a.distance(c) * 0.3);
    if r < 0.5 * MM {
        return vec![];
    }
    let u = (c - a).normalize();
    let mut nrm = Vec2::new(-u.y, u.x);
    if (inside - a.midpoint(c)).dot(nrm) < 0.0 {
        nrm = -nrm;
    }
    let m = a.midpoint(c);
    (0..=12)
        .map(|k| {
            let t = std::f64::consts::PI * k as f64 / 12.0;
            m - u * (r * t.cos()) + nrm * (r * t.sin())
        })
        .collect()
}

/// A trapezoidal prism: its base `lb` × `wb`, its top `lt` × `wt` (larger or smaller), `h` high;
/// the walls glued at the corners by ears on the front and back, a lid on the back with a tuck,
/// dust flaps on the side walls under the lid and a thumb notch on the front.
fn trapezoid_lid(b: &mut Nb, lb: f64, wb: f64, lt: f64, wt: f64, h: f64, tuck: f64, thumb: f64, dust: f64) {
    let (dl, dw) = ((lt - lb) / 2.0, (wt - wb) / 2.0);
    // Each wall's slant height and how far it leans out.
    let (hf, lean_f) = ((h * h + dw * dw).sqrt(), dw.atan2(h).to_degrees());
    let (hs, lean_s) = ((h * h + dl * dl).sqrt(), dl.atan2(h).to_degrees());
    let base = b.root("Base", &rect_pts(0.0, 0.0, lb, wb));
    let mut front_pts = vec![pt(0.0, wb), pt(lb, wb), pt(lb + dl, wb + hf)];
    front_pts.extend(thumb_notch(pt(lb + dl, wb + hf), pt(-dl, wb + hf), pt(lb / 2.0, wb), thumb));
    front_pts.push(pt(-dl, wb + hf));
    let front = b.child("Frente", &front_pts, base, pt(0.0, wb), pt(lb, wb), 90.0 - lean_f, 0);
    let back = b.child("Trasera", &[pt(lb, 0.0), pt(0.0, 0.0), pt(-dl, -hf), pt(lb + dl, -hf)], base, pt(0.0, 0.0), pt(lb, 0.0), 90.0 - lean_f, 0);
    let left = b.child("Lateral", &[pt(0.0, 0.0), pt(0.0, wb), pt(-hs, wb + dw), pt(-hs, -dw)], base, pt(0.0, 0.0), pt(0.0, wb), 90.0 - lean_s, 2);
    let right = b.child("Lateral", &[pt(lb, wb), pt(lb, 0.0), pt(lb + hs, -dw), pt(lb + hs, wb + dw)], base, pt(lb, 0.0), pt(lb, wb), 90.0 - lean_s, 2);
    // Glue ears on the front and back walls' slanting sides, folded behind the side walls.
    let e = (wb.min(wt) * 0.3).min(hf * 0.8).max(4.0 * MM);
    for (wall, edges) in [(front, [(pt(0.0, wb), pt(-dl, wb + hf)), (pt(lb, wb), pt(lb + dl, wb + hf))]), (back, [(pt(0.0, 0.0), pt(-dl, -hf)), (pt(lb, 0.0), pt(lb + dl, -hf))])] {
        let mid = if wall == front { pt(lb / 2.0, wb + hf / 2.0) } else { pt(lb / 2.0, -hf / 2.0) };
        for (a, c) in edges {
            let ear = b.child_path("", flap(a, c, mid, e, 0.45, 0.0), wall, a, c, 90.0, 1);
            b.glue(ear);
        }
    }
    // Dust flaps on the side walls' tops, folded in under the lid.
    let dust = dust.clamp(0.0, wt.min(lt) * 0.5);
    if dust > 1.0 * MM {
        for (wall, a, c, inside) in [(left, pt(-hs, -dw + REL), pt(-hs, wb + dw - REL), pt(0.0, wb / 2.0)), (right, pt(lb + hs, -dw + REL), pt(lb + hs, wb + dw - REL), pt(lb, wb / 2.0))] {
            let f = b.child_path("", flap(a, c, inside, dust, 0.35, dust * 0.4), wall, a, c, 90.0, 3);
            b.layer(f, 1);
        }
    }
    // The lid on the back wall's top edge, as large as the top, with its tuck.
    let lid = b.child("Tapa", &rect_pts(-dl, -hf - wt, lb + dl, -hf), back, pt(-dl, -hf), pt(lb + dl, -hf), 90.0 + lean_f, 4);
    let d = tuck.clamp(5.0 * MM, (hf * 0.6).max(5.0 * MM));
    let (a, c) = (pt(-dl + REL, -hf - wt), pt(lb + dl - REL, -hf - wt));
    let t = b.child_path("Solapa", flap(a, c, pt(lb / 2.0, -hf - wt / 2.0), d, 0.12, d * 0.5), lid, a, c, 90.0, 5);
    b.layer(t, 1);
}

/// A tuck box whose side walls bulge out by `curve` (and the front and back pinch in to meet
/// them): creases in arcs, a tuck lid on the back and a bottom on the front, dust flaps on the
/// sides and a thumb notch on the front's top edge.
fn curved_box(b: &mut Nb, l: f64, w: f64, h: f64, curve: f64, tuck: f64, glue: f64, thumb: f64) {
    let g = glue.clamp(5.0 * MM, w.max(5.0 * MM));
    let (x1, x2, x3, x4, x5) = (g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w);
    let c = curve.clamp(-w * 0.3, w * 0.3);
    // A panel between two arcs (left bowing by dl, right by dr), its top and bottom straight;
    // `notch`: a thumb notch in its top edge.
    let panel = |xa: f64, dl: f64, xb: f64, dr: f64, notch: f64| -> BezPath {
        let mut p = BezPath::new();
        p.move_to(pt(xa, 0.0));
        for q in thumb_notch(pt(xa, 0.0), pt(xb, 0.0), pt((xa + xb) / 2.0, h), notch) {
            p.line_to(q);
        }
        p.line_to(pt(xb, 0.0));
        p.quad_to(pt(xb + 2.0 * dr, h / 2.0), pt(xb, h));
        p.line_to(pt(xa, h));
        p.quad_to(pt(xa + 2.0 * dl, h / 2.0), pt(xa, 0.0));
        p.close_path();
        p
    };
    let arc = |x: f64, dx: f64| {
        let mut p = BezPath::new();
        p.move_to(pt(x, 0.0));
        p.quad_to(pt(x + 2.0 * dx, h / 2.0), pt(x, h));
        p
    };
    let front = b.push("Frente", panel(x3, c, x4, -c, thumb), None, (Point::ZERO, Point::ZERO), 0.0, 0);
    b.roots.push(Root { panel: front, axis: V3::new(1.0, 0.0, 0.0), angle: 0.0, pivot: V3::ZERO, shift: V3::ZERO });
    let side1 = b.child_path("Lateral", panel(x2, -c, x3, c, 0.0), front, pt(x3, 0.0), pt(x3, h), 90.0, 0);
    b.panels[side1].crease = Some(arc(x3, c));
    let back = b.child_path("Trasera", panel(x1, c, x2, -c, 0.0), side1, pt(x2, 0.0), pt(x2, h), 90.0, 0);
    b.panels[back].crease = Some(arc(x2, -c));
    let taper = (g * 0.5).min(h * 0.12);
    let mut gp = BezPath::new();
    gp.move_to(pt(x1, 0.0));
    gp.line_to(pt(0.0, taper));
    gp.line_to(pt(0.0, h - taper));
    gp.line_to(pt(x1, h));
    gp.quad_to(pt(x1 + 2.0 * c, h / 2.0), pt(x1, 0.0));
    gp.close_path();
    let gl = b.child_path("Pegado", gp, back, pt(x1, 0.0), pt(x1, h), 90.0, 0);
    b.panels[gl].crease = Some(arc(x1, c));
    b.glue(gl);
    let side2 = b.child_path("Lateral", panel(x4, -c, x5, c, 0.0), front, pt(x4, 0.0), pt(x4, h), 90.0, 0);
    b.panels[side2].crease = Some(arc(x4, -c));
    // The lid on the back and the bottom on the front, each with its tuck.
    let d = tuck.clamp(5.0 * MM, (h * 0.6).max(5.0 * MM));
    let lid = b.child("Tapa", &rect_pts(x1, -w, x2, 0.0), back, pt(x1, 0.0), pt(x2, 0.0), 90.0, 2);
    let inside = pt((x1 + x2) / 2.0, 0.0);
    let t = b.child_path("Solapa", flap(pt(x1 + REL, -w), pt(x2 - REL, -w), inside, d, 0.12, d * 0.55), lid, pt(x1 + REL, -w), pt(x2 - REL, -w), 90.0, 3);
    b.layer(t, 1);
    let bottom = b.child("Fondo", &rect_pts(x3, h, x4, h + w), front, pt(x3, h), pt(x4, h), 90.0, 2);
    let inside = pt((x3 + x4) / 2.0, h);
    let t = b.child_path("Solapa", flap(pt(x3 + REL, h + w), pt(x4 - REL, h + w), inside, d, 0.12, d * 0.55), bottom, pt(x3 + REL, h + w), pt(x4 - REL, h + w), 90.0, 3);
    b.layer(t, 1);
    // Dust flaps on the sides, top and bottom.
    let dd = (w * 0.62).max(4.0 * MM).min(h * 0.45);
    for (side, xs) in [(side1, x2), (side2, x4)] {
        let (a, e) = (pt(xs + REL, 0.0), pt(xs + w - REL, 0.0));
        let f = b.child_path("", flap(a, e, pt(xs + w / 2.0, h), dd, 0.35, dd * 0.5), side, a, e, 90.0, 1);
        b.layer(f, 1);
        let (a, e) = (pt(xs + REL, h), pt(xs + w - REL, h));
        let f = b.child_path("", flap(a, e, pt(xs + w / 2.0, 0.0), dd, 0.35, dd * 0.5), side, a, e, 90.0, 1);
        b.layer(f, 1);
    }
}

// ---------------------------------------------------------------------------------------------
// More templates: crash-lock and 1-2-3 bottoms, a slotted box, a self-locking mailer, a carrier
// with a handle, a hang tab, a counter display, a cone, a slice of cake, a gem, an exploding box
// and a shopping bag.

/// A folding carton's four walls in a strip, `h` high: the glue flap, the back (`back_top`
/// higher: a hang tab), a side, the front (the root) and the other side. Returns the walls
/// (back, side, front, side) and where each one starts along the strip (and where it ends).
fn carton(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64, back_top: f64) -> ([usize; 4], [f64; 5]) {
    let g = glue.clamp(5.0 * MM, w.max(5.0 * MM));
    let xs = [g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w];
    let front = b.root("Frente", &rect_pts(xs[2], 0.0, xs[3], h));
    let side1 = b.child("Lateral", &rect_pts(xs[1], 0.0, xs[2], h), front, pt(xs[2], 0.0), pt(xs[2], h), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(xs[0], -back_top.max(0.0), xs[1], h), side1, pt(xs[1], 0.0), pt(xs[1], h), 90.0, 0);
    let taper = (g * 0.5).min(h * 0.12);
    let gl = b.child("Pegado", &[pt(xs[0], 0.0), pt(0.0, taper), pt(0.0, h - taper), pt(xs[0], h)], back, pt(xs[0], 0.0), pt(xs[0], h), 90.0, 0);
    b.glue(gl);
    let side2 = b.child("Lateral", &rect_pts(xs[3], 0.0, xs[4], h), front, pt(xs[3], 0.0), pt(xs[3], h), 90.0, 0);
    ([back, side1, front, side2], xs)
}

/// A tuck end at a carton's top (`top`) or bottom: the panel on wall `on` (the box's depth `w`)
/// with its tuck, and dust flaps on both side walls. `stage`: when the dust flaps fold (the panel
/// after them, its tuck last). Returns the panel.
#[allow(clippy::too_many_arguments)]
fn tuck_end(b: &mut Nb, walls: [usize; 4], xs: [f64; 5], on: usize, top: bool, w: f64, h: f64, tuck: f64, stage: u8) -> usize {
    let (y, dir) = if top { (0.0, -1.0) } else { (h, 1.0) };
    let (x0, x1) = (xs[on], xs[on + 1]);
    let ye = y + dir * w;
    let lid = b.child(if top { "Tapa" } else { "Fondo" }, &rect_pts(x0, y.min(ye), x1, y.max(ye)), walls[on], pt(x0, y), pt(x1, y), 90.0, stage + 1);
    let d = tuck.clamp(5.0 * MM, (h * 0.6).max(5.0 * MM));
    let (a, c) = (pt(x0 + REL, ye), pt(x1 - REL, ye));
    let t = b.child_path("Solapa", flap(a, c, pt((x0 + x1) / 2.0, y), d, 0.12, d * 0.55), lid, a, c, 90.0, stage + 2);
    b.layer(t, 1);
    let dd = (w * 0.62).max(4.0 * MM).min(h * 0.45);
    for k in [1, 3] {
        let (a, c) = (pt(xs[k] + REL, y), pt(xs[k + 1] - REL, y));
        let f = b.child_path("", flap(a, c, pt((xs[k] + xs[k + 1]) / 2.0, h / 2.0), dd, 0.35, dd * 0.5), walls[k], a, c, 90.0, stage);
        b.layer(f, 1);
    }
    lid
}

/// A rounded rectangle `w` × `h` round `c` (its corners `r`), as a polygon.
fn rounded_rect(c: Point, w: f64, h: f64, r: f64) -> Vec<Point> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let (x0, y0, x1, y1) = (c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0);
    let mut out = vec![];
    for (cx, cy, a0) in [(x1 - r, y0 + r, -90.0f64), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, 90.0), (x0 + r, y0 + r, 180.0)] {
        let steps = if r > 0.0 { 6 } else { 0 };
        for k in 0..=steps {
            let a = (a0 + 90.0 * k as f64 / steps.max(1) as f64).to_radians();
            out.push(pt(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    out
}

/// Cuts a hole in panel `i`: `pts` added to its outline, turning the other way from it so it
/// stays open in the 3D view.
fn hole(b: &mut Nb, i: usize, mut pts: Vec<Point>) {
    if pts.len() < 3 {
        return;
    }
    let face = flat(&b.panels[i].outline, 0.5).into_iter().next().unwrap_or_default();
    if (signed_area(&face) >= 0.0) == (signed_area(&pts) >= 0.0) {
        pts.reverse();
    }
    let o = &mut b.panels[i].outline;
    o.move_to(pts[0]);
    for p in &pts[1..] {
        o.line_to(*p);
    }
    o.close_path();
}

/// A window in a carton's front (the panel `i`, its box `r`): `pct` % of its width across (none
/// under 1 %), a little above its middle, its corners rounded.
fn window(b: &mut Nb, i: usize, r: Rect, pct: f64) {
    if pct < 1.0 {
        return;
    }
    let k = (pct / 100.0).clamp(0.05, 0.9);
    let (ww, wh) = (r.width() * k, r.height() * k * 0.6);
    let c = pt(r.center().x, r.y0 + r.height() * 0.42);
    hole(b, i, rounded_rect(c, ww, wh, (ww.min(wh) * 0.12).min(6.0 * MM)));
}

/// A euro slot (the hole a display hook goes through: a slot with a round head above its
/// middle) `w` wide round (0, 0).
fn euro_slot(w: f64) -> Vec<Point> {
    use std::f64::consts::PI;
    let a = w / 2.0;
    let s = (w * 0.09).max(1.0 * MM);
    let r = (w * 0.17).max(1.5 * MM).min(a - s - 0.5 * MM).max(0.5 * MM);
    let mut out = vec![];
    let mut arc = |c: Point, rad: f64, a0: f64, a1: f64, steps: usize| {
        for k in 0..=steps {
            let t = a0 + (a1 - a0) * k as f64 / steps as f64;
            out.push(pt(c.x + rad * t.cos(), c.y + rad * t.sin()));
        }
    };
    arc(pt(0.0, -s), r, PI, 2.0 * PI, 16);
    arc(pt(a - s, 0.0), s, -PI / 2.0, PI / 2.0, 8);
    arc(pt(-a + s, 0.0), s, PI / 2.0, 1.5 * PI, 8);
    out
}

/// A crash-lock (auto-lock) bottom on a carton's bottom edge: the back's and the front's flaps
/// meet in the middle with a step (a tongue into a notch), and each side flap carries a triangle
/// behind a 45° crease that's glued onto the next flap, so the bottom opens out by itself.
fn crash_bottom(b: &mut Nb, walls: [usize; 4], xs: [f64; 5], l: f64, w: f64, h: f64, stage: u8) {
    let half = w / 2.0;
    let e = (w * 0.12).clamp(1.0 * MM, half * 0.4);
    let ds = (half - e).min(l / 2.0 - REL).max(2.0 * MM);
    let q = l / 4.0;
    for (k, tongue) in [(0, false), (2, true)] {
        let (x0, x1) = (xs[k], xs[k + 1]);
        // Their depth at the ends and in the middle.
        let (de, dm) = if tongue { (half - e, half + e) } else { (half + e, half - e) };
        let mut pts = vec![pt(x0, h), pt(x1, h), pt(x1, h + de), pt(x1 - q, h + de), pt(x1 - q, h + dm), pt(x0 + q, h + dm), pt(x0 + q, h + de), pt(x0, h + de)];
        // The front's flap meets the glue triangle of the side before it along its left edge.
        if tongue && ds < de {
            pts.push(pt(x0, h + ds));
        }
        b.child("", &pts, walls[k], pt(x0, h), pt(x1, h), 90.0, stage);
    }
    for k in [1, 3] {
        let (x0, x1) = (xs[k], xs[k + 1]);
        let side = b.child("", &[pt(x0, h), pt(x1, h), pt(x1 - ds, h + ds), pt(x0 + ds, h + ds)], walls[k], pt(x0, h), pt(x1, h), 90.0, stage);
        b.layer(side, 1);
        let g = b.child("", &[pt(x1, h), pt(x1, h + ds), pt(x1 - ds, h + ds)], side, pt(x1, h), pt(x1 - ds, h + ds), 0.0, stage);
        b.glue(g);
    }
}

/// A 1-2-3 (snap-lock) bottom on a carton's bottom edge: the side flaps slant at 45° towards the
/// back, the back's flap has a notch and the front's a tongue that tucks under it; no glue.
fn snap_bottom(b: &mut Nb, walls: [usize; 4], xs: [f64; 5], l: f64, w: f64, h: f64, stage: u8) {
    let u = w / 4.0;
    let s = 2.0 * u;
    let dd = s.min(l / 3.0);
    let q = l / 4.0;
    let (x0, x1) = (xs[0], xs[1]);
    let back = b.child("", &[pt(x0, h), pt(x1, h), pt(x1, h + 3.0 * u), pt(x1 - q, h + 3.0 * u), pt(x1 - q, h + s), pt(x0 + q, h + s), pt(x0 + q, h + 3.0 * u), pt(x0, h + 3.0 * u)], walls[0], pt(x0, h), pt(x1, h), 90.0, stage + 1);
    b.layer(back, 1);
    let (x0, x1) = (xs[1], xs[2]);
    let f = b.child("", &[pt(x0, h), pt(x1, h), pt(x1, h + 3.0 * u), pt(x0 + s, h + 3.0 * u), pt(x0 + s, h + s)], walls[1], pt(x0, h), pt(x1, h), 90.0, stage);
    b.layer(f, 2);
    let (x0, x1) = (xs[2], xs[3]);
    b.child("", &[pt(x0, h), pt(x1, h), pt(x1 - dd, h + dd), pt(x1 - dd, h + dd + u), pt(x0 + dd, h + dd + u), pt(x0 + dd, h + dd)], walls[2], pt(x0, h), pt(x1, h), 90.0, stage + 2);
    let (x0, x1) = (xs[3], xs[4]);
    let f = b.child("", &[pt(x0, h), pt(x1, h), pt(x1 - s, h + s), pt(x1 - s, h + 3.0 * u), pt(x0, h + 3.0 * u)], walls[3], pt(x0, h), pt(x1, h), 90.0, stage);
    b.layer(f, 2);
}

/// A carton with a crash-lock bottom and a tuck top (and a window in the front).
#[allow(clippy::too_many_arguments)]
fn auto_bottom(b: &mut Nb, l: f64, w: f64, h: f64, tuck: f64, glue: f64, window_pct: f64, snap: bool) {
    let (walls, xs) = carton(b, l, w, h, glue, 0.0);
    if snap {
        snap_bottom(b, walls, xs, l, w, h, 1);
    } else {
        crash_bottom(b, walls, xs, l, w, h, 1);
    }
    tuck_end(b, walls, xs, 0, true, w, h, tuck, 4);
    window(b, walls[2], Rect::new(xs[2], 0.0, xs[3], h), window_pct);
}

/// A regular slotted container: four flaps at the top and at the bottom, half the width deep
/// (the long ones deeper by `overlap` % of that, to overlap), with slots between them.
fn slotted(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64, overlap: f64, t: f64) {
    let (walls, xs) = carton(b, l, w, h, glue, 0.0);
    let s = (2.0 * t).max(1.0 * MM).min(w * 0.08);
    let major = w / 2.0 * (1.0 + overlap.clamp(0.0, 100.0) / 100.0);
    for (top, first) in [(false, 1u8), (true, 3u8)] {
        let (y, dir) = if top { (0.0, -1.0) } else { (h, 1.0) };
        for k in 0..4 {
            let (x0, x1) = (xs[k] + s / 2.0, xs[k + 1] - s / 2.0);
            let long = k % 2 == 0;
            let ye = y + dir * if long { major } else { w / 2.0 };
            let f = b.child("", &rect_pts(x0, y.min(ye), x1, y.max(ye)), walls[k], pt(x0, y), pt(x1, y), 90.0, first + u8::from(long));
            // The short flaps under the long ones; the back's under the front's.
            b.layer(f, if !long { 2 } else if k == 0 { 1 } else { 0 });
        }
    }
}

/// A roll-end tuck-front mailer: the base; front and back walls with ears that fold in behind
/// the side walls; double side walls (the inner layer rolls over the ears and its tabs lock into
/// slots in the base); a lid on the back with side flaps and a front tuck with rounded ears; no
/// glue. `thumb`: a notch in the front wall's top edge.
fn roll_mailer(b: &mut Nb, l: f64, w: f64, h: f64, t: f64, thumb: f64) {
    let base = b.root("Base", &rect_pts(0.0, 0.0, l, w));
    let mut fp = vec![pt(0.0, w), pt(l, w), pt(l, w + h)];
    fp.extend(thumb_notch(pt(l, w + h), pt(0.0, w + h), pt(l / 2.0, w), thumb));
    fp.push(pt(0.0, w + h));
    let front = b.child("Frente", &fp, base, pt(0.0, w), pt(l, w), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(0.0, -h, l, 0.0), base, pt(0.0, 0.0), pt(l, 0.0), 90.0, 0);
    let e = (w * 0.4).min(h * 1.5).max(4.0 * MM);
    for (wall, y0, y1) in [(front, w, w + h), (back, -h, 0.0)] {
        let mid = pt(l / 2.0, (y0 + y1) / 2.0);
        for xe in [0.0, l] {
            let (a, c) = (pt(xe, y0 + REL), pt(xe, y1 - REL));
            let ear = b.child_path("", flap(a, c, mid, e, 0.1, 0.0), wall, a, c, 90.0, 1);
            b.layer(ear, 1);
        }
    }
    // The side walls, each doubled by a layer that rolls in over the ears.
    let hi = (h - t - 0.3 * MM).max(h * 0.5);
    let (ya, yb) = (t + REL, w - t - REL);
    let tab_w = ((yb - ya) / 6.0).clamp(2.0 * MM, 25.0 * MM);
    let tab_d = t + 1.5 * MM;
    for (xe, s) in [(0.0, -1.0), (l, 1.0)] {
        let xo = xe + s * h;
        let outer = b.child("Lateral", &rect_pts(xe.min(xo), 0.0, xe.max(xo), w), base, pt(xe, 0.0), pt(xe, w), 90.0, 2);
        let xi = xo + s * hi;
        let mut pts = vec![pt(xo, ya), pt(xi, ya)];
        for frac in [0.25, 0.75] {
            let yc = ya + (yb - ya) * frac;
            let (y0, y1) = (yc - tab_w / 2.0, yc + tab_w / 2.0);
            let sl = (tab_d * 0.5).min(tab_w * 0.25);
            pts.extend([pt(xi, y0), pt(xi + s * tab_d, y0 + sl), pt(xi + s * tab_d, y1 - sl), pt(xi, y1)]);
            // Its slot in the base, beside the fold.
            let (sx, sw) = (xe - s * (t * 0.5 + 0.4 * MM), t * 0.5 + 0.3 * MM);
            hole(b, base, rect_pts(sx - sw, y0 - 0.5 * MM, sx + sw, y1 + 0.5 * MM));
        }
        pts.extend([pt(xi, yb), pt(xo, yb)]);
        let inner = b.child("", &pts, outer, pt(xo, ya), pt(xo, yb), 180.0, 3);
        b.layer(inner, 2);
    }
    // The lid on the back (a board deeper than the base), its side flaps and the front tuck.
    let wl = w + t;
    let lid = b.child("Tapa", &rect_pts(0.0, -h - wl, l, -h), back, pt(0.0, -h), pt(l, -h), 90.0, 5);
    let fd = (h - t - REL).max(4.0 * MM);
    let mid = pt(l / 2.0, -h - wl / 2.0);
    for xe in [0.0, l] {
        let (a, c) = (pt(xe, -h - wl + REL), pt(xe, -h - REL));
        let f = b.child_path("", flap(a, c, mid, fd, 0.45, fd * 0.3), lid, a, c, 90.0, 4);
        b.layer(f, 3);
    }
    let yt = -h - wl;
    let td = (h - t - REL).max(4.0 * MM);
    let tuck = b.child("Solapa", &rect_pts(0.0, yt - td, l, yt), lid, pt(0.0, yt), pt(l, yt), 90.0, 4);
    b.layer(tuck, 1);
    let ear = (h * 0.85).min(w * 0.45).max(4.0 * MM);
    let tm = pt(l / 2.0, yt - td / 2.0);
    for xe in [0.0, l] {
        let (a, c) = (pt(xe, yt - td + REL), pt(xe, yt - REL));
        let f = b.child_path("", flap(a, c, tm, ear, 0.15, ear * 0.7), tuck, a, c, 90.0, 4);
        b.layer(f, 3);
    }
}

/// A carrier with a handle (FEFCO 0217): a 1-2-3 bottom; at the top the sides' triangles fold in
/// and the front and back fold over them, half the depth each, their handle panels (`grip` high,
/// a hand hole `hole_w` wide) standing up back to back.
fn handle_box(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64, grip: f64, hole_w: f64) {
    let (walls, xs) = carton(b, l, w, h, glue, 0.0);
    snap_bottom(b, walls, xs, l, w, h, 1);
    let half = w / 2.0;
    let rise = (w * 0.53).min(l * 0.45);
    for k in [1, 3] {
        let (x0, x1) = (xs[k], xs[k + 1]);
        let xm = (x0 + x1) / 2.0;
        let tri = b.child("", &[pt(x0 + REL, 0.0), pt(x1 - REL, 0.0), pt(xm, -rise)], walls[k], pt(x0 + REL, 0.0), pt(x1 - REL, 0.0), 90.0, 4);
        b.layer(tri, 1);
        let sw = (0.5 * MM).max(w * 0.008);
        hole(b, tri, rect_pts(xm - sw, -rise * 0.6, xm + sw, -1.0 * MM));
    }
    let grip = grip.clamp(10.0 * MM, (l * 1.5).max(10.0 * MM));
    for k in [0, 2] {
        let (x0, x1) = (xs[k], xs[k + 1]);
        let roof = b.child("Tapa", &rect_pts(x0, -half, x1, 0.0), walls[k], pt(x0, 0.0), pt(x1, 0.0), 90.0, 5);
        let c = (grip * 0.3).min(l * 0.12);
        let pts = [pt(x0, -half), pt(x1, -half), pt(x1, -half - grip + c), pt(x1 - c, -half - grip), pt(x0 + c, -half - grip), pt(x0, -half - grip + c)];
        // Standing up (a hair past upright, so the two meet at their foot and part at the top).
        let grip_panel = b.child("Asa", &pts, roof, pt(x0, -half), pt(x1, -half), -91.0, 6);
        let hw = hole_w.min(l - 2.0 * c - 4.0 * MM);
        if hw > 3.0 * MM {
            let hh = (grip * 0.32).min(24.0 * MM).min(hw);
            hole(b, grip_panel, rounded_rect(pt((x0 + x1) / 2.0, -half - grip * 0.55), hw, hh, hh / 2.0));
        }
    }
}

/// A tuck box with a hang tab: the back rises `tab` above the top, doubled by a flap folded down
/// behind it (glued), both with a euro slot for a hook; the lid is on the front (its tuck goes in
/// behind the back) and the bottom on the back; a window in the front.
#[allow(clippy::too_many_arguments)]
fn hanging_box(b: &mut Nb, l: f64, w: f64, h: f64, tuck: f64, glue: f64, tab: f64, window_pct: f64) {
    let tab = tab.clamp(8.0 * MM, (h * 1.5).max(8.0 * MM));
    let (walls, xs) = carton(b, l, w, h, glue, tab);
    let (x0, x1) = (xs[0], xs[1]);
    let backing = b.child("", &rect_pts(x0 + REL, -2.0 * tab + 1.0 * MM, x1 - REL, -tab), walls[0], pt(x0 + REL, -tab), pt(x1 - REL, -tab), 180.0, 0);
    b.glue(backing);
    // The hook's hole in both layers, mirrored about their fold so they meet.
    let slot = euro_slot((l * 0.42).min(tab * 1.6).min(34.0 * MM));
    let (xm, yc) = ((x0 + x1) / 2.0, -tab * 0.55);
    hole(b, walls[0], slot.iter().map(|p| pt(xm + p.x, yc + p.y)).collect());
    hole(b, backing, slot.iter().map(|p| pt(xm + p.x, -2.0 * tab - yc - p.y)).collect());
    tuck_end(b, walls, xs, 2, true, w, h, tuck, 1);
    tuck_end(b, walls, xs, 0, false, w, h, tuck, 1);
    window(b, walls[2], Rect::new(xs[2], 0.0, xs[3], h), window_pct);
}

/// A counter display: a tray with a low front (`front` high), a tall back (`h` high and a header
/// `header` above it, its corners rounded) and side walls sloping between them, each with flaps
/// glued inside the front and the back (half their width).
fn display_box(b: &mut Nb, l: f64, w: f64, h: f64, front: f64, header: f64) {
    let f = front.clamp(3.0 * MM, h);
    let base = b.root("Base", &rect_pts(0.0, 0.0, l, w));
    let top = h + header.max(0.0);
    let r = if header > 1.0 * MM { (header * 0.5).min(l * 0.12) } else { 0.0 };
    let mut back = BezPath::new();
    back.move_to(pt(0.0, 0.0));
    back.line_to(pt(l, 0.0));
    back.line_to(pt(l, -top + r));
    if r > 0.0 {
        back.quad_to(pt(l, -top), pt(l - r, -top));
    }
    back.line_to(pt(r, -top));
    if r > 0.0 {
        back.quad_to(pt(0.0, -top), pt(0.0, -top + r));
    }
    back.close_path();
    b.child_path("Trasera", back, base, pt(0.0, 0.0), pt(l, 0.0), 90.0, 0);
    b.child("Frente", &rect_pts(0.0, w, l, w + f), base, pt(0.0, w), pt(l, w), 90.0, 0);
    let depth = (l / 2.0 - REL).max(3.0 * MM);
    for (xe, s) in [(0.0, -1.0), (l, 1.0)] {
        let side = b.child("Lateral", &[pt(xe, 0.0), pt(xe, w), pt(xe + s * f, w), pt(xe + s * h, 0.0)], base, pt(xe, 0.0), pt(xe, w), 90.0, 1);
        for (y, hh) in [(0.0, h), (w, f)] {
            let (a, c) = (pt(xe + s * REL, y), pt(xe + s * (hh - REL), y));
            let g = b.child_path("", flap(a, c, pt(xe + s * hh / 2.0, w / 2.0), depth, 0.08, 0.0), side, a, c, 90.0, 2);
            b.glue(g);
        }
    }
}

/// Turns a folded piece (the panels from `root`) so that the line from `bottom` to `top` (where
/// they are once folded, before turning) points up.
fn stand_up(b: &mut Nb, root: usize, top: V3, bottom: V3) {
    let a = top.sub(bottom).norm();
    let up = V3::new(0.0, -1.0, 0.0);
    let mut axis = a.cross(up);
    let (s, c) = (axis.len(), a.dot(up));
    if s < 1e-9 {
        if c > 0.0 {
            return;
        }
        axis = V3::new(1.0, 0.0, 0.0);
    }
    let pivot = V3::from(centroid(&b.panels[root].outline));
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == root) {
        r.axis = axis.norm();
        r.angle = s.atan2(c).to_degrees();
        r.pivot = pivot;
        r.shift = V3::ZERO;
    }
}

/// A cone (a frustum when both diameters, `top` and `bottom`, are more than 0), `h` high: a fan
/// of facets round its point with a glue flap, closed at the bottom (`caps` 1) or at both ends
/// (2) by polygons glued to teeth on the facets.
fn cone(b: &mut Nb, top: f64, bottom: f64, h: f64, caps: u8, glue: f64) {
    use std::f64::consts::{PI, TAU};
    let n = 48usize;
    let wide_top = top > bottom;
    let rw = (top.max(bottom) / 2.0).max(2.0 * MM);
    let mut rn = (top.min(bottom) / 2.0).clamp(0.0, rw - 0.2 * MM);
    if rn < 0.3 * MM {
        rn = 0.0;
    }
    let h = h.max(2.0 * MM);
    // Its point (where the slant lines meet), the slant edges and each facet's angle in the net.
    let full = h * rw / (rw - rn);
    let ew = (full * full + rw * rw).sqrt();
    let en = ew * rn / rw;
    let side = 2.0 * rw * (PI / n as f64).sin();
    let beta = 2.0 * (side / (2.0 * ew)).clamp(-1.0, 1.0).asin();
    // The fold between neighbouring facets, from their normals.
    let corner = |k: usize| {
        let a = TAU * k as f64 / n as f64;
        V3::new(rw * a.cos(), rw * a.sin(), 0.0)
    };
    let apex = V3::new(0.0, 0.0, full);
    let normal = |k: usize| corner(k).sub(apex).cross(corner(k + 1).sub(apex)).norm();
    let fold = normal(0).dot(normal(1)).clamp(-1.0, 1.0).acos().to_degrees();
    // The facets fan round the point, the middle one hanging straight down.
    let m = n / 2;
    let rayf = |k: f64, r: f64| {
        let a = PI / 2.0 + (k - m as f64 - 0.5) * beta;
        pt(r * a.cos(), r * a.sin())
    };
    let ray = |k: usize, r: f64| rayf(k as f64, r);
    let facet = |k: usize| -> Vec<Point> {
        if rn > 0.0 {
            vec![ray(k, en), ray(k, ew), ray(k + 1, ew), ray(k + 1, en)]
        } else {
            vec![Point::ZERO, ray(k, ew), ray(k + 1, ew)]
        }
    };
    let mut ids = vec![0usize; n];
    ids[m] = b.root("Cuerpo", &facet(m));
    b.panels[ids[m]].soft = true;
    for k in m + 1..n {
        ids[k] = b.child("", &facet(k), ids[k - 1], ray(k, en), ray(k, ew), fold, 0);
        b.panels[ids[k]].soft = true;
    }
    for k in (0..m).rev() {
        ids[k] = b.child("", &facet(k), ids[k + 1], ray(k + 1, en), ray(k + 1, ew), fold, 0);
        b.panels[ids[k]].soft = true;
    }
    // The glue flap: the fan carried on past its last facet, `glue` wide at the wide end (less
    // towards the point) and a little short of both ends, in slivers that follow the curve.
    let g = glue.clamp(3.0 * MM, 15.0 * MM);
    let span = (g / ew).min(PI / 3.0) / beta;
    let inset = (1.5 * MM).min((ew - en) * 0.1);
    let (r0, r1) = (en + inset, ew - inset);
    let mut prev = ids[n - 1];
    let mut done = 0.0;
    while done < span - 1e-9 {
        let step = (span - done).min(1.0);
        let (k0, k1) = (n as f64 + done, n as f64 + done + step);
        let pts = [rayf(k0, r0), rayf(k0, r1), rayf(k1, r1), rayf(k1, r0)];
        let i = b.child(if done == 0.0 { "Pegado" } else { "" }, &pts, prev, pts[0], pts[1], fold, 0);
        b.glue(i);
        b.panels[i].soft = done > 0.0;
        // Not an edge to find a partner for (the caps' teeth).
        b.panels[i].poly = None;
        prev = i;
        done += step;
    }
    // The ends closed by polygons on the middle facet: the bottom, and the top too.
    let alpha = full.atan2(rw * (PI / n as f64).cos()).to_degrees();
    let mid = centroid_pts(&facet(m));
    let mut capped = false;
    for (want, at_top) in [(caps >= 1, false), (caps >= 2, true)] {
        let wide = at_top == wide_top;
        if !want || (!wide && rn <= 0.0) {
            continue;
        }
        let r = if wide { ew } else { en };
        let (a, c) = (ray(m, r), ray(m + 1, r));
        b.child(if at_top { "Tapa" } else { "Fondo" }, &ngon_on_edge(c, a, n, mid), ids[m], a, c, if wide { 180.0 - alpha } else { alpha }, 1);
        capped = true;
    }
    if capped {
        add_tabs(b, (glue * 0.4).clamp(2.0 * MM, 6.0 * MM));
    }
    // Standing up: the end with the top diameter up.
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let ring = |r: f64| (0..n).fold(V3::ZERO, |s, k| s.add(xf[ids[k]].apply(V3::from(ray(k, r))))).scale(1.0 / n as f64);
    let (wide_c, narrow_c) = (ring(ew), ring(en));
    let (up, down) = if wide_top { (wide_c, narrow_c) } else { (narrow_c, wide_c) };
    stand_up(b, ids[m], up, down);
}

/// A wedge-shaped tray for a slice of cake, its point at `at`: a triangular base `l` long with an
/// angle of `alpha`° at the point, walls `h` high round it, ears `ear` deep on the back wall's
/// ends and a flap at the point (tucked in, or glued when `glued`), and thumb notches `thumb`
/// across in the side walls. Returns the base.
#[allow(clippy::too_many_arguments)]
fn wedge_tray(b: &mut Nb, name: &str, at: Point, l: f64, alpha: f64, h: f64, ear: f64, glued: bool, thumb: f64) -> usize {
    let hw = l * (alpha.to_radians() / 2.0).tan();
    let (a, p1, p2) = (at, at + Vec2::new(-hw, l), at + Vec2::new(hw, l));
    let base = b.root(name, &[a, p2, p1]);
    let c = centroid_pts(&[a, p1, p2]);
    let mut walls = vec![];
    for (p, q, notch, wname) in [(a, p2, thumb, "Lateral"), (p2, p1, 0.0, "Trasera"), (p1, a, thumb, "Lateral")] {
        let u = (q - p).normalize();
        let mut nrm = Vec2::new(-u.y, u.x);
        if (p.midpoint(q) - c).dot(nrm) < 0.0 {
            nrm = -nrm;
        }
        let mut pts = vec![p, q, q + nrm * h];
        pts.extend(thumb_notch(q + nrm * h, p + nrm * h, p.midpoint(q), notch));
        pts.push(p + nrm * h);
        walls.push((b.child(wname, &pts, base, p, q, 90.0, 0), p, q, nrm));
    }
    let set = |b: &mut Nb, i: usize| {
        if glued {
            b.glue(i);
        } else {
            b.layer(i, 1);
        }
    };
    // Ears on the back wall's ends, folded in along the side walls.
    let (wb, p, q, nrm) = walls[1];
    let wc = p.midpoint(q) + nrm * (h / 2.0);
    for e in [q, p] {
        let (e0, e1) = (e + nrm * REL, e + nrm * (h - REL));
        let f = b.child_path("", flap(e0, e1, wc, ear, 0.18, 0.0), wb, e0, e1, 90.0 + alpha / 2.0, 1);
        set(b, f);
    }
    // A flap on the first side wall's end at the point, folded in along the other one.
    let (ws, p, q, nrm) = walls[0];
    let (e0, e1) = (p + nrm * REL, p + nrm * (h - REL));
    let f = b.child_path("", flap(e0, e1, p.midpoint(q) + nrm * (h / 2.0), ear.min(l * 0.5), 0.25, 0.0), ws, e0, e1, 180.0 - alpha, 1);
    set(b, f);
    base
}

/// A box for a slice of cake: a wedge tray, and its lid (`clear` % larger, its ears and point's
/// flap glued, thumb notches in its sides) which turns over onto it once folded.
fn cake_slice(b: &mut Nb, l: f64, h: f64, alpha: f64, clear: f64, thumb: f64, glue: f64) {
    let alpha = alpha.clamp(10.0, 120.0);
    wedge_tray(b, "Base", Point::ZERO, l, alpha, h, h * 0.85, false, 0.0);
    let k = 1.0 + clear.clamp(0.0, 30.0) / 100.0;
    let (ll, lh) = (l * k, h * k);
    let reach = |len: f64, hh: f64| len * (alpha.to_radians() / 2.0).tan() + hh * 1.2;
    let dx = reach(l, h) + 12.0 * MM + reach(ll, lh);
    let lid = wedge_tray(b, "Tapa", pt(dx, 0.0), ll, alpha, lh, glue.clamp(5.0 * MM, (lh * 0.9).max(5.0 * MM)), true, thumb);
    // Folded, the lid turns over (about its middle line) and sits on the base, a little open.
    let (cb, cl) = (pt(0.0, l * 2.0 / 3.0), pt(dx, ll * 2.0 / 3.0));
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == lid) {
        r.axis = V3::new(0.0, 1.0, 0.0);
        r.angle = 180.0;
        r.pivot = V3::new(cl.x, cl.y, -lh / 2.0);
        r.shift = V3::new(cb.x - cl.x, cb.y - cl.y, -(h + 12.0 * MM));
    }
}

/// A fan of triangles round `point`: the middle one (`first`, on the edge g0–g1) and `right` and
/// `left` more turned round the point either way, each folded `fold`° on the one before. Returns
/// the faces at its two ends.
#[allow(clippy::too_many_arguments)]
fn fan(b: &mut Nb, g0: Point, g1: Point, point: Point, first: usize, right: usize, left: usize, fold: f64) -> (usize, usize) {
    let mut step = (g1 - point).atan2() - (g0 - point).atan2();
    while step > std::f64::consts::PI {
        step -= std::f64::consts::TAU;
    }
    while step < -std::f64::consts::PI {
        step += std::f64::consts::TAU;
    }
    let turn = |p: Point, a: f64| {
        let (sn, cs) = a.sin_cos();
        let v = p - point;
        point + Vec2::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs)
    };
    let mut ends = [first; 2];
    for (e, count, sign) in [(0, right, 1.0), (1, left, -1.0)] {
        let mut prev = first;
        for j in 1..=count {
            let a = step * sign * j as f64;
            let pts = [turn(g0, a), turn(g1, a), point];
            // The edge it shares with the one before.
            let shared = if sign > 0.0 { pts[0] } else { pts[1] };
            prev = b.child("", &pts, prev, point, shared, fold, 0);
        }
        ends[e] = prev;
    }
    (ends[0], ends[1])
}

/// A gem: two pyramids of `n` sides joined at their bases (`d` across the corners), the crown
/// `crown` % of the height `h` and the pavilion the rest. The two fans of faces share one girdle
/// edge; glue tabs close the rest, and a tuck closes the crown.
fn gem(b: &mut Nb, d: f64, h: f64, n: usize, crown: f64, glue: f64) {
    use std::f64::consts::{PI, TAU};
    let n = n.clamp(3, 12);
    let r = (d / 2.0).max(2.0 * MM);
    let hc = (h * crown.clamp(5.0, 95.0) / 100.0).max(1.0 * MM);
    let hp = (h - hc).max(1.0 * MM);
    let s = 2.0 * r * (PI / n as f64).sin();
    let apo = r * (PI / n as f64).cos();
    // The folds between neighbouring faces of each pyramid (from their normals), and at the girdle.
    let corner = |k: usize| {
        let a = TAU * k as f64 / n as f64;
        V3::new(r * a.cos(), r * a.sin(), 0.0)
    };
    let between = |hh: f64| {
        let apex = V3::new(0.0, 0.0, hh);
        let nr = |k: usize| corner(k).sub(apex).cross(corner(k + 1).sub(apex)).norm();
        nr(0).dot(nr(1)).clamp(-1.0, 1.0).acos().to_degrees()
    };
    let girdle = 180.0 - (hc.atan2(apo) + hp.atan2(apo)).to_degrees();
    // The middle faces share the girdle edge g0–g1: the crown's point above it, the pavilion's below.
    let (g0, g1) = (pt(-s / 2.0, 0.0), pt(s / 2.0, 0.0));
    let (ec, ep) = ((hc * hc + r * r).sqrt(), (hp * hp + r * r).sqrt());
    let pc = pt(0.0, -(ec * ec - s * s / 4.0).max(0.0).sqrt());
    let pp = pt(0.0, (ep * ep - s * s / 4.0).max(0.0).sqrt());
    let (right, left) = (n / 2, n - 1 - n / 2);
    let pav = b.root("", &[g0, g1, pp]);
    let cr = b.child("", &[g1, g0, pc], pav, g0, g1, girdle, 0);
    let (pav_end, _) = fan(b, g0, g1, pp, pav, right, left, between(hp));
    let (crown_end, _) = fan(b, g0, g1, pc, cr, right, left, between(hc));
    // The seams: the crown's closes with a tuck (it opens there), the pavilion's with a glue
    // flap; each tapers towards the point so it stays on the face it lies against.
    for (end, slant, fold, tuck) in [(crown_end, 2.0 * (s / (2.0 * ec)).asin(), between(hc), true), (pav_end, 2.0 * (s / (2.0 * ep)).asin(), between(hp), false)] {
        let Some(face) = b.panels[end].poly.clone() else { continue };
        let (a, c) = (face[2], face[1]);
        let len = a.distance(c).max(1e-6);
        let u = (c - a) / len;
        let mut nrm = Vec2::new(-u.y, u.x);
        if (centroid_pts(&face) - a.midpoint(c)).dot(nrm) > 0.0 {
            nrm = -nrm;
        }
        let cot = 1.0 / slant.tan().max(0.05);
        let d = (glue * if tuck { 1.2 } else { 1.0 }).clamp(3.0 * MM, 15.0 * MM).min(0.8 * len / (cot * 1.1 + 0.35));
        let pts = [a, a + u * (d * cot * 1.1) + nrm * d, c - u * (d * 0.35) + nrm * d, c];
        let f = b.child("", &pts, end, a, c, fold, 1);
        if tuck {
            b.layer(f, 1);
        } else {
            b.glue(f);
        }
        // Not an edge to give a tab to.
        b.panels[f].poly = None;
    }
    add_tabs(b, glue.clamp(3.0 * MM, 10.0 * MM));
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let (top, bottom) = (xf[cr].apply(V3::from(pc)), xf[pav].apply(V3::from(pp)));
    stand_up(b, pav, top, bottom);
}

/// An exploding box: a regular polygon (`d` across its flats) with walls `h` high, not glued,
/// and a lid (`clear` % larger, `lid_h` high, its walls glued at the corners) that holds them up;
/// once folded the lid turns over onto the base.
#[allow(clippy::too_many_arguments)]
fn exploding(b: &mut Nb, d: f64, h: f64, n: usize, lid_h: f64, clear: f64, glue: f64, t: f64) {
    use std::f64::consts::{PI, TAU};
    let n = n.clamp(3, 12);
    let ngon = |c: Point, apo: f64| -> Vec<Point> {
        let r = apo / (PI / n as f64).cos();
        let start = PI / 2.0 + PI / n as f64;
        (0..n)
            .map(|k| {
                let a = start + TAU * k as f64 / n as f64;
                c + Vec2::new(r * a.cos(), r * a.sin())
            })
            .collect()
    };
    // Walls `hh` high on every edge of the polygon `pts` (its panel `base`).
    let walls = |b: &mut Nb, pts: &[Point], base: usize, hh: f64| -> Vec<(usize, Point, Point, Vec2)> {
        let c = centroid_pts(pts);
        (0..pts.len())
            .map(|k| {
                let (p, q) = (pts[k], pts[(k + 1) % pts.len()]);
                let u = (q - p).normalize();
                let mut nrm = Vec2::new(-u.y, u.x);
                if (p.midpoint(q) - c).dot(nrm) < 0.0 {
                    nrm = -nrm;
                }
                (b.child(if k == 0 { "Pared" } else { "" }, &[p, q, q + nrm * hh, p + nrm * hh], base, p, q, 90.0, 0), p, q, nrm)
            })
            .collect()
    };
    let apo = (d / 2.0).max(5.0 * MM);
    let base_pts = ngon(Point::ZERO, apo);
    let base = b.root("Base", &base_pts);
    walls(b, &base_pts, base, h);
    // The lid beside the base.
    let k = 1.0 + clear.clamp(0.0, 30.0) / 100.0;
    let apo2 = apo * k + t;
    let lid_h = lid_h.clamp(5.0 * MM, h.max(5.0 * MM));
    let cos = (PI / n as f64).cos();
    let dx = apo / cos + h + 15.0 * MM + apo2 / cos + lid_h;
    let lid_pts = ngon(pt(dx, 0.0), apo2);
    let lid = b.root("Tapa", &lid_pts);
    let g = glue.clamp(4.0 * MM, (lid_h * 0.9).max(4.0 * MM));
    for (wi, p, q, nrm) in walls(b, &lid_pts, lid, lid_h) {
        // A glue flap on its end, folded onto the next wall.
        let (a, c) = (q + nrm * REL, q + nrm * (lid_h - REL));
        let f = b.child_path("", flap(a, c, p.midpoint(q) + nrm * (lid_h / 2.0), g, 0.18, 0.0), wi, a, c, 360.0 / n as f64, 1);
        b.glue(f);
    }
    // Folded, the lid turns over (about its upright middle line) and sits on the base, a little
    // open.
    if let Some(r) = b.roots.iter_mut().find(|r| r.panel == lid) {
        r.axis = V3::new(0.0, 1.0, 0.0);
        r.angle = 180.0;
        r.pivot = V3::new(dx, 0.0, -lid_h / 2.0);
        r.shift = V3::new(-dx, 0.0, -(h + 12.0 * MM));
    }
}

/// A shopping bag: a paper bag whose faces and hem (`hem` deep, folded in) have two pairs of
/// holes `hole_d` across for cord handles, `apart` apart, that meet when the hem is folded.
#[allow(clippy::too_many_arguments)]
fn shopping_bag(b: &mut Nb, l: f64, w: f64, h: f64, hem: f64, glue: f64, apart: f64, hole_d: f64) {
    let (faces, hems, hem, xs) = bag(b, l, w, h, hem, glue);
    if hole_d < 0.5 * MM {
        return;
    }
    let r = hole_d / 2.0;
    let apart = apart.clamp(hole_d * 2.0, (l - 2.0 * hole_d).max(hole_d * 2.0));
    let circle = |c: Point| -> Vec<Point> {
        (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                pt(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect()
    };
    for (face, hm, x0, x1) in [(faces[0], hems[0], xs[0], xs[1]), (faces[1], hems[1], xs[3], xs[4])] {
        let xm = (x0 + x1) / 2.0;
        for x in [xm - apart / 2.0, xm + apart / 2.0] {
            hole(b, face, circle(pt(x, hem / 2.0)));
            hole(b, hm, circle(pt(x, -hem / 2.0)));
        }
    }
}

fn polyhedron(b: &mut Nb, a: f64, solid: Solid) {
    let fold = 180.0 - solid.dihedral();
    match solid {
        Solid::Tetra => {
            let hgt = a * 3f64.sqrt() / 2.0;
            let t0 = b.root("", &[pt(0.0, 0.0), pt(a, 0.0), pt(a / 2.0, -hgt)]);
            for k in 0..3 {
                b.attach("", t0, k, 3, fold, 0);
            }
        }
        Solid::Cube => {
            let s0 = b.root("", &rect_pts(0.0, 0.0, a, a));
            for k in 0..4 {
                b.attach("", s0, k, 4, fold, 0);
            }
            // The sixth face below the bottom one (edge 2 of the face on edge 2).
            let below = b.panels.len() - 2;
            b.attach("", below, 2, 4, fold, 0);
        }
        Solid::Octa => {
            let hgt = a * 3f64.sqrt() / 2.0;
            // Four faces round the top corner (each one's edge 2 runs back to it), and each one's
            // other edge (1) carries a face of the bottom half.
            let t1 = b.root("", &[pt(0.0, 0.0), pt(-a / 2.0, hgt), pt(a / 2.0, hgt)]);
            let t2 = b.attach("", t1, 2, 3, fold, 0);
            let t3 = b.attach("", t2, 2, 3, fold, 0);
            let t4 = b.attach("", t3, 2, 3, fold, 0);
            for t in [t1, t2, t3, t4] {
                b.attach("", t, 1, 3, fold, 0);
            }
        }
        Solid::Icosa => {
            let hgt = a * 3f64.sqrt() / 2.0;
            let up0 = b.root("", &[pt(0.0, 0.0), pt(a, 0.0), pt(a / 2.0, -hgt)]);
            b.attach("", up0, 0, 3, fold, 0);
            let mut down = b.attach("", up0, 1, 3, fold, 0);
            b.attach("", down, 2, 3, fold, 0);
            for _ in 1..5 {
                let up = b.attach("", down, 1, 3, fold, 0);
                b.attach("", up, 1, 3, fold, 0);
                down = b.attach("", up, 2, 3, fold, 0);
                b.attach("", down, 2, 3, fold, 0);
            }
        }
        Solid::Dodeca => {
            // Two flowers joined petal to petal; the joining edges are tried until the net
            // folds shut.
            let r = a / (2.0 * (std::f64::consts::PI / 5.0).sin());
            let start = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI / 5.0;
            let p: Vec<Point> = (0..5).map(|k| {
                let t = start + std::f64::consts::TAU * k as f64 / 5.0;
                pt(r * t.cos(), r * t.sin())
            }).collect();
            let base = Nb { panels: b.panels.clone(), roots: b.roots.clone() };
            for (ea, eb) in [(2, 2), (2, 3), (3, 2), (3, 3)] {
                let mut t = Nb { panels: base.panels.clone(), roots: base.roots.clone() };
                let p0 = t.root("", &p);
                let mut petals = vec![];
                for k in 0..5 {
                    petals.push(t.attach("", p0, k, 5, fold, 0));
                }
                let b0 = t.attach("", petals[0], ea, 5, fold, 0);
                let q0 = t.attach("", b0, eb, 5, fold, 0);
                for k in 1..5 {
                    t.attach("", q0, k, 5, fold, 0);
                }
                if closes(&t.panels, &t.roots) {
                    *b = t;
                    return;
                }
            }
            // (none closed: keep the last try)
            let p0 = b.root("", &p);
            let mut petals = vec![];
            for k in 0..5 {
                petals.push(b.attach("", p0, k, 5, fold, 0));
            }
            let b0 = b.attach("", petals[0], 2, 5, fold, 0);
            let q0 = b.attach("", b0, 2, 5, fold, 0);
            for k in 1..5 {
                b.attach("", q0, k, 5, fold, 0);
            }
        }
    }
}

/// The free (unhinged) edges of polygon panels, with where they are once folded.
fn free_edges(panels: &[Panel], roots: &[Root]) -> Vec<(usize, Point, Point, V3, V3)> {
    let xf = fold_all(panels, roots, 1.0);
    let mut out = vec![];
    for (i, p) in panels.iter().enumerate() {
        let Some(pp) = &p.poly else { continue };
        for k in 0..pp.len() {
            let (a, c) = (pp[k], pp[(k + 1) % pp.len()]);
            let hinge = |h: (Point, Point)| (h.0.distance(a) < 1e-6 && h.1.distance(c) < 1e-6) || (h.0.distance(c) < 1e-6 && h.1.distance(a) < 1e-6);
            let used = (p.parent.is_some() && hinge(p.hinge)) || panels.iter().any(|q| q.parent == Some(i) && hinge(q.hinge));
            if !used {
                out.push((i, a, c, xf[i].apply(V3::from(a)), xf[i].apply(V3::from(c))));
            }
        }
    }
    out
}

/// Whether every free edge meets another one once folded (a closed solid).
fn closes(panels: &[Panel], roots: &[Root]) -> bool {
    let free = free_edges(panels, roots);
    let tol = 0.05;
    free.iter().enumerate().all(|(x, e)| free.iter().enumerate().any(|(y, f)| x != y && ((e.3.dist(f.4) < tol && e.4.dist(f.3) < tol) || (e.3.dist(f.3) < tol && e.4.dist(f.4) < tol))))
}

/// Glue tabs: of each pair of free edges that meet once folded, the first gets a tab that folds
/// against the other's face.
fn add_tabs(b: &mut Nb, max_depth: f64) {
    let free = free_edges(&b.panels, &b.roots);
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let tol = 0.05;
    let mut used = vec![false; free.len()];
    let stage = b.panels.iter().map(|p| p.stage).max().unwrap_or(0) + 1;
    for x in 0..free.len() {
        if used[x] {
            continue;
        }
        let e = free[x];
        let Some(y) = (0..free.len()).find(|&y| y != x && !used[y] && ((e.3.dist(free[y].4) < tol && e.4.dist(free[y].3) < tol) || (e.3.dist(free[y].3) < tol && e.4.dist(free[y].4) < tol))) else { continue };
        used[x] = true;
        used[y] = true;
        let (i, j) = (e.0, free[y].0);
        let ni = xf[i].r.mul(V3::new(0.0, 0.0, 1.0));
        let nj = xf[j].r.mul(V3::new(0.0, 0.0, 1.0));
        let angle = ni.dot(nj).clamp(-1.0, 1.0).acos().to_degrees();
        let len = e.1.distance(e.2);
        let d = (len * 0.32).min(max_depth).max(1.5 * MM);
        let inside = centroid(&b.panels[i].outline);
        let tab = b.child_path("", flap(e.1, e.2, inside, d, 0.75, 0.0), i, e.1, e.2, angle, stage);
        b.glue(tab);
    }
}

// ---------------------------------------------------------------------------------------------
// 3D

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    pub fn new(x: f64, y: f64, z: f64) -> V3 {
        V3 { x, y, z }
    }
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    fn scale(self, k: f64) -> V3 {
        V3::new(self.x * k, self.y * k, self.z * k)
    }
    fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    fn cross(self, o: V3) -> V3 {
        V3::new(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-12 {
            self
        } else {
            self.scale(1.0 / l)
        }
    }
    fn dist(self, o: V3) -> f64 {
        self.sub(o).len()
    }
}

impl From<Point> for V3 {
    fn from(p: Point) -> V3 {
        V3::new(p.x, p.y, 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3(pub [[f64; 3]; 3]);

impl M3 {
    pub const ID: M3 = M3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    fn mul(&self, v: V3) -> V3 {
        let m = &self.0;
        V3::new(m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z, m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z, m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z)
    }
    fn then(&self, o: &M3) -> M3 {
        // self × o
        let (a, b) = (&self.0, &o.0);
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
        }
        M3(r)
    }
    /// A turn of `t` radians round the unit axis `u` (right hand).
    fn rot(u: V3, t: f64) -> M3 {
        let (s, c) = t.sin_cos();
        let k = 1.0 - c;
        M3([
            [c + u.x * u.x * k, u.x * u.y * k - u.z * s, u.x * u.z * k + u.y * s],
            [u.y * u.x * k + u.z * s, c + u.y * u.y * k, u.y * u.z * k - u.x * s],
            [u.z * u.x * k - u.y * s, u.z * u.y * k + u.x * s, c + u.z * u.z * k],
        ])
    }
}

/// A rigid move in 3D: turn, then shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct X3 {
    pub r: M3,
    pub t: V3,
}

impl X3 {
    pub const ID: X3 = X3 { r: M3::ID, t: V3::ZERO };
    pub fn apply(&self, p: V3) -> V3 {
        self.r.mul(p).add(self.t)
    }
    fn then(&self, o: &X3) -> X3 {
        // self ∘ o
        X3 { r: self.r.then(&o.r), t: self.r.mul(o.t).add(self.t) }
    }
    /// A turn round the line through `p` along `u`.
    fn about(p: V3, u: V3, t: f64) -> X3 {
        let r = M3::rot(u.norm(), t);
        X3 { r, t: p.sub(r.mul(p)) }
    }
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where every panel is when folded by `t` (0 flat, 1 folded), stage after stage.
fn fold_all(panels: &[Panel], roots: &[Root], t: f64) -> Vec<X3> {
    let stages = panels.iter().map(|p| p.stage).max().unwrap_or(0) as f64 + 1.0;
    let mut out = vec![X3::ID; panels.len()];
    for (i, p) in panels.iter().enumerate() {
        match p.parent {
            None => {
                if let Some(r) = roots.iter().find(|r| r.panel == i) {
                    let k = smooth(t);
                    let turn = X3::about(r.pivot, r.axis, (r.angle * k).to_radians());
                    out[i] = X3 { r: M3::ID, t: r.shift.scale(k) }.then(&turn);
                }
            }
            Some(par) => {
                let prog = smooth(t * stages - p.stage as f64);
                let (a, b) = p.hinge;
                let u = (b - a).normalize();
                let c = centroid(&p.outline) - a;
                let along = c.dot(u);
                let n = (c - u * along).normalize();
                let side = (u.x * n.y - u.y * n.x).signum();
                let phi = -(p.angle.to_radians()) * side * prog;
                let h = X3::about(V3::from(a), V3::new(u.x, u.y, 0.0), phi);
                out[i] = if par < i { out[par].then(&h) } else { h };
            }
        }
    }
    out
}

impl Up {
    fn matrix(self) -> M3 {
        match self {
            Up::NegY => M3::ID,
            // −z up and the net's bottom (a tray's front) towards the viewer.
            Up::NegZ => M3::rot(V3::new(0.0, 1.0, 0.0), std::f64::consts::PI).then(&M3::rot(V3::new(1.0, 0.0, 0.0), -std::f64::consts::FRAC_PI_2)),
            Up::PosZ => M3::rot(V3::new(1.0, 0.0, 0.0), std::f64::consts::FRAC_PI_2),
        }
    }
}

/// How the folded package is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View3d {
    pub fold: f64,
    /// Degrees round the upright axis, and from above.
    pub yaw: f64,
    pub pitch: f64,
    /// The board's printed side when nothing is printed on it, and its inside.
    pub outside: Rgba,
    pub inside: Rgba,
}

/// The package folded by `view.fold`, seen from `view.yaw`/`view.pitch`, drawn into a picture of
/// `w`×`h` pixels; `tex` is the artwork on its printed side (a picture and the map from the
/// net's units to its pixels).
pub fn render_3d(net: &Net, view: &View3d, tex: Option<(&tiny_skia::Pixmap, Affine)>, w: u32, h: u32) -> Option<tiny_skia::Pixmap> {
    use crate::render::{skia_color, to_skia_path};
    let mut pm = tiny_skia::Pixmap::new(w.max(8), h.max(8))?;
    let (w, h) = (pm.width(), pm.height());
    let xfs = fold_all(&net.panels, &net.roots, view.fold);
    // Seen from above when `pitch` is positive (the top tilts towards the viewer).
    let cam = M3::rot(V3::new(1.0, 0.0, 0.0), -view.pitch.to_radians()).then(&M3::rot(V3::new(0.0, 1.0, 0.0), view.yaw.to_radians())).then(&net.up.matrix());
    // Layers tucked or glued behind a face (tucks, dust flaps, glue flaps, inner walls) sit a hair
    // further in, towards the middle of the package, so the faces over them hide them.
    let mids: Vec<V3> = net.panels.iter().enumerate().map(|(i, p)| xfs[i].apply(V3::from(centroid(&p.outline)))).collect();
    let middle = mids.iter().fold(V3::ZERO, |s, p| s.add(*p)).scale(1.0 / mids.len().max(1) as f64);
    let size = mids.iter().map(|p| p.dist(middle)).fold(1.0, f64::max);
    let lift: Vec<V3> = net
        .panels
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let layer = p.layer.max(u8::from(p.glue));
            if layer == 0 {
                return V3::ZERO;
            }
            let n = xfs[i].r.mul(V3::new(0.0, 0.0, 1.0));
            let inward = if n.dot(middle.sub(mids[i])) >= 0.0 { n } else { n.scale(-1.0) };
            inward.scale(size * 0.004 * layer as f64)
        })
        .collect();
    let place = |i: usize, p: Point| cam.mul(xfs[i].apply(V3::from(p)).add(lift[i]));
    // Every panel's outline in the camera's space.
    let outlines: Vec<Vec<Vec<Point>>> = net.panels.iter().map(|p| flat(&p.outline, 0.4)).collect();
    let mut cam_pts: Vec<Vec<Vec<V3>>> = vec![];
    let mut all: Vec<V3> = vec![];
    for (i, subs) in outlines.iter().enumerate() {
        let v: Vec<Vec<V3>> = subs.iter().map(|s| s.iter().map(|p| place(i, *p)).collect()).collect();
        all.extend(v.iter().flatten().copied());
        cam_pts.push(v);
    }
    if all.is_empty() {
        return Some(pm);
    }
    // Framed by its bounding sphere: turning it doesn't change its size on screen.
    let n = all.len() as f64;
    let c = all.iter().fold(V3::ZERO, |s, p| s.add(*p)).scale(1.0 / n);
    let radius = all.iter().map(|p| p.sub(c).len()).fold(1e-6, f64::max);
    let k = (w.min(h) as f64) * 0.46 / radius;
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let screen = |p: V3| Point::new(cx + (p.x - c.x) * k, cy + (p.y - c.y) * k);
    // Far panels first.
    let mut order: Vec<(f64, usize)> = cam_pts.iter().enumerate().map(|(i, v)| {
        let pts: Vec<&V3> = v.iter().flatten().collect();
        let z = pts.iter().map(|p| p.z).sum::<f64>() / pts.len().max(1) as f64;
        (z - if net.panels[i].glue { radius * 0.002 } else { 0.0 }, i)
    }).collect();
    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let light = V3::new(-0.42, -0.62, 0.66).norm();
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    // How near each pixel's face is (a face shows only where nothing nearer has been drawn), and
    // which face that is.
    let mut depth = vec![f64::NEG_INFINITY; w as usize * h as usize];
    let mut owner = vec![usize::MAX; w as usize * h as usize];
    // What that face itself put in the pixel (with its coverage).
    let mut front = vec![tiny_skia::PremultipliedColorU8::TRANSPARENT; w as usize * h as usize];
    let tol = radius * 1e-4;
    for (_, i) in order {
        let p = &net.panels[i];
        let pts: Vec<V3> = cam_pts[i].iter().flatten().copied().collect();
        if pts.is_empty() {
            continue;
        }
        // The pixels it covers: drawn on its own there, then put in the picture.
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let (mut z0, mut z1) = (f64::MAX, f64::MIN);
        for q in &pts {
            let s = screen(*q);
            (x0, y0, x1, y1) = (x0.min(s.x), y0.min(s.y), x1.max(s.x), y1.max(s.y));
            (z0, z1) = (z0.min(q.z), z1.max(q.z));
        }
        let (tx0, ty0) = ((x0 - 2.0).floor().max(0.0) as u32, (y0 - 2.0).floor().max(0.0) as u32);
        let (tx1, ty1) = ((x1 + 2.0).ceil().min(w as f64).max(0.0) as u32, (y1 + 2.0).ceil().min(h as f64).max(0.0) as u32);
        if tx1 <= tx0 || ty1 <= ty0 {
            continue;
        }
        let (tw, th) = (tx1 - tx0, ty1 - ty0);
        let off = Vec2::new(-(tx0 as f64), -(ty0 as f64));
        let mut path = BezPath::new();
        for sub in &cam_pts[i] {
            for (j, q) in sub.iter().enumerate() {
                if j == 0 {
                    path.move_to(screen(*q) + off);
                } else {
                    path.line_to(screen(*q) + off);
                }
            }
            path.close_path();
        }
        let Some(sp) = to_skia_path(&path) else { continue };
        let Some(mut tile) = tiny_skia::Pixmap::new(tw, th) else { continue };
        let r = cam.then(&xfs[i].r);
        let normal = r.mul(V3::new(0.0, 0.0, 1.0));
        let facing = normal.z > 0.0;
        // The map from the net's units to the tile for this panel.
        let o = screen(place(i, Point::ZERO)) + off;
        let ex = screen(place(i, Point::new(1.0, 0.0))) + off - o;
        let ey = screen(place(i, Point::new(0.0, 1.0))) + off - o;
        let panel_xf = Affine::new([ex.x, ex.y, ey.x, ey.y, o.x, o.y]);
        match (facing, tex) {
            (true, Some((pic, to_tex))) => {
                let t = crate::render::skia_xf(panel_xf * to_tex.inverse());
                paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, 1.0, t);
                tile.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
            _ => {
                let col = if facing { view.outside } else { view.inside };
                paint.set_color(skia_color(col));
                tile.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
        }
        // Shading: the faces turned from the light get darker.
        let nn = if facing { normal } else { normal.scale(-1.0) };
        let lit = 0.58 + 0.42 * nn.norm().dot(light).max(0.0);
        let shade = ((1.0 - lit) * 0.9).clamp(0.0, 0.8);
        paint.set_color(tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, shade as f32).unwrap_or(tiny_skia::Color::BLACK));
        tile.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        if !p.soft {
            paint.set_color(tiny_skia::Color::from_rgba8(0, 0, 0, 60));
            let st = tiny_skia::Stroke { width: 0.9, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            tile.stroke_path(&sp, &paint, &st, tiny_skia::Transform::identity(), None);
        }
        // Each pixel's depth on the panel's plane.
        let p0 = pts[0];
        let depth_at = |sx: f64, sy: f64| -> f64 {
            if normal.z.abs() < 1e-6 {
                return (z0 + z1) / 2.0;
            }
            let (x, y) = ((sx - cx) / k + c.x, (sy - cy) / k + c.y);
            (p0.z - (normal.x * (x - p0.x) + normal.y * (y - p0.y)) / normal.z).clamp(z0, z1)
        };
        let src = tile.pixels();
        let dst = pm.pixels_mut();
        for ty in 0..th {
            for tx in 0..tw {
                let s = src[(ty * tw + tx) as usize];
                if s.alpha() == 0 {
                    continue;
                }
                let (px, py) = (tx0 + tx, ty0 + ty);
                let at = (py * w + px) as usize;
                let z = depth_at(px as f64 + 0.5, py as f64 + 0.5);
                let d = dst[at];
                let j = owner[at];
                let f = front[at];
                let folded_on = j != usize::MAX && (net.panels[j].parent == Some(i) || p.parent == Some(j));
                let nearer = z >= depth[at] - tol;
                let px4 = |c: tiny_skia::PremultipliedColorU8| [c.red() as f32, c.green() as f32, c.blue() as f32, c.alpha() as f32];
                let (sv, dv, fv) = (px4(s), px4(d), px4(f));
                let (out, mine) = if folded_on && (s.alpha() < 255 || f.alpha() < 255) {
                    // Two faces meeting at a fold share the pixels along it: this one covers what
                    // the other leaves, hiding that share of what's behind (no seam between them).
                    let (a, b) = (fv[3] / 255.0, sv[3] / 255.0);
                    let b2 = b.min(1.0 - a).max(0.0);
                    let ks = if b > 0.0 { b2 / b } else { 0.0 };
                    let kr = if a < 1.0 { b2 / (1.0 - a) } else { 0.0 };
                    (std::array::from_fn(|c| dv[c] - (dv[c] - fv[c]).max(0.0) * kr + sv[c] * ks), std::array::from_fn(|c| fv[c] + sv[c] * ks))
                } else if nearer {
                    // In front of what's there: over it.
                    (std::array::from_fn(|c| sv[c] + dv[c] * (1.0 - sv[3] / 255.0)), sv)
                } else {
                    // Behind: under it, showing only where the nearer face leaves the pixel partly
                    // uncovered (its anti-aliased edge).
                    (std::array::from_fn(|c| dv[c] + sv[c] * (1.0 - dv[3] / 255.0)), fv)
                };
                let pm8 = |v: [f32; 4]| {
                    let al = v[3].round().clamp(0.0, 255.0) as u8;
                    let ch = |x: f32| (x.round().clamp(0.0, 255.0) as u8).min(al);
                    tiny_skia::PremultipliedColorU8::from_rgba(ch(v[0]), ch(v[1]), ch(v[2]), al)
                };
                if let Some(cl) = pm8(out) {
                    dst[at] = cl;
                }
                if folded_on || nearer {
                    depth[at] = depth[at].max(z);
                    owner[at] = i;
                    if let Some(cl) = pm8(mine) {
                        front[at] = cl;
                    }
                }
            }
        }
    }
    Some(pm)
}

// ---------------------------------------------------------------------------------------------
// Building the net

impl Package {
    pub fn build(&self, fonts: &FontDb) -> Net {
        let (l, w, h) = self.eff();
        let t = self.thickness.max(0.0);
        let mut b = Nb::default();
        let mut up = Up::NegY;
        match self.kind {
            PackKind::TuckReverse => tuck_box(&mut b, l, w, h, self.tuck, self.glue, false),
            PackKind::TuckStraight => tuck_box(&mut b, l, w, h, self.tuck, self.glue, true),
            PackKind::Mailer => {
                mailer(&mut b, l, w, h);
                up = Up::NegZ;
            }
            PackKind::LidBase => {
                lid_base(&mut b, l, w, h, self.tuck, t);
                up = Up::NegZ;
            }
            PackKind::Tray => {
                tray(&mut b, "Base", 0.0, 0.0, l, w, h);
                up = Up::NegZ;
            }
            PackKind::Pillow => pillow(&mut b, l, w, h, self.glue),
            PackKind::Envelope => envelope(&mut b, self.l.max(10.0), self.h.max(10.0)),
            PackKind::Bag => {
                bag(&mut b, l, w, h, self.tuck, self.glue);
            }
            PackKind::Matchbox => {
                matchbox(&mut b, l, w, h, self.glue, t);
                up = Up::PosZ;
            }
            PackKind::Pyramid => {
                pyramid(&mut b, self.l.max(5.0), self.h.max(5.0), self.sides as usize);
                add_tabs(&mut b, 8.0 * MM);
                up = Up::NegZ;
            }
            PackKind::Prism => {
                prism(&mut b, l.min(400.0 * MM), h, self.sides as usize, self.glue, false);
                add_tabs(&mut b, 8.0 * MM);
            }
            PackKind::Cylinder => {
                let n = 36;
                let side = self.l.max(5.0) / 2.0 * 2.0 * (std::f64::consts::PI / n as f64).sin();
                prism(&mut b, side, h, n, self.glue, true);
                add_tabs(&mut b, 5.0 * MM);
            }
            PackKind::Polyhedron => {
                polyhedron(&mut b, self.l.max(5.0), self.solid);
                add_tabs(&mut b, 7.0 * MM);
                up = Up::NegZ;
            }
            PackKind::Coffin => {
                up = coffin(&mut b, l, w, h, self.ex(0), self.ex(1), t);
            }
            PackKind::Heart => {
                let outline = heart_outline(l, w, 40, self.ex(2), self.ex(3));
                lidded_tube(&mut b, &outline, h, self.ex(0), self.ex(1), self.glue, t);
            }
            PackKind::Oval => {
                lidded_tube(&mut b, &oval_outline(l, w, 36, self.ex(2) / 100.0), h, self.ex(0), self.ex(1), self.glue, t);
            }
            PackKind::Star => {
                let n = (self.ex(0).round() as usize).clamp(3, 12);
                outline_box(&mut b, &star_outline(self.l.max(10.0), n, self.ex(2) / 100.0), h, self.glue, false);
                add_tabs(&mut b, 6.0 * MM);
                cord_holes(&mut b, self.ex(1));
            }
            PackKind::MilkCarton => milk_carton(&mut b, l, w, h, self.tuck, self.glue, self.ex(0), self.ex(1)),
            PackKind::TrapezoidLid => {
                trapezoid_lid(&mut b, l, w, self.ex(0), self.ex(1), h, self.tuck, self.ex(2), self.ex(3));
                up = Up::NegZ;
            }
            PackKind::Curved => curved_box(&mut b, l, w, h, self.ex(0), self.tuck, self.glue, self.ex(1)),
            PackKind::AutoBottom => auto_bottom(&mut b, l, w, h, self.tuck, self.glue, self.ex(0), false),
            PackKind::SnapBottom => auto_bottom(&mut b, l, w, h, self.tuck, self.glue, self.ex(0), true),
            PackKind::Slotted => slotted(&mut b, l, w, h, self.glue, self.ex(0), t),
            PackKind::RollMailer => {
                roll_mailer(&mut b, l, w, h, t, self.ex(0));
                up = Up::NegZ;
            }
            PackKind::Handle => handle_box(&mut b, l, w, h, self.glue, self.ex(0), self.ex(1)),
            PackKind::Hanging => hanging_box(&mut b, l, w, h, self.tuck, self.glue, self.ex(0), self.ex(1)),
            PackKind::Display => {
                display_box(&mut b, l, w, h, self.ex(0), self.ex(1));
                up = Up::NegZ;
            }
            PackKind::Cone => cone(&mut b, self.l.max(0.0), self.w.max(0.0), self.h.max(1.0), self.ex(0).round().clamp(0.0, 2.0) as u8, self.glue),
            PackKind::CakeSlice => {
                cake_slice(&mut b, l, h, self.ex(0), self.ex(1), self.ex(2), self.glue);
                up = Up::NegZ;
            }
            PackKind::Gem => gem(&mut b, self.l.max(5.0), self.h.max(5.0), self.sides as usize, self.ex(0), self.glue),
            PackKind::Exploding => {
                exploding(&mut b, l, h, self.sides as usize, self.ex(0), self.ex(1), self.glue, t);
                up = Up::NegZ;
            }
            PackKind::ShoppingBag => shopping_bag(&mut b, l, w, h, self.tuck, self.glue, self.ex(0), self.ex(1)),
        }
        self.finish(b, up, fonts)
    }

    fn finish(&self, mut b: Nb, up: Up, fonts: &FontDb) -> Net {
        // The net from (0,0) (its bleed's corner when the bleed shows).
        let mut bb: Option<Rect> = None;
        for p in &b.panels {
            let r = p.outline.bounding_box();
            bb = Some(bb.map(|x| x.union(r)).unwrap_or(r));
        }
        let bb = bb.unwrap_or(Rect::new(0.0, 0.0, 10.0, 10.0));
        let margin = if self.show_bleed { self.bleed.max(0.0) } else { 0.0 };
        let shift = Vec2::new(margin - bb.x0, margin - bb.y0);
        let mv = Affine::translate(shift);
        for p in &mut b.panels {
            p.outline.apply_affine(mv);
            if let Some(pp) = &mut p.poly {
                for q in pp.iter_mut() {
                    *q += shift;
                }
            }
            p.hinge = (p.hinge.0 + shift, p.hinge.1 + shift);
            if let Some(c) = &mut p.crease {
                c.apply_affine(mv);
            }
        }
        for r in &mut b.roots {
            r.pivot = V3::new(r.pivot.x + shift.x, r.pivot.y + shift.y, r.pivot.z);
        }
        let panels = b.panels;
        // Folds and cuts.
        let mut creases = vec![];
        for p in &panels {
            if p.parent.is_none() || p.soft {
                continue;
            }
            match &p.crease {
                Some(c) => creases.push(c.clone()),
                None => {
                    let mut s = BezPath::new();
                    s.move_to(p.hinge.0);
                    s.line_to(p.hinge.1);
                    creases.push(s);
                }
            }
        }
        let mut pieces: Vec<BezPath> = vec![];
        for (i, p) in panels.iter().enumerate() {
            let mut hinges: Vec<(Point, Point)> = vec![];
            if p.parent.is_some() {
                hinges.push(p.hinge);
            }
            for q in panels.iter().filter(|q| q.parent == Some(i)) {
                hinges.push(q.hinge);
            }
            for seg in p.outline.segments() {
                match seg {
                    PathSeg::Line(ln) => {
                        for (a, c) in line_minus(ln.p0, ln.p1, &hinges) {
                            let mut s = BezPath::new();
                            s.move_to(a);
                            s.line_to(c);
                            pieces.push(s);
                        }
                    }
                    other => {
                        // A curved crease isn't cut.
                        let mid = other.eval(0.5);
                        let on_crease = panels.iter().filter_map(|q| q.crease.as_ref()).any(|c| c.segments().any(|cs| cs.nearest(mid, 0.01).distance_sq < 0.01));
                        if !on_crease {
                            let mut s = BezPath::new();
                            s.move_to(other.start());
                            match other {
                                PathSeg::Quad(q) => s.quad_to(q.p1, q.p2),
                                PathSeg::Cubic(cb) => s.curve_to(cb.p1, cb.p2, cb.p3),
                                PathSeg::Line(ln) => s.line_to(ln.p1),
                            }
                            pieces.push(s);
                        }
                    }
                }
            }
        }
        let cuts = chain(dedupe(pieces));
        // The printed area: every panel in one path, all turning the same way.
        let mut area = BezPath::new();
        let mut grown = BezPath::new();
        for p in &panels {
            for sub in flat(&p.outline, 0.25) {
                let pts = if signed_area(&sub) < 0.0 { sub.iter().rev().copied().collect::<Vec<_>>() } else { sub.clone() };
                for (j, q) in pts.iter().enumerate() {
                    if j == 0 {
                        area.move_to(*q);
                    } else {
                        area.line_to(*q);
                    }
                }
                area.close_path();
                if margin > 0.0 {
                    let g = grow(&pts, margin);
                    for (j, q) in g.iter().enumerate() {
                        if j == 0 {
                            grown.move_to(*q);
                        } else {
                            grown.line_to(*q);
                        }
                    }
                    grown.close_path();
                }
            }
        }
        let bleed_line = if margin > 0.0 {
            let contours: Vec<Vec<Vec<[f64; 2]>>> = panels
                .iter()
                .flat_map(|p| flat(&p.outline, 0.25))
                .filter(|s| s.len() >= 3)
                .map(|s| grow(&s, margin))
                .filter(|g| g.iter().all(|q| q.x.is_finite() && q.y.is_finite() && q.x.abs() < 1e6 && q.y.abs() < 1e6))
                .map(|g| vec![g.iter().map(|q| [q.x, q.y]).collect()])
                .collect();
            crate::booleans::run(crate::booleans::BoolOp::Add, &contours)
        } else {
            vec![]
        };
        // How it's drawn.
        let mut prims = vec![];
        if margin > 0.0 {
            prims.push(Prim::Fill { path: grown.clone(), color: rgba(0.9, 0.1, 0.45, 0.06) });
            for bl in &bleed_line {
                prims.push(Prim::Line { path: bl.clone(), color: rgba(0.9, 0.1, 0.45, 0.55), width: self.line_w * 0.6, dash: Some((1.5, 2.0)) });
            }
        }
        if self.show_glue {
            for p in panels.iter().filter(|p| p.glue) {
                prims.push(Prim::Fill { path: p.outline.clone(), color: rgba(0.0, 0.55, 0.85, 0.10) });
            }
        }
        let lw = self.line_w.max(0.1);
        for c in &creases {
            prims.push(Prim::Line { path: c.clone(), color: self.crease, width: lw, dash: Some((4.0 * lw.max(0.5) * 2.0, 2.5 * lw.max(0.5) * 2.0)) });
        }
        for c in &cuts {
            prims.push(Prim::Line { path: c.clone(), color: self.cut, width: lw, dash: None });
        }
        // Names of the faces and the measurements.
        let faces = crate::chart::Faces::new(fonts, crate::text::DEFAULT_FAMILY);
        let measure = |text: &str, size: f64, bold: bool| -> f64 {
            match faces.get(bold) {
                Some(f) => f.shape(text).iter().map(|g| g.adv).sum::<f64>() * size,
                None => text.chars().count() as f64 * size * 0.55,
            }
        };
        let grey = Rgba::hex(0x8E8E93);
        if self.labels {
            for p in &panels {
                let name = if p.glue && p.name.is_empty() { "" } else { p.name.as_str() };
                if name.is_empty() {
                    continue;
                }
                let r = p.outline.bounding_box();
                let c = centroid(&p.outline);
                let mut size = (r.width().min(r.height()) * 0.16).clamp(4.0, 11.0);
                let wd = measure(name, size, false);
                if wd > r.width() * 0.86 {
                    size *= r.width() * 0.86 / wd;
                }
                if size < 3.5 {
                    continue;
                }
                let wd = measure(name, size, false);
                prims.push(Prim::Text(TextPrim { text: name.to_string(), at: Point::new(c.x, c.y + size * 0.35), size, color: grey, bold: false, align: 0.5, angle: 0.0, width: wd }));
            }
        }
        let mut bounds = area.bounding_box();
        if margin > 0.0 {
            bounds = bounds.union(grown.bounding_box());
        }
        if self.dims_text {
            let text = self.summary();
            let size = 7.0;
            let wd = measure(&text, size, false);
            let at = Point::new(bounds.x0, bounds.y1 + size * 1.6);
            prims.push(Prim::Text(TextPrim { text, at, size, color: grey, bold: false, align: 0.0, angle: 0.0, width: wd }));
            bounds = bounds.union(Rect::new(at.x, at.y - size, at.x + wd, at.y + size * 0.3));
        }
        Net { key: self.content_key(), panels, roots: b.roots, up, cuts, creases, area, bleed: grown, bleed_line, prims, bounds }
    }
}

/// The parts of the line a→c not covered by the collinear hinges.
fn line_minus(a: Point, c: Point, hinges: &[(Point, Point)]) -> Vec<(Point, Point)> {
    let v = c - a;
    let len2 = v.hypot2();
    if len2 < 1e-12 {
        return vec![];
    }
    let len = len2.sqrt();
    let mut cover: Vec<(f64, f64)> = vec![];
    for (h0, h1) in hinges {
        let dist = |p: Point| ((p - a).cross(v) / len).abs();
        if dist(*h0) > 0.02 || dist(*h1) > 0.02 {
            continue;
        }
        let t0 = (*h0 - a).dot(v) / len2;
        let t1 = (*h1 - a).dot(v) / len2;
        let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(1.0));
        if hi > lo {
            cover.push((lo, hi));
        }
    }
    cover.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![];
    let mut t = 0.0;
    for (lo, hi) in cover {
        if lo > t + 0.05 / len {
            out.push((a + v * t, a + v * lo));
        }
        t = t.max(hi);
    }
    if t < 1.0 - 0.05 / len {
        out.push((a + v * t, c));
    }
    out
}

fn ends(p: &BezPath) -> (Point, Point) {
    let mut start = Point::ZERO;
    let mut end = Point::ZERO;
    for el in p.elements() {
        match el {
            PathEl::MoveTo(q) => {
                start = *q;
                end = *q;
            }
            PathEl::LineTo(q) | PathEl::QuadTo(_, q) | PathEl::CurveTo(_, _, q) => end = *q,
            PathEl::ClosePath => end = start,
        }
    }
    (start, end)
}

/// Pieces drawn twice (two panels' shared edge) kept once.
fn dedupe(pieces: Vec<BezPath>) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = vec![];
    for p in pieces {
        let (a, b) = ends(&p);
        let mid = p.segments().next().map(|s| s.eval(0.5)).unwrap_or(a);
        let dup = out.iter().any(|q| {
            let (c, d) = ends(q);
            let qm = q.segments().next().map(|s| s.eval(0.5)).unwrap_or(c);
            ((a.distance(c) < 0.01 && b.distance(d) < 0.01) || (a.distance(d) < 0.01 && b.distance(c) < 0.01)) && mid.distance(qm) < 0.05
        });
        if !dup {
            out.push(p);
        }
    }
    out
}

/// Pieces joined end to end into continuous lines (cutting tables follow them in one go).
fn chain(mut pieces: Vec<BezPath>) -> Vec<BezPath> {
    let mut out = vec![];
    while let Some(first) = pieces.pop() {
        let mut cur = first;
        loop {
            let (s, e) = ends(&cur);
            if s.distance(e) < 0.01 && cur.elements().len() > 2 {
                break;
            }
            let found = pieces.iter().position(|p| {
                let (a, b) = ends(p);
                a.distance(e) < 0.01 || b.distance(e) < 0.01
            });
            let Some(k) = found else { break };
            let mut next = pieces.remove(k);
            if ends(&next).0.distance(e) >= 0.01 {
                next = next.reverse_subpaths();
            }
            for el in next.elements().iter().skip(1) {
                cur.push(*el);
            }
        }
        let (s, e) = ends(&cur);
        if s.distance(e) < 0.01 && cur.elements().len() > 2 {
            cur.close_path();
        }
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Drawing, rebuilding and exporting

/// Draws a package's net (its bleed, glue areas, creases, cuts and labels) through `a`.
pub fn draw(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, p: &Package, a: Affine, clip: Option<&tiny_skia::Mask>) {
    let net = p.net(ctx.fonts);
    draw_prims(ctx, target, &net.prims, a, clip);
}

/// Draws chart-like pieces (fills, lines, single-line texts) through `a`.
pub fn draw_prims(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, prims: &[Prim], a: Affine, clip: Option<&tiny_skia::Mask>) {
    use crate::render::{skia_color, skia_xf, to_skia_path};
    let xf = skia_xf(a);
    let faces = crate::chart::Faces::new(ctx.fonts, crate::text::DEFAULT_FAMILY);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    // Hairlines stay visible however far it's zoomed out.
    let scale = a.determinant().abs().sqrt().max(1e-9);
    for p in prims {
        match p {
            Prim::Fill { path, color } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
                }
            }
            Prim::Line { path, color, width, dash } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    let w = (*width).max(0.75 / scale);
                    let mut st = tiny_skia::Stroke { width: w as f32, line_cap: tiny_skia::LineCap::Butt, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
                    if let Some((on, off)) = dash {
                        st.dash = tiny_skia::StrokeDash::new(vec![*on as f32, *off as f32], 0.0);
                    }
                    target.stroke_path(&sp, &paint, &st, xf, clip);
                }
            }
            Prim::Text(t) => {
                let Some(face) = faces.get(t.bold) else { continue };
                paint.set_color(skia_color(t.color));
                let at = a * Affine::translate(t.at.to_vec2()) * Affine::rotate(t.angle) * Affine::translate((-t.align * t.width, 0.0));
                let mut x = 0.0;
                for g in face.shape(&t.text).iter() {
                    if let Some(gp) = face.glyph_path(g.gid) {
                        let ga = at * Affine::translate((x + g.dx * t.size, -g.dy * t.size)) * Affine::scale(t.size);
                        target.fill_path(&gp, &paint, tiny_skia::FillRule::Winding, skia_xf(ga), clip);
                    }
                    x += g.adv * t.size;
                }
            }
        }
    }
}

/// Builds again every package of a document that changed (each frame, before it's drawn).
pub fn rebuild_doc(doc: &mut crate::model::Document, fonts: &FontDb) -> bool {
    let mut changed = false;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let crate::model::Kind::Shape(s) = &mut n.kind {
                        if let crate::model::Geom::Pack(p) = &mut s.geom {
                            changed |= p.rebuild(fonts);
                        }
                    }
                });
            }
        }
    }
    changed
}

fn d_attr(p: &BezPath, a: Affine) -> String {
    let mut q = p.clone();
    q.apply_affine(a);
    q.to_svg()
}

/// The dieline as SVG elements (cut, crease and bleed groups) through `xf`.
pub fn svg(net: &Net, p: &Package, xf: Affine) -> String {
    let hex = |c: Rgba| {
        let [r, g, b, _] = c.to_u8();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let mut out = String::new();
    if !net.bleed_line.is_empty() {
        out.push_str("<g id=\"Sangrado\" fill=\"none\" stroke=\"#e6007e\" stroke-opacity=\"0.5\" stroke-width=\"0.4\" stroke-dasharray=\"1.5 2\">");
        for b in &net.bleed_line {
            out.push_str(&format!("<path d=\"{}\"/>", d_attr(b, xf)));
        }
        out.push_str("</g>");
    }
    out.push_str(&format!("<g id=\"Hendido\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{} {}\">", hex(p.crease), p.line_w, p.line_w.max(0.5) * 8.0, p.line_w.max(0.5) * 5.0));
    for c in &net.creases {
        out.push_str(&format!("<path d=\"{}\"/>", d_attr(c, xf)));
    }
    out.push_str("</g>");
    out.push_str(&format!("<g id=\"Corte\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\">", hex(p.cut), p.line_w));
    for c in &net.cuts {
        out.push_str(&format!("<path d=\"{}\"/>", d_attr(c, xf)));
    }
    out.push_str("</g>");
    out
}

/// The dieline alone as an SVG file (millimetres).
pub fn svg_file(net: &Net, p: &Package) -> String {
    let b = net.bounds;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.3}mm\" height=\"{:.3}mm\" viewBox=\"{:.3} {:.3} {:.3} {:.3}\">\n<title>{}</title>\n{}\n</svg>\n",
        b.width() / MM,
        b.height() / MM,
        b.x0,
        b.y0,
        b.width(),
        b.height(),
        p.kind.name(),
        svg(net, p, Affine::IDENTITY)
    )
}

/// The dieline as a DXF drawing (R12, millimetres): layers CORTE, HENDIDO and SANGRADO.
pub fn dxf(net: &Net) -> String {
    let b = net.bounds;
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
    for (name, color) in [("CORTE", 1), ("HENDIDO", 5), ("SANGRADO", 6)] {
        out.push_str(&format!("0\nLAYER\n2\n{name}\n70\n0\n62\n{color}\n6\nCONTINUOUS\n"));
    }
    out.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let lines = |paths: &[BezPath], layer: &str, out: &mut String| {
        for p in paths {
            for sub in flat(p, 0.1) {
                for w in sub.windows(2) {
                    let (x1, y1) = ((w[0].x - b.x0) / MM, (b.y1 - w[0].y) / MM);
                    let (x2, y2) = ((w[1].x - b.x0) / MM, (b.y1 - w[1].y) / MM);
                    out.push_str(&format!("0\nLINE\n8\n{layer}\n10\n{x1:.4}\n20\n{y1:.4}\n30\n0.0\n11\n{x2:.4}\n21\n{y2:.4}\n31\n0.0\n"));
                }
            }
        }
    };
    lines(&net.cuts, "CORTE", &mut out);
    lines(&net.creases, "HENDIDO", &mut out);
    lines(&net.bleed_line, "SANGRADO", &mut out);
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

/// The dieline as a vector PDF: the cut and the creases in spot inks «Corte» and «Hendido» (each
/// prints on its own plate), the page as large as the net.
pub fn pdf(net: &Net, p: &Package) -> Vec<u8> {
    let b = net.bounds;
    let (w, h) = (b.width(), b.height());
    let tr = |q: Point| (q.x - b.x0, h - (q.y - b.y0));
    let path_ops = |paths: &[BezPath], s: &mut String| {
        for pth in paths {
            let mut cur = Point::ZERO;
            for el in pth.elements() {
                match el {
                    PathEl::MoveTo(q) => {
                        let (x, y) = tr(*q);
                        s.push_str(&format!("{x:.3} {y:.3} m\n"));
                        cur = *q;
                    }
                    PathEl::LineTo(q) => {
                        let (x, y) = tr(*q);
                        s.push_str(&format!("{x:.3} {y:.3} l\n"));
                        cur = *q;
                    }
                    PathEl::QuadTo(c, q) => {
                        let c1 = cur + (*c - cur) * (2.0 / 3.0);
                        let c2 = *q + (*c - *q) * (2.0 / 3.0);
                        let ((x1, y1), (x2, y2), (x, y)) = (tr(c1), tr(c2), tr(*q));
                        s.push_str(&format!("{x1:.3} {y1:.3} {x2:.3} {y2:.3} {x:.3} {y:.3} c\n"));
                        cur = *q;
                    }
                    PathEl::CurveTo(c1, c2, q) => {
                        let ((x1, y1), (x2, y2), (x, y)) = (tr(*c1), tr(*c2), tr(*q));
                        s.push_str(&format!("{x1:.3} {y1:.3} {x2:.3} {y2:.3} {x:.3} {y:.3} c\n"));
                        cur = *q;
                    }
                    PathEl::ClosePath => s.push_str("h\n"),
                }
            }
            s.push_str("S\n");
        }
    };
    let lw = p.line_w.max(0.25);
    let mut content = format!("q\n{lw:.3} w 1 J 1 j\n/CS1 CS 1 SCN\n[{:.2} {:.2}] 0 d\n", lw.max(0.5) * 8.0, lw.max(0.5) * 5.0);
    path_ops(&net.creases, &mut content);
    content.push_str("[] 0 d\n/CS0 CS 1 SCN\n");
    path_ops(&net.cuts, &mut content);
    content.push_str("Q\n");
    let cmyk = |c: Rgba| {
        let (r, g, bl) = (c.r as f64, c.g as f64, c.b as f64);
        let k = 1.0 - r.max(g).max(bl);
        let d = (1.0 - k).max(1e-9);
        ((1.0 - r - k) / d, (1.0 - g - k) / d, (1.0 - bl - k) / d, k)
    };
    let sep = |name: &str, c: Rgba| {
        let (cc, m, y, k) = cmyk(c);
        format!("[/Separation /{name} /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [{cc:.3} {m:.3} {y:.3} {k:.3}] /N 1 >>]")
    };
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Resources << /ColorSpace << /CS0 5 0 R /CS1 6 0 R >> >> /Contents 4 0 R >>"),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        sep("Corte", p.cut),
        sep("Hendido", p.crease),
        format!("<< /Title ({}) /Producer (PressCraft) >>", p.kind.name().chars().filter(|c| c.is_ascii()).collect::<String>()),
    ];
    let mut out: Vec<u8> = b"%PDF-1.6\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Whether a polyhedron's (or prism's, pyramid's) net folds shut, every free edge meeting
/// another (the checks).
pub fn folds_shut(net: &Net) -> bool {
    let body: Vec<Panel> = net.panels.iter().filter(|p| !p.glue).cloned().collect();
    // Tabs' parents keep their indices only when tabs come last (they do: added at the end).
    let n = body.len();
    if net.panels[..n].iter().any(|p| p.glue) {
        return false;
    }
    closes(&net.panels[..n], &net.roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dieline drawn plainly (glue tints, creases dashed, cuts), `px` wide.
    fn net_picture(net: &Net, px: u32) -> Option<tiny_skia::Pixmap> {
        use crate::render::to_skia_path;
        let b = net.bounds;
        let k = px as f64 / b.width().max(1.0);
        let (w, h) = (px.max(8), ((b.height() * k).ceil() as u32).max(8));
        let mut pm = tiny_skia::Pixmap::new(w, h)?;
        pm.fill(tiny_skia::Color::WHITE);
        let xf = crate::render::skia_xf(Affine::scale(k) * Affine::translate((-b.x0, -b.y0)));
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        for p in net.panels.iter().filter(|p| p.glue) {
            if let Some(sp) = to_skia_path(&p.outline) {
                paint.set_color_rgba8(0, 140, 220, 40);
                pm.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, None);
            }
        }
        let mut st = tiny_skia::Stroke { width: (1.2 / k) as f32, ..Default::default() };
        st.dash = tiny_skia::StrokeDash::new(vec![(4.0 / k) as f32, (3.0 / k) as f32], 0.0);
        paint.set_color_rgba8(0, 159, 227, 255);
        for c in &net.creases {
            if let Some(sp) = to_skia_path(c) {
                pm.stroke_path(&sp, &paint, &st, xf, None);
            }
        }
        st.dash = None;
        paint.set_color_rgba8(230, 0, 126, 255);
        for c in &net.cuts {
            if let Some(sp) = to_skia_path(c) {
                pm.stroke_path(&sp, &paint, &st, xf, None);
            }
        }
        Some(pm)
    }

    /// Every kind builds a dieline (faces, a cut, folds), folds up in 3D and exports.
    /// PRESSCRAFT_PACK_PREVIEW=<folder> also writes each kind's net and folded views there.
    #[test]
    fn every_kind_folds_and_renders() {
        let fonts = FontDb::quick();
        let dir = std::env::var_os("PRESSCRAFT_PACK_PREVIEW").map(std::path::PathBuf::from);
        if let Some(d) = &dir {
            let _ = std::fs::create_dir_all(d);
        }
        for kind in PackKind::ALL {
            assert!(crate::icons::exists(kind.icon()), "{}: no icon {}", kind.name(), kind.icon());
        }
        if let Some(d) = &dir {
            for (name, svg) in crate::icons::PACK_ICONS {
                if let Some(pm) = crate::icons::rasterize(&svg.replace("currentColor", "#202020"), 96) {
                    let _ = pm.save_png(d.join(format!("icon-{name}.png")));
                }
            }
        }
        for (n, kind) in PackKind::ALL.iter().enumerate() {
            let p = Package::new(*kind);
            let net = p.build(&fonts);
            assert!(!net.panels.is_empty() && !net.cuts.is_empty() && !net.creases.is_empty(), "{}: no dieline", kind.name());
            assert!(net.bounds.width() > 0.0 && net.bounds.height() > 0.0, "{}: no box", kind.name());
            let view = View3d { fold: 1.0, yaw: -34.0, pitch: 22.0, outside: Rgba::hex(0xF2D16B), inside: Rgba::hex(0x8A7A5A) };
            let pm = render_3d(&net, &view, None, 160, 120).expect("3D");
            assert!(pm.pixels().iter().filter(|c| c.alpha() > 0).count() > 1500, "{}: nothing drawn in 3D", kind.name());
            assert!(svg_file(&net, &p).contains("id=\"Corte\"") && dxf(&net).contains("CORTE") && pdf(&net, &p).starts_with(b"%PDF-"), "{}: exports", kind.name());
            let Some(d) = &dir else { continue };
            let stem = format!("{n:02}-{:?}", kind);
            if let Some(pm) = net_picture(&net, 1400) {
                let _ = pm.save_png(d.join(format!("{stem}-net.png")));
            }
            for (tag, fold, yaw, pitch) in [("a", 1.0, -34.0, 22.0), ("b", 1.0, 146.0, 30.0), ("c", 0.55, -34.0, 22.0), ("d", 1.0, -34.0, -40.0)] {
                let v = View3d { fold, yaw, pitch, ..view };
                if let Some(pm) = render_3d(&net, &v, None, 700, 560) {
                    let _ = pm.save_png(d.join(format!("{stem}-3d{tag}.png")));
                }
            }
        }
    }
}
