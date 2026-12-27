use std::collections::{HashMap, HashSet};

use glass_core::animator::{
    AnimatorController, BlendChild, BlendChild2D, BlendTree1D, BlendTree2D, Condition, ConditionOp,
    LayerDef, ParamDef, ParamKind, StateBehaviourDef, StateDef, StateMachineDef, TransitionDef,
};
use serde_yaml::Value;

use crate::documentos::{
    booleano, campo, entero_de, flotante, partir_documentos, referencia, texto_de, DocumentoUnity,
    RefUnity,
};
use crate::escenas::{guid_ref, valor_json, CLAVES_ESTANDAR};

const MAX_BLEND_DEPTH: usize = 16;

fn ref_de(v: &Value, clave: &str) -> Option<RefUnity> {
    campo(v, clave).and_then(referencia)
}

fn id_ref_elemento(v: &Value) -> Option<i64> {
    if let Some(r) = referencia(v) {
        if r.file_id != 0 {
            return Some(r.file_id);
        }
    }
    if let Some(r) = ref_de(v, "m_Transition") {
        if r.file_id != 0 {
            return Some(r.file_id);
        }
    }
    None
}

fn lista_refs(v: &Value, clave: &str) -> Vec<i64> {
    let mut out = Vec::new();
    if let Some(seq) = campo(v, clave).and_then(|x| x.as_sequence()) {
        for el in seq {
            if let Some(id) = id_ref_elemento(el) {
                out.push(id);
            }
        }
    }
    out
}

fn asignar_nombre_estado(
    base: &str,
    layer_name: &str,
    prefijo_capa: Option<&str>,
    submachine_prefix: Option<&str>,
    usados: &mut HashSet<String>,
) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "Estado" } else { base };

    let mut candidatos = Vec::new();
    if let Some(pref) = prefijo_capa {
        candidatos.push(format!("{}/{}", pref, base));
        if let Some(sub) = submachine_prefix {
            candidatos.push(format!("{}/{}/{}", pref, sub, base));
        }
    } else {
        candidatos.push(base.to_string());
        if let Some(sub) = submachine_prefix {
            candidatos.push(format!("{}/{}", sub, base));
        }
        candidatos.push(format!("{}/{}", layer_name, base));
    }

    for c in &candidatos {
        if !usados.contains(c) {
            usados.insert(c.clone());
            return c.clone();
        }
    }

    let base_cand = candidatos
        .last()
        .cloned()
        .unwrap_or_else(|| base.to_string());
    let mut n = 2usize;
    loop {
        let c = format!("{} ({})", base_cand, n);
        if usados.insert(c.clone()) {
            return c;
        }
        n += 1;
    }
}

/// Tablas de resolución compartidas por todas las transiciones de un
/// controlador (destinos por id, defaults y rutas de máquina/capa).
struct ContextoTransicion<'a> {
    estado_nombre: &'a HashMap<i64, String>,
    maquina_defaults: &'a HashMap<i64, String>,
    maquina_rutas: &'a HashMap<i64, String>,
    estados: &'a [StateDef],
    layer_defaults: &'a [Option<String>],
}

struct Conversor<'a> {
    valores: HashMap<(i32, i64), &'a Value>,
    avisos: Vec<String>,
    avisos_vistos: HashSet<String>,
    resolver: &'a (dyn Fn(&str, i64) -> Option<String> + 'a),
    /// guid de script convertido → nombre de clase (StateMachineBehaviours).
    clase_de_script: &'a (dyn Fn(&str) -> Option<String> + 'a),
}

