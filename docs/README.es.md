<img src="img/nodalab-banner-es.png" alt="NODALAB · Esquemáticos, simulación de circuitos y diseño PCB" width="100%">

<p align="center">
  <a href="https://github.com/pabdan2003/nodalab/releases/latest"><img src="https://img.shields.io/github/v/release/pabdan2003/nodalab" alt="Última versión publicada"></a>
  <a href="https://github.com/pabdan2003/nodalab/releases"><img src="https://img.shields.io/github/downloads/pabdan2003/nodalab/total" alt="Descargas totales"></a>
  <a href="https://github.com/pabdan2003/nodalab/actions/workflows/rust-desktop.yml"><img src="https://github.com/pabdan2003/nodalab/actions/workflows/rust-desktop.yml/badge.svg?branch=main" alt="Estado de CI"></a>
  <a href="../LICENSE"><img src="https://img.shields.io/github/license/pabdan2003/nodalab" alt="Licencia MIT"></a>
  <a href="../desktop/Cargo.toml"><img src="https://img.shields.io/badge/rust-stable-orange" alt="Rust stable"></a>
</p>

# NODALAB

NODALAB es una aplicación **EDA (automatización del diseño electrónico)** de código abierto para dibujar esquemáticos, simular circuitos analógicos, digitales y de señal mixta, diseñar placas PCB y editar máscaras de circuitos integrados en GDSII.

[Read the English documentation in the project README](../README.md).

El escritorio usa Rust e Iced. Abre un circuito, inicia la simulación en vivo y ajusta un sensor mientras observas el osciloscopio. Desde el mismo espacio de trabajo puedes pasar del esquema a la placa.

### Del circuito al silicio · 1:31

https://github.com/user-attachments/assets/2e9f31d8-7485-4bc8-b21d-0a5dc1eec6ff

