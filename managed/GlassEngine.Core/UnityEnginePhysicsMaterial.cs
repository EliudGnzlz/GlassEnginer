namespace UnityEngine;

/// <summary>Cómo se combinan fricción/rebote de dos materiales.</summary>
public enum PhysicsMaterialCombine
{
    Average = 0,
    Multiply = 1,
    Minimum = 2,
    Maximum = 3,
}

/// <summary>
/// Material físico de un collider, como en Unity. Envuelve el
/// material nativo del motor: escribir una propiedad de un
/// material ya asignado a un collider se aplica en sitio a todos
/// los colliders vivos con ese material (efecto real en Play, no
/// solo al adjuntar). La escritura vive en memoria y muere al
/// salir de Play; ningún script corrompe un asset.
/// </summary>
public class PhysicsMaterial : Object
{
    private float _dynamicFriction = 0.6f;
    private float _staticFriction = 0.6f;
    private float _bounciness;
    private PhysicsMaterialCombine _frictionCombine = PhysicsMaterialCombine.Average;
    private PhysicsMaterialCombine _bounceCombine = PhysicsMaterialCombine.Average;

    /// <summary>Id nativo del material (0 = aún no creado en el motor).</summary>
    internal uint IdNativo { get; private set; }

    public PhysicsMaterial()
    {
    }

    public PhysicsMaterial(string name)
    {
        this.name = name;
    }

    internal PhysicsMaterial(uint idNativo)
    {
        IdNativo = idNativo;
        SincronizarDesdeNativo();
    }

    /// <summary>Crea el material nativo si aún no existe y devuelve su id.</summary>
    internal uint AsegurarNativo()
    {
        if (IdNativo == 0)
        {
            IdNativo = GlassEngine.Core.RuntimeBridge.MaterialCreate(
                _dynamicFriction, _staticFriction, _bounciness,
                (int)_frictionCombine, (int)_bounceCombine);
        }
        return IdNativo;
    }

    private void SincronizarDesdeNativo()
    {
        if (IdNativo != 0 && GlassEngine.Core.RuntimeBridge.MaterialGet(
                IdNativo, out float df, out float sf, out float b, out int fc, out int bc))
        {
            _dynamicFriction = df;
            _staticFriction = sf;
            _bounciness = b;
            _frictionCombine = (PhysicsMaterialCombine)fc;
            _bounceCombine = (PhysicsMaterialCombine)bc;
        }
    }

    private void EmpujarAlNativo()
    {
        if (IdNativo != 0)
        {
            GlassEngine.Core.RuntimeBridge.MaterialSet(
                IdNativo, _dynamicFriction, _staticFriction, _bounciness,
                (int)_frictionCombine, (int)_bounceCombine);
        }
    }

    /// <summary>Fricción dinámica.</summary>
    public float dynamicFriction
    {
        get { SincronizarDesdeNativo(); return _dynamicFriction; }
        set { _dynamicFriction = value; EmpujarAlNativo(); }
    }

    /// <summary>Fricción estática.</summary>
    public float staticFriction
    {
        get { SincronizarDesdeNativo(); return _staticFriction; }
        set { _staticFriction = value; EmpujarAlNativo(); }
    }

    /// <summary>Rebote (0 = sin rebote, 1 = rebote total).</summary>
    public float bounciness
    {
        get { SincronizarDesdeNativo(); return _bounciness; }
        set { _bounciness = value; EmpujarAlNativo(); }
    }

    /// <summary>Combinación de fricción con el otro material.</summary>
    public PhysicsMaterialCombine frictionCombine
    {
        get { SincronizarDesdeNativo(); return _frictionCombine; }
        set { _frictionCombine = value; EmpujarAlNativo(); }
    }

    /// <summary>Combinación de rebote con el otro material.</summary>
    public PhysicsMaterialCombine bounceCombine
    {
        get { SincronizarDesdeNativo(); return _bounceCombine; }
        set { _bounceCombine = value; EmpujarAlNativo(); }
    }
}

/// <summary>
/// Nombre clásico de <see cref="PhysicsMaterial"/> (Unity lo
/// mantiene como alias obsoleto pero compilable).
/// </summary>
public class PhysicMaterial : PhysicsMaterial
{
    public PhysicMaterial()
    {
    }

    public PhysicMaterial(string name) : base(name)
    {
    }
}
