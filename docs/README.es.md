<img src="img/nodalab-banner-es.png" alt="NODALAB · Esquemáticos, simulación de circuitos y diseño PCB" width="100%">

<p align="center">
  <a href="https://github.com/pabdan2003/nodalab/releases/latest"><img src="https://img.shields.io/github/v/release/pabdan2003/nodalab" alt="Última versión publicada"></a>
  <a href="https://github.com/pabdan2003/nodalab/releases"><img src="https://img.shields.io/github/downloads/pabdan2003/nodalab/total" alt="Descargas totales"></a>
  <a href="https://github.com/pabdan2003/nodalab/actions/workflows/ci.yml"><img src="https://github.com/pabdan2003/nodalab/actions/workflows/ci.yml/badge.svg?branch=main" alt="Estado de CI"></a>
  <a href="../LICENSE"><img src="https://img.shields.io/github/license/pabdan2003/nodalab" alt="Licencia MIT"></a>
  <a href="../native/Cargo.toml"><img src="https://img.shields.io/badge/rust-1.85%2B-orange" alt="Rust 1.85+"></a>
</p>

# NODALAB

NODALAB es una aplicación **EDA (automatización del diseño electrónico)** de código abierto para dibujar esquemáticos, simular circuitos analógicos, digitales y de señal mixta, diseñar placas PCB y editar máscaras de circuitos integrados en GDSII.

[Read the English documentation in the project README](../README.md).

El editor integra un multímetro, un osciloscopio de dos canales y un generador de funciones. NODALAB usa Python y PyQt6 para la interfaz y Rust para la simulación analógica, digital y mixta.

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

**Sondas en el lienzo.** Elige **Sonda V** o **Sonda I** y pulsa sobre un terminal o cualquier punto de un cable. La punta se ajusta al conductor sin dividirlo. Esc cancela la colocación. Pulsa **Simular** para ver las lecturas. También puedes añadir y mover sondas durante la simulación.

- Arrastra la punta a otra conexión para cambiar el punto medido. Arrastra el recuadro para mover solo la lectura. Haz clic derecho en el recuadro para quitar la sonda.
- El voltaje se mide respecto a tierra. En un cable, la flecha indica el sentido positivo de la corriente. En un terminal se mide la corriente entrante. En análisis de CA se muestra la magnitud eficaz.
- **N/D** indica que la simulación no permite obtener esa medida. Por ejemplo, la corriente por un camino entre cables ideales en paralelo puede ser indeterminada. En CA, si haría falta sumar corrientes sin información de fase, coloca la sonda en un terminal de la rama.

![Sondas de corriente y voltaje en el divisor de tensión](img/sondas-esquematico.png)

**Comparar sondas en el tiempo.** Abre el [ejemplo RC](../examples/probe-rc.csin) y pulsa **Graficar sondas**. Marca las señales que quieras superponer. Lee el voltaje en el eje izquierdo y la corriente en el derecho. Arrastra el cursor vertical para comparar las lecturas en el mismo instante.

- Para cambiar la duración, escribe por ejemplo `20m` (20 ms) y pulsa **Transitorio**. Usa **+** y **−** para acercar o alejar la vista alrededor del cursor y **Ajustar** para ver todo el intervalo.
- En vivo, **Congelar** mantiene la gráfica y las lecturas de las sondas mientras la simulación continúa. Mover el cursor o cambiar el zoom también congela la vista. Pulsa **Reanudar** para volver a seguir la simulación.
- **CSV** exporta las señales marcadas durante toda la captura, incluso si ampliaste solo un tramo. Las muestras sin lectura quedan vacías.

![Voltajes de entrada y salida y corriente de un circuito RC durante 20 ms](img/graficas-sondas.png)

### Microelectrónica

