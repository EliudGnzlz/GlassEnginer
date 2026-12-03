//! Tarjeta genérica de script del Inspector: descriptores de clase
//! que llegan del huésped .NET (ScriptDescriptors.cs, por el export
//! DescribeScriptClass) y la pintura de los campos serializados de la
//! entidad (`script_data.campos`) con la semántica de los atributos
//! de Unity:
//!
//! - [HideInInspector]: el campo NO se pinta (su valor se sigue
//!   guardando en la escena: la ocultación es solo de pintura).
//! - [Header]: encabezado en negrita sobre el campo.
//! - [Tooltip]: texto al pasar el ratón sobre la etiqueta del campo.
//! - [Range]: deslizador con los límites del atributo.
//! - [Min]: el editor numérico no baja del mínimo.
//! - [Space]: espacio vertical antes del campo.
//! - [Multiline] / [TextArea]: área de texto de varias líneas.
//! - [ColorUsage]: sin alfa → selector RGB; HDR → componentes sin
//!   techo (pueden pasar de 1) en vez del selector de color.
//!
//! El valor mostrado de un campo sin valor en la escena es su
//! `defaultValue` (el de la plantilla C#); editarlo lo escribe en
//! `campos`, que es lo que el motor aplica al instanciar el script.

use egui::{Color32, RichText, Ui};
use serde::Deserialize;
use serde_json::{Map, Value};

/// Descriptor de una clase de script, tal como lo emite el huésped.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescripcionClaseScript {
    pub name: String,
    pub full_name: String,
    #[serde(default)]
    pub add_component_menu: Option<String>,
    #[serde(default)]
    pub add_component_order: i32,
    #[serde(default)]
    pub help_url: Option<String>,
    #[serde(default)]
    pub disallow_multiple: bool,
    #[serde(default)]
    pub execute_in_edit_mode: bool,
    #[serde(default)]
    pub execute_always: bool,
    #[serde(default)]
    pub selection_base: bool,
    #[serde(default)]
    pub require_component: Vec<ComponenteRequerido>,
    #[serde(default)]
    pub context_menu: Vec<ItemMenuContexto>,
    #[serde(default)]
    pub fields: Vec<DescripcionCampo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponenteRequerido {
    pub name: String,
    pub full_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemMenuContexto {
    pub item: String,
    pub method: String,
}

/// Entrada de la lista de clases para «Añadir Componente»
/// (export ListScriptClasses).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaseScriptMenu {
    pub name: String,
    pub full_name: String,
    #[serde(default)]
    pub add_component_menu: Option<String>,
    #[serde(default)]
    pub add_component_order: i32,
    #[serde(default)]
    pub disallow_multiple: bool,
}

/// Descriptor de un campo serializable (o del elemento de una
/// lista/arreglo, que no lleva nombre ni atributos propios).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescripcionCampo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub tooltip: Option<String>,
    #[serde(default)]
    pub range: Option<RangoAtributo>,
    #[serde(default)]
    pub min_value: Option<f64>,
    #[serde(default)]
    pub space: Option<f32>,
    #[serde(default)]
    pub multiline: Option<i32>,
    #[serde(default)]
    pub text_area: Option<TextAreaAtributo>,
    #[serde(default)]
    pub color_usage: Option<ColorUsageAtributo>,
    #[serde(rename = "type")]
    pub tipo: String,
    #[serde(default)]
    pub enum_values: Vec<String>,
    #[serde(default)]
    pub element: Option<Box<DescripcionCampo>>,
    #[serde(default)]
    pub fields: Vec<DescripcionCampo>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RangoAtributo {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct TextAreaAtributo {
    pub min: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct ColorUsageAtributo {
    pub alpha: bool,
    pub hdr: bool,
}

impl DescripcionClaseScript {
    pub fn desde_json(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }
}

pub fn lista_clases_desde_json(json: &str) -> Vec<ClaseScriptMenu> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Valor por defecto de un campo: el de la plantilla C# si el
/// descriptor lo trae; si no, el cero de su tipo (con los campos de
/// un objeto construidos desde sus propios descriptores).
pub fn valor_por_defecto(desc: &DescripcionCampo) -> Value {
    if let Some(v) = &desc.default_value {
        return v.clone();
    }
    match desc.tipo.as_str() {
        "bool" => Value::Bool(false),
        "int" | "float" => Value::from(0),
        "string" | "char" => Value::String(String::new()),
        "enum" => Value::String(
            desc.enum_values
                .first()
                .cloned()
                .unwrap_or_default(),
        ),
        "vector2" => serde_json::json!({"x": 0.0, "y": 0.0}),
        "vector3" => serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0}),
        "vector4" | "quaternion" => {
            let w = if desc.tipo == "quaternion" { 1.0 } else { 0.0 };
            serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0, "w": w})
        }
        "color" => serde_json::json!({"r": 0.0, "g": 0.0, "b": 0.0, "a": 1.0}),
        "list" | "array" => Value::Array(Vec::new()),
        "object" => {
            let mut mapa = Map::new();
            for sub in &desc.fields {
                mapa.insert(sub.name.clone(), valor_por_defecto(sub));
            }
            Value::Object(mapa)
        }
        _ => Value::Null,
    }
}

