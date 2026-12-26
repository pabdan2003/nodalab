# Avisos de terceros

[English](THIRD_PARTY_NOTICES.md)

La [licencia del proyecto](LICENSE) cubre el código original de NODALAB. Las dependencias y los recursos de terceros tienen sus propios avisos.

- [Guía de licencias y atribuciones](desktop/LICENCIAS.md) · [English](desktop/LICENSES.md)
- [Textos de los avisos y procedencia de las fuentes](desktop/notices/PROVENANCE.es.md) · [English](desktop/notices/PROVENANCE.md)
- [Archivos de avisos incluidos en el repositorio](desktop/notices/)
- [Inventario histórico de dependencias para macOS arm64](desktop/notices/macOS-arm64.inventory.json)

Cada compilación de macOS genera su propio inventario y los avisos de sus dependencias. Los encontrarás en `NODALAB.app/Contents/Resources/Licenses/`. Consulta `inventory.json` para ver la lista de dependencias y las carpetas de cada versión para leer los avisos. El [script de empaquetado](scripts/package_rust_notices.py) recopila estos archivos para la compilación seleccionada.

## Avisos completados en la versión 0.1.11

El ZIP de código fuente y licencias de macOS de la [versión 0.1.11](https://github.com/pabdan2003/nodalab/releases/tag/v0.1.11) incluye los textos completos de los avisos de read-fonts 0.22.7 y faer 0.24.4. Los scripts de publicación para macOS en Apple Silicon y para Linux usan [el mismo suplemento de avisos](scripts/release-notices/) y registran en el inventario las URL de origen y las huellas de los archivos.