impl<'a> Conversor<'a> {
    fn valor(&self, clase: i32, id: i64) -> Option<&'a Value> {
        self.valores.get(&(clase, id)).copied()
    }

    fn avisar(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.avisos_vistos.insert(msg.clone()) {
            self.avisos.push(msg);
        }
    }

    /// StateMachineBehaviours adjuntos (`m_StateMachineBehaviours` de un
    /// AnimatorState o AnimatorStateMachine): referencias a documentos
    /// MonoBehaviour (clase 114) del mismo controlador, cuyo `m_Script`
    /// se resuelve a clase convertida y cuyos campos serializados viajan
    /// como JSON (mismo sobre que ScriptableObject). Un script no
    /// convertido se omite con aviso, nunca se inventa.
    fn behaviours_de(&mut self, valor: &Value, dueno: &str) -> Vec<StateBehaviourDef> {
        let mut out = Vec::new();
        let Some(seq) = campo(valor, "m_StateMachineBehaviours").and_then(|v| v.as_sequence())
        else {
            return out;
        };
        for el in seq {
            let Some(r) = referencia(el) else { continue };
            if r.file_id == 0 {
                continue;
            }
            let Some(bval) = self.valor(114, r.file_id) else {
                self.avisar(format!(
                    "{dueno}: StateMachineBehaviour {} no encontrado; omitido",
                    r.file_id
                ));
                continue;
            };
            let Some(script_guid) = guid_ref(bval, "m_Script") else {
                self.avisar(format!(
                    "{dueno}: StateMachineBehaviour {} sin m_Script; omitido",
                    r.file_id
                ));
                continue;
            };
            let Some(clase) = (self.clase_de_script)(&script_guid) else {
                self.avisar(format!(
                    "{dueno}: StateMachineBehaviour con script no convertido (guid {script_guid}); omitido"
                ));
                continue;
            };
            let mut fields = std::collections::BTreeMap::new();
            if let Some(m) = bval.as_mapping() {
                for (k, v) in m {
                    let Some(k) = k.as_str() else { continue };
                    if CLAVES_ESTANDAR.contains(&k) || k == "serializedVersion" {
                        continue;
                    }
                    match valor_json(v) {
                        Some(j) => {
                            fields.insert(k.to_string(), j);
                        }
                        None => self.avisar(format!(
                            "{dueno}: campo no convertible a JSON en {clase}: {k}"
                        )),
                    }
                }
            }
            out.push(StateBehaviourDef { class: clase, fields });
        }
        out
    }

    fn construir_estado(
        &mut self,
        sval: &Value,
        _id: i64,
        nombre: String,
        layer_index: usize,
        full_path: String,
    ) -> StateDef {
        let speed = flotante(sval, "m_Speed").unwrap_or(1.0);

        let mut clip = String::new();
        let mut blend = None;
        let mut blend2d = None;

        if let Some(motion) = ref_de(sval, "m_Motion") {
            if let Some(guid) = motion.guid.as_deref() {
                match (self.resolver)(guid, motion.file_id) {
                    Some(c) if !c.is_empty() => clip = c,
                    _ => self.avisar(format!(
                        "Estado '{}': clip no resuelto (guid {}, fileID {})",
                        nombre, guid, motion.file_id
                    )),
                }
            } else if motion.file_id != 0 {
                if let Some(tval) = self.valor(206, motion.file_id) {
                    let tipo = entero_de(tval, "m_BlendType").unwrap_or(0);
                    match tipo {
                        0 => {
                            if let Some(b) = self.construir_blend_1d(motion.file_id, 0) {
                                blend = Some(b);
                            } else {
                                self.avisar(format!(
                                    "Estado '{}': blend tree 1D inválido",
                                    nombre
                                ));
                            }
                        }
                        2..=5 => {
                            if let Some(b) = self.construir_blend_2d(motion.file_id, 0) {
                                blend2d = Some(b);
                            } else {
                                self.avisar(format!(
                                    "Estado '{}': blend tree 2D inválido",
                                    nombre
                                ));
                            }
                        }
                        otro => {
                            self.avisar(format!(
                                "Estado '{}': BlendType {} no soportado; se ignora el blend tree",
                                nombre, otro
                            ));
                        }
                    }
                } else {
                    self.avisar(format!(
                        "Estado '{}': motion local {} no es blend tree ni clip resoluble",
                        nombre, motion.file_id
                    ));
                }
            } else {
                self.avisar(format!("Estado '{}': sin motion/clip", nombre));
            }
        } else {
            self.avisar(format!("Estado '{}': sin motion/clip", nombre));
        }

        let behaviours = self.behaviours_de(sval, &format!("Estado '{nombre}'"));
        StateDef {
            name: nombre,
            clip,
            speed,
            r#loop: true,
            blend,
            blend2d,
            root_motion: false,
            events: Vec::new(),
            tag: texto_de(sval, "m_Tag").unwrap_or_default(),
            layer_index,
            full_path,
            behaviours,
        }
    }

    fn construir_blend_1d(&mut self, id: i64, depth: usize) -> Option<BlendTree1D> {
        if depth > MAX_BLEND_DEPTH {
            self.avisar("Blend tree demasiado profundo; se omite");
            return None;
        }
        let tval = self.valor(206, id)?;
        let param = texto_de(tval, "m_BlendParameter").unwrap_or_default();
        if param.trim().is_empty() {
            self.avisar("Blend tree 1D sin parámetro");
        }

        let mut children = Vec::new();
        if let Some(seq) = campo(tval, "m_Childs").and_then(|v| v.as_sequence()) {
            for child in seq {
                let motion = ref_de(child, "m_Motion");
                let threshold = flotante(child, "m_Threshold").unwrap_or(0.0);
                let speed = flotante(child, "m_TimeScale").unwrap_or(1.0);
                self.agregar_hijo_blend_1d(
                    motion,
                    threshold,
                    speed,
                    &mut children,
                    depth + 1,
                );
            }
        }
        if children.is_empty() {
            self.avisar("Blend tree 1D sin hijos resolubles");
        }
        Some(BlendTree1D { param, children })
    }

    fn agregar_hijo_blend_1d(
        &mut self,
        motion: Option<RefUnity>,
        threshold: f32,
        speed: f32,
        out: &mut Vec<BlendChild>,
        depth: usize,
    ) {
        let Some(m) = motion else {
            self.avisar("Blend tree: hijo sin m_Motion");
            return;
        };

        if let Some(guid) = m.guid.as_deref() {
            let clip = (self.resolver)(guid, m.file_id).unwrap_or_default();
            if clip.is_empty() {
                self.avisar(format!(
                    "Blend tree: clip no resuelto (guid {}, fileID {})",
                    guid, m.file_id
                ));
            }
            out.push(BlendChild {
                clip,
                threshold,
                speed,
                events: Vec::new(),
            });
            return;
        }

        if m.file_id == 0 {
            self.avisar("Blend tree: hijo con motion nulo");
            return;
        }

        let Some(nval) = self.valor(206, m.file_id) else {
            self.avisar(format!(
                "Blend tree: motion local {} no encontrado",
                m.file_id
            ));
            return;
        };
        let tipo = entero_de(nval, "m_BlendType").unwrap_or(0);

        if tipo == 0 {
            self.avisar(format!(
                "Blend 1D anidado {}: se usa su primer clip",
                m.file_id
            ));
            if let Some(clip) = self.primer_clip_de_blend(m.file_id, depth + 1) {
                out.push(BlendChild {
                    clip,
                    threshold,
                    speed,
                    events: Vec::new(),
                });
            } else {
                self.avisar(format!(
                    "Blend 1D anidado {} sin clip utilizable",
                    m.file_id
                ));
            }
        } else if (2..=5).contains(&tipo) {
            self.avisar(format!(
                "Blend 2D anidado {} aplanado a 1D",
                m.file_id
            ));
            if let Some(sub) = self.construir_blend_2d(m.file_id, depth + 1) {
                for c in sub.children {
                    out.push(BlendChild {
                        clip: c.clip,
                        threshold,
                        speed: c.speed,
                        events: Vec::new(),
                    });
                }
            }
        } else {
            self.avisar(format!(
                "Blend anidado con BlendType {} no soportado; omitido",
                tipo
            ));
        }
    }

    fn construir_blend_2d(&mut self, id: i64, depth: usize) -> Option<BlendTree2D> {
        if depth > MAX_BLEND_DEPTH {
            self.avisar("Blend tree demasiado profundo; se omite");
            return None;
        }
        let tval = self.valor(206, id)?;
        let param_x = texto_de(tval, "m_BlendParameter").unwrap_or_default();
        let param_y = texto_de(tval, "m_BlendParameterY").unwrap_or_default();
        if param_x.trim().is_empty() || param_y.trim().is_empty() {
            self.avisar("Blend tree 2D sin parámetros completos");
        }

        let mut children = Vec::new();
        if let Some(seq) = campo(tval, "m_Childs").and_then(|v| v.as_sequence()) {
            for child in seq {
                let motion = ref_de(child, "m_Motion");
                let position = campo(child, "m_Position")
                    .map(|p| {
                        [
                            flotante(p, "x").unwrap_or(0.0),
                            flotante(p, "y").unwrap_or(0.0),
                        ]
                    })
                    .unwrap_or([0.0, 0.0]);
                let speed = flotante(child, "m_TimeScale").unwrap_or(1.0);
                self.agregar_hijo_blend_2d(
                    motion,
                    position,
                    speed,
                    &mut children,
                    depth + 1,
                );
            }
        }
        if children.is_empty() {
            self.avisar("Blend tree 2D sin hijos resolubles");
        }
        Some(BlendTree2D {
            param_x,
            param_y,
            children,
        })
    }

    fn agregar_hijo_blend_2d(
        &mut self,
        motion: Option<RefUnity>,
        position: [f32; 2],
        speed: f32,
        out: &mut Vec<BlendChild2D>,
        depth: usize,
    ) {
        let Some(m) = motion else {
            self.avisar("Blend tree: hijo sin m_Motion");
            return;
        };

        if let Some(guid) = m.guid.as_deref() {
            let clip = (self.resolver)(guid, m.file_id).unwrap_or_default();
            if clip.is_empty() {
                self.avisar(format!(
                    "Blend tree: clip no resuelto (guid {}, fileID {})",
                    guid, m.file_id
                ));
            }
            out.push(BlendChild2D {
                clip,
                position,
                speed,
                events: Vec::new(),
            });
            return;
        }

        if m.file_id == 0 {
            self.avisar("Blend tree: hijo con motion nulo");
            return;
        }

        let Some(nval) = self.valor(206, m.file_id) else {
            self.avisar(format!(
                "Blend tree: motion local {} no encontrado",
                m.file_id
            ));
            return;
        };
        let tipo = entero_de(nval, "m_BlendType").unwrap_or(0);

        if (2..=5).contains(&tipo) {
            self.avisar(format!(
                "Blend 2D anidado {} aplanado",
                m.file_id
            ));
            if let Some(sub) = self.construir_blend_2d(m.file_id, depth + 1) {
                for c in sub.children {
                    out.push(BlendChild2D {
                        clip: c.clip,
                        position: [
                            position[0] + c.position[0],
                            position[1] + c.position[1],
                        ],
                        speed: c.speed,
                        events: Vec::new(),
                    });
                }
            }
        } else if tipo == 0 {
            self.avisar(format!(
                "Blend 1D anidado {}: se usa su primer clip",
                m.file_id
            ));
            if let Some(clip) = self.primer_clip_de_blend(m.file_id, depth + 1) {
                out.push(BlendChild2D {
                    clip,
                    position,
                    speed,
                    events: Vec::new(),
                });
            } else {
                self.avisar(format!(
                    "Blend 1D anidado {} sin clip utilizable",
                    m.file_id
                ));
            }
        } else {
            self.avisar(format!(
                "Blend anidado con BlendType {} no soportado; omitido",
                tipo
            ));
        }
    }

    fn primer_clip_de_blend(&mut self, id: i64, depth: usize) -> Option<String> {
        if depth > MAX_BLEND_DEPTH {
            return None;
        }
        let tval = self.valor(206, id)?;
        let seq = campo(tval, "m_Childs").and_then(|v| v.as_sequence())?;
        for child in seq {
            let Some(motion) = ref_de(child, "m_Motion") else {
                continue;
            };
            if let Some(guid) = motion.guid.as_deref() {
                if let Some(clip) = (self.resolver)(guid, motion.file_id) {
                    if !clip.is_empty() {
                        return Some(clip);
                    }
                }
            } else if motion.file_id != 0 && self.valor(206, motion.file_id).is_some() {
                if let Some(clip) = self.primer_clip_de_blend(motion.file_id, depth + 1) {
                    return Some(clip);
                }
            }
        }
        None
    }

    fn recorrer_maquina(
        &mut self,
        layer_idx: usize,
        layer_name: &str,
        prefijo_capa: Option<&str>,
        machine_id: i64,
        ruta_submaquinas: &mut Vec<String>,
        reco: &mut Recolectado,
    ) {
        if !reco.maquinas_visitadas.insert(machine_id) {
            self.avisar(format!(
                "Máquina de estados {} ya visitada; se omite",
                machine_id
            ));
            return;
        }

        let Some(mval) = self.valor(1107, machine_id) else {
            self.avisar(format!("Máquina de estados {} no encontrada", machine_id));
            return;
        };

        let default_state = ref_de(mval, "m_DefaultState")
            .map(|r| r.file_id)
            .filter(|id| *id != 0);
        let mut first_state = None;

        // Ruta Unity de esta máquina: capa + sub-máquinas (la raíz es la
        // propia capa). Los behaviours de la máquina viajan con ella para
        // OnStateMachineEnter/Exit.
        let mut ruta_maquina = layer_name.to_string();
        for sub in ruta_submaquinas.iter() {
            ruta_maquina.push('.');
            ruta_maquina.push_str(sub);
        }
        let behaviours_maquina =
            self.behaviours_de(mval, &format!("Máquina '{ruta_maquina}'"));
        reco.state_machines.push(StateMachineDef {
            path: ruta_maquina.clone(),
            layer_index: layer_idx,
            behaviours: behaviours_maquina,
        });

        if let Some(seq) = campo(mval, "m_ChildStates").and_then(|v| v.as_sequence()) {
            for child in seq {
                let Some(r) = ref_de(child, "m_State") else {
                    continue;
                };
                if r.file_id == 0 || reco.estado_nombre.contains_key(&r.file_id) {
                    continue;
                }
                let Some(sval) = self.valor(1102, r.file_id) else {
                    self.avisar(format!("Estado {} no encontrado; omitido", r.file_id));
                    continue;
                };

                let base_raw = texto_de(sval, "m_Name").unwrap_or_default();
                let base = if base_raw.trim().is_empty() {
                    self.avisar(format!(
                        "Estado {} sin nombre; se usa nombre sintético",
                        r.file_id
                    ));
                    format!("Estado{}", r.file_id)
                } else {
                    base_raw
                };

                let subpref = ruta_submaquinas.last().cloned();
                let final_name = asignar_nombre_estado(
                    &base,
                    layer_name,
                    prefijo_capa,
                    subpref.as_deref(),
                    &mut reco.nombres_usados,
                );

                let full_path = format!("{ruta_maquina}.{base}");
                let state_def = self.construir_estado(
                    sval,
                    r.file_id,
                    final_name.clone(),
                    layer_idx,
                    full_path,
                );
                reco.estado_nombre.insert(r.file_id, final_name.clone());
                reco.estado_capa.insert(r.file_id, layer_idx);
                reco.estado_ids.push(r.file_id);
                if layer_idx < reco.estados_por_capa.len() {
                    reco.estados_por_capa[layer_idx].push(final_name);
                }
                reco.estados.push(state_def);

                if first_state.is_none() {
                    first_state = Some(r.file_id);
                }
            }
        }

        if let Some(seq) = campo(mval, "m_ChildStateMachines").and_then(|v| v.as_sequence()) {
            for child in seq {
                let Some(r) = ref_de(child, "m_StateMachine") else {
                    continue;
                };
                if r.file_id == 0 {
                    continue;
                }
                let child_name = self
                    .valor(1107, r.file_id)
                    .and_then(|v| texto_de(v, "m_Name"))
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| format!("Submáquina{}", r.file_id));
                ruta_submaquinas.push(child_name);
                self.recorrer_maquina(
                    layer_idx,
                    layer_name,
                    prefijo_capa,
                    r.file_id,
                    ruta_submaquinas,
                    reco,
                );
                ruta_submaquinas.pop();
            }
        }

        let any_transitions = lista_refs(mval, "m_AnyStateTransitions");
        let entry_transitions = lista_refs(mval, "m_EntryTransitions");

        reco.maquinas.push(MaquinaInfo {
            layer_idx,
            machine_id,
            path: ruta_maquina,
            default_state,
            first_state,
            any_transitions,
            entry_transitions,
        });
    }

    fn procesar_transicion(
        &mut self,
        tid: i64,
        from: &str,
        layer_idx: usize,
        es_entry: bool,
        ctx: &ContextoTransicion<'_>,
        out: &mut Vec<TransitionDef>,
    ) {
        let Some(tval) = self.valor(1101, tid) else {
            self.avisar("Transición no encontrada; omitida");
            return;
        };

        if booleano(tval, "m_Mute") {
            self.avisar("Transición silenciada (m_Mute) omitida");
            return;
        }

        let cond_seq = campo(tval, "m_Conditions").and_then(|v| v.as_sequence());
        if es_entry {
            if let Some(seq) = cond_seq {
                if !seq.is_empty() {
                    self.avisar("Transición Entry con condiciones convertida a AnyState");
                }
            }
        }

        let mut conditions = Vec::new();
        if let Some(seq) = cond_seq {
            for c in seq {
                let param = texto_de(c, "m_ConditionEvent").unwrap_or_default();
                if param.trim().is_empty() {
                    self.avisar("Condición sin parámetro omitida");
                    continue;
                }
                let mode = entero_de(c, "m_ConditionMode").unwrap_or(0);
                let threshold = flotante(c, "m_EventTreshold")
                    .or_else(|| flotante(c, "m_EventThreshold"))
                    .unwrap_or(0.0);
                let (op, value) = match mode {
                    1 => (ConditionOp::Eq, 1.0),
                    2 => (ConditionOp::Eq, 0.0),
                    3 => (ConditionOp::Greater, threshold),
                    4 => (ConditionOp::Less, threshold),
                    6 => (ConditionOp::Eq, threshold),
                    7 => (ConditionOp::NotEq, threshold),
                    otro => {
                        self.avisar(format!(
                            "Modo de condición {} no soportado; omitido",
                            otro
                        ));
                        continue;
                    }
                };
                conditions.push(Condition {
                    param,
                    op,
                    value,
                });
            }
        }

        let dst_id = ref_de(tval, "m_DstState")
            .map(|r| r.file_id)
            .filter(|id| *id != 0);
        let dst_machine = ref_de(tval, "m_DstStateMachine")
            .map(|r| r.file_id)
            .filter(|id| *id != 0);
        let is_exit = booleano(tval, "m_IsExit");

        let to = if let Some(id) = dst_id {
            match ctx.estado_nombre.get(&id) {
                Some(n) => n.clone(),
                None => {
                    self.avisar("Transición a estado no encontrado omitida");
                    return;
                }
            }
        } else if let Some(mid) = dst_machine {
            match ctx.maquina_defaults.get(&mid) {
                Some(n) => n.clone(),
                None => {
                    self.avisar("Transición a máquina sin default omitida");
                    return;
                }
            }
        } else if is_exit {
            match ctx.layer_defaults
                .get(layer_idx)
                .and_then(|x| x.as_ref())
                .cloned()
            {
                Some(n) => {
                    self.avisar("Transición IsExit redirigida al default de la capa");
                    n
                }
                None => {
                    self.avisar("Transición IsExit sin default de capa omitida");
                    return;
                }
            }
        } else {
            self.avisar("Transición sin destino resoluble omitida");
            return;
        };

        let fade = flotante(tval, "m_TransitionDuration").unwrap_or(0.15);
        let exit_time = if booleano(tval, "m_HasExitTime") {
            let raw = flotante(tval, "m_ExitTime").unwrap_or(1.0);
            let v = if raw > 1.0 {
                self.avisar("m_ExitTime > 1 acotado a 1.0");
                1.0
            } else if raw < 0.0 {
                self.avisar("m_ExitTime < 0 acotado a 0.0");
                0.0
            } else {
                raw
            };
            Some(v)
        } else {
            None
        };

        // Ruta Entry/Exit para OnStateMachineEnter/Exit: destino
        // máquina = se entra por su Entry; IsExit = se sale por el
        // Exit de la máquina que contiene al estado origen (su ruta
        // es el padre de la ruta completa del estado). Destino
        // estado directo: sin callback de máquina, como en Unity.
        let via_machine = dst_machine.and_then(|mid| ctx.maquina_rutas.get(&mid).cloned());
        let exit_machine = if is_exit {
            ctx.estados
                .iter()
                .find(|e| e.name == from)
                .and_then(|e| e.full_path.rsplit_once('.').map(|(padre, _)| padre.to_string()))
        } else {
            None
        };

        out.push(TransitionDef {
            from: from.to_string(),
            to,
            conditions,
            fade,
            exit_time,
            via_machine,
            exit_machine,
        });
    }
}

