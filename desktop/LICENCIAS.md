# Licencias del escritorio Rust de NODALAB

## NMOS y PMOS desde la compilación 37

El motor transitorio de cuatro terminales y el inversor de demostración son código y datos propios bajo MIT. Se conserva el aviso de NODALAB en `NODALAB.txt`. La aplicación puede funcionar sin modelos ni simuladores externos. Las etiquetas de los transistores de una red importada indican la polaridad, sin cargar bibliotecas de proceso. La respuesta calculada es una aproximación genérica.

El paquete excluye PSP103, JUNCAP, ngspice, OSDI y el PDK. El control de compilación rechaza la característica de desarrollo `external-psp`, identifica la demostración por SHA-256 y busca indicios del antiguo cargador. El inventario registra el resultado en `embedded_cmos`. Al distribuir se conservan las licencias y atribuciones de los componentes utilizados. Este control cubre los artefactos identificados para macOS arm64.

## Intercambio EDA y RTL desde la compilación 39

El panel de trabajos, el visor de muestras digitales y la selección de grupos son código propio de NODALAB bajo MIT. No se añadieron dependencias a Cargo. El inspector GDSII, la lectura de VCD, los registros RTL nativos y el cálculo de la red de alimentación están integrados. Los flujos opcionales utilizan programas instalados por separado. Las herramientas y sus avisos de procedencia se identifican en `PROVENANCE.md` dentro de la aplicación. El inventario distingue las exclusiones de los archivos efectivamente empaquetados.

Los proyectos de ejemplo y los resultados de las pruebas quedan fuera del paquete de aplicación. Antes de redistribuir un diseño, revisa por separado los permisos de las fuentes HDL, celdas, plataformas y datos que utiliza.

## Verificación opcional desde la compilación 38

El editor, los controles locales, el lector de informes y el transitorio genérico se ejecutan dentro de NODALAB. Para ejecutar las reglas de proceso, el usuario puede activar verificaciones externas. NODALAB intercambia archivos GDSII, CDL, LYRDB y SPICE con herramientas que el usuario instala por separado. El paquete excluye los ejecutables externos, sus bibliotecas, los decks, los modelos del PDK y los resultados de extracción. El empaquetador comprueba los archivos de la aplicación antes de firmar y revisa las dependencias dinámicas directas.

Consulta las [referencias de las herramientas externas](PROVENANCE.md) del paquete o la [copia del repositorio](notices/PROVENANCE.md). En el inventario, `external_tools_excluded` documenta las exclusiones de Microelectrónica por separado de las dependencias compiladas. Añadir cualquiera de esos componentes a una distribución futura requiere otra revisión de las licencias correspondientes.

## Dos compilaciones para macOS en Apple Silicon

En la compilación 39 el perfil estándar conserva Iced, wgpu y Metal. En Apple Silicon, la comparación de los artefactos de Cargo con el grafo de dependencias de compilación y ejecución produjo **228 registros en el inventario automatizado**. La revisión manual detectó textos incompletos para `read-fonts 0.22.7` y `faer 0.24.4`. El release 0.1.11 incluye los textos completos. El empaquetado actual para Apple Silicon usa el mismo suplemento. Consulta el [índice de avisos](../THIRD_PARTY_NOTICES.md). Los 14 expedientes de la compilación 35 siguen documentados para las versiones originales. Ninguna de esas 14 versiones se incorpora a este paquete. El control abarca la aplicación para `aarch64-apple-darwin`. Otras plataformas, herramientas externas, modelos del usuario y la aplicación anterior tienen alcances distintos.

Para generar el paquete acelerado con verificación obligatoria de avisos, usa una ruta nueva

```sh
NODALAB_RUST_APP_PATH="dist/metal/NODALAB.app" sh scripts/build_rust_macos.sh --check-release
```

Para construir la variante CPU en una ruta nueva, ejecuta desde la raíz del proyecto

```sh
NODALAB_RUST_APP_PATH="dist/distribution/NODALAB.app" sh scripts/build_rust_macos.sh --distribution
```

El empaquetador exige que coincidan los artefactos emitidos por Cargo y el grafo de ejecución y construcción de `cargo tree`. Comprueba el ejecutable, los avisos y los adaptadores de cada perfil. También exige la presencia de las dependencias de Metal en el estándar y el marcador de software en el de CPU. Si algo falta, falla antes de crear la aplicación. El inventario y los textos se encuentran en `Contents/Resources/Licenses`. El SHA-256 del inventario corresponde al ejecutable anterior a la firma local. La firma de desarrollo local no equivale a una firma Developer ID ni a la notarización de Apple.

El control de atribuciones es una medida técnica. No certifica el derecho a distribuir todos los archivos del repositorio ni los proyectos de terceros que el usuario abra. Conserva los avisos y las licencias en toda copia de la aplicación.

## Componentes del perfil estándar con Metal

