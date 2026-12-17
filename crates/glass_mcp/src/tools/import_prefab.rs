//! Familia import_prefab del registro estático de tools MCP.

use crate::protocol::McpResponse;
use super::{ToolCtx, ToolDef};
use serde_json::{json, Value};

fn schema_glass_asset_validate() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" }
        },
        "required": ["path"]
    })
}

fn schema_glass_asset_reload() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" }
        },
        "required": ["path"]
    })
}

fn schema_glass_import_unitypackage() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" },
            "overwrite": { "type": "boolean" }
        },
        "required": ["path"]
    })
}

fn schema_glass_replace_script_class() -> Value {
    json!({
        "type": "object",
        "properties": {
            "mapping": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Mapa clase origen -> clase destino"
            }
        },
        "required": ["mapping"]
    })
}

fn schema_glass_prefab_list() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_prefab_create() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" },
            "path": { "type": "string" },
            "overwrite": { "type": "boolean" }
        },
        "required": ["entity_id", "path"]
    })
}

fn schema_glass_prefab_create_variant() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" },
            "variant_path": { "type": "string" },
            "name": { "type": "string" },
            "overwrite": { "type": "boolean" }
        },
        "required": ["path", "variant_path"]
    })
}

fn schema_glass_import_inspect() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Ruta al .unitypackage (absoluta o relativa a la raíz del proyecto)" }
        },
        "required": ["path"]
    })
}

fn schema_glass_import_model() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Ruta al modelo .glb o .fbx (absoluta o relativa a la raíz del proyecto)" },
            "folder": { "type": "string", "description": "Subcarpeta dentro de Assets (opcional)" },
            "instantiate": { "type": "boolean", "description": "Crea una entidad con MeshRenderer apuntando al modelo (opcional)" },
            "overwrite": { "type": "boolean", "description": "Sustituye el archivo si ya existe en el destino (opcional)" }
        },
        "required": ["path"]
    })
}

fn schema_glass_list_assets() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Subcarpeta relativa a la raíz de assets (por defecto la raíz)" },
            "type": { "type": "string", "description": "Filtro por tipo de asset" }
        },
        "required": []
    })
}

fn schema_glass_prefab_instantiate() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string" },
            "position": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3
            },
            "parent_id": { "type": "number" }
        },
        "required": ["path"]
    })
}

fn schema_glass_prefab_revert() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" }
        },
        "required": ["entity_id"]
    })
}

fn schema_glass_prefab_overrides() -> Value {
    json!({
        "type": "object",
        "properties": {
            "entity_id": { "type": "number" }
        },
        "required": ["entity_id"]
    })
}

fn handler_glass_asset_validate(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    match crate::server::validar_asset(path) {
        Ok(datos) => McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&datos).unwrap()
                }]
            }),
        ),
        Err(e) => McpResponse::error(None, -32005, e),
    }
}

fn handler_glass_asset_reload(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    let ruta = std::path::Path::new(path);
    let ext = ruta
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !path.starts_with("assets/") || path.contains("..") {
        return McpResponse::error(
            None,
            -32005,
            "La ruta debe estar bajo assets/ y sin '..'",
        );
    }
    if ext == "glb" {
        return match crate::server::validar_asset(path) {
            Ok(datos) => McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&datos).unwrap()
                    }]
                }),
            ),
            Err(e) => McpResponse::error(None, -32005, e),
        };
    }
    if ext != "blend" && ext != "fbx" {
        return McpResponse::error(
            None,
            -32005,
            "Solo se re-exportan .blend/.fbx (o se valida un .glb)",
        );
    }
    let glb = ruta.with_extension("glb");
    // Rutas ABSOLUTAS contra la raíz del proyecto: algún
    // eslabón de la cadena (app → la cadena de conversión)
    // resolvía las relativas contra el $PWD del lanzador
    // y la recarga fallaba al abrir la app desde un
    // acceso directo o un IDE (defecto de la Fase 10).
    let raiz = crate::server::raiz_proyecto();
    let salida = glass_renderer::watcher::convertir_fuente(
        &raiz.join(path),
        &raiz.join(&glb),
    );
    match salida {
        Ok(informe) => {
            let via = match informe.via {
                glass_renderer::watcher::ViaConversion::Nativa => "nativa",
                glass_renderer::watcher::ViaConversion::Blender => "blender",
            };
            let resultado = json!({
                "ok": true,
                "via": via,
                "counts": informe.conteos,
                "avisos": informe.avisos,
                "note": "La escritura del .glb dispara la recarga en caliente por el vigía.",
            });
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&resultado).unwrap()
                    }]
                }),
            )
        }
        Err(e) => McpResponse::error(None, -32005, e),
    }
}

