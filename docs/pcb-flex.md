# PCB flexible en el editor de placas

Abre [FPC-4.kpcb](../examples/FPC-4.kpcb) en la aplicación nativa de escritorio. El ejemplo es una cinta de 50 × 10 mm con cuatro pistas, un doblez central de 90° con radio interior de 3 mm y dos refuerzos de poliimida en la cara inferior.

1. En **Herramientas → Apilado físico**, elige **Flexible**. Puedes volver a **Rígida** para recuperar el apilado anterior. Cambiar de pestaña conserva los valores mientras está abierto el diálogo. Pulsa **Aplicar** para modificar la placa o **Cancelar** para descartar los cambios.
2. Define las capas pares de cobre de 2 a 16, el material y el espesor final sin refuerzos. El espesor dieléctrico se aplica a cada intervalo entre capas. El cobre exterior se aplica a ambas caras. RA indica cobre laminado y recocido, ED indica cobre electrodepositado. Para estimar impedancia indica εr según la ficha del material.
3. Elige recubrimiento (coverlay), acabado, serigrafía, conector de borde y prueba eléctrica. Introduce los mínimos de fabricación en mm. El ruteo y la comprobación conservan las reglas de placa y de red más estrictas. Para reducir un mínimo efectivo revisa también las reglas de diseño.
4. Usa **+ Área** para añadir rectángulos. X e Y se miden desde la esquina superior izquierda del contorno, hacia la derecha y hacia abajo. En un doblez, R es el radio previsto y la cara identifica el lado interior. En un refuerzo, t es el espesor añadido y la cara indica dónde se aplica. El lienzo muestra el doblez en naranja, el refuerzo superior en turquesa y el inferior en violeta.
5. Define el contorno y ejecuta **Herramientas → Ejecutar DRC**. Revisa los pads y vías en dobleces, las áreas fuera del contorno y los solapamientos. La detección de pads y vías usa rectángulos envolventes y puede ser conservadora. Las pistas pueden cruzar los dobleces.
6. Guarda el archivo `.kpcb` y exporta **Gerber + Excellon**. Revisa `FPC-order.txt` y los Gerber mecánicos de cada área. Los archivos de doblez son referencias. Los refuerzos se entregan como polígonos rellenos. Las aperturas del recubrimiento usan las capas Mask, con la expansión indicada por lado y las vías cubiertas. El margen de ventana a cobre se suma a la expansión para comprobar separaciones alrededor de pads de redes distintas.

## Doblar en la vista 3D

En **Apilado físico → Flexible**, elige **Doblez** y configura el radio interior R, la cara interior y el ángulo de 0 a 180°. Pulsa **Aplicar** y abre **Vista 3D → Montaje**. Alterna entre **Aplanar** y **Doblar** para comparar. Si el visor ya estaba abierto, pulsa **Actualizar placa**. Los archivos antiguos sin ángulo conservan su aspecto plano hasta que definas el ángulo.

![Vista 3D del ejemplo con un doblez de 90°](img/pcb-flex-3d.png)

Cada franja debe cruzar la placa de borde a borde. Una franja vertical curva la parte derecha y una horizontal curva la parte inferior. Puedes encadenar varias franjas paralelas y alternar sus caras. El arco se centra dentro de la franja y conserva la longitud de la superficie media. La longitud necesaria en mm se calcula como `(R + espesor final / 2) × ángulo en radianes`. Para el ejemplo de 0,12 mm se necesitan 4,807 mm de los 10 mm disponibles.

Los modelos de componentes giran como sólidos alrededor de su punto de montaje. Las capas de cobre aisladas y las salidas de fabricación siguen planas. El archivo de instrucciones del ZIP recoge el radio, la cara y el ángulo.

## Alcance

STEP usa el espesor final de la placa sin sólidos de refuerzo. El paquete Gerber es la salida que incluye las instrucciones flexibles. Los parámetros de proceso, como el acabado y la prueba eléctrica, se documentan para solicitar fabricación. El editor no tramita pedidos.

La placa usa un apilado flexible uniforme y vías pasantes. El contorno y las áreas son rectangulares. La vista representa la geometría de los dobleces. No calcula tensiones, fatiga ni colisiones. Verifica el radio, la temperatura admisible del PET, las combinaciones de materiales, las tolerancias y los límites de fabricación con la planta antes de producir. El ejemplo es de diseño y no se ha fabricado.
