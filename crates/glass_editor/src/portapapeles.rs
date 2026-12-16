use glass_core::EntityData;
use glass_mcp::SceneState;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Contenido copiado al portapapeles: uno o varios subarboles completos de
/// GameObjects como entidades clonadas (el dato serializable de la escena),
/// independientes de la escena origen: pegar tras borrar o mover el
/// original sigue funcionando. No va en JSON a proposito: hay campos con
/// infinito legitimo (JointData.break_force/torque = f32::INFINITY, como
/// Unity) que serde_json escribe como null y luego no puede releer; el
/// clon en memoria los conserva exactos.
pub struct PortapapelesEntidades {
    datos: DatosPortapapeles,
}

impl PortapapelesEntidades {
    /// Indica si el portapapeles no contiene ninguna raiz copiada.
    pub fn esta_vacio(&self) -> bool {
        self.datos.raices.is_empty()
    }
}

/// Una raiz copiada junto con todo su subarbol y el contexto necesario
/// para poder pegarla como hermana del original.
#[derive(Serialize, Deserialize)]
struct RaizCopiada {
    /// Entidades del subarbol, en orden DFS (la raiz primero).
    entidades: Vec<EntityData>,
    /// Padre que tenia la raiz en el momento de copiar.
    padre_original: Option<u64>,
    /// Id original de la raiz (para poder ubicarla como hermana al pegar).
    id_original: u64,
}

#[derive(Serialize, Deserialize)]
struct DatosPortapapeles {
    raices: Vec<RaizCopiada>,
}

/// Recolecta un subarbol completo (DFS, raiz primero). La guarda de
/// visitados corta ciclos o hijos duplicados de una escena editada a
/// mano: cada entidad entra una sola vez y la recoleccion termina.
fn recolectar_subarbol(
    scene: &SceneState,
    id: u64,
    visitados: &mut HashSet<u64>,
    salida: &mut Vec<EntityData>,
) {
    if !visitados.insert(id) {
        return;
    }
    if let Some(entidad) = scene.get_entity(id) {
        salida.push(entidad.clone());
        let hijos = entidad.children.clone();
        for hijo in hijos {
            recolectar_subarbol(scene, hijo, visitados, salida);
        }
    }
}

/// Copia uno o varios GameObjects (y sus subarboles completos) al portapapeles.
///
/// Filtra ids inexistentes, duplicados y los que sean descendientes de otro
/// id ya incluido en la seleccion (se copian una sola vez, dentro de su
/// ancestro). Devuelve `None` si no queda ninguna raiz valida.
pub fn copiar(scene: &SceneState, ids: &[u64]) -> Option<PortapapelesEntidades> {
    let mut vistos = HashSet::new();
    let mut candidatos = Vec::new();
    for &id in ids {
        if vistos.contains(&id) {
            continue;
        }
        if scene.get_entity(id).is_none() {
            continue;
        }
        vistos.insert(id);
        candidatos.push(id);
    }

    let raices_ids: Vec<u64> = candidatos
        .iter()
        .cloned()
        .filter(|&id| {
            !candidatos
                .iter()
                .any(|&otro| otro != id && scene.is_descendant_of(id, otro))
        })
        .collect();

    if raices_ids.is_empty() {
        return None;
    }

    let mut raices = Vec::new();
    for id in raices_ids {
        let padre_original = scene.get_entity(id)?.parent;
        let mut entidades = Vec::new();
        recolectar_subarbol(scene, id, &mut HashSet::new(), &mut entidades);
        raices.push(RaizCopiada {
            entidades,
            padre_original,
            id_original: id,
        });
    }

    Some(PortapapelesEntidades {
        datos: DatosPortapapeles { raices },
    })
}

