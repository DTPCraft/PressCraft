# Hoja de ruta

## Regla de la persona (5 de diciembre de 2026)

Meta: que PressCraft sea la aplicación de maquetación (DTP), ilustración y composición de
imágenes más completa y potente. Desde ahora **no se agregan ni se cambian herramientas ni
opciones hasta que la persona las pida expresamente**. Los «Pendiente» de esta hoja quedan como
notas y solo se hacen cuando se pidan; un mensaje sin un pedido concreto no basta para empezar
uno. Lo que ya existe se mantiene como está.

Los modos llegan después de Pixel, con la misma ventana que el resto: la barra de herramientas y
las opciones de la herramienta a la izquierda, y las capas a la derecha. Su orden (el de la barra
y el de los atajos ⌃1…⌃9), como lo pidió la persona el 30 de noviembre de 2026: Draw, Form, Pixel,
Trace, Board, Chart, Graph, Pack y Stitch.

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
barra (⌃7), con las herramientas Selección, Diagrama, Enlace, Texto, Mano y Zoom. Su marco se
ajusta a sus ideas (sin margen), queda elegido con Selección al crearlo y se elige con un clic
dentro de él.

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
y modo en la barra (⌃6), con las herramientas Selección, Gráfico, Texto, Mano y Zoom. Su marco se
ajusta a lo que muestra (título, ejes, leyenda) salvo que tenga fondo o borde, queda elegido con
Selección al crearlo y se elige con un clic dentro de él.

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

## Board — tablas (hecho)

Referencias: InDesign, Pages, Numbers, Affinity Publisher y CorelDRAW. Sustituye a la antigua
herramienta Tabla (su código se quitó). Antes se llamaba «Tabla». Modo en la barra (⌃5) con Selección, Celdas, Texto, Mano y
Zoom; sus documentos nuevos son de Form (src/tablemode.rs, src/formulas.rs).

- «Crear tabla…» (paleta o Insertar ▸ Tabla…): General (nombre, columnas, filas), Opciones (filas
  de cabecera y cuántas, repetirlas, no dividir la tabla en varios Lienzos; si se divide, sigue en
  las páginas siguientes) y Estilos (ocho predefinidos).
- Paleta: eliminar tabla; insertar filas arriba o abajo y columnas a la izquierda o a la derecha
  (tantas como celdas elegidas); eliminar filas y columnas; combinar y dividir celdas; Tamaño con
  altura, altura óptima y filas iguales, y ancho, ancho óptimo y columnas iguales; opciones y
  estilo (colores de cabecera, filas alternas, fondo, líneas, margen interno).
- Celdas: un clic elige una, arrastrar o ⇧clic elige varias; doble clic escribe en ella sobre el
  Lienzo (Retorno baja, Tab avanza). Cada celda guarda texto, una fórmula, una imagen o un
  gráfico (lo copiado, o un gráfico de datos).
- Fórmulas como en Numbers y Excel en español: =A1+B2, rangos, SUMA, PROMEDIO, MIN, MAX, CONTAR,
  CONTARA, PRODUCTO, REDONDEAR, ABS, RAIZ, POTENCIA, ENTERO, RESIDUO, PI, SI, Y, O, CONCATENAR;
  errores #REF!, #DIV/0!, #NOMBRE?, #VALOR!, #CICLO!; las referencias siguen a sus celdas al
  insertar o borrar filas y columnas.

## Hecho el 29 de noviembre de 2026 (además de Board)

- Transformar: punto de referencia gráfico (esquinas, lados y centro) y transformar la selección
  entera o cada objeto desde su propio punto.
- Duplicación avanzada: cada copia suma la misma transformación (mover, girar, escalar, inclinar,
  reflejar), en el Lienzo (⌘J repite lo último hecho a la copia) o desde Transformar.
- «Matriz de repetición» (antes Repetición avanzada): su punto de referencia se ajusta a guías,
  objetos y nodos; escala por copia en radial, cuadrícula y simetría.
- Grosor del trazado en el Lienzo con un tirador, para todos los trazados (borde rugoso,
  motivos, caligrafía, grosor variable, pinceles); los «+» del grosor variable, apartados de la
  línea.
- Trazados de hasta tres líneas (color, grosor, guiones y separación de cada una), dentro, en el
  centro o fuera.
- Esquinas de rectángulo: ninguna, redondeada, festoneada, biselada, inserción y elegante.
- Texto artístico y de párrafo con todos los rellenos y trazados en sus letras.
- Cajas de texto enlazadas: se ve la línea de una a la siguiente al elegirlas.
- Color y Muestras en una paleta (secciones Color y Muestras); «+» junto al Hex añade el color a
  Muestras; las muestras que usa la selección llevan una marca; la misma paleta (al lado del
  objeto) para los pasos de un degradado, que se añaden con un «+» junto a su línea.
- Máscara de recorte ▸ Crear y Liberar en el menú contextual.
- Graph y Chart: sus objetos y los demás se eligen y modifican en su propio modo; sin halo azul
  alrededor de las formas, solo sus tiradores.
- Casillas de números con flechas ▲▼ al pasar el puntero (⇧ ×10, ⌥ ÷10, se mantienen pulsadas).
- Nada se sale de su paleta ni de su ventana: la comprobación PRESSCRAFT_TEST=overflow recorre
  todos los modos, herramientas, paletas y ventanas y lista lo que no cabe.

## Pack — embalajes y cajas (hecho)

