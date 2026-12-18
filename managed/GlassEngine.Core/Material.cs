using System;
using System.Text.Json;
using System.Text.Json.Serialization;
using UnityEngine;
using GlassEngine.Core;

namespace UnityEngine;

public enum MaterialCull
{
    Front,
    Back,
    Both
}

public enum MaterialBlendMode
{
    Alpha,
    Premultiply,
    Additive,
    Multiply
}

/// <summary>Conversion entre los enums C# y los strings de Rust.</summary>
internal static class MaterialEnums
{
    internal static string CullToRust(MaterialCull c) => c switch
    {
        MaterialCull.Front => "front",
        MaterialCull.Back => "back",
        _ => "both",
    };

    internal static MaterialCull CullFromRust(string? s) => s switch
    {
        "front" => MaterialCull.Front,
        "back" => MaterialCull.Back,
        "both" => MaterialCull.Both,
        _ => MaterialCull.Both,
    };

    internal static string BlendToRust(MaterialBlendMode b) => b switch
    {
        MaterialBlendMode.Premultiply => "premultiply",
        MaterialBlendMode.Additive => "additive",
        MaterialBlendMode.Multiply => "multiply",
        _ => "alpha",
    };

    internal static MaterialBlendMode BlendFromRust(string? s) => s switch
    {
        "alpha" => MaterialBlendMode.Alpha,
        "premultiply" => MaterialBlendMode.Premultiply,
        "additive" => MaterialBlendMode.Additive,
        "multiply" => MaterialBlendMode.Multiply,
        _ => MaterialBlendMode.Alpha,
    };
}

