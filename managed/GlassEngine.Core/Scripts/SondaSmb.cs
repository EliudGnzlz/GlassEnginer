using System;
using System.Collections.Generic;
using System.Text.Json;
using UnityEngine;

namespace GlassEngine.Core.Scripts;

/// <summary>
/// Sonda de recepción de callbacks de StateMachineBehaviour.
/// </summary>
public class SondaSmbBehaviour : StateMachineBehaviour
{
    public float marca;

    public static readonly List<string> Registro = new();

    public static StateMachineBehaviour? UltimaInstancia;
    public static Animator? UltimoAnimator;
    public static int UltimoFullPathHash;
    public static int UltimoLayerIndex;

    public override void OnStateEnter(Animator animator, AnimatorStateInfo stateInfo, int layerIndex)
    {
        Registro.Add($"Enter:{stateInfo.shortNameHash}:{layerIndex}:{stateInfo.normalizedTime:0.###}:{stateInfo.length:0.###}:{stateInfo.speed:0.###}:{stateInfo.tagHash}");
        // Solo la clase base fija la referencia de la sonda: el derivado
        // también entra y no debe pisarla.
        if (GetType() == typeof(SondaSmbBehaviour))
        {
            UltimaInstancia = this;
            UltimoAnimator = animator;
            UltimoFullPathHash = stateInfo.fullPathHash;
            UltimoLayerIndex = layerIndex;
        }
    }

    public override void OnStateUpdate(Animator animator, AnimatorStateInfo stateInfo, int layerIndex)
    {
        Registro.Add($"Update:{stateInfo.shortNameHash}:{layerIndex}:{stateInfo.normalizedTime:0.###}:{stateInfo.length:0.###}:{stateInfo.speed:0.###}:{stateInfo.tagHash}");
    }

    public override void OnStateExit(Animator animator, AnimatorStateInfo stateInfo, int layerIndex)
    {
        Registro.Add($"Exit:{stateInfo.shortNameHash}:{layerIndex}:{stateInfo.normalizedTime:0.###}:{stateInfo.length:0.###}:{stateInfo.speed:0.###}:{stateInfo.tagHash}");
    }

    public override void OnStateMachineEnter(Animator animator, int stateMachinePathHash)
    {
        Registro.Add($"MachineEnter:{stateMachinePathHash}");
    }

    public override void OnStateMachineExit(Animator animator, int stateMachinePathHash)
    {
        Registro.Add($"MachineExit:{stateMachinePathHash}");
    }
}

/// <summary>Variante derivada de la sonda base.</summary>
public class SondaSmbDerivado : SondaSmbBehaviour
{
}

/// <summary>Sonda que falla en OnStateEnter y sigue registrando updates.</summary>
public class SondaSmbExplosivo : StateMachineBehaviour
{
    public static int Updates;

    public override void OnStateEnter(Animator animator, AnimatorStateInfo stateInfo, int layerIndex)
    {
        throw new InvalidOperationException("sonda smb explosivo");
    }

    public override void OnStateUpdate(Animator animator, AnimatorStateInfo stateInfo, int layerIndex)
    {
        Updates++;
        SondaSmbBehaviour.Registro.Add("ExplosivoUpdate");
    }
}

/// <summary>Sonda sin adjuntos en el escenario.</summary>
public class SondaSmbAusente : StateMachineBehaviour
{
}

/// <summary>Ejecuta la sonda SMB y devuelve el resultado en JSON.</summary>
public static class SondaSmbProbe
{
    public static string Ejecutar(ulong entityId)
    {
        GameObject go = GameObject.GetOrCreateConNombreReal(entityId);
        Animator animator = go.GetComponent<Animator>() ?? new Animator { gameObject = go };

        SondaSmbBehaviour[]? behaviours = animator.GetBehaviours<SondaSmbBehaviour>();
        int getBehavioursBaseCount = behaviours?.Length ?? -1;

        int contieneUltima = 0;
        if (behaviours is not null && SondaSmbBehaviour.UltimaInstancia is not null)
        {
            foreach (SondaSmbBehaviour b in behaviours)
            {
                if (ReferenceEquals(b, SondaSmbBehaviour.UltimaInstancia))
                {
                    contieneUltima = 1;
                    break;
                }
            }
        }

        int ausenteBehavioursEsNull = animator.GetBehaviours<SondaSmbAusente>() is null ? 1 : 0;
        int ausenteBehaviourEsNull = animator.GetBehaviour<SondaSmbAusente>() is null ? 1 : 0;

        int porHashCount = animator.GetBehaviours<SondaSmbBehaviour>(
            SondaSmbBehaviour.UltimoFullPathHash,
            SondaSmbBehaviour.UltimoLayerIndex)?.Length ?? -1;

        SondaSmbBehaviour? instancia = animator.GetBehaviour<SondaSmbBehaviour>();

        var resultado = new Dictionary<string, object?>
        {
            ["registro"] = new List<string>(SondaSmbBehaviour.Registro),
            ["get_behaviours_base_count"] = getBehavioursBaseCount,
            ["contiene_ultima"] = contieneUltima,
            ["get_behaviours_ausente_es_null"] = ausenteBehavioursEsNull,
            ["get_behaviour_ausente_es_null"] = ausenteBehaviourEsNull,
            ["get_behaviours_por_hash_count"] = porHashCount,
            ["marca"] = instancia?.marca ?? -999f,
            ["explosivo_updates"] = SondaSmbExplosivo.Updates,
            ["animator_entity"] = SondaSmbBehaviour.UltimoAnimator?.EntityId ?? 0,
            ["layer_count"] = animator.layerCount,
            ["layer_name_0"] = animator.GetLayerName(0),
        };

        return JsonSerializer.Serialize(resultado);
    }
}