fn handler_glass_import_unitypackage(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    let sobrescribir = ctx
        .args
        .get("overwrite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let paquete = {
        let p = std::path::PathBuf::from(path);
        if p.is_absolute() {
            p
        } else {
            crate::server::raiz_proyecto().join(p)
        }
    };
    if !paquete.is_file() {
        return McpResponse::error(
            None,
            -32005,
            format!("No existe el paquete: {}", paquete.display()),
        );
    }
    let raiz = crate::server::raiz_proyecto();
    let assets = ["assets", "Assets"]
        .iter()
        .map(|n| raiz.join(n))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| raiz.join("assets"));
    let verificador = glass_ripper::entorno::crear_verificador_lote();
    match glass_ripper::importador::importar_paquete(
        &paquete,
        &assets,
        sobrescribir,
        verificador.as_deref(),
    ) {
        Ok(informe) => {
            let resumen = glass_ripper::entorno::resumen_importacion(&informe);
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": format!(
                            "Importación de {}: {}\n\n{}",
                            paquete.display(),
                            resumen,
                            informe.a_texto()
                        )
                    }]
                }),
            )
        }
        Err(e) => McpResponse::error(None, -32005, e.to_string()),
    }
}

fn handler_glass_replace_script_class(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(mapping) = ctx.args.get("mapping").and_then(|v| v.as_object()) else {
        return McpResponse::invalid_params(None, "Field 'mapping' is required");
    };
    let mapeo: std::collections::HashMap<String, String> = mapping
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
        .collect();
    if mapeo.is_empty() {
        return McpResponse::invalid_params(None, "mapping vacío");
    }
    let raiz = crate::server::raiz_proyecto();
    let assets = ["assets", "Assets"]
        .iter()
        .map(|n| raiz.join(n))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| raiz.join("assets"));
    match glass_ripper::importador::reemplazar_clases_script(&assets, &mapeo) {
        Ok(totales) => {
            let mut lineas: Vec<String> = totales
                .iter()
                .map(|(clase, (archivos, n))| {
                    format!("{clase} -> {}: {n} en {archivos} archivos", mapeo[clase])
                })
                .collect();
            lineas.sort();
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": if lineas.is_empty() {
                            "Sin reemplazos".to_string()
                        } else {
                            lineas.join("\n")
                        }
                    }]
                }),
            )
        }
        Err(e) => McpResponse::error(None, -32005, e),
    }
}

fn handler_glass_prefab_list(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    let raiz = crate::server::raiz_proyecto();
    let mut pila: Vec<std::path::PathBuf> = Vec::new();
    // Se usa read_dir sobre la raíz para que, en sistemas de archivos
    // insensibles a mayúsculas, Assets/ y assets/ no se recorran dos veces.
    if let Ok(entradas) = std::fs::read_dir(&raiz) {
        for entrada in entradas.flatten() {
            let nombre = entrada.file_name();
            let es_assets = nombre == "Assets" || nombre == "assets";
            let es_dir = entrada.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if es_assets && es_dir {
                pila.push(entrada.path());
            }
        }
    }

    let mut encontrados: Vec<(String, String, usize, Option<String>)> = Vec::new();
    let mut ilegibles = 0usize;
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let Ok(tipo) = entrada.file_type() else {
                continue;
            };
            let ruta = entrada.path();
            // file_type() no sigue symlinks: así no hay bucles en el recorrido.
            if tipo.is_dir() {
                pila.push(ruta);
                continue;
            }
            if !entrada.file_name().to_string_lossy().ends_with(".prefab.json") {
                continue;
            }
            match glass_core::prefab::Prefab::load_from_file(&ruta) {
                Ok(prefab) => {
                    let relativa = ruta
                        .strip_prefix(&raiz)
                        .unwrap_or(&ruta)
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    let k = 1 + prefab.descendant_entities.len();
                    let variante_de = prefab.variant_of.clone();
                    encontrados.push((relativa, prefab.name, k, variante_de));
                }
                Err(_) => ilegibles += 1,
            }
        }
    }
    encontrados.sort_by(|a, b| a.0.cmp(&b.0));

    let mut texto = format!("Prefabs en el proyecto ({}):", encontrados.len());
    for (ruta, nombre, k, variante_de) in &encontrados {
        texto.push_str(&format!("\n- {ruta} · {nombre} · {k} entidades"));
        if let Some(base) = variante_de {
            texto.push_str(&format!(" · variante de {base}"));
        }
    }
    if ilegibles > 0 {
        texto.push_str(&format!(
            "\n({ilegibles} archivos .prefab.json ilegibles omitidos)"
        ));
    }
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": texto
            }]
        }),
    )
}

