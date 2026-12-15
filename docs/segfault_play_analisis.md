# Segfault Play — análisis

Fecha: 2026-12-15. Rama: `lu/segfault-play` sobre main.
Remedición de Rayo: Play segfault 139 al primer frame con
corpus, reproducible 2/2. Huecos: 36 refs ScriptableObject
sin guid, campos sin destino, 24 colliders de malla sin
geometría, Environment_Prototyping no encontrado.

Aislamiento: escena mínima sin mallas importadas (ya medida
en sondas, sin segfault) vs escena con mallas del repo en
Play. Criterio real: proceso vivo tras Play o segfault.

## Consumo

DeepSeek flash: 1 llamada, 93 prompt / 923 completion
(355 razonamiento).
