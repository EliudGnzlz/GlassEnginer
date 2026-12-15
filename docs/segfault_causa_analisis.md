# Segfault causa — análisis

Fecha: 2026-12-15. Rama: `lu/segfault-causa` sobre main.
Causa doble de Análisis: GetComponent<CapsuleCollider> null
con collider importado; excepción en Awake cruzando FFI.

Arreglo general: materializar cualquier subclase de Collider
pedida si hay collider nativo; try/catch en EnsureAwake y
despacho de contactos. Sonda con criterio real.

## Consumo

DeepSeek flash: 1 llamada, 84 prompt / 679 completion
(225 razonamiento).