Referencias: templatemaker.nl y Pacdora (notas en research/observe/2026-11-29). Motor propio
(src/pack.rs) y modo en la barra (⌃8), con Selección, Envase, Texto, Marcos de imagen, Formas y
figuras, Mano y Zoom; sus documentos nuevos son de Form.

- Trece plantillas paramétricas: cajas de solapas invertidas y rectas, caja de envío, caja con
  tapa (base y tapa), bandeja, almohada, sobre, bolsa de papel con fuelles, caja de cerillas
  (cajón y funda), pirámide y caja poligonal de n lados, cilindro y los cinco sólidos platónicos.
- Medidas interiores o exteriores, material (cartulina blanca o kraft, microcanal, cartón gris) y
  su grosor, solapas, pegado; el troquel se rehace al cambiar cualquier medida.
- Corte (continuo, unido en líneas seguidas), hendido (discontinuo), zonas de pegado, sangrado,
  nombres de las caras y medidas; Corte y Hendido son tintas planas del documento.
- Pestañas de pegado automáticas en sólidos, pirámides y prismas: se buscan las aristas que se
  juntan al plegar.
- Vista 3D: la caja plegada con el diseño de la página en sus caras, que se gira con el puntero y
  se pliega y despliega paso a paso.
- Exportar el troquel solo: PDF vectorial con las tintas planas Corte y Hendido, DXF (capas CORTE,
  HENDIDO y SANGRADO) y SVG; «Convertir en objetos».

## Stitch — bordados (hecho)

Referencias: Stitch Console, Ink/Stitch, Hatch, Wilcom y Embrilliance (notas en
research/observe/2026-11-29). Motor propio (src/stitch.rs) y modo en la barra (⌃9), con
Selección, Puntadas, Texto, Formas y figuras, Dibujo, Mano y Zoom; sus documentos son de Draw y la
página es el bastidor.

- Cualquier objeto del Lienzo se borda (un clic con Puntadas o «Convertir en bordado»): formas,
  logotipos agrupados, dibujos y textos con cualquier fuente instalada o activa (también las de
  FontCraft); una imagen se autodigitaliza con Trace (colores, fondo sin bordar, detalle).
- Puntadas: relleno tatami (ángulo, densidad, largo, desfase entre filas), satén (ancho del
  trazo o propio, grosor variable incluido) y corrido (sencillo o triple), con refuerzo,
  compensación de tirón, remates y el contorno de los rellenos; puntadas manuales importadas.
- Diseño: puntadas, colores, saltos y cortes, tamaño, hilo y tiempo; bastidores habituales;
  cambios de hilo y cortes donde hacen falta.
- Vista de hilo real (sombra, volumen y brillo) y simulación puntada a puntada con la aguja.
- Archivos para bordadoras: DST (Tajima), PES y PEC (Brother), JEF (Janome) y EXP (Melco), que
  también se importan.

## Pendiente (repaso del 30 de noviembre de 2026)

- Pack: brik (tejado a dos aguas), expositores y cajas con fondo automático; perforados.
- Stitch: VP3, XXX, U01 y TBF; monogramas y letras digitalizadas a mano; ordenar el diseño por
  colores para reducir cambios de hilo; recorridos por el borde en vez de saltos dentro de un
  relleno.
- Texto dentro de cualquier forma cerrada de Draw y Form (como las formas de Pages y Keynote):
  hoy se consigue agrupando forma y texto, como hace «Convertir en objetos».
- Graph, lo que aún tiene Visio: contenedores y calles (diagramas de flujo funcionales), saltos
  de línea donde dos conectores se cruzan, conectores pegados a puntos de cualquier forma de Draw
  y un tipo «Libre» para colocar los nodos a mano. Estudiar Visio en directo cuando su ventana
  esté a la vista (hoy corre en Parallels en otro escritorio y no se pudo capturar).
- Chart: abrir un CSV como datos, enlazar un gráfico a una tabla del documento, gráficos 3D,
  mapas y proyección solar.
- Plataformas: firmar los instaladores (abajo).

## Compatibilidad, color y efectos (hecho el 1 de diciembre de 2026)

- PDF nativo vectorial (src/pdfwrite.rs): trazados, degradados, textos como contornos, imágenes,
  capas como capas PDF (OCG), opacidad y modos de fusión (también los del relleno y del trazo);
  lleva dentro el documento editable. Illustrator, Affinity o Inkscape editan sus objetos.
- Abrir PDF ajenos e Illustrator (.ai) como objetos editables (src/pdfread.rs, src/foreign.rs):
  capas, trazados, degradados, guiones, opacidad, fusión, máscaras de recorte, imágenes y texto
  artístico editable. VectorCraft y TraceDraw (dibujos JSON). SVG con fusión y desenfoque.
- Pendiente: CorelDRAW (.cdr) es un formato cerrado; se avisa de guardarlo como PDF, SVG o AI.
- Modos de fusión para objeto, grupo, capa, relleno y trazo.
- Rueda de colores (armonías de Scribus) con vista para daltonismo; a Muestras o como esquemas
  para Graph y Chart. Estilo muestra la paleta Color con Muestras; Muestras marca relleno y trazo.
- Trazos: ondas, zigzag, sierra, diamantes, barras, festones y espaciado; 13 tipos de esquina y
  esquinas elegidas una a una.
- Extrusión desde el borde del trazo, delante o detrás, base en %, con tiradores; 15 deformaciones
  (arco, abombar, bandera, ojo de pez, torcer...) con tiradores en el Lienzo.
