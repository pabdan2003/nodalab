# SystemVerilog, cosimulación RTL y verificación ASIC

En **Tools** se abren proyectos JSON. Las rutas relativas se resuelven desde el archivo JSON. Los procesos usan carpetas de trabajo independientes y guardan sus archivos de salida allí. Ejecuta bancos de prueba y decks que conozcas.

## Flujo EDA en el escritorio Rust

Desde la compilación 39 abre **Microelectrónica → Flujo EDA…**. **Jerarquía actual** toma una copia de los cambios sin guardar. **Inspeccionar GDSII…** acepta un archivo de hasta 64 MiB y muestra celdas superiores, referencias, capas, recuentos, ciclos y referencias ausentes. **Abrir VCD…** muestra los alias, el ancho y las transiciones con su escala temporal. Ambas inspecciones conservan el documento abierto.

Para ejecutar un proyecto elige su tipo y abre un JSON de hasta 1 MiB. Las rutas relativas se resuelven junto al proyecto. Comprueba los ejecutables y las fuentes antes de pulsar **Elegir destino y ejecutar…**. Usa proyectos de confianza porque las herramientas externas pueden ejecutar scripts y configuraciones del proyecto. Se crea una subcarpeta nueva en el destino para cada ejecución, incluso cuando falla.

| Proyecto | Herramientas | Resultado |
| --- | --- | --- |
| [Banco SystemVerilog](../examples/rtl-cosimulation/testbench.json) | Icarus Verilog o [Verilator con cobertura](../examples/rtl-cosimulation/coverage.json) | Compilación, ejecuciones por semilla y acceso a las trazas generadas |
| Verificación ASIC | KLayout y PDK local. KPEX para extracción | DRC, LVS y apertura del netlist con **Simular PEX…** según la etapa |
| Síntesis RTL | Yosys y biblioteca Liberty local | Netlist mapeado y estadísticas |
| Colocación y enrutado | GNU Make y OpenROAD-flow-scripts configurado | Informes y acceso a la jerarquía GDSII generada |
| [Red de alimentación](../examples/asic/power-grid.json) | Motor integrado | Caída IR y límites de corriente. El [ejemplo transitorio](../examples/asic/power-reliability.json) incluye calentamiento y electromigración |

El panel conserva los últimos 12 trabajos e inspecciones del documento durante la sesión. Puedes volver al diseño mientras el trabajo sigue en segundo plano. Las marcas de tiempo indican cuándo comenzó cada proceso. Al terminar, revisa **Solo incidencias**, exporta el registro o abre la carpeta de salida. Los archivos del trabajo permanecen en el disco al cerrar el documento. El panel acepta un trabajo a la vez.

Para probar **Esquemático RTL…**, abre antes [register.csin](../examples/rtl-cosimulation/register.csin) en Esquemático y carga [schematic-rtl.json](../examples/rtl-cosimulation/schematic-rtl.json) con **RTL nativo…**. Cambia LS1 entre ciclos. La tabla muestra DIN y DOUT por muestra y el registro incluye las tensiones bajo carga. En proyectos con varios relojes se avanza al próximo flanco. X identifica un estado desconocido y Z una salida en alta impedancia cuando la informa el simulador.

## Banco de prueba SystemVerilog

