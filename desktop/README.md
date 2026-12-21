# NODALAB en Rust

Vista previa del escritorio en Iced. Enlaza el motor de `native/` como biblioteca de Rust. El escritorio actual sigue usando la interfaz C de ese motor. La vista previa se ejecuta sin Python ni Qt y se distribuye localmente con un identificador de aplicación independiente.

Consulta la [comparación por interfaz](PARITY.md) para ver las diferencias y las herramientas pendientes.

## Probar la migración

Ejecuta estos comandos desde la raíz del repositorio con Rust estable actualizado.

```sh
cargo run --manifest-path desktop/Cargo.toml --locked -- --es
cargo run --manifest-path desktop/Cargo.toml --locked -- --es examples/active-filters.csin --simulate --panel XSC1
cargo run --manifest-path desktop/Cargo.toml --locked -- --es examples/active-filters.csin --sweep
cargo run --manifest-path desktop/Cargo.toml --locked -- --es examples/light-cycle.csin --transient
```

En macOS, `sh scripts/build_rust_macos.sh` genera `dist/rust-preview/NODALAB Rust.app` con firma local. El empaquetado usa Python 3 para recopilar avisos y las herramientas de desarrollo de Apple para comprobar el paquete. La app no cambia el programa predeterminado para abrir documentos.

- **Esquema.** Abre o arrastra un archivo `.csin`. Selecciona componentes, gira con R, conecta con W y restablece el zoom con F. Usa las pestañas para cambiar de hoja. La simulación incluye la hoja activa y las hojas enlazadas por etiquetas de red. Guarda una copia y comprueba los resultados en el editor actual antes de sustituir un original.
- **Sensores.** En el ejemplo del divisor de luz, selecciona R2. Ajusta los lux o el porcentaje y define la iluminación correspondiente al 100 %. En *Propiedades* puedes definir un perfil temporal, el retardo y, para los modelos térmicos compatibles, el autocalentamiento.
- **Análisis.** En *Herramientas* puedes calcular CC, CA a una frecuencia, un barrido o un transitorio. Configura el intervalo en *Configurar simulación*. Selecciona un componente y arrastra el cursor de la gráfica para consultar las lecturas. *Archivo* permite exportar las muestras a CSV.
- **PCB.** En *Espacios* genera una placa a partir de la hoja activa o abre un archivo `.kpcb`. Comprueba las huellas y las redes. Puedes medir, filtrar capas, añadir pistas entre pads de una misma red y colocar imágenes PNG, JPEG y BMP en la serigrafía delantera o trasera.
- **Microelectrónica.** Crea una biblioteca GDSII o abre `examples/asic/mask-inverter/INV.gds`. En **Geometría** selecciona, desplaza o transforma figuras. Termina cada polígono o trazo con el botón del panel. En **Geometría → Celda** usa **+** para crear una celda. **Instancia…** permite elegir una celda y colocarla en el lienzo. **Enrutar redes** conecta terminales por nombre. Puedes deshacer y rehacer entre celdas. El editor conserva los registros originales al escribir una copia.

## Edición común en la compilación 40

Selecciona los componentes, huellas o figuras que quieras girar. En macOS usa **⌘+** o **⌘=** para girar 90° a la derecha y **⌘−** para girar 90° a la izquierda. En los demás sistemas usa Ctrl. **R** gira a la derecha, **F** encuadra el diseño y los signos **+** y **−** solos controlan el zoom. Los campos de texto y los controles de simulación conservan sus propias teclas mientras están activos.

En PCB cada huella gira sobre su centro. Las pistas permanecen fijas. Revisa las conexiones y ejecuta DRC después de girar las huellas. En Microelectrónica la selección múltiple gira como grupo. **Deshacer** revierte todo el giro en un paso.

Al guardar por primera vez elige un destino para la copia de trabajo. **Guardar** vuelve a utilizar esa ruta. **Guardar copia…** permite elegir otra.

En Microelectrónica abre **MOS…** y elige **NMOS LV** o **PMOS LV**. Introduce el ancho por dedo, la longitud de puerta y las coordenadas X e Y en µm, en pasos de 0,005 µm. Se admiten de 1 a 32 dedos y bibliotecas con DBU de 1 nm. **Aceptar** inserta la instancia en las coordenadas indicadas. **Colocar con cursor** usa el siguiente clic en el lienzo. **Dimensiones…** crea un rectángulo a partir de su esquina inferior izquierda, ancho y alto en nm.

## Selección múltiple y flujo EDA

En Microelectrónica elige **Seleccionar**. Arrastra desde el fondo con el botón izquierdo. De izquierda a derecha seleccionas los elementos contenidos por completo. De derecha a izquierda también seleccionas los que cruzan el borde. Mantén Mayús para añadir un rectángulo o haz Mayús + clic para alternar un elemento. ⌘A en macOS o Ctrl+A en los demás sistemas selecciona todo lo visible. Esc limpia la selección. Para desplazar el lienzo utiliza dos dedos en el trackpad de macOS o arrastra con el botón derecho o central.

