# Protoboard 3D

Abre [LED con resistencia](../examples/led-dc.csin) y pulsa **Protoboard 3D** junto a **Esquema**. Los dos botones cambian la vista de la hoja activa. Puedes alternar durante la simulación. **Simular** y **Parar** conservan su posición a la derecha de la barra.

![Vista de la hoja con el LED y el módulo MB102](img/protoboard-3d.png)

## Editar la misma hoja

- Busca una pieza con la lupa o elige una de **En la hoja** para repetirla. Pulsa Esc al terminar. En 3D pulsa el orificio de su primer pin. Para moverla elige su nombre en el panel derecho y pulsa la nueva posición. Los puentes quedan en sus orificios.
- Con **Cable**, pulsa dos orificios para poner un puente. Las filas a–e de cada columna forman un grupo y f–j forman otro. El resaltado indica qué contactos están unidos. Los dos rieles negativos del primer banco comparten la tierra del esquema.
- Pulsa Esc para cancelar o haz clic derecho en el puente para retirarlo. **Quitar puentes** también cambia la conectividad del esquema. **Deshacer** recupera el dibujo y el montaje en una sola operación.
- En el trackpad del Mac, desplaza dos dedos para mover la cámara, pellizca para ampliar o reducir alrededor del cursor y gira dos dedos para rotar. El lienzo usa el tema activo.
- Arrastra el fondo para desplazar la vista, arrastra con el botón derecho para girar y usa la rueda para acercarte. **Ajustar** restaura la cámara.
- **Guardar** conserva el circuito y la disposición física en el mismo archivo .csin. Al modificar las redes en 2D, el editor reconstruye los puentes. Si cambian las piezas puede regenerarse la colocación.

Cada edición eléctrica se comprueba contra la conectividad del esquema antes de aplicarse. Al separar dos terminales que se tocaban, el editor puede desplazar un símbolo para abrir la conexión. Si hay sondas en un tramo que se debe eliminar, quítalas o muévelas primero a un terminal. Las redes unidas por etiquetas pueden requerir editar esas etiquetas en 2D.

## Añadir y retirar bancos

Con **+ Chico** añades 30 columnas y con **+ Grande**, 63. La hoja admite hasta 32 bancos. Si un circuito nuevo ocupa más de 63 columnas, la colocación automática añade bancos. Cada pieza se monta en un único banco. El número antes del punto identifica el banco. Por ejemplo, `2·c5` es la fila c de la columna 5 del segundo protoboard.

Los cuatro rieles de cada banco adicional están aislados. Para alimentar el segundo desde el primero, une sus rieles positivos con un puente y conecta también los negativos. Puedes conectar señales del mismo modo.

![Dos bancos unidos por alimentación y retorno](img/protoboard-multi.png)

Pulsa **30** o **63** junto al número de un banco para cambiar su tamaño. **×** retira un banco vacío si queda otro. Antes de reducirlo o retirarlo, mueve las piezas y los puentes de la zona afectada. Si retiras el primer banco, desconecta los rieles del segundo antes de que asuma la tierra común. El resto de los contactos conserva su posición local.

## Modelos STEP

NODALAB genera y lee los modelos STEP THT del catálogo en el equipo. El panel muestra el nombre del archivo de referencia o del modelo asignado. **STEP…** inserta una malla personalizada en el `.csin` y **×** quita esa asignación. Si la PCB abierta corresponde al mismo circuito, se puede usar su modelo por referencia y tipo de componente. Se excluyen las huellas con pads SMD y los modelos identificados como SMD sin adaptador THT.

Los modelos se expresan en milímetros sobre una cuadrícula de 2,54 mm. Los adaptadores **Adapter** y **SMD-Adapter** representan los terminales lógicos del símbolo. Las bandas y los detalles de los cuerpos son ilustrativos. Comprueba las dimensiones y el pinout en la ficha del fabricante antes del montaje físico. Las piezas externas sin STEP y algunos montajes antiguos conservan formas simplificadas.

Para exportar la biblioteca desde la raíz del repositorio, elige una carpeta de salida nueva y ejecuta

```sh
NODALAB_STEP_EXPORT="$PWD/dist/STEP/THT" cargo test --locked --manifest-path desktop/Cargo.toml breadboard_tht_catalog
```

Cada familia tiene su carpeta. El índice `catalog.csv` indica el componente, encapsulado, número de contactos, ruta y número de triángulos. El nombre `IC555_DIP8_8P_P2.54_THT.stp` identifica el temporizador, su encapsulado DIP-8, ocho contactos, paso de 2,54 mm y montaje THT. El exportador valida cada archivo con el importador de NODALAB.

En un montaje nuevo, el 555 DIP-8 cruza la ranura central con el pin 1 en la fila **f**. Los montajes anteriores conservan sus posiciones y puentes al abrirlos. **Reubicar piezas** recalcula el montaje con la distribución nueva.

![555 con la sección Instrumentos y el tema claro](img/protoboard-555.png)

## Alimentación y sondas

El MB102 se monta en el primer banco. **Quitar** desconecta las dos salidas sin borrar las fuentes del esquema. Al pulsar **Montar**, ambas salidas quedan en OFF hasta que selecciones la tensión. Usa los selectores amarillos o los botones del panel.

Con **Simular** activo cambia el riel A entre 5 V y 3.3 V. Observa la corriente del LED y vuelve a **Esquema** para comprobar el valor de la fuente. El MB102 modela dos salidas ideales independientes. La primera fuente de 3.3 V o 5 V con negativo a tierra se asigna al riel A. Activar un riel sin fuente añade una a la hoja. OFF desconecta el terminal positivo del riel y conserva la fuente en el esquema. El modelo omite pérdidas, límite de corriente y entrada del regulador.

En la barra lateral, abre **Sondas**, elige **Voltaje** y pulsa un terminal o una fila conectada. Para **Corriente**, elige el pin exacto de la rama. Pulsa **Graficar sondas** para superponer señales. El [ejemplo RC](../examples/probe-rc.csin) permite comparar dos voltajes y la corriente de la resistencia.

![La vista 3D y las curvas del mismo circuito RC](img/protoboard-sondas.png)