fn handler_glass_prefab_create(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(entity_id) = ctx.args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };
    let Some(path) = ctx.args.get("path").and_then(|p| p.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    let ruta_valida = (path.starts_with("Assets/") || path.starts_with("assets/"))
        && path.ends_with(".prefab.json")
        && !path.contains("..");
    if !ruta_valida {
        return McpResponse::invalid_params(
            None,
            "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
        );
    }
    let overwrite = ctx
        .args
        .get("overwrite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let destino = crate::server::raiz_proyecto().join(path);
    if destino.exists() && !overwrite {
        return McpResponse::error(
            None,
            -32009,
            format!("Ya existe un prefab en '{path}' (usa overwrite para reemplazarlo)"),
        );
    }

    let prefab = match glass_core::prefab::Prefab::from_entity(&*ctx.scene, entity_id) {
        Ok(p) => p,
        Err(msg) => return McpResponse::error(None, -32004, msg),
    };

    if let Err(e) = prefab.save_to_file(&destino) {
        return McpResponse::error(None, -32002, e.to_string());
    }

    let k = 1 + prefab.descendant_entities.len();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Prefab '{}' creado en {path} ({k} entidades) desde la entidad #{entity_id}",
                    prefab.name
                )
            }]
        }),
    )
}

fn handler_glass_prefab_create_variant(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|p| p.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    let Some(variant_path) = ctx.args.get("variant_path").and_then(|p| p.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'variant_path' is required");
    };
    let ruta_valida = |p: &str| {
        (p.starts_with("Assets/") || p.starts_with("assets/"))
            && p.ends_with(".prefab.json")
            && !p.contains("..")
    };
    if !ruta_valida(path) {
        return McpResponse::invalid_params(
            None,
            "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
        );
    }
    if !ruta_valida(variant_path) {
        return McpResponse::invalid_params(
            None,
            "Field 'variant_path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
        );
    }
    let overwrite = ctx
        .args
        .get("overwrite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let destino = crate::server::raiz_proyecto().join(variant_path);
    if destino.exists() && !overwrite {
        return McpResponse::error(
            None,
            -32009,
            format!("Ya existe un prefab en '{variant_path}' (usa overwrite para reemplazarlo)"),
        );
    }
    let Some(base) =
        glass_core::prefab::Prefab::cargar_desde_proyecto(&crate::server::raiz_proyecto(), path)
    else {
        return McpResponse::error(
            None,
            -32004,
            format!("No se encontró el prefab base '{path}'"),
        );
    };
    let nombre = ctx
        .args
        .get("name")
        .and_then(|n| n.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            variant_path
                .rsplit('/')
                .next()
                .unwrap_or(variant_path)
                .trim_end_matches(".prefab.json")
                .to_string()
        });
    let variante = glass_core::prefab::Prefab::variante_vacia(&nombre, path, &base);
    if let Err(e) = variante.save_to_file(&destino) {
        return McpResponse::error(None, -32002, e.to_string());
    }
    let k = 1 + variante.descendant_entities.len();
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Variante '{nombre}' creada en {variant_path} desde {path} (diff vacío, {k} entidades)"
                )
            }]
        }),
    )
}

