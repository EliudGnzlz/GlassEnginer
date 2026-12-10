//! Importación de un paquete mínimo con un ScriptableObject (paquete 2;
//! convergencia: formato único): el `.asset` convierte a `.so.json` (y
//! solo a `.so.json`: nada de `.asset.json`), el campo que lo referencia
//! viaja en `script_data.campos` como etiqueta `$ref` y el guid queda en
//! `.glass/guids.json`. El asset vive bajo una carpeta `Resources` para
//! que el físico pueda cargarlo también con `Resources.Load`. El paquete
//! se construye en memoria (tar.gz con `pathname`/`asset`/`asset.meta`
//! por guid), como el test de ida y vuelta de `paquete.rs`.

use std::fs::File;
use std::io;
use std::path::PathBuf;

use flate2::write::GzEncoder;
use flate2::Compression;
use glass_ripper::importador::importar_paquete;
use glass_ripper::paquete::leer_paquete;

const GUID_DATOS_CS: &str = "aaaabbbbccccddddeeeeffff00001111";
const GUID_USA_CS: &str = "aaaabbbbccccddddeeeeffff00002222";
const GUID_ASSET: &str = "11112222333344445555666677778888";
const GUID_ESCENA: &str = "22223333444455556666777788889999";

const DATOS_CS: &str = "using UnityEngine;\n\npublic class DatosPrueba : ScriptableObject\n{\n    public int puntos = 0;\n    public string etiqueta = \"\";\n    public static int VecesOnEnable = 0;\n\n    public override void OnEnable()\n    {\n        VecesOnEnable++;\n        Debug.Log($\"[SO-FISICO] DatosPrueba OnEnable puntos={puntos} etiqueta={etiqueta} veces={VecesOnEnable}\");\n    }\n}\n";

const USA_CS: &str = "using UnityEngine;\n\npublic class UsaDatos : MonoBehaviour\n{\n    public DatosPrueba datos;\n    public int puntos = 0;\n\n    private void Start()\n    {\n        if (datos == null)\n            Debug.Log(\"[SO-FISICO] UsaDatos Start datos=null\");\n        else\n            Debug.Log($\"[SO-FISICO] UsaDatos Start datos puntos={datos.puntos} etiqueta={datos.etiqueta} hash={datos.GetHashCode()}\");\n        // Convergencia: el mismo asset por Resources.Load debe ser LA\n        // MISMA instancia que el campo, con OnEnable una sola vez.\n        var porLoad = Resources.Load<DatosPrueba>(\"Datos\");\n        bool misma = porLoad != null && object.ReferenceEquals(datos, porLoad);\n        Debug.Log($\"[SONDA-CV] load_igual_campo={misma} onenable={DatosPrueba.VecesOnEnable} hash_campo={datos?.GetHashCode()} hash_load={porLoad?.GetHashCode()}\");\n    }\n}\n";

const DATOS_ASSET: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!114 &123
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00001111, type: 3}
  m_Name: Datos
  m_EditorClassIdentifier:
  puntos: 42
  etiqueta: compartido
"#;

const ESCENA_UNITY: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &1
GameObject:
  m_ObjectHideFlags: 0
  m_Component:
  - component: {fileID: 4}
  - component: {fileID: 2}
  m_Layer: 0
  m_Name: UsaDatos
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &4
Transform:
  m_ObjectHideFlags: 0
  m_GameObject: {fileID: 1}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!114 &2
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_GameObject: {fileID: 1}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00002222, type: 3}
  m_Name: UsaDatos
  m_EditorClassIdentifier:
  datos: {fileID: 123, guid: 11112222333344445555666677778888, type: 2}
  puntos: 5
--- !u!1 &5
GameObject:
  m_ObjectHideFlags: 0
  m_Component:
  - component: {fileID: 8}
  - component: {fileID: 6}
  m_Layer: 0
  m_Name: UsaDatosB
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &8
Transform:
  m_ObjectHideFlags: 0
  m_GameObject: {fileID: 5}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 3, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Children: []
  m_Father: {fileID: 0}
--- !u!114 &6
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_GameObject: {fileID: 5}
  m_Enabled: 1
  m_Script: {fileID: 11500000, guid: aaaabbbbccccddddeeeeffff00002222, type: 3}
  m_Name: UsaDatosB
  m_EditorClassIdentifier:
  datos: {fileID: 123, guid: 11112222333344445555666677778888, type: 2}
  puntos: 6
"#;

fn meta(guid: &str) -> String {
    format!("fileFormatVersion: 2\nguid: {guid}\n")
}

fn agregar_archivo(
    constructor: &mut tar::Builder<GzEncoder<File>>,
    ruta: &str,
    contenido: &[u8],
) -> io::Result<()> {
    let mut cabecera = tar::Header::new_gnu();
    cabecera.set_size(contenido.len() as u64);
    cabecera.set_mode(0o644);
    cabecera.set_cksum();
    constructor.append_data(&mut cabecera, ruta, contenido)
}

fn agregar_entrada(
    constructor: &mut tar::Builder<GzEncoder<File>>,
    guid: &str,
    ruta_unity: &str,
    asset: &[u8],
) -> io::Result<()> {
    agregar_archivo(
        constructor,
        &format!("{guid}/pathname"),
        format!("{ruta_unity}\n").as_bytes(),
    )?;
    agregar_archivo(constructor, &format!("{guid}/asset"), asset)?;
    agregar_archivo(
        constructor,
        &format!("{guid}/asset.meta"),
        meta(guid).as_bytes(),
    )
}

