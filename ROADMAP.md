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
- Bordes a la décima de píxel: los píxeles suaves de cada borde de la imagen dicen dónde pasa de
  verdad, y la curva se coloca ahí (en un círculo de prueba, error medio 0,21 px frente a 0,32 px
  por las esquinas de los píxeles). Tipo «Copia fiel»: muchos colores, cada detalle, poco
  suavizado. La vista previa da la fidelidad del trazado frente a la imagen (en %).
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
- Conectores con aspecto propio (las opciones de Visio, OmniGraffle y LibreOffice): cada línea
  recta, en codo o curva, con punta al inicio y al final (flecha, flecha abierta, círculo,
  cuadrado, rombo o barra, las mismas de Draw), continua, de guiones o de puntos, con su color y
  grosor; invertir su sentido.
- Compatibles con los demás modos: cada diagrama es un objeto del documento en Draw, Form y Pixel
  (se mueve, escala, imprime y exporta, también a SVG con texto real); con la Selección, doble
  clic en un nodo escribe en él. «Convertir en objetos» deja cada nodo como un grupo con su
  forma y su texto (se editan los dos), las líneas como conectores con puntas de verdad y las
  etiquetas con su fondo.

## Chart — gráficos de datos (hecho)

Referencias: Numbers, Keynote, Excel, LibreOffice Calc y OnlyOffice. Motor propio (src/chart.rs)
y modo en la barra (⌃6), con las herramientas Selección, Gráfico, Texto, Tabla, Mano y Zoom.

- Dieciséis tipos: columnas, barras, líneas, áreas, circular, anillo, dispersión, burbujas,
  radial, mixto (columnas, líneas y áreas con segundo eje), cascada, embudo, histograma (con
  línea de Pareto), cajas y bigotes, cotizaciones (velas) y rectángulos (treemap).
- Agrupadas, apiladas o al 100 %; espacio entre barras y grupos, esquinas redondeadas, un color
  por categoría; líneas rectas, suaves o en escalones, grosor y marcadores; valores que faltan
  como hueco, cero o unidos.
- Ejes: mínimo, máximo e intervalo automáticos o fijos, divisiones menores, escala logarítmica,
  orden inverso, cuadrículas, marcas, títulos y etiquetas giradas (o automáticas).
- Números: número, moneda, porcentaje o científico, decimales, miles, coma o punto decimal,
  unidades (miles, millones) y texto antes y después.
- Etiquetas de datos (valor, porcentaje, categoría, serie) dentro, fuera, al centro o en la
  base; en los circulares, líneas guía y etiquetas separadas para que no se pisen.
- Sectores: ángulo inicial, sentido, separarlos, sacar uno, tamaño del hueco y total en el
  centro. Cascada con totales y líneas de unión; histograma con intervalos automáticos o a mano.
- Cada serie: nombre, color, forma y eje en los mixtos, línea de tendencia (lineal, logarítmica,
  exponencial, potencial, polinómica, media móvil, con ecuación y R²) y barras de error.
- Título, subtítulo, leyenda arriba, abajo o a un lado, diez paletas, tipo de letra y tamaño.
- «Datos del gráfico»: una tabla flotante como la de Keynote; pegar una tabla de Numbers, Excel
  o LibreOffice (tabuladores, punto y coma o comas), copiar, filas ⇄ columnas.
- Compatibles con los demás modos: cada gráfico es un objeto (su relleno y trazo son su fondo y
  borde) que se mueve, escala, imprime y exporta (SVG con texto real); «Convertir en objetos» lo
  deja como formas, líneas y marcos de texto editables en Draw, Form y Pixel.

## Pack — embalajes y cajas (próximo)

Referencias: templatemaker.nl y Pacdora (notas en research/observe/2026-11-29).

- Plantillas paramétricas: cajas con tapa, plegables, rígidas, bandejas, con cierre lateral,
  expositores, sobres, bolsas de papel, almohadas, briks, cajas de envío, cilindros y conos a
  inglete, pirámides, poliedros, esferas en gajos, estrellas y cajas a medida.
- Medidas interiores o exteriores, grosor del material, solapas, pestañas y zonas de pegado.
- Líneas de corte, hendido, perforado y sangrado en tintas planas de troquel; exportar PDF, DXF y
  SVG para plotters de corte.
- El diseño de cada cara en Draw o Form, y la caja plegada en 3D (con animación de plegado).

## Stitch — bordados (próximo)

Referencias: Stitch Console, Ink/Stitch, Hatch, Wilcom y Embrilliance (notas en
research/observe/2026-11-29).

- Puntadas sobre curvas: corrido, satén (columnas) y relleno (tatami), con densidad, ángulo,
  compensación de tirón y refuerzo (underlay).
- Autodigitalizar una imagen con Trace: colores elegidos, fondo sin bordar, formas a relleno,
  satén o corrido.
- Orden de bordado, cambios de hilo y menos saltos; bastidores de las máquinas habituales.
- Vista realista del hilo y simulación puntada a puntada; recuento de puntadas.
- Texto en arco, monogramas y letras para bordar; repetición en fila, cuadrícula o anillo.
- Exportar DST, PES, PEC, JEF, VP3, EXP, XXX, U01 y TBF.

## Pendiente (repaso del 29 de noviembre de 2026)

- Pack y Stitch: los dos modos siguientes (arriba, lo observado).
- Texto dentro de cualquier forma cerrada de Draw y Form (como las formas de Pages y Keynote):
  hoy se consigue agrupando forma y texto, como hace «Convertir en objetos».
- Graph, lo que aún tiene Visio: contenedores y calles (diagramas de flujo funcionales), saltos
  de línea donde dos conectores se cruzan, conectores pegados a puntos de cualquier forma de Draw
  y un tipo «Libre» para colocar los nodos a mano. Estudiar Visio en directo cuando su ventana
  esté a la vista (hoy corre en Parallels en otro escritorio y no se pudo capturar).
- Chart: abrir un CSV como datos, enlazar un gráfico a una tabla del documento, gráficos 3D,
  mapas y proyección solar.
- Plataformas: firmar los instaladores (abajo).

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