fn handler_glass_import_inspect(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Falta el parámetro 'path'");
    };
    let ruta = crate::server::resolver_ruta_entrada(path);
    if !ruta.is_file() {
        return McpResponse::error(
            None,
            -32005,
            format!("No existe el paquete: {}", ruta.display()),
        );
    }
    match glass_ripper::paquete::leer_paquete(&ruta) {
        Err(e) => McpResponse::error(None, -32005, format!("{e}")),
        Ok(lectura) => {
            let carpetas = lectura.entradas.iter().filter(|e| e.es_carpeta).count();
            let total = lectura.entradas.len();
            let entradas: Vec<serde_json::Value> = lectura
                .entradas
                .iter()
                .map(|e| {
                    json!({
                        "ruta": e.ruta,
                        "guid": e.guid,
                        "carpeta": e.es_carpeta,
                        "bytes": e.asset.as_ref().map_or(0, |a| a.len()),
                        "tiene_meta": e.meta_texto.is_some(),
                    })
                })
                .collect();
            let informe = json!({
                "path": ruta.display().to_string(),
                "total": total,
                "carpetas": carpetas,
                "archivos": total - carpetas,
                "entradas": entradas,
                "sueltas": lectura.sueltas,
            });
            McpResponse::success(
                None,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&informe).unwrap_or_default()
                    }]
                }),
            )
        }
    }
}

fn handler_glass_import_model(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|v| v.as_str()) else {
        return McpResponse::invalid_params(None, "Falta el parámetro 'path'");
    };
    let origen = crate::server::resolver_ruta_entrada(path);
    if !origen.is_file() {
        return McpResponse::error(
            None,
            -32005,
            format!("No existe el modelo: {}", origen.display()),
        );
    }

    let ext = origen
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "glb" | "fbx" => {}
        "blend" => {
            return McpResponse::error(
                None,
                -32005,
                "Los .blend se importan desde el editor (puente de Blender en segundo plano); convierte el modelo a .glb o .fbx, o impórtalo arrastrándolo al panel Proyecto",
            );
        }
        _ => {
            return McpResponse::error(
                None,
                -32005,
                format!("Formato no soportado para importar modelos: .{ext} (glb, fbx; blend va por el puente de Blender del editor)"),
            );
        }
    }

    // Carpeta destino: Assets + subcarpeta opcional (sin '..' ni rutas absolutas).
    let assets = crate::server::carpeta_assets();
    let mut destino_dir = assets.clone();
    if let Some(folder) = ctx.args.get("folder").and_then(|v| v.as_str()) {
        let folder = folder.trim();
        if !folder.is_empty() {
            let rel = std::path::Path::new(folder);
            let componentes_validos = rel.components().all(|c| {
                matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            });
            if folder.contains("..") || !componentes_validos {
                return McpResponse::invalid_params(
                    None,
                    "'folder' debe ser una subcarpeta relativa dentro de Assets (sin '..')",
                );
            }
            destino_dir = destino_dir.join(rel);
        }
    }
    if let Err(e) = std::fs::create_dir_all(&destino_dir) {
        return McpResponse::error(
            None,
            -32000,
            format!("No se pudo crear la carpeta destino {}: {e}", destino_dir.display()),
        );
    }

    let Some(nombre_archivo) = origen.file_name() else {
        return McpResponse::invalid_params(None, "'path' no tiene nombre de archivo");
    };
    let copia = destino_dir.join(nombre_archivo);
    let overwrite = ctx
        .args
        .get("overwrite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if copia.exists() && !overwrite {
        return McpResponse::error(
            None,
            -32005,
            format!(
                "Ya existe {} en el destino (usa overwrite=true para sustituirlo)",
                copia.display()
            ),
        );
    }
    // Para .fbx, el .glb gemelo también se escribirá: misma regla de sobrescritura.
    let glb_gemelo = (ext == "fbx").then(|| copia.with_extension("glb"));
    if let Some(glb) = &glb_gemelo {
        if glb.exists() && !overwrite {
            return McpResponse::error(
                None,
                -32005,
                format!(
                    "Ya existe {} en el destino (usa overwrite=true para sustituirlo)",
                    glb.display()
                ),
            );
        }
    }

    // Si origen y destino son el mismo archivo, no se copia (fs::copy lo truncaría).
    let mismo_archivo = match (origen.canonicalize(), copia.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !mismo_archivo {
        if let Err(e) = std::fs::copy(&origen, &copia) {
            return McpResponse::error(
                None,
                -32000,
                format!(
                    "No se pudo copiar {} a {}: {e}",
                    origen.display(),
                    copia.display()
                ),
            );
        }
    }

    let mut avisos: Vec<String> = Vec::new();
    let mut conversion = serde_json::Value::Null;
    let glb_final = match glb_gemelo {
        Some(glb) => {
            match glass_ripper::modelos::convertir_modelo(&copia, &glb, None) {
                Err(e) => {
                    return McpResponse::error(
                        None,
                        -32005,
                        format!(
                            "{}: el .fbx se copió pero la conversión falló: {e}",
                            copia.display()
                        ),
                    );
                }
                Ok((informe, extra)) => {
                    let c = &informe.conteos;
                    conversion = json!({
                        "meshes": c.meshes,
                        "nodes": c.nodes,
                        "materials": c.materials,
                        "animations": c.animations,
                        "skins": c.skins,
                        "bytes": c.bytes,
                    });
                    avisos.extend(informe.avisos);
                    avisos.extend(extra);
                }
            }
            glb
        }
        None => copia.clone(),
    };

    let imported = crate::server::referencia_assets(&assets, &copia);
    let referencia = crate::server::referencia_assets(&assets, &glb_final);

    let instantiate = ctx
        .args
        .get("instantiate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let entity_id = if instantiate {
        let nombre = origen
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Modelo".to_string());
        let new_id = ctx.scene.create_entity(
            nombre,
            vec!["Transform".into(), "MeshRenderer".into()],
        );
        if let Some(ent) = ctx.scene.entities.iter_mut().find(|e| e.id == new_id) {
            // MeshData.model es el NOMBRE del modelo en el
            // AssetCache (el nombre del .glb sin extensión).
            let modelo = std::path::Path::new(&referencia)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            ent.mesh = Some(glass_core::scene::MeshData {
                model: modelo,
                ..Default::default()
            });
        }
        Some(new_id)
    } else {
        None
    };

    let resultado = json!({
        "imported": imported,
        "glb": referencia,
        "conversion": conversion,
        "avisos": avisos,
        "entity_id": entity_id,
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&resultado).unwrap_or_default()
            }]
        }),
    )
}

