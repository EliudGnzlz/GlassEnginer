//! Composición de la conversión de scripts y su destino final.

use crate::convertidor::{convertir_script, MarcaScript, ResultadoScript};

/// Destino final de un script tras aplicar conversión y verificación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinoScript {
    /// Script de editor: no se integra como `.cs` de runtime.
    Editor,
    /// Script convertido y listo para integrarse.
    Convertido,
    /// Script bloqueado o descartado por errores.
    Cuarentena,
}

/// Resultado completo del procesado de un script.
pub struct ProcesadoScript {
    /// Destino final del script.
    pub destino: DestinoScript,
    /// Código final, si corresponde integrarlo.
    pub codigo: Option<String>,
    /// Marcas generadas durante conversión y verificación.
    pub marcas: Vec<MarcaScript>,
}

/// Verificador de compilación inyectable: recibe el código convertido
/// y devuelve los errores del compilador si no compila.
pub type VerificadorCompilacion = dyn Fn(&str) -> Result<(), Vec<String>>;

/// Verificador de compilación EN LOTE inyectable: recibe (ruta,
/// código) de todos los scripts convertidos de una importación y
/// devuelve los errores por ruta; una ruta sin entrada compila.
pub type VerificadorCompilacionLote =
    dyn Fn(&[(String, String)]) -> std::collections::BTreeMap<String, Vec<String>>;

/// Devuelve la ruta de cuarentena para un script.
///
/// Todos los scripts incompatibles se agrupan bajo la carpeta
/// `Incompatibles/` en la raíz de la importación: así quedan juntos y
/// claramente marcados para la revisión del usuario, en lugar de repartidos
/// entre los scripts buenos. Dentro de esa carpeta se conserva la ruta
/// relativa original (para reconocer su origen) y se añade el sufijo
/// `.unity` (para que el script quede inerte y el motor no lo compile).
/// Nada se borra automáticamente: el usuario decide qué hacer con ellos.
pub fn ruta_cuarentena(ruta_relativa: &str) -> String {
    format!("Incompatibles/{ruta_relativa}.unity")
}

/// ¿El código menciona la clase como palabra completa?
///
/// Verdadero si `clase` aparece en `codigo` delimitada por caracteres que no
/// sean alfanuméricos ni `_` (o por los bordes del texto). Así se evita que
/// `Espera` dé positivo dentro de `Esperando`. No usa regex: comprueba los
/// bordes de cada ocurrencia con los caracteres vecinos.
pub fn menciona_clase(codigo: &str, clase: &str) -> bool {
    if clase.is_empty() {
        return false;
    }
    let es_borde = |c: char| !(c.is_alphanumeric() || c == '_');
    for (i, _) in codigo.match_indices(clase) {
        let antes_ok = codigo[..i].chars().next_back().map(es_borde).unwrap_or(true);
        let fin = i + clase.len();
        let despues_ok = codigo[fin..].chars().next().map(es_borde).unwrap_or(true);
        if antes_ok && despues_ok {
            return true;
        }
    }
    false
}

/// Procesa un script: conversión, detección de bloqueos y verificación opcional.
pub fn procesar_script(
    ruta_relativa: &str,
    texto: &str,
    verificador: Option<&VerificadorCompilacion>,
) -> ProcesadoScript {
    let ResultadoScript {
        codigo,
        mut marcas,
        es_editor,
    } = convertir_script(ruta_relativa, texto);

    if es_editor {
        return ProcesadoScript {
            destino: DestinoScript::Editor,
            codigo: None,
            marcas,
        };
    }

    let codigo = match codigo {
        Some(codigo) => codigo,
        None => {
            return ProcesadoScript {
                destino: DestinoScript::Cuarentena,
                codigo: None,
                marcas,
            };
        }
    };

    match verificador {
        None => ProcesadoScript {
            destino: DestinoScript::Convertido,
            codigo: Some(codigo),
            marcas,
        },
        Some(verificar) => match verificar(&codigo) {
            Ok(()) => ProcesadoScript {
                destino: DestinoScript::Convertido,
                codigo: Some(codigo),
                marcas,
            },
            Err(errores) => {
                // Primero la explicación en claro (sistemas que el
                // motor aún no tiene), después el error crudo.
                marcas.extend(crate::convertidor::sistemas_ausentes(texto));
                for error in errores {
                    marcas.push(MarcaScript {
                        linea: 0,
                        elemento: "compilación".to_string(),
                        motivo: error,
                        bloqueante: true,
                    });
                }

                ProcesadoScript {
                    destino: DestinoScript::Cuarentena,
                    codigo: None,
                    marcas,
                }
            }
        },
    }
}

