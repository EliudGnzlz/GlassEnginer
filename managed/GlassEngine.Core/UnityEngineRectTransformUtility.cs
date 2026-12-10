// ====
// P-B: RectTransformUtility — conversión entre pantalla y rects de UI.
//
// Límite honesto de la fachada: no hay puente nativo que devuelva las
// esquinas de un rect ya resueltas por el motor, y el RectTransform de
// fachada guarda su propio estado (anchoredPosition/sizeDelta/anclas/
// pivote) sin materializarse desde los datos nativos de la escena. El
// rect en pantalla se resuelve subiendo la cadena de padres
// RectTransform hasta la raíz, cuyo tamaño se asume la pantalla
// (canvas Overlay 1:1, sin rotación ni escala de canvas). En cada
// nivel: tamaño = sizeDelta + (anchorMax-anchorMin)*tamañoPadre y
// esquina mínima = anchorMin*tamañoPadre + offsetMin. Un ancestro que
// no es RectTransform no aporta transformación: se sigue subiendo. La
// cámara se acepta por compatibilidad de firma; sin proyección real en
// la fachada, un canvas en modo Camera/World se resuelve igual que el
// Overlay y queda declarado como aproximación.
// ====

using System.Collections.Generic;

namespace UnityEngine
{
    public static class RectTransformUtility
    {
        /// <summary>True si el punto de pantalla cae dentro del rect (sin cámara: canvas Overlay).</summary>
        public static bool RectangleContainsScreenPoint(RectTransform rect, Vector2 screenPoint)
            => RectangleContainsScreenPoint(rect, screenPoint, null);

        /// <summary>True si el punto de pantalla cae dentro del rect. La cámara no afecta al resultado en esta fachada (ver cabecera).</summary>
        public static bool RectangleContainsScreenPoint(RectTransform rect, Vector2 screenPoint, Camera cam)
        {
            if (rect == null)
                return false;
            Rect enPantalla = ResolverEnPantalla(rect);
            return screenPoint.x >= enPantalla.x
                && screenPoint.x <= enPantalla.x + enPantalla.width
                && screenPoint.y >= enPantalla.y
                && screenPoint.y <= enPantalla.y + enPantalla.height;
        }

        /// <summary>
        /// Punto de pantalla a coordenadas locales del rect, con el
        /// origen en el pivote, como en Unity. Devuelve true si la
        /// conversión se pudo hacer (rect no nulo); que el punto caiga
        /// dentro es cosa de RectangleContainsScreenPoint.
        /// </summary>
        public static bool ScreenPointToLocalPointInRectangle(
            RectTransform rect, Vector2 screenPoint, Camera cam, out Vector2 localPoint)
        {
            if (rect == null)
            {
                localPoint = Vector2.zero;
                return false;
            }
            Rect enPantalla = ResolverEnPantalla(rect);
            float pivoteX = enPantalla.x + rect.pivot.x * enPantalla.width;
            float pivoteY = enPantalla.y + rect.pivot.y * enPantalla.height;
            localPoint = new Vector2(screenPoint.x - pivoteX, screenPoint.y - pivoteY);
            return true;
        }

        /// <summary>
        /// Punto de pantalla a punto de mundo sobre el plano del rect.
        /// Sin proyección real: coincide con el punto local en el plano
        /// XY (aproximación Overlay declarada en la cabecera).
        /// </summary>
        public static bool ScreenPointToWorldPointInRectangle(
            RectTransform rect, Vector2 screenPoint, Camera cam, out Vector3 worldPoint)
        {
            bool ok = ScreenPointToLocalPointInRectangle(rect, screenPoint, cam, out Vector2 local);
            worldPoint = new Vector3(local.x, local.y, 0f);
            return ok;
        }

        /// <summary>
        /// Punto de mundo a pantalla. Sin proyección de cámara en la
        /// fachada: devuelve (x, y) tal cual (aproximación Overlay).
        /// </summary>
        public static Vector2 WorldToScreenPoint(Camera cam, Vector3 worldPoint)
            => new Vector2(worldPoint.x, worldPoint.y);

        /// <summary>Redondea el punto a píxel entero (sin scaleFactor de CanvasScaler en la fachada).</summary>
        public static Vector2 PixelAdjustPoint(Vector2 point, Transform elementTransform, Canvas canvas)
            => new Vector2(Mathf.Round(point.x), Mathf.Round(point.y));

        /// <summary>
        /// Rect local ajustado a píxel: posición -pivote*tamaño y el
        /// tamaño resuelto en pantalla, redondeados a entero. El
        /// canvas se acepta por compatibilidad de firma (sin
        /// scaleFactor de CanvasScaler en la fachada).
        /// </summary>
        public static Rect PixelAdjustRect(RectTransform rectTransform, Canvas canvas)
        {
            if (rectTransform == null)
                return new Rect(0f, 0f, 0f, 0f);
            Rect enPantalla = ResolverEnPantalla(rectTransform);
            return new Rect(
                Mathf.Round(-rectTransform.pivot.x * enPantalla.width),
                Mathf.Round(-rectTransform.pivot.y * enPantalla.height),
                Mathf.Round(enPantalla.width),
                Mathf.Round(enPantalla.height));
        }

        /// <summary>
        /// Rect en coordenadas de pantalla resolviendo la cadena de
        /// padres RectTransform desde la raíz (tamaño = pantalla).
        /// </summary>
        private static Rect ResolverEnPantalla(RectTransform rect)
        {
            var cadena = new List<RectTransform>();
            for (Transform t = rect; t != null; t = t.parent)
            {
                if (t is RectTransform rt)
                    cadena.Add(rt);
            }
            var padreMin = Vector2.zero;
            var padreTam = new Vector2(Screen.width, Screen.height);
            Rect resuelto = new Rect(padreMin.x, padreMin.y, padreTam.x, padreTam.y);
            for (int i = cadena.Count - 1; i >= 0; i--)
            {
                RectTransform rt = cadena[i];
                float ancho = rt.sizeDelta.x + (rt.anchorMax.x - rt.anchorMin.x) * padreTam.x;
                float alto = rt.sizeDelta.y + (rt.anchorMax.y - rt.anchorMin.y) * padreTam.y;
                float minX = padreMin.x + rt.anchorMin.x * padreTam.x + rt.offsetMin.x;
                float minY = padreMin.y + rt.anchorMin.y * padreTam.y + rt.offsetMin.y;
                resuelto = new Rect(minX, minY, ancho, alto);
                padreMin = new Vector2(minX, minY);
                padreTam = new Vector2(ancho, alto);
            }
            return resuelto;
        }
    }
}
