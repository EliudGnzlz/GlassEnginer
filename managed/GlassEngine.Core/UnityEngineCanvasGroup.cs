// ============================================================
// CanvasGroup — el grupo de UI de Unity que atenúa y
// habilita/deshabilita un subárbol entero de elementos
// (manual Unity class-CanvasGroup: el alfa del grupo se
// multiplica con el del elemento y con el de los grupos
// anidados; ignoreParentGroups corta la herencia).
//
// Una sola fuente de verdad: el dato nativo CanvasGroupData de
// la entidad. La fachada lee el serializado al materializarse
// y los setters escriben ese dato por el puente; el pintor
// compone el alfa efectivo una sola vez. Antes el setter
// horneaba el alfa en los colores de Text/Image hijos: con el
// pintor componiendo el grupo eso multiplicaba dos veces.
// ============================================================
using GlassEngine.Core;
using UnityEngine.EventSystems;

namespace UnityEngine
{
    public class CanvasGroup : UIBehaviour
    {
        private float _alpha = 1f;
        private bool _interactable = true;
        private bool _blocksRaycasts = true;
        private bool _ignoreParentGroups = false;
        private bool _cargado;

        // El componente se materializa sin datos (GetComponent sobre
        // el marcador de la entidad): el serializado se lee del
        // puente en el primer acceso, como en Unity el campo ya
        // viene puesto al devolver el componente.
        private void CargarSiFalta()
        {
            if (_cargado)
                return;
            _cargado = true;
            if (gameObject is not null && gameObject.EntityId != 0
                && RuntimeBridge.CanvasGroupGet(gameObject.EntityId, out float alpha, out int banderas))
            {
                _alpha = Mathf.Clamp01(alpha);
                _interactable = (banderas & 1) != 0;
                _blocksRaycasts = (banderas & 2) != 0;
                _ignoreParentGroups = (banderas & 4) != 0;
            }
        }

        private void EscribirNativo()
        {
            if (gameObject is null || gameObject.EntityId == 0)
                return;
            int banderas = (_interactable ? 1 : 0)
                | (_blocksRaycasts ? 2 : 0)
                | (_ignoreParentGroups ? 4 : 0);
            RuntimeBridge.CanvasGroupSet(gameObject.EntityId, _alpha, banderas);
        }

        public float alpha
        {
            get { CargarSiFalta(); return _alpha; }
            set { CargarSiFalta(); _alpha = Mathf.Clamp01(value); EscribirNativo(); }
        }

        public bool interactable
        {
            get { CargarSiFalta(); return _interactable; }
            set { CargarSiFalta(); _interactable = value; EscribirNativo(); }
        }

        public bool blocksRaycasts
        {
            get { CargarSiFalta(); return _blocksRaycasts; }
            set { CargarSiFalta(); _blocksRaycasts = value; EscribirNativo(); }
        }

        public bool ignoreParentGroups
        {
            get { CargarSiFalta(); return _ignoreParentGroups; }
            set { CargarSiFalta(); _ignoreParentGroups = value; EscribirNativo(); }
        }
    }
}