- Graph: nodos donde se quiera (su rama y sus líneas los siguen), alineados a otros nodos, puntos
  de conexión, «Reporte o asesoría» con línea discontinua, puntas, guiones y rellenos de Draw.
- Chart: símbolos como relleno; guiones y puntas de Draw en las líneas.
- ⇧ al escalar: trazos, efectos, esquinas y contenido de grupos y máscaras en proporción.
- Plumilla caligráfica editable en el Lienzo; contenido de marcos elegible con un segundo clic.
- Pendiente: probar a mano la importación con más PDF reales (fuentes Type 3, mallas).

## Graph, Chart y Stitch (hecho el 1 de diciembre de 2026, segunda parte)

- Graph por categorías (Ideas y jerarquías, Procesos y proyectos, Niveles y conjuntos, Sistemas
  y datos) con diez tipos nuevos: bloques, DFD (procesos por su verbo, entidades, almacenes «D1»),
  Ishikawa (espina, categorías y causas), cuadro sinóptico con llaves, pirámide, embudo, Venn
  (un elemento unido a otro conjunto va en el cruce), entidad-relación (bandas, PK/FK, patas de
  gallo), UML (compartimentos, herencia con triángulo hueco) y Gantt (días, fases, avance, hitos,
  dependencias, fecha de inicio con meses y fines de semana; arrastrar una tarea cambia su día).
- Puntas nuevas en todos los modos: triángulo y rombo huecos, y las cinco cardinalidades ER.
- Graph con la Selección: un clic elige nodo o conector, el espacio vacío el diagrama entero; la
  herramienta Diagrama ya no crea nodos al deseleccionar. Sin halo: contorno de la forma con
  tiradores de Draw (tamaño, giro), «+» en los cuatro lados para nodos nuevos, texto como en Form
  (familia, tamaño, negrita, cursiva, color, alineación), trazo propio, el nodo inicial se mueve
  solo y las puntas tienen tamaño propio.
- Chart con la Selección: título, subtítulo, leyenda, etiquetas y títulos de ejes y etiquetas de
  datos se eligen y cambian uno a uno (texto, tamaño, color, negrita, mostrar) y los títulos y la
  leyenda se arrastran; una barra elige su serie y la leyenda su serie o categoría.
- Rueda de colores: armonía digital (RGB) o artística (RYB), compuesta y sombras; aplica los
  colores tal como se ven con cualquier «Vista».
- Stitch: vista previa en caché por zoom (redibujo rápido), dibujo simple al simular o arrastrar,
  y el paso del hilo (saltos) de donde termina a donde vuelve a empezar.
- Pendiente en Stitch: observar StitchConsole (no estaba instalado en este Mac al revisarlo).
- Pendiente en Graph: calles y contenedores, saltos de línea en cruces, Gantt con recursos y ruta
  crítica, Venn con más de cuatro conjuntos proporcionales.

## Paletas ordenadas y coherentes (hecho el 2 de diciembre de 2026)

- Secciones y paletas con el chevrón a la derecha de su nombre: un clic las pliega y así se
  quedan. Las listas desplegables llevan el chevrón a la derecha y siguen abiertas hasta elegir o
  hacer clic fuera.
- Las opciones muestran solo las de la herramienta elegida. Formas y figuras: la lista de gráficos
  y los ajustes de cada figura, en la paleta y en el Lienzo, también al volver a elegirla
  (rectángulo y elipse por dos o tres puntos, esquinas; triángulo escaleno, isósceles o
  equilátero con ángulos y redondeo; polígono y estrella con lados o puntas, radios y redondeo;
  engranaje con dientes, círculos de cabeza, paso, holgura y raíz, y cara del diente).
- Fuera el Pincel vectorial (el ancho variable sigue en Trazado).
- Selección: Posición y tamaño (posición, tamaño, giro, inclinación y reflejos), Duplicación
  avanzada (Reflejar), Matriz de repetición (Ninguna, Radial, Cuadrícula, Simetría, Lineal),
  Agrupar y Desagrupar, Trazados (Combinar, Descombinar, Cerrar trazado, Invertir dirección),
  Geometría (Añadir, Sustraer, Intersección, Excluir, Dividir), Máscara de recorte (Crear,
  Liberar), Alinear y distribuir respecto al Lienzo o a los objetos, como grupo o uno a uno, y
  además Extruir y Efectos.
- Relleno (antes Degradado): rellenos apilables con su opacidad y fusión (15 modos) y la paleta
  Color con sus sistemas (RGB, CMYK, HSB, LAB, Gris) y las Armonías dentro. Trazado: todos los
  ajustes del trazo, trazos apilables con opacidad y fusión, Grosor variable y Pinceles en una
  sola lista. El primer relleno y el primer trazado siempre están en la lista.
- Todas las deformaciones en una lista (Arco … Embudo, Perspectiva), con controles en la paleta y
  en el Lienzo. Extruir rediseñado (tipos, color del fondo, luz y biselado).
- Cualquier forma o texto sirve de marco de imagen (menú contextual). Muestras: tinte (%) de las
  tintas planas. Pack: Ataúd, Corazón, Caja de leche, Caja trapezoidal con tapa, Caja ovoide,
  Caja curva y Estrella decorativa.
- Archivo › Combinar datos (CSV o TSV en los campos «Nombre» del texto; un documento con la página
  repetida por registro). Edición: Duplicación avanzada y Matriz de repetición (también en el
  menú contextual); los menús atenúan lo que no se puede usar; Desbloquear objeto y Mostrar
  objetos ocultos.
