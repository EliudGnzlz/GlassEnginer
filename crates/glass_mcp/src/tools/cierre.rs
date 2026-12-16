//! Cierre del refactor MCP (P9): tools mesh, stubs de app y profiler.
//!
//! `glass_profiler_snapshot` sigue despachándose antes del candado de
//! escena en `execute_tool` (no debe bloquear nunca); su handler aquí
//! solo existe para que la definición viva en el registro único.

use super::{ToolCtx, ToolDef};
use crate::protocol::McpResponse;
use crate::server::{mesh_tool, MeshToolError};
use serde_json::{json, Value};

fn schema_glass_play_control() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "play",
                    "pause",
                    "stop",
                    "step"
                ]
            }
        },
        "required": [
            "action"
        ]
    })
}

fn schema_glass_undo() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_redo() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_editor_selection() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "get",
                    "set",
                    "set_collider_edit"
                ]
            },
            "collider_kind": {
                "type": ["string", "null"],
                "enum": ["spec", "mesh", "character", null],
                "description": "Collider a editar con set_collider_edit; null apaga la edición"
            },
            "collider_index": {
                "type": "integer",
                "description": "Índice del spec cuando collider_kind=spec"
            },
            "entity_id": {
                "type": [
                    "integer",
                    "null"
                ],
                "description": "Entidad a seleccionar con set; null limpia la selección"
            }
        },
        "required": []
    })
}

fn schema_glass_editor_camera() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "get",
                    "set",
                    "frame"
                ]
            },
            "yaw": {
                "type": "number"
            },
            "pitch": {
                "type": "number",
                "description": "Se limita a ±89°"
            },
            "distance": {
                "type": "number",
                "description": "Distancia al centro (> 0)"
            },
            "center": {
                "type": "array",
                "items": {
                    "type": "number"
                },
                "minItems": 3,
                "maxItems": 3
            },
            "entity_id": {
                "type": "integer",
                "description": "Entidad a centrar con frame"
            }
        },
        "required": []
    })
}

fn schema_glass_profiler_snapshot() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_mesh_enter_edit() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Ruta bajo assets/, p. ej. assets/models/cubo.glb"
            }
        },
        "required": [
            "path"
        ]
    })
}

fn schema_glass_mesh_apply_op() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {
                "type": "object",
                "description": "MeshCommand serializado en JSON."
            }
        },
        "required": [
            "command"
        ]
    })
}

fn schema_glass_mesh_undo() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_mesh_redo() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_mesh_set_dimension() -> Value {
    json!({
        "type": "object",
        "properties": {
            "size": {
                "type": "array",
                "items": {
                    "type": "number"
                },
                "minItems": 3,
                "maxItems": 3,
                "description": "Tamaño final [x, y, z] en metros."
            }
        },
        "required": [
            "size"
        ]
    })
}

fn schema_glass_mesh_get_stats() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

fn schema_glass_mesh_bake() -> Value {
    json!({
        "type": "object",
        "properties": {
            "glb_path": {
                "type": "string",
                "description": "Ruta del .glb de salida bajo assets/."
            },
            "recipe_path": {
                "type": "string",
                "description": "Ruta del sidecar .mesh.json bajo assets/."
            }
        },
        "required": [
            "glb_path",
            "recipe_path"
        ]
    })
}


fn stub_editor(nombre: &str) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        format!("{nombre} requiere el editor en marcha (modo --mcp-live)"),
    )
}

fn handler_glass_play_control(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    stub_editor("glass_play_control")
}
fn handler_glass_undo(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    stub_editor("glass_undo")
}
fn handler_glass_redo(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    stub_editor("glass_redo")
}

fn stub_layout(nombre: &str) -> McpResponse {
    McpResponse::error(
        None,
        -32008,
        format!("{nombre} necesita el editor en vivo (selección/cámara son del layout de la app)"),
    )
}

fn handler_glass_editor_selection(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    stub_layout("glass_editor_selection")
}
fn handler_glass_editor_camera(_ctx: &mut ToolCtx<'_>) -> McpResponse {
    stub_layout("glass_editor_camera")
}

fn handler_glass_profiler_snapshot(ctx: &mut ToolCtx<'_>) -> McpResponse {
    ctx.server.profiler_snapshot(None)
}

fn handler_mesh(ctx: &mut ToolCtx<'_>, tool: &str) -> McpResponse {
    // Puerta del complemento: sin él, las tools de malla no se ejecutan.
    if !ctx.server.mesh_tools_enabled() {
        return McpResponse::error(
            None,
            -32005,
            "MeshForge está desactivada: instala o activa el complemento «MeshForge» en el Launcher.",
        );
    }
    match mesh_tool(ctx.server.mesh_session(), tool, &|k: &str| {
        ctx.args.get(k).cloned()
    }) {
        Ok(out) => McpResponse::success(
            None,
            json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&out).unwrap_or_default()
                }]
            }),
        ),
        Err(MeshToolError::InvalidParams(m)) => McpResponse::invalid_params(None, &m),
        Err(MeshToolError::Domain(m)) => McpResponse::error(None, -32005, &m),
        Err(MeshToolError::Internal(m)) => McpResponse::error(None, -32000, &m),
    }
}

fn handler_glass_mesh_enter_edit(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_enter_edit")
}