**Celdas reutilizables.** En **Geometría → Instancia…** elige una puerta CMOS (**NOT**, **AND2**, **OR2**, **XOR2**, **XNOR2**, **NAND2** o **NOR2**) y pulsa en el lienzo. La primera colocación añade la definición al GDSII. Para repetirla, selecciona su nombre en **Instancia…**. Para modificar todas sus instancias, selecciona una, pulsa **Abrir celda** y vuelve a **TOP** con el selector de celda. [Abrir el ejemplo con cuatro instancias](../examples/asic/mask-cells/CMOS-cells.gds).

- **Crear**. Selecciona los polígonos, terminales e instancias que forman el bloque y pulsa **Celda desde selección…**. Dale un nombre único de hasta 32 caracteres. La selección queda sustituida en su sitio por una instancia. El botón **+** permite empezar con una celda vacía.
- **Reutilizar en otro diseño**. Guarda el GDSII y, desde el diseño de destino, pulsa **Importar GDS…**. Elige la celda y pulsa en el lienzo. La copia incluye sus dependencias, añade sufijos a nombres repetidos y queda independiente del archivo original. Esc cancela antes de colocar. Deshacer revierte toda la inserción.
- **Compatibilidad**. Los archivos deben usar la misma unidad de base de datos (DBU). La copia admite referencias individuales sin escala. Rechaza matrices, propiedades de elementos y texto con formato especial. Las plantillas CMOS requieren 1 nm por DBU.

Cablea A y B en Metal2 e Y, VDD y VSS en Metal1. NOT solo tiene la entrada A. Para comprobar una puerta, abre la celda y usa **Verificación → Referencia LVS… → Plantilla CMOS** antes de editarla.

Usa las versiones compactas para integrar circuitos. Las variantes **_FILL** añaden una zona de relleno para verificar la densidad de cada puerta aislada. Consulta los [ejemplos GDSII y CDL de SG13G2](../examples/asic/mask-cells/sg13g2/). Verifica de nuevo el diseño completo tras colocar, conectar y rellenar las celdas.