fn entidades_de(escena: &serde_json::Value) -> &[serde_json::Value] {
    match escena {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(m) => m
            .get("entities")
            .and_then(|e| e.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]),
        _ => &[],
    }
}

#[test]
fn importar_paquete_con_scriptableobject() {
    let raiz_tmp = std::env::temp_dir().join("glass_ripper_so_test");
    let _ = std::fs::remove_dir_all(&raiz_tmp);
    std::fs::create_dir_all(&raiz_tmp).unwrap();
    let ruta_paquete = raiz_tmp.join("prueba.unitypackage");
    {
        let archivo = File::create(&ruta_paquete).unwrap();
        let codificador = GzEncoder::new(archivo, Compression::default());
        let mut constructor = tar::Builder::new(codificador);
        agregar_entrada(
            &mut constructor,
            GUID_DATOS_CS,
            "Assets/Datos/DatosPrueba.cs",
            DATOS_CS.as_bytes(),
        )
        .unwrap();
        agregar_entrada(
            &mut constructor,
            GUID_USA_CS,
            "Assets/Datos/UsaDatos.cs",
            USA_CS.as_bytes(),
        )
        .unwrap();
        agregar_entrada(
            &mut constructor,
            GUID_ASSET,
            "Assets/Datos/Resources/Datos.asset",
            DATOS_ASSET.as_bytes(),
        )
        .unwrap();
        agregar_entrada(
            &mut constructor,
            GUID_ESCENA,
            "Assets/Escenas/Prueba.unity",
            ESCENA_UNITY.as_bytes(),
        )
        .unwrap();
        let codificador = constructor.into_inner().unwrap();
        codificador.finish().unwrap();
    }

    let raiz = match std::env::var_os("GLASS_SO_FISICO_RAIZ") {
        // Físico: importa en la raíz de assets indicada (p. ej. el
        // `assets/` del repo) y no borra la salida al final.
        Some(r) => PathBuf::from(r),
        None => raiz_tmp.join("salida"),
    };
    let informe = importar_paquete(&ruta_paquete, &raiz, false, None)
        .expect("la importación del paquete mínimo debe completar");
    let lectura = leer_paquete(&ruta_paquete).unwrap();
    assert!(
        informe.faltantes(&lectura).is_empty(),
        "sin entradas faltantes: {}",
        informe.a_texto()
    );

    // El `.asset` convirtió a `.so.json` con su clase, su nombre y sus campos.
    let so_ruta = raiz
        .join("Datos")
        .join("Resources")
        .join("Datos.so.json");
    let so: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&so_ruta).expect("falta Datos.so.json"))
            .unwrap();
    assert_eq!(so["guid"], GUID_ASSET);
    let objetos = so["objects"].as_array().expect("objects es un array");
    assert_eq!(objetos.len(), 1);
    assert_eq!(objetos[0]["fileID"], 123);
    assert_eq!(objetos[0]["name"], "Datos");
    assert_eq!(objetos[0]["class"], "DatosPrueba");
    assert_eq!(objetos[0]["fields"]["puntos"], 42);
    assert_eq!(objetos[0]["fields"]["etiqueta"], "compartido");

    // Convergencia: el mismo `.asset` ya NO convierte a `.asset.json`:
    // una sola conversión, un solo formato. `Resources.Load` lee el
    // `.so.json`.
    let activo_ruta = raiz
        .join("Datos")
        .join("Resources")
        .join("Datos.asset.json");
    assert!(
        !activo_ruta.exists(),
        "no debe escribirse Datos.asset.json tras la convergencia"
    );

    // La escena convertida lleva el campo como etiqueta `$ref`.
    let escena_ruta = raiz.join("Escenas").join("Prueba.scene.json");
    let escena: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&escena_ruta).expect("falta Prueba.scene.json"))
            .unwrap();
    let entidades = entidades_de(&escena);
    let usa = entidades
        .iter()
        .find(|e| e["name"] == "UsaDatos")
        .expect("la escena trae la entidad UsaDatos");
    assert_eq!(usa["script_data"]["class_name"], "UsaDatos");
    assert_eq!(
        usa["script_data"]["campos"]["datos"],
        serde_json::json!({"$ref": {"guid": GUID_ASSET, "fileID": 123, "type": 2}})
    );
    assert_eq!(usa["script_data"]["campos"]["puntos"], 5);
    // La segunda entidad apunta al mismo asset (misma etiqueta).
    let usa_b = entidades
        .iter()
        .find(|e| e["name"] == "UsaDatosB")
        .expect("la escena trae la entidad UsaDatosB");
    assert_eq!(
        usa_b["script_data"]["campos"]["datos"],
        serde_json::json!({"$ref": {"guid": GUID_ASSET, "fileID": 123, "type": 2}})
    );

    // El guid del asset quedó en el índice.
    let registro: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(raiz.join(".glass").join("guids.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        registro["entradas"][GUID_ASSET]["ruta"],
        "Assets/Datos/Resources/Datos.asset"
    );

    if std::env::var_os("GLASS_SO_FISICO_RAIZ").is_none() {
        let _ = std::fs::remove_dir_all(&raiz_tmp);
    }
}