# PressCraft

Ilustración, maquetación y fotografía en una sola aplicación, con la forma de trabajar de
Pixelmator Pro: la barra de herramientas en una columna a la izquierda (cada botón agrupa sus
herramientas en una lista con su nombre, lo que hace y su atajo), las capas a su lado y, a la
derecha, las opciones de la herramienta en uso, que cambian al momento. Arriba, una barra fina
con controles agrupados en cápsulas, como Affinity agrupa sus modos: el cajón de las capas con
su lista de todo lo que se puede mostrar u ocultar, los modos, el zoom con deslizador (hasta el
500 %) y sus atajos, Insertar, Imagen, imprimir, exportar y las vistas Vector y Píxeles. Las
pestañas aparecen cuando hay más de un documento abierto, y la página se mantiene centrada al
crear documentos, ocultar paneles o pasar a pantalla completa. La información emergente se puede
apagar en Visualización o en Ajustes. Forma parte de la familia FontCraft.

## Modos

Los modos comparten el mismo documento y aparecen siempre en este orden:

| Modo | Para qué |
| --- | --- |
| **Draw** | Ilustración, logotipos e iconos: pluma, lápiz, líneas de pincel y caligráficas, 33 formas (flechas, bocadillos, estallidos, emoji, diagrama de flujo…), conectores, operaciones booleanas y edición de nodos. |
| **Form** | Publicaciones: páginas y páginas maestras, marcos de texto enlazados con columnas, tablas, estilos de párrafo y de carácter, ajuste de texto. |
| **Pixel** | Fotografía y pintura: capas de píxeles, pinceles, selecciones, clonar y pincel corrector, 16 ajustes y 25 filtros. |
| Trace · Graph · Chart | En preparación: vectorizado de imágenes, gráficos de datos y diagramas (ver [ROADMAP.md](ROADMAP.md)). |

En todos los modos: rellenos uniformes, degradados lineales, elípticos, cónicos, cuadrados y con
forma, mallas, patrones y texturas; contornos con posición, puntas de flecha, caligrafía y
grosor variable; transparencia uniforme o degradada, sombra, extrusión, envoltura y perspectiva.

## Archivos

PressCraft guarda en **PDF**: cualquier visor muestra sus páginas y el mismo archivo lleva dentro
el documento editable. Exporta a PDF, PNG, JPEG y SVG, empaqueta proyectos e imprime con un
cuadro de impresión completo (marcas de corte y registro, barras de calibración, mosaico,
imposición en folleto y separaciones CMYK).

## Compilar

Requiere Rust 1.85 o posterior.

```sh
cargo run --release            # macOS, Windows o Linux
cargo run -- --selftest        # comprueba los motores sin abrir ventana
cargo run -- --screenshot a.png  # abre, dibuja, guarda una captura y sale
```

| Plataforma | Destino |
| --- | --- |
| macOS Apple Silicon / Intel | `aarch64-apple-darwin`, `x86_64-apple-darwin` |
| Windows x64 / ARM | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` |
| Linux x64 / ARM64 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` |
| Android x64 / ARM64 | `cargo apk build -p presscraft-mobile --release` (un APK con los dos; la firma, en `CARGO_APK_RELEASE_KEYSTORE` y `CARGO_APK_RELEASE_KEYSTORE_PASSWORD`) |
| iPhone y iPad | `cargo build --release --target aarch64-apple-ios`, empaquetado como app con Xcode |

Linux necesita `libxkbcommon` y las bibliotecas de Wayland o X11 de la distribución. En Android
e iOS la app abre y guarda en su carpeta de documentos; los selectores de archivos del sistema
llegarán con los paquetes móviles.

El flujo de `.github/workflows/build.yml` compila todas las plataformas en cada envío (y a mano,
con *Run workflow* en la pestaña Actions). Cómo publicar el proyecto con GitHub Desktop, paso a
paso: [SUBIR-A-GITHUB.md](SUBIR-A-GITHUB.md).

## Estructura

- `src/lib.rs` — la app entera como biblioteca; `src/main.rs`, el programa de escritorio;
  `mobile/`, el paquete de Android.
- `src/model.rs`, `src/model_ext.rs` — el documento.
- `src/render.rs`, `paints.rs`, `strokes.rs`, `vfx.rs`, `tables.rs` — el dibujo (tiny-skia).
- `src/tools.rs`, `interact.rs`, `interact2.rs` — herramientas y lienzo.
- `src/topbar.rs`, `sidebar.rs`, `palettes.rs` — la ventana al estilo de Pixelmator Pro.
- `src/print.rs` — impresión; `src/export.rs`, `fileio.rs` — archivos.

## Licencias

Los iconos de la interfaz son de [Lucide](https://lucide.dev) (licencia ISC, en
`assets/icons/LICENSE-lucide.txt`) más iconos propios dibujados con el mismo trazo; los iconos de
las formas se dibujan a partir de su propia geometría. La licencia de PressCraft la elige su
autor antes de publicar el repositorio.
