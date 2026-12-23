# Protoboard 3D

Abre [LED con resistencia](../examples/led-dc.csin) y pulsa **Protoboard 3D** junto a **Esquema**. Los dos botones cambian la vista de la hoja activa. Puedes alternar durante la simulación. **Simular** y **Parar** conservan su posición a la derecha de la barra.

![Vista de la hoja con el LED y el módulo MB102](img/protoboard-3d.png)

## Editar la misma hoja

- Busca una pieza con la lupa o elige una de **En la hoja** para repetirla. Pulsa Esc al terminar. En 3D pulsa el orificio de su primer pin. Para moverla elige su nombre en el panel derecho y pulsa la nueva posición. Los puentes quedan en sus orificios.
- Con **Cable**, pulsa dos orificios para poner un puente. Las filas a–e de cada columna forman un grupo y f–j forman otro. El resaltado indica qué contactos están unidos. Los rieles negativos comparten tierra.
- Pulsa Esc para cancelar o haz clic derecho en el puente para retirarlo. **Quitar puentes** también cambia la conectividad del esquema. **Deshacer** recupera el dibujo y el montaje en una sola operación.
- En el trackpad del Mac, desplaza dos dedos para mover la cámara, pellizca para ampliar o reducir alrededor del cursor y gira dos dedos para rotar. El lienzo usa el tema activo.
- Arrastra el fondo para desplazar la vista, arrastra con el botón derecho para girar y usa la rueda para acercarte. **Ajustar** restaura la cámara.
- **Guardar** conserva el circuito y la disposición física en el mismo archivo .csin. Al modificar las redes en 2D, el editor reconstruye los puentes. Si cambian las piezas puede regenerarse la colocación.

Cada edición eléctrica se comprueba contra la conectividad del esquema antes de aplicarse. Al separar dos terminales que se tocaban, el editor puede desplazar un símbolo para abrir la conexión. Si hay sondas en un tramo que se debe eliminar, quítalas o muévelas primero a un terminal. Las redes unidas por etiquetas pueden requerir editar esas etiquetas en 2D.

## Modelos STEP

Pulsa **STEP…** junto al nombre de una pieza y elige un archivo `.step` o `.stp`. La malla se guarda en el `.csin`. Con **×** se quita esa asignación. Si hay una PCB abierta del mismo circuito, el protoboard puede mostrar su modelo por referencia y tipo de componente. Para usarlo en otro equipo debes abrir también la PCB o asignar el STEP directamente a la pieza.

Los modelos conservan sus dimensiones en milímetros. La cuadrícula tiene paso de 2,54 mm. El modelo visual no modifica las conexiones ni comprueba que el encapsulado encaje físicamente. Los componentes sin STEP usan una representación simplificada.

En un montaje nuevo, el 555 DIP-8 cruza la ranura central con el pin 1 en la fila **f**. Los montajes anteriores conservan sus posiciones y puentes al abrirlos. **Reubicar piezas** recalcula el montaje con la distribución nueva.

![555 con la sección Instrumentos y el tema claro](img/protoboard-555.png)

## Alimentación y sondas

Con **Simular** activo cambia el riel A entre 5 V y 3.3 V. Observa la corriente del LED y vuelve a **Esquema** para comprobar el valor de la fuente. El MB102 modela dos salidas ideales independientes. La primera fuente de 3.3 V o 5 V con negativo a tierra se asigna al riel A. Activar un riel sin fuente añade una a la hoja. OFF desconecta el terminal positivo del riel y conserva la fuente en el esquema. El modelo omite pérdidas, límite de corriente y entrada del regulador.

En la barra lateral, abre **Sondas**, elige **Voltaje** y pulsa un terminal o una fila conectada. Para **Corriente**, elige el pin exacto de la rama. Pulsa **Graficar sondas** para superponer señales. El [ejemplo RC](../examples/probe-rc.csin) permite comparar dos voltajes y la corriente de la resistencia.

![La vista 3D y las curvas del mismo circuito RC](img/protoboard-sondas.png)

El montaje admite hasta 63 columnas por banco. Los dispositivos sin modelo visual específico se representan con terminales en orden lógico. Verifica el patillaje del encapsulado antes del montaje físico.
