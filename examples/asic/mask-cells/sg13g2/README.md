# Puertas CMOS de NODALAB para SG13G2

Verificación local del 22 de diciembre de 2026 con KLayout e IHP SG13G2, revisión `e73adb4045731ddec21634146d536380057f6a26`. Cada GDSII contiene una celda aislada con relleno físico en el tipo de dato 22. El CDL describe los transistores de 1 µm de ancho y 130 nm de longitud.

Las columnas de DRC indican el número de infracciones. LVS compara la red extraída del layout con el CDL.

| GDSII | Referencia | MOS | DRC básico | Máximo | Antena | Densidad | LVS |
|---|---|---:|---:|---:|---:|---:|---|
| [NOT_FILL](NOT_FILL.gds) | [CDL](NOT_FILL.cdl) | 2 | 0 | 0 | 0 | 0 | Coincide |
| [AND2_FILL](AND2_FILL.gds) | [CDL](AND2_FILL.cdl) | 6 | 0 | 0 | 0 | 0 | Coincide |
| [OR2_FILL](OR2_FILL.gds) | [CDL](OR2_FILL.cdl) | 6 | 0 | 0 | 0 | 0 | Coincide |
| [XOR2_FILL](XOR2_FILL.gds) | [CDL](XOR2_FILL.cdl) | 16 | 0 | 0 | 0 | 0 | Coincide |
| [XNOR2_FILL](XNOR2_FILL.gds) | [CDL](XNOR2_FILL.cdl) | 16 | 0 | 0 | 0 | 0 | Coincide |
| [NAND2_FILL](NAND2_FILL.gds) | [CDL](NAND2_FILL.cdl) | 4 | 0 | 0 | 0 | 0 | Coincide |
| [NOR2_FILL](NOR2_FILL.gds) | [CDL](NOR2_FILL.cdl) | 4 | 0 | 0 | 0 | 0 | Coincide |

## Uso y alcance

En **Geometría → Instancia…**, elige una variante `_FILL` para repetir la comprobación aislada. El relleno ocupa una zona adicional por encima del circuito. Para conectar varias puertas usa las celdas compactas. Estas también pasaron LVS y los controles básico, máximo y de antena. Al medir cada una por separado aparecen nueve infracciones de densidad. Calcula el relleno del diseño integrado después del enrutado y vuelve a ejecutar DRC y LVS.

Las pruebas de tablas de verdad evalúan las redes CDL con interruptores ideales. No caracterizan retardos, consumo ni márgenes de ruido.

## Reproducción

Desde la raíz del proyecto con el PDK y KLayout configurados en NODALAB, ejecuta

```sh
cargo test --locked --manifest-path desktop/Cargo.toml cmos_truth_tables
cargo test --locked --manifest-path desktop/Cargo.toml reusable_gate_checks -- --ignored --nocapture
```

La prueba externa genera las dos variantes de cada celda, las vuelve a abrir y comprueba sus referencias. Para guardar los GDSII y CDL con relleno, define `NODALAB_TEST_OUTPUT` con la ruta absoluta de un directorio existente.