fn handler_glass_list_assets(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let sub = ctx.args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    if sub.contains("..") {
        return McpResponse::invalid_params(None, "'path' no puede contener '..'");
    }
    let tipo_filtro = ctx.args.get("type").and_then(|v| v.as_str());
    let base = crate::server::carpeta_assets();
    let todos = crate::server::recolectar_assets(&base, sub);
    let filtrados: Vec<_> = todos
        .iter()
        .filter(|(_, t, _)| tipo_filtro.is_none_or(|f| t == &f))
        .collect();
    let payload = json!({
        "root": base.to_string_lossy(),
        "path": sub,
        "count": filtrados.len(),
        "assets": filtrados
            .iter()
            .map(|(rel, t, b)| json!({ "path": rel, "type": t, "size": b }))
            .collect::<Vec<_>>(),
    });
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
            }]
        }),
    )
}

fn handler_glass_prefab_instantiate(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(path) = ctx.args.get("path").and_then(|p| p.as_str()) else {
        return McpResponse::invalid_params(None, "Field 'path' is required");
    };
    let ruta_valida = (path.starts_with("Assets/") || path.starts_with("assets/"))
        && path.ends_with(".prefab.json")
        && !path.contains("..");
    if !ruta_valida {
        return McpResponse::invalid_params(
            None,
            "Field 'path' must start with 'Assets/' or 'assets/', end with '.prefab.json' and not contain '..'",
        );
    }

    let world_pos = match ctx.args.get("position") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => {
            let comps: Option<Vec<f32>> = v.as_array().and_then(|a| {
                a.iter().map(|c| c.as_f64().map(|n| n as f32)).collect()
            });
            match comps {
                Some(c) if c.len() == 3 => Some([c[0], c[1], c[2]]),
                _ => {
                    return McpResponse::invalid_params(
                        None,
                        "Field 'position' must be an array of 3 numbers",
                    )
                }
            }
        }
    };

    let parent_id = match ctx.args.get("parent_id") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(n) => Some(n),
            None => {
                return McpResponse::invalid_params(
                    None,
                    "Field 'parent_id' must be a non-negative integer",
                )
            }
        },
    };

    let Some(prefab) =
        glass_core::prefab::Prefab::cargar_desde_proyecto(&crate::server::raiz_proyecto(), path)
    else {
        return McpResponse::error(
            None,
            -32010,
            format!("Prefab no encontrado: '{path}'"),
        );
    };

    let k = 1 + prefab.descendant_entities.len();
    if ctx.scene.entities.len() + k > crate::server::MAX_ENTITIES_PER_SCENE {
        return McpResponse::error(None, -32003, "Scene capacity reached (10000 entities)");
    }

    if let Some(p) = parent_id {
        if ctx.scene.get_entity(p).is_none() {
            return McpResponse::error(None, -32004, "Entity not found");
        }
    }

    let new_id = ctx.scene.instantiate_prefab(&prefab, parent_id, world_pos, Some(path));
    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": format!(
                    "Prefab '{}' instanciado desde {path}: raíz #{new_id} ({k} entidades)",
                    prefab.name
                )
            }]
        }),
    )
}

