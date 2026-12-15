# Huecos corpus — análisis

Fecha: 2026-12-15. Rama: `lu/huecos-corpus` sobre main.

Huecos medidos: 36 refs ScriptableObject sin guid en null,
campos serializados sin destino, 24 colliders de malla sin
geometría, Environment_Prototyping no encontrado.

Mecanismo general: null declarado y reportado, nunca inventar
guids/geometría; MeshCollider sin malla no debe tumbar Play.
Sonda con criterio real de esos comportamientos.

## Consumo

DeepSeek flash: 1 llamada, 96 prompt / 923 completion
(532 razonamiento).