/// Devuelve los nombres de los hermanos actuales de `id` (sin incluirlo).
fn obtener_hermanos_nombres(scene: &SceneState, id: u64) -> Vec<String> {
    let padre = match scene.get_entity(id) {
        Some(e) => e.parent,
        None => return Vec::new(),
    };
    match padre {
        Some(p) => match scene.get_entity(p) {
            Some(padre_e) => padre_e
                .children
                .iter()
                .filter(|&&c| c != id)
                .filter_map(|&c| scene.get_entity(c))
                .map(|e| e.name.clone())
                .collect(),
            None => Vec::new(),
        },
        None => scene
            .entities
            .iter()
            .filter(|e| e.parent.is_none() && e.id != id)
            .map(|e| e.name.clone())
            .collect(),
    }
}

/// Pega el contenido del portapapeles en la escena, creando nuevos
/// GameObjects (con nuevos ids) como hermanos de sus originales.
/// Devuelve los ids de las nuevas raices pegadas, en orden.
pub fn pegar(scene: &mut SceneState, portapapeles: &PortapapelesEntidades) -> Vec<u64> {
    let datos = &portapapeles.datos;

    // Paso 1: crear una entidad nueva (con id sincronizado) por cada
    // entidad copiada y construir el mapa GLOBAL id_viejo -> id_nuevo:
    // una referencia de una raiz copiada a otra raiz copiada (p. ej. un
    // joint entre dos objetos seleccionados) tambien se remapea al clon,
    // como en Unity.
    let mut mapa: HashMap<u64, u64> = HashMap::new();
    for raiz in &datos.raices {
        for original in &raiz.entidades {
            if mapa.contains_key(&original.id) {
                continue;
            }
            let nuevo_id = scene.create_entity(original.name.clone(), Vec::new());
            mapa.insert(original.id, nuevo_id);
        }
    }

    let mut nuevas_raices = Vec::new();

    for raiz in &datos.raices {
        if raiz.entidades.is_empty() {
            continue;
        }

        // Paso 2: sobrescribir cada entidad nueva con el clon completo del
        // original, remapeando parent/children y referencias internas.
        for original in &raiz.entidades {
            let nuevo_id = match mapa.get(&original.id) {
                Some(&v) => v,
                None => continue,
            };
            let mut clon = original.clone();
            clon.id = nuevo_id;
            clon.parent = original.parent.and_then(|p| mapa.get(&p).copied());
            clon.children = original
                .children
                .iter()
                .filter_map(|c| mapa.get(c).copied())
                .collect();

            SceneState::remapear_referencias_clon(&mut clon, &mapa);

            if let Some(e) = scene.get_entity_mut(nuevo_id) {
                *e = clon;
            }
        }

        let nuevo_raiz_id = match mapa.get(&raiz.id_original) {
            Some(&v) => v,
            None => continue,
        };

        // Paso 3: ubicar la nueva raiz como hermana del original.
        let padre_destino = raiz
            .padre_original
            .filter(|p| scene.get_entity(*p).is_some());
        scene.reparent(nuevo_raiz_id, padre_destino);
        if scene.get_entity(raiz.id_original).is_some() {
            scene.insert_relative(nuevo_raiz_id, raiz.id_original, false);
        }

        // Paso 4: renombrar la raiz nueva evitando colisiones con hermanos.
        let nombre_original = raiz
            .entidades
            .first()
            .map(|e| e.name.clone())
            .unwrap_or_default();
        let hermanos = obtener_hermanos_nombres(scene, nuevo_raiz_id);
        let nombre_nuevo = nombre_duplicado_unity(&nombre_original, &hermanos);
        if let Some(e) = scene.get_entity_mut(nuevo_raiz_id) {
            e.name = nombre_nuevo;
        }

        nuevas_raices.push(nuevo_raiz_id);
    }

    nuevas_raices
}

/// Duplica en el acto (copiar + pegar) los GameObjects indicados.
/// Devuelve los ids de las nuevas raices creadas.
pub fn duplicar(scene: &mut SceneState, ids: &[u64]) -> Vec<u64> {
    match copiar(scene, ids) {
        Some(portapapeles) => pegar(scene, &portapapeles),
        None => Vec::new(),
    }
}

