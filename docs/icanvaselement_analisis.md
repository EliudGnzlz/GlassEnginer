# Análisis: raíz MultiInputSlider (ICanvasElement.IsDestroyed)

Solo análisis con propuesta; sin implementar hasta la decisión
de Rayo.

## Hechos

- Cuarentena tras Animator: 13. La única raíz es
  MultiInputSlider.cs CS0535: implementa `ICanvasElement`
  directo sobre `Selectable` y no define `IsDestroyed()`.
  Detrás caen en cascada QuickOptionsPopup, FirearmOverheat y
  la familia de menús de opciones (18 en la medición anterior).
- En el ugui actual de Unity, `ICanvasElement` incluye
  `bool IsDestroyed()` y `Graphic` lo implementa. En el ugui de
  la época del paquete, la interfaz no tenía ese miembro: por
  eso el código del paquete compila en su Unity y no contra
  nuestra fachada.
- Nuestra fachada sigue la interfaz actual: `ICanvasElement`
  declara `IsDestroyed()` y `Graphic` lo implementa desde el
  arreglo de la pila.

## Opciones

### A. Quitar IsDestroyed de la interfaz (seguir la época)

- A favor: el código viejo compila tal cual.
- En contra: código moderno que llame `elemento.IsDestroyed()`
  a través de la interfaz deja de compilar; la fachada se
  aleja de la API actual de Unity, contra el criterio de
  fachada general vigente.

### B. Método de interfaz por defecto (DIM, C# 8+)

`bool IsDestroyed() => false;` como implementación por defecto
en la interfaz.

- A favor: implementadores viejos sin el miembro compilan;
  llamantes modernos a través de la interfaz siguen
  compilando; `Graphic` conserva su implementación real
  (la suya manda sobre la por defecto). Es el mecanismo
  general que C# diseñó exactamente para evolucionar
  interfaces sin romper implementadores. Nuestro proyecto es
  net8 (LangVersion 12 por defecto): soportado sin cambios de
  configuración.
- En contra: divergencia declarada frente a Unity, donde el
  miembro es obligatorio; un implementador que olvide
  IsDestroyed devuelve false siempre (en Unity no compilaría).
  Semántica razonable: un elemento que no declara destrucción
  se trata como vivo, y nuestro registro de reconstrucción ya
  tolera elementos vivos.

### C. No tocar nada

- La raíz y su cascada quedan en cuarentena para siempre en
  paquetes de esa época. Contra el objetivo de que cualquier
  .unitypackage funcione entero.

## Propuesta

Opción B: DIM en `ICanvasElement.IsDestroyed()` con
divergencia declarada en el comentario de la interfaz. Es
general (vale para cualquier paquete viejo o nuevo, nada a
medida), no rompe a ningún llamante moderno y desbloquea la
raíz con su cascada. Techo: cuarentena 13 → ~0-2 si la cascada
entera dependía de esta raíz (techo, no promesa; remedición de
Rayo).

Si Rayo prefiere seguir la interfaz actual sin divergencia
(opción A o C), lo dejo como está y sigo con lo que marque el
volcado detrás.

Consumo del análisis: 0 llamadas.
