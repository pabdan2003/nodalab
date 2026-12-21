# Biblioteca pasiva de ejemplo para NODALAB Rust

Archivo: `passive-lab.nodalab-library.json`. Es una biblioteca de componentes escrita para este proyecto y distribuida bajo la [licencia MIT de NODALAB](../../LICENSE). No necesita Python, Qt ni otros complementos. No se instala sola.

Instalá el archivo desde el administrador de bibliotecas de componentes y abrí **Bibliotecas externas** en el esquemático. Elegí un componente, colocalo y conectá los pines por nombre:

| Bloque | Conexión de prueba | Salida esperada |
| --- | --- | --- |
| Voltage divider | 6 V CC entre IN y REF. Conectá REF a tierra y no cargués OUT. | 2 V entre OUT y REF (2 kΩ en serie, 1 kΩ a REF). |
| RC low-pass | 6 V RMS de CA entre IN y REF; barré la frecuencia con REF a tierra. | A unos 159,15 Hz, OUT entrega 4,24 V RMS y está a −45° respecto de IN (1 kΩ, 1 µF). |

**Para probar la portabilidad:** guardá el esquemático como `.csin`. Si después lo abrís en otro perfil sin esta biblioteca, las instancias colocadas conservan sus conexiones y valores. La biblioteca se necesita para colocar componentes nuevos desde el catálogo, no para simular los que están guardados. Esto requiere la prueba 17 de Rust o una versión posterior que entienda la definición incorporada. No asumás que PyQt6 o la prueba 16 simularán estos bloques.

## Qué admite el formato 1

Una biblioteca puede declarar hasta 32 bloques distintos. Cada bloque tiene un nombre, entre 1 y 32 puertos y entre 1 y 64 elementos pasivos R, C o L. Los elementos y sus valores vienen del archivo: los dos ejemplos no son modelos preprogramados. Se admiten topologías planas (serie, paralelo o una malla) describiendo sus conexiones.

- Cada pasivo indica `name`, `type` y `value`: número positivo en ohmios, faradios o henrios, sin sufijos.
- `internal_nets` conecta los dos extremos de cada elemento por claves como `R1__p1` y `R1__p2`. Repetir un nombre de red conecta esos extremos entre sí dentro de esa única instancia.
- Cada puerto tiene `name` y `dir`: `in`, `out` o `bidir`. `port_nets` lo asocia con una red del bloque. Los nombres de redes deben coincidir exactamente. La referencia sale al circuito por su propio pin, sin una tierra global oculta. No usés `0` para una red interna.
- No es un cargador de código. No admite scripts, ejecutables, archivos de modelos, subcircuitos anidados, piezas activas ni campos de proveedores. Esta biblioteca no cambia la compatibilidad de los complementos existentes de placas.

Los campos desconocidos causan un error, en vez de aceptarse como si afectaran a la simulación.
