# Comparación del escritorio de NODALAB

El escritorio original en Qt es la referencia para la migración a Rust. **La vista previa aún no lo sustituye.** Esta matriz separa las funciones que se pueden probar de las que solo existen en el original. Una fila puede incluir varios controles que intervienen en la misma tarea.

- **Disponible** indica que se puede realizar la tarea descrita. Puede haber diferencias visuales o de interacción.
- **Parcial** indica que falta parte del flujo o hay restricciones de uso.
- **Pendiente** indica que sigue siendo necesario utilizar el escritorio original.

## Compilación 40 · estado de la migración

Los tres editores comparten el [tratamiento de atajos](src/main.rs) y la altura de la barra. El giro a la derecha con ⌘+ y a la izquierda con ⌘− se prueba con eventos de teclado de Iced y al reabrir PCB y GDSII. La [barra de Microelectrónica](src/physical/pcb_toolbar.rs) agrupa las herramientas en una sola fila. [MOS, Dimensiones e Instancia](src/dialogs/mos.rs) vuelven a abrir ventanas. La acción opcional de colocación con cursor se conserva en MOS. El selector de celda está en Geometría. Las capturas de referencia de Qt muestran diferencias en los controles numéricos y la distribución. El inventario mide disponibilidad funcional y no certifica equivalencia visual ni todos los atajos.

Se cuentan 47 flujos funcionales. Un diálogo o una prueba adicional no aumenta el total. **Disponible** significa que el flujo descrito se completa por software. Las pruebas de banco y la equivalencia visual píxel a píxel se evalúan por separado.

| Área | Disponibles | Parciales | Pendientes |
| --- | ---: | ---: | ---: |
| Esquemático, simulación e instrumentos | 23 | 4 | 0 |
| PCB | 14 | 0 | 0 |
| Microelectrónica e intercambio | 6 | 0 | 0 |
| Total | 43 | 4 | 0 |

El recuento se reproduce con `python3 scripts/check_desktop_parity.py`. Las secciones de candidatas anteriores describen el estado observado entonces. La fila del visor 3D ya incluye el montaje y la inspección de cobre por capa. El alcance es la visualización de placas con modelos compatibles. El trackpad tiene la confirmación de uso del usuario. Sigue pendiente verificar la aplicación Torii externa, el equipo físico y los alcances de complementos y firmware indicados en la matriz.