- Board: relleno y contorno por celda; tablas dentro del texto que viajan con él de marco en
  marco enlazado.
- Documentos nuevos en CMYK en todos los modos; líneas múltiples hacia dentro (sin ancho variable
  ni plumilla); Lienzo (antes Página) con «Recortar a la selección»; Recortar y Cuchilla cortan
  objetos e imágenes en Draw y Form; patrones de línea con esquinas iguales y Altura.
- SVG de otros programas (Inkscape, Illustrator…): sus textos llegan como texto editable (cada
  línea, con sus tramos en su fuente, peso, cursiva, color, subrayado, espaciado y anclaje), sus
  trazados de recorte como máscaras de recorte y sus capas como capas.
- Pendiente: observar templatemaker.nl (las cajas nuevas se hicieron sin consultarlo); las tablas
  dentro del texto pasan enteras al marco siguiente (no se parten por filas).

## Pendientes resueltos (2 de diciembre de 2026, segunda parte)

- Pack, tras observar templatemaker.nl: Ataúd de bandeja y tapa (holgura %) con paredes dobles
  plegadas hacia dentro y sin pegamento; Corazón (elipse inclinada, cortada y reflejada: forma e
  inclinación) y Huevo de base y tapa, cada una un tubo con dientes de pegado entre una tapa
  exterior y otra interior; Trapecio con largo y ancho distintos arriba y abajo, guardapolvos y
  hueco para el pulgar; Caja curva de solapas con los laterales en arco (curva en mm); Estrella
  de 3 a 12 puntas, su hondo y un agujero para colgarla; Leche con el alto del tejado, aleta
  biselada y esquinas redondeadas. Sus ajustes propios en «Medidas». El sangrado ya no dibuja
  curvas sueltas (la simplificación de la unión se hace contorno a contorno y se descarta si se
  sale).
- Stitch, tras observar StitchConsole (web envuelta en una app; solo sus páginas públicas, sin
  cuenta): relleno de motivos y corrido de motivos (12 motivos propios), relleno con dibujo
  («program split»: ladrillos, ondas, escamas, celosía, hexágonos, greca, cadenas, espigas) y
  sello tallado, aplicación (línea de colocación, parada, sujeción, parada, satén), orden
  optimizado (menos cambios de hilo y saltos sin cambiar el dibujo), las copias de la Matriz de
  repetición se bordan (y la Matriz dice cuántas puntadas suman), girar un objeto gira sus
  puntadas, texto en arco por ángulo y monogramas de dos o tres iniciales con siete marcos.
- Tablas dentro del texto: siguen fila a fila en el marco enlazado siguiente, con el encabezado
  otra vez si se repite; cada parte se elige y edita como en Board y lo editado vuelve a la tabla.
- Pendiente en Stitch: más formatos de máquina (VP3, XXX, U01, TBF, PMV), que StitchConsole
  exporta; aquí siguen DST, PES, PEC, JEF y EXP.

## Pedidos del 5 de diciembre de 2026 (hechos el 6 de diciembre)

- Herramientas: fuera Transparencia (y las anidadas con ella), Línea caligráfica y los marcos de
  imagen rectangular y elíptico; sus opciones siguen en las propiedades del objeto elegido
  (efectos con tiradores en el Lienzo; «Caligrafía (Plumilla)» en la sección de trazo). Cuentagotas
  directo en la barra; «Borde rugoso» en el desplegable «Dibujo» tras «Línea»; las líneas de un
  trazo múltiple se reordenan.
- Relleno y Trazado dejan el objeto en modo de edición con sus tiradores; sus opciones no llevan la
  paleta Color: cualquier campo de color se elige con un clic y se edita en la paleta Color (sin
  ventanas emergentes de mezcla). En Pixel siguen pintando como antes.
- Malla: al elegir «Malla» el objeto muestra sus nodos (2 × 2 de partida); un clic en un nodo lo
  da a la paleta Color (mezcla o muestra), se arrastran para curvar el paso de los colores, doble
  clic añade una fila y una columna, Supr quita las del nodo (los bordes se quedan), como TraceDraw.
- Extrusión: caras opacas, en el orden de un sólido visto de frente y sin rendijas (pantalla y PDF);
  la cara delantera de las de «Adelante» es el propio objeto; nueva opción «Fondo sin relleno».
- Cuchilla recta o libre (opciones); Borrador (grosor, punta redonda o cuadrada, dureza e
  intensidad en imágenes; clic borra un punto, doble clic el objeto; entra en los grupos);
  Silueta (efecto vivo hacia fuera, dentro o al centro, pasos, desplazamiento, esquinas y colores
  del último paso); Cotas (paralela, horizontal, vertical, angular y segmento; puntos que se
  ajustan a los objetos y los siguen; unidades, escala, decimales, prefijo y sufijo, texto, puntas,
  grosor, separación y prolongación). Al mover objetos se ven las distancias a sus vecinos.
- Modo Code: QR, Data Matrix, PDF417, Aztec, MaxiCode, EAN-13/8, UPC-A/E, ISBN, ITF-14, GS1-128,
  Code 128/39/93, Codabar, ITF, 2 de 5, Code 11, MSI, POSTNET, PLANET y Pharmacode como objetos
  vectoriales vivos y editables, con vista previa antes de insertarlos, contenido de QR (web,
  correo, teléfono, SMS, Wi-Fi, vCard, ubicación), módulos y esquinas con estilo, fondo y margen;
  comprobados leyéndolos con el lector de códigos de macOS.