/// <summary>
/// DTO del JSON de MaterialData. Sin variant_of, variant_overrides ni
/// shader_properties: en M5 son de solo lectura y nunca se envian.
/// </summary>
internal sealed class MaterialJson
{
    [JsonPropertyName("shader")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? shader { get; set; }

    [JsonPropertyName("albedo")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float[]? albedo { get; set; }

    [JsonPropertyName("texture")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? texture { get; set; }

    [JsonPropertyName("metallic")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? metallic { get; set; }

    [JsonPropertyName("roughness")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? roughness { get; set; }

    [JsonPropertyName("emissive")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float[]? emissive { get; set; }

    [JsonPropertyName("emissive_intensity")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? emissive_intensity { get; set; }

    [JsonPropertyName("tiling")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float[]? tiling { get; set; }

    [JsonPropertyName("offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float[]? offset { get; set; }

    [JsonPropertyName("transparent")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? transparent { get; set; }

    [JsonPropertyName("normal_texture")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? normal_texture { get; set; }

    [JsonPropertyName("normal_scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? normal_scale { get; set; }

    [JsonPropertyName("metallic_roughness_texture")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? metallic_roughness_texture { get; set; }

    [JsonPropertyName("occlusion_texture")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? occlusion_texture { get; set; }

    [JsonPropertyName("occlusion_strength")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? occlusion_strength { get; set; }

    [JsonPropertyName("emissive_texture")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? emissive_texture { get; set; }

    [JsonPropertyName("alpha_clip")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? alpha_clip { get; set; }

    [JsonPropertyName("alpha_cutoff")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public float? alpha_cutoff { get; set; }

    [JsonPropertyName("cull")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? cull { get; set; }

    [JsonPropertyName("blend_mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? blend_mode { get; set; }

    [JsonPropertyName("preserve_specular")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? preserve_specular { get; set; }

    [JsonPropertyName("receive_shadows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? receive_shadows { get; set; }

    [JsonPropertyName("render_queue")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? render_queue { get; set; }

    [JsonPropertyName("specular_highlights")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? specular_highlights { get; set; }

    [JsonPropertyName("env_reflections")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? env_reflections { get; set; }
}

/// <summary>
/// Espejo administrado de un material nativo (compartido o instancia). La
/// fachada nunca escribe el SceneState: cada setter envia un JSON parcial al
/// puente Rust y solo actualiza el espejo si el motor acepto. Un handle
/// obsoleto marca el material como invalido y nunca se recrea en silencio.
/// </summary>
public sealed class Material
{
    /// <summary>Verdadero si la referencia no es nula, como el
    /// fake-null de UnityEngine.Object.</summary>
    public static implicit operator bool(Material material) => material is not null;

    private readonly System.Collections.Generic.Dictionary<string, Color> _coloresRespaldo =
        new System.Collections.Generic.Dictionary<string, Color>();
    private readonly System.Collections.Generic.Dictionary<string, float> _floatsRespaldo =
        new System.Collections.Generic.Dictionary<string, float>();

    public Color GetColor(string name) =>
        name is "_Color" or "_BaseColor" ? color
        : _coloresRespaldo.TryGetValue(name, out var c) ? c : Color.white;
    public Color GetColor(int nameID) => GetColor(nameID.ToString());
    public void SetColor(string name, Color value)
    {
        if (name is "_Color" or "_BaseColor") color = value;
        else _coloresRespaldo[name] = value;
    }
    public void SetColor(int nameID, Color value) => SetColor(nameID.ToString(), value);
    public float GetFloat(string name) =>
        _floatsRespaldo.TryGetValue(name, out var f) ? f : 0f;
    public float GetFloat(int nameID) => GetFloat(nameID.ToString());
    public void SetFloat(string name, float value) => _floatsRespaldo[name] = value;
    public void SetFloat(int nameID, float value) => SetFloat(nameID.ToString(), value);
    private readonly System.Collections.Generic.HashSet<string> _keywords =
        new System.Collections.Generic.HashSet<string>();
    public void EnableKeyword(string keyword) => _keywords.Add(keyword);
    public void DisableKeyword(string keyword) => _keywords.Remove(keyword);
    public bool IsKeywordEnabled(string keyword) => _keywords.Contains(keyword);
    public string[] shaderKeywords
    {
        get => System.Linq.Enumerable.ToArray(_keywords);
        set
        {
            _keywords.Clear();
            if (value != null)
                foreach (var k in value) _keywords.Add(k);
        }
    }
    public bool HasProperty(string name) =>
        name is "_Color" or "_BaseColor" or "_MainTex" ||
        _coloresRespaldo.ContainsKey(name) || _floatsRespaldo.ContainsKey(name);
    public bool HasProperty(int nameID) => HasProperty(nameID.ToString());

    private Color _albedo = Color.white;
    private string? _texture;
    private float _metallic;
    private float _roughness = 0.45f;
    private Color _emissive = Color.black;
    private float _emissiveIntensity = 0f;
    private Vector2 _tiling = Vector2.one;
    private Vector2 _offset = Vector2.zero;
    private bool _transparent;
    private string? _normalTexture;
    private float _normalScale = 1f;
    private string? _metallicRoughnessTexture;
    private string? _occlusionTexture;
    private float _occlusionStrength = 1f;
    private string? _emissiveTexture;
    private bool _alphaClip;
    private float _alphaCutoff = 0.5f;
    private MaterialCull _cull = MaterialCull.Both;
    private MaterialBlendMode _blendMode = MaterialBlendMode.Alpha;
    private bool _preserveSpecular = true;
    private bool _receiveShadows = true;
    private int _renderQueue = 2000;
    private bool _specularHighlights = true;
    private bool _envReflections = true;

    internal Material(uint handle, string name, string? baseName, bool isInstance)
    {
        Handle = handle;
        this.name = name;
        BaseName = baseName;
        IsInstance = isInstance;
        Refresh();
    }

    public string name { get; }

    private readonly System.Collections.Generic.Dictionary<string, UnityEngine.Texture>
        _texturasRespaldo = new System.Collections.Generic.Dictionary<string, UnityEngine.Texture>();

    /// <summary>Fija textura por nombre, como en Unity (respaldo v1).</summary>
    public void SetTexture(string name, UnityEngine.Texture value) =>
        _texturasRespaldo[name] = value;

    /// <summary>Fija textura por id, como en Unity (respaldo v1).</summary>
    public void SetTexture(int nameID, UnityEngine.Texture value) =>
        _texturasRespaldo[nameID.ToString()] = value;

    /// <summary>Lee textura por nombre, como en Unity.</summary>
    public UnityEngine.Texture GetTexture(string name) =>
        _texturasRespaldo.TryGetValue(name, out var t) ? t : null;
    internal string? BaseName { get; }
    internal uint Handle { get; }
    internal bool IsInstance { get; }
    public bool IsValid { get; private set; }

    /// <summary>Shader del material (solo lectura; se actualiza con Refresh).</summary>
    public string shader { get; private set; } = string.Empty;

    /// <summary>Relee el JSON completo del nativo. False si el handle es obsoleto.</summary>
    public bool Refresh()
    {
        string? json = Handle == 0 ? null : RuntimeBridge.MaterialGetJson(Handle);
        if (json is null)
        {
            IsValid = false;
            return false;
        }

        MaterialJson? dto;
        try
        {
            dto = JsonSerializer.Deserialize<MaterialJson>(json);
        }
        catch (JsonException ex)
        {
            RuntimeBridge.Log(3, "Material.Refresh: JSON invalido del motor: " + ex.Message);
            IsValid = false;
            return false;
        }
        if (dto is null)
        {
            IsValid = false;
            return false;
        }

        if (dto.shader is not null) shader = dto.shader;
        if (dto.albedo is { Length: 4 } a) _albedo = new Color(a[0], a[1], a[2], a[3]);
        _texture = dto.texture;
        if (dto.metallic is float m) _metallic = m;
        if (dto.roughness is float r) _roughness = r;
        if (dto.emissive is { Length: 3 } e) _emissive = new Color(e[0], e[1], e[2], 1f);
        if (dto.emissive_intensity is float ei) _emissiveIntensity = ei;
        if (dto.tiling is { Length: 2 } t) _tiling = new Vector2(t[0], t[1]);
        if (dto.offset is { Length: 2 } o) _offset = new Vector2(o[0], o[1]);
        if (dto.transparent is bool tr) _transparent = tr;
        _normalTexture = dto.normal_texture;
        if (dto.normal_scale is float ns) _normalScale = ns;
        _metallicRoughnessTexture = dto.metallic_roughness_texture;
        _occlusionTexture = dto.occlusion_texture;
        if (dto.occlusion_strength is float os) _occlusionStrength = os;
        _emissiveTexture = dto.emissive_texture;
        if (dto.alpha_clip is bool ac) _alphaClip = ac;
        if (dto.alpha_cutoff is float aco) _alphaCutoff = aco;
        if (dto.cull is not null) _cull = MaterialEnums.CullFromRust(dto.cull);
        if (dto.blend_mode is not null) _blendMode = MaterialEnums.BlendFromRust(dto.blend_mode);
        if (dto.preserve_specular is bool ps) _preserveSpecular = ps;
        if (dto.receive_shadows is bool rs) _receiveShadows = rs;
        if (dto.render_queue is int rq) _renderQueue = rq;
        if (dto.specular_highlights is bool sh) _specularHighlights = sh;
        if (dto.env_reflections is bool er) _envReflections = er;

        IsValid = true;
        return true;
    }

    /// <summary>Libera la instancia nativa; el material queda invalido.</summary>
    public void Release()
    {
        if (!IsValid) return;
        RuntimeBridge.MaterialReleaseInstance(Handle);
        IsValid = false;
    }

    public Color albedo
    {
        get => _albedo;
        set
        {
            if (!PuedeEscribir("albedo")) return;
            if (value.r == _albedo.r && value.g == _albedo.g && value.b == _albedo.b && value.a == _albedo.a) return;
            if (Enviar("albedo", new MaterialJson { albedo = new[] { value.r, value.g, value.b, value.a } }))
                _albedo = value;
        }
    }

/// <summary>
/// Color principal del material. En Unity corresponde a la propiedad _Color; en esta fachada
/// se mapea directamente al albedo.
/// </summary>
public Color color
{
    get => albedo;
    set => albedo = value;
}

    public string? texture
    {
        get => _texture;
        set
        {
            if (!PuedeEscribirTexto("texture", value)) return;
            if (value == _texture) return;
            if (Enviar("texture", new MaterialJson { texture = value })) _texture = value;
        }
    }

    public float metallic
    {
        get => _metallic;
        set
        {
            if (!PuedeEscribir("metallic")) return;
            if (value == _metallic) return;
            if (Enviar("metallic", new MaterialJson { metallic = value })) _metallic = value;
        }
    }

    public float roughness
    {
        get => _roughness;
        set
        {
            if (!PuedeEscribir("roughness")) return;
            if (value == _roughness) return;
            if (Enviar("roughness", new MaterialJson { roughness = value })) _roughness = value;
        }
    }

    /// <summary>Color emisivo lineal; la alfa se ignora (el campo Rust es [f32;3]).</summary>
    public Color emissive
    {
        get => _emissive;
        set
        {
            if (!PuedeEscribir("emissive")) return;
            if (value.r == _emissive.r && value.g == _emissive.g && value.b == _emissive.b) return;
            if (Enviar("emissive", new MaterialJson { emissive = new[] { value.r, value.g, value.b } }))
                _emissive = new Color(value.r, value.g, value.b, 1f);
        }
    }

    public float emissiveIntensity
    {
        get => _emissiveIntensity;
        set
        {
            if (!PuedeEscribir("emissiveIntensity")) return;
            if (value == _emissiveIntensity) return;
            if (Enviar("emissiveIntensity", new MaterialJson { emissive_intensity = value })) _emissiveIntensity = value;
        }
    }

    public Vector2 tiling
    {
        get => _tiling;
        set
        {
            if (!PuedeEscribir("tiling")) return;
            if (value.x == _tiling.x && value.y == _tiling.y) return;
            if (Enviar("tiling", new MaterialJson { tiling = new[] { value.x, value.y } })) _tiling = value;
        }
    }

    public Vector2 offset
    {
        get => _offset;
        set
        {
            if (!PuedeEscribir("offset")) return;
            if (value.x == _offset.x && value.y == _offset.y) return;
            if (Enviar("offset", new MaterialJson { offset = new[] { value.x, value.y } })) _offset = value;
        }
    }

    public bool transparent
    {
        get => _transparent;
        set
        {
            if (!PuedeEscribir("transparent")) return;
            if (value == _transparent) return;
            if (Enviar("transparent", new MaterialJson { transparent = value })) _transparent = value;
        }
    }

    public string? normalTexture
    {
        get => _normalTexture;
        set
        {
            if (!PuedeEscribirTexto("normalTexture", value)) return;
            if (value == _normalTexture) return;
            if (Enviar("normalTexture", new MaterialJson { normal_texture = value })) _normalTexture = value;
        }
    }

    public float normalScale
    {
        get => _normalScale;
        set
        {
            if (!PuedeEscribir("normalScale")) return;
            if (value == _normalScale) return;
            if (Enviar("normalScale", new MaterialJson { normal_scale = value })) _normalScale = value;
        }
    }

    public string? metallicRoughnessTexture
    {
        get => _metallicRoughnessTexture;
        set
        {
            if (!PuedeEscribirTexto("metallicRoughnessTexture", value)) return;
            if (value == _metallicRoughnessTexture) return;
            if (Enviar("metallicRoughnessTexture", new MaterialJson { metallic_roughness_texture = value }))
                _metallicRoughnessTexture = value;
        }
    }

    public string? occlusionTexture
    {
        get => _occlusionTexture;
        set
        {
            if (!PuedeEscribirTexto("occlusionTexture", value)) return;
            if (value == _occlusionTexture) return;
            if (Enviar("occlusionTexture", new MaterialJson { occlusion_texture = value }))
                _occlusionTexture = value;
        }
    }

    public float occlusionStrength
    {
        get => _occlusionStrength;
        set
        {
            if (!PuedeEscribir("occlusionStrength")) return;
            if (value == _occlusionStrength) return;
            if (Enviar("occlusionStrength", new MaterialJson { occlusion_strength = value }))
                _occlusionStrength = value;
        }
    }

    public string? emissiveTexture
    {
        get => _emissiveTexture;
        set
        {
            if (!PuedeEscribirTexto("emissiveTexture", value)) return;
            if (value == _emissiveTexture) return;
            if (Enviar("emissiveTexture", new MaterialJson { emissive_texture = value }))
                _emissiveTexture = value;
        }
    }

    public bool alphaClip
    {
        get => _alphaClip;
        set
        {
            if (!PuedeEscribir("alphaClip")) return;
            if (value == _alphaClip) return;
            if (Enviar("alphaClip", new MaterialJson { alpha_clip = value }))
                _alphaClip = value;
        }
    }

    public float alphaCutoff
    {
        get => _alphaCutoff;
        set
        {
            if (!PuedeEscribir("alphaCutoff")) return;
            if (value == _alphaCutoff) return;
            if (Enviar("alphaCutoff", new MaterialJson { alpha_cutoff = value }))
                _alphaCutoff = value;
        }
    }

    public MaterialCull cull
    {
        get => _cull;
        set
        {
            if (!PuedeEscribir("cull")) return;
            if (value == _cull) return;
            if (Enviar("cull", new MaterialJson { cull = MaterialEnums.CullToRust(value) }))
                _cull = value;
        }
    }

    public MaterialBlendMode blendMode
    {
        get => _blendMode;
        set
        {
            if (!PuedeEscribir("blendMode")) return;
            if (value == _blendMode) return;
            if (Enviar("blendMode", new MaterialJson { blend_mode = MaterialEnums.BlendToRust(value) }))
                _blendMode = value;
        }
    }

    public bool preserveSpecular
    {
        get => _preserveSpecular;
        set
        {
            if (!PuedeEscribir("preserveSpecular")) return;
            if (value == _preserveSpecular) return;
            if (Enviar("preserveSpecular", new MaterialJson { preserve_specular = value }))
                _preserveSpecular = value;
        }
    }

    public bool receiveShadows
    {
        get => _receiveShadows;
        set
        {
            if (!PuedeEscribir("receiveShadows")) return;
            if (value == _receiveShadows) return;
            if (Enviar("receiveShadows", new MaterialJson { receive_shadows = value }))
                _receiveShadows = value;
        }
    }

    public int renderQueue
    {
        get => _renderQueue;
        set
        {
            if (!PuedeEscribir("renderQueue")) return;
            if (value == _renderQueue) return;
            if (Enviar("renderQueue", new MaterialJson { render_queue = value }))
                _renderQueue = value;
        }
    }

    public bool specularHighlights
    {
        get => _specularHighlights;
        set
        {
            if (!PuedeEscribir("specularHighlights")) return;
            if (value == _specularHighlights) return;
            if (Enviar("specularHighlights", new MaterialJson { specular_highlights = value }))
                _specularHighlights = value;
        }
    }

    public bool envReflections
    {
        get => _envReflections;
        set
        {
            if (!PuedeEscribir("envReflections")) return;
            if (value == _envReflections) return;
            if (Enviar("envReflections", new MaterialJson { env_reflections = value }))
                _envReflections = value;
        }
    }

    // ---------------------------------------------------------------
    // Helpers de escritura
    // ---------------------------------------------------------------

    // Comprueba que el handle sigue vivo antes de escribir un campo.
    private bool PuedeEscribir(string campo)
    {
        if (!IsValid)
        {
            RuntimeBridge.Log(3, "Material." + campo + ": el material no es valido (handle obsoleto o destruido); escritura ignorada.");
            return false;
        }
        return true;
    }

    // Igual que PuedeEscribir; un valor null es valido y vacia la textura.
    private bool PuedeEscribirTexto(string campo, string? valor)
    {
        _ = valor; // null permitido: significa "sin textura"
        return PuedeEscribir(campo);
    }

    // Serializa el DTO parcial y lo envia al runtime. Devuelve true solo si el runtime lo acepto.
    private bool Enviar(string campo, MaterialJson dto)
    {
        string json = JsonSerializer.Serialize(dto);
        int rc = RuntimeBridge.MaterialSetJson(Handle, json);
        if (rc == 0) return true;

        RuntimeBridge.Log(3, "Material." + campo + ": " + RuntimeBridge.MaterialLastError());

        // Si el handle ha quedado obsoleto, Refresh() falla: marcamos el material como invalido.
        if (!Refresh())
            IsValid = false;

        return false;
    }

    // Serializa el estado completo del espejo (todos los campos) para enviarlo de una vez.
    internal string JsonCompleto()
    {
        var dto = new MaterialJson
        {
            shader = this.shader,
            albedo = new[] { _albedo.r, _albedo.g, _albedo.b, _albedo.a },
            texture = _texture,
            metallic = _metallic,
            roughness = _roughness,
            emissive = new[] { _emissive.r, _emissive.g, _emissive.b }, // sin alfa
            emissive_intensity = _emissiveIntensity,
            tiling = new[] { _tiling.x, _tiling.y },
            offset = new[] { _offset.x, _offset.y },
            transparent = _transparent,
            normal_texture = _normalTexture,
            normal_scale = _normalScale,
            metallic_roughness_texture = _metallicRoughnessTexture,
            occlusion_texture = _occlusionTexture,
            occlusion_strength = _occlusionStrength,
            emissive_texture = _emissiveTexture,
            alpha_clip = _alphaClip,
            alpha_cutoff = _alphaCutoff,
            cull = MaterialEnums.CullToRust(_cull),
            blend_mode = MaterialEnums.BlendToRust(_blendMode),
            preserve_specular = _preserveSpecular,
            receive_shadows = _receiveShadows,
            render_queue = _renderQueue,
            specular_highlights = _specularHighlights,
            env_reflections = _envReflections,
        };
        return JsonSerializer.Serialize(dto);
    }
}