**Prueba el inversor CMOS en el escritorio Rust.** Abre **Microelectrónica → Verificación → Inversor CMOS genérico → Simular**. Con **Simular PEX…** puedes cargar una red plana RC o CMOS previamente extraída. El modelo de nivel 1 de NODALAB tiene licencia MIT y funciona sin conexión. Los parámetros son ilustrativos. La extracción desde GDS y la caracterización del proceso requieren datos y herramientas aparte. Consulta [la guía de simulación](../desktop/README.md#simulación-cmos).

En **Seleccionar** arrastra sobre el fondo para seleccionar un grupo y usa Mayús + clic para añadir o quitar elementos. Desplaza el lienzo con dos dedos en macOS o con el botón derecho. **Flujo EDA…** abre la jerarquía GDSII, las trazas VCD, el avance RTL y el [seguimiento de trabajos](rtl-asic.md#flujo-eda-en-el-escritorio-rust). Las herramientas externas se instalan por separado.

En Rust puedes editar instancias GDSII, enrutar terminales por nombre en Metal1–5 y localizar errores en el lienzo. Con SG13G2 instalado puedes cargar la referencia LVS, ejecutar DRC, LVS y PEX y simular la extracción. Consulta el [flujo y sus requisitos](rtl-asic.md#diseño-interactivo-en-microelectrónica).

Abre **Microelectrónica** con ⌘⇧I en macOS o Ctrl+Mayús+I en otros sistemas. Elige **Material · Ge**, selecciona **1 nm** y pulsa **Ampliar a la cuadrícula**. Dibuja un rectángulo o una pista y guarda el archivo GDSII. El cursor muestra las coordenadas y el desplazamiento en nanómetros. Los diseños nuevos usan una unidad de 1 nm y los importados conservan su resolución original.

Las 14 capas de materiales incluyen Si, Ge, SiGe, GaAs, GaN, SiC, InP, dieléctricos y conductores. Los números de capa identifican el material en el dibujo. La simulación física y las reglas de fabricación requieren modelos de proceso específicos. La [guía de RTL y ASIC](rtl-asic.md) explica la jerarquía de celdas, la colocación de MOS, las comprobaciones en vivo y la verificación externa para SG13G2.

### Componentes disponibles desde el editor

La versión 0.1.7 incorpora una resistencia sensible a la fuerza, un PTC de conmutación y un shunt de corriente. Busca por referencia, voltaje o huella dentro de una categoría. Prueba con `Zener 15 DO-41` para elegir el 1N4744A. Al pasar el cursor por un resultado verás sus encapsulados. Consulta los [modelos y patillajes](component-library.md).

| Categoría | Componentes |
|---|---|
| Pasivos | Resistor, Potenciómetro, Capacitor, Inductor, Impedancia genérica |
| Fuentes | Voltaje DC, Voltaje AC, Corriente, Generador de funciones |
| Semiconductores | Diodo, LED (Vf por color), BJT NPN/PNP, MOSFET N/P, Op-Amp ideal, TL082 dual |
| Referencias | 1N4001–1N4007, 34 Zener de 3,3 a 75 V, grupos de ganancia BC846–848 y BC856–858, reguladores 78xx y 7912 |
| Sensores | LDR, NTC, PTC lineal, galga extensométrica, PT100, PT1000, LM35, TMP36, TMP37 |
| Conversores | Transformadores ideales y con toma central, puente rectificador |
| Digital | AND, OR, NOT, NAND, NOR, XOR, DFF, JKFF, TFF, SRFF, contador binario, MUX 2:1, NE555, estado lógico y reloj |
| Señal mixta | Puentes CMOS internos automáticos; ADC/DAC no son componentes del canvas |

La API del motor expone además XNOR, buffers, registros, memorias y clases de
puentes A/D. No todos están conectados al editor de esquemáticos.

### Sensores dinámicos

Abre [iluminación cíclica](../examples/light-cycle.csin) o el [PTC con autocalentamiento](../examples/thermal-ptc.csin) e inicia la simulación. Haz doble clic en R2 para cambiar el estímulo, el retardo, el objetivo o la constante de tiempo. El panel en vivo muestra el estado del sensor, la resistencia y la potencia disipada. El NTC configurable, los dos PTC y el shunt admiten autocalentamiento. Los análisis DC y AC y la exportación SPICE básica usan la resistencia inicial. Compara el resultado con el [divisor estático](../examples/light-divider.csin).

### Instrumentos virtuales

- **Multímetro** — lecturas de voltaje DC/AC, corriente y resistencia entre dos pines del esquemático.
- **Osciloscopio** — 2 canales diferenciales, base de tiempo y escala vertical configurables; puede leer el stream serie opcional de hardware.
- **Generador de funciones** — senoidal, cuadrada y triangular con control de amplitud, frecuencia y offset.

### Diseño PCB

En **Elementos de placa → Importar imagen de serigrafía…**, abre un PNG, JPEG o BMP. Elige la cara, el ancho en mm y el tamaño de celda. Ajusta el umbral o invierte la tinta hasta ver el diseño deseado. El fondo transparente queda sin tinta. Arrastra la imagen para colocarla y usa las propiedades para girarla o cambiar el tamaño. El archivo `.kpcb` conserva la geometría. Al exportar Gerber revisa `F.SilkS.gbr` o `B.SilkS.gbr`. La cara posterior se refleja automáticamente. Comprueba la separación de los pads y el trazo mínimo de tu fabricante.

Transfiere un esquema `.csin` a una placa `.kpcb`. Asigna huellas, traza pistas, pares diferenciales y vías, comprueba separaciones y redes pendientes y exporta la lista de materiales. La biblioteca incluye 65 definiciones de huellas. Las resistencias, los condensadores y las bobinas incorporan opciones 0402, 0603, 1206, 1210 y 1812. Antes de fabricar, verifica las dimensiones y la numeración de los pads con la ficha del componente exacto.

### Herramientas auxiliares

- **Analizador de circuitos digitales** — tablas de verdad, minimización SOP/POS y construcción automática de un circuito de compuertas.
- **Calculadora de resistencias** — código de colores ↔ valor, serie E12/E24/E96.
- **Triángulo de potencia** — P, Q, S y factor de potencia para análisis AC.
- **Intercambio SPICE** — importa y exporta pasivos, fuentes independientes, diodos y modelos compatibles de BJT y MOSFET. Revisa las advertencias sobre parámetros y expresiones sin soporte.
- **Temas** — soporte para temas JSON personalizables. Ver [`themes/README.md`](../themes/README.md) para crear el tuyo propio.

---

## Instalación

La [vista previa del escritorio en Rust](../desktop/README.md) funciona sin Python ni Qt. Pruébala con `cargo run --locked --manifest-path desktop/Cargo.toml -- --es` usando Rust estable actualizado. Ofrece compatibilidad parcial con esquemas, PCB y GDSII. Las instrucciones siguientes corresponden a la aplicación completa.

**Requisitos para ejecutar desde el código fuente.** Python 3.10 o superior y Cargo con Rust 1.85 o superior en Windows, Linux o macOS.

```bash
git clone https://github.com/pabdan2003/nodalab.git
cd NODALAB
python -m venv .venv
# Windows
.venv\Scripts\activate
# Linux/macOS
source .venv/bin/activate
pip install -r requirements.txt
python scripts/build_native.py
python main.py
```

### Pantalla táctil en Kubuntu

En **Vista → Modo táctil**, NODALAB muestra una barra inferior con botones grandes
y pliega el inspector. La preferencia se guarda en el equipo.

- Toca para seleccionar, colocar un componente o marcar el punto de un cable o
  una pista. En **Seleccionar**, arrastra una pieza para moverla y tócala dos
  veces para abrir su acción habitual.
- Junta o separa dos dedos para cambiar el zoom y deslízalos juntos para
  desplazar la vista. Usa **Mover vista** y **Zoom − / +** si el sistema entrega
  los toques como clics de ratón.
- Elige **Seleccionar** para cancelar un cable o una pista en curso.
  En la PCB, toca un pad y un punto de la pista, luego usa
  **Editar → Colocar vía** para seguir en la otra capa.
- Usa **Inspector** para ver propiedades, capas o resultados de simulación.

### Aplicación macOS

Para crear la aplicación distribuible de macOS, instala la herramienta de
empaquetado opcional y ejecuta:

```bash
python -m pip install ".[build,models3d]"
sh scripts/build_macos.sh
```

Esto genera `dist/NODALAB.app` y `dist/NODALAB-<version>-macOS.dmg`. El DMG incluye
un acceso a **Applications**. Arrastra **NODALAB.app** sobre
él para instalar. En cada versión nueva, incrementa `version` en
`pyproject.toml`. Sustituye la aplicación instalada en Applications para actualizarla.
Las instalaciones nuevas guardan las preferencias y temas personalizados en `~/.nodalab`.

Con Xcode instalado, la compilación para macOS usa un icono de Icon Composer con un fondo azul degradado y una capa transparente para el personaje.
Usa `--app-only` para compilar la aplicación sin generar un DMG.

Antes de distribuir fuera de un grupo pequeño y confiable, firma y notariza la
app con un certificado de Apple Developer; de lo contrario macOS mostrará una
advertencia de seguridad en el primer inicio.

### Instalador de Windows (pruebas)

En Windows x64, instala [Inno Setup](https://jrsoftware.org/isinfo.php) y la
herramienta de empaquetado opcional; después ejecuta PowerShell:

```powershell
py -m pip install ".[build,models3d]"
.\scripts\build_windows.ps1
```

Esto genera `dist\NODALAB-<version>-Windows-x64-Setup.exe` con accesos en el menú
Inicio y, opcionalmente, en el escritorio.

### Pares diferenciales y modelos de componentes

- En PCB, elige **Par dif.** y fija la separación entre cobres. Marca dos pads de origen de redes distintas, añade puntos de paso y selecciona los pads de destino en el mismo orden de redes. El par queda en la capa activa. Retroceso deshace el último punto y Esc cancela.
- Selecciona una huella y usa **Editar → Modelo 3D…** para añadir un archivo STEP o STP. Ajusta el desplazamiento y la rotación XYZ y abre **Vista 3D** para revisarlo. La malla se guarda con el proyecto. Para activar la importación desde código fuente, usa `pip install ".[models3d]"`.

## Descargas

Compila NODALAB con las instrucciones de tu plataforma. Las compilaciones publicadas estarán disponibles en [GitHub Releases](https://github.com/pabdan2003/nodalab/releases).

---

## Uso rápido

1. Abre NODALAB con `python main.py`.
2. Elige una categoría y un componente; después haz clic en el canvas para colocarlo.
3. Conecta pines haciendo clic en un pin y luego en otro.
4. Haz doble clic en un componente para editar su valor.
5. Pulsa **▶ SIMULAR**; NODALAB detecta automáticamente el modo DC, AC, digital o mixto.

## Ejemplos

Abre cualquier proyecto de [`examples/`](../examples/) con **Archivo → Abrir**.
Son circuitos funcionales, pequeños y pensados para aprender el editor y
comprobar una versión nueva.

| Área | Proyectos |
| --- | --- |
| Analógica | LED DC, regulador de intensidad LED, polarización fija BJT, filtros activos, transformador, factor de potencia |
| Digital | Compuertas lógicas, contador binario, MUX con reloj, 555 astable |
| Editor e instrumentos | Multímetro DC, hojas con Net Labels, subcircuito reutilizable |

### De la luz incidente a la lectura del multímetro

![Divisor de 5 V con fotoresistencia, cuatro sondas y multímetro](img/light-lab.png)

Abre el [divisor de luz](../examples/light-divider.csin), inicia la simulación y selecciona **R2**. Mueve el deslizador del **10 % al 100 %**. En este ejemplo, el 100 % equivale a 100 lx. Al pasar de 10 a 100 lx, el multímetro baja de unos 2,50 V a 0,83 V. Puedes definir tu propia escala o escribir los lux directamente. Una LDR nueva usa 1000 lx como referencia del 100 %.

Selecciona un sensor de temperatura, un sensor de fuerza o una galga para introducir °C, N o µε. Con el autocalentamiento activo, ajustas la temperatura ambiente y el modelo calcula cuánto se calienta el componente por la potencia disipada. Al mover el control tomas el mando de un perfil programado. Desmarca **Control manual** para reanudarlo. Los valores introducidos son condiciones de simulación. Para conocer la luz o la temperatura de un entorno real necesitas medirlas.

Haz clic derecho en el componente y elige **Sondas → Voltaje** o **Corriente entrante al pin**. El voltaje se refiere a tierra. La corriente es positiva cuando entra al pin seleccionado y está disponible en ramas compatibles, entre ellas resistencias y fuentes. Repite la acción para retirar una sonda. El proyecto guarda las ubicaciones y recalcula las lecturas al simular.

### ¿Qué deja pasar un filtro RC?

![Osciloscopio con la onda cuadrada y el voltaje del condensador](img/rc-transient.png)

Una onda cuadrada de 400 Hz (±1,5 V) alimenta una resistencia de 1 kΩ en serie con un condensador de 470 nF. Compara los flancos de la entrada amarilla con el voltaje del condensador en celeste a 1 ms por división. La constante de tiempo es de 470 µs.

### Ejemplo mínimo (motor Rust desde la API de Python)

Este ejemplo llama al motor Rust de NODALAB mediante la API `nodalab.engine`.

```python
from nodalab.engine import Resistor, VoltageSource, MNASolver

solver = MNASolver()
circuit = [
    VoltageSource("V1", "in", "0", 10.0),
    Resistor("R1", "in", "out", 1000.0),
    Resistor("R2", "out", "0", 1000.0),
]
result = solver.solve_dc(circuit)
print(result["voltages"]["out"])  # 5.0 V
```

---

## Estructura del proyecto

```
NODALAB/
├── main.py                  # Entrypoint (lanza la ventana principal)
├── nodalab/                  # Paquete principal
│   ├── circuit_analyzer.py  # Clasificación del modo y detección de fronteras mixtas
│   ├── spice.py             # Importación/exportación SPICE básica
│   ├── theme_manager.py     # Carga y persistencia de temas
│   ├── engine/
│   │   ├── mna.py           # Solver MNA (DC, AC, transitorio)
│   │   ├── components.py    # Modelos de componentes analógicos
│   │   ├── digital_engine.py# Simulador digital a eventos
│   │   ├── bridges.py       # Conversores analógico ↔ digital
│   │   └── mixed_signal.py  # Coordinador de simulación mixta
│   └── ui/
│       ├── scene.py         # Escena QGraphics y construcción del netlist
│       ├── items/           # ComponentItem, WireItem
│       ├── dialogs/         # Instrumentos y diálogos de configuración
│       └── style.py         # Tema, fuentes y constantes visuales
├── themes/                  # Temas JSON (datos)
├── examples/                # Circuitos .csin listos para abrir
├── firmware/                # Protocolo y ejemplos de firmware para sonda física
└── tests/                   # Suite pytest (motor, editor, SPICE y E/S de proyectos)
```

---

## Tests

```bash
pip install -r requirements-dev.txt
python scripts/build_native.py
pytest -v
```

Los pushes a `main` y los pull requests ejecutan la suite contra Python 3.10, 3.11 y 3.12 en GitHub Actions (ver `.github/workflows/ci.yml`).

---

## Roadmap

Consulta el [registro de cambios](../CHANGELOG.md) para ver las modificaciones de la versión de trabajo.

- [x] Migración de tests a `pytest` + CI en GitHub Actions.
- [x] Diagramas de Bode (magnitud y fase) sobre el análisis AC existente.
- [ ] FFT en el osciloscopio.
- [x] Importación/exportación SPICE básica (R, C, L, V, I, D).
- [x] Subcircuitos reutilizables (encapsulado de selección).
- [x] Undo de cambios mediante snapshots.
- [x] Redo, duplicado, alineación/distribución, snap y codos manuales en cables.
- [ ] Migración opcional de snapshots a `QUndoStack`.

Para guardar un bloque reutilizable, selecciona sus componentes y pulsa
**＋ Crear Subckt**. Las redes compartidas con el resto de la hoja se convierten
en pines bidireccionales. Incluye etiquetas de red de entrada o salida
conectadas para nombrar los pines y definir sus direcciones. La tierra sigue
siendo global. Sin una selección se empaqueta toda la hoja mediante sus
etiquetas. Coloca el bloque guardado desde **⊞ Subcircuitos**.

---

## Contribuciones

Las contribuciones son bienvenidas. Antes de abrir un PR:

1. Lee [`docs/architecture.md`](architecture.md) para entender la separación entre motores y las convenciones globales (signos, unidades, nombres de nodos).
2. Ejecuta los tests existentes y añade los que correspondan al cambio.
3. Para cambios en el motor, incluye un caso de validación contra una solución analítica conocida.
4. Para cambios visuales, adjunta una captura antes/después.

Mapas rápidos por paquete:

- [`nodalab/engine/README.md`](../nodalab/engine/README.md) — qué hace cada archivo del motor.
- [`nodalab/ui/README.md`](../nodalab/ui/README.md) — qué hace cada archivo de la UI.
- [`themes/README.md`](../themes/README.md) — formato JSON de los temas y cómo crear el tuyo.
- [`firmware/README.md`](../firmware/README.md) — protocolo binario para la sonda física del osciloscopio.

---

## Licencia

El código original de NODALAB se distribuye bajo la [licencia MIT](../LICENSE). Consulta los [avisos de terceros](../THIRD_PARTY_NOTICES.md) para ver las atribuciones de dependencias y recursos y dónde encontrarlas en la app.