[Ver en Full HD](https://github.com/pabdan2003/nodalab/releases/download/v0.1.11/NODALAB-Demo.mp4) · [Subtítulos en inglés](https://github.com/pabdan2003/nodalab/releases/download/v0.1.11/NODALAB-Demo.en.srt)

![Vista giratoria del anillo de 16 LED en NODALAB](img/ring.gif)

**Visor 3D** · Esta placa cuadrada de 84 mm de lado lleva 16 LED, 16 resistencias axiales y una bornera de dos polos. Las 33 huellas tienen modelos STEP importados. El visor muestra la geometría del montaje. El brillo de los LED se simula en el esquemático.

---

## Características

### Motor de simulación

- **Análisis DC** — lineal y no-lineal (Newton-Raphson) con continuación de fuente para circuitos con diodos, LEDs, BJT, MOSFET y op-amps.
- **Análisis AC** — barrido en frecuencia con factorización LU cacheada por punto de frecuencia.
- **Análisis transitorio** — paso adaptativo con control de error LTE para circuitos analógicos lineales y no lineales.
- **Motor digital** — simulación binaria a eventos con retardos de propagación.
- **Señal mixta** — puentes internos acoplan nodos analógicos y digitales compartidos durante la co-simulación.
- **Microcontroladores opcionales** — [RP2040 y cuatro perfiles AVR](microcontroller-simulation.md).

### Esquemáticos y análisis

Alterna entre **Esquema** y **[Protoboard 3D](protoboard.md)** para cablear y simular la misma hoja. Abre [LED con resistencia](../examples/led-dc.csin), pulsa dos orificios libres para añadir un puente y alterna entre 3.3 V y 5 V en el MB102. Guarda el circuito y la disposición del montaje en el mismo archivo `.csin`.

Añade protoboards de **30** o **63** columnas desde el panel derecho. Conecta los bancos con puentes, incluidos los de alimentación y tierra. Usa **×** para retirar un banco vacío. **Quitar** desconecta el MB102. Al volver a **Montar**, selecciona la tensión de cada salida.

La vista 3D carga automáticamente modelos STEP de orificio pasante (THT). Las piezas sin encapsulado directo para protoboard usan adaptadores de referencia. Pulsa **STEP…** para guardar un modelo propio en el esquema. En el trackpad del Mac, desliza dos dedos para mover la vista, pellizca para cambiar el zoom y gira dos dedos para rotar. Consulta la [guía de montaje y exportación STEP](protoboard.md).

![Dos protoboards conectados a la misma fuente MB102](img/protoboard-multi.png)

El tema claro usa un lienzo beige en ambas vistas. Prueba el [555 astable](../examples/555-astable.csin) para ver cómo se coloca el DIP-8 sobre la ranura central.

![555 astable en el protoboard con el tema claro](img/protoboard-555.png)

**Buscar y repetir componentes.** Usa la flecha de la izquierda para contraer el panel. Pulsa la lupa o ⌘F (Ctrl+F en Windows y Linux) para abrirlo y buscar por nombre, modelo o encapsulado. Prueba con `NE555` o `cerámico 0805`. Pulsa Intro para elegir el primer resultado o selecciona otro con un clic.

En la [barra lateral](img/catalogo-claro.png), **Instrumentos** abre el generador, el osciloscopio y el multímetro. **Referencia** reúne tierra, nodos, etiquetas de red y puertos.

**En la hoja** agrupa las piezas por configuración y muestra sus referencias y cantidades. Elige una y haz clic en cada posición donde quieras colocar otra igual. Cada copia recibe una referencia nueva y conserva el valor y el modelo. Esc termina la colocación.

![Búsqueda de capacitores desde el panel izquierdo](img/busqueda-componentes.png)

**Sondas en el lienzo.** En la barra lateral, abre **Sondas**, elige **Voltaje** o **Corriente** y pulsa sobre un terminal o cualquier punto de un cable. La punta se ajusta al conductor sin dividirlo. Esc cancela la colocación. Pulsa **Simular** para ver las lecturas. También puedes añadir y mover sondas durante la simulación.

- Arrastra la punta a otra conexión para cambiar el punto medido. Arrastra el recuadro para mover solo la lectura. Haz clic derecho en el recuadro para quitar la sonda.
- El voltaje se mide respecto a tierra. En un cable, la flecha indica el sentido positivo de la corriente. En un terminal se mide la corriente entrante. En análisis de CA se muestra la magnitud eficaz.
- **N/D** indica que la simulación no permite obtener esa medida. Por ejemplo, la corriente por un camino entre cables ideales en paralelo puede ser indeterminada. En CA, si haría falta sumar corrientes sin información de fase, coloca la sonda en un terminal de la rama.

![Sondas de corriente y voltaje en el divisor de tensión](img/sondas-esquematico.png)

**Comparar sondas en el tiempo.** Abre el [ejemplo RC](../examples/probe-rc.csin) y pulsa **Graficar sondas**. Marca las señales que quieras superponer. Lee el voltaje en el eje izquierdo y la corriente en el derecho. Arrastra el cursor vertical para comparar las lecturas en el mismo instante.

- Para cambiar la duración, escribe por ejemplo `20m` (20 ms) y pulsa **Transitorio**. Usa **+** y **−** para acercar o alejar la vista alrededor del cursor y **Ajustar** para ver todo el intervalo.
- En vivo, **Congelar** mantiene la gráfica y las lecturas de las sondas mientras la simulación continúa. Mover el cursor o cambiar el zoom también congela la vista. Pulsa **Reanudar** para volver a seguir la simulación.
- **CSV** exporta las señales marcadas durante toda la captura, incluso si ampliaste solo un tramo. Las muestras sin lectura quedan vacías.

![Voltajes de entrada y salida y corriente de un circuito RC durante 20 ms](img/graficas-sondas.png)

- Enlaza hojas con etiquetas de red del mismo nombre. Guarda una selección o una hoja completa como subcircuito reutilizable. Comparte las definiciones personalizadas `.sub.json` junto con el proyecto.
- Abre [filtros activos](../examples/active-filters.csin) y elige una fuente y una salida en **Bode**. Para un pasaaltas o pasabanda, mide los cruces de −3 dB respecto a la ganancia máxima e incluye la banda de paso en el barrido.
- Consulta sondas en vivo, exporta muestras a CSV o captura datos por serie con el [protocolo de hardware](../firmware/README.md). El osciloscopio permite analizar el espectro y decodificar UART, I²C y SPI.
- Edita tablas de verdad y mapas de Karnaugh y genera un esquema de compuertas. Prueba los ADC y DAC ideales de 1 a 24 bits en circuitos mixtos.

### Microelectrónica

**Celdas reutilizables.** En **Geometría → Instancia…** elige una puerta CMOS (**NOT**, **AND2**, **OR2**, **XOR2**, **XNOR2**, **NAND2** o **NOR2**) y pulsa en el lienzo. La primera colocación añade la definición al GDSII. Para repetirla, selecciona su nombre en **Instancia…**. Para modificar todas sus instancias, selecciona una, pulsa **Abrir celda** y vuelve a **TOP** con el selector de celda. [Abrir el ejemplo con cuatro instancias](../examples/asic/mask-cells/CMOS-cells.gds).

- **Crear**. Selecciona los polígonos, terminales e instancias que forman el bloque y pulsa **Celda desde selección…**. Dale un nombre único de hasta 32 caracteres. La selección queda sustituida en su sitio por una instancia. El botón **+** permite empezar con una celda vacía.
- **Reutilizar en otro diseño**. Guarda el GDSII y, desde el diseño de destino, pulsa **Importar GDS…**. Elige la celda y pulsa en el lienzo. La copia incluye sus dependencias, añade sufijos a nombres repetidos y queda independiente del archivo original. Esc cancela antes de colocar. Deshacer revierte toda la inserción.
- **Compatibilidad**. Los archivos deben usar la misma unidad de base de datos (DBU). La copia admite referencias individuales sin escala. Rechaza matrices, propiedades de elementos y texto con formato especial. Las plantillas CMOS requieren 1 nm por DBU.

Cablea A y B en Metal2 e Y, VDD y VSS en Metal1. NOT solo tiene la entrada A. Para comprobar una puerta, abre la celda y usa **Verificación → Referencia LVS… → Plantilla CMOS** antes de editarla.

Usa las versiones compactas para integrar circuitos. Las variantes **_FILL** añaden una zona de relleno para verificar la densidad de cada puerta aislada. Consulta los [ejemplos GDSII y CDL de SG13G2](../examples/asic/mask-cells/sg13g2/). Verifica de nuevo el diseño completo tras colocar, conectar y rellenar las celdas.

**Prueba el inversor CMOS.** Abre **Microelectrónica → Verificación → Inversor CMOS genérico → Simular**. Con **Simular PEX…** puedes cargar una red plana RC o CMOS previamente extraída. El modelo de nivel 1 de NODALAB tiene licencia MIT y funciona sin conexión. Los parámetros son ilustrativos. La extracción desde GDS y la caracterización del proceso requieren datos y herramientas aparte. Consulta [la guía de simulación](../desktop/README.md#simulación-cmos).

En **Seleccionar** arrastra sobre el fondo para seleccionar un grupo y usa Mayús + clic para añadir o quitar elementos. Desplaza el lienzo con dos dedos en macOS o con el botón derecho. **Flujo EDA…** abre la jerarquía GDSII, las trazas VCD, el avance RTL y el [seguimiento de trabajos](rtl-asic.md#flujo-eda-en-el-escritorio-rust). Las herramientas externas se instalan por separado.

En Rust puedes editar instancias GDSII, enrutar terminales por nombre en Metal1–5 y localizar errores en el lienzo. Con SG13G2 instalado puedes cargar la referencia LVS, ejecutar DRC, LVS y PEX y simular la extracción. Consulta el [flujo y sus requisitos](rtl-asic.md#diseño-interactivo-en-microelectrónica).

Abre **Microelectrónica** con ⌘⇧I en macOS o Ctrl+Mayús+I en otros sistemas. Elige **Material · Ge**, selecciona **1 nm** y pulsa **Ampliar a la cuadrícula**. Dibuja un rectángulo o una pista y guarda el archivo GDSII. El cursor muestra las coordenadas y el desplazamiento en nanómetros. Los diseños nuevos usan una unidad de 1 nm y los importados conservan su resolución original.

Las 14 capas de materiales incluyen Si, Ge, SiGe, GaAs, GaN, SiC, InP, dieléctricos y conductores. Los números de capa identifican el material en el dibujo. La simulación física y las reglas de fabricación requieren modelos de proceso específicos. La [guía de RTL y ASIC](rtl-asic.md) explica la jerarquía de celdas, la colocación de MOS, las comprobaciones en vivo y la verificación externa para SG13G2.

### Componentes disponibles desde el editor

La biblioteca incluye una resistencia sensible a la fuerza, un PTC de conmutación y un shunt de corriente. Busca por referencia, voltaje o huella dentro de una categoría. Prueba con `Zener 15 DO-41` para elegir el 1N4744A. Al pasar el cursor por un resultado verás sus encapsulados. Consulta los [modelos y patillajes](component-library.md).

| Categoría | Componentes |
|---|---|
| Pasivos | Resistor, Potenciómetro, Capacitor, Inductor, Impedancia genérica |
| Fuentes | Voltaje DC, Voltaje AC, Corriente, Generador de funciones |
| Semiconductores | Diodo, LED (Vf por color), BJT NPN/PNP, MOSFET N/P, Op-Amp ideal, TL082 dual |
| Referencias | 1N4001–1N4007, 34 Zener de 3,3 a 75 V, grupos de ganancia BC846–848 y BC856–858, reguladores 78xx y 7912 |
| Sensores | LDR, NTC, PTC lineal, galga extensométrica, PT100, PT1000, LM35, TMP36, TMP37 |
| Conversores | Transformadores ideales y con toma central, puente rectificador |
| Digital | AND, OR, NOT, NAND, NOR, XOR, DFF, JKFF, TFF, SRFF, contador binario, MUX 2:1, NE555, estado lógico y reloj |
| Señal mixta | Puentes CMOS, comparador, ADC y DAC |

### Sensores dinámicos

Abre [iluminación cíclica](../examples/light-cycle.csin) o el [PTC con autocalentamiento](../examples/thermal-ptc.csin) e inicia la simulación. Haz doble clic en R2 para cambiar el estímulo, el retardo, el objetivo o la constante de tiempo. El panel en vivo muestra el estado del sensor, la resistencia y la potencia disipada. El NTC configurable, los dos PTC y el shunt admiten autocalentamiento. Los análisis DC y AC y la exportación SPICE básica usan la resistencia inicial. Compara el resultado con el [divisor estático](../examples/light-divider.csin).

### Instrumentos virtuales

- **Multímetro** — lecturas de voltaje DC/AC, corriente y resistencia entre dos pines del esquemático.
- **Osciloscopio** — 2 canales diferenciales, base de tiempo y escala vertical configurables; puede leer el stream serie opcional de hardware.
- **Generador de funciones** — senoidal, cuadrada y triangular con control de amplitud, frecuencia y offset.

### Diseño PCB

En la aplicación nativa, abre **Herramientas → Apilado físico → Flexible** para configurar una [PCB flexible](pcb-flex.md) y definir dobleces y refuerzos. Prueba el [ejemplo de cuatro pistas](../examples/FPC-4.kpcb).

![PCB flexible de cuatro pistas doblada en el visor 3D](img/pcb-flex-3d.png)

Compara la placa plana con el doblez de 90° en la vista 3D de montaje. Configura el recubrimiento, los refuerzos y el radio interior. Las franjas de doblez deben ser paralelas y cruzar la placa de borde a borde. Los componentes permanecen rígidos. La vista muestra la geometría y los archivos de fabricación se mantienen planos.

Importa un mapa BGA desde CSV y realiza el escape con pistas cortas o vías en pad. Configura vías ciegas, enterradas o láser, ejecuta DRC y revisa los archivos Gerber y Excellon antes de fabricar. Inspecciona los modelos STEP importados en el visor 3D.

En **Elementos de placa → Importar imagen de serigrafía…**, abre un PNG, JPEG o BMP. Elige la cara, el ancho en mm y el tamaño de celda. Ajusta el umbral o invierte la tinta hasta ver el diseño deseado. El fondo transparente queda sin tinta. Arrastra la imagen para colocarla y usa las propiedades para girarla o cambiar el tamaño. El archivo `.kpcb` conserva la geometría. Al exportar Gerber revisa `F.SilkS.gbr` o `B.SilkS.gbr`. La cara posterior se refleja automáticamente. Comprueba la separación de los pads y el trazo mínimo de tu fabricante.

Transfiere un esquema `.csin` a una placa `.kpcb`. Asigna huellas, traza pistas, pares diferenciales y vías, comprueba separaciones y redes pendientes y exporta la lista de materiales. La biblioteca incluye 65 definiciones de huellas. Las resistencias, los condensadores y las bobinas incorporan opciones 0402, 0603, 1206, 1210 y 1812. Antes de fabricar, verifica las dimensiones y la numeración de los pads con la ficha del componente exacto.

### Herramientas auxiliares

- **Analizador de circuitos digitales** — tablas de verdad, minimización SOP/POS y construcción automática de un circuito de compuertas.
- **Calculadora de resistencias** — código de colores ↔ valor, serie E12/E24/E96.
- **Triángulo de potencia** — P, Q, S y factor de potencia para análisis AC.
- **Intercambio SPICE** — importa y exporta pasivos, fuentes independientes, diodos y modelos compatibles de BJT y MOSFET. Revisa las advertencias sobre parámetros y expresiones sin soporte.

## Descargas

Elige el paquete de tu plataforma en [GitHub Releases](https://github.com/pabdan2003/nodalab/releases/latest). Esta guía describe el código fuente. Las placas flexibles y las celdas CMOS reutilizables pueden ser posteriores a los paquetes publicados.

## Uso rápido

Con Rust estable actualizado y Cargo, ejecuta desde la raíz del repositorio.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml -- --es examples/light-divider.csin
```

Pulsa **Simular** para empezar. Haz doble clic en un instrumento para abrir sus controles. Usa **W** para cablear, **R** para girar y **F** para encuadrar el diseño.

## Ejemplos

Abre cualquier proyecto de [`examples/`](../examples/) con **Archivo → Abrir**.
Son circuitos funcionales, pequeños y pensados para aprender el editor y
comprobar una versión nueva.

| Área | Proyectos |
| --- | --- |
| Analógica | LED DC, regulador de intensidad LED, polarización fija BJT, filtros activos, transformador, factor de potencia |
| Digital | Compuertas lógicas, contador binario, MUX con reloj, 555 astable |
| Editor e instrumentos | [Gráfica de sondas RC](../examples/probe-rc.csin), multímetro DC, hojas con etiquetas de red, subcircuito reutilizable |
| PCB flexible | [FPC-4](../examples/FPC-4.kpcb) con doblez de 90° |

### De la luz incidente a la lectura del multímetro

![Divisor de 5 V con fotoresistencia, cuatro sondas y multímetro](img/light-lab.png)

Abre el [divisor de luz](../examples/light-divider.csin), inicia la simulación y selecciona **R2**. Mueve el deslizador del **10 % al 100 %**. En este ejemplo, el 100 % equivale a 100 lx. Al pasar de 10 a 100 lx, el multímetro baja de unos 2,50 V a 0,83 V. Puedes definir tu propia escala o escribir los lux directamente. Una LDR nueva usa 1000 lx como referencia del 100 %.

Selecciona un sensor de temperatura, un sensor de fuerza o una galga para introducir °C, N o µε. Con el autocalentamiento activo, ajustas la temperatura ambiente y el modelo calcula cuánto se calienta el componente por la potencia disipada. Al mover el control tomas el mando de un perfil programado. Desmarca **Control manual** para reanudarlo. Los valores introducidos son condiciones de simulación. Para conocer la luz o la temperatura de un entorno real necesitas medirlas.

Haz clic derecho en el componente y elige **Sondas → Voltaje** o **Corriente entrante al pin**. El voltaje se refiere a tierra. La corriente es positiva cuando entra al pin seleccionado y está disponible en ramas compatibles, entre ellas resistencias y fuentes. Repite la acción para retirar una sonda. El proyecto guarda las ubicaciones y recalcula las lecturas al simular.

### ¿Qué deja pasar un filtro RC?

![Osciloscopio con la onda cuadrada y el voltaje del condensador](img/rc-transient.png)

Una onda cuadrada de 400 Hz (±1,5 V) alimenta una resistencia de 1 kΩ en serie con un condensador de 470 nF. Compara los flancos de la entrada amarilla con el voltaje del condensador en celeste a 1 ms por división. La constante de tiempo es de 470 µs.

## Arquitectura

El [escritorio en Iced](../desktop/src/) gestiona documentos, instrumentos y editores. Enlaza [nodalab_engine](../native/) directamente como biblioteca de Rust. La [guía de arquitectura](architecture.md) describe la simulación, la fabricación de placas y la verificación GDSII. Consulta la [guía del escritorio](../desktop/README.md) para conocer los atajos y configurar el hardware.

## Pruebas y empaquetado

```sh
cargo test --locked --manifest-path desktop/Cargo.toml
cargo test --locked --manifest-path native/Cargo.toml
```

En macOS, `sh scripts/build_rust_macos.sh --check-release` genera la aplicación con Metal y comprueba los avisos de dependencias. El empaquetado usa las herramientas de desarrollo de Apple y Python 3 para recopilar avisos. La aplicación empaquetada funciona sin instalar Python.

## Licencia

El código original de NODALAB se distribuye bajo [MIT](../LICENSE). Consulta los [avisos de terceros](../THIRD_PARTY_NOTICES.es.md) para revisar las licencias de dependencias y el inventario del paquete.