/// Mapa de valores de un nivel: en la raíz es el `campos` de la
/// escena (un BTreeMap) y dentro de un objeto anidado es el Map del
/// propio Value. La pintura solo necesita leer e insertar.
pub trait MapaValores {
    fn obtener(&self, clave: &str) -> Option<&Value>;
    fn insertar(&mut self, clave: String, valor: Value);
}

impl MapaValores for Map<String, Value> {
    fn obtener(&self, clave: &str) -> Option<&Value> {
        self.get(clave)
    }
    fn insertar(&mut self, clave: String, valor: Value) {
        self.insert(clave, valor);
    }
}

impl MapaValores for std::collections::BTreeMap<String, Value> {
    fn obtener(&self, clave: &str) -> Option<&Value> {
        self.get(clave)
    }
    fn insertar(&mut self, clave: String, valor: Value) {
        self.insert(clave, valor);
    }
}

/// Valor efectivo de un campo: el guardado en la escena o, si no hay,
/// el por defecto del descriptor.
fn valor_efectivo<M: MapaValores>(desc: &DescripcionCampo, valores: &M) -> Value {
    match valores.obtener(&desc.name) {
        Some(v) => v.clone(),
        None => valor_por_defecto(desc),
    }
}

/// Pinta los campos de un nivel (la clase o un objeto anidado) sobre
/// el mapa de valores de ese nivel. Devuelve si algo cambió.
pub fn pintar_campos<M: MapaValores>(
    ui: &mut Ui,
    campos: &[DescripcionCampo],
    valores: &mut M,
    id_salt: &str,
) -> bool {
    let mut cambiado = false;
    for desc in campos {
        if desc.hidden {
            // [HideInInspector]: no se pinta; el valor guardado no se toca.
            continue;
        }
        if let Some(espacio) = desc.space {
            ui.add_space(espacio);
        }
        for encabezado in &desc.headers {
            ui.add_space(4.0);
            ui.label(RichText::new(encabezado).strong());
        }
        let mut valor = valor_efectivo(desc, valores);
        if pintar_campo(ui, desc, &mut valor, &format!("{id_salt}/{}", desc.name)) {
            valores.insertar(desc.name.clone(), valor);
            cambiado = true;
        }
    }
    cambiado
}

/// Etiqueta de fila con la columna fija del Inspector (la misma que
/// `etiqueta_fija`) pero devolviendo la respuesta, para colgar el
/// [Tooltip] del campo.
fn etiqueta_campo(ui: &mut Ui, desc: &DescripcionCampo) -> egui::Response {
    let resp = ui.allocate_ui_with_layout(
        egui::vec2(
            crate::panels::inspector::ANCHO_ETIQUETA_INSPECTOR,
            18.0,
        ),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(nombre_visible(desc))
                    .wrap_mode(egui::TextWrapMode::Extend),
            )
        },
    );
    let resp = resp.response;
    match &desc.tooltip {
        Some(texto) => resp.on_hover_text(texto.clone()),
        None => resp,
    }
}

