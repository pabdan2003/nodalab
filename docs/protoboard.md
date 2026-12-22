# Protoboard 3D

Abre [LED con resistencia](../examples/led-dc.csin), detén la simulación del esquema y pulsa **Protoboard 3D**. Selecciona **Simular CC** y alterna el riel A entre 5 V y 3.3 V. Observa la corriente del LED en la lista lateral. Pasa el puntero por un orificio para ver su voltaje.

![Montaje del LED en la protoboard con una resistencia de 1 kΩ](img/protoboard-3d.png)

## Cablear a mano

- Pulsa **Quitar puentes** para empezar con las piezas ya colocadas. Cada columna une los cinco orificios de a–e y, por separado, los de f–j. Las dos líneas negativas comparten tierra. Cada línea positiva es continua e independiente.
- Pulsa dos orificios libres para colocar un puente. El resaltado muestra los contactos conectados. Pulsa Esc para cancelar o haz clic derecho en un extremo para quitar el puente.
- Para mover un componente, elige su nombre y pulsa el nuevo orificio del pin 1. Los puentes permanecen en sus orificios. **Remontar** recupera la colocación, el cableado y la alimentación iniciales.
- Usa la rueda para acercarte. Arrastra el fondo con el botón izquierdo para desplazar la vista o con el derecho para girar. **Ajustar** restaura la cámara.

## Alimentar y guardar

El MB102 modela dos salidas ideales de corriente continua. Cada selector permite elegir 3.3 V, OFF o 5 V. También puedes pulsar las tres posiciones de cada jumper amarillo en ese orden. OFF desconecta la salida. La primera fuente de 3.3 V o 5 V con negativo a tierra se representa en el riel A. Las demás fuentes conservan sus terminales. Sin una fuente compatible, ambos rieles empiezan apagados. La simulación comprueba los cortocircuitos del módulo y las uniones entre rieles de distinta tensión. No modela la entrada, las pérdidas ni el límite de corriente del regulador.

**Guardar** conserva el montaje en la hoja del archivo .csin. **Esquema** vuelve al dibujo original. Las conexiones de la protoboard se simulan por separado. Al cambiar los componentes o la topología del esquema, revisa el montaje regenerado antes de editar. El editor admite hasta 63 columnas por banco. Los dispositivos sin modelo visual específico se representan con terminales en orden lógico. Verifica el patillaje del encapsulado real antes del montaje físico.