/// Extrae el nombre base (sin sufijo " (n)") y el siguiente numero a probar.
fn extraer_base_y_siguiente(nombre: &str) -> (String, u64) {
    if let Some(idx_abre) = nombre.rfind(" (") {
        if nombre.ends_with(')') {
            let dentro = &nombre[idx_abre + 2..nombre.len() - 1];
            if let Ok(n) = dentro.parse::<u64>() {
                return (nombre[..idx_abre].to_string(), n.saturating_add(1));
            }
        }
    }
    (nombre.to_string(), 1)
}

/// Genera un nombre unico para un hermano, al estilo Unity
/// (`GetUniqueNameForSibling`): "Cube" -> "Cube (1)", colisionando sube el
/// numero hasta encontrar uno libre entre `nombres_hermanos`.
pub fn nombre_duplicado_unity(nombre: &str, nombres_hermanos: &[String]) -> String {
    let (base, inicio) = extraer_base_y_siguiente(nombre);
    let mut n = inicio;
    loop {
        let candidato = format!("{} ({})", base, n);
        if !nombres_hermanos.iter().any(|h| h == &candidato) {
            return candidato;
        }
        n = n.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::scene::{CanvasData, JointData};

    #[test]
    fn nombre_basico() {
        let hermanos: Vec<String> = Vec::new();
        assert_eq!(nombre_duplicado_unity("Cube", &hermanos), "Cube (1)");
    }

    #[test]
    fn nombre_colision() {
        let hermanos = vec!["Cube (1)".to_string()];
        assert_eq!(nombre_duplicado_unity("Cube", &hermanos), "Cube (2)");
    }

    #[test]
    fn nombre_duplicar_sufijo_numerico() {
        let hermanos: Vec<String> = Vec::new();
        assert_eq!(nombre_duplicado_unity("Cube (1)", &hermanos), "Cube (2)");
    }

    #[test]
    fn nombre_sufijo_no_numerico() {
        let hermanos: Vec<String> = Vec::new();
        assert_eq!(
            nombre_duplicado_unity("Cube (copia)", &hermanos),
            "Cube (copia) (1)"
        );
    }

    #[test]
    fn nombre_vacio() {
        let hermanos: Vec<String> = Vec::new();
        assert_eq!(nombre_duplicado_unity("", &hermanos), " (1)");
    }

    fn crear_arbol() -> (SceneState, u64, u64, u64) {
        let mut scene = SceneState::default();
        let abuelo = scene.create_entity("Abuelo".to_string(), vec!["Transform".to_string()]);
        let padre = scene.create_entity("Padre".to_string(), vec!["Transform".to_string()]);
        let hijo = scene.create_entity("Hijo".to_string(), vec!["Transform".to_string()]);
        let nieto = scene.create_entity("Nieto".to_string(), vec!["Transform".to_string()]);
        scene.reparent(padre, Some(abuelo));
        scene.reparent(hijo, Some(padre));
        scene.reparent(nieto, Some(hijo));
        if let Some(e) = scene.get_entity_mut(padre) {
            e.name = "Marcado".to_string();
        }
        (scene, abuelo, padre, nieto)
    }

    #[test]
    fn duplicar_subarbol_simple() {
        let (mut scene, abuelo, padre, _nieto) = crear_arbol();
        let nuevos = duplicar(&mut scene, &[padre]);
        assert_eq!(nuevos.len(), 1);
        let nuevo_padre = nuevos[0];
        assert_ne!(nuevo_padre, padre);

        // El original sigue intacto.
        let original = scene.get_entity(padre).expect("original debe existir");
        assert_eq!(original.name, "Marcado");
        assert_eq!(original.children.len(), 1);

        // El clon trae el mismo nombre base y subarbol completo.
        let clon = scene.get_entity(nuevo_padre).expect("clon debe existir");
        assert_eq!(clon.name, "Marcado (1)");
        assert_eq!(clon.parent, Some(abuelo));
        assert_eq!(clon.children.len(), 1);
        let hijo_clon_id = clon.children[0];
        let hijo_clon = scene.get_entity(hijo_clon_id).expect("hijo clon debe existir");
        assert_eq!(hijo_clon.name, "Hijo");
        assert_eq!(hijo_clon.parent, Some(nuevo_padre));
        assert_eq!(hijo_clon.children.len(), 1);
        let nieto_clon_id = hijo_clon.children[0];
        let nieto_clon = scene.get_entity(nieto_clon_id).expect("nieto clon debe existir");
        assert_eq!(nieto_clon.name, "Nieto");
        assert_eq!(nieto_clon.parent, Some(hijo_clon_id));

        // El clon queda como hermano, justo despues del original.
        let abuelo_e = scene.get_entity(abuelo).expect("abuelo debe existir");
        let pos_original = abuelo_e.children.iter().position(|&c| c == padre).unwrap();
        let pos_clon = abuelo_e.children.iter().position(|&c| c == nuevo_padre).unwrap();
        assert_eq!(pos_clon, pos_original + 1);
    }

    #[test]
    fn duplicar_seleccion_padre_e_hijo() {
        let (mut scene, _abuelo, padre, _nieto) = crear_arbol();
        let hijo = scene.get_entity(padre).unwrap().children[0];
        let nuevos = duplicar(&mut scene, &[padre, hijo]);
        // El hijo es descendiente del padre: solo una raiz nueva.
        assert_eq!(nuevos.len(), 1);
    }

    #[test]
    fn copiar_pegar_tras_borrar_original() {
        let mut scene = SceneState::default();
        let raiz = scene.create_entity("Objeto".to_string(), vec!["Transform".to_string()]);
        let portapapeles = copiar(&scene, &[raiz]).expect("debe copiar");

        // Simula borrado del original quitandolo de la lista de entidades.
        scene.entities.retain(|e| e.id != raiz);

        let nuevos = pegar(&mut scene, &portapapeles);
        assert_eq!(nuevos.len(), 1);
        let nuevo = scene.get_entity(nuevos[0]).expect("debe existir");
        assert_eq!(nuevo.parent, None);
        assert_eq!(nuevo.name, "Objeto (1)");
    }

    #[test]
    fn pegar_dos_veces_incrementa_nombre() {
        let mut scene = SceneState::default();
        let raiz = scene.create_entity("Objeto".to_string(), vec!["Transform".to_string()]);
        let portapapeles = copiar(&scene, &[raiz]).expect("debe copiar");

        let primero = pegar(&mut scene, &portapapeles);
        let segundo = pegar(&mut scene, &portapapeles);

        let nombre1 = scene.get_entity(primero[0]).unwrap().name.clone();
        let nombre2 = scene.get_entity(segundo[0]).unwrap().name.clone();
        assert_eq!(nombre1, "Objeto (1)");
        assert_eq!(nombre2, "Objeto (2)");
    }

    #[test]
    fn referencia_interna_remapeada() {
        let mut scene = SceneState::default();
        let raiz = scene.create_entity("Raiz".to_string(), vec!["Transform".to_string()]);
        let hijo_a = scene.create_entity("HijoA".to_string(), vec!["Transform".to_string()]);
        let hijo_b = scene.create_entity("HijoB".to_string(), vec!["Transform".to_string()]);
        let externo = scene.create_entity("Externo".to_string(), vec!["Transform".to_string()]);
        scene.reparent(hijo_a, Some(raiz));
        scene.reparent(hijo_b, Some(raiz));

        if let Some(e) = scene.get_entity_mut(hijo_a) {
            e.joint = Some(JointData {
                connected_entity: Some(hijo_b),
                ..Default::default()
            });
            e.canvas = Some(CanvasData {
                camera: Some(externo),
                ..Default::default()
            });
        }

        let nuevos = duplicar(&mut scene, &[raiz]);
        let nueva_raiz = scene.get_entity(nuevos[0]).unwrap();
        let nuevo_hijo_a_id = nueva_raiz.children[0];
        let nuevo_hijo_b_id = nueva_raiz.children[1];
        let nuevo_hijo_a = scene.get_entity(nuevo_hijo_a_id).unwrap();

        // La referencia interna (al hermano) queda remapeada al clon.
        assert_eq!(
            nuevo_hijo_a.joint.as_ref().unwrap().connected_entity,
            Some(nuevo_hijo_b_id)
        );
        // La referencia externa se mantiene igual.
        assert_eq!(nuevo_hijo_a.canvas.as_ref().unwrap().camera, Some(externo));
        // El infinito legítimo del joint sobrevive a copiar/pegar.
        assert!(nuevo_hijo_a
            .joint
            .as_ref()
            .unwrap()
            .break_force
            .is_infinite());
    }

    #[test]
    fn duplicar_clona_componentes_y_transform_sin_offset() {
        let mut scene = SceneState::default();
        let cubo = scene.create_entity(
            "Cube".to_string(),
            vec!["Transform".to_string(), "MeshRenderer".to_string()],
        );
        if let Some(e) = scene.get_entity_mut(cubo) {
            e.tag = "Enemigo".to_string();
            e.transform.position = [3.0, 1.0, -2.0];
            if let Some(m) = e.mesh.as_mut() {
                m.model = "sphere".to_string();
            }
        }
        let nuevos = duplicar(&mut scene, &[cubo]);
        let clon = scene.get_entity(nuevos[0]).unwrap();
        assert_eq!(clon.name, "Cube (1)");
        assert_eq!(clon.tag, "Enemigo");
        // Unity pega/duplica en el mismo sitio: sin offset.
        assert_eq!(clon.transform.position, [3.0, 1.0, -2.0]);
        assert_eq!(clon.mesh.as_ref().unwrap().model, "sphere");
        assert!(clon.components.iter().any(|c| c == "MeshRenderer"));
    }

    #[test]
    fn duplicar_raiz_queda_tras_el_original_en_entities() {
        let mut scene = SceneState::default();
        let a = scene.create_entity("A".to_string(), vec!["Transform".to_string()]);
        let b = scene.create_entity("B".to_string(), vec!["Transform".to_string()]);
        let nuevos = duplicar(&mut scene, &[a]);
        let orden: Vec<u64> = scene
            .entities
            .iter()
            .filter(|e| e.parent.is_none() && [a, b, nuevos[0]].contains(&e.id))
            .map(|e| e.id)
            .collect();
        assert_eq!(orden, vec![a, nuevos[0], b]);
    }

    #[test]
    fn referencia_entre_raices_copiadas_se_remapea() {
        let mut scene = SceneState::default();
        let a = scene.create_entity("A".to_string(), vec!["Transform".to_string()]);
        let b = scene.create_entity("B".to_string(), vec!["Transform".to_string()]);
        if let Some(e) = scene.get_entity_mut(a) {
            e.joint = Some(JointData {
                connected_entity: Some(b),
                ..Default::default()
            });
        }
        let nuevos = duplicar(&mut scene, &[a, b]);
        assert_eq!(nuevos.len(), 2);
        let clon_a = scene.get_entity(nuevos[0]).unwrap();
        assert_eq!(
            clon_a.joint.as_ref().unwrap().connected_entity,
            Some(nuevos[1])
        );
    }

    #[test]
    fn duplicar_sin_ids_validos_no_toca_la_escena() {
        let mut scene = SceneState::default();
        let _a = scene.create_entity("A".to_string(), vec!["Transform".to_string()]);
        let antes = scene.entities.len();
        assert!(duplicar(&mut scene, &[9999]).is_empty());
        assert!(duplicar(&mut scene, &[]).is_empty());
        assert_eq!(scene.entities.len(), antes);
        assert!(copiar(&scene, &[9999]).is_none());
    }
}
