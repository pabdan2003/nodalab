# Bibliotecas de componentes de NODALAB Rust

Para probar una biblioteca, elige **Ajustes → Bibliotecas externas → Instalar biblioteca de componentes** y abre [Passive Lab](examples/passive-lab.nodalab-library.json). Busca sus componentes en **Bibliotecas externas** de la barra del esquemático o en **Buscar**. Los componentes se colocan como subcircuitos. El proyecto guarda una copia de los datos necesarios; no depende de que la biblioteca siga instalada.

Para retirar una biblioteca, abre la carpeta desde **Ajustes → Bibliotecas externas → Abrir carpeta de bibliotecas**, retira su archivo de esa carpeta y pulsa **Recargar lista**. Instalar no sobrescribe una biblioteca con el mismo identificador. Si distribuyes una biblioteca, señala la licencia de tus propios archivos. El código de este flujo y el ejemplo de este repositorio se distribuyen con su licencia MIT.

## Formato v1

Archivo JSON con extensión `.nodalab-library.json`, hasta 512 KiB y 32 componentes:

- `schema_version`: `1`.
- `id`: identificador de biblioteca, empieza en letra minúscula ASCII; admite letras minúsculas, dígitos y guiones, hasta 40 caracteres.
- `name`: nombre visible de la biblioteca.
- `components`: lista de objetos `{id, block}`. Los identificadores de componentes son únicos dentro de la biblioteca.
- `block`: nombre visible y un subcircuito plano. `ports` lista los terminales externos (nombre y dirección `in`, `out` o `bidir`); `components` define elementos nativos R, C y L con valores numéricos positivos en unidades SI; `internal_nets` conecta los terminales de esos elementos; `port_nets` conecta los puertos externos con las redes.

El instalador valida y copia el archivo al perfil con el nombre del ID. La biblioteca no instala código ni necesita Python. No se descargan dependencias, ni se cargan widgets de PyQt, módulos Python, modelos SPICE externos o ejecutables del manifiesto. Tampoco sustituye a los paquetes opcionales de simulación de placas: esos se gestionan aparte con el instalador de `.whl`. Este formato y los bloques embebidos son propios de NODALAB Rust; no se garantiza que PyQt6 pueda usarlos.