- Modo Math: fórmulas en sintaxis LaTeX compuestas como TeX (fracciones, raíces, índices,
  sumatorios, integrales, matrices, casos, acentos...), plantillas y símbolos, vista previa al
  escribir; son objetos vivos que cualquier modo usa.
- Modo AI: un asistente junto al documento (como Claude en Office): ve la página y la cambia con
  herramientas (formas, textos, códigos, fórmulas, cambiar, mover, borrar), cada cambio deshacible.
  Claude (Opus, Sonnet o Haiku 5.5) es el principal; también cualquier modelo compatible con
  OpenAI, incluso local. La clave va al llavero del sistema y nunca se muestra.
- Combinar datos como TraceDraw: crear y editar la tabla, importar y guardar CSV, campos de texto,
  numeración (inicio, paso, dígitos, letras, prefijo y sufijo), número aleatorio (rango, sin
  repetir, sortear), imagen (en un marco, con encaje y carpeta) y código QR.
- Lienzo: recortar a los objetos o a la selección. Texto usado como marco de imagen: ⌘-clic elige
  la imagen. Motivos a lo largo del trazado: las copias se curvan con el trazado y se unen en las
  esquinas. Ningún elemento de las paletas y diálogos se sale (comprobado también a 1180 × 720).
- Android: el ratón informa de sus botones (winit 0.30 con un parche en vendor/winit), así el clic
  derecho abre el menú contextual en lugar de ser un toque.
- FontCraft: además de ver al momento las fuentes que activa, pegar sus glifos con su fuente y que
  FontCraft lea los documentos, PressCraft pide al sistema (CoreText) las fuentes que le faltan a
  un documento, como las apps compatibles con RightFont, y FontCraft las ofrece en su ventana de
  fuentes que faltan.
- Al abrir la app solo están encendidos Draw, Form y Pixel; los demás modos los enciende la persona.

## Pedidos del 6 de diciembre de 2026 (hechos el 7 de diciembre)

- Barra de herramientas en este orden: Selección, Texto, Formas y figuras (con la pluma al lado),
  Relleno, Trazado, Recortar, Cotas (con Medir), Cuentagotas, Mano (con Zoom) y Lienzo.
- Rellenos y trazados con nombre («Relleno 1», «Trazado 1» los propios; doble clic los renombra),
  que se mueven en la lista también el propio; cada trazado tiene Desenfoque (entre Opacidad y
  Fusión). En Varias líneas, los guiones de cada línea se editan por separado.
- «Caligrafía (Plumilla)» va en Pinceles, debajo de «Uniforme»; fuera Costura y Punteado.
- Doble clic en un texto que lleva una imagen edita el texto; ⌘-clic, la imagen.
- Ajuste avanzado de la impresión (Tintas y tramas) y la ventana sin documentos (Recientes con
  barra de desplazamiento) sin elementos que se salgan.
- Motivos a lo largo del trazado: copias rígidas, sin deformarse en esquinas, vértices ni curvas.
- Con objetos elegidos y la herramienta Lienzo, los objetos siguen con sus tiradores.
- Malla con manejadores en sus nodos (bordes curvos); con un nodo de malla o de degradado elegido,
  ⌥ muestra un cuentagotas y un clic toma el color de debajo.
- Medir (anidada con Cotas): distancia y ángulo al momento, cruces con los objetos y «Convertir en
  cota». Cotas: los puntos se anclan al centro o al contorno de los objetos.
- «Página» pasa a «Lienzo» en toda la interfaz; barra de Lienzos entre los modos y el zoom (crear,
  borrar, ir a uno escribiéndolo o eligiéndolo, primero, anterior, siguiente y último).
- Descripciones convertidas en información emergente: las de herramientas, opciones, modos y
  paletas ya no se ven como texto; aparecen al dejar quieto el puntero, se quedan mientras no se
  mueve y se van al moverlo o al elegir. Breves (cuatro líneas como mucho) y sin nombrar programas.
- El modo Font quedó aplazado ese día; la persona lo volvió a pedir el 8 de diciembre y ya está
  hecho (ver abajo).

## Pedidos del 7 y 8 de diciembre de 2026 (hechos el 9 de diciembre)

- Impresión, Ajuste avanzado: Tintas y tramas en una fila por tinta (casilla, tinta, lineatura,
  ángulo y trama), para CMYK y las tintas planas, sin salirse.
- Pack: 12 cajas nuevas observadas en templatemaker.nl y Pacdora (fondo automático, fondo 1-2-3,
  americana, autoarmable, con asa, colgador, expositor, cono, porción de tarta, gema, explosiva y
  bolsa de compras); notas en research/observe/2026-12-08.
- Esquinas de rectángulo: 10 adornos nuevos (cimacio, trébol, hoja, ojiva, arco, lóbulo, corona,
  cola de milano, escalera y concha) con su forma editable con un tirador redondo en el Lienzo y
  con «Forma» en las opciones.
- Motivos a lo largo del trazado: cuerda, encestado, greca, perlas, laurel, cremallera, alambre de
  espino, pespunte y ola, con sus colores editables («Color del trazado» conserva sus sombras).
- Lienzo maestro: «Maestro», «Ninguno», A-Maestro…, «Toda la configuración», «Tomar como Lienzo
  Maestro»; Guías: «Guías a todos los Lienzos». Iconos de página con + y − para nuevo y borrar.
