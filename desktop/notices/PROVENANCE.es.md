# Procedencia de avisos para el ejecutable macOS arm64

[English](PROVENANCE.md) · [Licencias y atribuciones](../LICENCIAS.md) · [Avisos de terceros](../../THIRD_PARTY_NOTICES.es.md)

Este expediente separa la licencia declarada, los avisos de atribución y la autorización de redistribuir. Solo documenta los archivos identificados en el inventario local. No autoriza a publicar la aplicación, su repositorio ni recursos derivados de otros proyectos.

## Herramientas opcionales de proyectos EDA · compilación 39

El ejecutable incluye el controlador de trabajos escrito en Rust. Los siguientes proyectos se invocan como procesos externos desde instalaciones locales. Esta relación documenta su procedencia y las licencias publicadas por los proyectos. NODALAB no incorpora sus binarios, fuentes, cabeceras ni entornos de ejecución.

- [Icarus Verilog](https://github.com/steveicarus/iverilog), Stephen Williams y colaboradores. El proyecto identifica GPL-2.0. Se utilizan `iverilog` y `vvp` para compilación y simulación opcionales.
- [Verilator](https://verilator.org/guide/latest/copyright.html), Wilson Snyder y colaboradores. LGPL 3 o Artistic License 2.0 según su documentación. La cobertura usa también `verilator_coverage`.
- [Yosys](https://github.com/YosysHQ/yosys/blob/main/COPYING), Claire Xenia Wolf y colaboradores. Licencia ISC para el núcleo de síntesis.
- [GNU Make](https://www.gnu.org/software/make/), Free Software Foundation. GPL 3 o posterior. El proyecto de implementación selecciona el ejecutable o su adaptador local.
- [OpenROAD](https://github.com/The-OpenROAD-Project/OpenROAD/blob/master/LICENSE), The OpenROAD Authors. BSD de tres cláusulas. [OpenROAD-flow-scripts](https://github.com/The-OpenROAD-Project/OpenROAD-flow-scripts#license) identifica BSD de tres cláusulas para sus scripts de construcción y ejecución. Las plataformas, diseños y programas auxiliares tienen condiciones propias.

## Verificación externa de Microelectrónica · compilación 38

Estas referencias identifican software compatible instalado por separado. El instalador de Rust no descarga ni distribuye estas herramientas o sus modelos.

- **KLayout**, Matthias Köfferlein y colaboradores. El [autor indica GPL-2.0 o posterior](https://www.klayout.de/license.html). Se ejecuta como proceso de consola para DRC y LVS.
- **KPEX**, Martin Köhler y colaboradores. La [versión 0.15.0 declara GPL-3.0 o posterior](https://raw.githubusercontent.com/iic-jku/kpex/v0.15.0/pyproject.toml). La extracción utiliza archivos temporales de trabajo.
- **IHP Open PDK**, IHP GmbH y colaboradores. Se comprueba la revisión [e73adb4 de SG13G2](https://github.com/IHP-GmbH/IHP-Open-PDK/tree/e73adb4045731ddec21634146d536380057f6a26). La [licencia raíz Apache-2.0](https://github.com/IHP-GmbH/IHP-Open-PDK/blob/e73adb4045731ddec21634146d536380057f6a26/LICENSE) se debe leer junto con los avisos particulares de cada modelo.

## Simulación CMOS de NODALAB

El solucionador `native/mask/cmos.rs` reutiliza el canal de nivel 1 de `native/mosfet.rs`. El ejemplo `nodalab/assets/cmos-demo.spice` se escribió para esta prueba con dos transistores y una carga explícita. Ambos están cubiertos por la licencia MIT del proyecto. No se incorporaron parámetros de la biblioteca de proceso ni fuentes Verilog-A. La red extraída de referencia se usa en pruebas y no forma parte del ejecutable.

Las [condiciones de PSP103](https://raw.githubusercontent.com/IHP-GmbH/IHP-Open-PDK/e73adb4045731ddec21634146d536380057f6a26/ihp-sg13g2/libs.tech/verilog-a/psp103/releasenotesPSP103.8.2.txt) restringen el cobro por el código del modelo. El puente opcional de desarrollo se compila aparte. No se concede otra licencia sobre los modelos externos.

## Metal en Apple Silicon a partir de la compilación 36

El paquete acelerado conserva `iced_wgpu`, `wgpu` y `metal`. El inventario integrado compara los artefactos del ejecutable con el grafo de dependencias normales y de construcción. El control de las 14 versiones históricas sigue activo mediante [attribution-pins.json](attribution-pins.json) y [sources.json](sources.json).

- Diez versiones de la familia objc2 y sus dependencias salen del grafo al fijar `rfd 0.15.2`, `softbuffer 0.4.6` y `objc2-encode 4.0.3`. Se comprueba el aviso de esta última versión como en la ruta CPU.
- Las otras cuatro se sustituyen por implementaciones locales MIT de alcance limitado. [main-queue](../distribution/main-queue) invoca la cola principal del sistema. [apple-block](../distribution/apple-block) delega las devoluciones de llamada de Metal a `block2 0.5.1` con su propio aviso. [malloc-slice](../distribution/malloc-slice) libera las listas nativas y [objc-catch](../distribution/objc-catch) transfiere la propiedad de las excepciones de Objective-C. Los nombres de paquete permiten usar las interfaces que esperan los consumidores existentes. El sufijo `+nodalab` los distingue de los originales. No están diseñados como reemplazos generales de esas bibliotecas.
- El empaquetador verifica las rutas locales y las licencias de esos cuatro adaptadores e identifica cada uno en `local_implementation`. Mantiene los avisos de las demás dependencias. La validación de esta compilación no resuelve los derechos de publicación de modelos, logotipos ni componentes opcionales ajenos al paquete.

## Perfil de distribución por CPU para macOS arm64

La compilación 35 mantiene intactos los 14 registros de la compilación con GPU. Para el perfil CPU se comprueba por separado la lista efectiva de dependencias con los dos informes de Cargo y se incluyen también los paquetes de construcción.

- El perfil CPU usa una copia local de `iced_tiny_skia 0.13.0` para corregir traslación, recorte y trazos en pantallas Retina. Se incluyen el aviso MIT del proyecto Iced y la referencia al parche en el inventario.
- Se excluye el backend WGPU. No se compilan las versiones pendientes de `block`, `malloc_buf` ni `objc_exception`. Las referencias inactivas aún pueden aparecer en el archivo de bloqueo.
- Los diálogos de archivo usan `rfd 0.15.2` y la presentación de ventanas usa `softbuffer 0.4.6`. Con esas versiones se evita el grupo más reciente de bindings de Apple. Se incluyen los avisos de los paquetes efectivos, entre ellos Core Foundation y Core Graphics.
- El texto MIT de [objc2-encode 4.0.3](https://raw.githubusercontent.com/madsmtm/objc2/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt) coincide byte a byte con el archivo local indicado en `sources.json`. Se cotejan la revisión de Git y el SHA-256 del aviso. Esta atribución se aplica únicamente a esa versión.
- El paquete local `dispatch 0.2.0+nodalab` es un adaptador MIT de NODALAB. Implementa la llamada síncrona a la cola principal mediante la API del sistema. El empaquetador rechaza la implementación `dispatch` del registro en este perfil.

## Perfil histórico con Metal hasta la compilación 35

| Expediente | Verificado | Qué falta antes de distribuir |
| --- | --- | --- |
| hexf-parse 0.2.1 | El manifiesto original y el archivo fuente principal de Cargo coinciden byte a byte con el [commit publicado](https://github.com/lifthrasiir/hexf/tree/4225763d744183d720f575ae96d04161b4d08ea0/parse), que declara CC0-1.0 y nombra a Kang Seonghoon. Se incluyó el [texto oficial CC0](https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt) por su huella exacta. | Nada pendiente en este cotejo de procedencia. CC0 no es MIT y así figura. |
| zune-core 0.5.4 / zune-jpeg 0.5.15 | Se fija la versión y la revisión, se verifica el aviso MIT exacto de ambos crates y se empaqueta solo la opción MIT. El código de zune atribuye contribuciones a stb_image; se incluye [MIT alternativa A](https://github.com/nothings/stb/blob/cf79a4819767b5c136712221be78c83e28c54a6a/stb_image.h#L7443-L7459), con crédito adicional a Fabian Giesen según zune. | La recarga Huffman citada por zune concuerda con `GET_BYTE` y `FILL_BIT_BUFFER_FAST` de `jdhuff.c`; se adjunta el aviso aplicable IJG íntegro y se acredita al grupo y los titulares de esa ruta. Cerrado para este inventario de binario arm64; no autoriza por sí solo distribuir árboles de código o futuros binarios. |
| Diez crates recientes de objc2 | Sus cinco revisiones de origen contienen exactamente el mismo [aviso upstream](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md). Los manifiestos declaran MIT o MIT como opción; no declaran GPL obligatoria. | Confirmar créditos completos y la procedencia y condiciones de los bindings derivados del SDK antes de repartir. El propio upstream distingue la licencia de código del material generado desde el SDK. El ejecutable enlaza frameworks del sistema y no incluye el SDK; eso no verifica por sí solo la procedencia. |
| block 0.1.6, dispatch 0.2.0, objc_exception 0.1.2 | Los manifiestos consignados declaran MIT y acreditan a Steven Sheldon. | Se conserva provisionalmente un texto MIT del mismo linaje. Hay que verificar el aviso de titular y copyright completo de cada versión. No se trata de un cambio de licencia a GPL. |
| malloc_buf 0.0.6 | El [manifiesto del tag](https://github.com/SSheldon/malloc_buf/blob/a7811e5f4c6f9685dd57ad9bfe34e9bf6b0ba4f9/Cargo.toml) declara MIT y el archivo fuente principal coincide con el paquete usado. | El aviso independiente encontrado en el mismo repositorio es posterior; no se presenta como un archivo del tag usado. Falta verificar el aviso exacto previo a distribución. |

El inventario generado conserva la procedencia, la elección de licencia en cada OR y el bloqueo de publicación mientras haya atribuciones pendientes. El candidato inicial con la fuente OFL es distinto: en el actual los dos glifos son originales de NODALAB bajo MIT y su sustitución se comprobó en el binario. Consulta la [guía de licencias](../LICENCIAS.md) y el archivo `inventory.json` de la prueba local.

## Cotejo adicional de los expedientes históricos

- **block 0.1.6:** la [etiqueta de la publicación](https://github.com/SSheldon/rust-block/tree/47178790cfc9d4a8b092051d8b413b78bd31254a) coincide con el README y ambos archivos Rust de Cargo. La revisión antes citada, `642ea4a4`, cambia `src/lib.rs`; no es la referencia del paquete. El inventario comprueba las tres huellas. La [propuesta de agregar LICENSE](https://github.com/SSheldon/rust-block/pull/14) no está fusionada: no se usa como aviso autorizado.
- **dispatch y objc_exception:** sus revisiones se identifican además en `.cargo_vcs_info.json` de los paquetes locales. El [expediente de dispatch](https://github.com/SSheldon/rust-dispatch/issues/18) documenta el aviso faltante; la [propuesta de relicenciar objc_exception](https://github.com/SSheldon/rust-objc-exception/issues/2) no cambia la licencia de la versión fijada.
- **malloc_buf:** el [PR del aviso](https://github.com/SSheldon/malloc_buf/pull/3) fue aceptado por el mantenedor. No obstante, `src/lib.rs` del [tag 0.0.6](https://github.com/SSheldon/malloc_buf/blob/a7811e5f4c6f9685dd57ad9bfe34e9bf6b0ba4f9/src/lib.rs) (SHA-256 `1130dacbe045a20c1ea1e65e00976f18eb7513da492b07d538e7b1b5c64b8842`) **no** es el mismo que en la [revisión que añadió el aviso](https://github.com/SSheldon/malloc_buf/blob/d9a3e539642bd90e07df458d226b19cdfa606863/src/lib.rs) (`b7d7e024791f77f33d9a95423b004b5751391e2c2d8fe3c90c989b5ae3a85cb5`). Por eso no se presenta ese texto como si procediera del tag antiguo.
- **Familia objc2 (10):** se adjunta también el [texto MIT del propio mantenedor](https://github.com/madsmtm/objc2/blob/ee9a7ada2131f5944b8750428e265c15632f2a19/LICENSE-MIT.txt) como suplemento, no como una pieza de las tarballs antiguas. El mantenedor [confirma las licencias de los manifiestos](https://github.com/madsmtm/objc2/issues/826#issuecomment-6103078978) pero [no confirma que el aviso cubra a todos los colaboradores](https://github.com/madsmtm/objc2/issues/826#issuecomment-6107377999). No se retiran los avisos históricos ni el cotejo pendiente de bindings/SDK.
- **JPEG:** el [fuente fijado, funciones `has_zero` y `has_byte`](https://github.com/etemesi254/zune-image/blob/31d81fed7551c8ccea456d9d8e2b1fd8bebb6995/crates/zune-jpeg/src/bitstream.rs#L791-L801) deriva estas dos operaciones de ejemplos individuales de [Bit Twiddling Hacks](https://graphics.stanford.edu/~seander/bithacks.html#ZeroInWord). La página distingue el dominio público de los fragmentos individuales de los derechos sobre sus explicaciones. Se incluye una nota con este alcance; no se reproduce la colección. Estos dos fragmentos son independientes de la recarga Huffman que se documenta debajo.
- **Alcance de JPEG en Intel:** el archivo `unsafe_utils_avx2.rs` cita una transcripción externa; el módulo requiere simultáneamente arquitectura x86/x86_64 y la función Cargo `x86`. El host auditado es arm64 y el manifiesto fija zune-jpeg sin funciones predeterminadas, solo con `std`. No presentar esta comprobación como licencia de distribuir el archivo fuente de AVX2 o como una revisión de futuros binarios Intel.

## Recarga Huffman: procedencia y licencia aplicable

- El [primer `bitstream.rs`](https://github.com/etemesi254/zune-image/blob/7ff556d58ddedf6cfba5ae07370bb0664e995b4e/crates/zune-jpeg/src/bitstream.rs#L22-L30), fechado el 25 de octubre de 2022, ya acredita a libjpeg-turbo. La [versión fijada en Cargo](https://github.com/etemesi254/zune-image/blob/31d81fed7551c8ccea456d9d8e2b1fd8bebb6995/crates/zune-jpeg/src/bitstream.rs#L184-L298) conserva la recarga y el crédito.
- La implementación visible en [`jdhuff.c` de libjpeg-turbo 2.1.4](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/jdhuff.c#L386-L427), anterior a ese primer commit Rust, encadena la misma prelectura de un byte y actualización del acumulador, tratamiento de FF/00, reversión ante un marcador y recarga desenrollada. No afirmamos que zune especificara esa etiqueta exacta; se fijó como testigo histórico verificable del algoritmo y sus avisos. Este árbol es independiente del truco posterior de comprobar cuatro bytes de golpe con los fragmentos de Stanford.
- La cabecera original de ese archivo remite a [README.ijg](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/README.ijg). Se empaqueta completo y sin alteraciones (SHA-256 `4b7b9f8c03bb8d60270dfd12684e70ab21e4abfd27e73905cd1a7c4cae6f5cdb`), junto al reconocimiento literal para binarios y los avisos de Lane, Commander y Räncker que constan en `jdhuff.c` (fuente SHA-256 `1a22497bb18235ed467cd82ca5e25e8d1ef2aeb01f90860ac1a9f19505c50bcc`). [Distribución según el proyecto](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/LICENSE.md): se trata de la parte API libjpeg bajo IJG, no de la API TurboJPEG ni su código SIMD.
- Es un cumplimiento conservador de atribución del fragmento en **este binario macOS arm64**. No instala ni enlaza libjpeg-turbo como paquete, no convierte IJG a MIT, no otorga derechos sobre SDKs ni certifica redistribución de código fuente de terceros.

En esa revisión histórica quedaban 14 expedientes de atribución. Sus versiones originales se retiraron del paquete acelerado desde la compilación 36. No se contactó a mantenedores ni se autorizó distribución.

## Activo tipográfico de serigrafía: NormStroke 1.0

SVG original `font/NormStroke.svg` de [octycs/norm-stroke, revisión `e4f7be3ee482d3026f19b7afae88c1e0c193316a`](https://github.com/octycs/norm-stroke/tree/e4f7be3ee482d3026f19b7afae88c1e0c193316a); verifica SHA-256 `acc05c1a18fa3528ca4c70c0847d65b9a319dbafa38fa7f1a60436cd3d243fbc`. El README de esa revisión y la metadata del SVG declaran CC0-1.0. Deriva del [dibujo ISO3098.svg de K7](https://commons.wikimedia.org/wiki/File:ISO3098.svg#Summary), que su autor dedicó al dominio público. Se conserva [el aviso completo](NormStroke-CC0.txt) y se comprueba que el SVG auditado está incrustado en el binario probado. No se incorpora una versión TTF/OTF, software de generación ni otras fuentes de terceros. El inventario lo enumera como activo, por separado del grafo Cargo. Las fuentes instaladas se leen desde el sistema; se guarda únicamente la familia elegida y esa fuente no forma parte del paquete.

## Revisión de la compilación 34

Se compararon 938 archivos de 14 paquetes publicados en el registro de Cargo. Se verificó el SHA-256 de cada archivo comprimido contra Cargo.lock y su contenido, archivo por archivo, contra el árbol usado para compilar. Solo se excluyó el marcador local `.cargo-ok`. Los doce paquetes con metadatos de Git también coinciden con las revisiones fijadas. Los dos restantes se vinculan mediante las etiquetas históricas documentadas arriba.

El empaquetador vuelve a calcular la huella del árbol de cada paquete y rechaza cambios respecto de `attribution-pins.json`. El informe `attribution-review.json` acompaña a la aplicación y vincula revisiones, autores declarados, archivos de avisos y alcance de dependencias. No se encontró un aviso adicional de copyright en esos árboles. Se mantienen pendientes la atribución de las versiones antiguas y el análisis de los archivos generados desde SDK. El control de distribución sigue activo. Las bibliotecas empleadas directamente para CRC, compresión y teselación ya figuraban en el inventario de la versión 33.
