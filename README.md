# PressCraft

Ilustración, maquetación y fotografía en una sola aplicación, con la forma de trabajar de
Pixelmator Pro: la barra de herramientas en una columna a la izquierda (cada botón agrupa sus
herramientas en una lista con su nombre, lo que hace y su atajo), a su lado las opciones de la
herramienta en uso, que cambian al momento y se reparten en tarjetas (Ajustes, Relleno,
Contorno), y las capas a la derecha. Las tarjetas de opciones y de capas miden lo mismo y flotan
sobre el lienzo con el mismo margen alrededor, y la página se encaja en el espacio que queda libre
entre ellas. Arriba, una barra fina con controles agrupados en cápsulas,
como Affinity agrupa sus modos: el cajón que muestra u oculta los dos paneles (⇧⇥) con su lista de
todo lo que se puede mostrar u ocultar, los modos, el zoom con deslizador (hasta el 500 %) y sus
atajos, Insertar, Imagen, imprimir, exportar y las vistas Vector y Píxeles. **Ocultar la
interfaz** (⇥, en Visualización, justo antes de Pantalla completa) deja solo el documento
centrado; Esc lo devuelve todo. Las pestañas aparecen cuando hay más de un documento abierto, y la
página se mantiene centrada al crear documentos, ocultar paneles o pasar a pantalla completa. La
información emergente se puede apagar en Visualización o en Ajustes. Forma parte de la familia
FontCraft.

## Modos

Los modos comparten el mismo documento y aparecen siempre en este orden:

| Modo | Para qué |
| --- | --- |
| **Draw** | Ilustración, logotipos e iconos: pluma, lápiz, líneas de pincel y caligráficas, la herramienta **Formas y figuras** (75 formas en 8 colecciones: básicas, polígonos y estrellas, arcos y círculos, flechas, bocadillos, símbolos, volumen y diagramas de flujo, cada una con su icono y sus ajustes), conectores, operaciones booleanas y edición de nodos. |
| **Form** | Publicaciones: páginas y páginas maestras, marcos de texto enlazados con columnas, tablas, estilos de párrafo y de carácter, ajuste de texto. |
| **Pixel** | Fotografía y pintura: capas de píxeles, pinceles, selecciones, clonar y pincel corrector, 16 ajustes y 25 filtros. |
| Trace · Graph · Chart | En preparación: vectorizado de imágenes, gráficos de datos y diagramas (ver [ROADMAP.md](ROADMAP.md)). |

En todos los modos: rellenos uniformes, degradados lineales, elípticos, cónicos, cuadrados y con
forma, mallas, patrones y texturas; contornos con posición, puntas de flecha, caligrafía y
grosor variable; transparencia uniforme o degradada, sombra, extrusión, envoltura y perspectiva.

## Archivos

PressCraft guarda en **PDF**: cualquier visor muestra sus páginas y el mismo archivo lleva dentro
el documento editable. Exporta a PDF, PNG, JPEG y SVG y empaqueta proyectos. El cuadro de
impresión reúne la preimpresión en pestañas (General, Color, Tramas, Imposición, Marcas y
Problemas) con la vista previa de cada hoja: separaciones CMYK por plancha (elegir planchas,
omitir las vacías, verlas en su color), tramas de semitonos con lineatura, forma del punto y
ángulo de cada tinta, imposición en folleto (con firmas y deslizamiento), cuadrícula (por filas,
por columnas o cortar y apilar, con calles) y paso y repetición, mosaico, sangrado, marcas de
corte y plegado, registro, barras de color, densitómetro, información de la plancha, negativo y
emulsión abajo. **Vista previa de impresión** abre las hojas en grande en la propia ventana, como
la de TraceDraw: todas las opciones a la izquierda a la vez, la hoja con zoom y desplazamiento, la
tira de hojas abajo, el margen que la impresora no imprime marcado (con aviso si hay tinta en
él), el desplazamiento de la impresión, y los botones para imprimir todo, solo esa hoja o
guardar un PDF.

## Compilar

Requiere Rust 1.85 o posterior.

```sh
cargo run --release              # macOS, Windows o Linux
cargo run -- --selftest          # comprueba los motores sin abrir ventana
cargo run -- --screenshot a.png  # abre, dibuja, guarda una captura y sale
cargo run -- --version           # dice la versión
# Cada herramienta de los tres modos, probada en el lienzo con el ratón simulado (necesita la
# pantalla encendida); dice cuál no hace su trabajo:
PRESSCRAFT_TEST=alltools cargo run --release -- --studio draw
```

## Instaladores

Hay **un instalador por sistema, universal**: lleva dentro PressCraft compilado para los dos
procesadores de ese sistema y, al instalarse, usa el del equipo. No hay que elegir versión.

| Sistema | Instalador | Lleva | Cómo elige |
| --- | --- | --- | --- |
| macOS 10.15 o posterior | `PressCraft-<versión>-macOS.dmg` | Apple Silicon e Intel en una sola app | macOS abre la mitad de su procesador |
| Windows 10 y 11 (64 bits) | `PressCraft-<versión>-Windows-Setup.exe` | x64 y ARM64 | el instalador mira el procesador e instala solo ese |
| Linux (Debian, Ubuntu y derivados) | `presscraft_<versión>_all.deb` | amd64 y arm64 | al instalarse deja solo el del procesador del equipo |
| Android | `PressCraft-<versión>-Android.apk` | ARM64 y x64 | Android instala la parte de su procesador |
| iPhone y iPad (iOS y iPadOS 15 o posterior) | `PressCraft-<versión>-iOS.ipa` | ARM64 | el mismo paquete sirve para los dos (ver abajo cómo instalarlo) |