fn handler_glass_mesh_apply_op(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_apply_op")
}

fn handler_glass_mesh_undo(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_undo")
}

fn handler_glass_mesh_redo(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_redo")
}

fn handler_glass_mesh_set_dimension(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_set_dimension")
}

fn handler_glass_mesh_get_stats(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_get_stats")
}

fn handler_glass_mesh_bake(ctx: &mut ToolCtx<'_>) -> McpResponse {
    handler_mesh(ctx, "glass_mesh_bake")
}

pub static DEFS_CIERRE: &[ToolDef] = &[
    ToolDef {
        nombre: "glass_play_control",
        descripcion: "Controla la reproducción del editor: play, pause, stop o step (un frame de simulación estando en pausa). La ejecuta la app; requiere el editor en marcha.",
        input_schema: schema_glass_play_control,
        handler: handler_glass_play_control,
        mutante: true,
        orden: 233,
    },
    ToolDef {
        nombre: "glass_undo",
        descripcion: "Deshace el último paso del historial del editor (el mismo Ctrl+Z: instantáneas del estado autoral).",
        input_schema: schema_glass_undo,
        handler: handler_glass_undo,
        mutante: true,
        orden: 240,
    },
    ToolDef {
        nombre: "glass_redo",
        descripcion: "Rehace el último paso deshecho del historial del editor (el mismo Ctrl+Y).",
        input_schema: schema_glass_redo,
        handler: handler_glass_redo,
        mutante: true,
        orden: 241,
    },
    ToolDef {
        nombre: "glass_editor_selection",
        descripcion: "Lee o fija la selección del editor y el collider en edición: get devuelve selección y collider_edit; set selecciona; set_collider_edit activa solo ese collider (spec/mesh/character) o lo apaga con collider_kind null. La sirve la app en vivo.",
        input_schema: schema_glass_editor_selection,
        handler: handler_glass_editor_selection,
        mutante: true,
        orden: 255,
    },
    ToolDef {
        nombre: "glass_editor_camera",
        descripcion: "Cámara orbital de la vista de escena: get la lee, set ajusta yaw/pitch/distance/center y frame centra la vista en una entidad. La sirve la app en vivo.",
        input_schema: schema_glass_editor_camera,
        handler: handler_glass_editor_camera,
        mutante: true,
        orden: 256,
    },
    ToolDef {
        nombre: "glass_profiler_snapshot",
        descripcion: "Devuelve una foto de los contadores medibles en este servidor (entidades, componentes de datos presentes, siguiente id, flag de shaders y tamaño de los sets físicos). Los tiempos de frame y la memoria viven en glass_frame_timing y glass_memory_stats.",
        input_schema: schema_glass_profiler_snapshot,
        handler: handler_glass_profiler_snapshot,
        mutante: false,
        orden: 279,
    },
    ToolDef {
        nombre: "glass_mesh_enter_edit",
        descripcion: "Entra en edición de malla (MeshForge): carga un .glb bajo assets/ en una sesión en proceso y la deja lista para aplicar operadores.",
        input_schema: schema_glass_mesh_enter_edit,
        handler: handler_glass_mesh_enter_edit,
        mutante: true,
        orden: 286,
    },
    ToolDef {
        nombre: "glass_mesh_apply_op",
        descripcion: "Aplica un operador a la sesión de malla activa: el comando va como JSON de MeshCommand (move_verts, set_vert, scale_selection, mirror, subdivide, array, weld, delete_verts, boolean).",
        input_schema: schema_glass_mesh_apply_op,
        handler: handler_glass_mesh_apply_op,
        mutante: true,
        orden: 287,
    },
    ToolDef {
        nombre: "glass_mesh_undo",
        descripcion: "Deshace el último operador de la sesión de malla activa.",
        input_schema: schema_glass_mesh_undo,
        handler: handler_glass_mesh_undo,
        mutante: true,
        orden: 288,
    },
    ToolDef {
        nombre: "glass_mesh_redo",
        descripcion: "Rehace el último operador deshecho de la sesión de malla activa.",
        input_schema: schema_glass_mesh_redo,
        handler: handler_glass_mesh_redo,
        mutante: true,
        orden: 289,
    },
    ToolDef {
        nombre: "glass_mesh_set_dimension",
        descripcion: "Dimensionado numérico exacto: escala la malla de la sesión activa para que su caja envolvente sea exactamente `size` [x, y, z] (metros).",
        input_schema: schema_glass_mesh_set_dimension,
        handler: handler_glass_mesh_set_dimension,
        mutante: true,
        orden: 290,
    },
    ToolDef {
        nombre: "glass_mesh_get_stats",
        descripcion: "Estadísticas de la sesión de malla activa: conteos, bbox, área y validación manifold.",
        input_schema: schema_glass_mesh_get_stats,
        handler: handler_glass_mesh_get_stats,
        mutante: false,
        orden: 291,
    },
    ToolDef {
        nombre: "glass_mesh_bake",
        descripcion: "Hornea la sesión de malla activa: escribe el .glb resultante y el sidecar de receta (.mesh.json) bajo assets/.",
        input_schema: schema_glass_mesh_bake,
        handler: handler_glass_mesh_bake,
        mutante: true,
        orden: 292,
    },
];