Usa **Run SystemVerilog testbench…** y abre [testbench.json](../examples/rtl-cosimulation/testbench.json). El proyecto identifica el módulo `top` y la lista ordenada de `sources`. Opcionalmente admite directorios `includes`, argumentos `args` de VVP y `timeout` en segundos por proceso. Icarus compila en modo SystemVerilog y VVP informa fallos de compilación, `$fatal`, `$stop` y tiempo agotado. El visor abre los VCD generados directamente en la carpeta de salida. Para vectores de estímulo durante la simulación, usa rutas absolutas pasadas como plusargs a tu banco de prueba. [Opciones de Icarus](https://steveicarus.github.io/iverilog/usage/command_line_flags.html) · [Opciones de VVP](https://steveicarus.github.io/iverilog/usage/vvp_flags.html)

Instala `iverilog` y `vvp` o indica sus rutas con esas claves en el proyecto. Para cobertura y aserciones concurrentes, selecciona `"backend": "verilator"` y abre [coverage.json](../examples/rtl-cosimulation/coverage.json). `seeds` ejecuta cada semilla en una carpeta diferente. Verilator instrumenta cobertura y habilita su subconjunto de SVA. NODALAB conserva los datos por ejecución, fusiona los resultados a LCOV (`coverage.info`) y reporta cada fallo. Icarus conserva la lógica de cuatro estados y ejecuta aserciones inmediatas. Pendientes cocotb, UVM y las construcciones SVA fuera del subconjunto de Verilator. [Cobertura de Verilator](https://verilator.org/guide/latest/exe_verilator_coverage.html)

## Cosimulación RTL

Abre [register.csin](../examples/rtl-cosimulation/register.csin) y, desde **RTL schematic co-simulation…**, selecciona [schematic-rtl.json](../examples/rtl-cosimulation/schematic-rtl.json). Cambia el estado lógico `DIN` y pulsa **Advance one clock cycle**. `DOUT` muestra el dato capturado por el registro. La sesión conserva estado, así que puedes cambiar el estímulo entre avances sin reiniciar el módulo.

El puente de Rust resuelve DC, toma las entradas por umbral y avanza el reloj del módulo. Vuelve a resolver DC con sus salidas después de las asignaciones no bloqueantes. Cada salida 0/1 maneja la red con 1 Ω de impedancia y el nivel alto configurado. Las salidas X/Z se conservan en los resultados digitales y liberan el driver analógico. Una entrada sin voltaje conocido llega a RTL como X. `nets` va del bit menos significativo al más significativo. El reloj de la sesión se define con `clock` y `half_period_ns`. El periodo completo es dos veces el semiperiodo, con una muestra 1 ps después de cada flanco de bajada.

[multi-clock.json](../examples/rtl-cosimulation/multi-clock.json) configura varios puertos de reloj con `half_period_ps` y un primer flanco opcional `first_edge_ps`. Rust agrupa flancos simultáneos y resuelve las redes DC en cada evento. Con `"firmware": "MCU1"` también se avanza el Intel HEX de esa placa AVR desde el mismo diálogo. Los flancos anteriores al fin de la instrucción ven los GPIO previos. Si el flanco coincide con el fin de la instrucción, se aplica primero la salida AVR. Se conserva el cálculo DC y el paso AVR por instrucción. Quedan la dinámica analógica dentro de un paso, el estado de CPU dentro de cada instrucción y el soporte de otras familias.

## Verificación ASIC con IHP SG13G2

Usa **Run ASIC verification…** con KLayout de consola y un checkout de [IHP Open PDK](https://github.com/IHP-GmbH/IHP-Open-PDK). Para PEX se requiere también KPEX con el subcomando `extract`. Rust comprueba que el checkout y los decks de KLayout coincidan con el commit de `revision`. La extracción usa los coeficientes de SG13G2 de la instalación de KPEX.

```json
{
  "pdk": "/ruta/IHP-Open-PDK/ihp-sg13g2",
  "revision": "COMMIT_COMPLETO_DE_40_CARACTERES",
  "layout": "layout.gds",
  "schematic": "layout.cdl",
  "top": "my_cell",
  "stage": "all",
  "drc": "full"
}
```

Puedes indicar explícitamente los ejecutables `klayout` y `kpex`. El campo `stage` admite `drc`, `lvs`, `pex` o `all`. El modo `full` ejecuta los decks base, máximo, densidad y antena. El modo `core` ejecuta el base. Los marcadores `.lyrdb` y la comparación `.lvsdb` se abren en KLayout. La extracción 2.5D con `RC` escribe `parasitics.spice`. En la etapa `pex` puedes indicar `pex_lvsdb` con una base generada por el deck de extracción de KPEX. Esa opción permite calcular R/C sin volver a abrir el GDS ni ejecutar KLayout. `flow.json` registra el PDK, la celda, la versión de KLayout y el resultado de cada etapa.

El modo por proyecto verifica un archivo GDSII. El editor permite verificar directamente la celda activa. La cobertura de los decks y el cierre de fabricación se documentan por separado en la [ruta de NODALAB](eda-roadmap.md). [Modo por lotes de KLayout](https://www.klayout.de/command_args.html) · [Extracción con KPEX](https://iic-jku.github.io/kpex-website/doc/doc.html)

Para automatizar los trabajos, ejecuta `python -m nodalab.engine.native_eda_jobs testbench testbench.json resultados` o usa `asic`, `synthesis`, `physical` o `power` con el proyecto correspondiente. El comando devuelve 1 si falla una comprobación o existe una infracción de DRC, y 2 si falla la configuración.

### Diseño interactivo en Microelectrónica

#### Escritorio Rust desde la compilación 40

1. Abre [INV.gds](../examples/asic/mask-inverter/INV.gds) y selecciona **INV** en **Geometría → Celda**. Con **MOS…** elige el tipo, ancho por dedo, longitud, número de dedos y coordenadas en µm. **Dimensiones…** usa nm para los rectángulos. Edita el diseño y utiliza **Guardar copia…** para conservar el original. El historial de cambios abarca todas las celdas. Al modificar una celda compartida cambian sus instancias.
2. Para conectar terminales homónimos en una biblioteca con unidad de 1 nm, pulsa **Geometría → Enrutar redes**. Marca **Incluir celdas referenciadas** para recorrer la jerarquía. El enrutado Metal1–5 usa anchos de 200 a 2000 nm y busca conexiones por nombre dentro de cada celda. Comprueba los nombres antes de enrutar.
3. En **Verificación**, **Comprobar** revisa dimensiones y redes locales. **Anchos y redes en vivo** permite hacerlo al editar. **Leer informe…** abre informes guardados. Pulsa un diagnóstico con coordenadas para localizarlo. Si hay varias instancias se muestra una de ellas. El lector de LYRDB toma hasta 500 marcas por informe y el panel presenta bloques de 100 entradas a partir de la selección.
4. Para comprobaciones externas instala KLayout en `~/.nodalab/bin/klayout`, `~/.nodalab/eda/klayout-console/klayout` o `/Applications/klayout.app/Contents/MacOS/klayout`. Se necesita la revisión limpia `e73adb4045731ddec21634146d536380057f6a26` del IHP Open PDK en `~/.nodalab/eda/ihp-open-pdk`. PEX usa además `~/.nodalab/eda/kpex/bin/kpex`. **DRC básico en vivo** es opcional. Tras 350 ms de inactividad comprueba el deck base. **DRC** incluye además máximos, densidad y antena.
5. Abre **Referencia LVS…**, carga [INV.cdl](../examples/asic/mask-inverter/INV.cdl) o pulsa **Plantilla de inversor** y revisa los puertos. La plantilla presupone un inversor simple y toma W y L del propio diseño. Para detectar cambios de tamaño utiliza una referencia independiente. **Usar referencia** conserva el texto por celda durante la sesión. Utiliza un CDL autocontenido porque la verificación se ejecuta en un directorio temporal.
6. Pulsa **Todo** y luego **Simular última extracción → Simular**. El transitorio utiliza el modelo genérico de NODALAB. Los parásitos proceden de la extracción externa. El flujo local admite también una red ya extraída o el inversor de demostración sin herramientas externas.

En el inversor de ejemplo, **Reparar PMOS · pSD** eliminó dos infracciones de cobertura y dejó nueve de densidad. Ambos diseños pasaron LVS y produjeron 26 resistencias y 67 capacitancias. KPEX trató el pozo N como conexión ideal al faltar la resistencia de hoja. Estos resultados no certifican fabricación.

#### Interfaz anterior en Qt

Abre **Microelectrónica** con ⇧⌘I en macOS o Ctrl+Mayús+I en Linux. Para repetir la prueba abre [INV.gds](../examples/asic/mask-inverter/INV.gds) y elige la celda INV. El editor trabaja con el PDK instalado en `~/.nodalab/eda/ihp-open-pdk/ihp-sg13g2` y comprueba la revisión `e73adb4045731ddec21634146d536380057f6a26`. El flujo por proyecto permite indicar otras rutas.

- **MOS** crea una instancia de una celda reutilizable de baja tensión. W es el ancho por dedo. L, W y las coordenadas usan una cuadrícula de 5 nm en diseños con unidad de 1 nm. El contacto de cuerpo queda a la izquierda, la compuerta común arriba y los contactos de fuente y drenador se alternan. Cablea explícitamente el cuerpo y las columnas que deban unirse. Comprueba la distancia a los contactos de pozo en dispositivos anchos.
- En Metal1–5 selecciona el tipo 0 y pulsa **Autorruteo**. Marca dos puntos de la misma red. La búsqueda Manhattan evita las cajas de los otros conductores de esa capa y penaliza los codos. No deduce la conectividad de un esquema ni inserta vías. **Terminal** añade texto de puerto de tipo 25 sobre el metal.
- **DRC en vivo** anticipa anchos mínimos al dibujar y lanza el deck base de KLayout tras 350 ms de inactividad. Elige una marca para centrarla. Se muestran hasta 500 marcas localizables. El botón **DRC** ejecuta los cuatro decks sobre una copia del estado actual.
- Para **LVS** selecciona [INV.cdl](../examples/asic/mask-inverter/INV.cdl). **PEX** extrae la red RC. En los resultados pulsa **Simular PEX**. Con A como entrada, Y como salida, VDD a 1,2 V, VSS a tierra y período de 1 ns, Y invierte A. El ejemplo pasó el deck base y LVS, con 26 resistencias y 67 capacitancias extraídas. Es una celda aislada sin relleno global.
- **Escritorio Rust.** En Microelectrónica abre **Simular PEX…** y selecciona un archivo ya extraído. Admite un subcircuito plano de tres o cuatro puertos con R y C, o de cuatro puertos con MOS. Presupuesto de 512 KiB, 128 posiciones de nodo y 4096 dispositivos. Las etiquetas SG13G2 se interpretan por polaridad y geometría. Se utiliza el modelo genérico de NODALAB.
- **Flujo de diseño** permite ejecutar los proyectos de banco RTL, síntesis y colocación y ruteo descritos en esta guía.

### Ruteo multicapa y caracterización externa de referencia

Abre [INV-open.gds](../examples/asic/multilayer/INV-open.gds), elige INV y pulsa **Rutear redes** con ancho de 200 nm. Las etiquetas de **Terminal** del mismo nombre en la celda activa definen una red. La herramienta comprueba qué terminales ya están unidos, busca rutas entre islas por Metal1–5 y genera Via1–4 con metal de aterrizaje. Revisa continuidad y conflictos de nombres antes de guardar el cambio como una operación de deshacer. Comprueba los resultados con DRC y LVS usando [INV.cdl](../examples/asic/mask-inverter/INV.cdl). El [segundo ejemplo](../examples/asic/multilayer/ports.gds) incluye dos redes de tres terminales.

El ruteador de celdas usa obstáculos rectangulares conservadores y orden secuencial. Una ruta puede bloquear a otra. No reubica rutas previas. Admite hasta 3000 conductores y 256 terminales de celda, sujeto al presupuesto de búsqueda. No sustituye la implementación de bloques digitales con OpenROAD.

**Demostración independiente.** Abre **Verificación → Inversor CMOS genérico → Simular** en la versión Rust. El ejemplo integrado tiene dos transistores, dos resistencias y dos condensadores. La opción `--check-mos` comprueba cinco variantes y una muestra estadística sin modelos externos. El ejemplo extraído con 26 R y 67 C se utiliza en las pruebas. [Alcance y licencias](mos-runtime.md).

**Caracterización opcional para desarrollo.** Este puente queda excluido del escritorio Rust. Para probarlo desde el código fuente, usa `python scripts/build_native.py --external-psp` y la revisión del PDK indicada arriba con los directorios `ihp-sg13g2/libs.tech/ngspice` y `ihp-sg13g2/libs.tech/verilog-a`. Instala ngspice con OSDI y OpenVAF-Reloaded. Desde `ihp-sg13g2/libs.tech/verilog-a` compila para la arquitectura local. Después de la prueba vuelve a compilar con `python scripts/build_native.py`.

```sh
mkdir -p "$HOME/.nodalab/eda/psp"
for model in psp103 psp103_nqs; do
    openvaf-r -D__NGSPICE__ -o "$HOME/.nodalab/eda/psp/$model.osdi" "psp103/$model.va"
done
```

**Validación reproducible.** Desde la raíz del proyecto ejecuta `NODALAB_TEST_PSP=1 python -m pytest tests/test_multilayer.py`. El inversor ruteado conectó cuatro redes con dos vías. DRC básico limpio, LVS coincidente y 21 resistencias y 56 capacitancias extraídas. En ngspice 47 a 27 °C y 1,2 V se midió el cruce de 0,6 V del segundo ciclo con período de 1 ns, flancos de 10 ps y sin carga externa. Se contrastó con ngspice usando directamente el subcircuito extraído y el mismo parámetro poslayout.

| Esquina | Salida descendente (ps) | Salida ascendente (ps) |
|---|---:|---:|
| TT | 10,42 | 16,05 |
| SS | 12,60 | 19,79 |
| FF | 8,85 | 12,77 |
| SF | 11,27 | 14,58 |
| FS | 9,70 | 17,46 |

La comparación verifica la integración. Las cinco esquinas MOS comparten la misma red RC. La correlación con silicio medido, las esquinas independientes de extracción y la calificación de fabricación quedan fuera de esta prueba.

### Validación del piloto SG13G2

En macOS, el deck base aceptó una traza Metal1 de 1 µm y marcó una infracción al reducirla a 0,02 µm. El inversor de referencia `sg13g2_inv_1` pasó el LVS estricto. Al duplicar el ancho del NMOS en el esquemático, el LVS indicó una discrepancia. En el inversor aislado, los decks base, máximo y antena reportaron cero infracciones. Densidad reportó nueve marcadores. KPEX extrajo 25 resistencias y 57 capacitancias a partir del GDS. El meandro de referencia de Metal1 también se importó como subcircuito SPICE y, con una carga de 100 Ω y una entrada de 1 V, el resultado DC fue 0,708646 V, acorde con la resistencia extraída de 41,114 Ω. [PDK IHP SG13G2](https://github.com/IHP-GmbH/IHP-Open-PDK/tree/e73adb4045731ddec21634146d536380057f6a26/ihp-sg13g2)


## Síntesis y flujo físico

**Run RTL synthesis…** usa Yosys para mapear `top` y `sources` contra una `liberty` explícita. Guarda `mapped.v`, estadísticas de celdas y el registro del trabajo. El registro RTL del ejemplo se verificó en 12 flancos contra la netlist mapeada con la biblioteca IHP SG13G2 a 1,20 V y 25 °C. [Mapeo tecnológico en Yosys](https://yosyshq.readthedocs.io/projects/yosys/en/latest/using_yosys/synthesis/techmap_synth.html)

**Run ASIC placement and routing…** llama al objetivo `finish` de un OpenROAD Flow Scripts configurado. Especifica el checkout en `orfs`, el SHA completo en `revision`, la ruta `design_config`, el nombre de plataforma en `platform` y `DESIGN_NICKNAME` en `design`. Puedes elegir `make` explícitamente. El proyecto guarda el resultado en una carpeta nueva y recoge DEF, GDSII, Verilog, SPEF y métricas cuando el backend los escribe. [Configuración inicial para SG13G2](../examples/asic/register/config.mk) · [OpenROAD Flow Scripts](https://openroad-flow-scripts.readthedocs.io/en/latest/)

## Caída IR estática

**Analyze power-grid reliability…** resuelve un grafo resistivo en Rust a partir del voltaje de alimentación `supply_v`, los pads de tensión fija `pads`, las corrientes de carga en amperios `loads_a` y las resistencias de `segments`. Cada tramo puede indicar `area_um2` y un límite de densidad `max_a_per_cm2`. El informe lista caídas por nodo, corrientes por tramo y excesos de los límites proporcionados. También puedes dar `extracted_spice` y `subcircuit` para leer resistencias de un subcircuito plano de R/C de KPEX. El netlist extraído proporciona resistencias, mientras que límites y secciones físicas se suministran con la lista de tramos. [Ejemplo de red estática](../examples/asic/power-grid.json)

El meandro Metal1 extraído también se simuló en transitorio con 100 fF de carga. La constante de tiempo medida fue 4,1829 ps frente a 4,1879 ps calculados con la resistencia y capacitancia extraídas.

### Validación del registro ruteado en macOS Apple Silicon

El ejemplo IHP SG13G2 usa 20 µm de margen entre el núcleo y el borde para alojar la red de alimentación, y activa relleno metálico. OpenROAD `d7da51f` y ORFS `122fe36e0a435d654791eea9ac736360b24ab3b3` generaron GDSII, DEF, Verilog y SPEF. El ruteador detallado registró cero infracciones. KLayout reabrió el GDSII, confirmó LVS con el CDL del registro y la biblioteca de celdas y encontró siete infracciones de densidad. Los decks base, máximo y antena registraron cero infracciones. OpenSTA anotó todos los drivers del SPEF y obtuvo holguras mínimas de 8,791 ns en setup y 1,0837 ns en hold a 1,20 V y 25 °C. La netlist poslayout coincidió con el RTL en 12 flancos. Icarus anotó los retardos SDF y avisó que no admite las comprobaciones `TIMINGCHECK`.

Para el piloto de fiabilidad se exportó la red VDD de PDNSim, con 2075 resistencias, las fuentes en los puntos de alimentación y las cargas en los pines de las celdas. Con esos datos, el solver Rust obtuvo 9,92689 µV de caída máxima, frente a 9,92648 µV de PDNSim. La comparación cubre caída estática en esa red y esa esquina.

### Cierre del registro de referencia SG13G2

El [ejemplo de acabado](../examples/asic/register/finish_fill.py) añade geometría de relleno en Activ, GatPoly y Metal1–5 al GDSII del registro de 100 × 100 µm. Pasa DRC base, máximo, antena y densidad con cero infracciones. LVS coincide con el CDL y la biblioteca de celdas. KPEX extrae 15 189 resistencias y 90 204 capacitancias del GDSII corregido. La verificación conserva los límites de densidad del deck de IHP. [Guía de relleno de IHP](https://ihp-open-pdk-docs.readthedocs.io/en/latest/finishing/filler.html)

El [script de esquinas](../examples/asic/register/check_corner.tcl) recibe `PHYS` con el directorio de OpenROAD que contiene ODB, SDC y SPEF finales, y `CORNER_LIB` con una Liberty del PDK. Usa el SPEF de OpenROAD para las tres esquinas de celdas. KPEX se ejecutó de forma independiente sobre el GDSII acabado. Para calificación de fabricación queda integrar en STA ese acoplamiento de relleno y la extracción RC de esquina.

| Esquina de celdas | Setup (ns) | Hold (ns) |
|---|---:|---:|
| Fast, 1,32 V, −40 °C | +8,859 | +1,056 |
| Típico, 1,20 V, 25 °C | +8,791 | +1,084 |
| Slow, 1,08 V, 125 °C | +8,671 | +1,128 |

### Caída IR dinámica, corrientes y temperatura

El trabajo de fiabilidad admite un bloque opcional `transient`. `step_s` fija el paso. Cada entrada de `frames` mantiene sus `loads_a` absolutas durante `steps` pasos. Una carga omitida vale cero en ese tramo. El circuito eléctrico parte de la solución DC de `loads_a` del nivel superior. `probes` recoge las caídas por muestra y `capacitors` añade capacitores entre nodos o respecto a `0`. Con un subcircuito R/C plano `extracted_spice`, la simulación también lee las capacitancias extraídas. En la red VDD del registro se mantuvieron quietas las redes externas al calcular el efecto de su acoplamiento. Un pulso de 100 µA produjo 0,538 mV de caída máxima. La comparación con SciPy utilizó el mismo paso de 1 ps.

Un tramo puede declarar `sg13g2` con `layer` y, para metal, `width_um`. En vías y contactos cada tramo representa un corte. El informe contrasta la corriente con los límites publicados por IHP para 11 años a 105 °C y marca una temperatura por encima de esa referencia. Los segmentos sin geometría quedan sin calificación de proceso. [Especificaciones de proceso de IHP](https://ihp-open-pdk-docs.readthedocs.io/en/latest/process_specs/02_process_control_params.html#maximum-current-densities)

`thermal` define un modelo RC independiente por tramo con `resistance_k_per_w` y `capacitance_j_per_k`. Parte a `ambient_k` y responde al calor Joule. La temperatura alimenta la estimación de electromigración por Black con los parámetros de referencia suministrados por el usuario. Por defecto usa la resistencia eléctrica fija, supone una forma de onda repetida al extrapolar vida y requiere calibración para cada proceso y encapsulado. [Ejemplo con parámetros ilustrativos](../examples/asic/power-reliability.json)

### Calibración de fiabilidad

Ejecutar [el ejemplo sintético](../examples/asic/power-calibration.json) como proyecto de alimentación. Sustituir sus datos antes de evaluar un diseño. Los resultados quedan en `power-grid.json`.

* `transient.sg13g2_tcr` interpreta `ohms` como resistencia a 300 K. El punto inicial usa la temperatura ambiente. En cada intervalo se resuelve la red con la temperatura inicial de ese intervalo. TC1 vale 3400, 3500, 3700 y 3800 ppm/K para M1, M2–5, TM1 y TM2. Se rechazan temperaturas de esos metales fuera de −40 a 125 °C. Las vías y los tramos sin capa conservan resistencia fija. Una extracción R/C sin geometría admite el polo común, pero requiere identificar metales para aplicar TC1.
* `transient.package` requiere procedencia del montaje en `source`, θJA estacionaria en K/W y muestras [segundos, ΔT/P en K/W] de un escalón desde equilibrio. Mantener dados, placa, disipación y ventilación constantes. Usar al menos dos puntos crecientes por debajo de θJA en `fit` y reservar otros tiempos para `check`. Se ajusta ln(1 − Z/θJA) frente al tiempo por el origen. La pendiente es −1/τ y C = τ/θJA. Se rechaza el ajuste si el error absoluto supera `max_error_k_per_w`. El informe incluye la trayectoria `transient.package.junction_k`.
* El polo común recibe la suma de I²R y `extra_power_w` de cada intervalo (potencia adicional disipada, excluyendo esas pérdidas). El RC de cada tramo añade solo el calentamiento local sobre la unión. Reducir el paso y comparar resultados. Para ciclos repetidos simular hasta régimen periódico antes de interpretar extrapolaciones, que promedian toda la ventana incluida la puesta en marcha.
* En un tramo con geometría SG13G2, usar `sg13g2_stress` en lugar de `electromigration` para ajustar ensayos [K del conductor, A absolutos, horas de vida]. Registrar origen y el mismo estadístico de fallo en todas las filas. Usar una única geometría y mecanismo de fallo. Variar corriente y temperatura independientemente en al menos tres condiciones y reservar otras para comprobación. Se ajusta ln(vida) con intercepto libre frente a ln(Ilim/I) y (1/T − 1/378.15)/kB. Se exige que tanto vida calculada/observada como su inverso estén dentro de `max_error_factor`. La vida al límite se estima del ajuste. Evitar extrapolar fuera de las condiciones ensayadas.
* Los límites publicados de IHP corresponden a menos de 0,01 % de fallos en 11 años a 105 °C. Se comparan conservadoramente con el pico por línea o corte. No equivalen a la mediana de vida. Véanse [tablas 2.14–2.17](https://ihp-open-pdk-docs.readthedocs.io/en/latest/process_specs/02_process_control_params.html) y [condiciones A.v y A.af](https://ihp-open-pdk-docs.readthedocs.io/en/latest/process_specs/04_meas_cond.html).

El caso sintético recupera τ = 2 s, Ea = 0,72 eV y n = 1,8. La prueba contrasta calentamiento y enfriamiento con la solución analítica y comprueba el rechazo de datos inconsistentes. El pulso de 100 µA y 50 ps sobre VDD extraída del registro, con acoplamientos quietos, dio 0,537657 mV de pico. A paso de 1 ps la diferencia frente a SciPy fue inferior a 10⁻¹² V. Al reducir el paso a 0,5 ps el pico se mantuvo y el frente cambió hasta 29,84 µV. Este contraste comprueba el cálculo eléctrico. La validación física del montaje sigue pendiente.

#### Referencias externas de la entrega 6

Con datos del proveedor se puede sustituir `fit` en `transient.package` por `foster`, una lista de 1 a 64 pares [resistencia térmica en K/W, constante de tiempo en segundos]. Se suman las respuestas de los polos a la potencia común. La suma de resistencias debe concordar con `theta_ja_k_per_w` dentro de `max_error_k_per_w`. Si se incluyen muestras `check`, también se exige esa tolerancia para cada tiempo. Con cero muestras de control solo se comprueba el límite estacionario. Ver [pruebas reproducibles](../tests/test_power_references.py).

| Referencia | Resultado | Alcance |
|---|---|---|
| [IHP, secciones 2.14 y 2.16](https://ihp-open-pdk-docs.readthedocs.io/en/main/process_specs/02_process_control_params.html) | 19 casos de metales, contactos y vías a 105 °C. Se informa la media de la magnitud de la corriente y el pico por separado. El pico sigue activando la alerta conservadora. | Las [condiciones A.v](https://ihp-open-pdk-docs.readthedocs.io/en/main/process_specs/04_meas_cond.html) dan un objetivo de fallo, sin una serie de vidas a distintas temperaturas y corrientes para estimar los coeficientes de Black. |
| [onsemi AND8380/D, tabla 6](https://www.onsemi.com/download/application-notes/pdf/and8380-d.pdf) | WDFN6 506AP, cobre de 2 oz. Dos redes de diez polos dan 69,669 y 186,369 K/W frente a 69,7 y 186,3 K/W publicados. Se comprueban también el calentamiento y el enfriamiento por superposición analítica. | Referencia externa para el algoritmo térmico. |
| [Zhang et al., fig. 10](https://doi.org/10.3390/mi16040458) | Ajuste con cuatro condiciones de AlCu. A 225 °C ambiente y 2,40 mA, la condición reservada da 52,22 h frente a 57,6 h experimentales (−9,33 %). Umbral de fallo de +10 % de resistencia. | Banco de prueba externo con temperatura ambiente. Los parámetros ajustados no se aplican a SG13G2. |

Reproducir con `cargo test --manifest-path native/Cargo.toml --release independent_alcu_benchmark -- --nocapture` y, tras compilar la biblioteca, `python -m pytest tests/test_power_references.py`.

El [bloque de referencia](../examples/asic/register/config.mk) define el área de diseño. [IHP ofrece varios encapsulados](https://github.com/IHP-GmbH/TO_Apr2025#packaging-options-and-bonding-plan). Para cerrar la validación física se requiere identificar el dado, encapsulado, montaje y PCB, obtener la respuesta unión-ambiente de esa configuración y usar cargas representativas. Solicitar al [servicio de prototipado de IHP](https://www.ihp-microelectronics.com/services/research-services/mpw-prototyping-service) las series de vida por geometría con temperatura del conductor, corriente, criterio de fallo y percentil coherentes, reservando condiciones independientes de control.

### Microelectrónica

Abre **Espacios de trabajo → Microelectrónica** con ⌘⇧I en macOS o Ctrl+Mayús+I en otros sistemas. Usa E para Esquemático y P para PCB con los mismos modificadores. Cada entorno conserva su pestaña y solo los esquemas incrementan el contador de hojas.

![Edición de máscaras en NODALAB](silicon-workspace.png)

- **Material** asigna las capas 200–213 con tipo de dato 100 a Si, Ge, SiGe, GaAs, GaN, SiC, InP, SiO₂, Si₃N₄, HfO₂, Cu, Al, W y TiN, en ese orden. Es una convención local de GDSII. Si importas otro mapa con las mismas parejas, verifica su significado. Las reglas SG13G2 no validan esas capas.
- **Ampliar a la cuadrícula** muestra 16 píxeles por paso. Elige 1, 5, 10 o 50 nm o introduce otro valor. La cuadrícula y el ancho se redondean a unidades de base de datos. La resolución geométrica no indica un nodo de fabricación.
- **Nuevo** crea una biblioteca con la celda TOP y unidades de 1 nm. **Abrir GDSII** conserva las unidades del archivo. Elige capa y tipo de dato o selecciona una capa de dibujo si está instalado el mapa de SG13G2. La selección de capa no valida las reglas del proceso.
- **Rectángulo** usa dos esquinas mediante arrastre. **Dimensiones** acepta posición y tamaño en nm. **Polígono** y **Pista** aceptan vértices sucesivos. Termina con Intro o clic derecho y cancela con Esc.
- **Seleccionar** permite mover figuras. Usa R para girar, Supr para eliminar y **Aplicar a la selección** para cambiar capa, tipo y ancho de pista. Las coordenadas se redondean a unidades enteras de la base de datos.
- **+ Celda** crea otra celda. Vuelve a TOP y usa **Instancia** para ubicarla. Edita los objetos internos desde su celda de origen. Los cambios se propagan a sus instancias.
- **Guardar** escribe un archivo GDSII independiente de los archivos .csin y .kpcb. El asterisco de la pestaña indica cambios pendientes. Usa **Guardar como** para conservar el original.
- Los comandos de síntesis, ruteo y verificación utilizan sus proyectos JSON. Para ejecutar el flujo sobre un diseño editado, guarda el GDSII y referencia ese archivo en el proyecto de verificación.

El editor conserva los registros de texto y nodos importados sin dibujarlos. Los colores son indicativos. Admite hasta 64 MiB de entrada al motor, incluyendo el flujo original y las ediciones al guardar, 100 000 elementos, un millón de coordenadas de origen, 250 000 instancias expandidas y dos millones de coordenadas expandidas. No acepta referencias sin resolver, ciclos ni todas las variantes de transformación y pista.
