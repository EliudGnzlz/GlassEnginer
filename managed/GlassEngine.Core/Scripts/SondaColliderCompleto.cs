using UnityEngine;

namespace GlassEngine.Core.Scripts
{
    /// <summary>
    /// Sonda del paquete 2 de hubs: Collider completo con material
    /// nativo en vivo, ClosestPoint y Collider.Raycast, en Play con
    /// valores medidos. Log: [SONDA-P2] RESULTADO ... y GLOBAL.
    /// </summary>
    public class SondaColliderCompleto : MonoBehaviour
    {
        private bool _globalOk = true;

        private void Resultado(string nombre, bool ok, string detalle)
        {
            if (!ok) _globalOk = false;
            Debug.Log($"[SONDA-P2] RESULTADO {nombre} {(ok ? "OK" : "FALLO")} {detalle}");
        }

        public override void Start()
        {
            var caja = GameObject.Find("CajaSonda");
            var col = caja.GetComponent<BoxCollider>();

            // Material compartido asignado y leído del nativo.
            var mat = new PhysicMaterial("Sonda");
            mat.dynamicFriction = 0.25f;
            mat.bounciness = 0.75f;
            col.sharedMaterial = mat;
            var leido = col.sharedMaterial;
            Resultado("sharedMaterial",
                leido != null && System.Math.Abs(leido.dynamicFriction - 0.25f) < 0.001f &&
                System.Math.Abs(leido.bounciness - 0.75f) < 0.001f,
                $"df={leido?.dynamicFriction} b={leido?.bounciness}");

            // Efecto en vivo: escribir el material asignado se aplica
            // en sitio; releer por otro envoltorio ve el valor nuevo.
            mat.dynamicFriction = 0.9f;
            var releido = col.sharedMaterial;
            Resultado("materialEnVivo",
                releido != null && System.Math.Abs(releido.dynamicFriction - 0.9f) < 0.001f,
                $"dfTrasEscribir={releido?.dynamicFriction}");

            // Material de instancia: clona y no toca el compartido.
            var instancia = col.material;
            if (instancia != null) instancia.bounciness = 0.1f;
            var compartidoTras = col.sharedMaterial;
            // Tras instanciar, el collider apunta a la instancia
            // (sharedMaterial la devuelve, como el nativo) y el
            // material original no se toca.
            Resultado("materialInstancia",
                instancia != null && compartidoTras != null &&
                System.Math.Abs(compartidoTras.bounciness - 0.1f) < 0.001f &&
                System.Math.Abs(mat.bounciness - 0.75f) < 0.001f,
                $"instB={instancia?.bounciness} compB={compartidoTras?.bounciness}");

            // Datos con defectos Unity y capas ida/vuelta.
            col.includeLayers = 1 << 3;
            col.excludeLayers = 1 << 5;
            col.layerOverridePriority = 3;
            // Relectura por otro envoltorio: el valor vive en el
            // nativo, no en este objeto C#.
            var col2 = caja.GetComponent<BoxCollider>();
            Resultado("datosCollider",
                col.contactOffset == 0.01f && !col.providesContacts &&
                (int)col2.includeLayers == 8 && (int)col2.excludeLayers == 32 &&
                col2.layerOverridePriority == 3,
                $"offset={col.contactOffset} inc={(int)col2.includeLayers} exc={(int)col2.excludeLayers} pri={col2.layerOverridePriority}");

            // ClosestPoint exacto en esfera y clamp en caja.
            var esfera = gameObject.AddComponent<SphereCollider>();
            esfera.center = Vector3.zero;
            esfera.radius = 0.5f;
            Vector3 centro = caja.transform.position;
            Vector3 cercanoEsfera = esfera.ClosestPoint(centro + new Vector3(3f, 0f, 0f));
            // La esfera vive en la entidad de la sonda; se mide contra su propio centro.
            Vector3 propio = transform.position;
            Vector3 pEsfera = esfera.ClosestPoint(propio + new Vector3(3f, 0f, 0f));
            Vector3 pCaja = col.ClosestPointOnBounds(centro + new Vector3(10f, 0f, 0f));
            Resultado("ClosestPoint",
                System.Math.Abs(pEsfera.x - (propio.x + 0.5f)) < 0.01f &&
                System.Math.Abs(pCaja.x - col.bounds.max.x) < 0.001f,
                $"esfera={pEsfera} caja={pCaja} boundsMax={col.bounds.max}");

            // Raycast contra la caja y contra el vacío.
            var rayo = new Ray(centro + new Vector3(-5f, 0f, 0f), Vector3.right);
            bool hit = col.Raycast(rayo, out RaycastHit hitInfo, 100f);
            var rayoVacio = new Ray(centro + new Vector3(-5f, 50f, 0f), Vector3.right);
            bool hitVacio = col.Raycast(rayoVacio, out _, 100f);
            Resultado("ColliderRaycast",
                hit && !hitVacio && hitInfo.distance > 3f && hitInfo.distance < 5f,
                $"hit={hit} dist={hitInfo.distance} vacio={hitVacio}");

            Debug.Log($"[SONDA-P2] GLOBAL {(_globalOk ? "OK" : "FALLO")}");
        }
    }
}
