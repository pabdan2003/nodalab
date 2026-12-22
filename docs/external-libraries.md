# Librerías externas

El escritorio Rust e Iced abre y simula los circuitos básicos sin instalar un intérprete. En **Ajustes** puedes cargar [bibliotecas de componentes](../desktop/COMPONENT_LIBRARIES.md) en formato `.nodalab-library.json`. Estos archivos contienen datos.

## Simulación opcional de microcontroladores

NODALAB admite paquetes locales de Python para los perfiles RP2040 y AVR. Instala un archivo wheel de confianza desde **Ajustes** o sigue las [instrucciones para los complementos de simulación](microcontroller-simulation.md). Los paquetes se guardan en `~/.nodalab/libraries`. Puedes indicar un intérprete mediante la ruta absoluta en `NODALAB_PYTHON`.

La interfaz, el catálogo y los controles de las placas se implementan en Rust. El [adaptador RP2040](../desktop/src/dialogs/serial/rp2040.py) busca el punto de entrada `rp2040` del grupo `nodalab.backends` y ejecuta el firmware en un proceso separado. AVR requiere además el auxiliar de simavr.

Los complementos externos ejecutan código con los permisos del usuario. Instala solo paquetes de confianza.