- Los campos numéricos aceptan unidades escritas (5pc, 6pt, 5mm, 5cm, 1p6, 2′ 3″, 1m…); unidades
  nuevas Ciceros, Pies y pulgadas, Metros, Yardas y Pies; el documento tiene unidades General,
  Trazo y Texto (documento nuevo y Configuración del documento).
- Ajuste como Inkscape (modo Sencillo y Avanzado): cajas (bordes, esquinas, puntos medios,
  centros), trazados, intersecciones, nodos de esquina y suaves, puntos medios de líneas, centros
  de formas, centros de giro, líneas base, Lienzo, márgenes, guías, cuadrícula y sus líneas,
  alineación, nodos del mismo trazado, distancias iguales, perpendiculares, tangentes, máscaras y
  recortes, con el nombre de lo ajustado junto al punto. Cotas y Medir siguen ese ajuste.
- Quitada la herramienta Aplicar relleno (Relleno toma su icono); icono nuevo para Trazado.
- Cuentagotas: con selección, el objeto sigue editable con sus tiradores; sin selección, el
  puntero es un cuentagotas y el color tomado se arrastra a rellenos o trazados. ⌥ sobre un nodo
  de malla o de degradado: cuentagotas con cruz.
- Form: marco de texto automático en el documento nuevo (columnas, medianil y margen interno) que
  añade y quita Lienzos enlazados según el texto. Tablas dentro de marcos de texto: Celdas mantiene
  la edición del texto, la tabla se crea en el cursor al ancho de la columna, se pega (de PressCraft
  o como tabla HTML) y fluye de columna en columna y de marco en marco.
- Math como MATH Keys: la fórmula se escribe y edita en el Lienzo (cursor, casillas, flechas,
  Tab), seis teclados (Básico, Matemática pura, Estadística, Física, Química con estructuras,
  Gráfica), Copiar como imagen, LaTeX o Typst, Guardadas, Mis teclas, y lectura de una imagen
  con el asistente de IA. Gráficas vivas: cartesianas, polares, paramétricas y superficies 3D.
- Modo Font: un Lienzo por glifo, métricas como guías, juegos de glifos, interletrado, vista
  previa, importar TTF/OTF/TTC y exportar TTF, OTF y WOFF (fontfile.rs).
- Modo Deck: presentaciones con zoom como Sozi: vistas sobre el Lienzo con vuelo (duración,
  ritmo, giro, avance automático), proyección a pantalla completa y exportación a una página web.
- Android: se usan las fuentes del sistema (/system/fonts) para Math y los códigos; el teclado
  escribe y el botón derecho abre el menú contextual (parche en vendor/winit).

## Pedidos del 9 de diciembre de 2026 (hechos el mismo día)

- Orden de los modos: Draw, Form y Pixel (los que están activos al empezar), luego AI, Board,
  Chart, Code, Deck, Graph, Font, Math, Pack, Stitch y Trace (Board y Trace no estaban en la
  lista: van en su sitio alfabético). ⌃1…⌃9 siguen ese orden; los demás no tienen atajo.
- Maquetación y texto, revisando de nuevo Affinity e InDesign (notas en
  research/observe/2026-12-09/notes-text.md):
  - Notas al pie (al pie de la columna, con filete) y notas al final (tras el texto, con su
    título), con sus opciones (numeración, inicio, reinicio por Lienzo, antes/después del
    número, superíndice, estilo, filete, espacios). Se insertan, editan y eliminan.
  - Tabla de contenido desde estilos de párrafo (con niveles, relleno y número de Lienzo), que
    se actualiza.
  - Opciones de estilo de párrafo (todos los atributos de Carácter y Párrafo, «Basado en» y
    «Estilo siguiente») y de carácter (cada atributo marcado o no, «Basado en»). Un cambio de
    estilo llega a los estilos basados en él y a su texto, salvo lo cambiado a mano. Eliminar
    estilos no utilizados; importar estilos de texto de un DOCX, ODT, RTF o documento de
    PressCraft.
  - Listas con niveles (1.1, 1.2.1), aumentar y reducir nivel, reiniciar numeración.
  - Cuadrícula base (Documento › Cuadrícula base…, Ver › Cuadrícula base) y párrafos alineados
    con ella (todas las líneas o la primera).
  - Estilos anidados y estilos GREP en el párrafo; Buscar y reemplazar con GREP ($1…).
  - Bordes de párrafo, opciones de subrayado y tachado (grosor, desplazamiento, color, doble),
    resaltado, empezar en el Lienzo siguiente, impar o par.
  - Campos: número de Lienzo, número de Lienzos, fecha y título del documento.
  - Buscar fuente (las del documento, las que faltan) y reemplazarla en todo.
  - Hipervínculos (⌘K): se aplican al texto y quedan activos en los PDF exportados.
- Importar textos: Archivo › Abrir (documento nuevo de Form con su tamaño, márgenes, columnas,
  encabezado y pie en el Lienzo maestro y los Lienzos que haga falta) y Archivo › Colocar (en el
  cursor, en el marco elegido o en un marco nuevo que añade Lienzos) de DOCX/DOCM/DOTX, ODT/OTT,
  FODT, RTF y TXT. Sus estilos pasan a estilos de párrafo y de carácter de PressCraft (con
  «Basado en» y «Estilo siguiente», nombres de Word y LibreOffice en español), con lo que el
  estilo ya exista se puede traer con otro nombre, redefinir el del documento o usar el del
  documento. También: formato directo, listas con niveles, tablas (celdas combinadas,
  encabezados), imágenes, notas al pie y al final, saltos de página y de columna, tabulaciones
  con relleno, campos de número de página, hipervínculos y comillas tipográficas.
