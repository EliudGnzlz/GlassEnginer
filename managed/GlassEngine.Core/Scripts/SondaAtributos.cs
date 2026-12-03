// Sonda de atributos del Inspector: una clase con todos los atributos
// de campo y de clase que el descriptor debe recoger y el editor debe
// pintar con su semántica de Unity. Sus registros [SONDA-ATRIBUTOS]
// evidencian en el físico que los valores llegan aplicados (incluido
// el campo con [HideInInspector], que se serializa igual) y que el
// método [ContextMenu] y el gancho [RuntimeInitializeOnLoadMethod]
// corren cuando toca.

using System;
using System.Collections.Generic;
using UnityEngine;

[AddComponentMenu("Sondas/Sonda Atributos")]
[HelpURL("https://example.com/sonda-atributos")]
[RequireComponent(typeof(Rigidbody))]
public class SondaAtributos : MonoBehaviour
{
    [Header("Movimiento")]
    [Tooltip("Velocidad en m/s")]
    [Range(0f, 10f)]
    public float velocidad = 2.5f;

    [Min(1f)]
    public int reintentos = 3;

    [HideInInspector]
    public float secreto = 42f;

    [Space(12f)]
    public bool activo = true;

    [Multiline(3)]
    public string nota = "nota inicial";

    [TextArea(2, 4)]
    public string descripcion = "descripcion inicial";

    [ColorUsage(false)]
    public Color tinte = new Color(1f, 0.5f, 0.25f, 1f);

    [ColorUsage(true, true)]
    public Color brilloHdr = new Color(2f, 1f, 0.5f, 1f);

    public Modo modo = Modo.Patrulla;
    public Vector3 direccion = new Vector3(1f, 0f, 0f);
    public List<int> patron = new List<int> { 1, 2 };
    public Tunel tunel = new Tunel { longitud = 7f, salidas = 2 };

    private int contadorMenu;

    [ContextMenu("Reiniciar contador")]
    private void ReiniciarContador()
    {
        contadorMenu = 0;
        Debug.Log("[SONDA-ATRIBUTOS] ContextMenu 'Reiniciar contador' invocado");
    }

    [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
    private static void AlCargarEscena()
    {
        Debug.Log("[SONDA-ATRIBUTOS] RuntimeInitializeOnLoadMethod AfterSceneLoad ejecutado");
    }

    private new void Awake()
    {
        Debug.Log(FormattableString.Invariant(
            $"[SONDA-ATRIBUTOS] velocidad={velocidad} reintentos={reintentos} secreto={secreto} activo={activo} modo={modo} tinte=({tinte.r},{tinte.g},{tinte.b},{tinte.a})"));
    }
}