/// Procesa el conjunto de scripts de una importación: convierte cada
/// uno y, si hay verificador en lote, compila el conjunto UNA sola
/// vez y reparte el veredicto por archivo (los scripts de un paquete
/// se referencian entre sí; verificarlos de uno en uno manda a
/// cuarentena scripts sanos — medición CV-1, 2026-12-02).
///
/// `items`: (ruta destino, texto original), en el orden de la
/// importación; la salida conserva ese orden.
pub fn procesar_scripts_lote(
    items: &[(String, String)],
    verificador: Option<&VerificadorCompilacionLote>,
) -> Vec<ProcesadoScript> {
    let mut resultados: Vec<ProcesadoScript> = items
        .iter()
        .map(|(destino, texto)| procesar_script(destino, texto, None))
        .collect();

    let Some(verificar) = verificador else {
        return resultados;
    };
    let lote: Vec<(String, String)> = items
        .iter()
        .zip(resultados.iter())
        .filter(|(_, p)| p.destino == DestinoScript::Convertido)
        .filter_map(|((destino, _), p)| {
            p.codigo
                .as_ref()
                .map(|c| (destino.clone(), c.clone()))
        })
        .collect();
    if lote.is_empty() {
        return resultados;
    }
    let errores = verificar(&lote);
    for ((destino, texto), p) in items.iter().zip(resultados.iter_mut()) {
        if p.destino != DestinoScript::Convertido {
            continue;
        }
        let Some(errores_archivo) = errores.get(destino) else {
            continue;
        };
        if errores_archivo.is_empty() {
            continue;
        }
        // Primero la explicación en claro (sistemas que el motor aún
        // no tiene), después los errores crudos de este archivo.
        let mut previas = crate::convertidor::sistemas_ausentes(texto);
        previas.append(&mut p.marcas);
        p.marcas = previas;
        for error in errores_archivo {
            p.marcas.push(MarcaScript {
                linea: 0,
                elemento: "compilación".to_string(),
                motivo: error.clone(),
                bloqueante: true,
            });
        }
        p.destino = DestinoScript::Cuarentena;
        p.codigo = None;
    }
    resultados
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verificador_ok(_: &str) -> Result<(), Vec<String>> {
        Ok(())
    }

    fn verificador_error(_: &str) -> Result<(), Vec<String>> {
        Err(vec!["error CS1002".to_string()])
    }

#[test]
    fn ruta_cuarentena_va_a_la_carpeta_de_incompatibles() {
        assert_eq!(
            ruta_cuarentena("Assets/X/Foo.cs"),
            "Incompatibles/Assets/X/Foo.cs.unity"
        );
    }

    #[test]
    fn menciona_clase_en_medio_de_codigo() {
        let codigo = "public class Usa : MonoBehaviour\n{\n    public Espera espera;\n}\n";
        assert!(menciona_clase(codigo, "Espera"));
    }

    #[test]
    fn menciona_clase_no_como_parte_de_otra_palabra() {
        let codigo = "public class Esperando {}\n";
        assert!(!menciona_clase(codigo, "Espera"));
    }

    #[test]
    fn menciona_clase_al_principio_del_texto() {
        let codigo = "Espera espera;";
        assert!(menciona_clase(codigo, "Espera"));
    }

    #[test]
    fn menciona_clase_al_final_del_texto() {
        let codigo = "public class Espera";
        assert!(menciona_clase(codigo, "Espera"));
    }

    #[test]
    fn menciona_clase_vacia_es_falso() {
        assert!(!menciona_clase("cualquier cosa", ""));
    }

    #[test]
    fn script_directo_sin_verificador_queda_convertido() {
        let texto = "using UnityEngine;\npublic class Foo : MonoBehaviour {}\n";
        let resultado = procesar_script("Assets/Foo.cs", texto, None);

        assert_eq!(resultado.destino, DestinoScript::Convertido);

        match resultado.codigo.as_deref() {
            Some(codigo) => assert!(codigo.contains("class Foo")),
            None => panic!("se esperaba código convertido"),
        }
    }

    #[test]
    fn script_con_corrutina_se_convierte() {
        let texto = "using UnityEngine;\npublic class Foo : MonoBehaviour { void Start() { StartCoroutine(Bar()); } }\n";
        let resultado = procesar_script("Assets/Foo.cs", texto, None);

        assert_eq!(resultado.destino, DestinoScript::Convertido);
        assert!(resultado.codigo.is_some());
        assert!(!resultado
            .marcas
            .iter()
            .any(|marca| marca.bloqueante && marca.elemento == "StartCoroutine"));
    }

    #[test]
    fn script_de_editor_queda_como_editor() {
        let texto = "using UnityEngine;\n";
        let resultado = procesar_script("Assets/Editor/Foo.cs", texto, None);

        assert_eq!(resultado.destino, DestinoScript::Editor);
        assert!(resultado.codigo.is_none());
    }

    #[test]
    fn lote_compila_el_conjunto_una_vez_y_reparte_el_veredicto() {
        use std::cell::RefCell;
        use std::collections::BTreeMap;
        use std::rc::Rc;
        let vistos: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let vistos2 = Rc::clone(&vistos);
        let verificador = move |lote: &[(String, String)]| {
            for (ruta, _) in lote {
                vistos2.borrow_mut().push(ruta.clone());
            }
            let mut errores = BTreeMap::new();
            errores.insert(
                "Assets/Malo.cs".to_string(),
                vec!["Malo.cs(1,1): error CS0001: de prueba".to_string()],
            );
            errores
        };
        let items = vec![
            (
                "Assets/Bueno.cs".to_string(),
                "using UnityEngine;\npublic class Bueno : MonoBehaviour {}\n".to_string(),
            ),
            (
                "Assets/Malo.cs".to_string(),
                "using UnityEngine;\npublic class Malo : MonoBehaviour { public ParticleSystem humo; }\n".to_string(),
            ),
        ];
        let resultados = procesar_scripts_lote(&items, Some(&verificador));
        // Una sola llamada con los dos scripts.
        assert_eq!(vistos.borrow().len(), 2);
        assert_eq!(resultados[0].destino, DestinoScript::Convertido);
        assert!(resultados[0].codigo.is_some());
        assert_eq!(resultados[1].destino, DestinoScript::Cuarentena);
        assert!(resultados[1].codigo.is_none());
        assert!(resultados[1]
            .marcas
            .iter()
            .any(|m| m.elemento == "compilación" && m.bloqueante));
        // La explicación en claro va PRIMERO, antes del error crudo.
        assert_eq!(resultados[1].marcas[0].elemento, "ParticleSystem");
        assert!(resultados[1].marcas[0].motivo.contains("partículas"));
    }

    #[test]
    fn verificador_decide_entre_convertido_y_cuarentena() {
        let texto = "using UnityEngine;\npublic class Foo : MonoBehaviour {}\n";

        let ok: &dyn Fn(&str) -> Result<(), Vec<String>> = &verificador_ok;
        let convertido = procesar_script("Assets/Foo.cs", texto, Some(ok));

        assert_eq!(convertido.destino, DestinoScript::Convertido);
        assert!(convertido.codigo.is_some());

        let error: &dyn Fn(&str) -> Result<(), Vec<String>> = &verificador_error;
        let cuarentena = procesar_script("Assets/Foo.cs", texto, Some(error));

        assert_eq!(cuarentena.destino, DestinoScript::Cuarentena);
        assert!(cuarentena.codigo.is_none());
        assert!(cuarentena.marcas.iter().any(|marca| {
            marca.linea == 0
                && marca.elemento == "compilación"
                && marca.motivo == "error CS1002"
                && marca.bloqueante
        }));
    }
}
