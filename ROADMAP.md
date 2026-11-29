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
  del mismo color, agrupar por color y contornos de cómic.
- Degradados encontrados en la imagen: las zonas donde el color pasa poco a poco de un tono a otro
  son un solo trazado con su degradado lineal o radial de varios colores (no franjas); hasta 256
  colores planos aparte.
- Cada borde entre dos zonas se ajusta una sola vez y lo comparten las dos: nunca quedan huecos.
- Vista previa al momento: antes y después con divisoria, solo el trazado, o las curvas sobre la
  imagen; trazados, nodos y colores contados; lista de colores para cambiar o fusionar.
- «Vectorizar» deja las curvas agrupadas sobre la imagen (que se oculta), listas en Draw.

## Graph — diagramas (hecho)

Referencias: OmniGraffle, Lucidchart, MindNode y XMind. Motor propio (src/graph.rs) y modo en la
barra (⌃5), con las herramientas Selección, Diagrama, Enlace, Texto, Mano y Zoom.

- Seis tipos que se ordenan solos: mapa mental (ramas equilibradas a los dos lados), organigrama
  y árbol (árbol ordenado por niveles, cada jefe centrado sobre su equipo), diagrama de flujo
  (por capas, con decisiones en rombo, bucles que vuelven por un lado, flechas y etiquetas),
  radial (anillos, cada rama una cuña) y red (por fuerzas, los nodos movidos a mano se quedan).
- Interactivos: Tab añade un hijo, ↩ un hermano, ⌫ borra, las flechas recorren el diagrama,
  ⌥ con flecha cambia el orden, escribir reemplaza el texto; arrastrar un nodo sobre otro lo
  cuelga de él y entre sus hermanos lo reordena; plegar y desplegar ramas; enlaces entre nodos.
- Cada nodo crece con su texto y el diagrama se reorganiza al momento.
- Estilo: temas de color, formas por tipo de nodo, líneas curvas, en ángulo o rectas, flechas,
  tipo de letra, tamaño y separaciones; la forma y el color de cada nodo.
- Desde texto: un esquema con sangrías (y «A -> B: etiqueta») se convierte en diagrama, y el
  diagrama en esquema.
- Compatibles con los demás modos: cada diagrama es un objeto del documento en Draw, Form y Pixel
  (se mueve, escala, imprime y exporta, también a SVG con texto real); «Convertir en objetos» lo
  deja como formas, líneas y marcos de texto editables.

## Chart — gráficos de datos

Referencias: Numbers, Excel, LibreOffice y Datawrapper.

- Una hoja de datos dentro del documento (pegar desde hojas de cálculo o abrir CSV).
- Barras, columnas, líneas, áreas, sectores y anillos, dispersión, apilados y combinados.
- Estilo de Datawrapper: títulos, notas y fuentes; paletas accesibles; etiquetas directas.
- Los gráficos siguen siendo objetos de Draw y Form: se colocan en páginas, se exportan en
  vector y se actualizan al cambiar los datos.
- Base disponible: tablas (Form), texto, formas, degradados y los diagramas de Graph.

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
