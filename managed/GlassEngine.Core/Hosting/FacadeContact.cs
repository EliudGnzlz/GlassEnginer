using System;

namespace GlassEngine.Core.Hosting;

/// <summary>
/// Conversión de los contactos del núcleo a los tipos de la fachada
/// UnityEngine que reciben los OnCollision*/OnTrigger* del usuario (D9).
/// </summary>
internal static class FacadeContact
{
    /// <summary>
    /// Collision del núcleo → UnityEngine.Collision. El gameObject se
    /// reutiliza tal cual: en ambos tipos es la OTRA entidad del par.
    /// impulse = normal × impulso escalar, también por punto.
    /// </summary>
    internal static UnityEngine.Collision ToFacade(GlassEngine.Core.Collision collision, ulong ownEntityId)
    {
        GlassEngine.Core.ContactPoint[] source = collision.contacts ?? Array.Empty<GlassEngine.Core.ContactPoint>();
        UnityEngine.ContactPoint[] contacts = source.Length == 0
            ? Array.Empty<UnityEngine.ContactPoint>()
            : new UnityEngine.ContactPoint[source.Length];

        UnityEngine.Collider? propio = ownEntityId == 0
            ? null
            : UnityEngine.Physics.EnvolverCollider(ownEntityId);
        UnityEngine.Collider? ajeno = collision.gameObject is null
            ? null
            : UnityEngine.Physics.EnvolverCollider(collision.gameObject.EntityId);

        for (int i = 0; i < source.Length; i++)
        {
            GlassEngine.Core.ContactPoint c = source[i];
            contacts[i] = new UnityEngine.ContactPoint
            {
                point = c.point,
                normal = c.normal,
                separation = c.separation,
                impulse = c.normal * c.impulse,
                thisCollider = propio,
                otherCollider = ajeno,
            };
        }

        return new UnityEngine.Collision(
            collision.gameObject,
            contacts,
            collision.normal * collision.impulse,
            collision.relativeVelocity)
        {
            OwnEntityId = ownEntityId,
        };
    }

    /// <summary>
    /// Collider real de la otra entidad para OnTrigger*(Collider): el
    /// componente de fachada si existe (con su gameObject y transform
    /// reales) o una envoltura mínima.
    /// </summary>
    internal static UnityEngine.Collider ColliderOf(ulong otherEntityId, string? otherName)
    {
        if (otherEntityId != 0)
            return UnityEngine.Physics.EnvolverCollider(otherEntityId);
        UnityEngine.GameObject go = UnityEngine.GameObject.GetOrCreate(otherEntityId, otherName ?? "Entity");
        return new UnityEngine.Collider { gameObject = go };
    }

    /// <summary>Sin estado en v1: no hay caché que limpiar.</summary>
    internal static void Reset()
    {
    }
}