Arrastra desde un elemento seleccionado para mover el grupo. Puedes girar, reflejar, duplicar o borrar el conjunto y deshacer la operación de una vez. Las instancias se seleccionan enteras. En una matriz GDSII, las repeticiones pertenecen a una misma referencia. La duplicación de matrices e instancias escaladas se rechaza para preservar la geometría.

Con **Flujo EDA…** inspecciona la jerarquía actual, lee otro GDSII o abre una traza VCD sin reemplazar el diseño. El [panel de trabajos](../docs/rtl-asic.md#flujo-eda-en-el-escritorio-rust) admite bancos SystemVerilog, verificación ASIC, síntesis RTL, colocación y enrutado y análisis de la red de alimentación.

## Simulación CMOS

1. En **Microelectrónica → Verificación** abre **Inversor CMOS genérico**. Para analizar otro circuito pulsa **Simular PEX…** y selecciona un subcircuito plano SPICE o CDL previamente extraído. El archivo GDS abierto se conserva.
2. Asigna entrada, salida, tierra y, para MOS, alimentación. Ajusta el pulso y la temperatura. **Simular** genera dos períodos. **Exportar CSV…** guarda tiempo en segundos y tensiones en voltios.
3. Las variantes TT, SS, FF, FS y SF permiten explorar sensibilidad. La primera letra corresponde al NMOS. TT_STAT permite de 1 a 64 muestras a partir de una semilla, con una columna de semilla al exportar varias. Son variaciones ilustrativas del [modelo genérico](../docs/mos-runtime.md). Para obtener tiempos de proceso se requiere una caracterización independiente.
4. En el lienzo, activa **Terminales MOS** para ver fuente, puerta, drenador y cuerpo. **Reparar PMOS · pSD** amplía la cobertura longitudinal de 200 a 300 nm únicamente en geometrías antiguas reconocidas. La reparación se aplica a la definición de celda y afecta a todas sus instancias. Puedes deshacerla antes de guardar y debes volver a comprobar las reglas del proceso.

El ejecutable admite estas comprobaciones sin interfaz. El CSV de destino debe ser nuevo.

```sh
bin="/Applications/NODALAB Rust.app/Contents/MacOS/nodalab-desktop"
"$bin" --check-mos
"$bin" --pex examples/asic/mask-inverter/INV.cdl inv.csv A Y VSS VDD
```

## Inicio, instrumentos y comandos

El escritorio se abre en Inicio. Puedes elegir Esquemático, PCB o Microelectrónica, abrir un proyecto reciente o reanudar el trabajo actual. Los archivos se abren con la simulación detenida. Las opciones de línea de comandos `--simulate`, `--transient` y `--sweep` solicitan explícitamente un análisis.

En macOS, Archivo, Espacios, Editar, Ver y Herramientas están en la barra del sistema. **NODALAB → Ajustes** (⌘,) guarda el idioma en `~/.nodalab/language-desktop.json`. **Herramientas → Configurar simulación** abre los parámetros del cálculo en el esquemático. El puente de AppKit en `src/mac.m` se compila con las herramientas de línea de comandos de Xcode. Pellizca sobre el lienzo para acercar o alejar la vista alrededor del puntero. Desliza dos dedos para desplazarte. La rueda del ratón y Comando más desplazamiento controlan el zoom.

Haz clic secundario sobre el componente y elige **Sondas** para activar o retirar una medición por terminal. Puedes deshacer y rehacer estos cambios. Haz doble clic en un componente para abrir sus propiedades. En interruptores, entradas lógicas y relojes, el doble clic conmuta el estado. Usa Comando I si quieres editar sus propiedades. El generador, el multímetro y el osciloscopio se abren en ventanas independientes. El control **Simular** está en el esquemático. Los ajustes válidos se conservan al cerrar el instrumento. Cuando ambos canales tienen señal y están en autoescala, comparten los voltios por división para conservar la proporción de amplitudes. Puedes fijar valores distintos manualmente.

En **Espacios → PCB desde hoja activa**, elige las huellas antes de generar la placa. Los cambios de huella de este paso solo afectan a la PCB generada. El primer guardado del esquema pide una copia y los siguientes guardan en esa copia.

### Cosimulación RTL del esquema

Abre [register.csin](../examples/rtl-cosimulation/register.csin). En **Herramientas → Cosimulación RTL del esquema** pulsa **RTL nativo…** y selecciona [schematic-rtl.json](../examples/rtl-cosimulation/schematic-rtl.json). Avanza un ciclo, cambia LS1 y avanza de nuevo. DOUT sigue la entrada muestreada en el flanco. También puedes partir de la ruta de RTL de Inicio para crear un esquema.

También puedes entrar desde **Microelectrónica → Flujo EDA… → Esquemático RTL…**. La vista conserva la máscara y abre el esquemático en modo paso a paso. Muestra hasta 24 muestras de entradas y salidas, el puerto HDL asociado y los tiempos en picosegundos, con la más reciente a la izquierda. Las columnas representan observaciones discretas y pueden tener intervalos distintos.

El intérprete nativo admite registros de 1 a 32 bits, operaciones lógicas acotadas y uno o varios relojes. El archivo .sv o .v debe estar junto al JSON. El botón **Icarus…** permite usar un compilador instalado aparte. Ambos resuelven el punto de operación CC de la hoja con las redes asignadas. El voltaje bajo carga y el valor lógico del registro pueden diferir. Los controladores temporales se descartan al cerrar la sesión.

### Edición del esquemático

Al abrir un archivo se muestra la última hoja. **Ver → Encuadrar circuito** muestra todos los componentes. F o ⌘0 restauran la vista inicial. Antes de cambiar de hoja corrige cualquier campo de instrumento marcado como inválido.

En **Subcircuitos → Importar .sub.json** puedes guardar un bloque de datos de hasta 4 MB con 1 a 128 puertos. Importa primero los bloques que use internamente. Si ya existe otro bloque con el mismo nombre, se conserva el anterior. Los paquetes Python listados en Ajustes se ejecutan en la edición PyQt6.

El osciloscopio permite elegir la fuente de hardware en una ventana separada. Si se interrumpe la conexión, confirma la configuración al reconectar. Una nueva adquisición descarta los fragmentos de la anterior. En el monitor AVR puedes usar las referencias del puerto o de la placa, por ejemplo D13 corresponde a PB5 en ATmega328P y a PB7 en ATmega2560.

Elige una categoría de componentes, filtra la lista y revisa el símbolo antes de colocarlo. El TL082 permite elegir unidad A o B. Con la herramienta **Selección**, arrastra desde un espacio vacío con el botón principal del ratón o del trackpad para encerrar componentes y cables. Mantén Mayús para añadirlos a la selección. Para seleccionar toda la hoja, usa **Editar → Seleccionar todo** (⌘A en Mac, Ctrl+A en Linux y Windows). El botón medio del ratón desplaza la vista sin seleccionar. Usa **Editar** para alinear por posición o distribuir entre los dos extremos. Los cables incluidos en el rectángulo se copian junto con los componentes. En **Selección**, arrastra un tramo o el grupo marcado para moverlo. Haz doble clic sobre una diagonal para añadir una esquina rectangular y sobre la esquina para quitarla. La operación se rechaza si modifica las redes entre terminales o elimina una derivación.

En las propiedades de un interruptor puedes asignar una tecla. SPDT3 admite una para cada posición. Una tecla compartida conmuta los interruptores en una sola operación. En **Ver** puedes activar el papel y editar el cajetín con un logotipo PNG. En **Herramientas** puedes comprobar tierra, terminales flotantes y extremos sueltos, consultar el código de colores o ajustar la frecuencia de los relojes digitales.

### Lógica, hojas y subcircuitos

- Coloca etiquetas de entrada y salida con el mismo nombre para enlazar hojas. Las redes locales se mantienen separadas. Prueba `examples/sheets-net-labels.csin`. Para ver una instancia con tres entradas y tres salidas abre `examples/subcircuit.csin`. La definición de LOGICA está incluida en la aplicación.
- En **Herramientas → Crear subcircuito** puedes guardar la selección o la hoja completa. Usa puertos o etiquetas para nombrar las conexiones. Al seleccionar solo parte del circuito, las conexiones con componentes externos también se exponen como pines. Incluye los cables en la selección para conservar su dibujo. Cada definición se guarda en `~/.nodalab/subcircuits/` como archivo `.sub.json`. Al compartir un proyecto, incluye las definiciones personalizadas. El guardado rechaza nombres ya utilizados.
- En **Herramientas → Subcircuitos** elige un bloque y colócalo. Edita su texto, colores y posiciones de pin desde sus propiedades. Cada instancia tiene sus propias redes internas. Las dependencias recursivas generan un error.
- En **Herramientas → Analizar circuito digital** define hasta diez entradas y dieciséis salidas. El mapa de Karnaugh admite hasta seis entradas. Haz clic para alternar 0, 1 y X. Puedes volver a mostrar las filas totalmente indiferentes. El mapa de Karnaugh y la tabla comparten las celdas. Elige grupos SOP o POS, coloca el puntero sobre una celda para ver los términos y usa **Exportar PNG** para guardar el mapa. Las ecuaciones ofrecen seis notaciones. La construcción automática añade una hoja a partir de la suma de productos. Puedes limitar las puertas a dos entradas o usar solo NAND. Conecta las señales a las etiquetas de entrada de la nueva hoja antes de simular.
- Los biestables D, T, JK y SR conservan su estado durante las conmutaciones manuales. En las propiedades del JK indica el nombre de la red de reloj. Los instrumentos de tensión en redes digitales usan los niveles CMOS de 0,1 y 4,9 V.

### Conversión entre señales analógicas y digitales

En Propiedades de ADC y DAC selecciona de 1 a 24 bits y una referencia de 0,1 a 100 V. El modelo es ideal, con paso Vref / 2ⁿ. El pin A es analógico y D0 representa el bit menos significativo. Para los demás bits utiliza etiquetas como `ADC1_D1` y `ADC1_D2` según la referencia del componente. En el DAC conecta D0 y usa los nombres del propio DAC para los demás bits. Los bits superiores ausentes valen cero. Deja el reloj vacío para conversión continua o indica una red para muestrear en el flanco de subida. El comparador activa Y cuando IN+ supera IN− y retiene el último valor si coinciden. Los puentes son para CC y transitorio.

### Monitor serie de firmware AVR

En **Herramientas → Monitor serie** elige el microcontrolador, abre un archivo Intel HEX y arranca explícitamente el simulador. Selecciona la UART y envía texto con o sin salto de línea. Se ofrecen ATmega328P, ATmega2560 y ATmega32U4 a 16 MHz. La consola necesita el ejecutable opcional `~/.nodalab/bin/nodalab-avr-sim` o una ruta absoluta en `NODALAB_AVR_RUNNER`. No se incluye en el paquete de la vista previa. También puedes seleccionar el ejecutable desde el monitor.

Para conectar firmware a la hoja usa fuentes de estado lógico y asigna a su primer nodo el nombre del pin, por ejemplo `PB0` o `PB5`. Si el nodo está vacío se utiliza la referencia del componente. Activa **Vincular GPIO con niveles lógicos del esquema** e inicia la simulación desde el esquema. El firmware determina la dirección de cada pin. El enlace intercambia niveles muestreados y puede perder pulsos entre lecturas. Las pruebas cubren el eco UART y un ATmega328P emulado que copia PB0 a PB5. Al cerrar el monitor se conservan los valores originales del documento. Para recibir muestras de un dispositivo físico usa el osciloscopio.

### Osciloscopio con hardware externo

1. Abre XSC1 con doble clic. Puedes dejar el esquema detenido.
2. Pulsa **Hardware…** y **Actualizar**. Selecciona el puerto del dispositivo. En macOS suele aparecer como `/dev/cu.*`. Ajusta los baudios al firmware. La configuración serie es 8N1 sin control de flujo.
3. Ajusta la ganancia y el desplazamiento de cada canal y pulsa **Conectar**. El cálculo en voltios es `ganancia × (mV / 1000) + offset`. El reloj parte de la primera muestra y usa los tiempos del dispositivo.
4. Usa **Pausa**, **Reanudar**, **Borrar**, disparo, cursores y autoescala como en el osciloscopio del esquema. Fourier, UART, I²C y SPI de dos señales toman la captura visible al abrir el análisis. El SPI de cuatro redes requiere el esquema.
5. Pulsa **Desconectar** para volver al esquema o cierra la ventana para liberar el puerto. El archivo `.csin` guarda la configuración de cada instrumento en `osc_hw_config`. Volver a abrir el archivo requiere una nueva conexión explícita.

El firmware debe emitir las [tramas binarias de NODALAB](../firmware/README.md#binary-protocol) por serie o USB-CDC. Un instrumento USB con otro protocolo, como SCPI, necesita un adaptador. La vista previa lee el puerto directamente en Rust y no envía comandos al dispositivo. Si faltan tramas, se corta la traza y se indica la pérdida. Un error de conexión se muestra en el instrumento. Usa **Dispositivo de prueba** solo para comprobar el visor con una onda artificial identificada como tal. El canal B de prueba está desfasado 90° respecto al A.

### Filtros activos

En `examples/active-filters.csin`, pulsa **Simular** en la barra del esquemático o usa ⌘R. Esa misma acción detiene el circuito. Los instrumentos comparten la simulación del esquema y pueden abrirse o cerrarse mientras el motor sigue calculando. Los ajustes pendientes de los instrumentos abiertos se validan juntos al arrancar.

- **En vivo** muestra el tiempo simulado acumulado. El motor calcula muestras nuevas por bloques y conserva el estado eléctrico entre ellos. El reloj de la pantalla puede avanzar más despacio que el tiempo real. La traza de una señal periódica se ve estable si el disparo está sincronizado.
- Los cambios válidos del generador se incorporan durante la simulación, con una espera breve al escribir. Puedes cambiar la frecuencia en FGEN1 sin volver a iniciar el circuito. El ajuste automático del paso tiene en cuenta la frecuencia mayor de la hoja.
- **Pausa** congela la vista de ese osciloscopio. **Reanudar** vuelve a los datos actuales. En modo **Único**, **Armar** espera un nuevo disparo. Ninguno inicia el circuito. **Autoescala** ajusta la posición, la escala vertical de cada canal con datos y la base de tiempo según el periodo medido.
- Para calcular un intervalo fijo y verlo bajo el esquema, usa **Herramientas → Transitorio**. Los análisis de CA y barridos también son finitos. La exportación CSV durante la adquisición continua incluye la ventana disponible con sus tiempos de simulación.
- Al insertar un generador se proponen 5 V de pico y 1 kHz. Con el circuito detenido, **Vista previa** dibuja el periodo configurado sin enviarlo al osciloscopio. En el transitorio el generador muestra el voltaje simulado entre sus terminales positivo y negativo. En el formato de proyecto, el terminal 2 es positivo. En el ejemplo ambos generadores tienen ese terminal conectado a tierra, así que la entrada de cada filtro tiene el signo opuesto al indicado en su generador.
- En XSC1 y XSC2, ajusta el tiempo por división en **Base de tiempo**. Usa los cursores para medir diferencias de tiempo y voltaje. Fourier, UART, I²C y SPI de dos canales conservan las muestras al abrir el análisis. Para SPI de cuatro señales, elige las redes SCK, MOSI, MISO y CS y pulsa **Iniciar captura**. Arranca la simulación desde el esquema. **Decodificar** detiene la adquisición de hasta 65 536 muestras y conserva la tabla. Las tablas muestran hasta 300 filas, con exportación completa a CSV. Cada canal muestra la amplitud pico a pico y estima la frecuencia a partir de cruces ascendentes de la señal visible. Para ver una señal sin esperar un cruce del nivel de disparo seleccionado, usa el modo **Auto**.
- El brillo de cada LED representa la media de su corriente directa durante la segunda mitad de la captura. Las sondas, el cursor y el CSV conservan valores instantáneos. A 1 kHz y 10 V de pico, LED1 conduce y LED2 queda apagado. Prueba 100 kHz en ambos generadores para ver el efecto inverso.

Para verificar el corte de cada etapa, compara su salida con la entrada senoidal. Con los dos pares de componentes iguales dentro de cada etapa y el operacional en seguidor, la respuesta Sallen-Key tiene Q = 0,5. En la frecuencia natural de cada filtro la amplitud es el 50 % de la entrada. El corte de media potencia (70,71 % de amplitud) está en 18,29 kHz para el pasa bajos y en 63,41 kHz para el pasa altos. El brillo de los LED depende de su corriente y de la amplitud de entrada. El barrido muestra dBV referidos a 1 V RMS y la ganancia en dB se obtiene restando los dBV de la entrada a los de la salida. El TL082 de la vista previa usa una ganancia constante y no modela todas las limitaciones del dispositivo físico. Véanse las secciones 3.4 y 4.4 de [Analysis of the Sallen-Key Architecture, Texas Instruments](https://www.ti.com/lit/an/sloa024b/sloa024b.pdf).

### Atajos

| Comando en macOS | Acción |
| --- | --- |
| ⌘⇧H · ⌘⇧E · ⌘⇧P · ⌘⇧I | Inicio, Esquemático, PCB, Microelectrónica |
| ⌘N · ⌘O · ⌘S · ⌘⇧S | Nuevo, abrir, guardar, guardar copia |
| ⌘C · ⌘X · ⌘V · ⌘D | Copiar, cortar, pegar, duplicar la selección del esquema |
| ⌘Z · ⌘⇧Z o ⌘Y | Deshacer y rehacer |
| ⌘A | Seleccionar todos los componentes y cables |
| ⌘T · ⌘L | Añadir hoja y limpiar la hoja activa |
| ⌘R · ⌘K | Simular o detener y conmutar los relojes |
| ⌘I · ⌘W | Propiedades y cerrar la ventana enfocada |
| W · Esc · F o ⌘0 | Cable, cancelar y restablecer el zoom |
| ⌘+ · ⌘− | Girar la selección del esquema a derecha o izquierda |

## Herramientas de PCB

Con una placa activa, abre **Herramientas** en la barra de menús.

- **Importar imagen de serigrafía** convierte la imagen en una cuadrícula de tinta. El blanco de la vista previa representa tinta y el negro queda libre. Ajusta el ancho, el tamaño de celda, el umbral de 0 a 256 y la inversión. La capa posterior se previsualiza en espejo. **Aceptar** centra la imagen y **Colocar** permite elegir su posición. Los archivos se limitan a 64 MiB, 16 megapíxeles y 4096 píxeles por eje en JPEG. La cuadrícula admite 1024 celdas por eje. La imagen se guarda dentro del archivo de placa.
- **Reglas por red** permite elevar los mínimos de separación, ancho y taladro. Desactiva la casilla para volver a las reglas generales. Cambiar las reglas conserva las pistas existentes.
- **Apilado físico** define de 2 a 16 capas de cobre. Revisa los dieléctricos al cambiar el número de capas. El editor rechaza quitar capas que todavía usan pistas, zonas o extremos de vías. Selecciona la capa exterior o interna para unir pads o vías de una misma red. La herramienta rápida de vía pasante atraviesa el apilado. Para otros tramos usa el menú Herramientas.
- **Impedancia de pista** usa el apilado aceptado, incluso antes de guardar. Primero especifica la permitividad relativa de los dieléctricos en **Apilado físico**. Selecciona un plano para pistas exteriores o dos planos equidistantes para una interior. Una separación de cero calcula la impedancia individual. Una separación positiva añade la diferencial. La estimación AN-905 supone planos continuos y omite la máscara de soldadura.

- **Añadir conector de salida** ofrece dos borneras y cuatro cabezales de uno a cuatro pines. Elige la red de cada pin y las coordenadas de la huella. Usa **Zonas de cobre** para crear o modificar un polígono. Escribe los vértices en mm, por ejemplo `0,0; 60,0; 60,40; 0,40`. De forma predeterminada cubre el contorno. Se pueden configurar exclusión, separación, prioridad, alivio térmico y eliminación de islas.
- **Ajustar longitud de pista** requiere seleccionar una pista y elegir una longitud mayor. **Par diferencial** une dos redes con dos pads cada una sobre la capa elegida. **Enrutado automático** prueba rutas directas y desvíos. Activa **Permitir vías pasantes** para conectar capas diferentes o salvar obstáculos por otra capa. Revisa las conexiones restantes y deshaz el lote si hace falta.
- **Empujar pistas y vías** habilita desplazamientos al trazar entre terminales. La vista previa muestra el cobre propuesto al pasar por el destino. El segundo clic aplica el lote y Esc cancela antes de confirmar. Se conservan extremos, contactos, vías láser, pads y elementos bloqueados. La búsqueda local tiene un alcance de 3 mm, hasta 10 niveles y un presupuesto de 4096 intentos por ruta.
- **Reglas de placa** configura los mínimos globales en milímetros. **DRC → Ejecutar DRC** separa errores de avisos. Comprueba contorno, márgenes, geometría de pads, vías y pistas, capas, taladros, cortos, separación por red, zonas rellenas, exclusiones, pistas aisladas y conexiones sin trazar. Una comprobación interrumpida se marca como error. El informe muestra hasta 2000 detalles. Para automatizar la revisión usa `--pcb-drc placa.kpcb`. Los códigos de salida son 0 si solo hay avisos o el diseño pasa, 1 si falla la apertura y 2 si el DRC detecta errores. Verifica también las reglas de tu fabricante.

### BGA y microvías

1. Define el contorno, las reglas del proceso y el apilado. Para reproducir la prueba dogbone usa cuatro capas, 0,035 mm de cobre, 0,08 mm de dieléctrico exterior, separación y ancho mínimo de 0,10 mm.
2. En **Herramientas → Importar mapa BGA** elige un CSV UTF-8 con `ball,x_mm,y_mm,net`. Las coordenadas son locales y se centran en X e Y. Se admiten hasta 512 bolas con etiquetas únicas de uno a cuatro caracteres alfanuméricos ASCII. Las redes vacías se omiten en el escape. La prueba usa paso de 0,8 mm y pads de 0,32 mm.
3. Selecciona la huella y abre **Escape BGA**. Elige In1.Cu y 0,125 mm de ancho para el ejemplo. Activa láser para microvías. Sin via-in-pad se usa una pista corta entre bola y vía. Con via-in-pad se insertan etapas adyacentes rellenas de cobre desde la cara de montaje hasta una capa interna. Por defecto se cancela si alguna bola con red queda bloqueada. Puedes aceptar un resultado parcial. Continúa trazando desde el extremo libre en la capa de destino.
4. **Vías ciegas, enterradas y láser** permite colocar una vía por red, posición y capas. El modelo láser requiere un taladro de 0,075 a 0,150 mm, anillo mínimo de 0,050 mm y profundidad de cada etapa menor o igual al diámetro del taladro. La opción via-in-pad exige que el disco quepa en un pad SMD de la misma red y cara. Los ejemplos verifican geometría digital y archivos de salida. Confirma los límites físicos con tu proveedor.

### Fabricación con Rust

### Visor 3D

Asocia un archivo STEP o STP a la huella, ajusta su rotación y desplazamiento y guarda la placa. El archivo KPCB conserva la malla. En **Vista 3D**, **Montaje** muestra los componentes, los rellenos exteriores bajo la máscara, las pistas, las perforaciones y la serigrafía. El selector permite aislar F.Cu, B.Cu y las capas internas presentes. Las islas respetan las prioridades, las separaciones, los alivios térmicos y las exclusiones de fabricación. Los taladros abiertos solo aparecen donde atraviesan la capa. **Actualizar placa** conserva la capa elegida si todavía existe.

El importador admite caras analíticas y superficies Bézier, B-spline y NURBS recortadas con nudos sujetos en ambos extremos. La malla es una aproximación de visualización. Las superficies periódicas libres, los recortes que no se pueden proyectar y las geometrías fuera de los límites pueden rechazarse. Se admiten hasta 32 MiB por STEP y 60 000 triángulos por componente. El cálculo de los triángulos y el búfer de profundidad se hace en CPU. La aplicación acelerada presenta el resultado y dibuja la interfaz con Metal.

### Archivos de fabricación

**Archivo** exporta Gerber y Excellon, CNC, ODB++, DXF, IPC-D-356A, la lista de materiales y STEP. La impresión de cobre permite elegir capa, espejo y contorno. Para la transferencia imprime al 100 %. El PDF tiene un margen de 10 mm por lado. El panel de impresión del sistema está disponible en macOS. CNC exige taladros pasantes.

El ejecutable abre y exporta KPCB directamente. La opción `--pcb-export` acepta `gerber` y `cnc` (ZIP), `odb` (TGZ), `ipc` (D356), `dxf`, `step`, `bom` (CSV), `front` y `back` (PDF). Avisa de problemas de revisión en la terminal y rechaza sobrescribir archivos. El siguiente ejemplo presupone un directorio de salida existente.

```sh
"/Applications/NODALAB Rust.app/Contents/MacOS/nodalab-desktop" --pcb-export gerber placa.kpcb placa.zip
cargo test --manifest-path desktop/Cargo.toml --locked pcb34
cargo test --manifest-path desktop/Cargo.toml --locked pcb35
```

Las ocho pruebas `pcb34` y las once pruebas `pcb35` se ejecutan en Rust. Para guardar también las capturas y los archivos, asigna a `NODALAB_TEST_OUTPUT` un directorio de pruebas vacío. El script de comparación con el escritorio anterior es opcional.

## Alcance

**Bode / Función de transferencia** usa una copia de la hoja, con la fuente seleccionada a 1 V RMS y las otras excitaciones de CA anuladas. Elige salida y referencia, de 10 a 5000 puntos y escala lineal o logarítmica. La ganancia está en dB. El cruce de −3 dB se mide respecto al primer punto, como en el diálogo de Qt. Para un pasaaltas o pasabanda activa **−3 dB desde la ganancia máxima**. Incluye toda la banda de paso en el barrido. El máximo corresponde a los puntos calculados y solo se muestran cortes con cruce dentro del intervalo. El modo de zoom por área permite delimitar una región de la gráfica y el desplazamiento permite arrastrar los dos ejes. El pellizco sobre las curvas ajusta la escala de frecuencia. Usa el margen izquierdo para ajustar el eje vertical de cada gráfica. El cálculo de ruido admite una resistencia de fuente y una carga de salida. **Barrido de fuente CC** permite recorrer una fuente V o I en ambos sentidos y exportar la tabla. Ambos análisis dejan intacto el circuito.

En el ejemplo de factor de potencia, abre **Resultados → Ver triángulo de potencias** o **Herramientas → Triángulo de potencias**. El análisis toma una instantánea de las fuentes senoidales de la hoja sin iniciar ni detener la simulación. Con una sola fuente, la corrección se calcula para su tensión eficaz real y también muestra el valor normalizado a 1 V RMS. Este análisis usa fasores para una frecuencia común y no mide el FP verdadero de señales con distorsión.

**Barrido CA** usa 201 frecuencias logarítmicas. Calcula el punto de operación una sola vez y conserva las excitaciones de CA del esquema. La magnitud en dBV se refiere a 1 V RMS. La fase corresponde al voltaje diferencial respecto de la referencia de fase de la simulación. Para medir ganancia con una sola excitación, configura una fuente de 1 V RMS y 0° y anula las demás excitaciones de CA. Una entrada del osciloscopio sin conexión se muestra sin lectura. Los canales A y B corresponden a los pares 1–2 y 3–4.

La adquisición continua se activa en circuitos con fuentes periódicas, osciloscopios, temporizadores, perfiles de sensores, autocalentamiento o relojes digitales habilitados. Los circuitos estáticos en CC se resuelven al iniciar y al cambiar parámetros. Un cambio de topología puede reiniciar el estado.

El transitorio analógico usa integración trapezoidal para excitaciones senoidales y Euler implícito para el arranque, pulsos, relés, temporizadores y circuitos sin excitación senoidal. Usa paso fijo y hasta 16 384 intervalos, con un presupuesto de 500 000 pares de componente e intervalo. Los barridos y transitorios analógicos admiten hasta 160 elementos y 100 nodos. En circuitos mixtos compatibles, las salidas digitales excitan la parte analógica como fuentes ideales y las entradas digitales leen el último paso aceptado. Los niveles y los retardos del modelo no reproducen todas las características de un dispositivo físico. Quedan pendientes la integración completa de placas y firmware con el circuito, los conversores de señal y la compatibilidad con modelos SPICE externos.

En PCB se pueden editar huellas, rutas y capas y revisar el montaje en 3D. La verificación con una fábrica y el soporte de todo el estándar STEP quedan fuera del alcance del visor. En Microelectrónica, la edición, la comprobación local y el transitorio genérico funcionan sin PDK. Para ejecutar DRC, LVS y PEX de SG13G2 consulta la [guía de verificación](../docs/rtl-asic.md#diseño-interactivo-en-microelectrónica).

## Validación

```sh
cargo fmt --manifest-path desktop/Cargo.toml --check
cargo clippy --manifest-path desktop/Cargo.toml --locked --all-targets
cargo test --manifest-path desktop/Cargo.toml --locked
```

Para comprobar la compatibilidad con la aplicación actual, instala sus dependencias en un entorno de desarrollo, ejecuta `python scripts/build_native.py` y después `python scripts/check_rust_interop.py`. La prueba compara los valores de inserción, la tabla del subcircuito LOGICA y cuatro variantes de lógica generada al reabrirlas en Qt, los barridos en ambos filtros activos contra el diálogo de Bode original, la respuesta RC, el ruido integrado, el barrido de CC, la corrección de potencia y la captura SPI sincronizada. Abre las copias generadas por Rust con los lectores del proyecto y comprueba sondas, configuración de hardware, huellas, redes, serigrafía y geometría GDSII. En Unix también envía las mismas tramas a los dos lectores mediante pares de puertos virtuales. Compara tiempos, voltajes calibrados, disparo, puntos visibles, frecuencia, Vpp, media y RMS. El ensayo con puertos virtuales no valida los controladores USB, el reloj ni la precisión del ADC de una placa física.

Al actualizar la biblioteca de componentes, ejecuta `python scripts/export_rust_catalog.py` en ese entorno y revisa los cambios en los cuatro archivos JSON de `desktop/src/`.

## Distribución

Para generar el perfil con Metal y verificar los avisos usa `sh scripts/build_rust_macos.sh --check-release`. El perfil de distribución por CPU para Apple Silicon se construye con `sh scripts/build_rust_macos.sh --distribution` y exige el control de avisos. Usa una ruta vacía mediante `NODALAB_RUST_APP_PATH`. Consulta los [alcances y las verificaciones](LICENCIAS.md).

El paquete local incluye `Contents/Resources/Licenses/inventory.json`. El inventario se genera para la plataforma de compilación e incluye dependencias de construcción. Revisa las listas `pending_upstream_notices` y `pending_attribution_review` antes de publicar. Las fuentes complementarias están registradas en [notices/sources.json](notices/sources.json). La firma local sirve para las pruebas de desarrollo.


### Comprobación local en macOS

Para aislar preferencias, recientes y subcircuitos de prueba define `NODALAB_PROFILE_DIR` con una ruta absoluta. El auxiliar AVR sigue siendo accesible desde la carpeta habitual. Ejecuta desde la raíz las pruebas básicas y, si dispones de Metal y del auxiliar, las optativas.

```sh
cargo test --locked --release --manifest-path desktop/Cargo.toml
cargo test --locked --release --manifest-path desktop/Cargo.toml bode_curves_metal -- --ignored
cargo test --locked --release --manifest-path desktop/Cargo.toml real_avr -- --ignored
```

Las pruebas de Python verifican la aplicación de referencia y las funciones del motor que esa aplicación usa. Para incluir las pruebas de HDL cuando las herramientas están instaladas en las carpetas locales de NODALAB, ejecuta desde el entorno de desarrollo de PyQt6 lo siguiente.

```sh
PATH="$HOME/.nodalab/eda/icarus/bin:$HOME/.nodalab/eda/verilator/bin:$PATH" QT_QPA_PLATFORM=offscreen python -m pytest -q
```

La comparación directa entre Qt y Rust se ejecuta por separado con `python scripts/check_rust_interop.py`. La aplicación Rust instalada funciona sin abrir el entorno de Python.
