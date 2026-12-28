using GlassEngine.Core.Interop;

namespace GlassEngine.Core.Physics;

public enum ColliderType
{
    Box,
    Sphere,
    Capsule,
    Cylinder
}

public sealed class Collider
{
    private PhysicsMaterial _sharedMaterial;
    private PhysicsMaterial _instanceMaterial;
    private bool _materialInstanced;

    public ColliderType Type { get; set; } = ColliderType.Box;
    public Vector3 HalfExtents { get; set; } = new(0.5f, 0.5f, 0.5f);
    public float Radius { get; set; } = 0.5f;
    public ulong Handle { get; internal set; }
    public ulong EntityId { get; internal set; }
    public uint Index { get; internal set; }

    private uint _includeLayers;
    private uint _excludeLayers;
    private int _layerOverridePriority;

    /// <summary>Capas adicionales a la matriz que este collider puede
    /// contactar (Unity Collider.includeLayers). Defecto 0.</summary>
    public uint IncludeLayers
    {
        get
        {
            if (EntityId != 0)
            {
                long v = RuntimeBridge.ColliderGetIncludeLayers(EntityId, Index);
                if (v >= 0) _includeLayers = (uint)v;
            }
            return _includeLayers;
        }
        set
        {
            _includeLayers = value;
            if (EntityId != 0)
                RuntimeBridge.ColliderSetIncludeLayers(EntityId, Index, value);
        }
    }

    /// <summary>Capas que este collider no contacta (Unity
    /// Collider.excludeLayers; manda sobre el include). Defecto 0.</summary>
    public uint ExcludeLayers
    {
        get
        {
            if (EntityId != 0)
            {
                long v = RuntimeBridge.ColliderGetExcludeLayers(EntityId, Index);
                if (v >= 0) _excludeLayers = (uint)v;
            }
            return _excludeLayers;
        }
        set
        {
            _excludeLayers = value;
            if (EntityId != 0)
                RuntimeBridge.ColliderSetExcludeLayers(EntityId, Index, value);
        }
    }

    /// <summary>Prioridad ante decisiones de capas en conflicto
    /// (Unity Collider.layerOverridePriority). Defecto 0.</summary>
    public int LayerOverridePriority
    {
        get
        {
            if (EntityId != 0 && RuntimeBridge.ColliderGetLayerOverridePriority(
                    EntityId, Index, out int priority))
                _layerOverridePriority = priority;
            return _layerOverridePriority;
        }
        set
        {
            _layerOverridePriority = value;
            if (EntityId != 0)
                RuntimeBridge.ColliderSetLayerOverridePriority(EntityId, Index, value);
        }
    }

    public PhysicsMaterial sharedMaterial
    {
        get
        {
            if (EntityId == 0)
                return _sharedMaterial;

            uint materialId = RuntimeBridge.ColliderGetSharedMaterial(EntityId, Index);
            if (materialId == 0)
            {
                _sharedMaterial = null;
                return null;
            }

            if (_sharedMaterial != null && _sharedMaterial.MaterialId == materialId)
            {
                // El id es el mismo pero los valores pueden haber cambiado
                // (refresh_asset en Play): se refrescan en el objeto en caché.
                if (RuntimeBridge.MaterialGet(
                    materialId,
                    out float df,
                    out float sf,
                    out float b,
                    out int fc,
                    out int bc))
                {
                    _sharedMaterial.RefreshValues(
                        df, sf, b,
                        PhysicsMaterial.CombineFromNative(fc),
                        PhysicsMaterial.CombineFromNative(bc));
                }
                return _sharedMaterial;
            }

            _sharedMaterial = PhysicsMaterial.FromNative(materialId);
            return _sharedMaterial;
        }
        set
        {
            _sharedMaterial = value;
            _instanceMaterial = null;
            _materialInstanced = false;

            if (EntityId == 0)
                return;

            uint materialId = value == null ? 0 : value.EnsureRegistered();
            RuntimeBridge.ColliderSetSharedMaterial(EntityId, Index, materialId);
        }
    }

    public PhysicsMaterial material
    {
        get
        {
            if (_materialInstanced)
                return _instanceMaterial;

            if (EntityId == 0)
            {
                _instanceMaterial = _sharedMaterial == null
                    ? new PhysicsMaterial()
                    : _sharedMaterial.Clone();
                _materialInstanced = true;
                return _instanceMaterial;
            }

            uint materialId = RuntimeBridge.ColliderGetMaterial(EntityId, Index);
            if (materialId == 0)
                return null;

            _instanceMaterial = PhysicsMaterial.FromNative(materialId);
            _materialInstanced = _instanceMaterial != null;
            return _instanceMaterial;
        }
        set
        {
            if (EntityId == 0)
            {
                _instanceMaterial = value;
                _materialInstanced = true;
                return;
            }

            uint instanceId = RuntimeBridge.ColliderGetMaterial(EntityId, Index);
            if (instanceId == 0)
                return;

            PhysicsMaterial source = value ?? sharedMaterial ?? new PhysicsMaterial();
            RuntimeBridge.MaterialSet(
                instanceId,
                source.dynamicFriction,
                source.staticFriction,
                source.bounciness,
                PhysicsMaterial.CombineToNative(source.frictionCombine),
                PhysicsMaterial.CombineToNative(source.bounceCombine));

            _instanceMaterial = source.Clone();
            _instanceMaterial.AdoptNativeId(instanceId);
            _materialInstanced = true;
        }
    }
}
