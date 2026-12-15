# Cuarentena 7 exacto 2 — análisis

Fecha: 2026-12-15. Rama: `lu/cuarentena7-exacto2` sobre main
`c2372d0`. Remedición: 975/969/969, cuarentena 7, raíz única
con 3 errores.

Causas exactas: CanvasRenderer.SetMaterial(Material, Texture)
y TextGenerator.lines como IList<UILineInfo>.

## Techo declarado

Cuarentena 7 → 0-2 si la raíz compila. Techo, no promesa;
remedición de Rayo.

## Consumo

DeepSeek flash: 1 llamada, 90 prompt / 970 completion
(818 razonamiento).