- Aún no: índice, referencias cruzadas, notas al margen, abarcar/dividir columnas, corrección
  ortográfica, control de cambios y editor de artículos.

## Pedidos del 9 de diciembre de 2026, segunda tanda (hechos el mismo día)

- FontCraft: el fallo era de PressCraft. La lista de estilos de la fila de fuente quedaba tapada
  para Accesibilidad por las filas siguientes y muchos botones no tenían nombre; ahora la fila de
  fuente se dibuja la última, los botones de icono llevan su nombre y un estilo elegido por
  Accesibilidad no se pierde si el menú se cierra a la vez. La causa principal (10 de diciembre):
  Craft Anything abre el programa suelto (target/debug/PressCraft), sin identificador de app, y
  FontCraft busca la app `app.presscraft`; ahora PressCraft, abierto suelto en macOS, se vuelve a
  abrir desde un PressCraft.app junto a sí mismo. Probado en vivo: FontCraft aplica Georgia Bold.
- Los avisos rojos de egui («First use of widget ID…») que se veían en la compilación de
  depuración ya no se muestran (solo con PRESSCRAFT_DEBUG_IDS) y se corrigió el choque de los
  selectores de alineación de las tablas.
- Tablas (Board y marcos de texto, con el mismo comportamiento):
  - Se crean arrastrando en el Lienzo con Celdas el área que ocuparán; luego aparece «Crear
    tabla». Un clic sin arrastrar muestra en las opciones de herramienta «Defina el área de la
    tabla, arrastrando el puntero.»
  - «Trazado de celda» como LibreOffice: disposición de líneas (sin bordes, solo exterior,
    exterior y horizontales, exterior y todas las interiores, exterior sin cambiar las
    interiores) y «Definido por el usuario» (cada línea se pone o se quita con un clic), estilo
    de línea (continua, punteada, discontinua, raya y punto, doble, fina y gruesa…), color,
    anchura y márgenes internos con «Sincronizar»; para las celdas elegidas o toda la tabla.
  - Propiedades propias de cada celda: relleno, alineación horizontal y vertical, tipografía
    (fuente, estilo, tamaño y color), líneas y márgenes. Tipografía y alineación vertical de la
    tabla.
  - «Insertar tabla en el texto» abre primero «Crear tabla» (General, Opciones, Estilos); la
    tabla toma el ancho de la columna donde se crea (menos las sangrías) y nunca lo rebasa. Con
    la herramienta de texto, un clic en una celda escribe en ella y arrastrar elige celdas.
- Herramienta Relleno: patrón, textura, puntos y procedimental se editan sobre el objeto (mover,
  tamaño, giro; arrastrar coloca y orienta el motivo). Nuevos: 10 patrones, 8 texturas, 6
  formas de puntos y 8 procedimentales.
- Esquinas: fuera Elegante, Escalonada, Ondulada y Pétalo; el tirador de Concha (y de Dientes)
  cuenta repeticiones; nuevas: Muesca recta, Pestaña, Dientes, Voluta y Cúspide.
- «Crear contornos» pasa a Objeto (encima de «Contornear trazado») y al menú contextual;
  «Contornear trazado» deja un contorno limpio (sin solapes, bucles ni nodos sobrantes) y el
  relleno como otro objeto sin trazo.
- Las órdenes que no aplican a la selección aparecen desactivadas en los menús, el menú
  contextual y las opciones de Selección.
- Texto › Revisión (modo Form, primera opción): Ortografía (sugerencias, ignorar, añadir al
  diccionario, corregir todo), Revisión automática (subrayado ondulado), Sinónimos, Idioma,
  Contador de palabras, Corrección automática, Texto automático, Numeración de párrafos (por
  niveles de título), Numeración de renglones y Configuración de notas al pie. Usa los
  diccionarios de LibreOffice, ONLYOFFICE o del sistema.
- Paleta Estilos en la barra Capas (Capas · Lienzos · Estilos), con Nuevo, Actualizar y Eliminar
  estilo de párrafo y de carácter; un estilo nuevo abre sus opciones (nombre, basado en) y se
  aplica al aceptar.
- Índices como en LibreOffice: tabla de contenido, índice alfabético (entradas marcadas en el
  texto, claves, separadores alfabéticos, entradas combinadas), de ilustraciones, de tablas, de
  objetos y definido por el usuario.
- Deck al estilo de Sozi: las vistas se agrandan o reducen desde sus esquinas conservando la
  proporción (16:9, 16:10, 4:3, 3:2, 21:9, 1:1, 9:16 o personalizada) y se giran; transiciones
  vuelo, directa, fundido, fundido a negro y corte, con ritmo y alejamiento; opciones de la
  presentación (transición por omisión, barra, lista de vistas, zoom con el ratón, fondo) también
  en la página web exportada.
- Font: abrir y guardar TTF, OTF, WOFF, WOFF2, EOT, fuentes SVG, PostScript Type 1 y UFO.
- Abrir archivos de otros programas vectoriales: SVGZ, EMF y WMF, DXF, EPS/PS y ODG/FODG (como
  dibujos editables, con sus capas y textos). Aún no: VSDX (Visio) y Sketch, que piden exportar a
  SVG o PDF.