fn handler_glass_prefab_revert(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(entity_id) = ctx.args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };

    let fuente = match ctx.scene.get_entity(entity_id) {
        None => return McpResponse::error(None, -32004, "Entity not found"),
        Some(e) => match e.prefab_source.clone() {
            Some(f) => f,
            None => {
                return McpResponse::error(
                    None,
                    -32013,
                    format!(
                        "La entidad #{entity_id} no es raíz de una instancia de prefab"
                    ),
                )
            }
        },
    };

    let Some(prefab) =
        glass_core::prefab::Prefab::cargar_desde_proyecto(&crate::server::raiz_proyecto(), &fuente)
    else {
        return McpResponse::error(
            None,
            -32010,
            format!("Vínculo roto: el asset '{fuente}' no se encuentra en el proyecto"),
        );
    };

    match ctx.scene.revertir_instancia_prefab(entity_id, &prefab) {
        Ok(()) => McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": format!(
                        "Instancia #{entity_id} revertida a su prefab '{fuente}'"
                    )
                }]
            }),
        ),
        Err(msg) => McpResponse::error(None, -32013, msg),
    }
}

fn handler_glass_prefab_overrides(ctx: &mut ToolCtx<'_>) -> McpResponse {
    let Some(entity_id) = ctx.args.get("entity_id").and_then(|n| n.as_u64()) else {
        return McpResponse::invalid_params(None, "Field 'entity_id' is required");
    };

    let (fuente, overrides) = match ctx.scene.get_entity(entity_id) {
        None => return McpResponse::error(None, -32004, "Entity not found"),
        Some(e) => match e.prefab_source.clone() {
            Some(f) => (f, e.prefab_overrides.clone()),
            None => {
                return McpResponse::error(
                    None,
                    -32013,
                    format!(
                        "La entidad #{entity_id} no es raíz de una instancia de prefab"
                    ),
                )
            }
        },
    };

    McpResponse::success(
        None,
        json!({
            "content": [{
                "type": "text",
                "text": serde_json::to_string_pretty(&json!({
                    "entity_id": entity_id,
                    "source": fuente,
                    "overrides": overrides
                })).unwrap_or_default()
            }]
        }),
    )
}