struct MaquinaInfo {
    layer_idx: usize,
    machine_id: i64,
    /// Ruta Unity completa de la máquina (capa + sub-máquinas).
    path: String,
    default_state: Option<i64>,
    first_state: Option<i64>,
    any_transitions: Vec<i64>,
    entry_transitions: Vec<i64>,
}

struct Recolectado {
    maquinas: Vec<MaquinaInfo>,
    estado_nombre: HashMap<i64, String>,
    estado_capa: HashMap<i64, usize>,
    estado_ids: Vec<i64>,
    estados: Vec<StateDef>,
    estados_por_capa: Vec<Vec<String>>,
    state_machines: Vec<StateMachineDef>,
    nombres_usados: HashSet<String>,
    maquinas_visitadas: HashSet<i64>,
}

impl Recolectado {
    fn new(num_capas: usize) -> Self {
        Recolectado {
            maquinas: Vec::new(),
            estado_nombre: HashMap::new(),
            estado_capa: HashMap::new(),
            estado_ids: Vec::new(),
            estados: Vec::new(),
            estados_por_capa: vec![Vec::new(); num_capas],
            state_machines: Vec::new(),
            nombres_usados: HashSet::new(),
            maquinas_visitadas: HashSet::new(),
        }
    }
}

pub fn convertir_controlador(
    texto: &str,
    resolver_clip: &dyn Fn(&str, i64) -> Option<String>,
    clase_de_script: &dyn Fn(&str) -> Option<String>,
) -> Result<(AnimatorController, Vec<String>), String> {
    let docs = partir_documentos(texto);
    convertir_controlador_docs(&docs, resolver_clip, clase_de_script)
}