- Guardar y Guardar como preguntan el tipo de PDF: PDF/X-4 (preimpresión, por omisión), PDF/A-3b o
  PDF 1.7; todos se siguen editando en PressCraft.

## Pedidos del 10 de diciembre de 2026 (hechos el 11 y 12 de diciembre)

- Tabla: la sección Tabla reúne Crear/Eliminar tabla, Filas de cabecera (con sus dos colores
  pequeños, como las Muestras), Repetir, No dividir, Filas alternas y Fondo; Opciones desaparece.
  Estilo solo tiene las muestras (16 de serie) y «Agregar estilo» (el de la tabla elegida, guardado
  en el documento; clic derecho: «Eliminar estilo»); sin Tipografía ni Tamaño. Propiedades de celda
  recoge lo de Celdas (bajo «Como la tabla») y lo de Tamaño (al final). Con Selección sobre una
  tabla no sale Efectos. Marcadores como los de Numbers: pestañas grises A, B, C… y 1, 2, 3…,
  resaltadas con lo elegido, clic/⇧/arrastre para elegir, bordes para cambiar el tamaño, el círculo
  de la esquina elige y mueve la tabla, «=» y «||» añaden o quitan filas y columnas, y la flecha de
  cada pestaña abre su menú (insertar, eliminar, ordenar, ajustar). Las celdas combinadas se ven y
  se eligen como una sola.
- Guías: editor de líneas guía en una pestaña junto a Estilos (Objeto › «Editar líneas guía», al
  final, o «Editar guía» en el menú de una guía); guías inclinadas; doble clic en una guía la gira
  con su centro movible y dos tiradores (⇧: de 15° en 15°); «Crear guías a partir de objetos» (una
  línea da una guía con su ángulo); menú de la guía con Editar guía, Borrar, Bloquear y Desbloquear
  (atenuados cuando no aplican). En Font cada glifo tiene sus guías una sola vez.
- Herramienta Mezclar (con Recortar, Cuchilla, Borrador y Silueta): mezclas vivas entre dos
  objetos con pasos, rotación y bucle, color directo u horario/antihorario, aceleraciones,
  Invertir, Separar mezcla y Quitar mezcla.
- Orientación vertical o apaisada en la ventana de creación, en las propiedades del documento y con
  dos iconos en la barra de Lienzos.
- Los objetos arrastrados a otro Lienzo pasan a ese Lienzo y se ven donde se sueltan.
- Puntas y marcadores a partir de los objetos vectoriales elegidos (Trazo, menú Objeto y menú del
  objeto; atenuado con imágenes). Editor de esquinas al estilo del de puntas: esquinas nuevas desde
  trazados del Lienzo o desde las de serie, guardadas en el documento.
- Contornear trazado y Crear contornos dan curvas Bézier en los tramos curvos (un anillo: 8 nodos
  en vez de 52, a 0,04 pt del contorno exacto).
- Casillas en lugar de interruptores en toda la app, con un solo diseño (el de Apple); en los
  títulos de sección, la casilla va delante del nombre.
- Formatos de imagen para exportar (con sus opciones) y abrir: BMP, PCX, PICT, HEIF (en macOS,
  iPadOS e iOS), ICO, ICNS, JPEG XL, WBMP, WebP, AVIF (se abre en macOS, iPadOS e iOS), TGA, TIFF
  y GIF; los lentos se escriben sin parar la ventana.
- Formatos vectoriales para exportar, con sus opciones: AI, EPS, PostScript, CDR (X3, X4, X5),
  CMX, WMF, EMF, DXF (R12, 2000, 2004) y PLT (HP-GL/2). Comprobados abriéndolos en LibreOffice e
  Inkscape; CorelDRAW e Illustrator no se abrieron.
- Math lee una imagen con una fórmula o una gráfica sin inteligencia artificial externa
  (mathocr.rs y plotread.rs): fórmulas impresas de tamaño normal exactas (26 de 26, también con
  ruido), gráficas con sus funciones a menos del 2,6 %. Aún flojo: letra muy pequeña y tipos de
  letra muy distintos de los del sistema.
- La exportación SVG de rellenos de motivo ya no los deja vacíos.

## Plataformas

- macOS (Apple Silicon e Intel), Windows (x64 y ARM64) y Linux (amd64 y arm64): compilan en
  cada envío y salen como un instalador universal por sistema (.dmg, instalador .exe y .deb) que
  instala la versión del procesador del equipo. Cada instalador se prueba instalándolo.
- Pendiente en escritorio: firmar los instaladores (Developer ID y notarización de Apple, firma de
  código de Windows) para que se abran sin avisos la primera vez.
- Android (x64 y ARM64) e iPhone/iPad: compilan y se abren. Probado en el emulador de Android
  (Android 17) y en el simulador de iPad. Ocupan la pantalla completa y la interfaz se escala para
  caber en pantallas pequeñas.
- iPhone y iPad (10 de diciembre de 2026): GitHub crea en cada envío
  `PressCraft-<versión>-iOS.ipa` (packaging/ipados/build-ipa.sh, como el de FontCraft) con firma
  local, pantalla completa, icono propio a sangre y su carpeta Documentos visible en Archivos; lo
  revisa packaging/ipados/check-ipa.sh y «Publicar la versión» lo incluye.
- Pendiente en móviles:
  - botones y tiradores más grandes para los dedos;
  - selectores de archivos y portapapeles del sistema;
  - firmar el .ipa con una cuenta de desarrollador de Apple para la App Store.
