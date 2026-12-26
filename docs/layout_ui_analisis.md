# layout-ui analisis
Diseno aprobado Rayo: cola por raiz de layout, ILayoutController base, limpieza de driven, dorados ignoreLayout/padre/fitter-en-grupo.
Estado: ILayoutController/LayoutGroup/ContentSizeFitter existen como respaldo v1 (UnityEngineUILayoutGrupos.cs).
Rebanada 1: cola por raiz + limpieza driven + dorado ignoreLayout.
Consumo 0.


Driven props: sin limpieza driven en v1; las posiciones las escribe el grupo cada reconstrucción (declarado).

Driven: limpieza al reconstruir (grupo reescribe posiciones); sin registro driven persistente v1.