/// Convierte un `.controller` ya parseado a documentos (YAML o binario).
pub fn convertir_controlador_docs(
    docs: &[DocumentoUnity],
    resolver_clip: &dyn Fn(&str, i64) -> Option<String>,
    clase_de_script: &dyn Fn(&str) -> Option<String>,
) -> Result<(AnimatorController, Vec<String>), String> {
    let mut valores: HashMap<(i32, i64), &Value> = HashMap::new();
    for d in docs {
        valores.insert((d.clase, d.file_id), &d.valor);
    }

    let controlador_doc = docs
        .iter()
        .find(|d| d.clase == 91)
        .ok_or_else(|| "No se encontró AnimatorController (clase 91) en el YAML".to_string())?;
    let controlador_val = &controlador_doc.valor;

    let mut conv = Conversor {
        valores,
        avisos: Vec::new(),
        avisos_vistos: HashSet::new(),
        resolver: resolver_clip,
        clase_de_script,
    };

    let mut parameters = Vec::new();
    if let Some(seq) = campo(controlador_val, "m_AnimatorParameters")
        .and_then(|v| v.as_sequence())
    {
        for p in seq {
            let name = texto_de(p, "m_Name").unwrap_or_default();
            if name.trim().is_empty() {
                conv.avisar("Parámetro sin nombre omitido");
                continue;
            }
            let tipo = entero_de(p, "m_Type").unwrap_or(0);
            let (kind, default) = match tipo {
                1 => (
                    ParamKind::Float,
                    flotante(p, "m_DefaultFloat").unwrap_or(0.0),
                ),
                3 => {
                    conv.avisar(format!(
                        "Parámetro '{}' de tipo Int convertido a Float",
                        name
                    ));
                    (
                        ParamKind::Float,
                        flotante(p, "m_DefaultInt").unwrap_or(0.0),
                    )
                }
                4 => {
                    let v = if booleano(p, "m_DefaultBool") {
                        1.0
                    } else {
                        0.0
                    };
                    (ParamKind::Bool, v)
                }
                9 => (ParamKind::Trigger, 0.0),
                otro => {
                    conv.avisar(format!(
                        "Parámetro '{}' de tipo {} no soportado; omitido",
                        name, otro
                    ));
                    continue;
                }
            };
            parameters.push(ParamDef {
                name,
                kind,
                default,
            });
        }
    }

    let capas: Vec<&Value> = campo(controlador_val, "m_AnimatorLayers")
        .and_then(|v| v.as_sequence())
        .map(|seq| seq.iter().collect())
        .unwrap_or_default();

    let mut reco = Recolectado::new(capas.len());
    let mut layer_root_machine: Vec<Option<i64>> = vec![None; capas.len()];
    let mut layers: Vec<LayerDef> = Vec::new();

    for (i, layer) in capas.iter().enumerate() {
        let layer_name = texto_de(layer, "m_Name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Capa {}", i + 1));

        if i > 0 {
            conv.avisar(format!(
                "Capa extra '{}' aplanada en una sola capa (sin peso/máscara/additive)",
                layer_name
            ));
        }

        layers.push(LayerDef {
            name: layer_name.clone(),
            index: i,
        });

        let prefijo_capa = if i > 0 {
            Some(layer_name.clone())
        } else {
            None
        };

        if let Some(mref) = ref_de(layer, "m_StateMachine") {
            if mref.file_id != 0 {
                layer_root_machine[i] = Some(mref.file_id);
                let mut ruta = Vec::new();
                conv.recorrer_maquina(
                    i,
                    &layer_name,
                    prefijo_capa.as_deref(),
                    mref.file_id,
                    &mut ruta,
                    &mut reco,
                );
            } else {
                conv.avisar(format!("Capa '{}' sin máquina de estados", layer_name));
            }
        } else {
            conv.avisar(format!("Capa '{}' sin máquina de estados", layer_name));
        }
    }

    if reco.estado_ids.is_empty() {
        return Err("El AnimatorController no contiene estados convertibles".to_string());
    }

    let mut maquina_defaults: HashMap<i64, String> = HashMap::new();
    for m in &reco.maquinas {
        let id = m.default_state.or(m.first_state);
        if let Some(id) = id {
            if let Some(name) = reco.estado_nombre.get(&id) {
                maquina_defaults.insert(m.machine_id, name.clone());
            } else {
                conv.avisar(format!(
                    "Máquina {}: estado por defecto no encontrado",
                    m.machine_id
                ));
            }
        } else {
            conv.avisar(format!("Máquina {} sin estado por defecto", m.machine_id));
        }
    }

    let maquina_rutas: HashMap<i64, String> = reco
        .maquinas
        .iter()
        .map(|m| (m.machine_id, m.path.clone()))
        .collect();

    let mut layer_defaults: Vec<Option<String>> = vec![None; capas.len()];
    for (i, root) in layer_root_machine.iter().enumerate() {
        let mut def = root.and_then(|mid| maquina_defaults.get(&mid).cloned());
        if def.is_none() {
            def = reco
                .estados_por_capa
                .get(i)
                .and_then(|v| v.first())
                .cloned();
        }
        layer_defaults[i] = def;
    }

    let default_state = layer_defaults
        .first()
        .and_then(|x| x.clone())
        .or_else(|| {
            reco.estado_ids
                .first()
                .and_then(|id| reco.estado_nombre.get(id).cloned())
        })
        .ok_or_else(|| "El AnimatorController no contiene estados convertibles".to_string())?;

    let mut transitions = Vec::new();
    let ctx_transicion = ContextoTransicion {
        estado_nombre: &reco.estado_nombre,
        maquina_defaults: &maquina_defaults,
        maquina_rutas: &maquina_rutas,
        estados: &reco.estados,
        layer_defaults: &layer_defaults,
    };

    for id in &reco.estado_ids {
        let Some(from) = reco.estado_nombre.get(id).cloned() else {
            continue;
        };
        let layer_idx = *reco.estado_capa.get(id).unwrap_or(&0);
        let Some(sval) = conv.valor(1102, *id) else {
            continue;
        };
        let tids = lista_refs(sval, "m_Transitions");
        for tid in tids {
            conv.procesar_transicion(
                tid,
                &from,
                layer_idx,
                false,
                &ctx_transicion,
                &mut transitions,
            );
        }
    }

    for m in &reco.maquinas {
        for tid in &m.any_transitions {
            conv.procesar_transicion(
                *tid,
                "*",
                m.layer_idx,
                false,
                &ctx_transicion,
                &mut transitions,
            );
        }
        for tid in &m.entry_transitions {
            conv.procesar_transicion(
                *tid,
                "*",
                m.layer_idx,
                true,
                &ctx_transicion,
                &mut transitions,
            );
        }
    }

    let controlador = AnimatorController {
        parameters,
        states: reco.estados,
        transitions,
        default_state,
        layers,
        state_machines: reco.state_machines,
    };

    Ok((controlador, conv.avisos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::animator::{ConditionOp, ParamKind};

    const YAML_PRUEBA: &str = r#"%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!91 &9100000
AnimatorController:
  m_ObjectHideFlags: 0
  m_Name: TestController
  serializedVersion: 5
  m_AnimatorParameters:
  - m_Name: Move
    m_Type: 1
    m_DefaultFloat: 0.5
    m_DefaultInt: 0
    m_DefaultBool: 0
    m_Controller: {fileID: 9100000}
  - m_Name: IsGrounded
    m_Type: 4
    m_DefaultFloat: 0
    m_DefaultInt: 0
    m_DefaultBool: 0
    m_Controller: {fileID: 9100000}
  - m_Name: Jump
    m_Type: 9
    m_DefaultFloat: 0
    m_DefaultInt: 0
    m_DefaultBool: 0
    m_Controller: {fileID: 9100000}
  m_AnimatorLayers:
  - serializedVersion: 5
    m_Name: Base Layer
    m_StateMachine: {fileID: 1107000001}
    m_Mask: {fileID: 0}
    m_Motions: []
    m_Behaviours: []
    m_BlendingMode: 0
    m_DefaultWeight: 0
  - serializedVersion: 5
    m_Name: Extra
    m_StateMachine: {fileID: 1107000002}
    m_Mask: {fileID: 0}
    m_Motions: []
    m_Behaviours: []
    m_BlendingMode: 0
    m_DefaultWeight: 1
--- !u!1107 &1107000001
AnimatorStateMachine:
  m_Name: Base Layer
  m_ChildStates:
  - serializedVersion: 1
    m_State: {fileID: 1102000001}
  - serializedVersion: 1
    m_State: {fileID: 1102000002}
  m_ChildStateMachines:
  - serializedVersion: 1
    m_StateMachine: {fileID: 1107000003}
    m_Position: {x: 0, y: 0}
  m_AnyStateTransitions:
  - {fileID: 1101000003}
  m_EntryTransitions: []
  m_StateMachineTransitions: {}
  m_DefaultState: {fileID: 1102000001}
  m_StateMachineBehaviours:
  - {fileID: 1140000002}
--- !u!1102 &1102000001
AnimatorState:
  serializedVersion: 5
  m_Name: Idle
  m_Speed: 1
  m_Tag: EnSuelo
  m_Transitions:
  - {fileID: 1101000001}
  - {fileID: 1101000002}
  - {fileID: 1101000005}
  m_StateMachineBehaviours:
  - {fileID: 1140000001}
  - {fileID: 1140000003}
  m_Motion: {fileID: 7400000, guid: guid_idle, type: 2}
--- !u!1102 &1102000002
AnimatorState:
  serializedVersion: 5
  m_Name: Walk
  m_Speed: 1.5
  m_Transitions: []
  m_Motion: {fileID: 2060000001}
--- !u!206 &2060000001
BlendTree:
  m_Name: Blend
  m_BlendParameter: Move
  m_BlendParameterY: 
  m_BlendType: 0
  m_Childs:
  - m_Motion: {fileID: 7400000, guid: guid_walk, type: 2}
    m_Threshold: 0
    m_Position: {x: 0, y: 0}
    m_TimeScale: 1
  - m_Motion: {fileID: 7400000, guid: guid_run, type: 2}
    m_Threshold: 1
    m_Position: {x: 1, y: 0}
    m_TimeScale: 1.2
--- !u!1101 &1101000001
AnimatorStateTransition:
  m_Name: 
  m_Conditions:
  - m_ConditionMode: 1
    m_ConditionEvent: Jump
    m_EventTreshold: 0
  m_DstStateMachine: {fileID: 0}
  m_DstState: {fileID: 1102000002}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 0
  m_TransitionDuration: 0.1
  m_TransitionOffset: 0
  m_ExitTime: 0
  m_HasExitTime: 0
--- !u!1101 &1101000002
AnimatorStateTransition:
  m_Name: 
  m_Conditions: []
  m_DstStateMachine: {fileID: 0}
  m_DstState: {fileID: 1102000001}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 0
  m_TransitionDuration: 0.2
  m_TransitionOffset: 0
  m_ExitTime: 0.8
  m_HasExitTime: 1
--- !u!1101 &1101000003
AnimatorStateTransition:
  m_Name: 
  m_Conditions:
  - m_ConditionMode: 2
    m_ConditionEvent: IsGrounded
    m_EventTreshold: 0
  m_DstStateMachine: {fileID: 0}
  m_DstState: {fileID: 1102000001}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 0
  m_TransitionDuration: 0.25
  m_TransitionOffset: 0
  m_ExitTime: 0
  m_HasExitTime: 0
--- !u!1107 &1107000002
AnimatorStateMachine:
  m_Name: Extra
  m_ChildStates:
  - serializedVersion: 1
    m_State: {fileID: 1102000003}
  m_ChildStateMachines: []
  m_AnyStateTransitions: []
  m_EntryTransitions: []
  m_StateMachineTransitions: {}
  m_DefaultState: {fileID: 1102000003}
--- !u!1102 &1102000003
AnimatorState:
  serializedVersion: 5
  m_Name: Idle
  m_Speed: 1
  m_Transitions:
  - {fileID: 1101000004}
  m_Motion: {fileID: 7400000, guid: guid_idle, type: 2}
--- !u!1101 &1101000004
AnimatorStateTransition:
  m_Name: 
  m_Conditions: []
  m_DstStateMachine: {fileID: 0}
  m_DstState: {fileID: 1102000003}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 0
  m_TransitionDuration: 0.25
  m_TransitionOffset: 0
  m_ExitTime: 0
  m_HasExitTime: 0
--- !u!1107 &1107000003
AnimatorStateMachine:
  m_Name: Sub
  m_ChildStates:
  - serializedVersion: 1
    m_State: {fileID: 1102000004}
  m_ChildStateMachines: []
  m_AnyStateTransitions: []
  m_EntryTransitions: []
  m_StateMachineTransitions: {}
  m_DefaultState: {fileID: 1102000004}
--- !u!1102 &1102000004
AnimatorState:
  serializedVersion: 5
  m_Name: Deep
  m_Speed: 1
  m_Transitions:
  - {fileID: 1101000006}
  m_Motion: {fileID: 7400000, guid: guid_idle, type: 2}
--- !u!1101 &1101000005
AnimatorStateTransition:
  m_Name:
  m_Conditions: []
  m_DstStateMachine: {fileID: 1107000003}
  m_DstState: {fileID: 0}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 0
  m_TransitionDuration: 0.1
  m_TransitionOffset: 0
  m_ExitTime: 0
  m_HasExitTime: 0
--- !u!1101 &1101000006
AnimatorStateTransition:
  m_Name:
  m_Conditions: []
  m_DstStateMachine: {fileID: 0}
  m_DstState: {fileID: 0}
  m_Solo: 0
  m_Mute: 0
  m_IsExit: 1
  m_TransitionDuration: 0.1
  m_TransitionOffset: 0
  m_ExitTime: 0
  m_HasExitTime: 0
--- !u!114 &1140000001
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_Script: {fileID: 11500000, guid: guid_smb_idle, type: 3}
  m_Name:
  marca: 2.5
  etiqueta: hola
--- !u!114 &1140000002
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_Script: {fileID: 11500000, guid: guid_smb_maquina, type: 3}
  m_Name:
  nivel: 3
--- !u!114 &1140000003
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_Script: {fileID: 11500000, guid: guid_no_convertido, type: 3}
  m_Name:
"#;

    fn clase_prueba(guid: &str) -> Option<String> {
        match guid {
            "guid_smb_idle" => Some("IdleBehaviour".to_string()),
            "guid_smb_maquina" => Some("MachineBehaviour".to_string()),
            _ => None,
        }
    }

    fn resolver_prueba(guid: &str, _file_id: i64) -> Option<String> {
        match guid {
            "guid_idle" => Some("IdleClip".to_string()),
            "guid_walk" => Some("WalkClip".to_string()),
            "guid_run" => Some("RunClip".to_string()),
            _ => None,
        }
    }

    #[test]
    fn convierte_controlador_sintetico() {
        let (ctrl, avisos) =
            convertir_controlador(YAML_PRUEBA, &resolver_prueba, &clase_prueba).expect("controlador válido");

        assert_eq!(ctrl.parameters.len(), 3);

        let move_p = ctrl.param("Move").expect("Move");
        assert_eq!(move_p.kind, ParamKind::Float);
        assert!((move_p.default - 0.5).abs() < 1e-6);

        let grounded = ctrl.param("IsGrounded").expect("IsGrounded");
        assert_eq!(grounded.kind, ParamKind::Bool);
        assert_eq!(grounded.default, 0.0);

        let jump = ctrl.param("Jump").expect("Jump");
        assert_eq!(jump.kind, ParamKind::Trigger);
        assert_eq!(jump.default, 0.0);

        assert_eq!(ctrl.states.len(), 4);
        assert_eq!(ctrl.default_state.as_str(), "Idle");

        let idle = ctrl.state("Idle").expect("Idle");
        assert_eq!(idle.clip, "IdleClip");

        let walk = ctrl.state("Walk").expect("Walk");
        assert_eq!(walk.speed, 1.5);
        let blend = walk.blend.as_ref().expect("blend 1D");
        assert_eq!(blend.param, "Move");
        assert_eq!(blend.children.len(), 2);
        assert_eq!(blend.children[0].clip, "WalkClip");
        assert_eq!(blend.children[0].threshold, 0.0);
        assert_eq!(blend.children[1].clip, "RunClip");
        assert_eq!(blend.children[1].threshold, 1.0);
        assert!((blend.children[1].speed - 1.2).abs() < 1e-6);

        let extra = ctrl.state("Extra/Idle").expect("Extra/Idle");
        assert_eq!(extra.clip, "IdleClip");

        assert!(ctrl.transitions.iter().any(|t| {
            t.from == "Idle"
                && t.to == "Walk"
                && t.conditions.len() == 1
                && t.conditions[0].param == "Jump"
                && t.conditions[0].op == ConditionOp::Eq
                && t.conditions[0].value == 1.0
        }));

        assert!(ctrl.transitions.iter().any(|t| {
            t.from == "Idle"
                && t.to == "Idle"
                && t.exit_time.is_some_and(|v| (v - 0.8).abs() < 1e-6)
        }));

        assert!(ctrl.transitions.iter().any(|t| {
            t.from == "*"
                && t.to == "Idle"
                && t.conditions.len() == 1
                && t.conditions[0].param == "IsGrounded"
                && t.conditions[0].op == ConditionOp::Eq
                && t.conditions[0].value == 0.0
        }));

        assert!(ctrl.transitions.iter().any(|t| {
            t.from == "Extra/Idle"
                && t.to == "Extra/Idle"
                && (t.fade - 0.25).abs() < 1e-6
        }));

        assert!(avisos
            .iter()
            .any(|a| a.contains("Capa extra 'Extra' aplanada")));

        // StateMachineBehaviours: adjunto al estado con campos, tag,
        // capa y ruta completa; el de script no convertido se omite
        // con aviso. La máquina raíz trae el suyo.
        assert_eq!(idle.tag, "EnSuelo");
        assert_eq!(idle.layer_index, 0);
        assert_eq!(idle.full_path, "Base Layer.Idle");
        assert_eq!(idle.behaviours.len(), 1);
        assert_eq!(idle.behaviours[0].class, "IdleBehaviour");
        assert_eq!(idle.behaviours[0].fields["marca"], serde_json::json!(2.5));
        assert_eq!(
            idle.behaviours[0].fields["etiqueta"],
            serde_json::json!("hola")
        );
        assert!(avisos
            .iter()
            .any(|a| a.contains("script no convertido (guid guid_no_convertido)")));
        assert_eq!(extra.layer_index, 1);
        assert_eq!(extra.full_path, "Extra.Idle");
        assert_eq!(ctrl.layers.len(), 2);
        assert_eq!(ctrl.layers[0].name, "Base Layer");
        assert_eq!(ctrl.layers[1].name, "Extra");
        let raiz = ctrl
            .state_machines
            .iter()
            .find(|m| m.path == "Base Layer")
            .expect("máquina raíz");
        assert_eq!(raiz.layer_index, 0);
        assert_eq!(raiz.behaviours.len(), 1);
        assert_eq!(raiz.behaviours[0].class, "MachineBehaviour");
        assert_eq!(raiz.behaviours[0].fields["nivel"], serde_json::json!(3));

        // Rutas Entry/Exit: destino máquina conserva via_machine con
        // la ruta completa; IsExit conserva exit_machine de la
        // máquina que contiene al origen; destino estado directo,
        // ninguna de las dos.
        let deep = ctrl
            .states
            .iter()
            .find(|e| e.full_path == "Base Layer.Sub.Deep")
            .expect("Deep en sub-máquina");
        let via = ctrl
            .transitions
            .iter()
            .find(|t| t.via_machine.is_some())
            .expect("transición vía Entry");
        assert_eq!(via.from, "Idle");
        assert_eq!(via.to, deep.name);
        assert_eq!(via.via_machine.as_deref(), Some("Base Layer.Sub"));
        assert_eq!(via.exit_machine, None);
        let salida = ctrl
            .transitions
            .iter()
            .find(|t| t.exit_machine.is_some())
            .expect("transición IsExit");
        assert_eq!(salida.from, deep.name);
        assert_eq!(salida.exit_machine.as_deref(), Some("Base Layer.Sub"));
        assert!(ctrl.transitions.iter().any(|t| {
            t.from == "Idle" && t.to == "Walk" && t.via_machine.is_none() && t.exit_machine.is_none()
        }));
    }

    #[test]
    fn error_sin_documento_controlador() {
        let yaml = "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: X\n";
        let err = convertir_controlador(yaml, &resolver_prueba, &clase_prueba)
            .expect_err("debe fallar sin AnimatorController");
        assert!(err.contains("AnimatorController"));
    }
}