/// Nombre visible de un campo: como en Unity, sin el prefijo `m_`
/// y con la primera letra en mayúscula.
fn nombre_visible(desc: &DescripcionCampo) -> String {
    let nombre = desc.name.strip_prefix("m_").unwrap_or(&desc.name);
    let mut chars = nombre.chars();
    match chars.next() {
        Some(primera) => primera.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Pinta UN campo (una fila, o un grupo si es objeto/lista) y
/// devuelve si su valor cambió. `valor` entra con el valor efectivo.
fn pintar_campo(ui: &mut Ui, desc: &DescripcionCampo, valor: &mut Value, id: &str) -> bool {
    match desc.tipo.as_str() {
        "unsupported" => {
            ui.horizontal(|ui| {
                etiqueta_campo(ui, desc);
                ui.label(
                    RichText::new(format!(
                        "(no editable: {})",
                        desc.reason.as_deref().unwrap_or("tipo sin editor")
                    ))
                    .color(Color32::from_rgb(160, 160, 160)),
                );
            });
            false
        }
        "object" => pintar_objeto(ui, desc, valor, id),
        "list" | "array" => pintar_lista(ui, desc, valor, id),
        _ => {
            let mut cambiado = false;
            ui.horizontal(|ui| {
                etiqueta_campo(ui, desc);
                cambiado = pintar_escalar(ui, desc, valor, id);
            });
            cambiado
        }
    }
}

/// Editor de un valor escalar/vector/color ya dentro de su fila
/// (la etiqueta ya está pintada). Devuelve si cambió.
fn pintar_escalar(ui: &mut Ui, desc: &DescripcionCampo, valor: &mut Value, id: &str) -> bool {
    match desc.tipo.as_str() {
        "bool" => {
            let mut b = valor.as_bool().unwrap_or(false);
            if ui.checkbox(&mut b, "").changed() {
                *valor = Value::Bool(b);
                return true;
            }
            false
        }
        "int" => {
            let mut n = valor.as_i64().unwrap_or(0);
            let cambiado = if let Some(rango) = desc.range {
                ui.add(egui::Slider::new(
                    &mut n,
                    (rango.min as i64)..=(rango.max as i64),
                ))
                .changed()
            } else {
                let mut drag = egui::DragValue::new(&mut n).speed(1.0);
                if let Some(min) = desc.min_value {
                    drag = drag.range((min as i64)..=i64::MAX);
                }
                ui.add(drag).changed()
            };
            if cambiado {
                *valor = Value::from(n);
            }
            cambiado
        }
        "float" => {
            let mut x = valor.as_f64().unwrap_or(0.0);
            let cambiado = if let Some(rango) = desc.range {
                ui.add(egui::Slider::new(&mut x, rango.min..=rango.max))
                    .changed()
            } else {
                let mut drag = egui::DragValue::new(&mut x).speed(0.1);
                if let Some(min) = desc.min_value {
                    drag = drag.range(min..=f64::MAX);
                }
                ui.add(drag).changed()
            };
            if cambiado {
                *valor = Value::from(x);
            }
            cambiado
        }
        "string" | "char" => {
            let mut s = valor.as_str().unwrap_or("").to_string();
            let lineas = desc
                .text_area
                .map(|t| t.min.max(1) as usize)
                .or_else(|| desc.multiline.map(|l| l.max(1) as usize));
            let cambiado = match lineas {
                Some(filas) => ui
                    .add(
                        egui::TextEdit::multiline(&mut s)
                            .desired_rows(filas)
                            .desired_width(f32::INFINITY),
                    )
                    .changed(),
                None => ui.text_edit_singleline(&mut s).changed(),
            };
            if cambiado {
                if desc.tipo == "char" {
                    s = s.chars().take(1).collect();
                }
                *valor = Value::String(s);
            }
            cambiado
        }
        "enum" => {
            let actual = valor.as_str().unwrap_or("").to_string();
            let mut elegido = actual.clone();
            egui::ComboBox::from_id_salt(id)
                .selected_text(if actual.is_empty() { "—" } else { &actual })
                .show_ui(ui, |ui| {
                    for opcion in &desc.enum_values {
                        ui.selectable_value(&mut elegido, opcion.clone(), opcion);
                    }
                });
            if elegido != actual {
                *valor = Value::String(elegido);
                return true;
            }
            false
        }
        "vector2" | "vector3" | "vector4" | "quaternion" => {
            let claves: &[&str] = match desc.tipo.as_str() {
                "vector2" => &["x", "y"],
                "vector3" => &["x", "y", "z"],
                _ => &["x", "y", "z", "w"],
            };
            let mut cambiado = false;
            if !valor.is_object() {
                *valor = valor_por_defecto(desc);
            }
            let obj = valor.as_object_mut().expect("vector como objeto");
            for (i, clave) in claves.iter().enumerate() {
                if i > 0 {
                    ui.add_space(4.0);
                }
                ui.label(format!("{}:", clave.to_uppercase()));
                let mut comp = obj.get(*clave).and_then(Value::as_f64).unwrap_or(0.0);
                if ui
                    .add(egui::DragValue::new(&mut comp).speed(0.05))
                    .changed()
                {
                    obj.insert(clave.to_string(), Value::from(comp));
                    cambiado = true;
                }
            }
            cambiado
        }
        "color" => pintar_color(ui, desc, valor),
        _ => false,
    }
}

/// Editor de color: con [ColorUsage] HDR, cuatro componentes sin
/// techo; si no, el selector de color de egui (con o sin alfa según
/// el atributo; sin atributo, con alfa como en Unity por defecto).
fn pintar_color(ui: &mut Ui, desc: &DescripcionCampo, valor: &mut Value) -> bool {
    if !valor.is_object() {
        *valor = valor_por_defecto(desc);
    }
    let hdr = desc.color_usage.map(|c| c.hdr).unwrap_or(false);
    if hdr {
        let obj = valor.as_object_mut().expect("color como objeto");
        let mut cambiado = false;
        for (i, clave) in ["r", "g", "b", "a"].iter().enumerate() {
            if i > 0 {
                ui.add_space(4.0);
            }
            ui.label(format!("{}:", clave.to_uppercase()));
            let mut comp = obj.get(*clave).and_then(Value::as_f64).unwrap_or(0.0);
            if ui
                .add(egui::DragValue::new(&mut comp).speed(0.05))
                .changed()
            {
                obj.insert(clave.to_string(), Value::from(comp));
                cambiado = true;
            }
        }
        return cambiado;
    }

    let con_alfa = desc.color_usage.map(|c| c.alpha).unwrap_or(true);
    let (r, g, b, a) = {
        let obj = valor.as_object().expect("color como objeto");
        let leer = |clave: &str, defecto: f32| -> f32 {
            obj.get(clave)
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or(defecto)
        };
        (leer("r", 0.0), leer("g", 0.0), leer("b", 0.0), leer("a", 1.0))
    };
    let (nuevo, cambiado) = if con_alfa {
        let mut bytes = [
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (a.clamp(0.0, 1.0) * 255.0) as u8,
        ];
        let resp = ui.color_edit_button_srgba_unmultiplied(&mut bytes);
        (
            (
                bytes[0] as f32 / 255.0,
                bytes[1] as f32 / 255.0,
                bytes[2] as f32 / 255.0,
                bytes[3] as f32 / 255.0,
            ),
            resp.changed(),
        )
    } else {
        let mut rgb = [r, g, b];
        let resp = ui.color_edit_button_rgb(&mut rgb);
        ((rgb[0], rgb[1], rgb[2], a), resp.changed())
    };
    if cambiado {
        let obj = valor.as_object_mut().expect("color como objeto");
        obj.insert("r".into(), Value::from(nuevo.0));
        obj.insert("g".into(), Value::from(nuevo.1));
        obj.insert("b".into(), Value::from(nuevo.2));
        obj.insert("a".into(), Value::from(nuevo.3));
    }
    cambiado
}

/// Grupo de un objeto anidado: cabecera plegable con el nombre del
/// campo y sus subcampos dentro, indentados.
fn pintar_objeto(ui: &mut Ui, desc: &DescripcionCampo, valor: &mut Value, id: &str) -> bool {
    if !valor.is_object() {
        *valor = valor_por_defecto(desc);
    }
    let mut cambiado = false;
    ui.push_id(id, |ui| {
        let resp = egui::CollapsingHeader::new(RichText::new(nombre_visible(desc)).strong())
            .default_open(true)
            .show(ui, |ui| {
                ui.indent("sub", |ui| {
                    if let Value::Object(mapa) = valor {
                        cambiado = pintar_campos(ui, &desc.fields, mapa, id);
                    }
                });
            });
        if let Some(texto) = &desc.tooltip {
            resp.header_response.on_hover_text(texto.clone());
        }
    });
    cambiado
}

/// Lista/arreglo: cabecera con el conteo y botones de añadir/quitar;
/// cada elemento se pinta indentado con su propio editor.
fn pintar_lista(ui: &mut Ui, desc: &DescripcionCampo, valor: &mut Value, id: &str) -> bool {
    let Some(elemento) = &desc.element else {
        return false;
    };
    if !valor.is_array() {
        *valor = valor_por_defecto(desc);
    }
    let mut cambiado = false;
    let mut quitar: Option<usize> = None;
    let mut anadir = false;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            etiqueta_campo(ui, desc);
            let n = valor.as_array().map(|a| a.len()).unwrap_or(0);
            ui.label(format!("{n} elemento(s)"));
            if ui.small_button("＋").on_hover_text("Añadir elemento").clicked() {
                anadir = true;
            }
        });
        ui.indent("elems", |ui| {
            if let Value::Array(items) = valor {
                for (i, item) in items.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("[{i}]"));
                        let mut elem_desc = (**elemento).clone();
                        elem_desc.name = format!("[{i}]");
                        if pintar_escalar_o_grupo(ui, &elem_desc, item, &format!("{id}[{i}]")) {
                            cambiado = true;
                        }
                        if ui.small_button("✕").on_hover_text("Quitar elemento").clicked() {
                            quitar = Some(i);
                        }
                    });
                }
            }
        });
    });
    if let Value::Array(items) = valor {
        if anadir {
            items.push(valor_por_defecto(elemento));
            cambiado = true;
        }
        if let Some(i) = quitar {
            if i < items.len() {
                items.remove(i);
                cambiado = true;
            }
        }
    }
    cambiado
}

