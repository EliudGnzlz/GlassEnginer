# Cuarentena 7, capa CS0019 — análisis

Fecha: 2026-12-14. Rama: `lu/cuarentena7-cs0019` sobre main
`e47cb2c`. Censo: 975/969/969, cuarentena 7.

## Lo que pide la remedición

Fuera la causa RenderMode; entra CS0019 (operador == no
aplicable) en MultiInputSlider y su cascada, con CS0246 ×18
todavía presente según Rayo.

Lectura general: comparaciones entre tipos convertibles
(Vector2 con Vector3, por la conversión implícita que Unity
tiene) no resuelven el operador == en C# sin sobrecarga
explícita entre ambos tipos. Se añaden ==/!= cruzados
Vector2↔Vector3 y Vector3↔Vector4 con la misma tolerancia
que los homogéneos.

## Techo declarado

Si la raíz depende de esta capa, cuarentena 7 → ~0-2. Techo,
no promesa; remedición de Rayo.

## Propuesta

Operadores cruzados como capacidad general Unity.