pub static DEFS_IMPORT_PREFAB: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_asset_validate",
        descripcion: "Valida un asset de modelo (Fase 6): conteos del GLB, objetos, instancias enlazadas (nodos que comparten malla), grupos LOD por sufijo _LOD<n>, colecciones/prefabs del sidecar del bridge y frescura (si la fuente .blend/.fbx cambió desde la exportación, por SHA-256). Acepta la ruta del .blend/.fbx o la del .glb bajo assets/.",
        input_schema: schema_glass_asset_validate,
        handler: handler_glass_asset_validate,
        mutante: false,
        orden: 23,
    },
    ToolDef {
        nombre: "glass_asset_reload",
        descripcion: "Re-exporta un .blend/.fbx con el bridge de Blender en el acto (Fase 6) y devuelve el resultado con el resumen del sidecar; la escritura del .glb dispara la recarga en caliente por el vigía. Para un .glb devuelve su validación. La ruta debe estar bajo assets/.",
        input_schema: schema_glass_asset_reload,
        handler: handler_glass_asset_reload,
        mutante: true,
        orden: 24,
    },
    ToolDef {
        nombre: "glass_import_unitypackage",
        descripcion: "Importa un .unitypackage de Unity al proyecto abierto (Ripper): convierte texturas a PNG, materiales a assets/materials, modelos FBX a GLB, prefabs y escenas al formato del motor y scripts C# contra la fachada, y devuelve el resumen con el informe completo. 'path' puede ser absoluto o relativo a la raíz del proyecto. No sobrescribe assets existentes salvo que 'overwrite' sea true.",
        input_schema: schema_glass_import_unitypackage,
        handler: handler_glass_import_unitypackage,
        mutante: true,
        orden: 25,
    },
    ToolDef {
        nombre: "glass_prefab_list",
        descripcion: "Lista los assets *.prefab.json del proyecto (bajo Assets/ y assets/) con su ruta relativa, su nombre y su número de entidades. Es de consulta: no modifica la escena.",
        input_schema: schema_glass_prefab_list,
        handler: handler_glass_prefab_list,
        mutante: false,
        orden: 27,
    },
    ToolDef {
        nombre: "glass_prefab_create",
        descripcion: "Crea un asset de prefab (.prefab.json) a partir de una entidad de la escena y todos sus descendientes. La ruta debe empezar por Assets/ o assets/ y terminar en .prefab.json. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_prefab_create,
        handler: handler_glass_prefab_create,
        mutante: true,
        orden: 28,
    },
    ToolDef {
        nombre: "glass_prefab_create_variant",
        descripcion: "Crea una variante de un prefab del proyecto: un nuevo .prefab.json que hereda de la base (variant_of) con el diff vacío. Las rutas deben empezar por Assets/ o assets/ y terminar en .prefab.json. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_prefab_create_variant,
        handler: handler_glass_prefab_create_variant,
        mutante: true,
        orden: 29,
    },
    ToolDef {
        nombre: "glass_import_inspect",
        descripcion: "Inspecciona un .unitypackage SIN importarlo: lista sus assets (ruta, GUID, carpeta o archivo, tamaño) y las rutas sueltas.",
        input_schema: schema_glass_import_inspect,
        handler: handler_glass_import_inspect,
        mutante: false,
        orden: 45,
    },
    ToolDef {
        nombre: "glass_import_model",
        descripcion: "Importa un modelo al proyecto: lo copia a Assets (o a la subcarpeta dada); si es .fbx lo convierte además a .glb con el conversor del motor. Con instantiate=true crea una entidad con MeshRenderer al modelo en la escena.",
        input_schema: schema_glass_import_model,
        handler: handler_glass_import_model,
        mutante: true,
        orden: 46,
    },
    ToolDef {
        nombre: "glass_list_assets",
        descripcion: "Lista recursivamente los assets del proyecto con su tipo (scene, prefab, model, texture, material, physmat, animator, audio, script, shader, meta, other) y tamaño. 'path' limita a una subcarpeta y 'type' filtra por tipo.",
        input_schema: schema_glass_list_assets,
        handler: handler_glass_list_assets,
        mutante: false,
        orden: 58,
    },
    ToolDef {
        nombre: "glass_prefab_instantiate",
        descripcion: "Instancia un prefab del proyecto en la escena, con posición y padre opcionales, y deja escrito el vínculo vivo con su asset. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_prefab_instantiate,
        handler: handler_glass_prefab_instantiate,
        mutante: true,
        orden: 61,
    },
    ToolDef {
        nombre: "glass_prefab_revert",
        descripcion: "Revierte una instancia de prefab a su asset y descarta los cambios locales. Recibe el id de la raíz de la instancia. Es mutante: pasa por la Command Queue como las demás tools de escritura.",
        input_schema: schema_glass_prefab_revert,
        handler: handler_glass_prefab_revert,
        mutante: true,
        orden: 62,
    },
    ToolDef {
        nombre: "glass_prefab_overrides",
        descripcion: "Devuelve el diff de overrides de una instancia de prefab (Fase D): propiedades modificadas con su valor, entidades añadidas y entidades quitadas frente a su asset. Recibe el id de la raíz de la instancia. Es de solo lectura.",
        input_schema: schema_glass_prefab_overrides,
        handler: handler_glass_prefab_overrides,
        mutante: false,
        orden: 63,
    },
    ToolDef {
        nombre: "glass_replace_script_class",
        descripcion: "Reemplaza clases de script en los JSON convertidos del proyecto (escenas, prefabs y ScriptableObjects) según el mapa origen->destino, preservando los campos serializados. Equivalente nativo del conversor de componentes de las extensiones Unity (p. ej. handlers legacy a Input System).",
        input_schema: schema_glass_replace_script_class,
        handler: handler_glass_replace_script_class,
        mutante: true,
        orden: 111,
    },
];