GitHub los crea en cada envío (ver [SUBIR-A-GITHUB.md](SUBIR-A-GITHUB.md)) y prueba cada uno
instalándolo. Para crearlos en un ordenador, con el código descargado, en la carpeta del proyecto:

| Sistema | Qué hace falta | Orden | Resultado en `target/dist` |
| --- | --- | --- | --- |
| macOS | Rust y las herramientas de Xcode (`xcode-select --install`) | `packaging/macos/build-dmg.sh` | el `.dmg` |
| Windows | Rust, Visual Studio Build Tools con «Desarrollo para el escritorio con C++» y el componente «Herramientas de compilación de MSVC para ARM64», e Inno Setup 6.3 o posterior (el script lo instala si falta) | `powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1` | el `.exe` de instalación |
| Linux | Rust, `sudo apt install gcc-aarch64-linux-gnu` (o `gcc-x86-64-linux-gnu` en un equipo ARM) | `packaging/linux/build-deb.sh` | el `.deb` |
| Android | `cargo install cargo-apk --version 0.10.0`, el SDK y el NDK de Android y una clave de firma en `CARGO_APK_RELEASE_KEYSTORE` y `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` | `cargo apk build -p presscraft-mobile --release` | `target/release/apk/PressCraft.apk` |
| iPhone y iPad | Rust y Xcode (con el SDK de iPhone y iPad), en un Mac | `packaging/ipados/build-ipa.sh` | el `.ipa` |

Cada script compila las dos versiones primero; con `--no-build` (`-NoBuild` en Windows) usa las ya
compiladas. Para comprobar un instalador: `packaging/macos/check-dmg.sh`,
`sudo packaging/linux/check-deb.sh` o `packaging\windows\check-installer.ps1` (lo instala, mira
que el programa sea el del procesador del equipo, que arranque, y lo desinstala), y
`packaging/ipados/check-ipa.sh` (abre el .ipa y revisa el programa, la versión, los iconos y la
firma).

**Al abrirlo por primera vez.** Los instaladores aún no van firmados con un certificado de Apple
o de Microsoft, así que el sistema avisa una vez:

- **macOS:** arrastra PressCraft a Aplicaciones y ábrelo. Si macOS dice que no puede comprobar
  el desarrollador, abre **Ajustes del Sistema ▸ Privacidad y seguridad** y pulsa **Abrir
  igualmente** junto al aviso de PressCraft. Con un certificado «Developer ID Application» en el
  llavero, `APPLE_SIGNING_IDENTITY="Developer ID Application: …" packaging/macos/build-dmg.sh` lo
  firma con él.
- **Windows:** si aparece «Windows protegió su PC», pulsa **Más información ▸ Ejecutar de todas
  formas**. El instalador deja elegir entre instalar para todos los usuarios o solo para ti.
- **Linux:** `sudo apt install ./presscraft_<versión>_all.deb` (también funciona con doble clic
  en las tiendas de aplicaciones que abren paquetes .deb). PressCraft aparece en el menú de
  aplicaciones y como la orden `presscraft`. Necesita glibc 2.35 o posterior (Ubuntu 22.04,
  Debian 12 o más recientes).

**iPhone y iPad.** El `.ipa` lleva una firma local (ad hoc), como el de FontCraft: lo instalan
AltStore, Sideloadly o TrollStore, y Xcode o Apple Configurator con una cuenta de Apple (la
gratuita sirve para tus propios dispositivos; la App Store pide la cuenta de desarrollador). Los
documentos que guarda aparecen en la app Archivos, en **En mi iPhone/iPad ▸ PressCraft**. Su icono
es `packaging/ipados/AppIcon-1024.png`, dibujado por PressCraft (`--write-icons` escribe
`presscraft-ios-1024.png`): si cambia `assets/presscraft-icon.svg`, hay que copiarlo otra vez
(`cargo test` avisa).

En Android e iOS la app abre y guarda en su carpeta de documentos; los selectores de archivos del
sistema llegarán con los paquetes móviles. Cómo publicar el proyecto con GitHub Desktop, paso a
paso: [SUBIR-A-GITHUB.md](SUBIR-A-GITHUB.md).

## Estructura

- `src/lib.rs` — la app entera como biblioteca; `src/main.rs`, el programa de escritorio;
  `mobile/`, el paquete de Android.
- `src/model.rs`, `src/model_ext.rs` — el documento.
- `src/render.rs`, `paints.rs`, `strokes.rs`, `vfx.rs`, `tables.rs` — el dibujo (tiny-skia).
- `src/tools.rs`, `interact.rs`, `interact2.rs` — herramientas y lienzo.
- `src/topbar.rs`, `sidebar.rs`, `palettes.rs` — la ventana al estilo de Pixelmator Pro.
- `src/forms.rs`, `shapes2.rs` — Formas y figuras: el selector por colecciones y la geometría.
- `src/print.rs`, `print_ui.rs` — impresión y preimpresión; `src/export.rs`, `fileio.rs` — archivos.
- `packaging/` — los instaladores de macOS, Windows y Linux y sus comprobaciones.

## Licencias

Los iconos de la interfaz son de [Lucide](https://lucide.dev) (licencia ISC, en
`assets/icons/LICENSE-lucide.txt`) más iconos propios dibujados con el mismo trazo; los iconos de
las formas se dibujan a partir de su propia geometría. La licencia de PressCraft la elige su
autor antes de publicar el repositorio.