Las pruebas de [enrutado](src/physical/routing.rs) usan una cuadrícula de 4 × 4. El escape dogbone genera 16 vías y 32 pistas. El escape sobre pad genera 32 microvías y 16 pistas desde cada cara en dos pruebas independientes. El [DRC](src/physical/drc.rs) usa las reglas y capas del proyecto. La validación de fabricación con un proveedor queda fuera de estas pruebas. Consulta el [manual](README.md#herramientas-de-pcb) y los [perfiles de distribución](LICENCIAS.md).

## Candidata local 34 · PCB y fabricación en Rust

La aplicación instalada abrió una placa de prueba con un perfil nuevo y sin herramientas en PATH. Generó Gerber, Excellon, ODB++, CNC, DXF, IPC-D-356A, STEP, CSV y PDF de ambas caras. No se detectaron bibliotecas Python ni Qt en estas ejecuciones. En las dos placas se cotejaron los paquetes de fabricación con los archivos generados en las pruebas Rust. La revisión de la aplicación instalada no requiere ejecutar la aplicación antigua.

Pasaron 414 pruebas de escritorio, incluidas las opcionales, y las ocho pruebas específicas de PCB 34 también se ejecutaron por separado. Se revisaron las atribuciones de los mismos 258 paquetes de la 33. Hay 14 expedientes abiertos y la publicación continúa bloqueada. El trackpad tiene confirmación de uso del usuario. No se cambiaron los gestos en esta versión.

[Uso y límites](README.md#herramientas-de-pcb) · [Prueba local y evidencias](../dist/rust-preview/prueba-local-34/) · [Procedencia de avisos](notices/PROVENANCE.md)

## Candidata local 33 · Revisión de la 32 y herramientas PCB

Se verificaron el lanzador, la firma local, el hash del ejecutable y las 135 entradas del manifiesto de la 32 antes de continuar. Las tablas de esquemático de la 11 se mantienen como referencia histórica. Para el avance de software consulta las candidatas 12 a 19. La integración de Torii con su aplicación externa, las mediciones físicas, la impresión en papel y la respuesta táctil en el dispositivo siguen sin validación. Las pruebas locales del puente y los osciladores se ejecutan sin contactar a Torii.

En PCB, **Herramientas** reúne las reglas por red, el apilado, la impedancia y la serigrafía. La prueba cruzada de [interoperabilidad](../scripts/check_rust_interop.py) abre en PyQt6 placas guardadas por Rust. Compara los rectángulos y la transformación por cara de una imagen de prueba, comprueba la separación y la permitividad guardadas y coteja ocho casos de impedancia. La coincidencia en esas muestras no garantiza resultados idénticos con toda imagen o geometría. Se comprobaron los controles con el renderizador fuera de pantalla.

[Prueba local 33](../dist/rust-preview/prueba-local-33/) · [Capturas y registros](../dist/rust-preview/prueba-local-33/evidencia/)

## Candidata local 32: Propiedades y modelo STEP en ventana propia

- **Propiedades:** clic derecho sobre una huella muestra Propiedades y Modelo 3D. Propiedades organiza en una tabla la huella, nombre del encapsulado, X/Y, ángulo, valor de PCB y cara. Se aceptan todos los cambios válidos juntos en una sola operación de Deshacer. Se conserva el mapeo eléctrico; se pide confirmar si cambia un contacto ruteado. Las pistas no se rerutean ni se cambia el esquemático.
- **Modelo 3D y atajo M:** una huella seleccionada abre una ventana de ajuste de STEP separada del editor 2D y de la Vista 3D de la placa. La ventana admite un único modelo en edición a la vez. Aceptar aplica el cambio a su placa, incluso si está aparcada en otra pestaña; Cancelar no lo aplica. La selección de archivo se vincula a la ventana del modelo. Un resultado atrasado o una vista desactualizada por un cambio de huella no se aplica.
- **Inspector:** Placa → Diseño muestra el total de huellas sin repetir un botón por componente. Conserva Ancho/Alto y Añadir serigrafía.
- **Entrega acumulada:** incluye también el traslado completo de PCB, la edición de pistas, las flechas de entrada numérica y el tema del lienzo de Microelectrónica comprobados en el corte interno 31.

**Evidencia:** 392 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Botones y campos Iced reales fuera de pantalla, leídos además desde capturas locales; el oráculo de PyQt6 coincidió en huella, posición, ángulo, valor de PCB, cara, pads y redes. [Capturas y registros](../dist/rust-preview/prueba-local-32/evidencia/). Código nuevo MIT, dependencias y avisos sin cambios frente al corte 31. App instalada, placa y STEP originales y GitHub intactos. No se abrió la ventana ni el selector de archivos en primer plano con el trackpad físico; tampoco se probó Windows o Linux.

## Candidata local 31: corte interno de QA

- **Mover la PCB completa:** en Seleccionar, un recuadro que encierra Edge.Cuts permite desplazar juntos el contorno, las huellas, las pistas, las vías, las zonas y la serigrafía. Mantiene distancias, redes y pose 3D; se deshace en un paso. La selección parcial de huellas sigue disponible. Si la placa tiene geometría no reconocida, no se aplica un traslado parcial.
- **Pistas existentes:** la pista seleccionada se puede arrastrar o ensanchar. Se validan ancho, clearance exterior, borde y zonas de exclusión. No se mueve el cobre ajeno; si se pierde un contacto, el editor avisa en vez de reconectar automáticamente. No sustituye un DRC completo.
- **Flechas ↑/↓:** actúan sobre el campo numérico enfocado de PCB, esquemático, instrumentos, Hardware, análisis y Microelectrónica. Respetan el paso y el rango de cada campo y mantienen los prefijos SI cuando corresponden. Nombres, búsquedas, hexadecimales de color y celdas de lógica no se tratan como números.
- **Tema de Microelectrónica:** fondo, cuadrícula y realce de edición siguen el tema, también al volver desde otra pestaña. Se conserva la paleta del proceso y el GDS; los rellenos translúcidos se combinan con el fondo nuevo.

**Evidencia interna:** 383 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Eventos Iced fuera de pantalla, medidas exactas, restauración 3D y de historial, validación de cobre y comparación por píxeles de temas. [Capturas y registros internos](../dist/rust-preview/prueba-local-31/evidencia/). Código nuevo MIT; solo se habilitó `advanced` de las mismas versiones de Iced, sin paquetes, versiones ni avisos nuevos y con Cargo.lock intacto. Prueba 30, app estable, STEP original y GitHub intactos. No se abrió el programa en primer plano, ni se verificó con hardware, Windows o Linux.

## Candidata local 30: propiedades de huellas y colores del lienzo PCB

- **Huella:** clic derecho sobre el componente → Propiedades. Cambiá la huella por una opción de catálogo con los mismos terminales; conserva la referencia, el valor, las redes y la posición. Si cambia un contacto ya ruteado, el programa pide confirmación. Las pistas no se mueven ni se reconectan solas.
- **Modelo 3D:** Elegir o ajustar STEP es un control independiente. La huella nueva no reemplaza el modelo anterior ni garantiza que encaje. Probamos el STEP existente de 330 Ω únicamente con su huella axial de 10.16 mm, y en otro ensayo cambiamos la huella de axial a SMD preservando el valor y el ruteo.
- **Tema de PCB:** fondo, cuadrícula y marcas de selección siguen el tema, incluso si se cambia desde otra pestaña. Los colores y píxeles de la máscara, el cobre y la serigrafía del diseño se preservan. Este cambio no se aplica al lienzo de Microelectrónica.

**Evidencia:** 364 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Clics reales de Iced fuera de pantalla, comparación local con Qt y cuatro capturas de tema con pruebas de posición exacta de cobre y serigrafía. [Capturas y registros](../dist/rust-preview/prueba-local-30/evidencia/). Código nuevo MIT; dependencias y avisos sin cambios. Prueba 29, app estable, proyecto original, STEP original y GitHub intactos. No hubo prueba física, ni en Windows o Linux.

## Candidata local 29: contorno independiente y visibilidad de pads

- **Contorno rectangular:** en Seleccionar, el borde se puede seleccionar y arrastrar aparte. Ocho tiradores cambian la medida, sin invertir el rectángulo. Huellas, pistas, vías, serigrafía y redes conservan sus coordenadas y datos. Seleccionar sin arrastrar no modifica el archivo.
- **Tamaño:** en Placa → Diseño → Dimensiones, Ancho (mm) y Alto (mm) se editan sin seleccionar el contorno. El origen se conserva y una entrada incompleta no cambia la geometría. Se puede deshacer y guardar de forma explícita. Actualizar placa en el visor separado carga los cambios.
- **Capas:** Pads es una casilla, no un selector de color. Muestra u oculta el cobre de los pads y los anillos de vía sin recolorear las caras, tocar los agujeros o ensuciar el diseño.

**Evidencia:** 356 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Arrastre, tiradores y campos probados fuera de pantalla; verificamos coordenadas exactas, reconstrucción 3D tras reabrir y los mismos píxeles del cobre y los componentes antes/después de cambiar la altura. [Capturas y registros](../dist/rust-preview/prueba-local-29/evidencia/). Código propio MIT; dependencias y avisos sin cambios. Prueba 28, app estable y GitHub intactos. No se probó físicamente ni en Windows o Linux.

## Candidata local 28: visor PCB 3D en una ventana aparte

- **Ventanas:** Vista 3D desde la barra de PCB abre un visor separado y no sustituye el lienzo 2D. Abrirlo de nuevo enfoca la misma ventana, incluso si estaba minimizada. El cierre del visor no guarda, cierra ni descarta el diseño.
- **Edición:** el visor muestra una copia de la placa en memoria. Actualizar placa incorpora la edición más reciente sin cambiar la cámara ni escribir un archivo. El visor no recibe comandos de edición o guardado; confirmaciones existentes protegen tanto una placa activa como una que quedó en otra pestaña.
- **Interacción:** los controles propios y los gestos se limitan a la ventana y al lienzo a los que pertenecen. Cerrar o reemplazar una placa confirmada cierra el visor anterior; cancelar conserva ambos.

**Evidencia:** 351 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Verificado con botones Iced reales dibujados fuera de pantalla y eventos sintéticos del puente nativo de AppKit. [Capturas y registros](../dist/rust-preview/prueba-local-28/evidencia/). Código nuevo MIT, dependencias, activos y avisos sin cambios. Prueba 27, app estable y GitHub intactos. Aún queda probar la manipulación de ventanas y el trackpad con la aplicación abierta en macOS; Windows y Linux no se probaron.

## Candidata local 27: selección, vista de agujeros y pistas rectas

- **Seleccionar:** arrastrar con clic izquierdo desde el fondo dibuja un recuadro para seleccionar varias huellas. Se puede agarrar una huella por su dibujo de serigrafía, además de sus pads. Al mover el grupo se conserva la separación entre huellas y se deshace en un paso. Las pistas existentes no se mueven con el grupo.
- **Navegación y agujeros:** dos dedos o arrastre secundario desplazan el lienzo. En Capas, Agujeros muestra u oculta los taladros en el dibujo 2D sin cambiar la placa ni añadir una operación de deshacer.
- **Pistas rectas:** se corrigió la visualización de pistas horizontales y verticales en el dibujado Tiny-Skia sin cambiar su geometría guardada. En la misma placa de referencia la pista entre R1 y LED1 reaparece con su color de cobre.

**Evidencia:** 349 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Pruebas de gestos sintéticos e interfaz Iced real, revisión de píxeles antes/después y de placas intactas. [Capturas y registros](../dist/rust-preview/prueba-local-27/evidencia/). Código MIT, dependencias, activos y avisos sin cambios. Prueba 26, app estable y GitHub intactos. No se usó trackpad físico ni se verificaron Windows o Linux.

## Candidata local 26: edición directa del inspector PCB

- **Colores:** rueda, brillo y HEX válidos actualizan la placa sin botón Aplicar. Un arrastre es un ajuste que puede deshacerse o rehacerse; cerrar el selector no revierte el último cambio válido.
- **Vías y serigrafía:** editar una medida válida de la vía pasante o un dato válido del rótulo aplica el cambio en el diseño abierto. Campos vacíos o inválidos no borran ni dañan lo anterior. Un texto nuevo se crea al colocarlo y escribir contenido válido; se puede deshacer y borrar de forma explícita. Las vías respetan las restricciones del tablero y de su red.
- **Pads y anillos de vía: en 2D siguen el cobre visible de su cara, priorizando la cara activa de los pasantes. La máscara, los taladros y el visor 3D se conservan.**
- **Guardado:** los cambios modifican el diseño abierto; no se escriben automáticamente en el archivo. Se mantienen las advertencias de cambios sin guardar.

**Evidencia:** 343 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Pruebas con el inspector real Iced fuera de pantalla, validación de entrada y Deshacer/Rehacer. [Capturas y registros](../dist/rust-preview/prueba-local-26/evidencia/). Código propio MIT, sin dependencias ni activos nuevos. Prueba 25, app estable y GitHub intactos; sin Windows/Linux ni hardware físico.

## Candidata local 25: inspector PCB y temas en la interfaz

- **Inspector PCB:** rediseño propio de Rust. Los botones de Redes, Capas, Vista, DRC y Placa se distinguen sin depender del azul fijo. La información de placa se agrupa y los controles de vista mantienen su efecto. No cambia el diseño eléctrico ni el contenido guardado por usar esos controles.
- **Temas:** la paleta elegida en Ajustes se usa en las barras, pestañas, formulario y paneles revisados. También se refleja en el entorno de PCB, Microelectrónica y el visor de placa. Los colores de cobre, máscara y serigrafía ya definidos en el KPCB se conservan. Los menús y botones que dibuja macOS siguen siendo del sistema.

**Evidencia:** 340 pruebas Rust aprobadas, seis Torii excluidas y ningún fallo; Clippy pasó. Comparaciones fuera de pantalla con tema claro, oscuro y colores personalizados. [Capturas y registros](../dist/rust-preview/prueba-local-25/evidencia/). Código propio MIT, dependencias, activos y avisos sin cambios. Prueba 24 y app estable intactas, sin publicación. No se probaron trackpad físico, Windows ni Linux.

## Candidata local 24: fuentes de serigrafía y lectura de pistas

- **Fuente por texto:** al crear o editar serigrafía, el selector permite elegir NormStroke 1.0 (activo de trazos CC0-1.0) o una familia ya instalada. El KPCB guarda el nombre de la familia, no su archivo. Los diseños anteriores sin elección conservan el aspecto original. Si una familia no está disponible, NODALAB muestra NormStroke, avisa y conserva la elección guardada.
- **Pistas:** el resaltado de red no queda activo al regresar a Seleccionar. Escape y el clic en un espacio vacío limpian el resaltado; los colores guardados por capa no cambian.

**Evidencia:** 336 pruebas Rust aprobadas, seis Torii excluidas, ningún fallo; Clippy pasó. [Capturas y registros](../dist/rust-preview/prueba-local-24/evidencia/). Se cotejó el SVG original por bytes en el ejecutable firmado; se mantiene el código MIT y las dependencias y avisos previos, con el aviso y texto legal CC0 para este activo. Las fuentes de macOS no se redistribuyen. Prueba 23, app estable y GitHub intactos; sin validación de Windows, Linux ni hardware físico.

## Candidata local 23: rueda de color y arrastre en PCB

- **Capas:** la muestra de cada capa editable abre una rueda para tono y saturación, un control de brillo y el campo hexadecimal sincronizado con el marcador y la muestra. El cambio pasa a la placa solo al aplicar.
- **Vías:** en placas de dos capas se pueden editar el diámetro de cobre, el taladro y las coordenadas de una vía mecánica pasante, o arrastrarla desde Seleccionar. Se conserva la red y se validan tamaño, borde y separaciones, también frente a huellas movidas antes de guardar.
- **Huellas:** en Seleccionar, arrastrar el cuerpo o un pad mueve la huella en vez de desplazar el lienzo. Arrastrar el fondo sigue desplazando la vista. El movimiento mantiene pads, modelo 3D, cara y ángulo de la huella; no arrastra pistas ya dibujadas. Se recalculan las guías en los diseños compatibles y se puede deshacer y rehacer.

**Evidencia:** 329 pruebas Rust aprobadas, seis Torii excluidas, ningún fallo; Clippy pasó. Pruebas fuera de pantalla en macOS Apple Silicon, incluida la comparación Qt de vías y una comprobación independiente de píxeles con el color #2756bd. [Capturas y registros](../dist/rust-preview/prueba-local-23/evidencia/). Código MIT, sin cambios de dependencias ni avisos. Prueba 22, app estable y GitHub intactos. No se verificó un trackpad físico, Linux o Windows. Previa local, no apta para publicación.

## Candidata local 22: máscara, serigrafía, vías y exportación PCB

- **Máscara y color:** el editor 2D respeta el color guardado por cara; una placa negra no vuelve a verde. En Capas se pueden editar F.Mask y B.Mask de forma independiente. La prueba reabrió una placa de PyQt6, verificó los píxeles y comprobó el cambio, deshacer y guardado.
- **Serigrafía:** Añadir texto de serigrafía crea objetos con posición, tamaño, rotación y cara; se pueden editar, mover, borrar, deshacer y guardar. La posición corresponde a la línea base y el texto posterior se refleja. Las tres vistas de la misma PCB en Qt, Rust 21 y Rust 22 se compararon a 910 × 660. Las cajas de tinta de la vista 3D difirieron como máximo 0,00031 mm de la referencia Menlo; la rasterización y el antialiasing no son idénticos.
- **Vías:** se añaden vías mecánicas pasantes F.Cu–B.Cu en placas de dos capas, con red explícita y comprobaciones de borde, taladro y separación. Siete casos comparados con Qt y pruebas de guardar, reabrir y deshacer. No incluye nuevos tipos ciegos, enterrados, microvías láser ni edición de placas multicapa.
- **Exportación:** lista de materiales CSV idéntica a la de Qt con la misma placa, y STEP mecánico con la misma geometría y topología; 17 números de dirección difieren solo en el último decimal (máximo aproximadamente 1e−12). Ni los modelos ni los archivos de diseño se incluyen en el paquete local. No se añadió exportación Gerber, Excellon ni un paquete de fabricación.

**Pendientes de PCB:** editor integral de objetos y huellas, reglas por red, zonas y apilado; enrutado avanzado, sintonía de longitud e impedancia; opciones de impresión de cobre, archivos de fabricación y verificación física. STEP libre completo y dibujo de rellenos/elementos de fabricación en vista 3D siguen parciales.

**Evidencia:** 323 pruebas Rust aprobadas, seis Torii excluidas, ningún fallo; Clippy pasó. Las referencias de PyQt6 solo corrieron fuera de pantalla. [Capturas, métricas y registros](../dist/rust-preview/prueba-local-22/evidencia/). No se abrió la app, ni se probó hardware físico, Windows o Linux. Código nuevo MIT; dependencias y avisos sin cambios. Prueba 21 y app instalada intactas, sin publicación.

## Candidata local 21: visor y controles de PCB

- **Visor:** los controles de Frente, Reverso y Restablecer quedan arriba, con las dimensiones a la derecha y Cerrar debajo. El visor permanece dentro de la pestaña PCB, usa el tema de la aplicación y recupera el encuadre de referencia Qt. No cambia la teselación STEP ni las limitaciones de dibujo de la prueba 20.
- **Gestos:** dos dedos orbitan, el pellizco amplía alrededor del puntero y el giro rota la vista; se descartan eventos de inercia y de otras áreas. La rueda del ratón amplía, y el arrastre y las teclas controlan el giro. El callback AppKit, el lienzo Iced y la referencia de PyQt6 se contrastaron con eventos sintéticos. No se probó un trackpad físico.
- **Barra PCB:** quedan controles operativos de Seleccionar, Trazar pista, Capa de trazado, Ancho, Ajustar placa y Vista 3D. Se trazó una pista real en B.Cu de 0,254 mm. Modelo 3D está en Editar, y Herramientas conserva Vista 3D, medición, comprobación básica de dimensiones e importación de serigrafía.

**Evidencia:** 305 pruebas Rust pasaron, incluido el enrutamiento real de menús y gestos; seis de Torii excluidas, ningún fallo. Clippy y la prueba Qt específica pasaron. [Capturas del mismo diseño a 910 × 660 y registros](../dist/rust-preview/prueba-local-21/evidencia/). Código nuevo MIT, sin dependencia ni aviso nuevos. Prueba 20 y app estable intactas. Sin abrir una ventana real, publicar ni comprobar Windows/Linux o un dispositivo físico.

## Candidata local 20: modelos STEP y vista 3D de PCB

- **Modelo 3D…:** la huella seleccionada puede recibir un STEP/STP local. Rust convierte las unidades del archivo a milímetros, ajusta desplazamiento XYZ y rotación XYZ, y guarda la malla y los colores dentro del KPCB. La prueba real importó el resistor axial de 330 Ω/10,16 mm, lo asoció a sus dos pads y reabrió una copia sin volver a leer el STEP. Se probaron rechazo de archivos, cancelar, quitar, deshacer y rehacer. No hay control de escala manual.
- **Placa 3D:** se muestran sustrato, pistas, pads, taladros y componentes en ambas caras. Las posiciones de los modelos de referencia en dos KPCB temporales coincidieron con el cálculo Qt dentro de 0,0000001 mm, incluido el componente inferior desplazado, girado y reflejado. Quedan fuera rellenos de cobre, textos de serigrafía y los flujos de fabricación. Los modelos inválidos no se sustituyen por cajas que parezcan componentes reales.
- **Alcance STEP:** los 51 modelos del ZIP local y los 12 sueltos generaron mallas; el 330 Ω y el TO-220 reales se revisaron contra sus dimensiones de referencia. La compatibilidad no es universal: algunas superficies libres NURBS/B-spline y otras topologías siguen fuera del subconjunto admitido. Las capturas locales reproducen modelos de referencia ya incrustados en KPCB, no muestran un importador CAD externo en ejecución.

**Evidencia:** 299 pruebas Rust de escritorio y 15 pruebas nativas de STEP aprobadas, más Clippy. Seis de Torii excluidas. [Capturas y resultados](../dist/rust-preview/prueba-local-20/evidencia/pcb-3d/). No se abrieron ventanas ni se modificaron los STEP originales. Ningún STEP, KPCB de prueba ni motor CAD externo se incluye en la aplicación. macOS arm64 solamente; sin Windows/Linux ni hardware. Código nuevo MIT y sin dependencias nuevas. Prueba 19 y app instalada intactas; no hubo publicación.

## Candidata local 19: ADC por instrucción AVR y comentarios SPICE

- **ADC/RTL:** el mismo auxiliar local completa la conversión al pasar las instrucciones suficientes. La prueba 14 se detuvo a los 167 ciclos; la repetición sobre ese firmware completó con más pasos. En el ensayo de la interfaz Rust con firmware de prueba, alimentación VIN de 9 V y cargas de 1 kΩ, el código de 10 bits apareció tras 216 pasos (356 ciclos): 245 con 1,2 V, 859 con 4,2 V y 217 con 0,7 V/AREF externo de 3,3 V. Se comprobaron instrucciones de uno y dos ciclos. Se envían los milivoltios medidos para que el ADC del emulador cuantice una sola vez con la referencia del firmware; la ruta previa (también PyQt6) puede dar un código distinto por una cuenta en los casos comparados. No se modificó ni se redistribuye el auxiliar, y no se probó una placa física.
- **SPICE:** se aceptan los comentarios $ y // cuando el marcador es un token separado. Los nombres, rutas entre comillas, expresiones y los límites de acceso anteriores se conservan. Las cuatro lecturas de referencia de PyQt6 (dos archivos originales y sus copias normalizadas de Rust) dieron 3 V con tres componentes cada una. No implica compatibilidad con todos los dialectos.

**Evidencia:** 287 pruebas Rust aprobadas sin fallos; 6 de Torii se excluyeron. Clippy pasó. 13 pruebas Rust de SPICE y 19 de referencia PyQt6, además de los casos del menú. [Mediciones y registros](../dist/rust-preview/prueba-local-19/evidencia/). macOS arm64; Windows, Linux y hardware físico no verificados. Código nuevo MIT sin dependencias ni avisos nuevos. La prueba 18 y las apps instaladas quedaron intactas.

## Candidata local 18: pestañas visibles y flujos vinculados

- **Pestañas:** el texto completo PCB ahora cabe en la barra compartida; PCB y Microelectrónica ya no tienen una fila decorativa duplicada. Se conservan las pestañas de hoja de Esquemático, los controles del inspector, los archivos abiertos y el nombre de archivo en las vistas físicas.
- **Inicio → Flujos vinculados:** Esquemático → PCB abre ambos espacios desde un proyecto vacío sin generar automáticamente. Con un esquemático poblado, se conserva una PCB o un borrador existente; de otro modo, se abre el asistente y se espera la acción Generar. Esquemático + cosimulación RTL abre el panel al primer clic, conserva las pestañas y el documento sin guardar, y no inicia la simulación.

**Evidencia:** 284 pruebas Rust aprobadas, ninguna fallida; 6 de Torii excluidas por alcance. Clippy pasó. Se comprobaron los clics reales en Iced sin abrir una ventana y se renderizaron 12 vistas (tres editores en dos idiomas y dos temas). [Antes, después y registros](../dist/rust-preview/prueba-local-18/evidencia/). No cambian los motores, manifiestos ni avisos de licencia; código nuevo MIT. La prueba 17 y las aplicaciones instaladas quedaron intactas; no hubo publicación ni pruebas de Windows, Linux o hardware físico.

## Candidata local 17: carpetas SPICE, bibliotecas declarativas y PNG de Bode

- **SPICE:** si una referencia relativa sale del directorio de su netlist, el escritorio puede pedir una carpeta de biblioteca para ese único intento. No busca sustitutos por nombre, no guarda el permiso y no admite rutas absolutas ni enlaces que escapen del ámbito. Cancelar o elegir una carpeta que no resuelve la referencia deja intacto el esquema. Un mismo divisor con .LIB e .INCLUDE anidados dio 3 V en Rust y en la referencia de PyQt6, incluso al reimportar la copia normalizada.
- **Bibliotecas externas:** los archivos .nodalab-library.json de componentes pasivos se importan como datos, no ejecutan Python ni descargan código. Un componente colocado conserva su definición en el .csin y se puede simular sin la biblioteca original en Rust #17 o posterior; no se promete simulación en PyQt6/#16. La [muestra MIT](examples/passive-lab.nodalab-library.json) no se instala automáticamente.
- **Bode:** Guardar PNG exporta solo el gráfico, en color con transparencia real, y produce archivos idénticos en tema claro y oscuro. El PDF vectorial de Bode sigue idéntico a #16. Impresión y exportación del esquemático no cambian.

**Evidencia:** 281 pruebas Rust aprobadas; 6 de Torii excluidas, sin fallos. Clippy pasó. Pruebas específicas del instalador JSON pasaron con un intérprete centinela que no se ejecutó. [Muestras y registros](../dist/rust-preview/prueba-local-17/evidencia/). Código nuevo MIT. tiny-skia 0.11.4 (BSD-3-Clause, ya presente vía Iced) se usa ahora de forma directa y no cambia el lock, las versiones ni las características del grafo de ejecución en macOS. Windows/Linux y el hardware físico no se probaron. La prueba 16 y las apps instaladas quedaron intactas; no se publicó nada.

## Candidata local 16: placas, bibliotecas externas y PDF de Bode

- **Placas:** el circuito Rust calcula alimentación, reinicio y carga de GPIO en los cinco perfiles admitidos. La comparación DC con PyQt6 es una referencia, no una dependencia de ejecución. Las pruebas de firmware y RTL usaron los auxiliares opcionales AVR/Pico e Icarus del entorno de QA (no incluidos en la app). Con pérdida de alimentación o reset se liberan las salidas; no se afirma emulación completa del regulador, firmware ni prueba con placa física.
- **Bibliotecas externas:** la barra muestra los complementos instalados y permite abrir su administración. Si no hay placas instaladas, el diálogo lo indica. Los clics de las dos variantes de barra fueron probados sin ventana.
- **Bode:** Guardar PDF exporta trazos vectoriales a color y texto seleccionable con fondo verdaderamente transparente, incluida el área entre las curvas. El escritor es Rust sin dependencias nuevas ni frameworks del sistema. La impresión del esquemático no cambia: AppKit/PDFKit siguen siendo frameworks del sistema en macOS y no se redistribuyen.

**Evidencia:** 273 pruebas Rust aprobadas y ninguna fallida; 6 de Torii excluidas por alcance. Clippy pasó. PDFKit y Quartz validaron transparencia, color, vectores y texto con acentos y símbolos. La prueba 15, ambas apps instaladas y los manifiestos se conservaron. [PDF y registros](../dist/rust-preview/prueba-local-16/evidencia/). Ejecutado en macOS arm64, no en Windows/Linux; sin impresión física ni app abierta. Código nuevo MIT; la publicación sigue bloqueada por 14 revisiones de atribución previas.

## Candidata local 15: tres espacios de trabajo en pestañas

En una misma sesión se pueden mantener abiertos **esquemático, PCB y microelectrónica**. ⌘⇧E, ⌘⇧P y ⌘⇧I abren la pestaña correspondiente o seleccionan la existente. Las hojas permanecen dentro del esquemático. Cambiar de pestaña conserva el documento, la cámara y el historial de edición; cerrar una pestaña o reemplazar su documento sí protege los cambios no guardados. Inicio conserva ⌘⇧H y macOS conserva ⌘H para ocultar la app. No es restauración de sesión tras salir ni un cambio de los motores.

**Evidencia:** 260 pruebas Rust locales aprobadas, ninguna fallida; 6 de Torii excluidas. Se probaron clics sobre las pestañas renderizadas, acciones del menú nativo, archivos CSIN/KPCB/GDS reales en copias, hojas y pistas sin guardar, cancelación de reemplazo y vuelta por Inicio. Clippy pasó. [Capturas y registros](../dist/rust-preview/prueba-local-15/evidencia/). No se abrió una ventana real ni se probó teclado o trackpad físico. La compilación 14 y ambas aplicaciones instaladas conservan sus huellas. Código nuevo MIT, sin nuevas dependencias; las 14 revisiones previas de atribución siguen bloqueando distribución.

## Candidata local 14: paridad de esquemático por software

Vista previa local para macOS arm64; las candidatas 12 y 13, las dos aplicaciones instaladas, PCB, silicio y GitHub quedan intactos. Se excluyeron Torii, adquisición con equipo físico e impresión en papel. Ninguna prueba de esta ronda abrió una ventana real de la app instalada. Los atajos conservan ⌘⇧H para Inicio y ⌘H para Ocultar.

| Flujo | Evidencia de software | Lo que no demuestra |
| --- | --- | --- |
| SPICE | Importa bibliotecas y subcircuitos relativos anidados; exporta un .cir autocontenido. Rust y Qt reprodujeron 3,333333333 V y 2,5 V en el caso de referencia, y las mediciones de diodo, BJT y MOS3 coincidieron. Avisos visibles antes de confirmar; Cancelar no modifica la hoja. | No abarca cualquier dialecto, modelo PDK/BSIM ni ejecuta bloques de control. Solo se leen archivos locales autorizados dentro de la carpeta de importación. |
| HDL y firmware | RTL nativo con puertos agrupados, bloques begin/end y operaciones booleanas de bits. El panel pasa por instrucción con AVR emulado y correlaciona flancos y GPIO como PyQt6/Icarus: el flanco previo leyó el GPIO anterior y el simultáneo el actualizado (3,297 V con carga). | No es HDL general ni VHDL. El ADC completó en marcha continua en este ensayo; el presupuesto de pasos fue insuficiente para observar el resultado al avanzar por instrucción (corregido en la prueba 19). No equivale a transitorio analógico entre instrucciones. |
| Lienzo y ventana principal | Las líneas siguen a componentes antes de soltar; se corrigieron los segmentos horizontales y verticales del render CPU. W traza directamente como en Qt; Mayús permite el codo. Menú contextual para girar/reflejar grupos y renombrar redes. El modo táctil trae barra compacta, inspector conmutable y arrastre de mano; el ajuste a la rejilla se guarda por hoja. Se comparó el mismo archivo a 1100 × 700. | No es equivalencia píxel a píxel ni del gesto físico. El tacto crudo está comprobado para la herramienta de mano; no están cubiertos el resto de gestos de pantalla táctil. |
| Complementos y monitor | Finaliza una instalación local aunque se cierre Ajustes, indica si el runtime está disponible y preserva el registro al detener o terminar. Se verificaron eco y GPIO de Pico y AVR en el esquemático sin dispositivos reales. | Los complementos arbitrarios y el modelo de alimentación de Qt (p. ej. VIN/VSYS/USB/reset) no quedan cubiertos. Pico requiere Python y AVR un helper opcional local no incluido. |
| Bode | Paneo en vivo, recuadro en ambos sentidos, restricciones de eje y coordenadas; controla títulos, límites, aspecto y márgenes después del barrido sin cambiar muestras. Comparación sintética con Qt dentro del 0,26 % del eje; render CPU y Metal. PNG/CSV, SVG vectorial y PDF vectorial monocromático con texto seleccionable en macOS. | El ajuste en Rust no es toda la API de Matplotlib. |
| PDF del esquemático | Tres hojas comparadas con PyQt6: PDF vectorial con texto seleccionable, sin reemplazar fuentes ni aceptar entradas inválidas. | No se abrió el panel nativo ni se imprimió; Qt tiene una vista previa personalizada y Rust usa la estándar de AppKit. |

**Comprobaciones:** 254 pruebas Rust aprobadas (incluidas nueve optativas), 6 de Torii excluidas por alcance, sin fallos; 614 PyQt6 aprobadas, 1 optativa de silicio omitida. [Evidencia y capturas](../dist/rust-preview/prueba-local-14/evidencia/). El paquete se firma para prueba local, no para distribuir. No se añadieron dependencias. El expediente JPEG adjunta los avisos IJG del fragmento; quedan 14 revisiones de atribución que siguen bloqueando publicación.

## Candidata local 13: oscilador RC con LM741

La vista previa de macOS arm64 se entrega en otra carpeta sin reemplazar la candidata 12 ni las aplicaciones instaladas. Pasaron [237 pruebas Rust](../dist/rust-preview/prueba-local-13/evidencia/rust-integrated.log), incluidas nueve optativas, sin fallos ni omisiones. Pasó Clippy; continúa el aviso de compatibilidad futura de `block 0.1.6`. Los atajos no cambiaron: ⌘H oculta la aplicación y ⌘⇧H va a Inicio.

En la plantilla RC del LM741 de Torii, la versión Rust polariza el circuito por pasos y aplica una perturbación inicial de 10 mV solo si el esquema marcado conserva la topología esperada. No se añade una fuente al documento ni se usa la frecuencia nominal. La verificación crea la hoja tras medir, la guarda y reabre, y comprueba que el LED vuelva a encender en el simulador del esquema. Una cancelación o una medida fallida dejan el proyecto intacto. No se conectó el cliente externo Torii ni se abrió la interfaz de la vista previa.

| Caso de referencia | Frecuencia Rust | Frecuencia PyQt6 | Corriente pico Rust / PyQt6 |
| --- | ---: | ---: | ---: |
| Oscilador RC LM741 | 1,33531 Hz | 1,33531 Hz | 3,88098 / 3,88098 mA |
| Astable NE555 | 1,03734 Hz | 1,03520 Hz | 6,00324 / 6,00324 mA |

[Pruebas y mediciones](../dist/rust-preview/prueba-local-13/evidencia/torii-oscillators.log) · [Referencia PyQt6](../dist/rust-preview/prueba-local-13/evidencia/torii-transient-qt.log) · [Código de arranque](src/sim.rs).

Se mantienen los 21 flujos disponibles y los 6 parciales de la candidata anterior: quedan diferencias de interfaz y de herramientas Bode, compatibilidad de complementos (Pico usa Python externo y AVR un proceso opcional), HDL general y hardware físico. Sin validación nueva en Linux o Windows ni cambio en PCB, silicio o GitHub. La firma local no autoriza distribuir; el [control de publicación](../dist/rust-preview/prueba-local-13/evidencia/release-gate.log) sigue bloqueado por 15 revisiones de atribución.

## Candidata local 12: avance de los seis flujos parciales

macOS arm64, 18 de diciembre de 2026. La candidata se entrega aparte de la aplicación instalada. Se verificaron 235 pruebas Rust (incluidas nueve optativas), cero fallos, y 614 pruebas PyQt6; se omitió en Qt una de silicio que necesita herramientas externas. El ejecutable generó un PDF de dos hojas sin modificar el esquema original. La comprobación de calidad de Rust pasó; el compilador aún avisa sobre la compatibilidad futura de una dependencia antigua. [Evidencia local](../dist/rust-preview/prueba-local-12/evidencia/).

| Flujo | Avance de la candidata | Lo que falta |
| --- | --- | --- |
| Ventana principal | Historial propio, ampliaciones del intercambio SPICE y puente local opcional. RTL nativo de registros de 1 a 32 bits con operaciones acotadas, varios relojes y salida con 1 Ω en serie; contrastado con Icarus externo y PyQt6. Torii mide el NE555 de referencia: 1.0373 Hz / 6.0032 mA. | No es HDL general ni cosimulación completa con firmware. LM741 no converge; no se crea una hoja ni se inventa una medida. No se abrió la app ni se conectó el cliente Torii. |
| Lienzo | Límites de selección contrastados con 149 tipos PyQt6. Clic y recuadro comparten geometría, incluidos pines externos y compuertas de varias entradas. | Gestos físicos y equivalencia visual completa. |
| Ajustes | Descubrimiento de complementos y prueba de instalación optativa desde un wheel local de confianza, sin red ni reemplazar paquetes instalados. | No ejecuta todos los complementos antiguos. Pico todavía usa Python externo. |
| Fuentes de hardware | Se conserva adquisición y desconexión probadas con puerto virtual. | Calibración, permisos y latencia con equipo físico; no sustituible por pruebas de software. |
| Monitor serie | GPIO de AVR/Pico emulados probado contra el circuito; contactos duplicados se comparten solo dentro de cada placa. Se probó Pico leyendo GP0 y propagando el nivel por firmware a GP1 y a la carga. | AVR usa un proceso opcional externo; Pico no es emulación ARM/UF2 ni Pico 2. No hay comprobación física. |
| Bode | Cursor por frecuencia real, V/V, fase del cursor y de la curva, niveles de corte y render del widget en CPU y Metal contrastados con PyQt6. | Herramientas y formatos de Matplotlib y bibliotecas SPICE arbitrarias; similitud visual no total. |

Los seis flujos conservan estado parcial bajo la definición estricta. Los 21 disponibles de la tabla de referencia no se presentan como visualmente idénticos. Faltan impresión en papel, prueba del trackpad, placa física y validación directa en Linux y Windows. Sin cambios en PCB, microelectrónica, la app instalada ni GitHub. La firma local no autoriza distribución: quedan 15 expedientes de atribución.

**Revisión local del 18 de diciembre de 2026, compilación 11.** Esquemáticos e instrumentos en macOS con Apple Silicon. Se trabajó sobre las modificaciones locales posteriores a la compilación 10. Qt sigue siendo la referencia para las comparaciones. Esta compilación utiliza Rust y no carga Qt. No se modificaron los editores de PCB ni microelectrónica.

## Inicio y edición · estado en la 35

| Referencia de Qt | Estado | Comparación con Rust |
| --- | --- | --- |
| `StartPage`, `Diagram` | Disponible | Tres espacios, proyectos recientes, apertura, ajustes y las dos rutas enlazadas. La ruta de RTL abre un esquema detenido y añade el acceso al panel de cosimulación. El alcance del motor figura en la fila de la ventana principal. En macOS se pueden leer los recientes de Qt hasta que Rust tenga historial propio. [Inicio](src/home.rs). |
| `MainWindow` | Parcial | Menús nativos, PDF, VCD, importación SPICE con bibliotecas relativas, RTL y puente local de Torii con pruebas de transporte y edición. Falta verificar la integración con la aplicación Torii externa y ampliar la cosimulación de transitorios mixtos con firmware. [Puente](src/torii.rs). |
| `WorkspaceTabs` | Disponible | Dentro de un .csin se abre la última hoja y se pueden seleccionar, reordenar, crear, renombrar y cerrar hojas, salvo la última restante. Se mantienen el encuadre y la identidad de los instrumentos. Al salir de la hoja se guardan los ajustes válidos de instrumentos y se bloquea el cambio ante un valor inválido. La gestión conjunta de documentos de otros espacios queda fuera de esta fila. [Pestañas](src/tabs.rs) · [Pruebas](src/tests.rs). |
| `CanvasView`, `CircuitView` | Disponible | Selección, alineación, edición, cableado y arrastre en vivo. Gestos nativos de macOS y ajuste de escala. Confirmación de uso del trackpad. [Lienzo](src/board.rs). |
| `SettingsDialog` | Parcial | Preferencias, temas, instalación local y bibliotecas declarativas para pasivos. Los complementos Python arbitrarios requieren un entorno externo. [Preferencias](src/preferences.rs). |
| `ComponentPickerDialog` | Disponible | Selector por categoría, búsqueda y vista previa del símbolo. El tamaño de la vista y el aspecto de las listas difieren. |
| `TL082UnitDialog` | Disponible | Al colocar se elige la unidad A o B con sus pines. Se conserva la unidad en el archivo. |
| `ComponentDialog` | Disponible | Borrador con Aceptar y Cancelar; transformadores (incluida toma central), relés, terminales de 555, puertas/MUX, LED, sondas y las 16 teclas de la matriz. El modal muestra el identificador de modelos fijos y la temperatura en °C de los modelos que usan ese parámetro. Para una fuente VAC antigua sin `ac_mode`, el modal, el inspector y el motor coinciden en RMS. Los puentes ADC y DAC permiten editar resolución, Vref, nodo analógico y reloj. El comparador utiliza IN+ e IN−. Se prueban validación, borrador y conversión. [Formularios](src/panels/component.rs) · [Modelos ideales](src/logic/converters.rs). |
| `SIValueEdit` | Disponible | Admite valores con prefijos, por ejemplo 10k y 1n. El control numérico tiene aspecto y manejo de teclado diferentes. |
| `KeyCaptureEdit` | Disponible | Captura letras, números, caracteres y Space para los interruptores y las 16 asignaciones del teclado matricial; Escape cancela y se puede borrar una tecla. Las pruebas cubren ventana incorrecta, pérdida de foco, captura sin contacto, pulsación y liberación, y guardado/reapertura. No se probaron todas las distribuciones de teclado físicas. [Enlace a contactos y pruebas](src/keypad.rs). |
| `SensorControl` | Disponible | Estímulo manual, perfiles de tiempo, retardo y autocalentamiento según el modelo. En Propiedades, Qt y Rust ajustan el mínimo dependiente para LDR, FSR y PTC. El documento conserva sondas y no cambia antes de aceptar; el cambio se puede deshacer. PT100, PT1000 y dos NTC conservan °C al guardar y resuelven correctamente a −20 °C y 0 °C. Esto es simulación, no calibración física. [Campos](src/panels/sensor.rs) · [Pruebas de edición y simulación](src/tests.rs). |
| `PortEditDialog`, `SubcircuitAppearanceDialog` | Disponible | Puertos con nombre y dirección, etiquetas, nombre visible, colores y lado de cada pin. Los cambios de posición conservan las conexiones de los extremos. Los colores usan texto hexadecimal y muestra de color. Se pueden crear, importar y colocar bloques de la biblioteca. La importación de .sub.json valida nombres, puertos, dependencias y redes antes de guardar sin sobrescribir. [Biblioteca](src/project.rs). |
| `TitleBlockDialog` | Disponible | Seis campos de hasta 80 unidades UTF-16, doble clic en el cajetín, ancho de borde y tamaño de papel. Respeta visibilidad, deshacer y conservación al reabrir. Importa PNG, JPG y JPEG, guarda el logo como PNG compatible con `.csin` y permite color o monocromo. Se probó en macOS; límite de 4 096 × 4 096 píxeles y 16 MiB. Véase `MainWindow` para el alcance de la impresión. [Editor](src/dialogs/mod.rs) · [Carga y pruebas](src/logo.rs). |

## Instrumentos y análisis · estado en la 35

| Referencia de Qt | Estado | Comparación con Rust |
| --- | --- | --- |
| `FunctionGeneratorDialog`, `_WaveformPreview` | Disponible | Forma, frecuencia en Hz/kHz/MHz, amplitud de pico, continua, ciclo útil y fase. Vista previa de un periodo en reposo. En transitorio se muestra la tensión calculada entre terminales. Los ajustes válidos se actualizan en vivo. Cambian el estilo y los controles numéricos. |
| `MultimeterDialog` | Disponible | Ventana compacta con selección V/A/Ω y CC/CA. Se cotejaron 27 lecturas con Qt. Hay pruebas de media temporal, componente alterna eficaz, redes sin alimentación, rechazo de fuentes, puente de Wheatstone y contactos SPDT, SPDT de tres posiciones y DPDT. [Cálculo](src/sim.rs) · [Pruebas](src/tests.rs). |
| `OscilloscopeDialog`, `_Screen` | Disponible | Dos canales, controles laterales, pausa independiente, borrado, cursores, disparo e historial. Con el canal apagado se inhabilitan sus controles. En Auto desde 100 ms/div se usa Roll sin ajustes de disparo. Se compararon las escalas, las medidas, el disparo y las señales visibles de tres ondas y de un puerto virtual. Se probó la retención de extremos en capturas de 12 001 muestras. Persisten diferencias de rotulación, botones y tipografía. [Adquisición](src/acquisition.rs) · [Panel](src/panels/scope.rs). |
| `_show_fourier` | Disponible | Canal, fundamental y número de armónicos, tabla de valores eficaces y fases, continua, THD y CSV. Se usa la captura visible al abrir el análisis. |
| `_show_uart` | Disponible | Umbral, velocidad, bits, paridad, parada e inversión. Tabla de decodificación y CSV sobre las muestras capturadas. |
| `_show_serial_bus` | Disponible | Decodificación I²C o SPI de dos canales, selección del reloj, umbral y parámetros SPI. El otro canal aporta los datos. |
| `SpiCaptureDialog` | Disponible | SCK, MOSI, MISO y CS en cuatro redes distintas. Iniciar y detener captura, decodificar y exportar CSV. Se conservan hasta 65 536 muestras sincronizadas sin duplicar bloques solapados. Se muestra dentro del osciloscopio. |
| `HardwareSourceDialog` | Parcial | Ventana de fuente por instrumento, configuración serie, calibración y dispositivo de prueba. Se verificaron la recuperación tras fallos, la confirmación para reconectar, el descarte de tramas truncadas y una adquisición nueva en puerto virtual. Pendientes permisos, latencia, calibración y reconexión con equipo real. [Adquisición serie](src/panels/hardware/stream.rs). |
| `SerialMonitor` | Parcial | Eco UART y GPIO con firmware AVR y Pico emulado. Los auxiliares son opcionales y externos. Quedan pruebas de placas físicas y compatibilidad completa con MicroPython. [Monitor](src/dialogs/serial.rs). |
| `BodeDialog` | Disponible | Barrido, ganancia, fase, cruces de −3 dB, cursores, zoom, paneo, ejes, PNG, SVG, PDF y CSV. Verificado con filtros y modelos documentados. [Gráfica](src/dialogs/sweep.rs). |
| `DCSweepDialog` | Disponible | Barrido ascendente o descendente de una fuente de corriente o tensión, nodo de observación, tabla, cancelación y exportación CSV. Cambia el formato de las celdas. |
| `CircuitAnalyzerDialog`, `AutoBuildCircuitDialog` | Disponible | Edición 0/1/X, tabla paginada, Karnaugh, expresiones SOP y POS y generación de puertas. Coinciden las 256 tablas de tres entradas, ocho mapas y agrupaciones de una a cuatro entradas y dos casos de siete y ocho entradas con Qt. Rust admite 10 entradas, 16 salidas y mapas hasta seis entradas. El cálculo tiene un presupuesto y avisa si la cubierta equivalente podría no ser mínima. [Editor](src/dialogs/analyzer.rs) · [Síntesis](src/dialogs/analyzer/synthesis.rs). |
| `PowerTriangleDialog`, `_PowerTriangleCanvas` | Disponible | Resultados → Ver triángulo de potencias o Herramientas. Instantánea fasorial de la hoja actual sin detener la simulación ni exigir un análisis previo; P, Q, S y factor de desplazamiento por fuente. En CA senoidal lineal se muestra corrección en paralelo a la tensión real, además del valor normalizado a 1 V eficaz. Si las fuentes tienen distintas frecuencias o hay distorsión, no se presenta como FP verdadero. |
| `ResistorCalcDialog`, `ResistorWidget` | Disponible | Cálculo y vista previa de 3 a 6 bandas, tolerancia, intervalo y coeficiente térmico. El dibujo de la resistencia y los selectores de color difieren. |

## Recuento histórico de la compilación 11

De los **27 flujos de esquemático e instrumentos, 21 están disponibles y 6 parciales**. Inicio y edición reúne 10 disponibles y 3 parciales. Instrumentos reúne 11 disponibles y 3 parciales. Los cinco que pasan a disponibles son el inicio, las pestañas de hoja, el multímetro, el osciloscopio de software y el analizador digital. Se evalúa el uso dentro del esquemático. La equivalencia visual exacta sigue abierta. El inventario global suma 41 flujos con 21 disponibles, 12 parciales y 8 pendientes.

1. **Software.** Faltan integraciones de la ventana principal, complementos externos, soporte de placas completas y MicroPython, modelos y controles de Bode. Hay diferencias en iconos, márgenes, estilos de botones y presentación del monitor serie.
2. **Comprobación física.** Faltan gestos reales de trackpad, impresión en papel y adquisición con una fuente calibrada y una placa serie. Las pruebas con puertos virtuales y el emulador AVR se contabilizan por separado.
3. **Otros espacios.** PCB y microelectrónica mantienen su evaluación anterior.

## Evidencia local de la compilación 11

[Comparación de 15 vistas](../dist/rust-preview/prueba-local-11/Comparacion.html) a partir de capturas de PyQt6 fuera de pantalla y de Rust en macOS. La aplicación instalada se verificó con su firma local y con el mismo hash del ejecutable usado para las capturas.

Pasaron [204 pruebas ordinarias](../dist/rust-preview/prueba-local-11/ev/test.log), [tres con AVR emulado](../dist/rust-preview/prueba-local-11/ev/avr.log) y [una gráfica en Metal](../dist/rust-preview/prueba-local-11/ev/metal.log). En la [suite Python](../dist/rust-preview/prueba-local-11/ev/python.log) pasaron 614 con Icarus Verilog y Verilator en la ruta de búsqueda. Se omitió una prueba opcional de microelectrónica con PSP103. La [comparación directa con Qt](../dist/rust-preview/prueba-local-11/ev/qt.log) incluye 145 componentes, 640 pares de muestras de puerto virtual y los instrumentos descritos arriba. Se verificaron [el osciloscopio en vivo](../dist/rust-preview/prueba-local-11/ev/scope-live.png) y [un PDF de dos hojas](../dist/rust-preview/prueba-local-11/ev/hojas.pdf). La distribución pública mantiene 15 revisiones de atribución pendientes.

## Evidencia local de la compilación 10

Se ejecutaron las [190 pruebas ordinarias de Rust](../dist/rust-preview/prueba-local-10/evidencia/test.log), [tres con AVR emulado](../dist/rust-preview/prueba-local-10/evidencia/avr.log) y [una con Metal](../dist/rust-preview/prueba-local-10/evidencia/metal.log). Las cuatro optativas se ejecutan aparte. La suite Python registró 610 aprobadas y 5 omitidas. Se probaron seis flujos de interfaz en Tiny-Skia y Metal. La [comparación con Qt](../dist/rust-preview/prueba-local-10/evidencia/qt.log) abarca, entre otros casos, 145 inserciones, 400 puntos por filtro activo y 640 pares de muestras por puerto virtual.

La aplicación instalada produjo una [captura en vivo](../dist/rust-preview/prueba-local-10/evidencia/xsc1.png) y un [PDF de dos hojas](../dist/rust-preview/prueba-local-10/evidencia/installed.pdf). La [prueba gráfica de Bode](src/dialogs/render_tests.rs) verifica píxeles de ambas curvas en las dos polaridades. Los archivos de evidencia en `dist` son locales. La distribución pública sigue pendiente de 15 revisiones de atribución.

## Evidencia histórica hasta la candidata 9

**Base anterior.** La [comparación de 15 vistas Qt y 15 Rust](../dist/rust-preview/archivo-qa-pruebas-1-7/prueba-local/Comparacion.html) es un artefacto local: ventana principal de 1260 × 790 puntos (Qt 1× fuera de pantalla, Rust Retina 2×). Registró diferencias en ajustes, encuadre, monitor serie y ventana de hardware; no certifica igualdad visual. Aquella referencia Qt tuvo 607 pruebas aprobadas, 0 fallos y 5 omitidas. En la [vista previa #8](../dist/rust-preview/archivo-qa-prueba-8/prueba-local-8/Comparacion.html), antes de estos flujos, [pasaron 156 pruebas Rust](../dist/rust-preview/archivo-qa-prueba-8/prueba-local-8/evidencia/tests.log) y se omitió una optativa; el [eco simavr pasó aparte](../dist/rust-preview/archivo-qa-prueba-8/prueba-local-8/evidencia/uart.log). Ninguna vista previa anterior se sobreescribió.

**Evidencia de la candidata #9, sin abrir ventanas al usuario.** La [suite optimizada local](../dist/rust-preview/prueba-local-9/evidencia/tests.log) aprobó 178 pruebas Rust, con 0 fallos y 1 optativa omitida; el [eco UART optativo](../dist/rust-preview/prueba-local-9/evidencia/uart.log) pasó por separado (1/1). Seis flujos de interfaz sin ventana (analizador, Bode, cajetín JPEG, teclado, sensores y VCD) pasaron tanto en [Metal](../dist/rust-preview/prueba-local-9/evidencia/final-metal.log) como en [Tiny-Skia](../dist/rust-preview/prueba-local-9/evidencia/final-tiny.log). La [comparación local](../dist/rust-preview/prueba-local-9/Comparacion.html) incluye capturas y los PDF de prueba. El archivo de evidencias no se distribuye con el repositorio; no se autoriza distribuir el binario mientras el control de licencias siga bloqueado por revisión de atribuciones.

| Prueba | Resultado observado | Lo que no demuestra |
| --- | --- | --- |
| Lienzo y símbolos | Qt y Rust eligieron el mismo pin prioritario, conservaron un punto fuera de rejilla y distinguieron unión, seis extremos libres y pines resaltados. La selección rectangular y el desplazamiento se prueban por rutas de eventos aparte. El binario #8 comparó la orientación de los signos DC en cuatro giros y ambas inversiones; frecuencia de CA a 60 Hz, 1 kHz y 10 kHz no cambia la leyenda del símbolo. [Lienzo](src/board.rs) · [Prueba #8](../dist/rust-preview/archivo-qa-prueba-8/prueba-local-8/evidencia/verified-preview8-pixels.json). | No se usó físicamente el trackpad ni se certificó el aspecto de todos los símbolos. |
| Formularios, teclas y contactos | En Qt y Rust, 120 V / 12 V de extremo a extremo y 250 mA conservan relación 10 y 0,25 A incluso con toma central. Se mantienen los nodos del 555 y los límites de relé. Teclado: seis pruebas Rust y tres de Qt recorren geometría/pines, persistencia, foco/ventana, pulsación y liberación. El motor resuelve el cambio de contacto en un circuito DC simulado sin escribir un estado pulsado en `.csin`. [Formularios](src/panels/component.rs) · [Teclado](src/keypad.rs). | La corriente nominal almacenada no es protección contra sobrecarga; el teclado real se prueba por separado. |
| Sensores y fuente VAC | En el árbol integrado pasaron nueve pruebas dirigidas de sensores/propiedades. Se contrastó en Qt cómo elevar, bajar y teclear el mínimo de las calibraciones de LDR/FSR/PTC. Ocho pares de resistencia/tensión de PT100, PT1000 y dos NTC a −20 °C y 0 °C coincidieron con el divisor de Qt; sobreviven el guardado/reapertura. Se mantienen los errores de una resistencia común de 0 Ω o negativa. VAC sin `ac_mode` en RMS, con `peak` explícito en pico. [Calibración](src/panels/sensor.rs) · [Mediciones](src/tests.rs). | No comprueba una LDR, termistor ni termorresistencia físicos. |
| Pestañas, cajetín y PDF | Cambios de índice, aislamiento de instrumentos homónimos y vista por hoja probados. Los JPEG se conservan al reabrir como PNG; se verifica color/monocromo y rechazo de datos truncados o de dimensiones excesivas. Se verificaron con PDFKit dos PDF de dos hojas, con A4 o A3 al inicio: dibujo vectorial, texto seleccionable y tamaño de la primera hoja usado para ambas (como en Qt). El logo, como en el documento, es una imagen. [Pestañas](src/tabs.rs) · [Logo](src/logo.rs) · [PDF](src/print_doc.rs). | No abarca gestión de pestañas de otros espacios ni apertura del diálogo de impresión, controladores o impresora física. |
| Ajustes, SPICE y VCD | Tres pruebas SPICE aprobaron: un divisor conserva 5 V en la ida y vuelta; los modelos de diodo ensayados conservan parámetros, incluido `.MODEL D` con valores predeterminados, y se señalan instrucciones no soportadas. El visor VCD importa una traza local y muestra transiciones paginadas por señal. La prueba coincidió con Qt en tres señales, alias, bus `1X0Z` y escala de 10 ns, y usó Siguiente sin modificar el circuito ni el archivo. [Preferencias](src/preferences.rs) · [SPICE](src/spice_exchange.rs) · [VCD](src/dialogs/vcd.rs). | Abrir una traza no es compilar ni simular VHDL/Verilog ni cargar complementos. |
| Osciloscopio y Bode | La prueba anterior comparó muestras del osciloscopio y puerto virtual. Pasaron cinco pruebas Rust de Bode y se contrastaron 101 frecuencias por caso en Qt: diodo, BJT, MOS3 y V(GND)−V(salida) con carga excluida. Frecuencia, ganancia, fase y ruido de entrada/salida y figura de ruido coincidieron dentro de las tolerancias. [Osciloscopio](src/panels/scope.rs) · [Barrido](src/sim/sweep.rs). | No abarca hardware ni todos los modelos externos de SPICE ni todos los gestos en la gráfica. |
| Analizador lógico | Las 256 funciones de tres entradas conservaron 512 expresiones Qt SOP/POS. El Qt original también contrastó 128 y 256 filas para 7 y 8 entradas. Nueve pruebas Rust del analizador incluyen 10 entradas, edición de la fila 1 024 y la salida 16, generación de circuitos y equivalencia de las 1 024 filas definidas al agotar el presupuesto de simplificación. El ensayo de interfaz sin ventana recorrió las páginas y verificó 1 024 resultados del esquema NAND generado. [Editor](src/dialogs/analyzer.rs) · [Síntesis](src/dialogs/analyzer/synthesis.rs). | No garantiza cubiertas mínimas para funciones arbitrarias ni la apariencia exacta de todas las agrupaciones. |

Para repetir una familia de pruebas desde la raíz: `CARGO_INCREMENTAL=0 cargo test --offline --locked --manifest-path desktop/Cargo.toml <filtro>`. Filtros: `board::feedback_tests`, `panels::component::tests`, `panels::sensor::parity_tests`, `packaged_thermal_resistors`, `keypad::`, `print_doc::`, `logo::`, `dialogs::vcd::`, `analyzer` y `bode`. Para exportación PDF sin interfaz en macOS: `nodalab-desktop --schematic-pdf copia.csin prueba.pdf`. El código Qt/Python se usa como referencia de desarrollo independiente del binario Rust.

## Placa de circuito impreso

| Referencia de Qt | Estado | Comparación con Rust |
| --- | --- | --- |
| `PcbEditorWidget`, `PcbView` | Disponible | Edición, capas, desplazamiento interactivo de pistas y vías, trazado multicapa, escape BGA, microvías láser, DRC, deshacer y exportar. La búsqueda es acotada y puede dejar redes sin ruta. [Guía](README.md#herramientas-de-pcb). |
| `edit_properties` | Disponible | Clic derecho sobre una huella para editar encapsulado, posición, ángulo, cara y valor. Revisión de contactos y deshacer desde la 32. Las pistas no se rerutean automáticamente. |
| `SilkDialog` | Disponible | [Importador de imágenes](src/physical/artwork.rs) para PNG, JPEG y BMP. Ancho, tamaño de celda, umbral, inversión, cara, vista previa y colocación centrada o manual. Máximo de 1024 celdas por eje y 150 000 rectángulos. |
| `edit_model_3d`, `PcbPreview`, `PcbPreviewDialog` | Disponible | Se asocian modelos STEP/STP, se editan posición y rotación y se guardan las mallas en KPCB. El [visor](src/physical/viewer3d.rs) presenta ambas caras, serigrafías y zonas recortadas. Se puede aislar cada capa. El [importador](../native/step_splines.rs) admite también superficies libres con nudos sujetos y pesos racionales. Ver [límites](README.md#visor-3d). |
| Texto de serigrafía | Disponible | Crear, editar, arrastrar, borrar, deshacer y reabrir con posición, tamaño, ángulo y cara conservados. |
| Exportar lista de materiales y ensamblaje STEP | Disponible | CSV y STEP mecánico verificados en el mismo proyecto temporal; no equivalen a un paquete de fabricación. |
| Exportar Gerber y Excellon | Disponible | ZIP por capas, perforaciones según metalizado y tramo, serigrafía, máscara y pasta. También hay salidas ODB++, CNC, DXF e IPC-D-356A. Probado con ejemplos digitales. |
| `_copper_print_options` | Disponible | PDF de cobre, espejo horizontal, contorno y panel de impresión en macOS. Sin prueba de impresora física. |
| `edit_net_rules` | Disponible | [Mínimos globales y por red](src/physical/rules.rs) para separación, ancho y taladro. Margen de borde global y verificación específica de microvías. |
| `edit_stackup` | Disponible | Apilado físico de 2 a 16 capas, materiales, espesor, permitividad, conservación de tramos de vías y ruteo en capas internas. |
| `_zone_settings` | Disponible | Vértices por coordenadas, red, capa, prioridad, separación, alivio térmico, exclusiones y eliminación de islas. Se visualiza el relleno 2D. Queda la edición gráfica de vértices. |
| `PcbImpedanceDialog` | Disponible | Estimación de impedancia individual y diferencial con los planos del apilado actual. Advierte sobre permitividad desconocida, asimetría y límites de aplicación. |
| `tune_selected` | Disponible | Longitud objetivo, amplitud máxima y validación de candidatos sin perder contactos. Selección automática de segmento. |
| `choose_output_connector` | Disponible | Seis encapsulados, coordenadas, asignación de redes, referencia automática y deshacer. |

## Microelectrónica e intercambio

| Referencia de Qt | Estado | Comparación con Rust |
| --- | --- | --- |
| `SiliconWorkspace`, `Canvas`, `MaskCanvas` | Disponible | Edición y selección individual y múltiple GDSII con transformaciones de grupo e historial, polígonos, trazos, terminales, celdas e instancias, transformaciones, historial entre celdas y rutas Metal1–5 por nombre. Ver [editor](src/physical/mask_editor.rs) y [enrutado](src/physical/mask_route.rs). |
| `dimensions`, `mos` | Disponible | W, L, dedos, cuadrícula y contactos S/G/D/B para geometrías reconocidas. Reparación reversible del implante pSD antiguo en celdas generadas por NODALAB con DBU de 1 nm. [Implementación y prueba](src/physical/layout.rs). |
| `DiagnosticLog` | Disponible | Comprobación local, DRC básico externo en vivo, cuatro decks a petición, lectura de informes, navegación por gravedad y exportación del registro. Para celdas repetidas se localiza una instancia. Ver [diagnósticos](src/physical/verification.rs). |
| `reference_dialog` | Disponible | Referencia editable por celda, carga CDL y plantilla de inversor. Se comprobó LVS con las dimensiones del ejemplo y con un ancho alterado. DRC, LVS y extracción de proceso requieren herramientas externas. Ver [guía](../docs/rtl-asic.md#diseño-interactivo-en-microelectrónica). |
| `Preview`, `Plot` | Disponible | Transitorio, gráfica y CSV para la última extracción, una red plana de archivo o la demostración local. El [modelo CMOS](../native/mask/cmos.rs) es genérico y no ofrece caracterización de fábrica. [Visor](src/physical/pex.rs). |
| `ExchangeDialog`, `EdaJobDialog`, `RtlSchematicDialog` | Disponible | [Flujo EDA](src/physical/eda/mod.rs) para jerarquía GDSII, trazas VCD y seguimiento de cinco tipos de trabajo. [Cosimulación RTL](src/dialogs/rtl.rs) sobre el esquema con puertos, muestras, voltajes y flancos. Las herramientas externas se instalan por separado. Consulta la [guía](../docs/rtl-asic.md#flujo-eda-en-el-escritorio-rust). |

## Cómo comprobar la comparación

1. Ejecuta `python3 scripts/check_desktop_parity.py`. Recorre `main.py` y `nodalab/ui` buscando clases de interfaz y diálogos creados en funciones. Comprueba que cada nombre figure aquí. Esta prueba detecta omisiones del inventario. La equivalencia visual y de comportamiento requiere pruebas aparte.
2. Abre `examples/light-divider.csin` con la simulación detenida. Edita R1, modifica los lux de R2 y coloca una sonda por terminal desde el menú contextual. Prueba deshacer, rehacer y guardar una copia.
3. Abre `examples/active-filters.csin`. Con el esquema a pantalla completa, abre LED1 y cancela. Abre FGEN1 y XSC1. El esquema debe seguir a la vista sin agruparse en pestañas. Pulsa Simular en el esquema y compara frecuencia, amplitud y tiempo por división. Cambia FGEN1 sin detener la simulación y observa el reloj de XSC1. Prueba pausa y cursores. Comprueba que Fourier mantiene la captura hasta cerrar el análisis.
4. Abre la misma placa y el mismo GDSII en ambos editores. Compara redes, pistas, serigrafía, celda, capas y dimensiones. Guarda en copias. Ejecuta `python scripts/check_rust_interop.py` como explica el [manual](README.md#validación).
5. Verifica por separado los gestos físicos, los distintos tamaños de pantalla y los accesos rápidos en macOS. Las capturas de referencia no cubren esas interacciones.
6. Con el esquema detenido, abre **Hardware…** en XSC1. Elige **Dispositivo de prueba** a 1 kHz y 50 kS/s, comprueba los dos canales y pulsa **Desconectar**. Vuelve a conectar con una placa que envíe el [protocolo de NODALAB](../firmware/README.md#binary-protocol). Compara una señal conocida con el mismo ajuste de tiempo, voltaje y disparo en ambas aplicaciones, una cada vez. Comprueba la pérdida del enlace y la reapertura del puerto tras cerrar el instrumento.
7. En **Herramientas → Bode**, usa el ejemplo de filtros activos. Selecciona FGEN1 y la red de salida de U1A. Repite con FGEN2 y U2B. La prueba de interoperabilidad ejecuta el diálogo de PyQt6 con esos mismos canales y compara las dos curvas complejas con Rust.
8. Abre el ejemplo de factor de potencia y pulsa Ver triángulo de potencias desde Resultados, sin ejecutar antes el análisis CA. A 60 Hz y 200 V RMS debe dar 5 kW, −8.660 kVAr, 10 kVA y FP 0.500. En modo Auto, objetivo 1, propone un inductor en paralelo de 12.2518 mH. Prueba también los modos inductivo y capacitivo y repite mientras corre Simular.

9. Abre `examples/subcircuit.csin`. Antes de simular, LS1, LS2 y LS3 deben mantener el valor guardado. Simula y conmuta las entradas. Para 111, las salidas Y, X y Z deben indicar 0, 1 y 1. Edita X1, cambia el lado de un pin y deshaz la operación. En `examples/sheets-net-labels.csin` prueba los enlaces entre hojas.
10. Abre **Analizar circuito digital**. Marca 01 y 10 en la salida Y de la tabla de dos entradas. Comprueba las agrupaciones en el mapa de Karnaugh, exporta la imagen y genera una hoja. Comprueba las cuatro combinaciones de A y B, con Y alta solo en 01 y 10. Repite con la opción de usar solo NAND.