Se prefiere **MIT para el código de NODALAB**, sin imponer esa licencia a obras de terceros. En bibliotecas de terceros se prefieren MIT, BSD y Apache; no se incorpora una dependencia obligatoria GPL/LGPL/AGPL u otra de reciprocidad en la distribución Rust. La prueba local puede comparar herramientas externas ya instaladas sin copiarlas al producto.

| Capa | Selección y comprobación |
|---|---|
| Escritorio y motor propios | `desktop/Cargo.toml`, `native/Cargo.toml` y `LICENSE`: MIT, © 2026 Pablo Alfaro. |
| Interfaz y GPU | Iced 0.13.1 declara MIT y wgpu 0.19.x ofrece MIT o Apache-2.0. Se prefiere MIT en las alternativas. **La licencia del código de la biblioteca no se extiende automáticamente a sus fuentes tipográficas** (véase abajo). |
| Álgebra, formatos y geometría | faer 0.24.4: MIT. serde/serde_json: MIT o Apache-2.0 (elección MIT). clipper2-rust 1.2.0: **BSL-1.0 (Boost)**, permisiva pero no MIT. El componente está en el motor compartido. |
| Dependencias transitivas | Los 228 registros incluyen cuatro adaptadores locales. El inventario extendido de Cargo que incluye pruebas y paquetes inactivos proporciona 248 registros en este equipo. Algunas son Apache-2.0, ISC, 0BSD, BSD-2/3-Clause, Zlib, CC0-1.0, BSL-1.0 o añaden Unicode-3.0. `AND` exige cumplir **ambas**; `OR` permite elegir una. No se reetiquetan como MIT. `inventory.json` registra versión, autor(es), expresión original, elección, función en el grafo y avisos por paquete. |
| self_cell 1.3.0 | El manifiesto ofrece **Apache-2.0 OR GPL-2.0-only**. Esta compilación elige **únicamente Apache-2.0**. El empaquetador anterior copiaba ambas licencias; el nuevo conserva la declaración original para trazabilidad, pero distribuye solamente el aviso Apache correspondiente a la opción elegida. [Licencia upstream](https://docs.rs/crate/self_cell/1.3.0/source/LICENSE-APACHE). |
| JPEG del cajetín | zune-jpeg 0.5.15 y zune-core 0.5.4 declaran MIT o Apache-2.0 o zlib. Elegimos **MIT** en ambos y conservamos su aviso, más la alternativa MIT de stb_image y una nota separada sobre los dos fragmentos de Bit Twiddling Hacks identificados por zune. La recarga Huffman adaptada de libjpeg-turbo conserva además su aviso **IJG** permisivo; este fragmento no se presenta como MIT. No se empaqueta la biblioteca libjpeg-turbo. |
| macOS | AppKit/Metal y otras bibliotecas del sistema son del sistema operativo, no se redistribuyen. `desktop/build.rs` compila código propio Objective-C usando el SDK. Revisar condiciones del SDK y avisos de objc2 antes de publicar. Helvetica Neue se solicita al sistema; no se incluye su archivo. Para imprimir o exportar PDF, Rust usa el puente propio Objective-C con AppKit, PDFKit, CoreGraphics y CoreText del sistema. El comparador PyQt6 usa una vista AppKit/PDFKit en Swift, no SwiftUI, y ese auxiliar no se empaqueta en la versión Rust. |

### Dos glifos: hallazgo, sustitución y prueba

El primer ejecutable local (SHA-256 que empieza con `905fa92d`) contenía el antiguo `Iced-Icons.ttf` de 5,108 bytes, SHA-256 `89ce457409339061b0333d2ed374e4e3666a3c673304505963078d67b61efb77`. Los dos dibujos de esa fuente coinciden con **Font Awesome**, de Dave Gandy, bajo **SIL Open Font License 1.1**. Fontello ensambló la fuente; no concede una licencia MIT para estos dibujos. La OFL no convertía toda la app en GPL, pero no cumplía la política de fuentes solicitada. **Ese primer ejecutable se conserva intacto; no es el candidato corregido.** [Código original de Iced](https://docs.rs/iced_graphics/0.13.0/src/iced_graphics/text.rs.html) · [Glifos en el catálogo de Fontello](https://github.com/fontello/awesome-uni.font/blob/29d4e3ff028fc850a21b5eaafde0a83f22f59cf1/config.yml) · [Font Awesome 4: licencia](https://fontawesome.com/v4/license/) · [OFL oficial](https://openfontlicense.org/open-font-license-official-text/).

El candidato nuevo usa [una copia local identificada de iced_graphics 0.13.0](vendor/iced_graphics-0.13.0/NODALAB-PATCH.md), que conserva **su aviso MIT original**. Sustituye la fuente incrustada por [Nodalab-Controls.ttf](vendor/iced_graphics-0.13.0/fonts/Nodalab-Controls.ttf): dos diseños originales de NODALAB bajo MIT, de seis vértices cada uno. U+E800 es una **V abierta hacia abajo** para listas y U+F00C una **marca fina** para casillas; se mantienen familia privada y códigos para que Iced no requiera cambios en los widgets. El TTF tiene 1,292 bytes, SHA-256 `16972197b1602a729c6fdb1a85e9a13c08fac583c5829beb0b20d779bf45e6e7`; el [generador reproducible](../scripts/generate_rust_control_icons.py) es de desarrollo, no se ejecuta ni se empaqueta con la aplicación. Fira Sans, opcional en el original para WASM, tampoco se ha incluido en la copia nativa.

**Cómo se comprobó:** en Apple Silicon se buscaron los bytes exactos de ambas fuentes en el ejecutable, no solo sus nombres; se obtuvo «nueva sí / antigua no». Aplicado al primer ejecutable, el mismo control obtuvo **el resultado opuesto** y lo rechazó. Se renderizaron los widgets reales `checkbox` y `pick_list` con el backend Tiny-Skia de Iced en un búfer de memoria, sin abrir ninguna ventana: [controles activados](notices/controls-present.png) / [controles de referencia](notices/controls-absent.png). La flecha cambia 56 píxeles dentro de 12×9; la casilla marcada muestra la palomita, además del cambio de fondo normal. Esta prueba no sustituye la interacción en una ventana abierta. El inventario enlazado abajo incluye el hash exacto del binario comprobado. El empaquetador agrega por separado el aviso MIT de la fuente propia.

### Referencias, activos y componentes externos
- **Serigrafía PCB:** NormStroke 1.0 es un activo de trazos vectoriales CC0-1.0, no código MIT ni una dependencia Cargo. La [revisión fijada de su autor](https://github.com/octycs/norm-stroke/blob/e4f7be3ee482d3026f19b7afae88c1e0c193316a/README.md#license) declara CC0; deriva del [dibujo de K7 en dominio público](https://commons.wikimedia.org/wiki/File:ISO3098.svg#Summary). La aplicación incorpora únicamente el SVG original auditado (SHA-256 `acc05c1a18fa3528ca4c70c0847d65b9a319dbafa38fa7f1a60436cd3d243fbc`) y su aviso [NormStroke-CC0.txt](notices/NormStroke-CC0.txt). Se verifica el activo por bytes en el binario; la elección de una familia del sistema guarda su nombre, sin redistribuir su archivo. Los diseños antiguos conservan el aspecto original.
- El pequeño catálogo JSON se genera de las definiciones del proyecto (`scripts/export_rust_catalog.py`); no son pesos, un PDK de fabricante ni una copia de KiCad. Los ejemplos `.csin` y LOGICA se incrustan desde el propio árbol. Los esquemas, iconos NODALAB, temas y logotipos incorporados requieren confirmar autoría/procedencia de cada activo y permisos sobre marcas antes de distribuir. MIT del repositorio no otorga marcas ni sustituye avisos externos.
- PyQt6/Qt, Python, NumPy/SciPy y Matplotlib se usan en la **aplicación anterior y el comparador**. Ni se enlazan ni se empaquetan como runtime Rust. Esto no cambia la licencia del producto Qt ya instalado.
- El helper opcional **simavr** (GPL en el proyecto upstream) es un proceso externo instalado por el usuario, usado para comprobar eco de firmware; no se copia al bundle Rust. No atribuirle licencia MIT ni presentarlo como función autónoma garantizada. MicroPython, modelos SPICE importados, ngspice, OpenVAF, PSP103/PDK y herramientas de flujo ASIC como KLayout y KPEX son componentes distintos. No incluir sus binarios ni datos en este candidato. Para otras distribuciones, [documentación del runtime MOS](../docs/mos-runtime.md); la configuración existente no autoriza redistribuir un modelo de terceros.
- La [procedencia de los avisos](notices/PROVENANCE.md) explica las sustituciones y las revisiones históricas. El inventario vigente está dentro de la aplicación. El [inventario anterior a JPEG](notices/macOS-arm64.inventory.json) se conserva como evidencia histórica.

### Comprobación local reproducible

Desde la raíz, con los paquetes de Cargo ya disponibles y un directorio **nuevo y vacío**:

```sh
cargo build --locked --offline --release --manifest-path desktop/Cargo.toml
BIN="${CARGO_TARGET_DIR:-desktop/target}/release/nodalab-desktop"
DEST="$(mktemp -d)"
python3 scripts/package_rust_notices.py --binary "$BIN" "$DEST/avisos"
python3 scripts/package_rust_notices.py --binary "$BIN" --check-release "$DEST/comprobacion"
```

La primera ejecución del empaquetador produce el inventario y los avisos para revisión local. La segunda termina con **código distinto de cero** mientras exista un bloqueo; no publica ni cambia `/Applications`. Revisar `dependency_scope` e `inventory.json`, probar el binario de la revisión exacta y validar `otool -L` y el contenido de `Contents/Resources`. `Cargo.lock` incluye más plataformas y `cargo metadata` incluye herramientas para construir/probar, por lo que ninguno por sí solo prueba el contenido de un binario. No certificar Windows, Linux, hardware físico ni la distribución Qt con este informe.