/// Un elemento de lista puede ser escalar, objeto o (raro) otra
/// lista: se despacha al pintor que le toca sin fila de etiqueta
/// propia (la etiqueta es el índice, ya pintado).
fn pintar_escalar_o_grupo(
    ui: &mut Ui,
    desc: &DescripcionCampo,
    valor: &mut Value,
    id: &str,
) -> bool {
    match desc.tipo.as_str() {
        "object" => {
            if !valor.is_object() {
                *valor = valor_por_defecto(desc);
            }
            let mut cambiado = false;
            if let Value::Object(mapa) = valor {
                cambiado = pintar_campos(ui, &desc.fields, mapa, id);
            }
            cambiado
        }
        "list" | "array" => pintar_lista(ui, desc, valor, id),
        "unsupported" => {
            ui.label(
                RichText::new(format!(
                    "(no editable: {})",
                    desc.reason.as_deref().unwrap_or("tipo sin editor")
                ))
                .color(Color32::from_rgb(160, 160, 160)),
            );
            false
        }
        _ => pintar_escalar(ui, desc, valor, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON_SONDA: &str = r#"{
        "name": "Sonda",
        "fullName": "Sonda",
        "addComponentMenu": "Sondas/Sonda",
        "addComponentOrder": 3,
        "helpUrl": "https://example.com",
        "disallowMultiple": true,
        "executeInEditMode": false,
        "executeAlways": true,
        "selectionBase": false,
        "requireComponent": [{"name": "Rigidbody", "fullName": "UnityEngine.Rigidbody"}],
        "contextMenu": [{"item": "Reiniciar", "method": "Reiniciar"}],
        "fields": [
            {"name": "velocidad", "type": "float", "hidden": false,
             "headers": ["Movimiento"], "tooltip": "m/s",
             "range": {"min": 0.0, "max": 10.0}, "defaultValue": 2.5},
            {"name": "secreto", "type": "float", "hidden": true, "defaultValue": 42.0},
            {"name": "modo", "type": "enum", "enumValues": ["Quieto", "Patrulla"]},
            {"name": "tunel", "type": "object", "fields": [
                {"name": "longitud", "type": "float", "defaultValue": 7.0},
                {"name": "salidas", "type": "int"}
            ], "defaultValue": {"longitud": 7.0, "salidas": 2}},
            {"name": "referencia", "type": "unsupported", "reason": "referencia a objeto de Unity (no soportada en v1)"}
        ]
    }"#;

    #[test]
    fn descriptor_completo_se_parsea() {
        let d = DescripcionClaseScript::desde_json(JSON_SONDA).expect("JSON válido");
        assert_eq!(d.name, "Sonda");
        assert_eq!(d.add_component_menu.as_deref(), Some("Sondas/Sonda"));
        assert_eq!(d.add_component_order, 3);
        assert_eq!(d.help_url.as_deref(), Some("https://example.com"));
        assert!(d.disallow_multiple);
        assert!(d.execute_always);
        assert!(!d.execute_in_edit_mode);
        assert_eq!(d.require_component.len(), 1);
        assert_eq!(d.require_component[0].name, "Rigidbody");
        assert_eq!(d.context_menu.len(), 1);
        assert_eq!(d.context_menu[0].method, "Reiniciar");
        assert_eq!(d.fields.len(), 5);
        let vel = &d.fields[0];
        assert_eq!(vel.tipo, "float");
        assert_eq!(vel.headers, vec!["Movimiento".to_string()]);
        assert_eq!(vel.tooltip.as_deref(), Some("m/s"));
        let rango = vel.range.expect("rango");
        assert_eq!(rango.min, 0.0);
        assert_eq!(rango.max, 10.0);
        assert!(d.fields[1].hidden);
        assert_eq!(d.fields[2].enum_values.len(), 2);
        assert_eq!(d.fields[3].fields.len(), 2);
        assert_eq!(d.fields[4].tipo, "unsupported");
        assert!(d.fields[4].reason.is_some());
    }

    #[test]
    fn valor_por_defecto_usa_la_plantilla_y_los_ceros() {
        let d = DescripcionClaseScript::desde_json(JSON_SONDA).expect("JSON válido");
        // Con defaultValue de plantilla:
        assert_eq!(valor_por_defecto(&d.fields[0]), serde_json::json!(2.5));
        assert_eq!(
            valor_por_defecto(&d.fields[3]),
            serde_json::json!({"longitud": 7.0, "salidas": 2})
        );
        // Sin plantilla: cero del tipo / primer valor del enum.
        assert_eq!(
            valor_por_defecto(&d.fields[2]),
            serde_json::json!("Quieto")
        );
    }

    #[test]
    fn lista_de_clases_se_parsea() {
        let json = r#"[
            {"name": "A", "fullName": "A", "addComponentMenu": null, "addComponentOrder": 0, "disallowMultiple": false},
            {"name": "B", "fullName": "Ns.B", "addComponentMenu": "IA/B", "addComponentOrder": -1, "disallowMultiple": true}
        ]"#;
        let lista = lista_clases_desde_json(json);
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[1].add_component_menu.as_deref(), Some("IA/B"));
        assert!(lista[1].disallow_multiple);
        assert!(lista_clases_desde_json("no-json").is_empty());
    }

    #[test]
    fn nombre_visible_quita_prefijo_y_capitaliza() {
        let mut desc = DescripcionCampo {
            name: "m_Umbral".into(),
            hidden: false,
            headers: vec![],
            tooltip: None,
            range: None,
            min_value: None,
            space: None,
            multiline: None,
            text_area: None,
            color_usage: None,
            tipo: "float".into(),
            enum_values: vec![],
            element: None,
            fields: vec![],
            reason: None,
            default_value: None,
        };
        assert_eq!(nombre_visible(&desc), "Umbral");
        desc.name = "velocidad".into();
        assert_eq!(nombre_visible(&desc), "Velocidad");
    }
}
