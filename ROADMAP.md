# Hoja de ruta

Los modos nuevos llegan después de Pixel, con la misma ventana que el resto: la barra de
herramientas y las opciones de la herramienta a la izquierda, y las capas a la derecha. Los que
faltan aparecen en **Modos** (los tres puntos de la barra superior) como «En preparación».

## Trace — vectorizado de imágenes (hecho)

Referencias: VectorAI 2, Vectorize 2, TraceDraw y PowerTRACE. Motor propio (src/trace.rs) y
modo en la barra (⌃4), con las herramientas Selección, Vectorizar imagen, Mano y Zoom.

- Cualquier imagen del documento (la elegida, o la más grande de la página); en Trace, abrir o
  colocar una imagen la deja lista para vectorizar.
- Tipos de imagen: Logotipo, Ilustración, Dibujo a tinta, Líneas (centro del trazo), Foto
  detallada, Foto en póster y Personalizado.
- Contorno (zonas de color) o línea central (dibujos a tinta y bocetos, con su grosor medido).
- Color (k-means en L*a*b*), grises, blanco y negro (umbral automático de Otsu o a mano), o las
  muestras del documento como paleta.
- Detalles, suavizado de curva, esquinas e ignorar manchas; filtro bilateral y de mediana que
  quitan el ruido sin ablandar los bordes.
- Quitar el fondo alrededor o todo ese color, automático o tomado en la imagen.
- Superponer trazados (sin rendijas: cada zona pasa un píxel bajo las de encima), fusionar zonas
  del mismo color, agrupar por color, aproximar degradados y contornos de cómic.
- Cada borde entre dos zonas se ajusta una sola vez y lo comparten las dos: nunca quedan huecos.
- Vista previa al momento: antes y después con divisoria, solo el trazado, o las curvas sobre la
  imagen; trazados, nodos y colores contados; lista de colores para cambiar o fusionar.
- «Vectorizar» deja las curvas agrupadas sobre la imagen (que se oculta), listas en Draw.

## Graph — gráficos de datos

Referencias: Numbers, Excel, LibreOffice y Datawrapper.

- Una hoja de datos dentro del documento (pegar desde hojas de cálculo o abrir CSV).
- Barras, columnas, líneas, áreas, sectores y anillos, dispersión, apilados y combinados.
- Estilo de Datawrapper: títulos, notas y fuentes; paletas accesibles; etiquetas directas.
- Los gráficos siguen siendo objetos de Draw y Form: se colocan en páginas, se exportan en
  vector y se actualizan al cambiar los datos.
- Base disponible: tablas (Form), texto, formas y degradados.

## Chart — diagramas

Referencias: OmniGraffle y Lucidchart.

- Mapas mentales, diagramas de flujo y organigramas que se ordenan solos (árbol, radial,
  jerárquico) y se reordenan al añadir nodos.
- Plantillas de figuras por tema (flujo, BPMN, redes, UML) y estilos de diagrama.
- Conectores rectos, en ángulo y curvos que siguen a las figuras (ya disponibles en Draw y Form),
  con flechas, etiquetas y puntos de anclaje.
- Base disponible: 14 figuras de diagrama de flujo, conectores pegados a los objetos y tablas.

## Plataformas

- macOS (Apple Silicon e Intel), Windows (x64 y ARM64) y Linux (amd64 y arm64): compilan en
  cada envío y salen como un instalador universal por sistema (.dmg, instalador .exe y .deb) que
  instala la versión del procesador del equipo. Cada instalador se prueba instalándolo.
- Pendiente en escritorio: firmar los instaladores (Developer ID y notarización de Apple, firma de
  código de Windows) para que se abran sin avisos la primera vez.
- Android (x64 y ARM64) e iPhone/iPad: compilan y se abren. Probado en el emulador de Android
  (Android 17) y en el simulador de iPad. Ocupan la pantalla completa y la interfaz se escala para
  caber en pantallas pequeñas.
- Pendiente en móviles:
  - botones y tiradores más grandes para los dedos;
  - selectores de archivos y portapapeles del sistema;
  - un paquete de iPhone/iPad listo para la App Store (proyecto de Xcode).
