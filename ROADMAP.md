# Hoja de ruta

Los modos nuevos llegarán después de Pixel, con la misma ventana que el resto: la barra de
herramientas y las opciones de la herramienta a la izquierda, y las capas a la derecha. Ya
aparecen en **Modos** (los tres puntos de la barra superior) como «En preparación».

## Trace — vectorizado de imágenes

Referencias: VectorAI 2 y Vectorize 2.

- Colocar una foto, un dibujo o un logotipo y convertirlo en curvas editables de Draw.
- Modos de trazado: blanco y negro, escala de grises, colores limitados (paleta automática o
  elegida) y línea (contornos centrales para dibujos a tinta).
- Ajustes en vivo con vista previa dividida: detalle, suavizado de esquinas, número de colores,
  ruido que se ignora, unir áreas del mismo color.
- Resultado agrupado por color, listo para editar nodos, cambiar rellenos o exportar a SVG.
- Base disponible: capas de píxeles, selecciones por color (varita), operaciones booleanas,
  simplificación de curvas y ajuste de Bézier a mano alzada.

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
